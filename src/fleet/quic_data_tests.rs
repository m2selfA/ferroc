use super::*;
use crate::fleet::job::RoutePolicy;

#[tokio::test]
#[ignore = "OpenSSL for loopback test certificates"]
async fn active_lease_mismatch_rejects_both_pumps_before_ready() {
    use crate::fleet::relay_io::test_data_gate;
    let tls = tempfile::tempdir().unwrap();
    fixture(tls.path());
    let t = tempfile::tempdir().unwrap();
    let root = t.path();
    make_directory(&root.join("source")).unwrap();
    make_directory(&root.join("target")).unwrap();
    std::fs::write(root.join("source/input.bin"), b"abc").unwrap();
    let db = root.join("target/host.db");
    drop(new_private(&db).unwrap());
    let grant = direct_grant(root, b"abc");
    let mut other = grant.grant().clone();
    other.expires_at_ms -= 1;
    let other = other
        .validate_for_profile(grant.job().clone(), LeaseProfile::SingleOwner)
        .unwrap();
    assert_eq!(grant.grant().binding, other.grant().binding);
    assert_ne!(grant.digest(), other.digest());
    let local = "127.0.0.1:0".parse().unwrap();
    let plan = plan(&Network::direct());
    let listener =
        bind_approved(&plan, local, trust(tls.path(), "server", "client"), &grant).unwrap();
    let address = listener.local_addr().unwrap();
    let (target, source) = tokio::join!(
        listener.accept(),
        dial_approved(
            &plan,
            local,
            address,
            "localhost",
            trust(tls.path(), "client", "server"),
            &grant
        )
    );
    let source_rt = Runtime::new(Policy::new(vec![root.join("source")], false).unwrap());
    let target_rt = Runtime::new(Policy::new(vec![root.join("target")], false).unwrap());
    let host = target_rt.open_fleet_host(&db, Limits::default()).unwrap();
    host.resume().unwrap();
    let window = SourceWindow::new(
        source_rt
            .open_fleet_source(records(&other, Direction::SourceToTarget))
            .unwrap(),
        1,
    )
    .unwrap();
    let records = records(&other, Direction::TargetToSource);
    #[cfg(target_os = "linux")]
    let receiver = host.admit_linux_anonymous_receiver(records).unwrap();
    #[cfg(windows)]
    let receiver = host.admit_receiver(records).unwrap();
    let before = receiver.snapshot().revision();
    let (hold, mut hit, release) = test_data_gate::hold(other.job().digest().unwrap());
    drop(release);
    let (source, target) = tokio::join!(
        Box::pin(run_source(window, source.unwrap())),
        Box::pin(run_target(receiver, target.unwrap()))
    );
    assert!(
        matches!(
            hit.try_recv(),
            Err(tokio::sync::oneshot::error::TryRecvError::Empty)
        ),
        "mismatched lease entered DATA; source {source:?}, target {target:?}"
    );
    for failure in [source.unwrap_err(), target.unwrap_err()] {
        assert!(
            failure
                .to_string()
                .contains("QUIC DATA active lease mismatch"),
            "{failure:#}"
        );
    }
    let after = host.get(&JobKey::from_job(other.job())).unwrap().unwrap();
    assert_eq!(after.revision(), before);
    assert_eq!(after.received(), 0);
    assert!(after.receipt().is_none() && after.intent().is_none());
    assert!(!root.join("target/output.bin").exists());
    assert_eq!(host.inventory().unwrap().recorded_usage(), (3, 1));
    assert_eq!(host.status().unwrap().in_flight, 0);
    drop(hold);
    host.close().unwrap();
    println!("QUIC-DATA-ACTIVE-LEASE-MISMATCH rejected before READY; zero writes, debt retained");
}

