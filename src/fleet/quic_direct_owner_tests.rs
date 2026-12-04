use super::super::{ALPN, SOURCE, TARGET, WINDOW, connect_pinned, expect_marker, exporter};
use super::*;
use crate::{
    fleet::{
        issuance::{ProposalOptions, propose},
        job::{JOB_VERSION, JobSpec},
        quic_probe::tests::{fixture, trust},
    },
    network::Network,
};
use std::{net::SocketAddr, time::Duration};
use tokio::{
    net::UdpSocket,
    time::{sleep, timeout},
};
use uuid::Uuid;

const LOOPBACK: SocketAddr =
    SocketAddr::new(std::net::IpAddr::V4(std::net::Ipv4Addr::LOCALHOST), 0);

fn plan() -> RoutePlan {
    RoutePlan::new(
        &Network::direct(),
        RoutePreference::Auto,
        Duration::from_secs(6),
    )
    .unwrap()
}

fn grant() -> ValidatedGrant {
    let id = Uuid::new_v4;
    propose(
        JobSpec {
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
            deadline_ms: 60000,
            idempotency_key: "quic-direct-owner-test".into(),
        },
        ProposalOptions {
            source_session: id(),
            target_session: id(),
            profile: LeaseProfile::SingleOwner,
            issued_at_ms: 100,
            lease_ms: 30000,
            chunk_bytes: 4096,
        },
    )
    .unwrap()
}

async fn observed(plan: &RoutePlan) -> ObservedDirectSocket {
    let srv = UdpSocket::bind(LOOPBACK).await.unwrap();
    let addr = srv.local_addr().unwrap();
    let (owner, from) = timeout(Duration::from_secs(2), async {
        tokio::join!(ObservedDirectSocket::observe(plan, LOOPBACK, addr), async {
            let mut request = [0u8; 20];
            let (len, from) = srv.recv_from(&mut request).await.unwrap();
            assert_eq!(len, request.len());
            assert_eq!(&request[..8], &[0, 1, 0, 0, 0x21, 0x12, 0xa4, 0x42]);
            let SocketAddr::V4(from_v4) = from else {
                panic!("expected IPv4")
            };
            let mut reply = [0u8; 32];
            reply[..20].copy_from_slice(&request);
            reply[..4].copy_from_slice(&[1, 1, 0, 12]);
            reply[20..26].copy_from_slice(&[0, 1, 0, 8, 0, 1]);
            reply[26..28].copy_from_slice(&from_v4.port().to_be_bytes());
            reply[28..32].copy_from_slice(&from_v4.ip().octets());
            assert_eq!(srv.send_to(&reply, from).await.unwrap(), reply.len());
            from
        })
    })
    .await
    .unwrap();
    let owner = owner.unwrap();
    assert_eq!(owner.observation(), (addr, from));
    assert_eq!(owner.local_addr(), from);
    owner
}

async fn rebind(addr: SocketAddr) {
    timeout(Duration::from_secs(2), async {
        loop {
            match UdpSocket::bind(addr).await {
                Ok(_) => return,
                Err(error) if error.kind() == std::io::ErrorKind::AddrInUse => {
                    sleep(Duration::from_millis(10)).await
                }
                Err(error) => panic!("exact UDP rebind failed: {error}"),
            }
        }
    })
    .await
    .expect("fixture did not rebind exact UDP tuple");
}

fn retired(result: Result<Attempt>, reason: Retirement, grant: &ValidatedGrant, deadline: Instant) {
    let Attempt::Retired(record) = result.unwrap() else {
        panic!("unexpected pending carrier")
    };
    assert_eq!(record.reason(), reason);
    assert_eq!(record.grant_digest(), grant.digest());
    assert_eq!(record.deadline(), deadline);
}

#[tokio::test]
#[ignore = "OpenSSL fixture certificates"]
async fn source_connectivity_retirement_uses_original_socket() {
    let certs = tempfile::tempdir().unwrap();
    fixture(certs.path());
    let plan = RoutePlan::new(
        &Network::direct(),
        RoutePreference::Auto,
        Duration::from_secs(10),
    )
    .unwrap();
    let deadline = plan.deadline();
    let owner = observed(&plan).await;
    let local = owner.local_addr();
    let sink = UdpSocket::bind(LOOPBACK).await.unwrap();
    let pair = plan
        .approve_direct_addresses(local, sink.local_addr().unwrap())
        .unwrap();
    let grant = grant();
    let (result, _) = tokio::join!(
        probe_source(
            plan,
            pair,
            "localhost",
            trust(certs.path(), "client", "server"),
            &grant,
            owner
        ),
        async {
            let mut packet = [0; 1500];
            let (len, from) = timeout(Duration::from_secs(2), sink.recv_from(&mut packet))
                .await
                .unwrap()
                .unwrap();
            assert_eq!(from, local);
            assert!(len >= 1200);
        }
    );
    retired(
        result,
        Retirement::SourceConnectivityFailure,
        &grant,
        deadline,
    );
    rebind(local).await;
}

