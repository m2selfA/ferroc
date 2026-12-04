//! One DirectPreferred attempt on the existing authenticated control session.
use super::stock_candidate_session::PreferredCandidate;
use crate::fleet::retirement_vote::{
    PreferredAttempt, PreferredDirect, RETIREMENT_BYTES, RetirementExchange,
    relay_decision::{
        ACCEPTANCE_BYTES, AwaitingFallbackTicket, ReadyFallback, RelayDecisionExchange,
    },
};
use anyhow::{Context, Result, ensure};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use futures_util::{SinkExt, future::BoxFuture};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::time::{Instant, timeout_at};
use tokio_tungstenite::{WebSocketStream, tungstenite::Message};
use uuid::Uuid;

pub(super) struct StockFallback {
    id: Uuid,
    peer: String,
    until: Instant,
    state: State,
}

enum State {
    Probing {
        future: BoxFuture<'static, Result<PreferredAttempt>>,
        early: Option<[u8; RETIREMENT_BYTES]>,
    },
    Retirement(Box<RetirementExchange>),
    Acceptance(Box<RelayDecisionExchange>),
    Ticket(Box<AwaitingFallbackTicket>),
    Spent,
}

pub(super) enum ProbeStep {
    Direct(Box<PreferredDirect>),
    Write(Value),
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Inbound<'a> {
    #[serde(rename = "type")]
    kind: &'a str,
    id: Uuid,
    from_device: &'a str,
    stage: &'a str,
    payload: &'a str,
}

fn decode<const N: usize>(text: &str) -> Result<[u8; N]> {
    let mut bytes = [0; N];
    ensure!(
        text.len() == (N * 4).div_ceil(3)
            && URL_SAFE_NO_PAD.decode_slice(text, &mut bytes).ok() == Some(N),
        "invalid stock fallback payload"
    );
    Ok(bytes)
}

fn control(id: Uuid, stage: &str, payload: &[u8]) -> Value {
    json!({"type":"fleetSetup","request":{"id":id,"stage":stage,"payload":URL_SAFE_NO_PAD.encode(payload)}})
}

impl StockFallback {
    pub(super) fn new(id: Uuid, peer: &str, candidate: PreferredCandidate) -> Self {
        Self {
            id,
            peer: peer.into(),
            until: candidate.deadline(),
            state: State::Probing {
                future: Box::pin(candidate.probe()),
                early: None,
            },
        }
    }

    pub(super) fn round(&self) -> Uuid {
        self.id
    }

    pub(super) fn deadline(&self) -> Option<Instant> {
        (!matches!(self.state, State::Spent)).then_some(self.until)
    }

    pub(super) async fn next_probe(slot: &mut Option<Self>) -> Result<PreferredAttempt> {
        if let Some(Self {
            state: State::Probing { future, .. },
            ..
        }) = slot
        {
            future.await
        } else {
            std::future::pending().await
        }
    }

    pub(super) fn finish_probe(&mut self, outcome: PreferredAttempt) -> Result<ProbeStep> {
        self.live()?;
        let State::Probing { early, .. } = std::mem::replace(&mut self.state, State::Spent) else {
            anyhow::bail!("unexpected stock fallback probe result");
        };
        match outcome {
            PreferredAttempt::Direct(owner) => {
                ensure!(
                    early.is_none(),
                    "peer retirement conflicts with direct admission"
                );
                Ok(ProbeStep::Direct(owner))
            }
            PreferredAttempt::Retired(mut retired) => {
                if let Some(wire) = early {
                    retired.receive(&wire)?;
                }
                let frame = control(self.id, "retirement", &retired.take_outbound()?);
                self.state = State::Retirement(retired);
                Ok(ProbeStep::Write(frame))
            }
        }
    }

    pub(super) fn receive(&mut self, raw: &str) -> Result<Option<Value>> {
        self.live()?;
        ensure!(raw.len() <= 512, "stock fallback envelope too large");
        let inbound: Inbound<'_> = serde_json::from_str(raw)
            .map_err(|_| anyhow::anyhow!("invalid stock fallback envelope"))?;
        ensure!(
            inbound.kind == "fleetSetup"
                && inbound.id == self.id
                && inbound.from_device == self.peer,
            "stock fallback round or peer mismatch"
        );
        match (&mut self.state, inbound.stage) {
            (State::Probing { early, .. }, "retirement") => {
                ensure!(early.is_none(), "duplicate early retirement");
                *early = Some(decode(inbound.payload)?);
                Ok(None)
            }
            (State::Retirement(retired), "retirement") => {
                retired.receive(&decode::<RETIREMENT_BYTES>(inbound.payload)?)?;
                self.begin_acceptance().map(Some)
            }
            (State::Acceptance(acceptance), "acceptance") => {
                acceptance.receive(&decode::<ACCEPTANCE_BYTES>(inbound.payload)?)?;
                let State::Acceptance(acceptance) =
                    std::mem::replace(&mut self.state, State::Spent)
                else {
                    unreachable!()
                };
                let (frame, ticket) = acceptance.present_fallback()?;
                self.state = State::Ticket(Box::new(ticket));
                Ok(Some(frame))
            }
            _ => anyhow::bail!("unexpected stock fallback stage"),
        }
    }

    fn begin_acceptance(&mut self) -> Result<Value> {
        let State::Retirement(retired) = std::mem::replace(&mut self.state, State::Spent) else {
            anyhow::bail!("stock fallback retirement missing");
        };
        let mut acceptance = retired.begin_relay_decision()?;
        let frame = control(self.id, "acceptance", &acceptance.take_outbound()?);
        self.state = State::Acceptance(Box::new(acceptance));
        Ok(frame)
    }

    pub(super) async fn write(
        &mut self,
        ws: &mut WebSocketStream<reqwest::Upgraded>,
        mut next: Option<Value>,
    ) -> Result<()> {
        while let Some(frame) = next.take() {
            self.live()?;
            timeout_at(self.until, ws.send(Message::Text(frame.to_string().into())))
                .await
                .context("stock fallback control write deadline")??;
            match &mut self.state {
                State::Retirement(retired) => {
                    retired.report_written()?;
                    if retired.peer_verified() {
                        next = Some(self.begin_acceptance()?);
                    }
                }
                State::Acceptance(acceptance) => acceptance.report_written()?,
                State::Ticket(_) => (),
                _ => anyhow::bail!("unexpected stock fallback write"),
            }
        }
        Ok(())
    }

    pub(super) fn ticket(&mut self, raw: &[u8]) -> Result<ReadyFallback> {
        self.live()?;
        let State::Ticket(ticket) = std::mem::replace(&mut self.state, State::Spent) else {
            anyhow::bail!("unexpected stock fallback ticket");
        };
        ticket.accept(raw)
    }

    fn live(&self) -> Result<()> {
        ensure!(
            Instant::now() < self.until && !matches!(self.state, State::Spent),
            "stock fallback phase closed or expired"
        );
        Ok(())
    }
}
