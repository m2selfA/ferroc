//! Two-host direct DATA harness. Test-only; the role comes from the environment.
use super::*;
use crate::fleet::{
    inventory::InventoryLimits,
    job::{LeaseProfile, RoutePolicy},
    journal::JobKey,
    quic_probe::{
        DirectListener, dial_direct,
        tests::{fixture, trust},
    },
    relay_io::{run_source, run_target},
    route_strategy::{DirectFailure, FailureAction, RoutePlan, RoutePreference},
    route_switch::{RouteSwitch, SwitchState},
    source_window::SourceWindow,
};
use crate::{config::Policy, network::Network, runtime::Runtime};
use std::net::SocketAddr;
use std::time::Duration;

fn var(name: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| panic!("missing environment {name}"))
}

fn hex32(value: &[u8; 32]) -> String {
    value.iter().map(|b| format!("{b:02x}")).collect()
}

fn hex32_decode(text: &str) -> [u8; 32] {
    assert_eq!(text.len(), 64, "seed/digest must be 32 hex bytes");
    let mut out = [0u8; 32];
    for (i, byte) in out.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&text[i * 2..i * 2 + 2], 16).unwrap();
    }
    out
}

fn seeded_uuid(seed: &[u8; 32], tag: u8) -> Uuid {
    let mut input = *seed;
    input[0] ^= tag;
    let digest = Sha256::digest(input);
    let mut raw = [0u8; 16];
    raw.copy_from_slice(&digest[..16]);
    Uuid::from_bytes(raw)
}

/// Both hosts derive the identical job and grant from the seed and descriptor.
fn seeded_grant(root: &str, seed: &[u8; 32], bytes: u64, sha: [u8; 32]) -> ValidatedGrant {
    seeded_grant_paths(root, root, seed, bytes, sha)
}

fn seeded_grant_paths(
    source_root: &str,
    target_root: &str,
    seed: &[u8; 32],
    bytes: u64,
    sha: [u8; 32],
) -> ValidatedGrant {
    let job = JobSpec {
        version: crate::fleet::job::JOB_VERSION,
        fleet_id: seeded_uuid(seed, 1),
        source_device: device_digest("source-A").unwrap(),
        target_device: device_digest("target-B").unwrap(),
        transfer_id: seeded_uuid(seed, 2),
        file_id: seeded_uuid(seed, 3),
        source_path: format!("{source_root}/source/input.bin"),
        destination_path: format!("{target_root}/target/output.bin"),
        bytes_total: bytes,
        sha256: sha,
        overwrite: false,
        pre_image_sha256: None,
        route: RoutePolicy::DirectPreferred,
        deadline_ms: fixture_window().0,
        idempotency_key: format!("q2h-{}", hex32(seed)),
    };
    FileGrant {
        binding: Binding {
            fleet_id: job.fleet_id,
            source_device: job.source_device,
            target_device: job.target_device,
            source_session: seeded_uuid(seed, 4),
            target_session: seeded_uuid(seed, 5),
            transfer_id: job.transfer_id,
            file_id: job.file_id,
            authorization_id: seeded_uuid(seed, 6),
            key_epoch: seeded_uuid(seed, 7),
        },
        job_digest: job.digest().unwrap(),
        permission: Permission::SendFileNoClobber,
        chunk_bytes: 65_536,
        issued_at_ms: 100,
        expires_at_ms: 100 + fixture_window().3,
    }
    .validate_for_profile(job, LeaseProfile::SingleOwner)
    .unwrap()
}

fn descriptor(root: &str) -> (u64, [u8; 32]) {
    let raw = std::fs::read(format!("{root}/descriptor.json")).unwrap();
    let value: serde_json::Value = serde_json::from_slice(&raw).unwrap();
    (
        value["bytes"].as_u64().unwrap(),
        hex32_decode(value["sha256"].as_str().unwrap()),
    )
}

fn save(path: &str, value: serde_json::Value) {
    std::fs::write(path, serde_json::to_vec_pretty(&value).unwrap()).unwrap();
}

fn peer_initiator() -> bool {
    std::env::var("FERROC_Q2H_CARRIER_INITIATOR").as_deref() == Ok("peerRole")
}