#[tokio::test]
#[ignore = "OpenSSL for loopback test certificates"]
async fn disconnect_after_first_data_keeps_debt_and_no_receipt() {
    let tls = tempfile::tempdir().unwrap();
    fixture(tls.path());
    let t = tempfile::tempdir().unwrap();
    let root = t.path();
    make_directory(&root.join("source")).unwrap();
    make_directory(&root.join("target")).unwrap();
    let data = vec![43; 131073];
    std::fs::write(root.join("source/input.bin"), &data).unwrap();
    let db = root.join("target/host.db");
    drop(new_private(&db).unwrap());
    let grant = direct_grant(root, &data);
    let chunk = u64::from(grant.grant().chunk_bytes);
    assert_eq!(chunk, 65536);
    let local = "127.0.0.1:0".parse().unwrap();
    let plan = plan(&Network::direct());
    let server =
        bind_approved(&plan, local, trust(tls.path(), "server", "client"), &grant).unwrap();
    let address = server.local_addr().unwrap();
    let (target, source) = tokio::join!(
        server.accept(),
        dial_approved(
            &plan,
            local,
            address,
            "localhost",
            trust(tls.path(), "client", "server"),
            &grant
        )
    );
    let target = target.unwrap();
    let source = source.unwrap();
    let connection = source.test_quic_connection();
    let source_rt = Runtime::new(Policy::new(vec![root.join("source")], false).unwrap());
    let target_rt = Runtime::new(Policy::new(vec![root.join("target")], false).unwrap());
    let host = target_rt.open_fleet_host(&db, Limits::default()).unwrap();
    host.resume().unwrap();
    let window = SourceWindow::new(
        source_rt
            .open_fleet_source(records(&grant, Direction::SourceToTarget))
            .unwrap(),
        1,
    )
    .unwrap();
    let records = records(&grant, Direction::TargetToSource);
    #[cfg(target_os = "linux")]
    let receiver = host.admit_linux_anonymous_receiver(records).unwrap();
    #[cfg(windows)]
    let receiver = host.admit_receiver(records).unwrap();
    let (_gate, hit, release) =
        crate::fleet::relay_io::test_data_gate::hold(grant.job().digest().unwrap());
    let cut = async move {
        assert_eq!(
            tokio::time::timeout(Duration::from_secs(10), hit)
                .await
                .unwrap()
                .unwrap(),
            chunk
        );
        connection.close(0u32.into(), b"test disconnect after write");
        assert!(release.send(()).is_ok());
    };
    let (source, target, ()) = tokio::time::timeout(Duration::from_secs(15), async {
        tokio::join!(
            Box::pin(run_source(window, source)),
            Box::pin(run_target(receiver, target)),
            cut
        )
    })
    .await
    .unwrap();
    assert!(
        source.is_err() && target.is_err(),
        "source {source:?}; target {target:?}"
    );
    let row = host.get(&JobKey::from_job(grant.job())).unwrap().unwrap();
    assert_eq!(row.received(), chunk);
    assert_eq!(row.phase(), crate::fleet::state::Phase::Transferring);
    assert!(row.receipt().is_none() && row.intent().is_none());
    assert!(!root.join("target/output.bin").exists());
    assert_eq!(
        host.inventory().unwrap().recorded_usage(),
        (data.len() as u64, 1)
    );
    assert_eq!(host.status().unwrap().in_flight, 0);
    assert_eq!(std::fs::read(root.join("source/input.bin")).unwrap(), data);
    host.close().unwrap();
    println!("QUIC-DATA-DISCONNECTED received={chunk} retained_debt=131073 slots=1");
}
use crate::fleet::{
    inventory::InventoryLimits as Limits,
    job::LeaseProfile,
    journal::JobKey,
    quic_probe::{
        DirectListener, dial_direct,
        tests::{fixture, trust},
    },
    relay_io::run_target,
    route_strategy::{RoutePlan, RoutePreference},
};

fn direct_grant(root: &Path, bytes: &[u8]) -> ValidatedGrant {
    let baseline = grant(root, bytes);
    let mut job = baseline.job().clone();
    job.route = RoutePolicy::DirectOnly;
    let mut file = baseline.grant().clone();
    file.job_digest = job.digest().unwrap();
    file.validate_for_profile(job, LeaseProfile::SingleOwner)
        .unwrap()
}

fn plan(network: &Network) -> RoutePlan {
    RoutePlan::new(
        network,
        RoutePreference::DirectOnly,
        Duration::from_secs(40),
    )
    .unwrap()
}

