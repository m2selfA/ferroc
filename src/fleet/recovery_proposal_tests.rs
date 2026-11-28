use super::*;
use crate::fleet::{
    job::LeaseProfile,
    recovery_proposal::{RecoveryProposalOptions, propose_next},
    setup_config::RoundFile,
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
