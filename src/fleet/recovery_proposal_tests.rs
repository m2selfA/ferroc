use super::*;
use crate::fleet::{
    job::LeaseProfile,
    recovery_proposal::{RecoveryProposalOptions, propose_next},
    setup_config::RoundFile,
};
use crate::fleet::{
    source_history_cli::{self, SourceHistoryArgs},
    source_task_journal::{SourceRecoveryInput, SourceTaskJournal},
};
use serde_json::json;

fn options() -> RecoveryProposalOptions {
    RecoveryProposalOptions {
        lineage_id: Uuid::from_bytes([0x67; 16]),
        generation: 1,
        issued_at_ms: 100_000,
        duration_ms: 300_000,
        chunk_bytes: 65_536,
        max_prefix_bytes: 8,
    }
}

#[test]
fn source_bootstrap_checks_explicit_proposal_without_consuming_generation() {
    use clap::Parser;
    #[derive(Parser)]
    struct Cli {
        #[command(flatten)]
        args: SourceHistoryArgs,
    }
    let f = recovery_draft_fixture(b"abcdefgh", 3);
    let mut policy = Policy::new(vec![f.root.clone()], false).unwrap();
    policy.allow_transfers = false;
    let runtime = crate::runtime::Runtime::new(policy.clone());
    let mut target = OwnerFence::acquire(&f.path)
        .unwrap()
        .open_connection()
        .unwrap();
    let observed = target
        .observe_recovery_draft(&f.key, &policy, Arc::default(), 8, f.owner, f.revision)
        .unwrap();
    drop(target);
    let old_target = recovery_draft_body(&f.path);
    let old_stage = std::fs::read(&f.stage).unwrap();
    let root = f.root.join("bootstrap-source");
    crate::fleet::identity::make_directory(&root).unwrap();
    let db = root.join("source.db");
    drop(crate::fleet::identity::new_private(&db).unwrap());
    drop(SourceTaskJournal::open(&db).unwrap());
    let input = root.join("bootstrap.json");
    let opts = options();
    let first = propose_next(&observed, opts).unwrap().to_value();
    let lineage = opts.lineage_id.to_string();
    let parse = |db: &std::path::Path, value: &serde_json::Value, bootstrap: bool| {
        std::fs::write(&input, serde_json::to_vec(value).unwrap()).unwrap();
        let mut args = vec![
            "review",
            "--db",
            db.to_str().unwrap(),
            "--lineage-id",
            &lineage,
            "--proposal",
            input.to_str().unwrap(),
        ];
        if bootstrap {
            args.push("--bootstrap");
        }
        Cli::try_parse_from(args).unwrap().args
    };
    let before = std::fs::read(&db).unwrap();
    let ordinary = source_history_cli::run(&runtime, parse(&db, &first, false)).unwrap_err();
    assert!(ordinary.to_string().contains("lineage has no history"));
    let value = source_history_cli::run(&runtime, parse(&db, &first, true)).unwrap();
    assert_eq!(value["observationScope"], "localSourceRecoveryBootstrap");
    assert_eq!(
        value["bootstrap"],
        json!({"lineageId":opts.lineage_id,"historyRows":0,"nextGeneration":1})
    );
    for name in [
        "authority",
        "sourceGenerationConsumed",
        "schemaMigrationPerformed",
        "sourceFileObserved",
        "targetCheckpointVerified",
        "processStoppedAuthority",
    ] {
        assert_eq!(value[name], false, "{name}");
    }
    for name in [
        "requiresFreshLocalApproval",
        "requiresBothProofs",
        "sourceJournalReadOnly",
    ] {
        assert_eq!(value[name], true, "{name}");
    }
    assert_eq!(value["remoteAckDelivery"], "unknown");
    assert_eq!(
        value["checkedSourceProposal"]["jobDigest"],
        first["jobDigest"]
    );
    assert_eq!(
        value["checkedSourceProposal"]["resumeConditionDigest"],
        first["resumeConditionDigest"]
    );
    let mut later_generation = first.clone();
    later_generation["sourceRound"]["recovery"]["generation"] = json!(2);
    let err = source_history_cli::run(&runtime, parse(&db, &later_generation, true)).unwrap_err();
    assert!(
        err.to_string().contains("requires generation one"),
        "{err:#}"
    );
    let absent = root.join("missing.db");
    assert!(source_history_cli::run(&runtime, parse(&absent, &first, true)).is_err());
    assert!(!absent.exists());
    let uninitialized = root.join("empty.db");
    drop(crate::fleet::identity::new_private(&uninitialized).unwrap());
    assert!(source_history_cli::run(&runtime, parse(&uninitialized, &first, true)).is_err());
    assert_eq!(std::fs::metadata(&uninitialized).unwrap().len(), 0);
    let journal = SourceTaskJournal::open(&db).unwrap();
    assert!(source_history_cli::run(&runtime, parse(&db, &first, true)).is_err());
    drop(journal);
    assert_eq!(std::fs::read(&db).unwrap(), before);

    // Only the existing writer consumes the generation; the successful read did not.
    let round: RoundFile = serde_json::from_value(first["sourceRound"].clone()).unwrap();
    let grant = round.materialize(LeaseProfile::SingleOwner).unwrap();
    let material = round
        .recovery
        .unwrap()
        .source_history_input(&grant)
        .unwrap();
    let journal = SourceTaskJournal::open(&db).unwrap();
    journal.begin_recovery(&material).unwrap();
    drop(journal);
    let recorded = std::fs::read(&db).unwrap();
    let err = source_history_cli::run(&runtime, parse(&db, &first, true)).unwrap_err();
    assert!(
        err.to_string().contains("lineage already recorded"),
        "{err:#}"
    );
    assert_eq!(std::fs::read(&db).unwrap(), recorded);
    assert_eq!(recovery_draft_body(&f.path), old_target);
    assert_eq!(std::fs::read(&f.stage).unwrap(), old_stage);
}