#[tokio::test]
#[ignore = "OpenSSL for loopback test certificates"]
async fn foreign_plan_cannot_bind_a_direct_listener() {
    let t = tempfile::tempdir().unwrap();
    fixture(t.path());
    let network = Network::direct();
    let original = plan(&network);
    let current = plan(&network);
    let local = "127.0.0.1:0".parse().unwrap();
    let pair = original
        .approve_direct_addresses(local, wildcard_peer())
        .unwrap();
    let grant = direct_grant(t.path(), b"abc");
    let Err(error) =
        DirectListener::bind(&current, pair, trust(t.path(), "server", "client"), &grant)
    else {
        panic!("foreign approval bound a real UDP listener")
    };
    assert!(
        error.to_string().contains("not approved by this plan"),
        "{error:#}"
    );
    let same_plan = current
        .approve_direct_addresses(local, wildcard_peer())
        .unwrap();
    let listener = DirectListener::bind(
        &current,
        same_plan,
        trust(t.path(), "server", "client"),
        &grant,
    )
    .unwrap();
    assert_ne!(listener.local_addr().unwrap().port(), 0);
}

#[tokio::test]
#[ignore = "OpenSSL for loopback test certificates"]
async fn foreign_plan_cannot_send_direct_udp() {
    let t = tempfile::tempdir().unwrap();
    fixture(t.path());
    let network = Network::direct();
    let budget = Duration::from_secs(1);
    let original = RoutePlan::new(&network, RoutePreference::DirectOnly, budget).unwrap();
    let current = RoutePlan::new(&network, RoutePreference::DirectOnly, budget).unwrap();
    let sink = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
    sink.set_nonblocking(true).unwrap();
    let local = "127.0.0.1:0".parse().unwrap();
    let pair = original
        .approve_direct_addresses(local, sink.local_addr().unwrap())
        .unwrap();
    let grant = direct_grant(t.path(), b"abc");
    let Err(error) = dial_direct(
        &current,
        pair,
        "localhost",
        trust(t.path(), "client", "server"),
        &grant,
    )
    .await
    else {
        panic!("foreign approval acquired a direct link")
    };
    let observation = sink.recv_from(&mut [0u8; 2048]);
    assert!(
        observation
            .as_ref()
            .is_err_and(|error| error.kind() == std::io::ErrorKind::WouldBlock),
        "foreign approval touched UDP: {observation:?}"
    );
    assert!(
        error.to_string().contains("not approved by this plan"),
        "{error:#}"
    );
}

#[tokio::test]
#[ignore = "OpenSSL for loopback test certificates"]
async fn actual_quic_file_receipts_and_debt_match_after_shared_pumps() {
    check_file_ladder(false).await;
}

#[tokio::test]
#[ignore = "OpenSSL for loopback test certificates"]
async fn same_observed_sockets_carry_quic_data_without_rebinding() {
    check_file_ladder(true).await;
}

