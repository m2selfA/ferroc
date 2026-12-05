use super::*;
use crate::{
    config::Policy,
    fleet::{
        identity::{EndpointSlot, IdentityStore, PeerApproval, Protection},
        issuance::{ProposalOptions, propose},
        job::{JOB_VERSION, JobSpec, LeaseProfile, RoutePolicy},
        protocol::device_digest,
        route_control::{ApprovedDataRoutes, RouteControl},
        setup_config::SetupProvision,
    },
    runtime::Runtime,
    transport::{AgentEvent, Credentials, run_with_setup_observed_until},
};
use sha2::Digest;
use std::{
    net::SocketAddr,
    time::{SystemTime, UNIX_EPOCH},
};
use zeroize::Zeroizing;

const TEST_KEY: &str = "FERROC_STOCK_CANDIDATE_FIXTURE_WRAP";
const EXACT_NAME: &str = "relay::setup_control::tests::stock_candidate_relay_tests::stock_sessions_gate_route_presentation_on_candidates";

#[test]
fn stock_sessions_gate_route_presentation_on_candidates() {
    // Isolate fixture-only environment input from the parent test process.
    if std::env::var_os(TEST_KEY).is_none() {
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", EXACT_NAME, "--nocapture"])
            .env(TEST_KEY, "41".repeat(32))
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        let stdout = String::from_utf8(output.stdout).unwrap();
        assert!(
            stdout.contains("stock candidate controls: consistent=1 conflicting=0"),
            "{stdout}"
        );
        println!("stock candidate controls: consistent=1 conflicting=0");
        assert!(
            stdout.contains("stock STUN controls: consistent=1 conflicting=0 silent=0 requests=6"),
            "{stdout}"
        );
        println!("stock STUN controls: consistent=1 conflicting=0 silent=0 requests=6");
        return;
    }
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap()
        .block_on(async {
            run_controls(false, false, false).await;
            run_controls(true, false, false).await;
        });
}

#[cfg(any(windows, target_os = "linux"))]
#[test]
#[ignore = "OpenSSL for stock QUIC fixture certificates"]
fn stock_direct_sessions_use_observed_ports_and_settle_without_relay_data() {
    if std::env::var_os(TEST_KEY).is_none() {
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "relay::setup_control::tests::stock_candidate_relay_tests::stock_direct_sessions_use_observed_ports_and_settle_without_relay_data", "--ignored", "--nocapture"])
            .env(TEST_KEY, "41".repeat(32)).output().unwrap();
        let stdout = String::from_utf8(output.stdout).unwrap();
        let stderr = String::from_utf8(output.stderr).unwrap();
        assert!(output.status.success(), "{stdout}\n{stderr}");
        assert!(
            stdout.contains("stock QUIC controls: settled=1 bad_pin=0 relay_routes=0 requests=4"),
            "{stdout}"
        );
        let events: Vec<Value> = stderr
            .lines()
            .filter_map(|line| serde_json::from_str::<Value>(line).ok())
            .filter(|value| value["event"] == "fleetTransferCompletion")
            .collect();
        assert_eq!(events.len(), 2, "{stderr}");
        assert_eq!(events[0]["receipt"], events[1]["receipt"]);
        assert_ne!(events[0]["evidence"], events[1]["evidence"]);
        let sql: Value = serde_json::from_str(
            stdout
                .lines()
                .find_map(|line| line.strip_prefix("STOCK-QUIC-SQL "))
                .unwrap(),
        )
        .unwrap();
        assert_eq!(events[0]["receipt"], sql);
        println!("STOCK-QUIC-SQL {sql}");
        for event in events {
            println!("{event}");
        }
        print!("{stdout}");
        return;
    }
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap()
        .block_on(run_controls(true, true, false));
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "OpenSSL for stock peer-initiator fixture certificates"]
fn stock_peer_initiator_sessions_use_target_dialer() {
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "relay::setup_control::tests::stock_candidate_relay_tests::stock_peer_initiator_child",
            "--ignored",
            "--nocapture",
        ])
        .env(TEST_KEY, "41".repeat(32))
        .output()
        .unwrap();
    let stdout = String::from_utf8(output.stdout).unwrap();
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(output.status.success(), "{stdout}\n{stderr}");
    assert!(
        stdout.contains("STOCK-PREFERRED direct bytes=131073"),
        "{stdout}\n{stderr}"
    );
    print!("{stdout}");
}

