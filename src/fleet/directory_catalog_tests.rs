use super::*;
use crate::fleet::{
    directory_plan::EndpointExpectation,
    directory_plan::tests::stream,
    manifest::{EntryKind, ManifestEntry},
};
#[test]
fn catalog_mtime_policy_is_bound_to_the_original_job_and_grant() {
    use crate::fleet::file_mtime::FileMtimePolicy;
    let (s, t, c, mut opts) = fixture(2, false);
    let policy = FileMtimePolicy::RoundDown { quantum_ns: 100 };
    opts.file_mtime = Some(policy);
    let catalog = DirectoryCatalog::draft(s.clone(), t.clone(), c.clone(), opts.clone()).unwrap();
    let raw = catalog.to_bytes().unwrap();
    let job = catalog.member(0).unwrap().1;
    assert_ne!(job.job().transfer_id, catalog.run_id());
    assert_eq!(
        job.job().transfer_id,
        catalog.template().unwrap().transfer_id
    );
    assert_eq!(
        catalog.summary()["fileMtime"],
        serde_json::json!({"mode":"roundDown","quantumNs":100})
    );
    for changed in [
        None,
        Some(FileMtimePolicy::Exact),
        Some(FileMtimePolicy::RoundDown { quantum_ns: 200 }),
    ] {
        let mut file: File = serde_json::from_slice(&raw).unwrap();
        file.body.options.file_mtime = changed;
        file.catalog_id = digest(&file.body).unwrap();
        let err = DirectoryCatalog::from_bytes(&serde_json::to_vec(&file).unwrap())
            .err()
            .unwrap();
        assert!(
            err.to_string().contains("catalog job order/digest differs"),
            "{err:#}"
        );
    }
    opts.file_mtime = Some(FileMtimePolicy::RoundDown { quantum_ns: 0 });
    assert!(DirectoryCatalog::draft(s, t, c, opts).is_err());
    assert_eq!(
        DirectoryCatalog::from_bytes(&raw)
            .unwrap()
            .to_bytes()
            .unwrap(),
        raw
    );
}