#[tokio::test]
#[ignore = "OpenSSL for loopback test certificates"]
async fn reverse_carrier_initiator_keeps_file_roles() {
    use crate::fleet::quic_probe::dial_direct_observed_as;
    let tls = tempfile::tempdir().unwrap();
    fixture(tls.path());
    let t = tempfile::tempdir().unwrap();
    let root = t.path();
    make_directory(&root.join("source")).unwrap();
    make_directory(&root.join("target")).unwrap();
    let data = (0..131073).map(|i| (i % 251) as u8).collect::<Vec<_>>();
    std::fs::write(root.join("source/input.bin"), &data).unwrap();
    let db = root.join("target/host.db");
    drop(new_private(&db).unwrap());
    let grant = direct_grant(root, &data);
    let plan = plan(&Network::direct());
    let ((source_socket, source_addr), (target_socket, target_addr)) =
        tokio::join!(observed_socket(&plan), observed_socket(&plan));
    let source_pair = plan
        .approve_direct_addresses(source_addr, target_addr)
        .unwrap();
    let target_pair = plan
        .approve_direct_addresses(target_addr, source_addr)
        .unwrap();
    let listener = DirectListener::bind_observed(
        &plan,
        source_pair,
        trust(tls.path(), "server", "client"),
        &grant,
        source_socket,
    )
    .unwrap();
    let (target_link, source_link) = tokio::join!(
        dial_direct_observed_as(
            &plan,
            target_pair,
            "localhost",
            trust(tls.path(), "client", "server"),
            &grant,
            target_socket,
            Direction::TargetToSource,
        ),
        listener.accept_as(Direction::SourceToTarget),
    );
    let target_link = target_link.unwrap();
    let source_link = source_link.unwrap();
    let source_rt = Runtime::new(Policy::new(vec![root.join("source")], false).unwrap());
    let target_rt = Runtime::new(Policy::new(vec![root.join("target")], false).unwrap());
    let host = target_rt.open_fleet_host(&db, Limits::default()).unwrap();
    host.resume().unwrap();
    let window = SourceWindow::new(
        source_rt
            .open_fleet_source(records(&grant, Direction::SourceToTarget))
            .unwrap(),
        8,
    )
    .unwrap();
    #[cfg(target_os = "linux")]
    let receiver = host
        .admit_linux_anonymous_receiver(records(&grant, Direction::TargetToSource))
        .unwrap();
    #[cfg(windows)]
    let receiver = host
        .admit_receiver(records(&grant, Direction::TargetToSource))
        .unwrap();
    let (source, target) = tokio::join!(
        Box::pin(run_source(window, source_link)),
        Box::pin(run_target(receiver, target_link)),
    );
    let source = source.unwrap();
    let target = target.unwrap();
    assert_eq!(source.receipt(), &target);
    let sql = host.get(&JobKey::from_job(grant.job())).unwrap().unwrap();
    assert_eq!(sql.receipt(), Some(&target));
    assert_eq!(sql.phase(), crate::fleet::state::Phase::Completed);
    assert_eq!(std::fs::read(root.join("target/output.bin")).unwrap(), data);
    assert_eq!(host.inventory().unwrap().recorded_usage(), (0, 0));
    host.close().unwrap();
    println!("QUIC-REVERSE-CARRIER-SETTLED role=target-dialer bytes=131073");
}

async fn check_file_ladder(observed: bool) {
    let tls = tempfile::tempdir().unwrap();
    fixture(tls.path());
    let network = Network::direct();
    for size in [0usize, 131073, 8 << 20] {
        let t = tempfile::tempdir().unwrap();
        let root = t.path();
        make_directory(&root.join("source")).unwrap();
        make_directory(&root.join("target")).unwrap();
        let data = (0..size).map(|i| (i % 251) as u8).collect::<Vec<_>>();
        std::fs::write(root.join("source/input.bin"), &data).unwrap();
        let db = root.join("target/host.db");
        drop(new_private(&db).unwrap());
        let grant = direct_grant(root, &data);
        let local = "127.0.0.1:0".parse().unwrap();
        let plan = plan(&network);
        let (target_link, source_link) = if observed {
            observed_links(&plan, tls.path(), &grant).await
        } else {
            let server =
                bind_approved(&plan, local, trust(tls.path(), "server", "client"), &grant).unwrap();
            let addr = server.local_addr().unwrap();
            let (target, source) = tokio::join!(
                server.accept(),
                dial_approved(
                    &plan,
                    local,
                    addr,
                    "localhost",
                    trust(tls.path(), "client", "server"),
                    &grant
                )
            );
            (target.unwrap(), source.unwrap())
        };
        let source_rt = Runtime::new(Policy::new(vec![root.join("source")], false).unwrap());
        let target_rt = Runtime::new(Policy::new(vec![root.join("target")], false).unwrap());
        let host = target_rt.open_fleet_host(&db, Limits::default()).unwrap();
        host.resume().unwrap();
        let window = SourceWindow::new(
            source_rt
                .open_fleet_source(records(&grant, Direction::SourceToTarget))
                .unwrap(),
            8,
        )
        .unwrap();
        let receiver_records = records(&grant, Direction::TargetToSource);
        #[cfg(target_os = "linux")]
        let receiver = host
            .admit_linux_anonymous_receiver(receiver_records)
            .unwrap();
        #[cfg(windows)]
        let receiver = host.admit_receiver(receiver_records).unwrap();
        let (source, target) = tokio::join!(
            Box::pin(run_source(window, source_link)),
            Box::pin(run_target(receiver, target_link))
        );
        assert!(
            source.is_ok() && target.is_ok(),
            "source {:?}, target {:?}",
            source.err(),
            target.err()
        );
        let source = source.unwrap();
        let target = target.unwrap();
        let sql = host.get(&JobKey::from_job(grant.job())).unwrap().unwrap();
        assert_eq!(source.receipt(), &target);
        assert_eq!(sql.receipt(), Some(&target));
        assert_eq!(sql.phase(), crate::fleet::state::Phase::Completed);
        assert_eq!(
            <[u8; 32]>::from(Sha256::digest(
                std::fs::read(root.join("target/output.bin")).unwrap()
            )),
            target.sha256
        );
        assert_eq!(std::fs::read(root.join("target/output.bin")).unwrap(), data);
        assert_eq!(host.inventory().unwrap().recorded_usage(), (0, 0));
        host.close().unwrap();
        println!("QUIC-DATA-SETTLED {size} observed_sockets={observed}");
    }
}