#[cfg(target_os = "linux")]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "subprocess environment isolation for stock peer-initiator fixture"]
async fn stock_peer_initiator_child() {
    assert!(std::env::var_os(TEST_KEY).is_some());
    run_controls_with_initiator(true, true, true, true).await;
}

async fn stun_fixture(
    silent: bool,
    mapped_target: Option<SocketAddr>,
) -> (
    SocketAddr,
    [SocketAddr; 2],
    tokio::task::JoinHandle<(tokio::net::UdpSocket, Vec<SocketAddr>)>,
) {
    let server = tokio::net::UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let server_addr = server.local_addr().unwrap();
    let a = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
    let b = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
    let addresses = [a.local_addr().unwrap(), b.local_addr().unwrap()];
    let task = tokio::spawn(async move {
        let mut hits = Vec::new();
        for _ in 0..2 {
            let mut request = [0; 64];
            let (len, from) = server.recv_from(&mut request).await.unwrap();
            assert_eq!(len, 20);
            assert_eq!(&request[..8], &[0, 1, 0, 0, 0x21, 0x12, 0xa4, 0x42]);
            assert!(addresses.contains(&from) && !hits.contains(&from));
            hits.push(from);
            if silent {
                continue;
            }
            let mapped = if from == addresses[1] {
                mapped_target.unwrap_or(from)
            } else {
                from
            };
            let SocketAddr::V4(from_v4) = mapped else {
                panic!("expected IPv4")
            };
            let mut reply = [0; 32];
            reply[..20].copy_from_slice(&request[..20]);
            reply[..4].copy_from_slice(&[1, 1, 0, 12]);
            reply[20..26].copy_from_slice(&[0, 1, 0, 8, 0, 1]);
            reply[26..28].copy_from_slice(&from_v4.port().to_be_bytes());
            reply[28..].copy_from_slice(&from_v4.ip().octets());
            assert_eq!(server.send_to(&reply, from).await.unwrap(), reply.len());
        }
        (server, hits)
    });
    (server_addr, addresses, task)
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires same-source FERROC_TEST_BINARY and OpenSSL fixture certificates"]
fn stock_preferred_agents_use_exclusive_carriers() {
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "relay::setup_control::tests::stock_candidate_relay_tests::stock_preferred_child",
            "--ignored",
            "--nocapture",
        ])
        .env(TEST_KEY, "41".repeat(32))
        .output()
        .unwrap();
    let stdout = String::from_utf8(output.stdout).unwrap();
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(output.status.success(), "{stdout}\n{stderr}");
    for expected in [
        "STOCK-PREFERRED direct bytes=131073",
        "STOCK-PREFERRED fallback bytes=131073",
        "STOCK-PREFERRED bad-pin rejected",
        "STOCK-PREFERRED negative-configs=3",
    ] {
        assert!(stdout.contains(expected), "{stdout}\n{stderr}");
    }
    print!("{stdout}");
}

#[cfg(target_os = "linux")]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "subprocess environment isolation for stock preferred agent fixture"]
async fn stock_preferred_child() {
    assert!(std::env::var_os(TEST_KEY).is_some());
    run_controls(true, true, true).await;
}

#[cfg(target_os = "linux")]
fn agent_command(
    binary: &std::path::Path,
    data: &std::path::Path,
    config: &std::path::Path,
    url: &str,
    device: &str,
) -> tokio::process::Command {
    let mut cmd = tokio::process::Command::new(binary);
    cmd.arg("--allow-dir")
        .arg(data)
        .args([
            "agent",
            "--relay",
            url,
            "--device-id",
            device,
            "--no-proxy",
            "--fleet-setup",
        ])
        .arg(config)
        .arg("--home")
        .arg(data.join(device))
        .env("FERROC_TOKEN", token(device))
        .kill_on_drop(true);
    cmd
}