#[test]
fn source_bootstrap_flag_requires_proposal_and_conflicts_with_selection() {
    use clap::Parser;
    #[derive(Parser)]
    struct Cli {
        #[command(flatten)]
        args: SourceHistoryArgs,
    }
    let lineage = Uuid::new_v4().to_string();
    let base = [
        "review",
        "--db",
        "source.db",
        "--lineage-id",
        lineage.as_str(),
        "--bootstrap",
    ];
    assert!(Cli::try_parse_from(base).is_err());
    assert!(Cli::try_parse_from(base.into_iter().chain(["--selection", "history.json"])).is_err());
    assert!(Cli::try_parse_from(base.into_iter().chain(["--proposal", "proposal.json"])).is_ok());
}

#[test]
fn generated_proposal_is_reviewed_against_source_history_without_consuming_it() {
    use clap::Parser;
    #[derive(Parser)]
    struct Cli {
        #[command(flatten)]
        args: SourceHistoryArgs,
    }

    let f = recovery_draft_fixture(b"abcdefgh", 3);
    let policy = Policy::new(vec![f.root.clone()], false).unwrap();
    let runtime = crate::runtime::Runtime::new(policy.clone());
    let mut target = OwnerFence::acquire(&f.path)
        .unwrap()
        .open_connection()
        .unwrap();
    let observed = target
        .observe_recovery_draft(&f.key, &policy, Arc::default(), 8, f.owner, f.revision)
        .unwrap();
    drop(target);
    let head = observed.old_job();
    let source_root = f.root.join("source-review");
    crate::fleet::identity::make_directory(&source_root).unwrap();
    let source_path = source_root.join("source.db");
    drop(crate::fleet::identity::new_private(&source_path).unwrap());
    let journal = SourceTaskJournal::open(&source_path).unwrap();
    let mut options = options();
    journal
        .begin_recovery(&SourceRecoveryInput {
            lineage_id: options.lineage_id,
            generation: 1,
            old_job_digest: [3; 32],
            old_transfer_id: Uuid::new_v4(),
            old_file_id: Uuid::new_v4(),
            old_idempotency_key: "previous-job".into(),
            new_job_digest: head.digest().unwrap(),
            new_transfer_id: head.transfer_id,
            new_file_id: head.file_id,
            new_idempotency_key: head.idempotency_key.clone(),
            checkpoint_bytes: 3,
            checkpoint_sha256: observed.checkpoint().sha256(),
            condition_digest: [8; 32],
        })
        .unwrap();
    drop(journal);
    let baseline = std::fs::read(&source_path).unwrap();
    let target_baseline = recovery_draft_body(&f.path);
    let stage_baseline = std::fs::read(&f.stage).unwrap();
    let proposal_path = f.root.join("proposal.json");
    options.generation = 2;
    let good = propose_next(&observed, options).unwrap().to_value();
    let review = |proposal: &serde_json::Value, lineage: Uuid| {
        std::fs::write(&proposal_path, serde_json::to_vec_pretty(proposal).unwrap()).unwrap();
        let cli = Cli::try_parse_from([
            "review",
            "--db",
            source_path.to_str().unwrap(),
            "--lineage-id",
            &lineage.to_string(),
            "--proposal",
            proposal_path.to_str().unwrap(),
        ])
        .unwrap();
        source_history_cli::run(&runtime, cli.args)
    };
    let value = review(&good, options.lineage_id).unwrap();
    assert_eq!(value["authority"], false);
    assert_eq!(value["selection"]["observedPhase"], "started");
    assert_eq!(value["selection"]["nextGeneration"], 2);
    assert_eq!(
        value["checkedSourceProposal"]["jobDigest"],
        good["jobDigest"]
    );
    assert_eq!(
        value["checkedSourceProposal"]["resumeConditionDigest"],
        good["resumeConditionDigest"]
    );
    for (pointer, replacement, reason) in [
        ("/authority", json!(true), "envelope"),
        (
            "/grantDigest/0",
            json!(u64::from(
                good["grantDigest"][0].as_u64().unwrap() as u8 ^ 1
            )),
            "digests",
        ),
        ("/sourceRound/role", json!("target"), "envelope"),
        (
            "/sourceRound/recovery/generation",
            json!(3),
            "next recorded generation",
        ),
    ] {
        let mut wrong = good.clone();
        *wrong.pointer_mut(pointer).unwrap() = replacement;
        let error = review(&wrong, options.lineage_id).unwrap_err();
        assert!(error.to_string().contains(reason), "{error:#}");
    }
    assert!(
        review(&good, Uuid::new_v4())
            .unwrap_err()
            .to_string()
            .contains("lineage mismatch")
    );
    assert_eq!(std::fs::read(&source_path).unwrap(), baseline);
    assert_eq!(recovery_draft_body(&f.path), target_baseline);
    assert_eq!(std::fs::read(&f.stage).unwrap(), stage_baseline);
}

