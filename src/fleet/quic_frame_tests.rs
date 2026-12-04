use super::*;
use crate::{
    fleet::{
        quic_probe::tests::{fixture, trust},
        route_strategy::RoutePreference,
    },
    network::Network,
};
use std::time::Duration;

fn direct_grant_fixture() -> ValidatedGrant {
    use crate::fleet::{
        job::{FileGrant, JOB_VERSION, JobSpec, Permission, RoutePolicy},
        protocol::Binding,
    };
    let id = uuid::Uuid::new_v4;
    let job = JobSpec {
        version: JOB_VERSION,
        fleet_id: id(),
        source_device: [1; 32],
        target_device: [2; 32],
        transfer_id: id(),
        file_id: id(),
        source_path: "/src/input".into(),
        destination_path: "/dst/output".into(),
        bytes_total: 1,
        sha256: [3; 32],
        overwrite: false,
        pre_image_sha256: None,
        route: RoutePolicy::DirectPreferred,
        deadline_ms: 60_100,
        idempotency_key: "test-quic-confirm-stall".into(),
    };
    FileGrant {
        binding: Binding {
            fleet_id: job.fleet_id,
            source_device: job.source_device,
            target_device: job.target_device,
            source_session: id(),
            target_session: id(),
            transfer_id: job.transfer_id,
            file_id: job.file_id,
            authorization_id: id(),
            key_epoch: id(),
        },
        job_digest: job.digest().unwrap(),
        permission: Permission::SendFileNoClobber,
        chunk_bytes: 4096,
        issued_at_ms: 100,
        expires_at_ms: 50_100,
    }
    .validate_for_profile(job, LeaseProfile::SingleOwner)
    .unwrap()
}

fn require_non_fallback_listener_cutoff(result: Result<FleetLink>, plan: &RoutePlan, label: &str) {
    use crate::fleet::route_strategy::{DirectFailure, FailureAction, RoutePhase};
    let Err(error) = result else {
        panic!("listener admitted DATA before its grant confirmation")
    };
    assert_eq!(error.to_string(), "QUIC DATA accept deadline");
    assert_eq!(
        DirectFailure::classify(&error),
        DirectFailure::ProtocolRejected,
        "{error:#}"
    );
    assert_eq!(
        plan.classify_direct_failure(RoutePhase::ProbeOnly, DirectFailure::classify(&error)),
        FailureAction::Stop
    );
    assert!(
        Instant::now() < plan.deadline(),
        "outer deadline must still have room"
    );
    assert!(
        format!("{error:#}").contains(label),
        "missing listener-phase evidence: {error:#}"
    );
}

#[tokio::test]
#[ignore = "OpenSSL for loopback test certificates"]
async fn listener_cutoff_without_incoming_is_local_evidence_only() {
    let certs = tempfile::tempdir().unwrap();
    fixture(certs.path());
    let local = "127.0.0.1:0".parse().unwrap();
    let plan = RoutePlan::new(
        &Network::direct(),
        RoutePreference::Auto,
        Duration::from_secs(4),
    )
    .unwrap();
    let listener = DirectListener::bind(
        &plan,
        plan.approve_direct_addresses(local, local).unwrap(),
        trust(certs.path(), "server", "client"),
        &direct_grant_fixture(),
    )
    .unwrap();
    let deadline = plan.deadline();
    require_non_fallback_listener_cutoff(
        listener.accept().await,
        &plan,
        "no incoming observed before cutoff",
    );
    assert_eq!(plan.deadline(), deadline);
}

#[tokio::test]
#[ignore = "OpenSSL for loopback test certificates"]
async fn listener_cutoff_after_mtls_and_marker_is_not_idle_or_fallback() {
    let certs = tempfile::tempdir().unwrap();
    fixture(certs.path());
    let local = "127.0.0.1:0".parse().unwrap();
    let plan = RoutePlan::new(
        &Network::direct(),
        RoutePreference::Auto,
        Duration::from_secs(8),
    )
    .unwrap();
    let grant = direct_grant_fixture();
    let listener = DirectListener::bind(
        &plan,
        plan.approve_direct_addresses(local, local).unwrap(),
        trust(certs.path(), "server", "client"),
        &grant,
    )
    .unwrap();
    let address = listener.local_addr().unwrap();
    let deadline = plan.deadline();
    let (done, hold) = tokio::sync::oneshot::channel();
    let (server, ()) = timeout_at(deadline, async {
        tokio::join!(
            async {
                let result = listener.accept().await;
                done.send(()).unwrap();
                result
            },
            async {
                let (_endpoint, connection) = connect_pinned(
                    EndpointSocket::Bind(local),
                    address,
                    "localhost",
                    trust(certs.path(), "client", "server"),
                    ALPN,
                    WINDOW,
                    plan.direct_until().unwrap(),
                )
                .await
                .unwrap();
                let (mut tx, mut rx) = connection.open_bi().await.unwrap();
                tx.write_all(&exporter(&connection, SOURCE, &grant.digest()).unwrap())
                    .await
                    .unwrap();
                expect_marker(&mut rx, &connection, TARGET, &grant.digest())
                    .await
                    .unwrap();
                // Retain the authenticated stream without sending CONFIRMED.
                hold.await.unwrap();
                drop((tx, rx, connection));
            }
        )
    })
    .await
    .unwrap();
    require_non_fallback_listener_cutoff(
        server,
        &plan,
        "incoming observed but direct admission incomplete at cutoff",
    );
    assert_eq!(plan.deadline(), deadline);
}

