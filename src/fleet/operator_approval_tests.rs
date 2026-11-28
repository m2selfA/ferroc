use super::*;
use crate::fleet::local_rounds::tests::F;
use serde_json::{Value, json};
fn value(f: &F, id: Uuid) -> Value {
    let g = f.fresh(901);
    let raw = g.grant();
    let b = &raw.binding;
    json!({"version":1,"sourceDeviceId":"dev-a","targetDeviceId":"dev-b","clockUncertaintyMs":100,
        "round":{"id":id,"role":"source","job":g.job(),"sourceSession":b.source_session,
            "targetSession":b.target_session,"chunkBytes":raw.chunk_bytes,
            "issuedAtMs":raw.issued_at_ms,"leaseMs":raw.expires_at_ms-raw.issued_at_ms,
            "authorizationId":b.authorization_id,"keyEpoch":b.key_epoch}})
}
#[test]
fn review_is_read_only_and_keeps_exact_values_after_input_replacement() {
    let f = F::new();
    let id = Uuid::new_v4();
    let v = value(&f, id);
    let path = f.root.path().join("operator.json");
    std::fs::write(&path, serde_json::to_vec(&v).unwrap()).unwrap();
    let candidate = ApprovalCandidate::load(&path).unwrap();
    let summary = candidate.summary().clone();
    assert_eq!(summary.round_id, id);
    assert_eq!(summary.bytes_total, 3);
    assert_eq!(summary.role, RoleFile::Source);
    assert_eq!(summary.source_device_id, "dev-a");
    assert_eq!(summary.target_device_id, "dev-b");
    assert!(!Path::new(&summary.destination_path).exists());
    std::fs::write(&path, b"changed after operator review").unwrap();
    assert_eq!(candidate.summary(), &summary);
    assert!(
        f.source
            .fleet_tasks()
            .unwrap()
            .unwrap()
            .snapshots()
            .unwrap()
            .is_empty()
    );
}
#[test]
fn strict_description_rejects_version_label_clock_id_and_extra_authority_fields() {
    let f = F::new();
    let base = value(&f, Uuid::new_v4());
    for (field, v, expected) in [
        ("version", json!(2), "version"),
        ("sourceDeviceId", json!("not-source"), "labels"),
        ("targetDeviceId", json!("not-target"), "labels"),
        ("clockUncertaintyMs", json!(0), "uncertainty"),
        ("clockUncertaintyMs", json!(2001), "uncertainty"),
        (
            "identityStore",
            json!("peer supplied identity"),
            "unknown field",
        ),
        ("profile", json!("rotating"), "unknown field"),
        ("endpoint", json!("https://other.example"), "unknown field"),
    ] {
        let mut x = base.clone();
        x[field] = v;
        let error = ApprovalCandidate::decode(&serde_json::to_vec(&x).unwrap())
            .err()
            .expect("bad review accepted");
        assert!(
            format!("{error:#}").contains(expected),
            "{field}: {error:#}"
        );
    }
    let mut x = base;
    x["round"]["id"] = json!(Uuid::nil());
    let error = ApprovalCandidate::decode(&serde_json::to_vec(&x).unwrap())
        .err()
        .unwrap();
    assert!(error.to_string().contains("nil"));
}
#[test]
fn description_is_bounded_and_must_be_a_local_absolute_regular_file() {
    assert!(
        ApprovalCandidate::decode(&vec![b' '; 65537])
            .err()
            .unwrap()
            .to_string()
            .contains("64KiB")
    );
    assert!(
        ApprovalCandidate::load(Path::new("relative.json"))
            .err()
            .unwrap()
            .to_string()
            .contains("absolute")
    );
    let f = F::new();
    let p = f.root.path().join("huge.json");
    std::fs::write(&p, vec![b' '; 65537]).unwrap();
    assert!(
        ApprovalCandidate::load(&p)
            .err()
            .unwrap()
            .to_string()
            .contains("large")
    );
    assert!(
        ApprovalCandidate::load(f.root.path())
            .err()
            .unwrap()
            .to_string()
            .contains("regular")
    );
    #[cfg(windows)]
    assert!(
        ApprovalCandidate::load(Path::new(r"\\server\share\operator.json"))
            .err()
            .unwrap()
            .to_string()
            .contains("UNC")
    );
}
#[test]
fn draft_cards_reopen_with_one_exact_grant_and_no_approval() {
    let f = F::new();
    let id = Uuid::new_v4();
    let input = value(&f, id);
    let path = f.root.path().join("draft-input.json");
    let bytes = serde_json::to_vec(&input).unwrap();
    std::fs::write(&path, &bytes).unwrap();
    let original = ApprovalCandidate::load(&path).unwrap();
    let draft = draft_pair(&path).unwrap();
    assert_eq!(draft["authority"], false);
    assert_eq!(draft["requiresIndependentLocalApproval"], true);
    assert_eq!(draft["requiresSeparateRelayApproval"], true);
    assert_eq!(draft["grantDigest"], original.summary().grant_digest);
    for (key, role) in [
        ("sourceCard", RoleFile::Source),
        ("targetCard", RoleFile::Target),
    ] {
        let bytes = serde_json::to_vec_pretty(&draft[key]).unwrap();
        let reopened = ApprovalCandidate::decode(&bytes).unwrap();
        let mut expected = original.summary().clone();
        expected.role = role;
        assert_eq!(reopened.summary(), &expected);
        assert_eq!(reopened.grant.grant(), original.grant.grant());
        assert_eq!(reopened.grant.job(), original.grant.job());
    }
    let mut target = draft["targetCard"].clone();
    target["round"]["role"] = json!("source");
    assert_eq!(draft["sourceCard"], target);
    assert!(ApprovalCandidate::decode(&serde_json::to_vec(&draft).unwrap()).is_err());
    assert_eq!(std::fs::read(&path).unwrap(), bytes);
    assert!(f.a.local_round_registry().source(id).is_err());
    assert!(
        f.source
            .fleet_tasks()
            .unwrap()
            .unwrap()
            .snapshots()
            .unwrap()
            .is_empty()
    );
}

