//! Explicit opt-in history-query forwarding on the existing authenticated `/ws`.
//! The relay never validates grants, signatures, database state or result semantics.
//! It only validates the current authenticated socket, capability negotiation,
//! bounded envelope shape, and recipient connection generation.
use super::{Connected, Outbound, Relay};
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use serde_json::json;
use std::sync::Arc;
use uuid::Uuid;

const MAX_ENVELOPE: usize = 2 * crate::fleet::history_query::MAX_HISTORY_QUERY_MESSAGE + 1024;
const MAX_PAYLOAD: usize = crate::fleet::history_query::MAX_HISTORY_QUERY_MESSAGE;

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
    Challenge {
        id: Uuid,
        #[serde(rename = "peerDevice")]
        peer_device: String,
        payload: String,
    },
    Confirm {
        id: Uuid,
        #[serde(rename = "peerDevice")]
        peer_device: String,
        payload: String,
    },
    Result {
        id: Uuid,
        #[serde(rename = "peerDevice")]
        peer_device: String,
        payload: String,
    },
    Accepted {
        id: Uuid,
        #[serde(rename = "peerDevice")]
        peer_device: String,
        payload: String,
    },
}

fn current(relay: &Relay, device: &str, generation: &str, token_hash: &str) -> Result<Connected> {
    let row = relay
        .devices
        .lock()
        .map_err(|_| anyhow::anyhow!("device registry poisoned"))?
        .get(device)
        .cloned()
        .context("history device offline")?;
    ensure!(
        row.generation == generation,
        "history stale source connection"
    );
    ensure!(row.history_enabled, "history capability not negotiated");
    super::setup_control::device_valid(relay, device, token_hash)?;
    Ok(row)
}

fn recipient(relay: &Relay, device: &str) -> Result<Connected> {
    let row = relay
        .devices
        .lock()
        .map_err(|_| anyhow::anyhow!("device registry poisoned"))?
        .get(device)
        .cloned()
        .context("history peer offline")?;
    ensure!(row.history_enabled, "history peer did not opt in");
    super::setup_control::device_valid(relay, device, &row.token_hash)?;
    Ok(row)
}

pub(super) fn forward(
    relay: &Arc<Relay>,
    device: &str,
    generation: &str,
    token_hash: &str,
    raw: &str,
) -> Result<()> {
    ensure!(raw.len() <= MAX_ENVELOPE, "history envelope too large");
    let envelope: Envelope = serde_json::from_str(raw)?;
    ensure!(
        envelope.kind == "fleetHistory",
        "unexpected history envelope"
    );
    let (id, peer, stage, payload) = match envelope.request {
        Request::Offer {
            id,
            peer_device,
            payload,
        } => (id, peer_device, "offer", payload),
        Request::Challenge {
            id,
            peer_device,
            payload,
        } => (id, peer_device, "challenge", payload),
        Request::Confirm {
            id,
            peer_device,
            payload,
        } => (id, peer_device, "confirm", payload),
        Request::Result {
            id,
            peer_device,
            payload,
        } => (id, peer_device, "result", payload),
        Request::Accepted {
            id,
            peer_device,
            payload,
        } => (id, peer_device, "accepted", payload),
    };
    ensure!(
        !id.is_nil() && !peer.is_empty() && peer.len() <= 128,
        "invalid history route identity"
    );
    ensure!(
        !payload.is_empty() && payload.len() <= MAX_PAYLOAD,
        "invalid history payload size"
    );
    let sender = current(relay, device, generation, token_hash)?;
    let target = recipient(relay, &peer)?;
    ensure!(
        sender.history_version.is_some() && sender.history_version == target.history_version,
        "history peer protocol version differs"
    );
    ensure!(
        stage != "accepted" || sender.history_version == Some(2),
        "acceptance proof requires history protocol v2"
    );
    #[cfg(test)]
    if stage == "result" && relay.drop_history_results_for_test() {
        return Ok(());
    }
    let frame = json!({
        "type": "fleetHistory",
        "stage": stage,
        "id": id,
        "fromDevice": device,
        "payload": payload,
    });
    target
        .tx
        .try_send(Outbound::History(frame))
        .map_err(|_| anyhow::anyhow!("history recipient queue unavailable"))?;
    Ok(())
}

pub(super) fn delivery_allowed(
    relay: &Relay,
    device: &str,
    generation: &str,
    token_hash: &str,
) -> Result<()> {
    current(relay, device, generation, token_hash).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn history_envelope_requires_bounded_explicit_peer_and_payload() {
        let id = Uuid::new_v4();
        let raw = serde_json::to_string(&json!({
            "type": "fleetHistory",
            "request": {"stage": "offer", "id": id, "peerDevice": "peer-b", "payload": "abc"}
        }))
        .unwrap();
        let parsed: Envelope = serde_json::from_str(&raw).unwrap();
        assert_eq!(parsed.kind, "fleetHistory");
        let oversized = "x".repeat(MAX_PAYLOAD + 1);
        let raw = serde_json::to_string(&json!({
            "type": "fleetHistory",
            "request": {"stage": "offer", "id": id, "peerDevice": "peer-b", "payload": oversized}
        }))
        .unwrap();
        let parsed: Envelope = serde_json::from_str(&raw).unwrap();
        let Request::Offer { payload, .. } = parsed.request else {
            panic!()
        };
        assert!(payload.len() > MAX_PAYLOAD);
    }
}