#[test]
fn actual_prefix_yields_one_shared_unapproved_round_trip_and_preserves_all_debt() {
    for (data, prefix) in [
        (&b""[..], 0),
        (&b"abcdefgh"[..], 0),
        (&b"abcdefgh"[..], 3),
        (&b"abcdefgh"[..], 8),
    ] {
        let f = recovery_draft_fixture(data, prefix);
        let policy = Policy::new(vec![f.root.clone()], false).unwrap();
        let mut db = OwnerFence::acquire(&f.path)
            .unwrap()
            .open_connection()
            .unwrap();
        let before = recovery_draft_body(&f.path);
        let stage = std::fs::read(&f.stage).unwrap();
        let observed = db
            .observe_recovery_draft(&f.key, &policy, Arc::default(), 8, f.owner, f.revision)
            .unwrap();
        let proposed = propose_next(&observed, options()).unwrap();
        let value = proposed.to_value();
        for name in [
            "authority",
            "localRoleApproved",
            "signaturesPresent",
            "sourceLineageChecked",
            "processStoppedAuthority",
        ] {
            assert_eq!(value[name], false);
        }
        assert_eq!(value["observationScope"], "localUnapprovedRecoveryProposal");
        assert_eq!(value["sourceRound"], value["relayRound"]);
        assert_eq!(
            value["proposedGrant"],
            serde_json::to_value(proposed.grant().grant()).unwrap()
        );
        for name in ["sourceRound", "targetRound", "relayRound"] {
            let round: RoundFile = serde_json::from_value(value[name].clone()).unwrap();
            let grant = round.materialize(LeaseProfile::SingleOwner).unwrap();
            assert_eq!(grant.digest(), proposed.grant().digest());
            assert_eq!(
                round.recovery_condition(&grant).unwrap().unwrap().digest(),
                proposed.condition().digest()
            );
            assert_eq!(
                value[name]["recovery"]["checkpoint"],
                serde_json::to_value(&f.checkpoint).unwrap()
            );
        }
        assert!(
            value["sourceRound"]["recovery"]
                .get("stoppedOwner")
                .is_none()
        );
        assert!(value["relayRound"]["recovery"].get("revision").is_none());
        assert_eq!(
            value["targetRound"]["recovery"]["stoppedOwner"],
            f.owner.to_string()
        );
        assert_eq!(value["targetRound"]["recovery"]["revision"], f.revision);
        let job = proposed.grant().job();
        let old = observed.old_job();
        assert_ne!(job.transfer_id, old.transfer_id);
        assert_ne!(job.file_id, old.file_id);
        assert_ne!(job.idempotency_key, old.idempotency_key);
        assert_eq!(job.source_path, old.source_path);
        assert_eq!(job.destination_path, old.destination_path);
        assert_eq!(job.bytes_total, old.bytes_total);
        assert_eq!(job.sha256, old.sha256);
        assert_eq!(job.overwrite, old.overwrite);
        assert_eq!(job.pre_image_sha256, old.pre_image_sha256);
        assert_eq!(job.deadline_ms, 400_000);
        assert_eq!(old.deadline_ms, 60_100);
        assert_eq!(recovery_draft_body(&f.path), before);
        assert_eq!(std::fs::read(&f.stage).unwrap(), stage);
        assert_eq!(schema(&f.path), 12);
    }
}

