use super::{AgentEvent, Credentials, SessionMode, session};
use crate::{
    fleet::{
        directory_catalog::ConfirmedDirectorySource,
        setup_config::SetupProvision,
        sync_exec::CancelToken,
        sync_run::{RunState, RunStatus},
    },
    runtime::Runtime,
};
use anyhow::{Result, ensure};
use std::sync::Arc;
use tokio::sync::{Notify, watch};

/// One connection and one locally confirmed run. The terminal report follows
/// actual local session drain. It does not assert any remote cleanup.
pub async fn run_with_directory_source_until(
    runtime: Arc<Runtime>,
    creds: &Credentials,
    provision: &SetupProvision,
    mut source: ConfirmedDirectorySource,
    mut report: impl FnMut(&RunStatus) -> Result<()>,
    mut stop: watch::Receiver<bool>,
) -> Result<()> {
    source.validate_session(&runtime, provision, &creds.device_id)?;
    provision.validate_route_origin(&creds.relay_url)?;
    let initial = source.ledger().status();
    if initial.state == RunState::Complete {
        return report(&initial);
    }
    if *stop.borrow() {
        report(&source.cancel()?)?;
        anyhow::bail!("directory source cancelled");
    }
    report(&initial)?;
    let welcome = Notify::new();
    let on_event = |event| {
        if matches!(event, AgentEvent::Connected) {
            welcome.notify_one();
        }
    };
    let (shutdown, stopped) = watch::channel(false);
    let cancel = CancelToken::new();
    let mut connection = Box::pin(session(
        runtime,
        creds,
        Some(provision),
        None,
        SessionMode::DirectorySource,
        &on_event,
        stopped,
    ));
    let drive_result = {
        let mut drive = Box::pin(async {
            tokio::select! { biased;
                _ = stop.changed() => return source.cancel(),
                _ = welcome.notified() => {},
            }
            loop {
                let mut step = Box::pin(source.run_next(&cancel));
                let outcome = tokio::select! { biased;
                    _ = stop.changed() => { cancel.cancel(); step.await },
                    v = &mut step => v,
                }?;
                if outcome.state != RunState::Running {
                    return Ok(outcome);
                }
                report(&outcome)?;
            }
        });
        tokio::select! { biased;
            outcome = &mut drive => Ok(outcome),
            result = &mut connection => Err(result),
        }
    };
    match drive_result {
        Ok(outcome) => {
            let _ = shutdown.send(true);
            let closed = connection.await;
            let terminal = outcome?;
            report(&terminal)?;
            ensure!(
                terminal.state == RunState::Complete,
                "directory source {:?}",
                terminal.state
            );
            ensure!(closed?, "directory relay rejected the source connection");
            Ok(())
        }
        Err(closed) => {
            report(&source.connection_lost()?)?;
            closed?;
            anyhow::bail!("directory source session ended before completion")
        }
    }
}
