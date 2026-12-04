use super::{live_candidate::pair, *};
use crate::{
    fleet::{
        candidate::DirectClaim,
        candidate_exchange::{CANDIDATE_PAYLOAD_BYTES, CandidateExchange},
        route_strategy::{RoutePlan, RoutePreference},
    },
    network::Network,
};
use futures_util::{SinkExt, StreamExt};
use tokio::net::{TcpListener, TcpStream};
use tokio_tungstenite::{
    WebSocketStream,
    tungstenite::{Message, protocol::WebSocketConfig},
};

fn plan(budget: Duration) -> RoutePlan {
    RoutePlan::new(&Network::direct(), RoutePreference::Auto, budget).unwrap()
}

fn claims() -> (DirectClaim, DirectClaim) {
    let server = "192.0.2.20:3478".parse().unwrap();
    let claim = |addr: &str| DirectClaim::new(server, addr.parse().unwrap(), 100, 50_000).unwrap();
    (claim("192.0.2.22:45002"), claim("192.0.2.21:45001"))
}

fn exchanges(
    t: &Two,
    plan: &RoutePlan,
    ids: (Uuid, Uuid),
) -> (CandidateExchange, CandidateExchange) {
    let (a, b) = pair(t);
    let (sees_b, sees_a) = claims();
    (
        CandidateExchange::start(a, plan, ids.0, sees_b, (sees_a.server(), sees_a.observed()))
            .unwrap(),
        CandidateExchange::start(b, plan, ids.1, sees_a, (sees_b.server(), sees_b.observed()))
            .unwrap(),
    )
}

fn writes(x: &mut CandidateExchange) -> [u8; CANDIDATE_PAYLOAD_BYTES] {
    let payload = x.take_outbound().unwrap();
    x.report_written().unwrap();
    payload
}

#[tokio::test]
async fn two_live_owners_exchange_one_bounded_text_message_on_real_websocket() {
    let t = two_with_route(RoutePolicy::DirectPreferred);
    let plan = plan(Duration::from_secs(12));
    let round = Uuid::new_v4();
    let (a, b) = exchanges(&t, &plan, (round, round));
    assert_eq!(a.deadline(), plan.direct_until().unwrap());
    assert_eq!(b.deadline(), a.deadline());
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let config = WebSocketConfig::default()
        .max_message_size(Some(CANDIDATE_PAYLOAD_BYTES))
        .max_frame_size(Some(CANDIDATE_PAYLOAD_BYTES));
    let addr = listener.local_addr().unwrap();
    async fn drive(
        mut socket: WebSocketStream<TcpStream>,
        mut exchange: CandidateExchange,
    ) -> crate::fleet::setup_lease::SetupLease {
        let text = String::from_utf8(exchange.take_outbound().unwrap().to_vec()).unwrap();
        socket.send(Message::text(text)).await.unwrap();
        exchange.report_written().unwrap();
        let Message::Text(peer) = socket.next().await.unwrap().unwrap() else {
            panic!("expected candidate text")
        };
        exchange.receive(peer.as_bytes()).unwrap();
        exchange.finish().unwrap()
    }
    let (mut a, mut b) = tokio::time::timeout_at(a.deadline(), async {
        tokio::join!(
            async {
                let tcp = TcpStream::connect(addr).await.unwrap();
                let (ws, _) = tokio_tungstenite::client_async_with_config(
                    format!("ws://{addr}"),
                    tcp,
                    Some(config),
                )
                .await
                .unwrap();
                drive(ws, a).await
            },
            async {
                let (tcp, _) = listener.accept().await.unwrap();
                let ws = tokio_tungstenite::accept_async_with_config(tcp, Some(config))
                    .await
                    .unwrap();
                drive(ws, b).await
            }
        )
    })
    .await
    .unwrap();
    assert_eq!(a.grant().digest(), t.proposal.digest());
    assert!(!a.test_route_ticket_held() && !b.test_route_ticket_held());
    let data = a.seal_data(0, b"abc").unwrap();
    assert!(matches!(
        b.open_record(&data).unwrap(),
        PeerRecord::Data { .. }
    ));
    assert!(!t.root.path().join("work-b/output.bin").exists());
}

#[test]
fn cannot_finish_without_local_write_or_peer_message() {
    let t = two_with_route(RoutePolicy::DirectPreferred);
    let plan = plan(Duration::from_secs(10));
    let id = Uuid::new_v4();
    let (mut a, mut b) = exchanges(&t, &plan, (id, id));
    let peer = writes(&mut b);
    a.receive(&peer).unwrap();
    let _ = a.take_outbound().unwrap();
    assert!(
        a.finish()
            .err()
            .unwrap()
            .to_string()
            .contains("write not reported")
    );
    assert!(
        b.finish()
            .err()
            .unwrap()
            .to_string()
            .contains("not verified")
    );
}