#[test]
fn retained_deadline_proposal_keeps_fixed_job_limit_with_shorter_or_exact_lease() {
    use crate::fleet::recovery_proposal::propose_within_old_deadline;
    let f = recovery_draft_fixture(b"abcdefgh", 3);
    let policy = Policy::new(vec![f.root.clone()], false).unwrap();
    let mut db = OwnerFence::acquire(&f.path)
        .unwrap()
        .open_connection()
        .unwrap();
    let observed = db
        .observe_recovery_draft(&f.key, &policy, Arc::default(), 8, f.owner, f.revision)
        .unwrap();
    let before = recovery_draft_body(&f.path);
    let stage = std::fs::read(&f.stage).unwrap();
    let deadline = observed.old_job().deadline_ms;
    let mut opt = options();
    opt.issued_at_ms = deadline - 100;
    for duration_ms in [1, 100] {
        opt.duration_ms = duration_ms;
        let proposal = propose_within_old_deadline(&observed, opt).unwrap();
        let value = proposal.to_value();
        assert_eq!(value["authority"], false);
        assert_eq!(proposal.grant().job().deadline_ms, deadline);
        assert_eq!(
            proposal.grant().grant().expires_at_ms,
            opt.issued_at_ms + duration_ms
        );
        assert_ne!(
            proposal.grant().job().transfer_id,
            observed.old_job().transfer_id
        );
        for role in ["sourceRound", "targetRound", "relayRound"] {
            assert_eq!(value[role]["recovery"]["retainJobDeadline"], true);
            let round: RoundFile = serde_json::from_value(value[role].clone()).unwrap();
            let grant = round.materialize(LeaseProfile::SingleOwner).unwrap();
            assert_eq!(grant.digest(), proposal.grant().digest());
            assert_eq!(
                round.recovery_condition(&grant).unwrap().unwrap().digest(),
                proposal.condition().digest()
            );
        }
    }
    opt.duration_ms = 101;
    let longer = propose_within_old_deadline(&observed, opt).err().unwrap();
    assert!(
        longer
            .to_string()
            .contains("exceeds the original job deadline")
    );
    opt.issued_at_ms = deadline;
    opt.duration_ms = 1;
    assert!(propose_within_old_deadline(&observed, opt).is_err());
    let legacy = propose_next(&observed, opt).unwrap();
    assert_eq!(legacy.grant().job().deadline_ms, deadline + 1);
    assert!(
        legacy.to_value()["sourceRound"]["recovery"]
            .get("retainJobDeadline")
            .is_none()
    );
    assert_eq!(recovery_draft_body(&f.path), before);
    assert_eq!(std::fs::read(&f.stage).unwrap(), stage);
}

#[test]
fn retained_deadline_role_files_refuse_deadline_drift_even_if_lease_fits() {
    use crate::fleet::recovery_proposal::propose_within_old_deadline;
    let f = recovery_draft_fixture(b"abcdefgh", 3);
    let policy = Policy::new(vec![f.root.clone()], false).unwrap();
    let mut db = OwnerFence::acquire(&f.path)
        .unwrap()
        .open_connection()
        .unwrap();
    let observed = db
        .observe_recovery_draft(&f.key, &policy, Arc::default(), 8, f.owner, f.revision)
        .unwrap();
    let mut opt = options();
    let deadline = observed.old_job().deadline_ms;
    opt.issued_at_ms = deadline - 10;
    opt.duration_ms = 5;
    let valid = propose_within_old_deadline(&observed, opt)
        .unwrap()
        .to_value();
    for role in ["sourceRound", "targetRound", "relayRound"] {
        for new_deadline in [deadline - 1, deadline + 1] {
            let mut changed = valid[role].clone();
            changed["job"]["deadlineMs"] = json!(new_deadline);
            let round: RoundFile = serde_json::from_value(changed).unwrap();
            let grant = round.materialize(LeaseProfile::SingleOwner).unwrap();
            let error = round.recovery_condition(&grant).err().unwrap();
            assert!(
                error
                    .to_string()
                    .contains("must retain the original job deadline")
            );
        }
    }
}