fn simple_request(f: &F) -> Value {
    json!({"version":1, "fleetId":f.base.job().fleet_id,
        "sourceDeviceId":"dev-a", "targetDeviceId":"dev-b",
        "sourcePath":f.base.job().source_path, "destinationPath":f.base.job().destination_path,
        "bytesTotal":3, "sha256":hex(&f.base.job().sha256), "idempotencyKey":"simple-request",
        "timeoutMs":120000, "clockUncertaintyMs":100})
}
#[test]
fn simple_request_handoffs_share_one_grant_without_admitting_any_role() {
    let f = F::new();
    let path = f.root.path().join("request.json");
    let input = serde_json::to_vec(&simple_request(&f)).unwrap();
    std::fs::write(&path, &input).unwrap();
    let draft = draft_request(&path).unwrap();
    assert_eq!(draft["authority"], false);
    assert_eq!(draft["sourceContentVerified"], false);
    let source =
        ApprovalCandidate::decode(&serde_json::to_vec(&draft["sourceCard"]).unwrap()).unwrap();
    let target =
        ApprovalCandidate::decode(&serde_json::to_vec(&draft["targetCard"]).unwrap()).unwrap();
    assert_eq!(source.grant.grant(), target.grant.grant());
    assert_eq!(source.grant.job(), target.grant.job());
    assert_eq!(source.summary().role, RoleFile::Source);
    assert_eq!(target.summary().role, RoleFile::Target);
    assert_eq!(draft["grantDigest"], source.summary().grant_digest);
    assert_eq!(
        draft["relayConfig"]["approvals"][0]["round"],
        draft["sourceCard"]["round"]
    );
    let route = f.root.path().join("routes.json");
    std::fs::write(&route, serde_json::to_vec(&draft["relayConfig"]).unwrap()).unwrap();
    super::super::route_control::ApprovedDataRoutes::load(&route).unwrap();
    let request: super::super::mcp_transfer::TransferRequest =
        serde_json::from_value(draft["sendFile"]["arguments"].clone()).unwrap();
    let mcp = f.source.fleet_mcp().unwrap().unwrap();
    assert!(mcp.send_file_request(request).is_err());
    assert!(mcp.task_table().snapshots().unwrap().is_empty());
    assert!(
        f.a.local_round_registry()
            .source(source.summary().round_id)
            .is_err()
    );
    assert!(!Path::new(&source.summary().destination_path).exists());
    assert_eq!(std::fs::read(&path).unwrap(), input);
    let next = draft_request(&path).unwrap();
    for field in [
        "id",
        "sourceSession",
        "targetSession",
        "authorizationId",
        "keyEpoch",
    ] {
        assert_ne!(
            draft["sourceCard"]["round"][field],
            next["sourceCard"]["round"][field]
        );
    }
    assert_ne!(
        draft["sourceCard"]["round"]["job"]["transferId"],
        next["sourceCard"]["round"]["job"]["transferId"]
    );
}
#[test]
fn simple_request_rejects_authority_fields_and_invalid_job_or_budget() {
    let f = F::new();
    let input = simple_request(&f);
    let path = f.root.path().join("request-rejected.json");
    for (field, value) in [
        ("version", json!(2)),
        ("fleetId", json!(Uuid::nil())),
        ("targetDeviceId", json!("dev-a")),
        ("sourcePath", json!("relative")),
        ("sha256", json!("00")),
        ("sha256", json!("z".repeat(64))),
        ("timeoutMs", json!(0)),
        ("timeoutMs", json!(300001)),
        ("clockUncertaintyMs", json!(0)),
        ("clockUncertaintyMs", json!(2001)),
        ("approved", json!(true)),
        ("authorizationId", json!(Uuid::new_v4())),
        ("sourceSession", json!(Uuid::new_v4())),
        ("overwrite", json!(true)),
        ("preImageSha256", json!("00".repeat(32))),
        ("idempotencyKey", json!("bad key")),
    ] {
        let mut bad = input.clone();
        bad[field] = value;
        std::fs::write(&path, serde_json::to_vec(&bad).unwrap()).unwrap();
        assert!(draft_request(&path).is_err(), "accepted invalid {field}");
    }
    let mut replacement = input;
    replacement["overwrite"] = json!(true);
    replacement["preImageSha256"] = json!("11".repeat(32));
    std::fs::write(&path, serde_json::to_vec(&replacement).unwrap()).unwrap();
    let draft = draft_request(&path).unwrap();
    let target =
        ApprovalCandidate::decode(&serde_json::to_vec(&draft["targetCard"]).unwrap()).unwrap();
    assert!(target.summary().overwrite);
    assert_eq!(
        target.summary().pre_image_sha256.as_deref(),
        Some("11".repeat(32).as_str())
    );
    assert!(
        f.source
            .fleet_mcp()
            .unwrap()
            .unwrap()
            .task_table()
            .snapshots()
            .unwrap()
            .is_empty()
    );
}

#[test]
fn description_cannot_turn_a_recovery_round_into_a_fresh_operator_approval() {
    let f = F::new();
    let mut x = value(&f, Uuid::new_v4());
    let old = &f.base;
    x["round"]["recovery"] = json!({"oldJob":old.job(),"checkpoint":{"version":1,"bytes":3,
        "sha256":old.job().sha256,"job_digest":old.job().digest().unwrap(),"grant_digest":old.digest(),
        "binding":old.grant().binding,"revision":3},"maxPrefixBytes":3});
    let error = ApprovalCandidate::decode(&serde_json::to_vec(&x).unwrap())
        .err()
        .unwrap();
    assert!(error.to_string().contains("fresh jobs"), "{error:#}");
}