// Minimal independent responder: the mapped address is the UDP source,
// not a value supplied by the socket owner or QUIC.
async fn observed_socket(
    plan: &RoutePlan,
) -> (
    crate::fleet::stun::ObservedDirectSocket,
    std::net::SocketAddr,
) {
    use crate::fleet::stun::ObservedDirectSocket;
    let server = tokio::net::UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let server_addr = server.local_addr().unwrap();
    let (socket, wire_source) = tokio::time::timeout_at(plan.direct_until().unwrap(), async {
        tokio::join!(
            ObservedDirectSocket::observe(plan, "127.0.0.1:0".parse().unwrap(), server_addr),
            async {
                let mut request = [0; 64];
                let (len, from) = server.recv_from(&mut request).await.unwrap();
                assert_eq!(len, 20);
                assert_eq!(&request[..8], &[0, 1, 0, 0, 0x21, 0x12, 0xa4, 0x42]);
                let std::net::SocketAddr::V4(from_v4) = from else {
                    panic!("expected IPv4");
                };
                let mut reply = [0; 32];
                reply[..20].copy_from_slice(&request[..20]);
                reply[..4].copy_from_slice(&[1, 1, 0, 12]);
                reply[20..26].copy_from_slice(&[0, 1, 0, 8, 0, 1]);
                reply[26..28].copy_from_slice(&from_v4.port().to_be_bytes());
                reply[28..].copy_from_slice(&from_v4.ip().octets());
                assert_eq!(server.send_to(&reply, from).await.unwrap(), reply.len());
                from
            }
        )
    })
    .await
    .unwrap();
    let socket = socket.unwrap();
    assert_eq!(socket.observation(), (server_addr, wire_source));
    assert_eq!(socket.local_addr(), wire_source);
    (socket, wire_source)
}

async fn observed_links(
    plan: &RoutePlan,
    tls: &Path,
    grant: &ValidatedGrant,
) -> (FleetLink, FleetLink) {
    use crate::fleet::quic_probe::dial_direct_observed;
    let ((source, a), (target, b)) = tokio::join!(observed_socket(plan), observed_socket(plan));
    assert_ne!(a, b);
    let source_pair = plan.approve_direct_addresses(a, b).unwrap();
    let target_pair = plan.approve_direct_addresses(b, a).unwrap();
    let listener = DirectListener::bind_observed(
        plan,
        target_pair,
        trust(tls, "server", "client"),
        grant,
        target,
    )
    .unwrap();
    assert_eq!(listener.local_addr().unwrap(), b);
    let (target, source) = tokio::join!(
        listener.accept(),
        dial_direct_observed(
            plan,
            source_pair,
            "localhost",
            trust(tls, "client", "server"),
            grant,
            source
        )
    );
    let target = target.unwrap();
    let source = source.unwrap();
    assert_eq!(target.test_quic_connection().remote_address(), a);
    assert_eq!(source.test_quic_connection().remote_address(), b);
    println!("OBSERVED-SOCKETS-MATCH {a} {b}");
    (target, source)
}