fn lines(v: &[serde_json::Value]) -> Vec<u8> {
    let mut out = vec![];
    for item in v {
        out.extend(serde_json::to_vec(item).unwrap());
        out.push(b'\n');
    }
    out
}
fn file(path: &str, byte: u8) -> ManifestEntry {
    ManifestEntry {
        path: path.into(),
        kind: EntryKind::File {
            size: 3,
            mtime_ns: 1,
            sha256: Some([byte; 32]),
        },
    }
}
fn fixture(n: usize, replace: bool) -> (Vec<u8>, Vec<u8>, PlanConstraints, DraftOptions) {
    let a = (0..n).map(|i| file(&format!("f{i:04}.bin"), 7)).collect();
    let b = if replace {
        vec![file("f0000.bin", 8), file("retained.bin", 9)]
    } else {
        vec![]
    };
    let constraints = PlanConstraints {
        version: 1,
        source: EndpointExpectation {
            device_id: "source".into(),
            alias: "data".into(),
            root: "/source".into(),
        },
        target: EndpointExpectation {
            device_id: "target".into(),
            alias: "data".into(),
            root: "/target".into(),
        },
        quick: false,
        allow_replace: replace,
        max_selected_files: 4096,
        max_selected_bytes: 1024 * 1024,
    };
    let opts = DraftOptions {
        fleet_id: Uuid::new_v4(),
        issued_at_ms: 100,
        deadline_ms: 60000,
        idempotency_prefix: "catalog-test".into(),
        chunk_bytes: 65536,
        clock_uncertainty_ms: 1,
        task_timeout_ms: 30000,
        create_missing_directories: false,
        file_mtime: None,
        directory_mtime: None,
    };
    (
        lines(&stream("source", "/source", a)),
        lines(&stream("target", "/target", b)),
        constraints,
        opts,
    )
}
#[test]
fn fixed_catalog_rebuilds_sixtyfive_same_bilateral_grants_without_live_time() {
    let (s, t, c, o) = fixture(65, true);
    let catalog = DirectoryCatalog::draft(s, t, c, o).unwrap();
    let raw = catalog.to_bytes().unwrap();
    let parsed = DirectoryCatalog::from_bytes(&raw).unwrap();
    assert_eq!(parsed.id(), catalog.id());
    assert_eq!(parsed.plan().files().len(), 65);
    assert_eq!(parsed.plan().retained_target_only(), 1);
    for i in 0..65 {
        let (a, ga) = catalog.member(i).unwrap();
        let (b, gb) = parsed.member(i).unwrap();
        assert_eq!(a, b);
        assert_eq!(ga.digest(), gb.digest());
        let ra: RoundFile =
            serde_json::from_value(parsed.role_round(i, RoleFile::Source).unwrap()).unwrap();
        let rb: RoundFile =
            serde_json::from_value(parsed.role_round(i, RoleFile::Target).unwrap()).unwrap();
        assert_eq!(
            ra.materialize(LeaseProfile::SingleOwner).unwrap().digest(),
            rb.materialize(LeaseProfile::SingleOwner).unwrap().digest()
        );
        assert_eq!(ga.grant().issued_at_ms, 100);
        assert_eq!(ga.grant().expires_at_ms, 60000);
    }
    assert!(parsed.plan().files()[0].job().overwrite);
    assert_eq!(
        parsed.plan().files()[0].job().pre_image_sha256,
        Some([8; 32])
    );
    assert!(!parsed.plan().files()[1].job().overwrite);
    assert_eq!(parsed.summary()["authority"], false);
    assert_eq!(parsed.summary()["contentObservedNow"], false);
    let legacy: serde_json::Value = serde_json::from_slice(&raw).unwrap();
    assert!(
        legacy["body"]["options"]
            .get("createMissingDirectories")
            .is_none()
    );
    assert_eq!(parsed.to_bytes().unwrap(), raw);
}
#[test]
fn recomputed_checksum_cannot_hide_job_order_identity_or_grant_substitution() {
    let (s, t, c, o) = fixture(2, false);
    let cat = DirectoryCatalog::draft(s, t, c, o).unwrap();
    let raw = cat.to_bytes().unwrap();
    for kind in 0..7 {
        let mut f: File = serde_json::from_slice(&raw).unwrap();
        match kind {
            0 => f.body.rounds.swap(0, 1),
            1 => f.body.rounds[0].job_digest[0] ^= 1,
            2 => f.body.rounds[0].source_session = f.body.rounds[0].target_session,
            3 => f.body.rounds[1].round_id = f.body.rounds[0].round_id,
            4 => {
                f.body.rounds.pop();
            }
            5 => f.body.rounds[0].grant_digest[0] ^= 1,
            6 => f.body.options.deadline_ms += 1,
            _ => unreachable!(),
        };
        f.catalog_id = digest(&f.body).unwrap();
        assert!(
            DirectoryCatalog::from_bytes(&serde_json::to_vec(&f).unwrap()).is_err(),
            "mutation {kind}"
        );
    }
}
#[test]
fn missing_or_tampered_observation_wrong_plan_authority_profile_and_extra_fields_refuse() {
    let (s, t, c, o) = fixture(2, false);
    let cat = DirectoryCatalog::draft(s, t, c, o).unwrap();
    let raw = cat.to_bytes().unwrap();
    for kind in 0..6 {
        let mut value: serde_json::Value = serde_json::from_slice(&raw).unwrap();
        match kind {
            0 => {
                value["body"]["sourceObservation"] = serde_json::json!(
                    value["body"]["sourceObservation"]
                        .as_str()
                        .unwrap()
                        .lines()
                        .next()
                        .unwrap()
                        .to_owned()
                        + "\n"
                )
            }
            1 => value["body"]["planId"] = serde_json::json!("plan-wrong"),
            2 => value["body"]["authority"] = serde_json::json!(true),
            3 => value["body"]["profile"] = serde_json::json!("rotating"),
            4 => value["body"]["permit"] = serde_json::json!(true),
            5 => value["catalogId"] = serde_json::json!("catalog-wrong"),
            _ => unreachable!(),
        };
        assert!(
            DirectoryCatalog::from_bytes(&serde_json::to_vec(&value).unwrap()).is_err(),
            "case {kind}"
        );
    }
}
#[test]
fn empty_catalog_has_no_members_and_fresh_run_ids_do_not_replay() {
    let (s, t, c, o) = fixture(0, false);
    let a = DirectoryCatalog::draft(s.clone(), t.clone(), c.clone(), o.clone()).unwrap();
    let b = DirectoryCatalog::draft(s, t, c, o).unwrap();
    assert_eq!(a.review().id(), b.review().id());
    assert_ne!(a.run_id(), b.run_id());
    assert_ne!(a.id(), b.id());
    assert!(a.plan().files().is_empty());
    assert!(a.member(0).is_err());
    assert!(
        DirectoryCatalog::from_bytes(&a.to_bytes().unwrap())
            .unwrap()
            .plan()
            .files()
            .is_empty()
    );
}
#[test]
fn draft_quick_conflict_clock_chunk_budget_and_missing_parent_are_closed() {
    let (s, t, c, o) = fixture(1, false);
    assert!(DirectoryCatalog::draft(s.clone(), t.clone(), c.clone(), o.clone()).is_ok());
    for kind in 0..6 {
        let mut c = c.clone();
        let mut o = o.clone();
        match kind {
            0 => c.quick = true,
            1 => o.chunk_bytes = 65537,
            2 => o.task_timeout_ms = 300001,
            3 => o.deadline_ms = o.issued_at_ms + 1,
            4 => o.clock_uncertainty_ms = 0,
            5 => o.idempotency_prefix = "bad/".into(),
            _ => unreachable!(),
        };
        assert!(DirectoryCatalog::draft(s.clone(), t.clone(), c, o).is_err());
    }
    let nested = lines(&stream(
        "source",
        "/source",
        vec![
            ManifestEntry {
                path: "new".into(),
                kind: EntryKind::Directory,
            },
            file("new/f.bin", 7),
        ],
    ));
    assert!(DirectoryCatalog::draft(nested.clone(), t.clone(), c.clone(), o.clone()).is_err());
    let mut enabled = o;
    enabled.create_missing_directories = true;
    let catalog = DirectoryCatalog::draft(nested, t, c, enabled).unwrap();
    assert_eq!(catalog.plan().directories(), ["new"]);
    assert_eq!(
        catalog.summary()["plannedDirectories"],
        serde_json::json!(["new"])
    );
    let mut file: File = serde_json::from_slice(&catalog.to_bytes().unwrap()).unwrap();
    file.body.options.create_missing_directories = false;
    file.catalog_id = digest(&file.body).unwrap();
    assert!(DirectoryCatalog::from_bytes(&serde_json::to_vec(&file).unwrap()).is_err());
}
#[test]
#[ignore = "explicit same-source stock CLI via FERROC_TEST_BINARY"]
fn actual_cli_draft_and_review_create_no_database() {
    let binary = std::path::PathBuf::from(
        std::env::var_os("FERROC_TEST_BINARY").expect("explicit same-source CLI required"),
    );
    let root = tempfile::tempdir().unwrap();
    let (s, t, c, o) = fixture(2, true);
    let path = |n: &str| root.path().join(n);
    std::fs::write(path("source.ndjson"), s).unwrap();
    std::fs::write(path("target.ndjson"), t).unwrap();
    std::fs::write(path("limits.json"), serde_json::to_vec(&c).unwrap()).unwrap();
    std::fs::write(path("options.json"), serde_json::to_vec(&o).unwrap()).unwrap();
    let call = std::process::Command::new(&binary)
        .args([
            "fleet-dir",
            "draft",
            "--source-observation",
            path("source.ndjson").to_str().unwrap(),
            "--target-observation",
            path("target.ndjson").to_str().unwrap(),
            "--constraints",
            path("limits.json").to_str().unwrap(),
            "--options",
            path("options.json").to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        call.status.success(),
        "{}",
        String::from_utf8_lossy(&call.stderr)
    );
    let parsed = DirectoryCatalog::from_bytes(&call.stdout).unwrap();
    std::fs::write(path("catalog.json"), &call.stdout).unwrap();
    let q = std::process::Command::new(&binary)
        .args([
            "fleet-dir",
            "review",
            "--catalog",
            path("catalog.json").to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(q.status.success(), "{}", String::from_utf8_lossy(&q.stderr));
    let summary: serde_json::Value = serde_json::from_slice(&q.stdout).unwrap();
    assert_eq!(summary, parsed.summary());
    let before = std::fs::read(path("source.ndjson")).unwrap();
    let mut bad: serde_json::Value = serde_json::from_slice(&call.stdout).unwrap();
    bad["body"]["authority"] = serde_json::json!(true);
    std::fs::write(path("bad.json"), serde_json::to_vec(&bad).unwrap()).unwrap();
    let bad = std::process::Command::new(&binary)
        .args([
            "fleet-dir",
            "review",
            "--catalog",
            path("bad.json").to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(!bad.status.success());
    assert!(bad.stdout.is_empty());
    let mut invalid = o;
    invalid.task_timeout_ms = 300001;
    std::fs::write(path("options.json"), serde_json::to_vec(&invalid).unwrap()).unwrap();
    let bad = std::process::Command::new(&binary)
        .args([
            "fleet-dir",
            "draft",
            "--source-observation",
            path("source.ndjson").to_str().unwrap(),
            "--target-observation",
            path("target.ndjson").to_str().unwrap(),
            "--constraints",
            path("limits.json").to_str().unwrap(),
            "--options",
            path("options.json").to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(!bad.status.success());
    assert!(bad.stdout.is_empty());
    assert_eq!(std::fs::read(path("source.ndjson")).unwrap(), before);
    assert!(!root.path().join("host.db").exists());
}