#[test]
fn bound_operation_survives_fresh_proposal_and_source_journal_reopen() {
    use crate::fleet::recovery_proposal::propose_for_operation;
    let f = recovery_draft_fixture(b"abcdefgh", 3);
    let policy = Policy::new(vec![f.root.clone()], false).unwrap();
    let mut target = OwnerFence::acquire(&f.path)
        .unwrap()
        .open_connection()
        .unwrap();
    let observed = target
        .observe_recovery_draft(&f.key, &policy, Arc::default(), 8, f.owner, f.revision)
        .unwrap();
    drop(target);
    let before = recovery_draft_body(&f.path);
    let bytes = std::fs::read(&f.stage).unwrap();
    let mut opt = options();
    opt.issued_at_ms = observed.old_job().deadline_ms - 100;
    opt.duration_ms = 100;
    let first = propose_for_operation(&observed, opt).unwrap();
    opt.issued_at_ms += 1;
    opt.duration_ms -= 1;
    let rebuilt = propose_for_operation(&observed, opt).unwrap();
    let expected = format!("resume-op-v1:{}:1", opt.lineage_id.simple());
    assert_eq!(first.grant().job().idempotency_key, expected);
    assert_eq!(rebuilt.grant().job().idempotency_key, expected);
    assert_eq!(
        rebuilt.grant().job().deadline_ms,
        observed.old_job().deadline_ms
    );
    assert_ne!(
        first.grant().job().transfer_id,
        rebuilt.grant().job().transfer_id
    );
    assert_ne!(first.grant().job().file_id, rebuilt.grant().job().file_id);
    assert_ne!(
        first.grant().grant().binding.source_session,
        rebuilt.grant().grant().binding.source_session
    );
    assert_ne!(
        first.grant().grant().binding.target_session,
        rebuilt.grant().grant().binding.target_session
    );
    assert_ne!(first.grant().digest(), rebuilt.grant().digest());
    assert_ne!(first.condition().digest(), rebuilt.condition().digest());
    let input = |proposal: &crate::fleet::recovery_proposal::ProposedRecovery| {
        let round: RoundFile =
            serde_json::from_value(proposal.to_value()["sourceRound"].clone()).unwrap();
        round
            .recovery
            .unwrap()
            .source_history_input(proposal.grant())
            .unwrap()
    };
    let a = input(&first);
    let b = input(&rebuilt);
    let source_root = f.root.join("bound-source");
    crate::fleet::identity::make_directory(&source_root).unwrap();
    let source = source_root.join("source.db");
    drop(crate::fleet::identity::new_private(&source).unwrap());
    let journal = SourceTaskJournal::open(&source).unwrap();
    journal.check_recovery_start(&a).unwrap();
    journal.check_recovery_start(&b).unwrap();
    let original = journal.begin_recovery(&a).unwrap();
    drop(journal);
    let journal = SourceTaskJournal::open(&source).unwrap();
    assert!(journal.check_recovery_start(&b).is_err());
    assert!(journal.begin_recovery(&b).is_err());
    let mut relabelled = b;
    relabelled.lineage_id = Uuid::new_v4();
    assert!(
        journal
            .begin_recovery(&relabelled)
            .unwrap_err()
            .to_string()
            .contains("operation key differs")
    );
    assert_eq!(
        journal.get_recovery(a.lineage_id, 1).unwrap(),
        Some(original)
    );
    assert!(
        journal
            .get_recovery(relabelled.lineage_id, 1)
            .unwrap()
            .is_none()
    );
    assert_eq!(recovery_draft_body(&f.path), before);
    assert_eq!(std::fs::read(&f.stage).unwrap(), bytes);
}