#[tokio::test]
#[ignore = "OpenSSL for loopback test certificates"]
async fn tls_peer_that_stalls_grant_confirmation_cannot_trigger_fallback() {
    use crate::fleet::route_strategy::{DirectFailure, FailureAction, RoutePhase};
    let certs = tempfile::tempdir().unwrap();
    fixture(certs.path());
    let grant = direct_grant_fixture();
    let plan = RoutePlan::new(
        &Network::direct(),
        RoutePreference::Auto,
        Duration::from_secs(6),
    )
    .unwrap();
    let local = "127.0.0.1:0".parse().unwrap();
    let listener = ProbeListener::listen(
        EndpointSocket::Bind(local),
        trust(certs.path(), "server", "client"),
        ALPN,
        WINDOW,
        plan.deadline(),
    )
    .unwrap();
    let addresses = plan
        .approve_direct_addresses(local, listener.local_addr().unwrap())
        .unwrap();
    let (release, hold) = tokio::sync::oneshot::channel();
    let ((), failure) = tokio::time::timeout_at(plan.deadline(), async {
        tokio::join!(
            async {
                let server = listener.endpoint.accept().await.unwrap().await.unwrap();
                verify_peer(&server, listener.pin).unwrap();
                let (_tx, mut rx) = server.accept_bi().await.unwrap();
                expect_marker(&mut rx, &server, SOURCE, &grant.digest())
                    .await
                    .unwrap();
                // The peer authentically received our marker but never sends its own.
                hold.await.unwrap();
            },
            async {
                let result = dial_direct(
                    &plan,
                    addresses,
                    "localhost",
                    trust(certs.path(), "client", "server"),
                    &grant,
                )
                .await;
                release.send(()).unwrap();
                result
            }
        )
    })
    .await
    .unwrap();
    let Err(error) = failure else {
        panic!("missing confirmation admitted DATA")
    };
    let class = DirectFailure::classify(&error);
    assert_eq!(class, DirectFailure::ProtocolRejected, "{error:#}");
    assert_eq!(
        plan.classify_direct_failure(RoutePhase::ProbeOnly, class),
        FailureAction::Stop
    );
    assert!(
        Instant::now() < plan.deadline(),
        "outer deadline must still have room"
    );
}

#[tokio::test]
#[ignore = "OpenSSL for loopback test certificates"]
async fn cancellation_preserves_length_and_body_progress_and_caps_allocation() {
    let t = tempfile::tempdir().unwrap();
    fixture(t.path());
    let local = "127.0.0.1:0".parse().unwrap();
    let plan = RoutePlan::new(
        &Network::direct(),
        RoutePreference::DirectOnly,
        Duration::from_secs(15),
    )
    .unwrap();
    let server = ProbeListener::bind_for(
        &plan,
        local,
        trust(t.path(), "server", "client"),
        ALPN,
        WINDOW,
    )
    .unwrap();
    let addr = server.local_addr().unwrap();
    let (s, c) = tokio::join!(
        async { server.endpoint.accept().await.unwrap().await.unwrap() },
        connect_pinned(
            EndpointSocket::Bind(local),
            addr,
            "localhost",
            trust(t.path(), "client", "server"),
            ALPN,
            WINDOW,
            plan.deadline(),
        )
    );
    let (_endpoint, c) = c.unwrap();
    let (mut tx, _) = c.open_bi().await.unwrap();
    let len = (HEADER_LEN + TAG_LEN) as u32;
    let prefix = len.to_be_bytes();
    tx.write_all(&prefix[..2]).await.unwrap();
    let (_, rx) = s.accept_bi().await.unwrap();
    let mut reader = QuicFrameReader::new(rx);
    let pause = Duration::from_millis(350);
    assert!(tokio::time::timeout(pause, reader.receive()).await.is_err());
    assert_eq!(reader.prefix_read, 2);
    assert_eq!(reader.frame.capacity(), 0);
    tx.write_all(&prefix[2..]).await.unwrap();
    tx.write_all(&[17; 23]).await.unwrap();
    assert!(tokio::time::timeout(pause, reader.receive()).await.is_err());
    assert_eq!(reader.frame_read, 23);
    tx.write_all(&vec![17; len as usize - 23]).await.unwrap();
    assert_eq!(
        tokio::time::timeout(pause, reader.receive())
            .await
            .unwrap()
            .unwrap(),
        vec![17; len as usize]
    );
    tx.write_all(&(MAX_FRAME as u32 + 1).to_be_bytes())
        .await
        .unwrap();
    let error = tokio::time::timeout(pause, reader.receive())
        .await
        .unwrap()
        .unwrap_err();
    assert!(
        error
            .to_string()
            .contains("invalid QUIC DATA record length")
    );
    assert_eq!(reader.frame.capacity(), 0);
}
