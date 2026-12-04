use super::*;
use crate::config::Policy;
use crate::fleet::{
    directory_observation::{ScanBudget, ScanDescriptor, ScanReply, read_observation},
    directory_plan::{self, EndpointExpectation, PlanConstraints},
    identity::make_directory,
    manifest_view::{ManifestPages, PageLimits},
};
use serde_json::json;
pub(crate) fn review(
    s: &Runtime,
    t: &Runtime,
    source: &Path,
    target: &Path,
    replace: bool,
) -> ReviewPlan {
    let observe = |rt: &Runtime, root: &Path, device: &str| {
        let rules = ScanRules::default();
        let obs = rt
            .scan_fleet_manifest(
                root,
                super::super::manifest_scan::ScanLimits::default(),
                &CancelToken::new(),
            )
            .unwrap();
        let desc = ScanDescriptor {
            device_id: device.into(),
            alias: "data".into(),
            root: root.to_str().unwrap().into(),
            exclusions: vec![],
            limits: ScanBudget::default(),
            files_hashed: obs.files_hashed(),
            bytes_hashed: obs.bytes_hashed(),
        };
        let pages = ManifestPages::observed(
            obs,
            PageLimits {
                max_json_bytes: 128 * 1024,
                ..PageLimits::default()
            },
        )
        .unwrap();
        let mut raw = vec![];
        let mut cursor = None;
        loop {
            let page = pages.page(cursor.as_deref()).unwrap();
            cursor = page.next_cursor.clone();
            raw.extend(serde_json::to_vec(&ScanReply::new(desc.clone(), page)).unwrap());
            raw.push(b'\n');
            if cursor.is_none() {
                break;
            }
        }
        let _ = rules;
        read_observation(std::io::Cursor::new(raw)).unwrap()
    };
    directory_plan::build(
        observe(s, source, "source-A"),
        observe(t, target, "target-B"),
        PlanConstraints {
            version: 1,
            source: EndpointExpectation {
                device_id: "source-A".into(),
                alias: "data".into(),
                root: source.to_str().unwrap().into(),
            },
            target: EndpointExpectation {
                device_id: "target-B".into(),
                alias: "data".into(),
                root: target.to_str().unwrap().into(),
            },
            quick: false,
            allow_replace: replace,
            max_selected_files: 4096,
            max_selected_bytes: 1024 * 1024,
        },
    )
    .unwrap()
}
pub(crate) fn local(device: &str, replace: bool) -> ApplyApproval {
    ApplyApproval {
        local_device_id: device.into(),
        allow_replace: replace,
        max_files: 4096,
        max_bytes: MAX_PLAN_BYTES,
    }
}
fn fixture() -> (tempfile::TempDir, Runtime, Runtime, PathBuf, PathBuf) {
    let tmp = tempfile::tempdir().unwrap();
    let s = tmp.path().join("source");
    let t = tmp.path().join("target");
    make_directory(&s).unwrap();
    make_directory(&t).unwrap();
    std::fs::write(s.join("a"), b"abc").unwrap();
    let sr = Runtime::new(Policy::new(vec![s.clone()], false).unwrap());
    let tr = Runtime::new(Policy::new(vec![t.clone()], false).unwrap());
    (tmp, sr, tr, s, t)
}
#[test]
fn stale_source_target_and_local_device_refuse_before_owner() {
    let (_tmp, sr, tr, s, t) = fixture();
    let p = review(&sr, &tr, &s, &t, false);
    let stop = CancelToken::new();
    assert!(
        sr.approve_fleet_directory_apply(
            &p,
            Direction::SourceToTarget,
            local("target-B", false),
            &stop
        )
        .is_err()
    );
    std::fs::write(s.join("a"), b"xyz").unwrap();
    assert!(
        sr.approve_fleet_directory_apply(
            &p,
            Direction::SourceToTarget,
            local("source-A", false),
            &stop
        )
        .is_err()
    );
    std::fs::write(t.join("a"), b"new").unwrap();
    assert!(
        tr.approve_fleet_directory_apply(
            &p,
            Direction::TargetToSource,
            local("target-B", false),
            &stop
        )
        .is_err()
    );
}
#[test]
fn both_local_replace_and_narrow_names_are_independent_requirements() {
    let (_tmp, sr, tr, s, t) = fixture();
    std::fs::write(t.join("a"), b"old").unwrap();
    let p = review(&sr, &tr, &s, &t, true);
    let stop = CancelToken::new();
    assert!(
        tr.approve_fleet_directory_apply(
            &p,
            Direction::TargetToSource,
            local("target-B", false),
            &stop
        )
        .is_err()
    );
    assert!(
        tr.approve_fleet_directory_apply(
            &p,
            Direction::TargetToSource,
            local("target-B", true),
            &stop
        )
        .is_ok()
    );
    std::fs::write(s.join("case"), b"case").unwrap();
    std::fs::write(t.join("CASE"), b"case").unwrap();
    let p = review(&sr, &tr, &s, &t, true);
    assert!(
        sr.approve_fleet_directory_apply(
            &p,
            Direction::SourceToTarget,
            local("source-A", true),
            &stop
        )
        .is_err()
    );
}
#[tokio::test]
async fn stop_and_root_replacement_cannot_reuse_idle_approval() {
    let (_tmp, sr, tr, s, t) = fixture();
    let p = review(&sr, &tr, &s, &t, false);
    let stop = CancelToken::new();
    let owner = sr
        .approve_fleet_directory_apply(
            &p,
            Direction::SourceToTarget,
            local("source-A", false),
            &stop,
        )
        .unwrap();
    sr.shutdown().await;
    assert!(owner.check_root(&stop).is_err());
    let target = tr
        .approve_fleet_directory_apply(
            &p,
            Direction::TargetToSource,
            local("target-B", false),
            &stop,
        )
        .unwrap();
    #[cfg(target_os = "linux")]
    {
        std::fs::rename(&t, t.with_extension("moved")).unwrap();
        make_directory(&t).unwrap();
        assert!(target.check_root(&stop).is_err());
    }
    #[cfg(windows)]
    {
        assert!(std::fs::rename(&t, t.with_extension("moved")).is_err());
    }
    drop(target);
}
fn template_for<'a>(s: &'a Path, t: &'a Path) -> SyncTemplate<'a> {
    SyncTemplate {
        fleet_id: uuid::Uuid::new_v4(),
        transfer_id: uuid::Uuid::new_v4(),
        source_device: super::super::protocol::device_digest("source-A").unwrap(),
        target_device: super::super::protocol::device_digest("target-B").unwrap(),
        source_root: s.to_str().unwrap(),
        target_root: t.to_str().unwrap(),
        deadline_ms: 60000,
        idempotency_prefix: "unit-run",
        chunk_bytes: 65536,
    }
}
#[tokio::test]
async fn changed_existing_or_new_target_refuses_before_preparation() {
    for replace in [false, true] {
        let (_tmp, sr, tr, s, t) = fixture();
        if replace {
            std::fs::write(t.join("a"), b"old").unwrap();
        }
        let p = review(&sr, &tr, &s, &t, replace);
        let token = CancelToken::new();
        let a = sr
            .approve_fleet_directory_apply(
                &p,
                Direction::SourceToTarget,
                local("source-A", replace),
                &token,
            )
            .unwrap();
        let b = tr
            .approve_fleet_directory_apply(
                &p,
                Direction::TargetToSource,
                local("target-B", replace),
                &token,
            )
            .unwrap();
        let mut run = DirectoryRun::new(&p, a, b, &template_for(&s, &t), 8).unwrap();
        std::fs::write(t.join("a"), b"new").unwrap();
        let status = run
            .run_next_batch(&token, |_, _| async {
                panic!("target drift must refuse before preparation")
            })
            .await
            .unwrap();
        assert_eq!(status.state, super::super::sync_run::RunState::Blocked);
        assert_eq!(status.settled, 0);
        assert_eq!(
            run.ledger().retry_disposition(),
            Some(super::super::sync_run::RetryDisposition::FreshApproval)
        );
        assert_eq!(std::fs::read(t.join("a")).unwrap(), b"new");

        // The old endpoint/ledger is terminal. A retry starts from a fresh
        // local observation and fresh endpoint approvals; it never reopens
        // the failed run or reuses its consumed owner.
        drop(run);
        let fresh = review(&sr, &tr, &s, &t, replace);
        assert_eq!(fresh.details["selectedFiles"].as_u64(), Some(1));
        if !replace {
            // The fresh observation is blocked because the destination now
            // exists. Add-only approval must reject before an endpoint exists.
            assert!(
                sr.approve_fleet_directory_apply(
                    &fresh,
                    Direction::SourceToTarget,
                    local("source-A", false),
                    &token,
                )
                .is_err()
            );
            assert!(
                tr.approve_fleet_directory_apply(
                    &fresh,
                    Direction::TargetToSource,
                    local("target-B", false),
                    &token,
                )
                .is_err()
            );
        } else {
            let fresh_a = sr
                .approve_fleet_directory_apply(
                    &fresh,
                    Direction::SourceToTarget,
                    local("source-A", true),
                    &token,
                )
                .unwrap();
            let fresh_b = tr
                .approve_fleet_directory_apply(
                    &fresh,
                    Direction::TargetToSource,
                    local("target-B", true),
                    &token,
                )
                .unwrap();
            // A fresh target observation supplies the new pre-image for a
            // replacement attempt. It is a new endpoint/plan, never a revival.
            let fresh_run = DirectoryRun::new(&fresh, fresh_a, fresh_b, &template_for(&s, &t), 8);
            assert!(fresh_run.is_ok());
        }
    }
}
#[tokio::test]
async fn cancellation_before_and_during_preparation_is_terminal() {
    for during in [false, true] {
        let (_tmp, sr, tr, s, t) = fixture();
        let p = review(&sr, &tr, &s, &t, false);
        let token = CancelToken::new();
        let a = sr
            .approve_fleet_directory_apply(
                &p,
                Direction::SourceToTarget,
                local("source-A", false),
                &token,
            )
            .unwrap();
        let b = tr
            .approve_fleet_directory_apply(
                &p,
                Direction::TargetToSource,
                local("target-B", false),
                &token,
            )
            .unwrap();
        let mut run = DirectoryRun::new(&p, a, b, &template_for(&s, &t), 8).unwrap();
        if !during {
            token.cancel();
        }
        let status = run
            .run_next_batch(&token, |_, _| {
                assert!(during);
                token.cancel();
                async { std::future::pending::<Result<PreparedFile<'_>>>().await }
            })
            .await
            .unwrap();
        assert_eq!(status.state, super::super::sync_run::RunState::Cancelled);
        assert!(
            run.run_next_batch(&CancelToken::new(), |_, _| async {
                panic!("cancelled run cannot restart")
            })
            .await
            .is_err()
        );
        assert_eq!(std::fs::read_dir(&t).unwrap().count(), 0);
    }
}
#[test]
fn limits_quick_conflicts_and_wrong_plan_binding_refuse() {
    let (_tmp, sr, tr, s, t) = fixture();
    let mut p = review(&sr, &tr, &s, &t, false);
    let token = CancelToken::new();
    for a in [
        ApplyApproval {
            max_files: 0,
            ..local("source-A", false)
        },
        ApplyApproval {
            max_files: 4097,
            ..local("source-A", false)
        },
        ApplyApproval {
            max_bytes: 2,
            ..local("source-A", false)
        },
        ApplyApproval {
            max_bytes: MAX_PLAN_BYTES + 1,
            ..local("source-A", false)
        },
    ] {
        assert!(
            sr.approve_fleet_directory_apply(&p, Direction::SourceToTarget, a, &token)
                .is_err()
        );
    }
    p.constraints.quick = true;
    assert!(
        sr.approve_fleet_directory_apply(
            &p,
            Direction::SourceToTarget,
            local("source-A", false),
            &token
        )
        .is_err()
    );
    p.constraints.quick = false;
    let a = sr
        .approve_fleet_directory_apply(
            &p,
            Direction::SourceToTarget,
            local("source-A", false),
            &token,
        )
        .unwrap();
    let b = tr
        .approve_fleet_directory_apply(
            &p,
            Direction::TargetToSource,
            local("target-B", false),
            &token,
        )
        .unwrap();
    let new = review(&sr, &tr, &s, &t, false);
    assert_ne!(p.id(), new.id());
    assert!(DirectoryRun::new(&new, a, b, &template_for(&s, &t), 8).is_err());
}

#[test]
fn review_json_is_unchanged_and_does_not_serialize_approvals() {
    let (_tmp, sr, tr, s, t) = fixture();
    let p = review(&sr, &tr, &s, &t, false);
    let v = serde_json::to_value(&p).unwrap();
    assert_eq!(v.as_object().unwrap().len(), 2);
    assert_eq!(v["details"]["applySupported"], false);
    assert_eq!(v["details"]["authorization"], false);
    assert_eq!(v["details"]["constraints"]["allowReplace"], json!(false));
}