#[test]
fn bound_operation_role_descriptions_reject_relabelling_and_policy_removal() {
    use crate::fleet::recovery_proposal::propose_for_operation;
    let f = recovery_draft_fixture(b"abcdefgh", 3);
    let policy = Policy::new(vec![f.root.clone()], false).unwrap();
    let mut db = OwnerFence::acquire(&f.path)
        .unwrap()
        .open_connection()
        .unwrap();
    let observed = db
        .observe_recovery_draft(&f.key, &policy, Arc::default(), 8, f.owner, f.revision)
        .unwrap();
    let mut opt = options();
    opt.issued_at_ms = observed.old_job().deadline_ms - 50;
    opt.duration_ms = 20;
    let proposal = propose_for_operation(&observed, opt).unwrap();
    let value = proposal.to_value();
    for role in ["sourceRound", "targetRound", "relayRound"] {
        let round: RoundFile = serde_json::from_value(value[role].clone()).unwrap();
        let grant = round.materialize(LeaseProfile::SingleOwner).unwrap();
        assert_eq!(
            round.recovery_condition(&grant).unwrap().unwrap().digest(),
            proposal.condition().digest()
        );
        for (field, replacement) in [
            ("lineageId", json!(Uuid::new_v4())),
            ("generation", json!(2)),
            ("retainJobDeadline", json!(false)),
            ("lineageId", serde_json::Value::Null),
        ] {
            let mut changed = value[role].clone();
            changed["recovery"][field] = replacement;
            let round: RoundFile = serde_json::from_value(changed).unwrap();
            let same_grant = round.materialize(LeaseProfile::SingleOwner).unwrap();
            assert_eq!(same_grant.digest(), grant.digest());
            assert!(
                round.recovery_condition(&same_grant).is_err(),
                "{role} {field}"
            );
        }
    }
    opt.generation = 2;
    assert!(
        propose_for_operation(&observed, opt)
            .err()
            .unwrap()
            .to_string()
            .contains("preceding step")
    );
}

#[test]
fn bound_operation_advances_only_one_step_without_legacy_downgrade() {
    use crate::fleet::recovery_proposal::validate_operation_keys;
    let lineage = options().lineage_id;
    let first = format!("resume-op-v1:{}:1", lineage.simple());
    let second = format!("resume-op-v1:{}:2", lineage.simple());
    assert!(validate_operation_keys(&first, &second, lineage, 2).unwrap());
    assert!(validate_operation_keys(&first, &second, lineage, 1).is_err());
    assert!(validate_operation_keys(&second, &second, lineage, 2).is_err());
    assert!(validate_operation_keys(&first, "legacy-new", lineage, 2).is_err());
    assert!(validate_operation_keys(&first, &second, Uuid::nil(), 2).is_err());
    assert!(!validate_operation_keys("legacy-old", "legacy-new", lineage, 2).unwrap());
}
#[test]
fn retained_deadline_inventory_opt_in_keeps_authority_false() {
    use clap::Parser;
    #[derive(Parser)]
    struct Cli {
        #[command(flatten)]
        args: crate::fleet::inventory_cli::InventoryArgs,
    }
    let f = recovery_draft_fixture(b"abcdefgh", 3);
    let before = recovery_draft_body(&f.path);
    let stage = std::fs::read(&f.stage).unwrap();
    let row: crate::fleet::journal::Snapshot = serde_json::from_str(&before).unwrap();
    let digest: String = row
        .job()
        .digest()
        .unwrap()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    let deadline = row.job().deadline_ms;
    let issued = (deadline - 10).to_string();
    let owner = f.owner.to_string();
    let revision = f.revision.to_string();
    let lineage = options().lineage_id.to_string();
    let base = [
        "inventory",
        "--db",
        f.path.to_str().unwrap(),
        "--root",
        f.root.to_str().unwrap(),
    ];
    assert!(Cli::try_parse_from(base.into_iter().chain(["--retain-job-deadline"])).is_err());
    assert!(Cli::try_parse_from(base.into_iter().chain(["--bind-recovery-operation"])).is_err());
    let parsed = Cli::try_parse_from(base.into_iter().chain([
        "--recovery-draft",
        &digest,
        "--expected-owner",
        &owner,
        "--expected-revision",
        &revision,
        "--propose-next",
        "--lineage-id",
        &lineage,
        "--generation",
        "1",
        "--next-issued-at-ms",
        &issued,
        "--next-duration-ms",
        "7",
        "--retain-job-deadline",
        "--bind-recovery-operation",
    ]))
    .unwrap();
    let mut policy = Policy::new(vec![f.root.clone()], false).unwrap();
    policy.allow_transfers = false;
    let out = crate::fleet::inventory_cli::run(&crate::runtime::Runtime::new(policy), parsed.args)
        .unwrap();
    let proposal = &out["nextRecoveryProposal"];
    assert_eq!(proposal["authority"], false);
    assert_eq!(proposal["sourceRound"]["job"]["deadlineMs"], deadline);
    assert_eq!(
        proposal["sourceRound"]["recovery"]["retainJobDeadline"],
        true
    );
    assert_eq!(proposal["sourceRound"]["leaseMs"], 7);
    assert_eq!(
        proposal["sourceRound"]["job"]["idempotencyKey"],
        format!("resume-op-v1:{}:1", options().lineage_id.simple())
    );
    assert_eq!(recovery_draft_body(&f.path), before);
    assert_eq!(std::fs::read(&f.stage).unwrap(), stage);
}
#[test]
fn explicit_option_errors_and_prefix_budget_are_not_silently_normalized() {
    let ok = options();
    let mut bad = Vec::new();
    let mut x = ok;
    x.lineage_id = Uuid::nil();
    bad.push(x);
    let mut x = ok;
    x.generation = 0;
    bad.push(x);
    let mut x = ok;
    x.generation = i64::MAX as u64 + 1;
    bad.push(x);
    let mut x = ok;
    x.issued_at_ms = 0;
    bad.push(x);
    let mut x = ok;
    x.issued_at_ms = u64::MAX;
    bad.push(x);
    let mut x = ok;
    x.duration_ms = 0;
    bad.push(x);
    let mut x = ok;
    x.duration_ms = 300_001;
    bad.push(x);
    let mut x = ok;
    x.chunk_bytes = 0;
    bad.push(x);
    let mut x = ok;
    x.chunk_bytes = crate::fleet::protocol::MAX_DATA as u32 + 1;
    bad.push(x);
    let mut x = ok;
    x.max_prefix_bytes = (1u64 << 30) + 1;
    bad.push(x);
    for x in bad {
        assert!(x.validate().is_err());
    }
    let f = recovery_draft_fixture(b"abcdefgh", 3);
    let policy = Policy::new(vec![f.root.clone()], false).unwrap();
    let mut db = OwnerFence::acquire(&f.path)
        .unwrap()
        .open_connection()
        .unwrap();
    let observed = db
        .observe_recovery_draft(&f.key, &policy, Arc::default(), 8, f.owner, f.revision)
        .unwrap();
    let before = recovery_draft_body(&f.path);
    let mut x = ok;
    x.max_prefix_bytes = 2;
    assert!(propose_next(&observed, x).is_err());
    assert_eq!(recovery_draft_body(&f.path), before);
}