#[tokio::test]
#[ignore = "OpenSSL fixture certificates"]
async fn deadline_exhausted_by_live_drain_produces_no_retirement() {
    let certs = tempfile::tempdir().unwrap();
    fixture(certs.path());
    let plan = RoutePlan::new(
        &Network::direct(),
        RoutePreference::Auto,
        Duration::from_secs(1),
    )
    .unwrap();
    let deadline = plan.deadline();
    let owner = observed(&plan).await;
    let local = owner.local_addr();
    let sink = UdpSocket::bind(LOOPBACK).await.unwrap();
    let pair = plan
        .approve_direct_addresses(local, sink.local_addr().unwrap())
        .unwrap();
    let grant = grant();
    let (result, _) = tokio::join!(
        probe_source(
            plan,
            pair,
            "localhost",
            trust(certs.path(), "client", "server"),
            &grant,
            owner
        ),
        async {
            let mut packet = [0; 1500];
            let (len, from) = timeout(Duration::from_millis(500), sink.recv_from(&mut packet))
                .await
                .unwrap()
                .unwrap();
            assert_eq!(from, local);
            assert!(len >= 1200);
        }
    );
    let Err(error) = result else {
        panic!("late drain produced a vote")
    };
    assert!(Instant::now() >= deadline);
    assert_eq!(
        error.to_string(),
        "QUIC endpoint drain exceeded original route deadline"
    );
}

#[tokio::test]
#[ignore = "OpenSSL fixture certificates"]
async fn target_idle_retirement_does_not_export_link() {
    let certs = tempfile::tempdir().unwrap();
    fixture(certs.path());
    let plan = plan();
    let deadline = plan.deadline();
    let cutoff = plan.direct_until().unwrap();
    let owner = observed(&plan).await;
    let local = owner.local_addr();
    let pair = plan.approve_direct_addresses(local, LOOPBACK).unwrap();
    let grant = grant();
    let result = probe_target(
        plan,
        pair,
        trust(certs.path(), "server", "client"),
        &grant,
        owner,
    )
    .await;
    assert!(Instant::now() >= cutoff);
    retired(
        result,
        Retirement::TargetNoIncomingAtCutoff,
        &grant,
        deadline,
    );
    rebind(local).await;
}

#[tokio::test]
#[ignore = "OpenSSL fixture certificates"]
async fn ready_is_only_pending_and_drop_closes_live_connection() {
    let certs = tempfile::tempdir().unwrap();
    fixture(certs.path());
    let a = plan();
    let b = plan();
    let (source, target) = tokio::join!(observed(&a), observed(&b));
    let (x, y) = (source.local_addr(), target.local_addr());
    let ap = a.approve_direct_addresses(x, y).unwrap();
    let bp = b.approve_direct_addresses(y, x).unwrap();
    let deadlines = [a.deadline(), b.deadline()];
    let g = grant();
    let (target, source) = tokio::join!(
        probe_target(b, bp, trust(certs.path(), "server", "client"), &g, target),
        probe_source(
            a,
            ap,
            "localhost",
            trust(certs.path(), "client", "server"),
            &g,
            source
        )
    );
    let Attempt::Pending(source) = source.unwrap() else {
        panic!("source not pending")
    };
    let Attempt::Pending(target) = target.unwrap() else {
        panic!("target not pending")
    };
    assert_eq!(
        [source.role(), target.role()],
        [Direction::SourceToTarget, Direction::TargetToSource]
    );
    assert_eq!([source.deadline(), target.deadline()], deadlines);
    assert_eq!(
        [source.grant_digest(), target.grant_digest()],
        [g.digest(); 2]
    );
    assert_eq!(
        source
            .connection
            .as_ref()
            .unwrap()
            .0
            .connection
            .remote_address(),
        y
    );
    assert_eq!(
        target
            .connection
            .as_ref()
            .unwrap()
            .0
            .connection
            .remote_address(),
        x
    );
    drop(source);
    let closed = timeout(
        Duration::from_secs(2),
        target.connection.as_ref().unwrap().0.connection.closed(),
    )
    .await
    .unwrap();
    assert!(
        matches!(closed, quinn::ConnectionError::ApplicationClosed(_)),
        "{closed:?}"
    );
    drop(target);
    tokio::join!(rebind(x), rebind(y));
}