#[test]
fn wrong_round_and_duplicate_are_terminal() {
    let t = two_with_route(RoutePolicy::DirectPreferred);
    let plan = plan(Duration::from_secs(10));
    let id = Uuid::new_v4();
    let (mut a, mut b) = exchanges(&t, &plan, (id, Uuid::new_v4()));
    let peer = writes(&mut b);
    assert!(a.receive(&peer).unwrap_err().to_string().contains("round"));
    assert!(
        a.take_outbound()
            .unwrap_err()
            .to_string()
            .contains("closed")
    );

    let (mut a, mut b) = exchanges(&t, &plan, (id, id));
    let peer = writes(&mut b);
    a.receive(&peer).unwrap();
    assert!(
        a.receive(&peer)
            .unwrap_err()
            .to_string()
            .contains("duplicate")
    );
    assert!(
        a.take_outbound()
            .unwrap_err()
            .to_string()
            .contains("closed")
    );
}

#[test]
fn same_round_and_grant_cannot_replay_a_previous_handshake() {
    let t = two_with_route(RoutePolicy::DirectPreferred);
    let plan = plan(Duration::from_secs(10));
    let id = Uuid::new_v4();
    let (mut a, mut b) = exchanges(&t, &plan, (id, id));
    let old = writes(&mut b);
    a.receive(&old).unwrap();

    let (mut next, _) = exchanges(&t, &plan, (id, id));
    assert!(
        next.receive(&old)
            .unwrap_err()
            .to_string()
            .contains("signature invalid")
    );
    assert!(
        next.take_outbound()
            .unwrap_err()
            .to_string()
            .contains("closed")
    );
}

#[test]
fn invalid_payload_is_terminal_and_cannot_be_retried() {
    use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
    let t = two_with_route(RoutePolicy::DirectPreferred);
    let plan = plan(Duration::from_secs(10));
    let id = Uuid::new_v4();
    for case in 0..5 {
        let (mut a, mut b) = exchanges(&t, &plan, (id, id));
        let good = writes(&mut b);
        let (bad, reason) = match case {
            0 => (good[..good.len() - 1].to_vec(), "size"),
            1 => ([good.as_slice(), b"="].concat(), "size"),
            2 => {
                let mut bad = good.to_vec();
                bad[0] = b'+';
                (bad, "encoding")
            }
            3 | 4 => {
                let mut raw = URL_SAFE_NO_PAD.decode(good).unwrap();
                if case == 3 {
                    raw[0] = 2;
                } else {
                    raw[45] ^= 1;
                }
                (
                    URL_SAFE_NO_PAD.encode(raw).into_bytes(),
                    if case == 3 {
                        "version"
                    } else {
                        "signature invalid"
                    },
                )
            }
            _ => unreachable!(),
        };
        assert!(
            a.receive(&bad).unwrap_err().to_string().contains(reason),
            "case {case}"
        );
        assert!(a.receive(&good).unwrap_err().to_string().contains("closed"));
    }
}

#[tokio::test]
async fn timeout_after_both_messages_still_refuses_to_return_owner() {
    let t = two_with_route(RoutePolicy::DirectPreferred);
    let (a, b) = pair(&t);
    let plan = plan(Duration::from_secs(2));
    let id = Uuid::new_v4();
    let (sees_b, sees_a) = claims();
    let mut a =
        CandidateExchange::start(a, &plan, id, sees_b, (sees_a.server(), sees_a.observed()))
            .unwrap();
    let mut b =
        CandidateExchange::start(b, &plan, id, sees_a, (sees_b.server(), sees_b.observed()))
            .unwrap();
    let ap = writes(&mut a);
    let bp = writes(&mut b);
    a.receive(&bp).unwrap();
    b.receive(&ap).unwrap();
    tokio::time::sleep_until(plan.direct_until().unwrap()).await;
    assert!(
        a.finish()
            .err()
            .unwrap()
            .to_string()
            .contains("deadline expired")
    );
}

#[test]
fn finish_rechecks_trust_and_success_cannot_restart_exchange() {
    let t = two_with_route(RoutePolicy::DirectPreferred);
    let plan = plan(Duration::from_secs(10));
    let id = Uuid::new_v4();
    let (mut a, mut b) = exchanges(&t, &plan, (id, id));
    let ap = writes(&mut a);
    let bp = writes(&mut b);
    a.receive(&bp).unwrap();
    b.receive(&ap).unwrap();
    let b = b.finish().unwrap();
    let (sees_b, sees_a) = claims();
    let error = CandidateExchange::start(
        b,
        &plan,
        Uuid::new_v4(),
        sees_a,
        (sees_b.server(), sees_b.observed()),
    )
    .err()
    .unwrap();
    assert!(error.to_string().contains("already started"));
    t.a.set_peer_endpoint(B, EndpointSlot::Primary, "https://rotated.invalid", &t.fb)
        .unwrap();
    assert!(
        a.finish()
            .err()
            .unwrap()
            .to_string()
            .contains("endpoint changed")
    );
}

#[test]
fn write_report_requires_the_once_taken_payload() {
    let t = two_with_route(RoutePolicy::DirectPreferred);
    let plan = plan(Duration::from_secs(10));
    let id = Uuid::new_v4();
    let (mut a, mut b) = exchanges(&t, &plan, (id, id));
    assert!(a.report_written().is_err());
    assert!(a.take_outbound().is_err());
    writes(&mut b);
    assert!(b.report_written().is_err());
    assert!(b.take_outbound().is_err());
}