#[test]
fn target_owner_cannot_leak_into_source_or_relay_recovery_selection() {
    let f = recovery_draft_fixture(b"abcdefgh", 3);
    let policy = Policy::new(vec![f.root.clone()], false).unwrap();
    let mut db = OwnerFence::acquire(&f.path)
        .unwrap()
        .open_connection()
        .unwrap();
    let observed = db
        .observe_recovery_draft(&f.key, &policy, Arc::default(), 8, f.owner, f.revision)
        .unwrap();
    let value = propose_next(&observed, options()).unwrap().to_value();
    for name in ["sourceRound", "relayRound"] {
        let mut changed = value[name].clone();
        changed["recovery"]["stoppedOwner"] = json!(f.owner);
        changed["recovery"]["revision"] = json!(f.revision);
        let round: RoundFile = serde_json::from_value(changed).unwrap();
        let grant = round.materialize(LeaseProfile::SingleOwner).unwrap();
        assert!(round.recovery_condition(&grant).is_err());
    }
    let mut target = value["targetRound"].clone();
    target["recovery"]
        .as_object_mut()
        .unwrap()
        .remove("stoppedOwner");
    let round: RoundFile = serde_json::from_value(target).unwrap();
    let grant = round.materialize(LeaseProfile::SingleOwner).unwrap();
    assert!(round.recovery_condition(&grant).is_err());
}

#[test]
fn intent_changes_refuse_while_checkpoint_changes_require_a_different_condition_digest() {
    let f = recovery_draft_fixture(b"abcdefgh", 3);
    let policy = Policy::new(vec![f.root.clone()], false).unwrap();
    let mut db = OwnerFence::acquire(&f.path)
        .unwrap()
        .open_connection()
        .unwrap();
    let observed = db
        .observe_recovery_draft(&f.key, &policy, Arc::default(), 8, f.owner, f.revision)
        .unwrap();
    let value = propose_next(&observed, options()).unwrap().to_value();
    let mut changed = value["sourceRound"].clone();
    changed["job"]["sourcePath"] = json!(f.root.join("different.bin").to_str().unwrap());
    let round: RoundFile = serde_json::from_value(changed).unwrap();
    let grant = round.materialize(LeaseProfile::SingleOwner).unwrap();
    assert!(round.recovery_condition(&grant).is_err());
    let mut changed = value["sourceRound"].clone();
    changed["recovery"]["checkpoint"]["sha256"][0] = json!(0);
    let round: RoundFile = serde_json::from_value(changed).unwrap();
    let grant = round.materialize(LeaseProfile::SingleOwner).unwrap();
    let original: Vec<u8> = value["resumeConditionDigest"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_u64().unwrap() as u8)
        .collect();
    assert_ne!(
        round
            .recovery_condition(&grant)
            .unwrap()
            .unwrap()
            .digest()
            .to_vec(),
        original
    );
}