#[tokio::test]
#[ignore = "two-host harness: driven by FERROC_Q2H_* environment"]
async fn two_host_direct_data_environment_driven() {
    let role = var("FERROC_Q2H_ROLE");
    let root = var("FERROC_Q2H_ROOT");
    let cert_root =
        std::env::var("FERROC_Q2H_CERT_ROOT").unwrap_or_else(|_| format!("{root}/certs"));
    let descriptor_root =
        std::env::var("FERROC_Q2H_DESCRIPTOR_ROOT").unwrap_or_else(|_| root.clone());
    let job_root = std::env::var("FERROC_Q2H_JOB_ROOT").unwrap_or_else(|_| root.clone());
    let job_source_root =
        std::env::var("FERROC_Q2H_JOB_SOURCE_ROOT").unwrap_or_else(|_| job_root.clone());
    let job_target_root =
        std::env::var("FERROC_Q2H_JOB_TARGET_ROOT").unwrap_or_else(|_| job_root.clone());
    let out = var("FERROC_Q2H_OUT");
    let certs = std::path::PathBuf::from(&cert_root);
    if std::env::var("FERROC_Q2H_GEN_CERTS").as_deref() == Ok("1") {
        std::fs::create_dir_all(&certs).unwrap();
        fixture(&certs);
    }
    let seed = hex32_decode(&var("FERROC_Q2H_SEED"));
    let local: SocketAddr = std::env::var("FERROC_Q2H_LOCAL")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or_else(|| "127.0.0.1:0".parse().unwrap());
    let peer: SocketAddr = std::env::var("FERROC_Q2H_PEER")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or_else(|| "127.0.0.1:9".parse().unwrap());
    let plan = RoutePlan::new(
        &Network::direct(),
        RoutePreference::DirectOnly,
        Duration::from_secs(150),
    )
    .unwrap();
    // Approved lazily: the STUN and relay roles never need a direct pair.
    let addresses = || plan.approve_direct_addresses(local, peer).unwrap();
    let base = std::path::Path::new(&root);

    if role == "probe-target" || role == "probe-source" {
        // Carrier-only gate: use a shared absolute path spelling that is valid
        // on both Unix and Windows, but never open it. File path portability is
        // a separate JobSpec fixture contract from direct carrier reachability.
        let grant = seeded_grant_paths(
            "C:/ferroc-peer-carrier-v1",
            "C:/ferroc-peer-carrier-v1",
            &seed,
            std::env::var("FERROC_Q2H_PROBE_BYTES")
                .ok()
                .and_then(|value| value.parse().ok())
                .unwrap_or(0),
            if std::env::var("FERROC_Q2H_PROBE_BYTES").is_ok() {
                [7; 32]
            } else {
                [0; 32]
            },
        );
        let link = if role == "probe-target" {
            crate::fleet::quic_probe::dial_direct_as(
                &plan,
                plan.approve_direct_addresses(local, peer).unwrap(),
                "localhost",
                trust(&certs, "client", "server"),
                &grant,
                Direction::TargetToSource,
            )
            .await
            .unwrap_or_else(|error| panic!("target carrier probe: {error:#}"))
        } else {
            let listener = DirectListener::bind(
                &plan,
                plan.approve_direct_addresses(local, peer).unwrap(),
                trust(&certs, "server", "client"),
                &grant,
            )
            .unwrap();
            listener
                .accept_as(Direction::SourceToTarget)
                .await
                .unwrap_or_else(|error| panic!("source carrier probe: {error:#}"))
        };
        // Keep the authenticated carrier alive briefly so the listener's final
        // READY marker is observable by the dialer before the probe exits. The
        // real file pump owns the link beyond this point.
        tokio::time::sleep(Duration::from_millis(250)).await;
        drop(link);
        save(
            &out,
            serde_json::json!({
                "role": role,
                "carrier": "direct",
                "initiator": "peerRole",
                "grantDigest": hex32(&grant.digest()),
                "bytes": 0,
            }),
        );
    } else if role == "target" {
        if !base.exists() {
            make_directory(base).unwrap();
        }
        if !base.join("target").exists() {
            make_directory(&base.join("target")).unwrap();
        }
        let db = base.join("target/host.db");
        if !db.exists() {
            drop(new_private(&db).unwrap());
        }
        let (bytes, sha) = descriptor(&descriptor_root);
        let grant = seeded_grant_paths(&job_source_root, &job_target_root, &seed, bytes, sha);
        eprintln!(
            "Q2H-GRANT role=target sourcePath={} destinationPath={} digest={}",
            grant.job().source_path,
            grant.job().destination_path,
            hex32(&grant.digest())
        );
        let rt = Runtime::new(Policy::new(vec![base.join("target")], false).unwrap());
        let host = rt.open_fleet_host(&db, InventoryLimits::default()).unwrap();
        host.resume().unwrap();
        let peer_role = peer_initiator();
        let link = if peer_role {
            crate::fleet::quic_probe::dial_direct_as(
                &plan,
                addresses(),
                "localhost",
                trust(&certs, "client", "server"),
                &grant,
                Direction::TargetToSource,
            )
            .await
            .unwrap_or_else(|error| panic!("target dial: {error:#}"))
        } else {
            let server = DirectListener::bind(
                &plan,
                addresses(),
                trust(&certs, "server", "client"),
                &grant,
            )
            .unwrap();
            save(
                &format!("{root}/target-addr.json"),
                serde_json::json!({"addr": server.local_addr().unwrap().to_string()}),
            );
            server
                .accept()
                .await
                .unwrap_or_else(|error| panic!("target accept: {error:#}"))
        };
        let _ = peer_role;

        #[cfg(target_os = "linux")]
        let receiver = host
            .admit_linux_anonymous_receiver(records(&grant, Direction::TargetToSource))
            .unwrap();
        #[cfg(windows)]
        let receiver = host
            .admit_receiver(records(&grant, Direction::TargetToSource))
            .unwrap();
        let receipt = run_target(receiver, link).await.unwrap();
        let sql = host.get(&JobKey::from_job(grant.job())).unwrap().unwrap();
        let debt = host.inventory().unwrap().recorded_usage();
        let published = std::fs::read(base.join("target/output.bin")).unwrap();
        let published_sha: [u8; 32] = Sha256::digest(&published).into();
        save(
            &out,
            serde_json::json!({
                "role": "target",
                "receipt": receipt,
                "sqlReceipt": sql.receipt(),
                "phase": format!("{:?}", sql.phase()),
                "publishedBytes": published.len(),
                "publishedSha256": hex32(&published_sha),
                "debt": [debt.0, debt.1],
            }),
        );
        host.close().unwrap();
    } else if role == "punch-wait" {
        // Observe the reflexive address on a socket we keep, then wait to see
        // whether an inbound datagram can traverse the NAT mapping it created.
        // This proves the NAT property only; QUIC would still need this socket.
        let socket = tokio::net::UdpSocket::bind(local).await.unwrap();
        let reflexive = crate::fleet::stun::observe_on(&socket, peer, Duration::from_secs(3))
            .await
            .expect("STUN observation on the kept socket");
        save(
            &format!("{root}/punch-ready.json"),
            serde_json::json!({
                "role": "punch-wait",
                "local": local.to_string(),
                "reflexive": reflexive.to_string(),
            }),
        );
        let mut buffer = [0u8; 256];
        let inbound =
            tokio::time::timeout(Duration::from_secs(20), socket.recv_from(&mut buffer)).await;
        let record = match inbound {
            Ok(Ok((len, from))) => serde_json::json!({
                "sawInbound": true,
                "inboundFrom": from.to_string(),
                "bytes": len,
            }),
            Ok(Err(error)) => serde_json::json!({
                "sawInbound": false,
                "error": error.to_string(),
            }),
            Err(_) => serde_json::json!({
                "sawInbound": false,
                "error": "no inbound datagram within 20s",
            }),
        };
        let mut out_value = serde_json::json!({
            "role": "punch-wait",
            "local": local.to_string(),
            "reflexive": reflexive.to_string(),
        });
        if let (Some(map), Some(extra)) = (out_value.as_object_mut(), record.as_object()) {
            for (key, value) in extra {
                map.insert(key.clone(), value.clone());
            }
        }
        save(&out, out_value);
    } else if role == "claim-sign" {
        // Sign a claim about this host's reachable address. No dial, no approval.
        use crate::fleet::auth::IdentityKey;
        use crate::fleet::candidate::{DirectClaim, SigningMessage, session_digest};
        let seed_byte: u8 = var("FERROC_Q2H_CLAIM_SEED").parse().unwrap();
        let identity = IdentityKey::from_test_seed([seed_byte; 32]);
        let advertise: SocketAddr = var("FERROC_Q2H_ADVERTISE").parse().unwrap();
        let issued: u64 = var("FERROC_Q2H_ISSUED_MS").parse().unwrap();
        let claim = DirectClaim::new(peer, advertise, issued, issued + 60_000).unwrap();
        let session = session_digest(&std::fs::read(base.join("descriptor.json")).unwrap());
        let signer_role = if std::env::var("FERROC_Q2H_CLAIM_ROLE").as_deref() == Ok("target") {
            Direction::TargetToSource
        } else {
            Direction::SourceToTarget
        };
        let message = SigningMessage {
            claim: &claim,
            role: signer_role,
            session: &session,
            expected_identity: &identity.public(),
        };
        let signature = identity.sign_candidate_claim(&message).unwrap();
        let hex64: String = signature.iter().map(|b| format!("{b:02x}")).collect();
        save(
            &out,
            serde_json::json!({
                "role": "claim-sign",
                "server": claim.server().to_string(),
                "observed": claim.observed().to_string(),
                "issuedMs": issued,
                "expiresMs": issued + 60_000,
                "signerRole": format!("{signer_role:?}"),
                "signerKey": hex32(&identity.public()),
                "signature": hex64,
                "session": hex32(&session),
            }),
        );
    } else if role == "claim-source" {
        // Verify the peer's claim, then dial the address it names. The manual
        // peer address is not used: nothing here reads FERROC_Q2H_PEER.
        use crate::fleet::auth::IdentityKey;
        use crate::fleet::candidate::{DirectClaim, session_digest};
        use crate::fleet::quic_probe::tests::{fixture, trust};
        let raw = std::fs::read(base.join("peer-claim.json")).unwrap();
        let value: serde_json::Value = serde_json::from_slice(&raw).unwrap();
        let server: SocketAddr = value["server"].as_str().unwrap().parse().unwrap();
        let observed: SocketAddr = value["observed"].as_str().unwrap().parse().unwrap();
        let issued = value["issuedMs"].as_u64().unwrap();
        let expires = value["expiresMs"].as_u64().unwrap();
        let claim = DirectClaim::new(server, observed, issued, expires).unwrap();
        let session = session_digest(&std::fs::read(base.join("descriptor.json")).unwrap());
        let pinned =
            IdentityKey::from_test_seed([var("FERROC_Q2H_PEER_SEED").parse().unwrap(); 32]);
        let mut signature = [0u8; 64];
        let hex = value["signature"].as_str().unwrap();
        for (i, slot) in signature.iter_mut().enumerate() {
            *slot = u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).unwrap();
        }
        // The signer's role is inside the signed bytes, so the verifier must
        // expect the role that corresponds to this direction.
        let expected_role = if std::env::var("FERROC_Q2H_CLAIM_ROLE").as_deref() == Ok("source") {
            Direction::SourceToTarget
        } else {
            Direction::TargetToSource
        };
        claim
            .verify(&pinned.public(), expected_role, &session, &signature)
            .expect("peer claim must verify under the pinned key");
        claim.validate_at(issued).expect("claim must be fresh");
        let certs = base.join("certs");
        if !certs.join("client.der").exists() {
            std::fs::create_dir_all(&certs).unwrap();
            fixture(&certs);
        }
        let (bytes, sha) = descriptor(&root);
        let grant = seeded_grant(&root, &seed, bytes, sha);
        let plan = RoutePlan::new(
            &Network::direct(),
            RoutePreference::DirectOnly,
            Duration::from_secs(60),
        )
        .unwrap();
        let addresses = plan
            .approve_direct_addresses(local, claim.observed())
            .unwrap();
        if !base.join("source").exists() {
            make_directory(&base.join("source")).unwrap();
        }
        let data: Vec<u8> = (0..bytes).map(|i| (i % 251) as u8).collect();
        std::fs::write(base.join("source/input.bin"), &data).unwrap();
        let verified_peer = claim.observed();
        let link = dial_direct(
            &plan,
            addresses,
            "localhost",
            trust(&certs, "client", "server"),
            &grant,
        )
        .await
        .unwrap_or_else(|error| panic!("dial claimed peer: {error:#}"));
        let rt = Runtime::new(Policy::new(vec![base.join("source")], false).unwrap());
        let window = SourceWindow::new(
            rt.open_fleet_source(records(&grant, Direction::SourceToTarget))
                .unwrap(),
            8,
        )
        .unwrap();
        let observed_receipt = run_source(window, link).await.unwrap();
        save(
            &out,
            serde_json::json!({
                "role": "claim-source",
                "claimedPeer": verified_peer.to_string(),
                "manualPeerUsed": false,
                "receipt": observed_receipt.receipt(),
                "sourceBytes": data.len(),
            }),
        );
    } else if role == "stun" {
        // Observe the reflexive address only; nothing here grants a route.
        let observed = crate::fleet::stun::observe_reflexive(local, peer, Duration::from_secs(3))
            .await
            .expect("STUN observation");
        save(
            &out,
            serde_json::json!({
                "role": "stun",
                "local": local.to_string(),
                "server": peer.to_string(),
                "observed": observed.to_string(),
                "observedIp": observed.ip().to_string(),
                "expectedFromOutOfBand": std::env::var("FERROC_Q2H_EXPECT_IP").ok(),
            }),
        );
    } else if role == "relay" {
        // Test-only relay host: real axum listener, real FleetRelay tickets.
        use crate::fleet::relay_channel::FleetRelay;
        let (bytes, sha) = descriptor(&root);
        let grant = seeded_grant(&root, &seed, bytes, sha);
        let f = std::sync::Arc::new(FleetRelay::new());
        let tickets = f
            .approve_local(&grant, "source-A", "target-B", Duration::from_secs(180))
            .unwrap();
        std::fs::create_dir_all(base.join("relay")).unwrap();
        let url = format!("http://{local}");
        let relay = Relay::new(
            &base.join("relay/relay.db"),
            &url,
            "PUBLIC TEST admin password only",
        )
        .unwrap();
        devices(&relay);
        let router = relay.clone().router_with_fleet(f.clone());
        let listener = tokio::net::TcpListener::bind(local).await.unwrap();
        let serving = tokio::spawn(async move {
            let _ = axum::serve(listener, router).await;
        });
        save(
            &format!("{root}/relay.json"),
            serde_json::json!({
                "url": url,
                "source": tickets.source.expose_secret(),
                "target": tickets.target.expose_secret(),
            }),
        );
        let stop = base.join("relay-stop");
        while !stop.exists() {
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
        serving.abort();
        f.close();
    } else if role == "relay-source" || role == "relay-target" {
        use crate::fleet::inventory::InventoryLimits;
        use crate::fleet::quic_probe::{
            dial_direct,
            tests::{fixture, trust},
        };
        use crate::fleet::route_strategy::{
            DirectFailure, FailureAction, RoutePlan, RoutePreference,
        };
        use crate::fleet::route_switch::RouteSwitch;
        let info: serde_json::Value =
            serde_json::from_slice(&std::fs::read(base.join("relay.json")).unwrap()).unwrap();
        let relay_url = info["url"].as_str().unwrap().to_string();
        let (bytes, sha) = descriptor(&root);
        let grant = seeded_grant(&root, &seed, bytes, sha);
        let mut direct_evidence = serde_json::Value::Null;
        if role == "relay-source"
            && std::env::var("FERROC_Q2H_DIRECT_ATTEMPT").as_deref() == Ok("1")
        {
            let certs = base.join("certs");
            if !certs.join("client.der").exists() {
                std::fs::create_dir_all(&certs).unwrap();
                fixture(&certs);
            }
            let plan = RoutePlan::new(
                &Network::direct(),
                RoutePreference::Auto,
                Duration::from_secs(2),
            )
            .unwrap();
            let deadline = plan.deadline();
            let addresses = plan.approve_direct_addresses(local, peer).unwrap();
            let error = match dial_direct(
                &plan,
                addresses,
                "localhost",
                trust(&certs, "client", "server"),
                &grant,
            )
            .await
            {
                Ok(_) => panic!("silent peer handed out a direct carrier"),
                Err(error) => format!("{error:#}"),
            };
            assert!(
                error.contains("QUIC DATA connect deadline"),
                "unexpected direct failure: {error}"
            );
            let mut switch = RouteSwitch::new(plan);
            switch.offer_direct(addresses).unwrap();
            let action = switch.direct_failed(DirectFailure::ProbeTimedOut).unwrap();
            assert_eq!(action, FailureAction::RelayBeforeData);
            assert_eq!(switch.plan().deadline(), deadline);
            switch.relay_started().unwrap();
            direct_evidence = serde_json::json!({
                "directError": error,
                "decision": format!("{action:?}"),
                "handoff": switch.handoffs(),
            });
        }
        if role == "relay-target" {
            if !base.join("target").exists() {
                make_directory(&base.join("target")).unwrap();
            }
            let db = base.join("target/host.db");
            if !db.exists() {
                drop(new_private(&db).unwrap());
            }
            let rt = Runtime::new(Policy::new(vec![base.join("target")], false).unwrap());
            let host = rt.open_fleet_host(&db, InventoryLimits::default()).unwrap();
            host.resume().unwrap();
            let recv = host
                .admit_receiver(records(&grant, Direction::TargetToSource))
                .unwrap();
            let link = link(
                &relay_url,
                info["target"].as_str().unwrap(),
                &grant,
                Direction::TargetToSource,
            )
            .await
            .unwrap();
            let receipt = run_target(recv, link).await.unwrap();
            let sql = host.get(&JobKey::from_job(grant.job())).unwrap().unwrap();
            let debt = host.inventory().unwrap().recorded_usage();
            let published = std::fs::read(base.join("target/output.bin")).unwrap();
            let published_sha: [u8; 32] = Sha256::digest(&published).into();
            save(
                &out,
                serde_json::json!({
                    "role": "relay-target",
                    "receipt": receipt,
                    "sqlReceipt": sql.receipt(),
                    "phase": format!("{:?}", sql.phase()),
                    "publishedBytes": published.len(),
                    "publishedSha256": hex32(&published_sha),
                    "debt": [debt.0, debt.1],
                    "directAttempt": direct_evidence,
                }),
            );
            host.close().unwrap();
        } else {
            if !base.join("source").exists() {
                make_directory(&base.join("source")).unwrap();
            }
            let data: Vec<u8> = (0..bytes).map(|i| (i % 251) as u8).collect();
            std::fs::write(base.join("source/input.bin"), &data).unwrap();
            let link = link(
                &relay_url,
                info["source"].as_str().unwrap(),
                &grant,
                Direction::SourceToTarget,
            )
            .await
            .unwrap();
            let rt = Runtime::new(Policy::new(vec![base.join("source")], false).unwrap());
            let window = SourceWindow::new(
                rt.open_fleet_source(records(&grant, Direction::SourceToTarget))
                    .unwrap(),
                8,
            )
            .unwrap();
            let observed = run_source(window, link).await.unwrap();
            save(
                &out,
                serde_json::json!({
                    "role": "relay-source",
                    "receipt": observed.receipt(),
                    "sourceBytes": data.len(),
                    "directAttempt": direct_evidence,
                }),
            );
        }
    } else if role == "probe" {
        // Real QUIC client against a UDP sink that never answers: the only
        // possible outcome is the plan probe budget expiring, which is the one
        // pre-DATA failure the switch may answer with a relay handoff.
        let sink = std::net::UdpSocket::bind(peer).unwrap();
        std::thread::spawn(move || {
            let mut buffer = [0u8; 2048];
            while sink.recv_from(&mut buffer).is_ok() {}
        });
        let budget: u64 = var("FERROC_Q2H_BUDGET_S").parse().unwrap();
        let plan = RoutePlan::new(
            &Network::direct(),
            RoutePreference::Auto,
            Duration::from_secs(budget),
        )
        .unwrap();
        let original_deadline = plan.deadline();
        let probe_until = plan.direct_until().unwrap();
        let addresses = plan.approve_direct_addresses(local, peer).unwrap();
        let grant = seeded_grant(&root, &seed, 1, [7u8; 32]);
        let started = std::time::Instant::now();
        let result = dial_direct(
            &plan,
            addresses,
            "localhost",
            trust(&certs, "client", "server"),
            &grant,
        )
        .await;
        let elapsed = started.elapsed();
        let message = match result {
            Ok(_) => panic!("silent sink handed out a link"),
            Err(error) => format!("{error:#}"),
        };
        let deadline_expired = message.contains("QUIC DATA connect deadline");
        assert!(deadline_expired, "unexpected direct failure: {message}");
        assert!(
            elapsed >= Duration::from_millis(900),
            "probe returned before its budget: {elapsed:?}"
        );
        let mut switch = RouteSwitch::new(plan);
        switch.offer_direct(addresses).unwrap();
        let action = switch.direct_failed(DirectFailure::ProbeTimedOut).unwrap();
        assert_eq!(action, FailureAction::RelayBeforeData);
        assert_eq!(switch.state(), SwitchState::RelayDecided);
        assert_eq!(switch.handoffs(), 1);
        assert!(
            switch.offer_direct(addresses).is_err(),
            "second direct attempt"
        );
        assert_eq!(switch.plan().deadline(), original_deadline);
        switch.relay_started().unwrap();
        assert_eq!(switch.state(), SwitchState::RelayCarrying);
        save(
            &out,
            serde_json::json!({
                "role": "probe",
                "decision": format!("{action:?}"),
                "state": format!("{:?}", switch.state()),
                "deadlineExpiredError": deadline_expired,
                "budgetSeconds": budget,
                "elapsedMs": elapsed.as_millis() as u64,
                "probeBudgetMs": (original_deadline - probe_until).as_millis() as u64,
                "deadlineUnchanged": true,
                "handoffs": switch.handoffs(),
            }),
        );
    } else {
        let (size, sha) = descriptor(&descriptor_root);
        let grant = seeded_grant_paths(&job_source_root, &job_target_root, &seed, size, sha);
        eprintln!(
            "Q2H-GRANT role=source sourcePath={} destinationPath={} digest={}",
            grant.job().source_path,
            grant.job().destination_path,
            hex32(&grant.digest())
        );
        let listener = if peer_initiator() {
            let server = DirectListener::bind(
                &plan,
                addresses(),
                trust(&certs, "server", "client"),
                &grant,
            )
            .unwrap();
            save(
                &format!("{root}/source-addr.json"),
                serde_json::json!({"addr": server.local_addr().unwrap().to_string()}),
            );
            Some(server)
        } else {
            None
        };
        if !base.join("source").exists() {
            make_directory(&base.join("source")).unwrap();
        }
        let data: Vec<u8> = (0..size).map(|i| (i % 251) as u8).collect();
        std::fs::write(base.join("source/input.bin"), &data).unwrap();
        let digest: [u8; 32] = Sha256::digest(&data).into();
        assert_eq!(
            digest, sha,
            "descriptor does not match the generated source"
        );
        let rt = Runtime::new(Policy::new(vec![base.join("source")], false).unwrap());
        let window = SourceWindow::new(
            rt.open_fleet_source(records(&grant, Direction::SourceToTarget))
                .unwrap(),
            8,
        )
        .unwrap();
        let link = if let Some(server) = listener {
            server
                .accept_as(Direction::SourceToTarget)
                .await
                .unwrap_or_else(|error| panic!("source accept: {error:#}"))
        } else {
            dial_direct(
                &plan,
                addresses(),
                "localhost",
                trust(&certs, "client", "server"),
                &grant,
            )
            .await
            .unwrap_or_else(|error| panic!("source dial: {error:#}"))
        };
        let observed = match run_source(window, link).await {
            Ok(value) => value,
            Err(error) => panic!("source run: {error:#}"),
        };
        save(
            &out,
            serde_json::json!({
                "role": "source",
                "receipt": observed.receipt(),
                "sourceBytes": data.len(),
                "sourceSha256": hex32(&digest),
            }),
        );
    }
}
