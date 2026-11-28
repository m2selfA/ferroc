use super::*;
use crate::{
    config::Policy,
    fleet::{local_rounds::tests::F, setup_config::RoleFile},
};
use serde_json::json;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use uuid::Uuid;
fn state(runtime: &Arc<crate::runtime::Runtime>) -> Arc<Mutex<State>> {
    Arc::new(Mutex::new(State {
        phase: Phase::Running,
        detail: String::new(),
        endpoint: None,
        token: None,
        network: "direct".into(),
        relay: "online".into(),
        http: None,
        fleet_runtime: Arc::downgrade(runtime),
        fleet_approval: None,
        fleet_approval_notice: String::new(),
    }))
}
#[tokio::test]
async fn native_gui_review_never_registers_until_exact_review_id_is_confirmed() {
    let f = F::new();
    let (backend, _outbox, _scope, mut commands) = f.bind(true);
    let state = state(&f.source);
    let mut controller = approval::Controller::default();
    let grant = f.fresh(991);
    let binding = grant.grant().binding.clone();
    let id = Uuid::new_v4();
    let file = f.root.path().join("operator-review.json");
    let value = json!({"version":1,"sourceDeviceId":"dev-a","targetDeviceId":"dev-b","clockUncertaintyMs":100,"round":{"id":id,"role":"source","job":grant.job(),"sourceSession":binding.source_session,"targetSession":binding.target_session,"chunkBytes":grant.grant().chunk_bytes,"issuedAtMs":grant.grant().issued_at_ms,"leaseMs":grant.grant().expires_at_ms-grant.grant().issued_at_ms,"authorizationId":binding.authorization_id,"keyEpoch":binding.key_epoch}});
    std::fs::write(&file, serde_json::to_vec(&value).unwrap()).unwrap();
    controller
        .handle(&f.source, &state, approval::Request::Review(file.clone()))
        .await;
    let view = state.lock().unwrap().fleet_approval.clone().unwrap();
    assert_eq!(view.phase, FleetApprovalPhase::Ready);
    assert_eq!(view.summary.bytes_total, 3);
    assert_eq!(view.summary.role, RoleFile::Source);
    let mcp = f.source.fleet_mcp().unwrap().unwrap();
    assert!(
        !f.source
            .tools_for()
            .unwrap()
            .iter()
            .any(|tool| tool.name.contains("approve"))
    );
    assert!(
        mcp.send_file_request(crate::fleet::mcp_transfer::TransferRequest {
            source_device_id: "dev-a".into(),
            target_device_id: "dev-b".into(),
            source_path: grant.job().source_path.clone(),
            destination_path: grant.job().destination_path.clone(),
            idempotency_key: grant.job().idempotency_key.clone(),
            timeout_ms: Some(30000)
        })
        .is_err()
    );
    assert!(mcp.task_table().snapshots().unwrap().is_empty());
    std::fs::write(&file, b"modified after review").unwrap();
    controller
        .handle(
            &f.source,
            &state,
            approval::Request::Confirm(Uuid::new_v4()),
        )
        .await;
    assert_eq!(
        state.lock().unwrap().fleet_approval.as_ref().unwrap().phase,
        FleetApprovalPhase::Ready
    );
    assert!(mcp.task_table().snapshots().unwrap().is_empty());
    controller
        .handle(
            &f.source,
            &state,
            approval::Request::Confirm(view.review_id),
        )
        .await;
    assert_eq!(
        state.lock().unwrap().fleet_approval.as_ref().unwrap().phase,
        FleetApprovalPhase::Activating
    );
    let command = tokio::time::timeout(Duration::from_secs(3), commands.recv())
        .await
        .unwrap()
        .unwrap();
    let approved = command.approval(&f.source).unwrap();
    assert_eq!(approved.proposal.digest(), grant.digest());
    assert!(command.finish(
        &f.source,
        Ok(crate::fleet::local_rounds::LocalRoundActivation::SourceSelectable)
    ));
    let (id, phase) = controller.wait().await.unwrap();
    assert_eq!(id, view.review_id);
    approval::completed(&state, id, phase);
    assert_eq!(phase, FleetApprovalPhase::SourceSelectable);
    let task = mcp
        .send_file_request(crate::fleet::mcp_transfer::TransferRequest {
            source_device_id: "dev-a".into(),
            target_device_id: "dev-b".into(),
            source_path: grant.job().source_path.clone(),
            destination_path: grant.job().destination_path.clone(),
            idempotency_key: grant.job().idempotency_key.clone(),
            timeout_ms: Some(30000),
        })
        .unwrap();
    assert!(mcp.cancel(task).unwrap());
    controller.stop().await;
    backend.shutdown().await.unwrap();
    f.source.shutdown_fleet_host().await.unwrap();
}
#[tokio::test]
async fn native_gui_stale_review_scope_cannot_admit_after_reconnect() {
    let f = F::new();
    let (backend, _outbox, mut old_scope, _commands) = f.bind(true);
    let state = state(&f.source);
    let mut controller = approval::Controller::default();
    let grant = f.fresh(992);
    let binding = grant.grant().binding.clone();
    let id = Uuid::new_v4();
    let file = f.root.path().join("stale-review.json");
    let value = json!({"version":1,"sourceDeviceId":"dev-a","targetDeviceId":"dev-b","clockUncertaintyMs":100,"round":{"id":id,"role":"source","job":grant.job(),"sourceSession":binding.source_session,"targetSession":binding.target_session,"chunkBytes":grant.grant().chunk_bytes,"issuedAtMs":grant.grant().issued_at_ms,"leaseMs":grant.grant().expires_at_ms-grant.grant().issued_at_ms,"authorizationId":binding.authorization_id,"keyEpoch":binding.key_epoch}});
    std::fs::write(&file, serde_json::to_vec(&value).unwrap()).unwrap();
    controller
        .handle(&f.source, &state, approval::Request::Review(file))
        .await;
    let review = state.lock().unwrap().fleet_approval.clone().unwrap();
    old_scope.close();
    backend.shutdown().await.unwrap();
    let (_new_backend, _outbox, _new_scope, _commands) = f.bind(true);
    controller
        .handle(
            &f.source,
            &state,
            approval::Request::Confirm(review.review_id),
        )
        .await;
    assert_eq!(
        state.lock().unwrap().fleet_approval.as_ref().unwrap().phase,
        FleetApprovalPhase::Rejected
    );
    assert!(f.a.local_round_registry().source(id).is_err());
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
    f.source.shutdown_fleet_host().await.unwrap();
}

#[tokio::test]
async fn native_gui_review_without_current_fleet_connection_cannot_create_a_candidate() {
    let rt = Arc::new(crate::runtime::Runtime::new(
        Policy::new(vec![std::env::temp_dir()], false).unwrap(),
    ));
    let state = state(&rt);
    let mut controller = approval::Controller::default();
    controller
        .handle(
            &rt,
            &state,
            approval::Request::Review(std::env::temp_dir().join("never.json")),
        )
        .await;
    assert!(state.lock().unwrap().fleet_approval.is_none());
    assert!(!state.lock().unwrap().fleet_approval_notice.is_empty());
    assert!(rt.fleet_tasks().unwrap().is_none());
    rt.shutdown_fleet_host().await.unwrap();
}