#[tokio::test]
#[ignore = "OpenSSL for loopback test certificates"]
async fn observed_socket_rejects_foreign_plan_wrong_port_and_expired_cutoff() {
    use crate::fleet::quic_probe::dial_direct_observed;
    let tls = tempfile::tempdir().unwrap();
    fixture(tls.path());
    let grant = direct_grant(tls.path(), b"abc");
    let owner_plan = plan(&Network::direct());
    let other = plan(&Network::direct());
    let peer = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
    peer.set_nonblocking(true).unwrap();
    let peer_addr = peer.local_addr().unwrap();

    let (socket, local) = observed_socket(&owner_plan).await;
    let other_pair = other.approve_direct_addresses(local, peer_addr).unwrap();
    let Err(error) = DirectListener::bind_observed(
        &other,
        other_pair,
        trust(tls.path(), "server", "client"),
        &grant,
        socket,
    ) else {
        panic!("foreign plan adopted socket");
    };
    assert!(
        error.to_string().contains("not approved by this plan"),
        "{error:#}"
    );

    let (socket, mut local) = observed_socket(&owner_plan).await;
    local.set_port(0);
    let wrong_pair = owner_plan
        .approve_direct_addresses(local, peer_addr)
        .unwrap();
    let Err(error) = dial_direct_observed(
        &owner_plan,
        wrong_pair,
        "localhost",
        trust(tls.path(), "client", "server"),
        &grant,
        socket,
    )
    .await
    else {
        panic!("wrong port acquired QUIC link");
    };
    assert!(
        error
            .to_string()
            .contains("differs from observed local socket"),
        "{error:#}"
    );
    assert_eq!(
        peer.recv_from(&mut [0; 2048]).unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );

    let expiring = RoutePlan::new(
        &Network::direct(),
        RoutePreference::Auto,
        Duration::from_secs(4),
    )
    .unwrap();
    let (socket, local) = observed_socket(&expiring).await;
    let addresses = expiring.approve_direct_addresses(local, peer_addr).unwrap();
    tokio::time::sleep_until(expiring.direct_until().unwrap()).await;
    assert!(tokio::time::Instant::now() < expiring.deadline());
    let Err(error) = DirectListener::bind_observed(
        &expiring,
        addresses,
        trust(tls.path(), "server", "client"),
        &grant,
        socket,
    ) else {
        panic!("expired observation acquired listener");
    };
    assert!(
        error.to_string().contains("probe deadline expired"),
        "{error:#}"
    );
}

#[tokio::test]
#[ignore = "OpenSSL for loopback test certificates"]
async fn relay_only_and_mismatched_grants_never_create_a_direct_carrier() {
    let t = tempfile::tempdir().unwrap();
    fixture(t.path());
    let local = "127.0.0.1:0".parse().unwrap();
    let network = Network::direct();
    let plan = plan(&network);
    let relay = grant(t.path(), b"abc");
    assert!(bind_approved(&plan, local, trust(t.path(), "server", "client"), &relay).is_err());
    let expected = direct_grant(t.path(), b"abc");
    let wrong = direct_grant(t.path(), b"def");
    let server =
        bind_approved(&plan, local, trust(t.path(), "server", "client"), &expected).unwrap();
    let addr = server.local_addr().unwrap();
    let (target, source) = tokio::join!(
        server.accept(),
        dial_approved(
            &plan,
            local,
            addr,
            "localhost",
            trust(t.path(), "client", "server"),
            &wrong
        )
    );
    let Err(target) = target else {
        panic!("target handed out a mismatched link")
    };
    use crate::fleet::route_strategy::DirectFailure;
    assert_eq!(
        DirectFailure::classify(&target),
        DirectFailure::AuthenticationRejected
    );
    assert!(
        target
            .chain()
            .any(|cause| cause.to_string() == "QUIC DATA grant confirmation mismatch"),
        "{target:#}"
    );
    assert!(source.is_err());
    assert!(!t.path().join("target").exists());
}

fn wildcard_peer() -> std::net::SocketAddr {
    std::net::SocketAddr::from(([127, 0, 0, 1], 0))
}

fn bind_approved(
    plan: &crate::fleet::route_strategy::RoutePlan,
    local: std::net::SocketAddr,
    trust: crate::fleet::quic_probe::ProbeTrust,
    grant: &crate::fleet::job::ValidatedGrant,
) -> anyhow::Result<DirectListener> {
    let addresses = plan.approve_direct_addresses(local, wildcard_peer())?;
    DirectListener::bind(plan, addresses, trust, grant)
}