#[test]
fn repeated_preparation_mints_distinct_candidates_without_spending_source_generation() {
    let f = recovery_draft_fixture(b"abcdefgh", 3);
    let policy = Policy::new(vec![f.root.clone()], false).unwrap();
    let mut db = OwnerFence::acquire(&f.path)
        .unwrap()
        .open_connection()
        .unwrap();
    let observed = db
        .observe_recovery_draft(&f.key, &policy, Arc::default(), 8, f.owner, f.revision)
        .unwrap();
    let before = recovery_draft_body(&f.path);
    let mut chosen = options();
    chosen.generation = 3;
    let a = propose_next(&observed, chosen).unwrap();
    let b = propose_next(&observed, chosen).unwrap();
    assert_ne!(a.grant().digest(), b.grant().digest());
    assert_ne!(a.grant().job().transfer_id, b.grant().job().transfer_id);
    assert_ne!(
        a.grant().grant().binding.source_session,
        b.grant().grant().binding.source_session
    );
    assert_eq!(a.to_value()["sourceRound"]["recovery"]["generation"], 3);
    assert_eq!(a.to_value()["sourceLineageChecked"], false);
    assert_eq!(recovery_draft_body(&f.path), before);
}

#[test]
fn inventory_propose_next_uses_actual_observation_and_same_round_contract() {
    use clap::Parser;
    #[derive(Parser)]
    struct Cli {
        #[command(flatten)]
        args: crate::fleet::inventory_cli::InventoryArgs,
    }
    let f = recovery_draft_fixture(b"abcdefgh", 3);
    let before = recovery_draft_body(&f.path);
    let stage = std::fs::read(&f.stage).unwrap();
    let row: crate::fleet::journal::Snapshot = serde_json::from_str(&before).unwrap();
    let digest: String = row
        .job()
        .digest()
        .unwrap()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    let parsed = Cli::try_parse_from([
        "inventory",
        "--db",
        f.path.to_str().unwrap(),
        "--root",
        f.root.to_str().unwrap(),
        "--recovery-draft",
        &digest,
        "--expected-owner",
        &f.owner.to_string(),
        "--expected-revision",
        &f.revision.to_string(),
        "--propose-next",
        "--lineage-id",
        &options().lineage_id.to_string(),
        "--generation",
        "1",
        "--next-issued-at-ms",
        "100000",
        "--next-duration-ms",
        "300000",
    ])
    .unwrap();
    let mut policy = Policy::new(vec![f.root.clone()], false).unwrap();
    policy.allow_transfers = false;
    let runtime = crate::runtime::Runtime::new(policy);
    let out = crate::fleet::inventory_cli::run(&runtime, parsed.args).unwrap();
    assert_eq!(out["authority"], false);
    assert_eq!(out["recoveryDraft"]["newGrantIssued"], false);
    let value = &out["nextRecoveryProposal"];
    assert_eq!(value["authority"], false);
    assert_eq!(value["signaturesPresent"], false);
    assert_eq!(
        value["targetRound"]["recovery"]["checkpoint"],
        out["recoveryDraft"]["observation"]["checkpoint"]
    );
    let source: RoundFile = serde_json::from_value(value["sourceRound"].clone()).unwrap();
    let target: RoundFile = serde_json::from_value(value["targetRound"].clone()).unwrap();
    let a = source.materialize(LeaseProfile::SingleOwner).unwrap();
    let b = target.materialize(LeaseProfile::SingleOwner).unwrap();
    assert_eq!(a.digest(), b.digest());
    assert_eq!(
        source.recovery_condition(&a).unwrap().unwrap().digest(),
        target.recovery_condition(&b).unwrap().unwrap().digest()
    );
    assert_eq!(out["recordedBytes"], 8);
    assert_eq!(out["recordedSlots"], 1);
    assert_eq!(recovery_draft_body(&f.path), before);
    assert_eq!(std::fs::read(&f.stage).unwrap(), stage);
}