#[tokio::test]
#[ignore = "OpenSSL fixture certificates"]
async fn rejected_leaf_pin_does_not_retire_as_connectivity_failure() {
    let certs = tempfile::tempdir().unwrap();
    fixture(certs.path());
    let a = plan();
    let b = plan();
    let (source, target) = tokio::join!(observed(&a), observed(&b));
    let (x, y) = (source.local_addr(), target.local_addr());
    let ap = a.approve_direct_addresses(x, y).unwrap();
    let bp = b.approve_direct_addresses(y, x).unwrap();
    let grant = grant();
    let (target, source) = tokio::join!(
        probe_target(
            b,
            bp,
            trust(certs.path(), "server", "client"),
            &grant,
            target
        ),
        probe_source(
            a,
            ap,
            "localhost",
            trust(certs.path(), "client", "other"),
            &grant,
            source
        )
    );
    let Err(source) = source else {
        panic!("wrong leaf produced an owner")
    };
    assert_eq!(
        DirectFailure::classify(&source),
        DirectFailure::AuthenticationRejected,
        "{source:#}"
    );
    assert!(
        target.is_err(),
        "target accepted or retired a bad-pin attempt"
    );
}

#[tokio::test]
#[ignore = "OpenSSL fixture certificates"]
async fn incoming_with_incomplete_marker_cannot_produce_retired_target() {
    let certs = tempfile::tempdir().unwrap();
    fixture(certs.path());
    let plan = plan();
    let deadline = plan.deadline();
    let target = observed(&plan).await;
    let local = target.local_addr();
    let pair = plan.approve_direct_addresses(local, LOOPBACK).unwrap();
    let g = grant();
    let (done, hold) = tokio::sync::oneshot::channel();
    let (result, _) = timeout(Duration::from_secs(6), async {
        tokio::join!(
            async {
                let r = probe_target(
                    plan,
                    pair,
                    trust(certs.path(), "server", "client"),
                    &g,
                    target,
                )
                .await;
                done.send(()).unwrap();
                r
            },
            async {
                let (_endpoint, conn) = connect_pinned(
                    EndpointSocket::Bind(LOOPBACK),
                    local,
                    "localhost",
                    trust(certs.path(), "client", "server"),
                    ALPN,
                    WINDOW,
                    deadline,
                )
                .await
                .unwrap();
                let (mut tx, mut rx) = conn.open_bi().await.unwrap();
                tx.write_all(&exporter(&conn, SOURCE, &g.digest()).unwrap())
                    .await
                    .unwrap();
                expect_marker(&mut rx, &conn, TARGET, &g.digest())
                    .await
                    .unwrap();
                hold.await.unwrap();
                drop((tx, rx, conn));
            }
        )
    })
    .await
    .unwrap();
    let Err(error) = result else {
        panic!("incomplete admission produced an owner")
    };
    assert_eq!(
        error.downcast_ref::<DirectAdmissionFailure>(),
        Some(&DirectAdmissionFailure::ListenerAdmissionIncomplete)
    );
    rebind(local).await;
}

#[tokio::test]
#[ignore = "OpenSSL fixture certificates"]
async fn cancelled_target_attempt_releases_original_endpoint_without_vote() {
    let certs = tempfile::tempdir().unwrap();
    fixture(certs.path());
    let plan = plan();
    let target = observed(&plan).await;
    let local = target.local_addr();
    let pair = plan.approve_direct_addresses(local, LOOPBACK).unwrap();
    let g = grant();
    let mut attempt = Box::pin(probe_target(
        plan,
        pair,
        trust(certs.path(), "server", "client"),
        &g,
        target,
    ));
    assert!(
        timeout(Duration::from_millis(150), &mut attempt)
            .await
            .is_err()
    );
    assert!(UdpSocket::bind(local).await.is_err());
    drop(attempt);
    rebind(local).await;
}
