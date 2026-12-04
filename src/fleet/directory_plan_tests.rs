use super::*;
use crate::fleet::{
    directory_observation::{ScanBudget, ScanDescriptor, ScanReply},
    manifest::{EntryKind, Manifest, ManifestEntry, ManifestLimits},
    manifest_view::{ManifestPages, PageLimits, ScanRules},
};
use std::io::Cursor;
pub(crate) fn stream(device: &str, root: &str, entries: Vec<ManifestEntry>) -> Vec<Value> {
    let m = Manifest::new(entries, ManifestLimits::default()).unwrap();
    let mut files = 0;
    let mut bytes = 0;
    for (_, e) in m.entries() {
        if let EntryKind::File { size, .. } = e {
            files += 1;
            bytes += size;
        }
    }
    let pages = ManifestPages::new(
        m,
        &ScanRules::default(),
        PageLimits {
            max_entries: 1,
            ..PageLimits::default()
        },
    )
    .unwrap();
    let desc = ScanDescriptor {
        device_id: device.into(),
        alias: "data".into(),
        root: root.into(),
        exclusions: vec![],
        limits: ScanBudget {
            page_entries: 1,
            page_bytes: 128 * 1024,
            ..ScanBudget::default()
        },
        files_hashed: files,
        bytes_hashed: bytes,
    };
    let mut out = vec![];
    let mut cursor = None;
    loop {
        let page = pages.page(cursor.as_deref()).unwrap();
        cursor = page.next_cursor.clone();
        let mut v = serde_json::to_value(ScanReply::new(desc.clone(), page)).unwrap();
        v["page"]["consistency"] = json!("readSequence");
        out.push(v);
        if cursor.is_none() {
            break;
        }
    }
    out
}
fn import(v: &[Value]) -> Result<ImportedObservation> {
    let mut b = vec![];
    for x in v {
        b.extend(serde_json::to_vec(x)?);
        b.push(b'\n');
    }
    read_observation(Cursor::new(b))
}
fn file(p: &str, c: u8) -> ManifestEntry {
    ManifestEntry {
        path: p.into(),
        kind: EntryKind::File {
            size: 3,
            mtime_ns: 100,
            sha256: Some([c; 32]),
        },
    }
}
fn constraints() -> PlanConstraints {
    PlanConstraints {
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
        allow_replace: false,
        max_selected_files: 10,
        max_selected_bytes: 100,
    }
}
#[test]
fn full_pages_bind_both_manifests_limits_and_target_preimage() {
    let a = stream("source", "/source", vec![file("a", 1), file("b", 3)]);
    let b = stream("target", "/target", vec![file("a", 2), file("retained", 8)]);
    let p = build(import(&a).unwrap(), import(&b).unwrap(), constraints()).unwrap();
    let v = serde_json::to_value(&p).unwrap();
    assert!(v["details"]["blocked"].as_bool().unwrap());
    assert_eq!(
        v["details"]["preconditions"][0]["observedTarget"]["sha256"],
        json!(([2; 32]))
    );
    assert_eq!(
        v["details"]["diff"]["retained_target_only"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(v["details"]["authorization"], false);
    assert_eq!(v["details"]["applySupported"], false);
    assert_eq!(
        p.id(),
        build(import(&a).unwrap(), import(&b).unwrap(), constraints())
            .unwrap()
            .id()
    );
    let mut limits = constraints();
    limits.allow_replace = true;
    assert_ne!(
        p.id(),
        build(import(&a).unwrap(), import(&b).unwrap(), limits)
            .unwrap()
            .id()
    );
}
#[test]
fn truncated_reordered_duplicate_substituted_and_unsupported_pages_refuse() {
    let a = stream("source", "/source", vec![file("a", 1), file("b", 2)]);
    assert!(import(&a[..1]).is_err());
    let mut bad = a.clone();
    bad.reverse();
    assert!(import(&bad).is_err());
    let mut bad = a.clone();
    bad.insert(1, bad[0].clone());
    assert!(import(&bad).is_err());
    let mut bad = a.clone();
    bad[1]["descriptor"]["root"] = json!("/substitute");
    assert!(import(&bad).is_err());
    let mut bad = a.clone();
    bad[1]["page"]["entries"][0]["kind"]["size"] = json!(1);
    assert!(import(&bad).is_err());
    let mut bad = a.clone();
    bad[0]["authorization"] = json!(true);
    assert!(import(&bad).is_err());
    let mut bad = a.clone();
    bad[0]["page"]["consistency"] = json!("snapshot");
    assert!(import(&bad).is_err());
    let mut bad = a.clone();
    bad[1]["page"]["scanId"] = json!(uuid::Uuid::new_v4());
    assert!(import(&bad).is_err());
    let mut bad = a.clone();
    bad[1]["page"]["rulesDigest"] = json!(([0; 32]));
    assert!(import(&bad).is_err());
}
#[test]
fn declared_page_path_and_cursor_bounds_are_checked_before_plan() {
    let entries = vec![file(&"x".repeat(400), 1), file("z", 2)];
    let original = stream("source", "/source", entries);
    let mut changed = original.clone();
    changed[0]["descriptor"]["limits"]["pageBytes"] = json!(512);
    assert!(
        import(&changed)
            .unwrap_err()
            .to_string()
            .contains("page exceeds")
    );
    let mut changed = original.clone();
    changed[0]["descriptor"]["limits"]["maxPathBytes"] = json!(16);
    assert!(
        import(&changed)
            .unwrap_err()
            .to_string()
            .contains("path budget")
    );
    let mut changed = original;
    changed[0]["page"]["nextCursor"] = json!("00".repeat(40));
    assert!(
        import(&changed)
            .unwrap_err()
            .to_string()
            .contains("cursor offset")
    );
}

#[test]
fn empty_stream_is_not_empty_directory_and_complete_empty_is_valid() {
    assert!(import(&[]).is_err());
    let a = stream("source", "/source", vec![]);
    let b = stream("target", "/target", vec![]);
    let plan = build(import(&a).unwrap(), import(&b).unwrap(), constraints()).unwrap();
    assert_eq!(
        serde_json::to_value(plan).unwrap()["details"]["selectedFiles"],
        0
    );
    let bytes = serde_json::to_vec(&a[0]).unwrap();
    assert!(read_observation(Cursor::new(bytes)).is_err());
    assert!(
        read_observation(Cursor::new(vec![
            b' ';
            crate::fleet::directory_observation::MAX_RECORD
                + 2
        ]))
        .is_err()
    );
}
#[test]
fn endpoint_drift_budget_and_conflicts_remain_review_only() {
    let a = stream("source", "/source", vec![file("a", 1)]);
    let b = stream(
        "target",
        "/target",
        vec![ManifestEntry {
            path: "a".into(),
            kind: EntryKind::Directory,
        }],
    );
    let plan = build(import(&a).unwrap(), import(&b).unwrap(), constraints()).unwrap();
    assert_eq!(
        serde_json::to_value(plan).unwrap()["details"]["blocked"],
        true
    );
    let mut drift = constraints();
    drift.target.device_id = "other".into();
    assert!(build(import(&a).unwrap(), import(&b).unwrap(), drift).is_err());
    let empty = stream("target", "/target", vec![]);
    let mut limit = constraints();
    limit.max_selected_bytes = 2;
    assert!(build(import(&a).unwrap(), import(&empty).unwrap(), limit).is_err());
}
#[test]
fn explicit_quick_remains_heuristic_and_changes_plan_identity() {
    let a = stream("source", "/source", vec![file("a", 1)]);
    let b = stream("target", "/target", vec![file("a", 2)]);
    let p = build(import(&a).unwrap(), import(&b).unwrap(), constraints()).unwrap();
    let mut c = constraints();
    c.quick = true;
    let q = build(import(&a).unwrap(), import(&b).unwrap(), c).unwrap();
    assert_ne!(p.id(), q.id());
    assert_eq!(
        serde_json::to_value(q).unwrap()["details"]["selectedFiles"],
        0
    );
}
