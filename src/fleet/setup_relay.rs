//! Explicit native setup adapter for existing /ws. No HTTP route/tool/IO authority.
use super::{Connected, Outbound, Relay};
use crate::fleet::setup_broker::{Delivery, Peer, SetupBroker};
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use std::{sync::Arc, time::Instant};
use uuid::Uuid;

const MAX_ENVELOPE: usize = 2 * crate::fleet::setup::MAX_SETUP_MESSAGE + 4096;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope {
    #[serde(rename = "type")]
    kind: String,
    request: Request,
}
#[derive(Deserialize)]
#[serde(tag = "stage", rename_all = "camelCase", deny_unknown_fields)]
enum Request {
    Offer {
        id: Uuid,
        #[serde(rename = "peerDevice")]
        peer_device: String,
        payload: String,
    },
    Response {
        id: Uuid,
        payload: String,
    },
    Confirmation {
        id: Uuid,
        payload: String,
    },
    #[cfg(feature = "fleet-quic")]
    Candidate {
        id: Uuid,
        payload: String,
    },
    #[cfg(feature = "fleet-quic")]
    Retirement {
        id: Uuid,
        payload: String,
    },
    #[cfg(feature = "fleet-quic")]
    Acceptance {
        id: Uuid,
        payload: String,
    },
}
/// Current token row AND device tokenHash/not-paused are mandatory, even if the
/// underlying legacy /ws accepted the token at its initial upgrade.
pub(super) fn device_valid(relay: &Relay, id: &str, token_hash: &str) -> Result<()> {
    let row = relay
        .store
        .get("device_token", token_hash)?
        .context("native setup credential revoked")?;
    ensure!(
        row["deviceId"].as_str() == Some(id),
        "native setup credential mismatch"
    );
    let device = relay
        .store
        .get("device", id)?
        .context("native setup device revoked")?;
    ensure!(
        device["paused"] != true && device["tokenHash"].as_str() == Some(token_hash),
        "native setup device paused/credential rotated"
    );
    Ok(())
}
fn current(relay: &Relay, broker: &SetupBroker, peer: &Peer) -> Result<Connected> {
    let row = relay
        .devices
        .lock()
        .map_err(|_| anyhow::anyhow!("device registry poisoned"))?
        .get(&peer.device)
        .cloned()
        .context("native setup device offline")?;
    ensure!(
        row.generation == peer.generation && row.setup_scope == Some(broker.scope()),
        "native setup stale/unconfigured connection"
    );
    device_valid(relay, &peer.device, &row.token_hash)?;
    Ok(row)
}
pub(super) async fn forward(
    relay: &Arc<Relay>,
    broker: &Arc<SetupBroker>,
    data: Option<&Arc<crate::fleet::route_control::RouteControl>>,
    device: &str,
    generation: &str,
    raw: &str,
) -> Result<()> {
    ensure!(raw.len() <= MAX_ENVELOPE, "native setup envelope too large");
    let envelope: Envelope = serde_json::from_str(raw)?;
    ensure!(
        envelope.kind == "fleetSetup",
        "unexpected native setup envelope"
    );
    let actor = Peer::new(device, generation)?;
    current(relay, broker, &actor)?;
    let now = Instant::now();
    let delivery = match envelope.request {
        Request::Offer {
            id,
            peer_device,
            payload,
        } => {
            let target = relay
                .devices
                .lock()
                .map_err(|_| anyhow::anyhow!("device registry poisoned"))?
                .get(&peer_device)
                .cloned()
                .context("native setup peer offline")?;
            let target = Peer::new(&peer_device, &target.generation)?;
            current(relay, broker, &target)?;
            #[cfg(any(windows, target_os = "linux"))]
            let catalog = if let Some(control) = data.filter(|c| c.catalog_configured()) {
                use crate::fleet::{route_control::CatalogSelection, setup::SetupOffer};
                ensure!(
                    control.scope() == broker.scope(),
                    "relay catalog scope differs"
                );
                let offer = SetupOffer::decode(payload.as_bytes())?;
                Some(
                    tokio::time::timeout(std::time::Duration::from_secs(5), async {
                        loop {
                            ensure!(
                                current(relay, broker, &actor)?.route_scope
                                    == Some(control.scope())
                                    && current(relay, broker, &target)?.route_scope
                                        == Some(control.scope()),
                                "catalog peers did not negotiate DATA"
                            );
                            match control.select_catalog_offer(
                                id,
                                &actor,
                                &target,
                                &offer,
                                Instant::now(),
                            )? {
                                CatalogSelection::Ready(member) => {
                                    return Ok::<_, anyhow::Error>(member);
                                }
                                CatalogSelection::WaitingForDrain => {
                                    tokio::time::sleep(std::time::Duration::from_millis(5)).await
                                }
                            }
                        }
                    })
                    .await
                    .context("previous catalog DATA pair drain deadline")??,
                )
            } else {
                None
            };
            #[cfg(not(any(windows, target_os = "linux")))]
            let catalog = None;
            let member = if catalog.is_some() {
                catalog
            } else {
                data.map(|c| c.directory_setup_member(broker.scope(), id))
                    .transpose()?
                    .flatten()
            };
            if let Some(member) = member {
                broker.offer_scoped(id, actor, target, payload, now, Some(&member))?
            } else {
                #[cfg(feature = "fleet-quic")]
                if current(relay, broker, &actor)?.candidate_enabled
                    && current(relay, broker, &target)?.candidate_enabled
                {
                    broker.offer_for_candidates(id, actor, target, payload, now)?
                } else {
                    broker.offer(id, actor, target, payload, now)?
                }
                #[cfg(not(feature = "fleet-quic"))]
                broker.offer(id, actor, target, payload, now)?
            }
        }
        Request::Response { id, payload } => broker.response(id, &actor, payload, now)?,
        Request::Confirmation { id, payload } => broker.confirmation(id, &actor, payload, now)?,
        #[cfg(feature = "fleet-quic")]
        Request::Candidate { id, payload } => {
            ensure!(
                current(relay, broker, &actor)?.candidate_enabled,
                "candidate forwarding not negotiated"
            );
            broker.candidate(id, &actor, payload, now)?
        }
        #[cfg(feature = "fleet-quic")]
        request @ (Request::Retirement { .. } | Request::Acceptance { .. }) => {
            use crate::fleet::setup_broker::{FallbackFrame, Stage};
            let (id, stage, payload) = match request {
                Request::Retirement { id, payload } => (id, Stage::Retirement, payload),
                Request::Acceptance { id, payload } => (id, Stage::Acceptance, payload),
                _ => unreachable!(),
            };
            let control = data.context("fallback DATA control unavailable")?;
            ensure!(
                control.scope() == broker.scope(),
                "fallback control scope mismatch"
            );
            let actor_row = current(relay, broker, &actor)?;
            ensure!(
                actor_row.candidate_enabled && actor_row.route_scope == Some(control.scope()),
                "fallback control not negotiated"
            );
            broker.fallback_frame(
                FallbackFrame { id, stage, payload },
                &actor,
                control.fallback_frame_scope(id, now)?,
                now,
            )?
        }
    };
    let recipient = match current(relay, broker, delivery.recipient()) {
        Ok(row) => row,
        Err(error) => {
            broker.failed(&delivery);
            return Err(error);
        }
    };
    #[cfg(feature = "fleet-quic")]
    if delivery.fallback_round().is_some()
        && !(recipient.candidate_enabled && recipient.route_scope == Some(broker.scope()))
    {
        broker.failed(&delivery);
        anyhow::bail!("fallback recipient not negotiated");
    }
    // Do not await queue capacity while holding the socket's reader loop; fail
    // closed, retain spent history, and never reconstruct/retry this message.
    if let Err(error) = recipient.tx.try_send(Outbound::Setup(delivery)) {
        let packet = error.into_inner();
        if let Outbound::Setup(delivery) = packet {
            broker.failed(&delivery)
        }
        anyhow::bail!("native setup recipient queue unavailable");
    }
    Ok(())
}
pub(super) fn may_deliver(
    relay: &Relay,
    broker: &SetupBroker,
    delivery: &Delivery,
    recipient_device: &str,
    recipient_generation: &str,
) -> Result<()> {
    ensure!(
        delivery.recipient() == &Peer::new(recipient_device, recipient_generation)?,
        "native setup wrong recipient queue"
    );
    current(relay, broker, delivery.sender())?;
    current(relay, broker, delivery.recipient())?;
    broker.delivery_allowed(delivery, Instant::now())
}
#[cfg(feature = "fleet-quic")]
pub(super) fn fallback_write_cutoff(
    relay: &Relay,
    broker: &SetupBroker,
    data: Option<&crate::fleet::route_control::RouteControl>,
    delivery: &Delivery,
) -> Result<Option<Instant>> {
    let Some(id) = delivery.fallback_round() else {
        return Ok(None);
    };
    let control = data.context("fallback DATA control unavailable")?;
    ensure!(
        control.scope() == broker.scope(),
        "fallback control scope mismatch"
    );
    for peer in [delivery.sender(), delivery.recipient()] {
        let row = current(relay, broker, peer)?;
        ensure!(
            row.candidate_enabled && row.route_scope == Some(control.scope()),
            "fallback control not negotiated"
        );
    }
    let now = Instant::now();
    let (grant, approved) = control.fallback_frame_scope(id, now)?;
    Ok(Some(
        approved.min(broker.completed_candidate(id, grant, now)?.until),
    ))
}

#[cfg(test)]
#[path = "setup_relay_tests.rs"]
mod tests;