async fn dial_approved(
    plan: &crate::fleet::route_strategy::RoutePlan,
    local: std::net::SocketAddr,
    peer: std::net::SocketAddr,
    server_name: &str,
    trust: crate::fleet::quic_probe::ProbeTrust,
    grant: &crate::fleet::job::ValidatedGrant,
) -> anyhow::Result<crate::fleet::relay_io::FleetLink> {
    let addresses = plan.approve_direct_addresses(local, peer)?;
    dial_direct(plan, addresses, server_name, trust, grant).await
}

#[tokio::test]
#[ignore = "OpenSSL for loopback test certificates"]
async fn direct_preferred_grant_reaches_the_same_receipt_path() {
    let tls = tempfile::tempdir().unwrap();
    fixture(tls.path());
    let t = tempfile::tempdir().unwrap();
    let root = t.path();
    make_directory(&root.join("source")).unwrap();
    make_directory(&root.join("target")).unwrap();
    let data = vec![0x5au8; 1024];
    std::fs::write(root.join("source/input.bin"), &data).unwrap();
    let db = root.join("target/host.db");
    drop(new_private(&db).unwrap());
    let only = direct_grant(root, &data);
    let mut job = only.job().clone();
    job.route = RoutePolicy::DirectPreferred;
    let mut file = only.grant().clone();
    file.job_digest = job.digest().unwrap();
    let grant = file
        .validate_for_profile(job, LeaseProfile::SingleOwner)
        .unwrap();
    let network = Network::direct();
    let plan = plan(&network);
    let local = "127.0.0.1:0".parse().unwrap();
    let server =
        bind_approved(&plan, local, trust(tls.path(), "server", "client"), &grant).unwrap();
    let addr = server.local_addr().unwrap();
    let (target, source) = tokio::join!(
        server.accept(),
        dial_approved(
            &plan,
            local,
            addr,
            "localhost",
            trust(tls.path(), "client", "server"),
            &grant
        )
    );
    let target_link = target.unwrap();
    let source_link = source.unwrap();
    let source_rt = Runtime::new(Policy::new(vec![root.join("source")], false).unwrap());
    let target_rt = Runtime::new(Policy::new(vec![root.join("target")], false).unwrap());
    let host = target_rt.open_fleet_host(&db, Limits::default()).unwrap();
    host.resume().unwrap();
    let window = SourceWindow::new(
        source_rt
            .open_fleet_source(records(&grant, Direction::SourceToTarget))
            .unwrap(),
        8,
    )
    .unwrap();
    let receiver_records = records(&grant, Direction::TargetToSource);
    #[cfg(target_os = "linux")]
    let receiver = host
        .admit_linux_anonymous_receiver(receiver_records)
        .unwrap();
    #[cfg(windows)]
    let receiver = host.admit_receiver(receiver_records).unwrap();
    let (source, target) = tokio::join!(
        Box::pin(run_source(window, source_link)),
        Box::pin(run_target(receiver, target_link))
    );
    assert!(
        source.is_ok() && target.is_ok(),
        "source {:?}, target {:?}",
        source.err(),
        target.err()
    );
    let source = source.unwrap();
    let target = target.unwrap();
    let sql = host.get(&JobKey::from_job(grant.job())).unwrap().unwrap();
    assert_eq!(source.receipt(), &target);
    assert_eq!(sql.receipt(), Some(&target));
    assert_eq!(host.inventory().unwrap().recorded_usage(), (0, 0));
    assert_eq!(
        <[u8; 32]>::from(Sha256::digest(
            std::fs::read(root.join("target/output.bin")).unwrap()
        )),
        target.sha256
    );
    host.close().unwrap();
    println!("QUIC-DATA-PREFERRED-SETTLED 1024");
}