#[cfg(target_os = "linux")]
fn completion_events(log: &str) -> Vec<Value> {
    log.lines()
        .filter_map(|s| serde_json::from_str::<Value>(s).ok())
        .filter(|v| v["event"] == "fleetTransferCompletion")
        .collect()
}

async fn run_controls(live: bool, direct: bool, preferred: bool) {
    run_controls_with_initiator(live, direct, preferred, false).await;
}

async fn run_controls_with_initiator(
    live: bool,
    direct: bool,
    preferred: bool,
    peer_initiator: bool,
) {
    let root = tempfile::tempdir().unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let relay = Relay::new(
        &root.path().join("relay.db"),
        &url,
        "PUBLIC STOCK CANDIDATE TEST PASSWORD",
    )
    .unwrap();
    enroll(&relay, A);
    enroll(&relay, B);
    let broker = Arc::new(SetupBroker::default());
    let fleet = Arc::new(FleetRelay::new());
    let control = Arc::new(RouteControl::new(
        broker.scope(),
        fleet.clone(),
        ApprovedDataRoutes::empty(),
    ));
    let approvals = control.local_approvals();
    let router = relay
        .clone()
        .router_extra(crate::fleet::relay_channel::routes(fleet.clone()))
        .layer(axum::Extension(broker))
        .layer(axum::Extension(control.clone()));
    let server = tokio::spawn(async move {
        axum::serve(listener, router).await.unwrap();
    });

    let fleet_id = Uuid::new_v4();
    let directory = root.path();
    let identity = |name: &str, device| {
        IdentityStore::create(
            &directory.join(name),
            Protection::supplied_key(Zeroizing::new([0x41; 32])).unwrap(),
            fleet_id,
            device,
        )
        .unwrap()
    };
    let a = identity("identity-a", A);
    let b = identity("identity-b", B);
    let ka = a.create_identity().unwrap();
    let kb = b.create_identity().unwrap();
    let fa = a.local_fingerprint().unwrap();
    let fb = b.local_fingerprint().unwrap();
    a.enroll_peer(
        PeerApproval::verify(fleet_id, B, kb.public(), &fb).unwrap(),
        "peer-b",
        1,
    )
    .unwrap();
    b.enroll_peer(
        PeerApproval::verify(fleet_id, A, ka.public(), &fa).unwrap(),
        "peer-a",
        1,
    )
    .unwrap();
    a.set_peer_endpoint(B, EndpointSlot::Primary, &url, &fb)
        .unwrap();
    b.set_peer_endpoint(A, EndpointSlot::Primary, &url, &fa)
        .unwrap();
    let data = if direct {
        directory.join("data")
    } else {
        directory.to_path_buf()
    };
    let source = data.join("source.bin");
    let payload = if direct {
        (0..131_073).map(|i| (i % 251) as u8).collect::<Vec<_>>()
    } else {
        b"abc".to_vec()
    };
    let tls = directory.join("tls");
    let db = directory.join("private/host.db");
    if direct {
        #[cfg(any(windows, target_os = "linux"))]
        {
            std::fs::create_dir(&tls).unwrap();
            crate::fleet::quic_probe::tests::stock_private_material(&tls);
            crate::fleet::quic_probe::tests::stock_private_db(&db, &data);
        }
        #[cfg(not(any(windows, target_os = "linux")))]
        unreachable!();
    }
    std::fs::write(&source, &payload).unwrap();
    let cases: &[(bool, bool)] = if peer_initiator {
        &[(false, false)]
    } else if preferred {
        &[(true, false), (false, false), (false, true)]
    } else if direct {
        &[(true, false), (false, false)]
    } else if live {
        &[(true, false), (false, true), (false, false)]
    } else {
        &[(true, false), (false, false)]
    };
    let mut requests = 0;
    for &(mismatched, silent) in cases {
        let bad_pin = direct && mismatched;
        let blackhole = if preferred && silent {
            Some(tokio::net::UdpSocket::bind("127.0.0.1:0").await.unwrap())
        } else {
            None
        };
        let mapping = blackhole
            .as_ref()
            .map(|socket| socket.local_addr().unwrap());
        let stun = if live {
            Some(stun_fixture(silent && !preferred, mapping).await)
        } else {
            None
        };
        let (stun_server, sockets) = stun
            .as_ref()
            .map(|(server, sockets, _)| (*server, *sockets))
            .unwrap_or_else(|| {
                (
                    "192.0.2.20:3478".parse().unwrap(),
                    [
                        "192.0.2.21:45001".parse().unwrap(),
                        "192.0.2.22:45002".parse().unwrap(),
                    ],
                )
            });
        let id = Uuid::new_v4();
        let target = data.join(format!("target-{id}.bin"));
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_millis() as u64;
        let issued = now - 1_000;
        let job = JobSpec {
            version: JOB_VERSION,
            fleet_id,
            source_device: device_digest(A).unwrap(),
            target_device: device_digest(B).unwrap(),
            transfer_id: Uuid::new_v4(),
            file_id: Uuid::new_v4(),
            source_path: source.to_str().unwrap().into(),
            destination_path: target.to_str().unwrap().into(),
            bytes_total: payload.len() as u64,
            sha256: sha2::Sha256::digest(&payload).into(),
            overwrite: false,
            pre_image_sha256: None,
            route: if direct && !preferred {
                RoutePolicy::DirectOnly
            } else {
                RoutePolicy::DirectPreferred
            },
            deadline_ms: issued + 120_000,
            idempotency_key: id.to_string(),
        };
        let grant = propose(
            job,
            ProposalOptions {
                source_session: Uuid::new_v4(),
                target_session: Uuid::new_v4(),
                profile: LeaseProfile::SingleOwner,
                issued_at_ms: issued,
                lease_ms: 60_000,
                chunk_bytes: 65536,
            },
        )
        .unwrap();
        if preferred {
            approvals
                .approve_fallback(
                    id,
                    A,
                    B,
                    grant.clone(),
                    Duration::from_secs(10),
                    std::time::Instant::now() + Duration::from_secs(20),
                )
                .unwrap();
        } else if direct {
            let relay_approval =
                approvals.approve_fresh(id, A, B, grant.clone(), Duration::from_secs(10));
            assert!(relay_approval.is_err(), "relay approved a DirectOnly job");
        } else {
            approvals
                .approve_fresh(id, A, B, grant.clone(), Duration::from_secs(10))
                .unwrap();
        }
        let make_config = |device,
                           peer,
                           fingerprint: String,
                           role,
                           identity,
                           observed_local,
                           observed_peer| {
            let binding = &grant.grant().binding;
            let mut value = json!({"version":2,"identityStore":directory.join(identity),"fleet":fleet_id,"device":device,
                "protection":{"kind":"suppliedKeyEnv","name":TEST_KEY},"peer":{"device":peer,"fingerprint":fingerprint,"slot":"primary","profile":"singleOwner"},
                "rounds":[{"id":id,"role":role,"job":grant.job(),"sourceSession":binding.source_session,"targetSession":binding.target_session,"authorizationId":binding.authorization_id,"keyEpoch":binding.key_epoch,"chunkBytes":65536,"issuedAtMs":issued,"leaseMs":60000}],
                "dataRoutes":true,"leaseAuthority":{"kind":"singleOwnerSystemClock","uncertaintyMs":10},
                "candidateExchange":{"server":stun_server,"observedPeer":observed_peer,"issuedAtMs":issued,"expiresAtMs":issued+50000}});
            value["candidateExchange"][if live { "localBind" } else { "observedLocal" }] =
                json!(observed_local);
            if direct {
                let (mine, theirs) = if peer_initiator {
                    if device == A {
                        ("server", "client")
                    } else {
                        ("client", "server")
                    }
                } else if device == A {
                    ("client", "server")
                } else {
                    ("server", "client")
                };
                let peer_cert = std::fs::read(tls.join(format!("{theirs}.der"))).unwrap();
                let pin = if bad_pin && device == A {
                    "00".repeat(32)
                } else {
                    format!("{:x}", sha2::Sha256::digest(peer_cert))
                };
                value["dataRoutes"] = json!(preferred);
                if preferred {
                    value["candidateExchange"]["allowRelayFallback"] = json!(true);
                }
                value["candidateExchange"]["directQuic"] = json!({"localCertDer":tls.join(format!("{mine}.der")),"localKeyPkcs8Der":tls.join(format!("{mine}.private.der")),"peerCaDer":tls.join("root.der"),"peerLeafSha256":pin,"serverName":"localhost"});
                if peer_initiator {
                    value["candidateExchange"]["directQuic"]["carrierInitiator"] =
                        json!("peerRole");
                }
                value["transfer"] = if device == A {
                    json!({"windowChunks":4})
                } else {
                    json!({"windowChunks":4,"hostDb":db,"linuxAnonymousStage":cfg!(target_os = "linux")})
                };
            }
            let path = directory.join(format!("{device}-{id}.json"));
            std::fs::write(&path, serde_json::to_vec(&value).unwrap()).unwrap();
            (SetupProvision::load(&path, device).unwrap(), path)
        };
        let (source, source_config) = make_config(
            A,
            B,
            fb.hex(),
            "source",
            "identity-a",
            sockets[0],
            if mismatched && !direct {
                "192.0.2.100:45009".parse::<SocketAddr>().unwrap()
            } else {
                mapping.unwrap_or(sockets[1])
            },
        );
        let (target_provision, target_config) = make_config(
            B,
            A,
            fa.hex(),
            "target",
            "identity-b",
            sockets[1],
            if mismatched && !direct {
                "192.0.2.101:45009".parse::<SocketAddr>().unwrap()
            } else {
                sockets[0]
            },
        );
        let credentials = |device: &str| Credentials {
            relay_url: url.clone(),
            device_id: device.into(),
            device_token: token(device),
            name: device.into(),
            paired_at: String::new(),
        };
        let runtime = || {
            let mut policy = Policy::new(vec![data.clone()], false).unwrap();
            policy.network = Network::direct();
            Arc::new(Runtime::new(policy))
        };
        #[cfg(target_os = "linux")]
        if preferred {
            let binary = std::path::PathBuf::from(
                std::env::var_os("FERROC_TEST_BINARY")
                    .expect("same-source stock agent binary required"),
            )
            .canonicalize()
            .unwrap();
            let opts =
                |path: &std::path::Path, device| agent_command(&binary, &data, path, &url, device);
            if bad_pin {
                // Reject locally before any connection, including config that would otherwise request relay immediately.
                let value: Value =
                    serde_json::from_slice(&std::fs::read(&source_config).unwrap()).unwrap();
                for (i, marker) in [
                    "allowRelayFallback requires directQuic",
                    "allowRelayFallback requires DirectPreferred",
                    "allowRelayFallback requires DirectPreferred",
                ]
                .into_iter()
                .enumerate()
                {
                    let mut invalid = value.clone();
                    match i {
                        0 => {
                            invalid["candidateExchange"]
                                .as_object_mut()
                                .unwrap()
                                .remove("directQuic");
                        }
                        1 => invalid["dataRoutes"] = json!(false),
                        _ => invalid["rounds"][0]["job"]["route"] = json!("directOnly"),
                    }
                    let path = directory.join(format!("invalid-{i}.json"));
                    std::fs::write(&path, serde_json::to_vec(&invalid).unwrap()).unwrap();
                    let out = timeout(Duration::from_secs(5), opts(&path, A).output())
                        .await
                        .unwrap()
                        .unwrap();
                    assert_eq!(out.status.code(), Some(1));
                    let err = String::from_utf8(out.stderr).unwrap();
                    assert!(err.contains(marker), "{err}");
                    assert!(relay.devices.lock().unwrap().is_empty());
                }
                println!("STOCK-PREFERRED negative-configs=3");
            }
            let mut target_cmd = opts(&target_config, B);
            let mut target_agent = target_cmd
                .stdout(std::process::Stdio::piped())
                .stderr(std::process::Stdio::piped())
                .spawn()
                .unwrap();
            let target_pid = target_agent.id().unwrap();
            timeout(Duration::from_secs(5), async {
                loop {
                    if relay.devices.lock().unwrap().contains_key(B) {
                        break;
                    }
                    assert!(
                        target_agent.try_wait().unwrap().is_none(),
                        "target pre-welcome exit"
                    );
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
            })
            .await
            .unwrap();
            assert_eq!(
                std::fs::read_link(format!("/proc/{target_pid}/exe")).unwrap(),
                binary
            );
            let mut source_cmd = opts(&source_config, A);
            let source_agent = source_cmd
                .stdout(std::process::Stdio::piped())
                .stderr(std::process::Stdio::piped())
                .spawn()
                .unwrap();
            let source_pid = source_agent.id().unwrap();
            assert_eq!(
                std::fs::read_link(format!("/proc/{source_pid}/exe")).unwrap(),
                binary
            );
            println!("STOCK-PREFERRED image={}", binary.display());
            let (a, b) = timeout(Duration::from_secs(14), async {
                tokio::join!(
                    source_agent.wait_with_output(),
                    target_agent.wait_with_output()
                )
            })
            .await
            .unwrap();
            let (a, b) = (a.unwrap(), b.unwrap());
            let (ae, be) = (
                String::from_utf8(a.stderr).unwrap(),
                String::from_utf8(b.stderr).unwrap(),
            );
            println!(
                "STOCK-PREFERRED pids={source_pid}/{target_pid} exit={:?}/{:?}\nSOURCE\n{ae}\nTARGET\n{be}",
                a.status.code(),
                b.status.code()
            );
            let (ta, tb) = (completion_events(&ae), completion_events(&be));
            let rt = runtime();
            let host = rt
                .open_fleet_host(&db, crate::fleet::inventory::InventoryLimits::default())
                .unwrap();
            let row = host
                .get(&crate::fleet::journal::JobKey::from_job(grant.job()))
                .unwrap();
            assert_eq!(host.inventory().unwrap().recorded_usage(), (0, 0));
            if bad_pin {
                assert_eq!([a.status.code(), b.status.code()], [Some(1), Some(1)]);
                assert!(ae.contains("certificate"), "{ae}");
                assert!(ta.is_empty() && tb.is_empty() && row.is_none() && !target.exists());
                assert!(control.peers(id).is_err());
                println!("STOCK-PREFERRED bad-pin rejected");
            } else {
                assert!(
                    a.status.success() && b.status.success(),
                    "source={ae}; target={be}"
                );
                assert_eq!((ta.len(), tb.len()), (1, 1));
                assert_eq!(ta[0]["evidence"], "peerReportedCompleted");
                assert_eq!(tb[0]["evidence"], "targetSettledLocally");
                assert_eq!(ta[0]["jobDigest"], json!(grant.grant().job_digest));
                assert_eq!(ta[0]["jobDigest"], tb[0]["jobDigest"]);
                assert_eq!(ta[0]["receipt"], tb[0]["receipt"]);
                let row = row.unwrap();
                assert_eq!(row.phase(), crate::fleet::state::Phase::Completed);
                assert_eq!(ta[0]["receipt"], json!(row.receipt().unwrap()));
                assert_eq!(std::fs::read(&target).unwrap(), payload);
                assert_eq!(
                    row.receipt().unwrap().sha256,
                    <[u8; 32]>::from(sha2::Sha256::digest(&payload))
                );
                if let Some(sink) = blackhole {
                    let mut packet = [0; 1500];
                    let (len, from) = timeout(Duration::from_secs(1), sink.recv_from(&mut packet))
                        .await
                        .unwrap()
                        .unwrap();
                    assert!(len >= 1200 && from == sockets[0]);
                    assert_eq!(control.peers(id).unwrap().map(|peer| peer.device), [A, B]);
                    assert!(
                        ae.contains("preferred relay ticket verified")
                            && be.contains("preferred relay ticket verified")
                    );
                    assert!(
                        !ae.contains("preferred QUIC carrier selected")
                            && !be.contains("preferred QUIC carrier selected")
                    );
                    println!(
                        "STOCK-PREFERRED fallback bytes={} receipt={}",
                        payload.len(),
                        ta[0]["receipt"]
                    );
                } else {
                    assert!(control.peers(id).is_err());
                    assert!(
                        ae.contains("preferred QUIC carrier selected")
                            && be.contains("preferred QUIC carrier selected")
                    );
                    assert!(
                        !ae.contains("preferred relay ticket verified")
                            && !be.contains("preferred relay ticket verified")
                    );
                    println!(
                        "STOCK-PREFERRED direct bytes={} receipt={}",
                        payload.len(),
                        ta[0]["receipt"]
                    );
                }
            }
            host.close().unwrap();
            offline(&relay).await;
            assert_eq!(fleet.test_pair_count(), 0);
            let (_, _, task) = stun.unwrap();
            let (_, hits) = timeout(Duration::from_secs(2), task)
                .await
                .unwrap()
                .unwrap();
            requests += hits.len();
            continue;
        }
        #[cfg(not(target_os = "linux"))]
        let _ = (source_config, target_config);

        let (stop, stop_b) = tokio::sync::watch::channel(false);
        let stop_a = stop.subscribe();
        let (ready, ready_rx) = mpsc::channel(1);
        let creds_b = credentials(B);
        let target_rt = runtime();
        let b = tokio::spawn(async move {
            run_with_setup_observed_until(
                target_rt,
                &creds_b,
                &target_provision,
                false,
                &|event| {
                    if event == AgentEvent::Connected {
                        let _ = ready.try_send(());
                    }
                },
                stop_b,
            )
            .await
        });
        let mut ready_rx = ready_rx;
        assert!(
            timeout(Duration::from_secs(5), ready_rx.recv())
                .await
                .unwrap()
                .is_some()
        );
        let creds_a = credentials(A);
        let source_rt = runtime();
        let a = tokio::spawn(async move {
            run_with_setup_observed_until(source_rt, &creds_a, &source, false, &|_| {}, stop_a)
                .await
        });
        if direct {
            let (a, b) = timeout(Duration::from_secs(12), async { tokio::join!(a, b) })
                .await
                .unwrap();
            let a = a.unwrap();
            let b = b.unwrap();
            if bad_pin {
                let source_error = format!("{:#}", a.unwrap_err());
                assert!(
                    source_error.contains("stock direct QUIC admission failed")
                        && source_error.contains("certificate"),
                    "{source_error}"
                );
                assert!(b.is_err(), "target proceeded despite source pin refusal");
            } else {
                assert!(a.is_ok() && b.is_ok(), "source={a:?}; target={b:?}");
            }
            assert!(control.peers(id).is_err());
            assert_eq!(fleet.test_pair_count(), 0);
            #[cfg(any(windows, target_os = "linux"))]
            {
                let rt = runtime();
                let host = rt
                    .open_fleet_host(&db, crate::fleet::inventory::InventoryLimits::default())
                    .unwrap();
                let row = host
                    .get(&crate::fleet::journal::JobKey::from_job(grant.job()))
                    .unwrap();
                assert_eq!(host.inventory().unwrap().recorded_usage(), (0, 0));
                if bad_pin {
                    assert!(row.is_none());
                    assert!(!target.exists());
                } else {
                    let row = row.unwrap();
                    assert_eq!(row.phase(), crate::fleet::state::Phase::Completed);
                    let receipt = row.receipt().unwrap();
                    assert_eq!(
                        receipt.sha256,
                        <[u8; 32]>::from(sha2::Sha256::digest(&payload))
                    );
                    assert_eq!(std::fs::read(&target).unwrap(), payload);
                    println!("STOCK-QUIC-SQL {}", serde_json::to_string(receipt).unwrap());
                }
                host.close().unwrap();
            }
        } else if mismatched || silent {
            let (a, b) = timeout(Duration::from_secs(8), async { tokio::join!(a, b) })
                .await
                .unwrap();
            let errors = [
                format!("{:#}", a.unwrap().unwrap_err()),
                format!("{:#}", b.unwrap().unwrap_err()),
            ];
            let reason = if silent {
                "direct socket observation deadline"
            } else {
                "contradicts our own observation"
            };
            assert!(errors.iter().any(|e| e.contains(reason)), "{errors:?}");
            assert!(control.peers(id).is_err());
            assert_eq!(fleet.test_pair_count(), 0);
        } else {
            timeout(Duration::from_secs(8), async {
                while fleet.test_pair_count() == 0 {
                    tokio::time::sleep(Duration::from_millis(5)).await;
                }
            })
            .await
            .unwrap();
            assert_eq!(fleet.test_pair_count(), 1);
            assert_eq!(control.peers(id).unwrap().map(|p| p.device), [A, B]);
            stop.send(true).unwrap();
            let (a, b) = timeout(Duration::from_secs(8), async { tokio::join!(a, b) })
                .await
                .unwrap();
            a.unwrap().unwrap();
            b.unwrap().unwrap();
        }
        offline(&relay).await;
        assert_eq!(target.exists(), direct && !bad_pin);
        if let Some((_, _, task)) = stun {
            let (_server, hits) = timeout(Duration::from_secs(2), task)
                .await
                .unwrap()
                .unwrap();
            requests += hits.len();
            if direct {
                // Quinn's endpoint task can outlive the last public handle while
                // the connection drains. Observe release without altering the pump.
                let start = tokio::time::Instant::now();
                let mut busy = [0u32; 2];
                let mut rebound = [None, None];
                timeout(Duration::from_secs(3), async {
                    while rebound.iter().any(Option::is_none) {
                        for (i, addr) in sockets.into_iter().enumerate() {
                            if rebound[i].is_none() {
                                match std::net::UdpSocket::bind(addr) {
                                    Ok(socket) => rebound[i] = Some(socket),
                                    Err(err) if err.kind() == std::io::ErrorKind::AddrInUse => {
                                        busy[i] += 1
                                    }
                                    Err(err) => panic!("candidate socket rebind failed: {err}"),
                                }
                            }
                        }
                        if rebound.iter().any(Option::is_none) {
                            tokio::time::sleep(Duration::from_millis(10)).await;
                        }
                    }
                })
                .await
                .unwrap_or_else(|_| {
                    panic!("candidate socket cleanup exceeded observation window: {busy:?}")
                });
                println!(
                    "STOCK-QUIC-RELEASE bad_pin={bad_pin} busy={busy:?} elapsed_ms={}",
                    start.elapsed().as_millis()
                );
            } else {
                let _a = std::net::UdpSocket::bind(sockets[0])
                    .expect("source candidate socket still held");
                let _b = std::net::UdpSocket::bind(sockets[1])
                    .expect("target candidate socket still held");
            }
        }
    }
    server.abort();
    let _ = server.await;
    if peer_initiator {
        assert_eq!(requests, 2);
        println!("STOCK-PREFERRED peer-initiator STUN requests={requests}");
    } else if preferred {
        assert_eq!(requests, 6);
        println!("STOCK-PREFERRED distinct STUN requests={requests}");
    } else if direct {
        assert_eq!(requests, 4);
        println!("stock QUIC controls: settled=1 bad_pin=0 relay_routes=0 requests={requests}");
    } else if live {
        assert_eq!(requests, 6);
        println!("stock STUN controls: consistent=1 conflicting=0 silent=0 requests={requests}");
    } else {
        println!("stock candidate controls: consistent=1 conflicting=0");
    }
}
