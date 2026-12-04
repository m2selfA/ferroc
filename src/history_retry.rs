//! Explicit native retry for v2 history queries. Each attempt consumes a new
//! caller approval. No CLI, relay or MCP path invokes this runner implicitly.
use super::{Credentials, HistorySession, relay_url, session};
use crate::{
    config::Policy,
    fleet::{
        history_query::{HistoryQueryApproval, HistoryQueryScope},
        protocol::Direction,
        source_task_journal::SourceTaskJournal,
    },
    runtime::Runtime,
};
use anyhow::{Context, Result, bail, ensure};
use std::{future::Future, sync::Arc, time::Duration};
use tokio::{
    sync::watch,
    time::{Instant, sleep_until, timeout_at},
};
use uuid::Uuid;

#[derive(Debug)]
pub(super) struct TransportLost;
impl std::fmt::Display for TransportLost {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("negotiated history WebSocket lost before local query completion")
    }
}
impl std::error::Error for TransportLost {}

pub(super) fn read_lost(error: &tokio_tungstenite::tungstenite::Error) -> bool {
    use std::io::ErrorKind;
    use tokio_tungstenite::tungstenite::{Error, error::ProtocolError};
    matches!(
        error,
        Error::Protocol(ProtocolError::ResetWithoutClosingHandshake)
    ) || matches!(error, Error::Io(e) if matches!(e.kind(), ErrorKind::UnexpectedEof | ErrorKind::ConnectionReset | ErrorKind::ConnectionAborted | ErrorKind::BrokenPipe))
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct RetryBinding {
    role: Direction,
    job_digest: [u8; 32],
    local_identity: [u8; 32],
    peer_identity: [u8; 32],
    endpoint: reqwest::Url,
}

/// A local, current query approval for the Runtime supplied to the factory.
/// The target must approve its database independently. A source must supply its
/// fenced report journal; successful source attempts persist before stopping.
pub enum HistoryRetryApproval {
    Source {
        scope: HistoryQueryScope,
        approval: HistoryQueryApproval,
        journal: Arc<SourceTaskJournal>,
    },
    Target {
        scope: HistoryQueryScope,
        approval: HistoryQueryApproval,
    },
}

/// Run up to three explicitly named, independently provisioned v2 attempts.
/// `approve` runs once per attempted ID, only after the previous Runtime drains.
/// A peer must independently arm the same attempt; the runner does not acquire
/// approvals from the relay or coordinate with the other side. `Ok` denotes local
/// completion only. The budget stops admission/connection work, not kernel IO
/// or drain already in progress. Timeout never starts a successor.
pub async fn run_history_v2_with_retry<F, A>(
    policy: &Policy,
    creds: &Credentials,
    request_ids: &[Uuid],
    budget: Duration,
    approve: F,
) -> Result<()>
where
    F: FnMut(Arc<Runtime>, Uuid) -> A,
    A: Future<Output = Result<HistoryRetryApproval>>,
{
    let (_keepalive, stop) = watch::channel(false);
    run_history_v2_with_retry_until(policy, creds, request_ids, budget, approve, stop).await
}

/// Same explicitly approved retry plan with a caller-owned stop signal.
/// A change or closure stops admission, signals the current socket session and
/// awaits its cleanup and Runtime drain before returning. It never cancels by
/// abandoning the running session future and never starts a successor on stop.
pub async fn run_history_v2_with_retry_until<F, A>(
    policy: &Policy,
    creds: &Credentials,
    request_ids: &[Uuid],
    budget: Duration,
    mut approve: F,
    mut stop: watch::Receiver<bool>,
) -> Result<()>
where
    F: FnMut(Arc<Runtime>, Uuid) -> A,
    A: Future<Output = Result<HistoryRetryApproval>>,
{
    validate_plan(request_ids, budget)?;
    let deadline = Instant::now() + budget;
    let relay = relay_url(&creds.relay_url)?;
    let mut initial: Option<RetryBinding> = None;
    for (index, &id) in request_ids.iter().enumerate() {
        ensure!(
            !*stop.borrow() && stop.has_changed().is_ok(),
            "history retry cancelled"
        );
        ensure!(Instant::now() < deadline, "history retry budget expired");
        let runtime = Arc::new(Runtime::new(policy.clone()));
        let result = async {
            let agreed = tokio::select! {
                biased;
                _ = stop.changed() => bail!("history retry cancelled"),
                value = timeout_at(deadline, approve(runtime.clone(), id)) => {
                    value.context("history retry approval budget expired")??
                }
            };
            let (scope, approval, role, journal) = match agreed {
                HistoryRetryApproval::Source {
                    scope,
                    approval,
                    journal,
                } => (scope, approval, Direction::SourceToTarget, Some(journal)),
                HistoryRetryApproval::Target { scope, approval } => {
                    (scope, approval, Direction::TargetToSource, None)
                }
            };
            let binding = {
                let _registry = runtime.fleet_history_guard()?;
                let (device, _) = scope.backend_binding(&runtime)?;
                let (local, peer, endpoint) = scope.retry_binding();
                let endpoint = relay_url(endpoint)?;
                ensure!(
                    device == creds.device_id && endpoint == relay,
                    "history retry credential/endpoint mismatch"
                );
                let (_, digest) = approval.backend_admission(&scope, role)?;
                RetryBinding {
                    role,
                    job_digest: digest,
                    local_identity: local,
                    peer_identity: peer,
                    endpoint,
                }
            };
            ensure!(
                initial.as_ref().is_none_or(|previous| previous == &binding),
                "history retry cannot change role, job, identity or endpoint"
            );
            initial.get_or_insert(binding);
            ensure!(
                !*stop.borrow() && stop.has_changed().is_ok(),
                "history retry cancelled"
            );
            if let Some(journal) = journal.as_ref() {
                approval.reserve_source_request(id, journal)?;
            }
            ensure!(
                !*stop.borrow() && stop.has_changed().is_ok(),
                "history retry cancelled"
            );
            ensure!(Instant::now() < deadline, "history retry budget expired");
            let (backend, outbox) = runtime.open_fleet_history_backend(scope)?;
            let completion = match role {
                Direction::SourceToTarget => backend.start_source_with_consumption(id, approval)?,
                Direction::TargetToSource => backend.arm_target_with_consumption(id, approval)?,
            };
            let mut history = HistorySession::new_with_consumption(backend, outbox)?
                .with_completion(completion)
                .with_report_request_id(id);
            if let Some(journal) = journal {
                history = history.with_source_history(journal);
            }
            let (session_stop, watch) = watch::channel(false);
            let running = session(
                runtime.clone(),
                creds,
                None,
                Some(history),
                super::SessionMode::HistoryRetry,
                &|_| {},
                watch,
            );
            tokio::pin!(running);
            tokio::select! {
                biased;
                _ = stop.changed() => {
                    let _ = session_stop.send(true);
                    let _ = running.await;
                    bail!("history retry cancelled");
                }
                _ = sleep_until(deadline) => {
                    let _ = session_stop.send(true);
                    let _ = running.await;
                    bail!("history retry budget expired");
                }
                result = &mut running => {
                    ensure!(result?, "history retry relay refused credentials or closed fatally");
                    Ok(())
                }
            }
        }
        .await;
        runtime.shutdown_fleet_host().await?;
        match result {
            Ok(()) => return Ok(()),
            Err(error) if error.is::<TransportLost>() && index + 1 < request_ids.len() => continue,
            Err(error) => return Err(error),
        }
    }
    unreachable!("validated nonempty history retry plan")
}

fn validate_plan(ids: &[Uuid], budget: Duration) -> Result<()> {
    ensure!(
        (2..=3).contains(&ids.len()),
        "history retry needs two or three explicit attempts"
    );
    ensure!(
        !budget.is_zero() && budget <= Duration::from_secs(90),
        "history retry budget must be within 90 seconds"
    );
    for (i, id) in ids.iter().enumerate() {
        ensure!(
            !id.is_nil() && !ids[..i].contains(id),
            "history retry requires fresh non-nil request IDs"
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Error as IoError, ErrorKind};
    use tokio_tungstenite::tungstenite::Error as WsError;

    #[test]
    fn retry_plan_requires_two_or_three_fresh_ids_and_bounded_budget() {
        let a = Uuid::new_v4();
        let b = Uuid::new_v4();
        assert!(validate_plan(&[a, b], Duration::from_secs(1)).is_ok());
        assert!(validate_plan(&[a, b, Uuid::new_v4()], Duration::from_secs(90)).is_ok());
        assert_eq!(
            validate_plan(&[a], Duration::from_secs(1))
                .unwrap_err()
                .to_string(),
            "history retry needs two or three explicit attempts"
        );
        assert_eq!(
            validate_plan(
                &[a, b, Uuid::new_v4(), Uuid::new_v4()],
                Duration::from_secs(1)
            )
            .unwrap_err()
            .to_string(),
            "history retry needs two or three explicit attempts"
        );
        assert_eq!(
            validate_plan(&[a, a], Duration::from_secs(1))
                .unwrap_err()
                .to_string(),
            "history retry requires fresh non-nil request IDs"
        );
        assert_eq!(
            validate_plan(&[Uuid::nil(), b], Duration::from_secs(1))
                .unwrap_err()
                .to_string(),
            "history retry requires fresh non-nil request IDs"
        );
        assert_eq!(
            validate_plan(&[a, b], Duration::ZERO)
                .unwrap_err()
                .to_string(),
            "history retry budget must be within 90 seconds"
        );
        assert_eq!(
            validate_plan(&[a, b], Duration::from_secs(91))
                .unwrap_err()
                .to_string(),
            "history retry budget must be within 90 seconds"
        );
    }

    #[test]
    fn retry_binding_includes_endpoint_and_identity_fields() {
        let first = RetryBinding {
            role: Direction::SourceToTarget,
            job_digest: [1; 32],
            local_identity: [2; 32],
            peer_identity: [3; 32],
            endpoint: relay_url("https://relay-a.example").unwrap(),
        };
        let mut changed = first.clone();
        changed.endpoint = relay_url("https://relay-b.example").unwrap();
        assert_ne!(first, changed);
        changed = first.clone();
        changed.job_digest = [4; 32];
        assert_ne!(first, changed);
        changed = first.clone();
        changed.role = Direction::TargetToSource;
        assert_ne!(first, changed);
        changed = first.clone();
        changed.local_identity = [5; 32];
        assert_ne!(first, changed);
        changed = first.clone();
        changed.peer_identity = [6; 32];
        assert_ne!(first, changed);
    }

    #[test]
    fn retry_only_classifies_connection_loss_as_retriable() {
        assert!(read_lost(&WsError::Io(IoError::new(
            ErrorKind::UnexpectedEof,
            "eof"
        ))));
        assert!(read_lost(&WsError::Io(IoError::new(
            ErrorKind::ConnectionReset,
            "reset"
        ))));
        assert!(!read_lost(&WsError::Io(IoError::new(
            ErrorKind::TimedOut,
            "timeout"
        ))));
        assert!(!read_lost(&WsError::Protocol(
            tokio_tungstenite::tungstenite::error::ProtocolError::WrongHttpMethod,
        )));
    }
    #[tokio::test]
    async fn retry_stop_before_admission_never_calls_approval() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let root = tempfile::tempdir().unwrap();
        let policy = Policy::new(vec![root.path().to_path_buf()], false).unwrap();
        let creds = Credentials {
            relay_url: "http://127.0.0.1:9".into(),
            device_id: "public-test".into(),
            device_token: "public-test".into(),
            name: "public-test".into(),
            paired_at: "test".into(),
        };
        for closed in [false, true] {
            let calls = Arc::new(AtomicUsize::new(0));
            let observed = calls.clone();
            let (sender, receiver) = watch::channel(!closed);
            if closed {
                drop(sender);
            }
            let result = run_history_v2_with_retry_until(
                &policy,
                &creds,
                &[Uuid::new_v4(), Uuid::new_v4()],
                Duration::from_secs(1),
                move |_, _| {
                    observed.fetch_add(1, Ordering::SeqCst);
                    async { bail!("unexpected approval") }
                },
                receiver,
            )
            .await;
            assert_eq!(result.unwrap_err().to_string(), "history retry cancelled");
            assert_eq!(calls.load(Ordering::SeqCst), 0);
        }
    }
}