#[tokio::test]
#[ignore = "OpenSSL for loopback test certificates"]
async fn transport_failures_map_to_the_intended_classes() {
    use crate::fleet::route_strategy::{DirectFailure, RoutePlan, RoutePreference};
    let tls = tempfile::tempdir().unwrap();
    fixture(tls.path());
    let network = Network::direct();
    let t = tempfile::tempdir().unwrap();
    let root = t.path();
    make_directory(&root.join("source")).unwrap();
    make_directory(&root.join("target")).unwrap();
    let data = vec![0x3cu8; 2048];
    std::fs::write(root.join("source/input.bin"), &data).unwrap();
    let db = root.join("target/host.db");
    drop(new_private(&db).unwrap());
    let grant = direct_grant(root, &data);
    let local = "127.0.0.1:0".parse().unwrap();

    // 1. A peer that never answers: the only class it may produce is a timeout.
    let short = RoutePlan::new(
        &network,
        RoutePreference::DirectOnly,
        Duration::from_secs(2),
    )
    .unwrap();
    let sink = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
    let sink_addr = sink.local_addr().unwrap();
    std::thread::spawn(move || {
        let mut buffer = [0u8; 1024];
        while sink.recv_from(&mut buffer).is_ok() {}
    });
    let addresses = short.approve_direct_addresses(local, sink_addr).unwrap();
    let silent = match dial_direct(
        &short,
        addresses,
        "localhost",
        trust(tls.path(), "client", "server"),
        &grant,
    )
    .await
    {
        Ok(_) => panic!("silent peer produced a carrier"),
        Err(error) => error,
    };
    assert_eq!(
        DirectFailure::classify(&silent),
        DirectFailure::ProbeTimedOut,
        "silent peer: {silent:#}"
    );

    // 2. Wrong server leaf pin: an authentication failure, never "unreachable".
    let plan = RoutePlan::new(
        &network,
        RoutePreference::DirectOnly,
        Duration::from_secs(10),
    )
    .unwrap();
    let server =
        bind_approved(&plan, local, trust(tls.path(), "server", "client"), &grant).unwrap();
    let addr = server.local_addr().unwrap();
    let (_target, source) = tokio::join!(
        server.accept(),
        dial_approved(
            &plan,
            local,
            addr,
            "localhost",
            trust(tls.path(), "client", "other"),
            &grant
        )
    );
    let pin_error = match source {
        Ok(_) => panic!("wrong pin produced a carrier"),
        Err(error) => error,
    };
    assert_eq!(
        DirectFailure::classify(&pin_error),
        DirectFailure::AuthenticationRejected,
        "wrong pin: {pin_error:#}"
    );

    // 3. Correct peers, mismatched grants: also authentication, not connectivity.
    let expected = direct_grant(root, &data);
    let mut other_job = expected.job().clone();
    other_job.idempotency_key = "other-grant".into();
    let mut other_file = expected.grant().clone();
    other_file.job_digest = other_job.digest().unwrap();
    let wrong = other_file
        .validate_for_profile(other_job, crate::fleet::job::LeaseProfile::SingleOwner)
        .unwrap();
    let server = bind_approved(
        &plan,
        local,
        trust(tls.path(), "server", "client"),
        &expected,
    )
    .unwrap();
    let addr = server.local_addr().unwrap();
    let (target, source) = tokio::join!(
        server.accept(),
        dial_approved(
            &plan,
            local,
            addr,
            "localhost",
            trust(tls.path(), "client", "server"),
            &wrong
        )
    );
    // The side that detects the mismatch is the listener: it refuses the marker.
    let listener_error = match target {
        Ok(_) => panic!("listener accepted a mismatched grant"),
        Err(error) => error,
    };
    assert_eq!(
        DirectFailure::classify(&listener_error),
        DirectFailure::AuthenticationRejected,
        "mismatched grant (listener): {listener_error:#}"
    );
    // The dialer only learns that the peer closed. That is not a retryable
    // connectivity class either, so it must stay non-automatic.
    let dialer_error = match source {
        Ok(_) => panic!("mismatched grant produced a carrier"),
        Err(error) => error,
    };
    assert_eq!(
        DirectFailure::classify(&dialer_error),
        DirectFailure::ProtocolRejected,
        "mismatched grant (dialer): {dialer_error:#}"
    );
    println!("QUIC-FAILURE-CLASSES timeout+auth+auth ok");
}
