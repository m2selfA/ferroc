use super::*;
use crate::fleet::retirement_vote::{RETIREMENT_BYTES, relay_decision::ACCEPTANCE_BYTES};
use crate::fleet::{
    job::{FileGrant, JobSpec, LeaseProfile, RoutePolicy, ValidatedGrant},
    relay_channel::FleetRelay,
    route_control::{ApprovedDataRoutes, LocalRouteApprovals, RouteControl},
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use sha2::{Digest, Sha256};
use std::time::Instant;

struct Harness {
    _root: tempfile::TempDir,
    url: String,
    broker: Arc<SetupBroker>,
    fleet: Arc<FleetRelay>,
    local: LocalRouteApprovals,
    server: tokio::task::JoinHandle<()>,
    id: Uuid,
    grant: ValidatedGrant,
    offer: String,
}

impl Harness {
    async fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        let socket = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", socket.local_addr().unwrap());
        let relay = Relay::new(
            &root.path().join("relay.db"),
            &url,
            "PUBLIC FALLBACK TEST PASSWORD",
        )
        .unwrap();
        for device in [A, B] {
            enroll(&relay, device);
        }
        let broker = Arc::new(SetupBroker::default());
        let fleet = Arc::new(FleetRelay::new());
        let control = Arc::new(RouteControl::new(
            broker.scope(),
            fleet.clone(),
            ApprovedDataRoutes::empty(),
        ));
        let local = control.local_approvals();
        let router = relay
            .router_extra(crate::fleet::relay_channel::routes(fleet.clone()))
            .layer(axum::Extension(broker.clone()))
            .layer(axum::Extension(control));
        let server = tokio::spawn(async move { axum::serve(socket, router).await.unwrap() });
        // Public routing-only fixture. Invalid signatures are intentional.
        let mut value: Value = serde_json::from_str(&public_offer(A, B, 971)).unwrap();
        let mut job: JobSpec = serde_json::from_value(value["job"].clone()).unwrap();
        job.route = RoutePolicy::DirectPreferred;
        value["grant"]["jobDigest"] = json!(job.digest().unwrap());
        value["job"] = json!(&job);
        value["profile"] = json!(1);
        let grant: FileGrant = serde_json::from_value(value["grant"].clone()).unwrap();
        let grant = grant
            .validate_for_profile(job, LeaseProfile::SingleOwner)
            .unwrap();
        Self {
            _root: root,
            url,
            broker,
            fleet,
            local,
            server,
            id: Uuid::new_v4(),
            grant,
            offer: value.to_string(),
        }
    }

    async fn join(&self, id: &str) -> Client {
        let mut ws = Network::direct()
            .websocket(
                crate::transport::websocket_url(&self.url).unwrap(),
                &token(id),
                WebSocketConfig::default(),
            )
            .await
            .unwrap()
            .unwrap();
        ws.send(Message::text(json!({"type":"hello","protocol":1,"device":{"deviceId":id},"tools":[],"fleetSetupProtocol":1,"fleetCandidateProtocol":1,"fleetDataProtocol":1}).to_string())).await.unwrap();
        let welcome = receive(&mut ws).await.unwrap();
        assert_eq!(welcome["fleetCandidateProtocol"], 1);
        assert_eq!(welcome["fleetDataProtocol"], 1);
        ws
    }

    async fn setup(&self, a: &mut Client, b: &mut Client) -> Instant {
        let id = self.id;
        send(
            a,
            json!({"stage":"offer","id":id,"peerDevice":B,"payload":self.offer}),
        )
        .await;
        assert_eq!(receive(b).await.unwrap()["stage"], "offer");
        let response = public_response(&self.offer);
        send(b, json!({"stage":"response","id":id,"payload":response})).await;
        assert_eq!(receive(a).await.unwrap()["stage"], "response");
        send(
            a,
            json!({"stage":"confirmation","id":id,"payload":public_confirmation(&response)}),
        )
        .await;
        assert_eq!(receive(b).await.unwrap()["stage"], "confirmation");
        let p = public_candidate(id);
        send(a, json!({"stage":"candidate","id":id,"payload":p})).await;
        assert_eq!(receive(b).await.unwrap()["stage"], "candidate");
        send(b, json!({"stage":"candidate","id":id,"payload":p})).await;
        assert_eq!(receive(a).await.unwrap()["stage"], "candidate");
        timeout(Duration::from_secs(2), async {
            loop {
                if let Ok(done) =
                    self.broker
                        .completed_candidate(id, self.grant.digest(), Instant::now())
                {
                    break done.until;
                }
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .unwrap()
    }

    fn approve(&self, until: Instant) {
        self.local
            .approve_fallback(
                self.id,
                A,
                B,
                self.grant.clone(),
                Duration::from_secs(60),
                until,
            )
            .unwrap();
    }

    async fn acceptances(&self, a: &mut Client, b: &mut Client) -> [u8; 32] {
        let make_vote = |role: u8| {
            let mut wire = [0; RETIREMENT_BYTES];
            wire[..3].copy_from_slice(&[1, role, role + 1]);
            wire[3..19].copy_from_slice(self.id.as_bytes());
            wire[19..51].copy_from_slice(&self.grant.digest());
            wire[51..83].fill(1);
            wire
        };
        let votes = [make_vote(0), make_vote(1)];
        let mut hash = Sha256::new();
        hash.update(b"ferroc:fleet:retired-carrier-decision:v1\0");
        hash.update([1u8]);
        hash.update(votes[0]);
        hash.update(votes[1]);
        let decision: [u8; 32] = hash.finalize().into();
        for (role, raw) in votes.into_iter().enumerate() {
            let (from, to) = if role == 0 {
                (&mut *a, &mut *b)
            } else {
                (&mut *b, &mut *a)
            };
            let payload = URL_SAFE_NO_PAD.encode(raw);
            send(
                from,
                json!({"stage":"retirement","id":self.id,"payload":payload}),
            )
            .await;
            let v = receive(to).await.unwrap();
            assert_eq!(v["stage"], "retirement");
            assert_eq!(v["payload"], payload);
        }
        for role in 0u8..2 {
            let (from, to) = if role == 0 {
                (&mut *a, &mut *b)
            } else {
                (&mut *b, &mut *a)
            };
            let mut wire = [0; ACCEPTANCE_BYTES];
            wire[..3].copy_from_slice(&[1, role, 1]);
            wire[3..35].copy_from_slice(&decision);
            let payload = URL_SAFE_NO_PAD.encode(wire);
            send(
                from,
                json!({"stage":"acceptance","id":self.id,"payload":payload}),
            )
            .await;
            let v = receive(to).await.unwrap();
            assert_eq!(v["stage"], "acceptance");
            assert_eq!(v["payload"], payload);
        }
        decision
    }

    async fn present(&self, ws: &mut Client, decision: Option<[u8; 32]>) {
        let mut msg = json!({"type":"fleetRoute","id":self.id,"grantDigest":self.grant.digest()});
        if let Some(v) = decision {
            msg["fallbackDecision"] = json!(v);
        }
        ws.send(Message::text(msg.to_string())).await.unwrap();
    }

    fn assert_no_mint(&self) {
        assert_eq!(self.fleet.test_pair_count(), 0);
    }
}

impl Drop for Harness {
    fn drop(&mut self) {
        self.server.abort();
    }
}

fn public_candidate(id: Uuid) -> String {
    let mut raw = [0; 109];
    raw[0] = 1;
    raw[1..17].copy_from_slice(id.as_bytes());
    raw[17..23].copy_from_slice(&[192, 0, 2, 20, 13, 150]);
    raw[23..29].copy_from_slice(&[192, 0, 2, 21, 175, 201]);
    raw[29..37].copy_from_slice(&100u64.to_be_bytes());
    raw[37..45].copy_from_slice(&900u64.to_be_bytes());
    URL_SAFE_NO_PAD.encode(raw)
}

async fn rejected(ws: &mut Client) {
    let v = receive(ws).await.expect("explicit route rejection frame");
    assert_eq!(v["code"], "FLEET_DATA_REJECTED");
    assert!(v.get("ticket").is_none());
    assert!(receive(ws).await.is_none());
}

async fn pending(ws: &mut Client) {
    assert!(
        timeout(Duration::from_millis(60), receive(ws))
            .await
            .is_err(),
        "one presenter must not receive a ticket"
    );
}

#[tokio::test]
async fn fallback_gate_same_decision_both_roles_mints_once_at_original_cutoff() {
    let h = Harness::new().await;
    let (mut a, mut b) = tokio::join!(h.join(A), h.join(B));
    let broker_until = h.setup(&mut a, &mut b).await;
    let cutoff = Instant::now() + Duration::from_secs(4);
    assert!(cutoff < broker_until);
    h.approve(cutoff);
    let decision = h.acceptances(&mut a, &mut b).await;
    h.present(&mut a, Some(decision)).await;
    pending(&mut a).await;
    h.assert_no_mint();
    h.present(&mut b, Some(decision)).await;
    let (a_msg, b_msg) = (
        receive(&mut a).await.unwrap(),
        receive(&mut b).await.unwrap(),
    );
    for msg in [&a_msg, &b_msg] {
        assert_eq!(msg["type"], "fleetRoute");
        assert_eq!(msg["grantDigest"], json!(h.grant.digest()));
        assert_eq!(msg["fallbackDecision"], json!(decision));
        assert!(msg["ticket"].is_string());
    }
    assert_ne!(a_msg["ticket"], b_msg["ticket"]);
    assert_eq!(h.fleet.test_pair_count(), 1);
    assert_eq!(h.fleet.test_pair_until(&h.grant), Some(cutoff));
    h.present(&mut a, Some(decision)).await;
    rejected(&mut a).await;
    h.assert_no_mint();
}

#[tokio::test]
async fn fallback_gate_conflict_does_not_mint() {
    let h = Harness::new().await;
    let (mut a, mut b) = tokio::join!(h.join(A), h.join(B));
    h.setup(&mut a, &mut b).await;
    h.approve(Instant::now() + Duration::from_secs(4));
    let decision = h.acceptances(&mut a, &mut b).await;
    h.present(&mut a, Some(decision)).await;
    pending(&mut a).await;
    let mut wrong = decision;
    wrong[0] ^= 1;
    h.present(&mut b, Some(wrong)).await;
    rejected(&mut b).await;
    pending(&mut a).await;
    h.assert_no_mint();
}

#[tokio::test]
async fn fallback_gate_no_ordinary_bypass_or_early_setup() {
    let h = Harness::new().await;
    let (mut a, mut b) = tokio::join!(h.join(A), h.join(B));
    h.setup(&mut a, &mut b).await;
    h.approve(Instant::now() + Duration::from_secs(4));
    h.present(&mut a, None).await;
    rejected(&mut a).await;
    h.assert_no_mint();
    let other = Harness::new().await;
    let (mut a, _b) = tokio::join!(other.join(A), other.join(B));
    other.approve(Instant::now() + Duration::from_secs(4));
    other.present(&mut a, Some([7; 32])).await;
    rejected(&mut a).await;
    other.assert_no_mint();
}

#[tokio::test]
async fn fallback_gate_expiry_and_replacement_never_mint() {
    let h = Harness::new().await;
    let (mut a, mut b) = tokio::join!(h.join(A), h.join(B));
    h.setup(&mut a, &mut b).await;
    let cutoff = Instant::now() + Duration::from_secs(1);
    h.approve(cutoff);
    let decision = h.acceptances(&mut a, &mut b).await;
    h.present(&mut a, Some(decision)).await;
    pending(&mut a).await;
    tokio::time::sleep_until(cutoff.into()).await;
    h.present(&mut b, Some(decision)).await;
    rejected(&mut b).await;
    h.assert_no_mint();
    let other = Harness::new().await;
    let (mut a, mut b) = tokio::join!(other.join(A), other.join(B));
    other.setup(&mut a, &mut b).await;
    other.approve(Instant::now() + Duration::from_secs(4));
    let decision = other.acceptances(&mut a, &mut b).await;
    other.present(&mut a, Some(decision)).await;
    pending(&mut a).await;
    let mut replacement = other.join(B).await;
    other.present(&mut replacement, Some(decision)).await;
    rejected(&mut replacement).await;
    other.assert_no_mint();
}

#[tokio::test]
async fn fallback_gate_candidate_completion_without_acceptance_refuses_presentation() {
    let h = Harness::new().await;
    let (mut a, mut b) = tokio::join!(h.join(A), h.join(B));
    h.setup(&mut a, &mut b).await;
    h.approve(Instant::now() + Duration::from_secs(4));
    h.present(&mut a, Some([7; 32])).await;
    rejected(&mut a).await;
    pending(&mut b).await;
    h.assert_no_mint();
}
