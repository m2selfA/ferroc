#[cfg(feature = "fleet-core")]
use crate::fleet::{
    history_query_backend::{HistoryBackendOutcome, HistoryQueryBackend, HistoryQueryOutbox},
    source_task_journal::SourceTaskJournal,
};
use crate::{
    protocol::{MAX_FRAME, RelayMessage, VERSION},
    runtime::{Runtime, tools},
};
use anyhow::{Context, Result, bail, ensure};
use futures_util::{SinkExt, StreamExt};
use reqwest::Url;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
#[cfg(feature = "fleet-core")]
use std::collections::HashMap;
use std::{collections::HashSet, future::Future, path::Path, pin::Pin, sync::Arc, time::Duration};
use tokio::{
    io::AsyncWriteExt,
    sync::mpsc,
    task::JoinSet,
    time::{Instant, timeout},
};
use tokio_tungstenite::tungstenite::{Message, protocol::WebSocketConfig};

#[cfg(all(feature = "fleet-core", any(windows, target_os = "linux")))]
#[path = "directory_source_session.rs"]
mod directory_source_session;
#[cfg(all(feature = "fleet-core", any(windows, target_os = "linux")))]
#[path = "directory_target_session.rs"]
mod directory_target_session;
#[cfg(all(feature = "fleet-core", any(windows, target_os = "linux")))]
pub use directory_source_session::run_with_directory_source_until;
#[cfg(feature = "fleet-core")]
#[path = "history_retry.rs"]
mod history_retry;
#[cfg(feature = "fleet-core")]
pub use history_retry::{
    HistoryRetryApproval, run_history_v2_with_retry, run_history_v2_with_retry_until,
};

#[cfg(feature = "fleet-quic")]
#[path = "stock_candidate_session.rs"]
mod stock_candidate_session;
#[cfg(feature = "fleet-quic")]
#[path = "stock_fallback_session.rs"]
mod stock_fallback_session;

#[allow(dead_code)]
#[derive(Debug)]
enum HistoryCompletion {
    #[cfg(feature = "fleet-core")]
    SourceObservation(Box<crate::fleet::history_query::HistoryQueryObservation>),
    #[cfg(feature = "fleet-core")]
    TargetReplyWritten,
    #[cfg(feature = "fleet-core")]
    TargetVerifiedSourceAcceptance,
}
type HistoryCompletionFuture = Pin<Box<dyn Future<Output = Result<HistoryCompletion>> + Send>>;

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Credentials {
    pub relay_url: String,
    pub device_id: String,
    pub device_token: String,
    pub name: String,
    pub paired_at: String,
}
#[cfg(feature = "fleet-core")]
type HistorySessionParts = (
    HistoryQueryBackend,
    HistoryQueryOutbox,
    String,
    Option<tokio::sync::oneshot::Receiver<Result<HistoryBackendOutcome>>>,
    Option<Arc<SourceTaskJournal>>,
    Option<uuid::Uuid>,
    u16,
);
#[cfg(feature = "fleet-core")]
pub struct HistorySession {
    backend: HistoryQueryBackend,
    outbox: HistoryQueryOutbox,
    peer_device: String,
    completion: Option<tokio::sync::oneshot::Receiver<Result<HistoryBackendOutcome>>>,
    source_history: Option<Arc<SourceTaskJournal>>,
    report_request_id: Option<uuid::Uuid>,
    protocol_version: u16,
}
#[cfg(feature = "fleet-core")]
impl HistorySession {
    pub fn new(backend: HistoryQueryBackend, outbox: HistoryQueryOutbox) -> Result<Self> {
        let version = backend
            .protocol_version()?
            .context("history backend has no active round")?;
        Self::new_for_version(backend, outbox, version)
    }

    pub fn new_with_consumption(
        backend: HistoryQueryBackend,
        outbox: HistoryQueryOutbox,
    ) -> Result<Self> {
        Self::new_for_version(
            backend,
            outbox,
            crate::fleet::history_query::HISTORY_QUERY_ACCEPTANCE_VERSION,
        )
    }

    fn new_for_version(
        backend: HistoryQueryBackend,
        outbox: HistoryQueryOutbox,
        version: u16,
    ) -> Result<Self> {
        ensure!(
            backend.protocol_version()? == Some(version),
            "history backend/session protocol version mismatch"
        );
        ensure!(
            backend.scope() == outbox.scope(),
            "history backend/outbox scope mismatch"
        );
        ensure!(
            backend.peer_device() == outbox.peer_device(),
            "history backend/outbox peer mismatch"
        );
        Ok(Self {
            peer_device: backend.peer_device().to_owned(),
            backend,
            outbox,
            completion: None,
            source_history: None,
            report_request_id: None,
            protocol_version: version,
        })
    }
    pub fn with_completion(
        mut self,
        completion: tokio::sync::oneshot::Receiver<Result<HistoryBackendOutcome>>,
    ) -> Self {
        self.completion = Some(completion);
        self
    }
    pub fn with_source_history(mut self, journal: Arc<SourceTaskJournal>) -> Self {
        self.source_history = Some(journal);
        self
    }
    pub fn with_report_request_id(mut self, request_id: uuid::Uuid) -> Self {
        self.report_request_id = Some(request_id);
        self
    }
    fn into_parts(self) -> HistorySessionParts {
        (
            self.backend,
            self.outbox,
            self.peer_device,
            self.completion,
            self.source_history,
            self.report_request_id,
            self.protocol_version,
        )
    }
}

pub fn relay_url(input: &str) -> Result<Url> {
    let mut url = Url::parse(input)?;
    ensure!(
        url.username().is_empty()
            && url.password().is_none()
            && url.query().is_none()
            && url.fragment().is_none(),
        "relay URL must not contain credentials, query or fragment"
    );
    let loopback = matches!(
        url.host_str(),
        Some("localhost" | "127.0.0.1" | "[::1]" | "::1")
    );
    ensure!(
        url.scheme() == "https" || (url.scheme() == "http" && loopback),
        "use HTTPS except for loopback development"
    );
    let path = url.path().trim_end_matches('/').to_owned();
    url.set_path(&path);
    Ok(url)
}
pub fn websocket_url(input: &str) -> Result<Url> {
    let mut url = relay_url(input)?;
    let scheme = if url.scheme() == "https" { "wss" } else { "ws" };
    url.set_scheme(scheme)
        .map_err(|_| anyhow::anyhow!("invalid WS scheme"))?;
    if !url.path().ends_with("/ws") {
        url.set_path(&format!("{}/ws", url.path().trim_end_matches('/')));
    }
    Ok(url)
}
async fn post(
    client: &reqwest::Client,
    url: String,
    body: Value,
) -> Result<(reqwest::StatusCode, Value)> {
    let res = client
        .post(url)
        .json(&body)
        .send()
        .await
        .map_err(crate::network::http_error)?;
    let status = res.status();
    ensure!(
        res.content_length()
            .is_none_or(|len| len <= MAX_FRAME as u64),
        "pairing response too large"
    );
    let mut res = res;
    let mut bytes = Vec::new();
    while let Some(chunk) = res.chunk().await.map_err(crate::network::http_error)? {
        ensure!(
            bytes.len() + chunk.len() <= MAX_FRAME,
            "pairing response too large"
        );
        bytes.extend_from_slice(&chunk);
    }
    Ok((
        status,
        serde_json::from_slice(&bytes)
            .with_context(|| format!("invalid pairing response (HTTP {status})"))?,
    ))
}
pub async fn save_credentials(path: &Path, creds: &Credentials) -> Result<()> {
    let parent = path.parent().context("credential directory")?;
    tokio::fs::create_dir_all(parent).await?;
    ensure!(
        !path.try_exists()?,
        "credential file already exists; use a different --home"
    );
    let temp = parent.join(format!(".device-{}.tmp", uuid::Uuid::new_v4()));
    struct Cleanup(std::path::PathBuf);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }
    let _cleanup = Cleanup(temp.clone());
    let mut opts = tokio::fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    opts.mode(0o600);
    let mut file = opts.open(&temp).await?;
    #[cfg(windows)]
    {
        // Restrict the empty temporary file BEFORE any secret is written.
        let identity = timeout(
            Duration::from_secs(5),
            tokio::process::Command::new("whoami.exe")
                .kill_on_drop(true)
                .output(),
        )
        .await??;
        ensure!(
            identity.status.success(),
            "unable to determine Windows credential owner"
        );
        let user = String::from_utf8(identity.stdout)?.trim().to_owned();
        let status = timeout(
            Duration::from_secs(5),
            tokio::process::Command::new("icacls.exe")
                .arg(&temp)
                .args(["/inheritance:r", "/grant:r", &format!("{user}:F")])
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .kill_on_drop(true)
                .status(),
        )
        .await??;
        ensure!(
            status.success(),
            "unable to restrict credential ACL; refusing to save token"
        );
    }
    file.write_all(&serde_json::to_vec_pretty(creds)?).await?;
    file.sync_all().await?;
    drop(file);
    // Windows rename cannot replace an existing file atomically. Do not delete it and expose a gap.
    ensure!(
        !path.try_exists()?,
        "credential file already exists; preserve it and use a different --home for pairing"
    );
    // Atomic create-without-replacement; retains private ACL/mode and refuses a raced destination.
    tokio::fs::hard_link(&temp, path).await?;
    Ok(())
}
pub async fn load_credentials(path: &Path) -> Result<Option<Credentials>> {
    match tokio::fs::metadata(path).await {
        Ok(m) => {
            ensure!(
                m.is_file() && m.len() <= MAX_FRAME as u64,
                "invalid credential file"
            );
            Ok(Some(serde_json::from_slice(&tokio::fs::read(path).await?)?))
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}
pub async fn pair(input: &str, name: &str, path: &Path) -> Result<Credentials> {
    pair_with_network(input, name, path, &crate::network::Network::default()).await
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AgentEvent {
    Pairing {
        verification_uri: String,
        user_code: String,
    },
    Connecting,
    Connected,
    /// Target-local observations, not a file receipt or a peer report.
    DirectoryTargetPrepared {
        created: usize,
    },
    /// Local directory times read back; no file receipt or remote proof.
    DirectoryTargetMtimeObserved {
        directories: usize,
    },
    /// Local target workers closed after all members settled; not final ACK delivery.
    DirectoryTargetDrained,
    Reconnecting {
        delay_seconds: u64,
    },
}
pub async fn pair_with_network(
    input: &str,
    name: &str,
    path: &Path,
    network: &crate::network::Network,
) -> Result<Credentials> {
    pair_with_network_observed(input, name, path, network, &|_| {}).await
}
pub async fn pair_with_network_observed(
    input: &str,
    name: &str,
    path: &Path,
    network: &crate::network::Network,
    observe: &(dyn Fn(AgentEvent) + Send + Sync),
) -> Result<Credentials> {
    let base = relay_url(input)?
        .to_string()
        .trim_end_matches('/')
        .to_owned();
    let client = network.client(Some(Duration::from_secs(15)))?;
    let (status, start) = post(
        &client,
        format!("{base}/device/start"),
        json!({"client_name":name}),
    )
    .await?;
    ensure!(
        status == reqwest::StatusCode::OK,
        "relay rejected pairing start: {status}"
    );
    let code = start["device_code"]
        .as_str()
        .context("missing device_code")?;
    let user_code = start["user_code"].as_str().context("missing user_code")?;
    let uri = start["verification_uri"]
        .as_str()
        .context("missing verification_uri")?;
    // Print only user-facing verification URI/code, never the secret polling code/token.
    eprintln!("Pair device: {uri}\nCode: {user_code}");
    let expires = start["expires_in"].as_u64().context("missing expires_in")?;
    ensure!((1..=3600).contains(&expires), "invalid pairing expiry");
    observe(AgentEvent::Pairing {
        verification_uri: uri.chars().filter(|c| !c.is_control()).take(512).collect(),
        user_code: user_code
            .chars()
            .filter(|c| !c.is_control())
            .take(64)
            .collect(),
    });
    let deadline = Instant::now() + Duration::from_secs(expires);
    let mut interval = start["interval"].as_u64().unwrap_or(5).clamp(2, 60);
    let device_id = uuid::Uuid::new_v4().to_string();
    loop {
        ensure!(Instant::now() < deadline, "pairing expired");
        tokio::time::sleep_until((Instant::now() + Duration::from_secs(interval)).min(deadline))
            .await;
        ensure!(Instant::now() < deadline, "pairing expired");
        let (status,poll)=timeout(deadline.saturating_duration_since(Instant::now()),post(&client,format!("{base}/device/poll"),json!({"device_code":code,"device_id":device_id,"name":name,"platform":format!("{}/{}",std::env::consts::OS,std::env::consts::ARCH)}))).await.context("pairing expired")??;
        if status.is_success()
            && let (Some(token), Some(id)) =
                (poll["device_token"].as_str(), poll["device_id"].as_str())
        {
            let creds = Credentials {
                relay_url: base,
                device_id: id.to_owned(),
                device_token: token.to_owned(),
                name: name.to_owned(),
                paired_at: format!(
                    "unix:{}",
                    std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)?
                        .as_secs()
                ),
            };
            save_credentials(path, &creds).await?;
            return Ok(creds);
        }
        match poll["error"].as_str() {
            Some("authorization_pending") => {}
            Some("slow_down") => interval = (interval + 5).min(120),
            Some("access_denied") => bail!("pairing denied"),
            Some("expired_token") => bail!("pairing expired"),
            _ => bail!("pairing failed (HTTP {status})"),
        }
    }
}
pub fn hello(creds: &Credentials, setup: bool) -> Value {
    hello_with_tools_and_history(creds, setup, None, tools())
}
/// Same handshake with an explicit local tool catalog (fleet MCP attaches its
/// own four tools only when the local service exists).
pub fn hello_with_tools(
    creds: &Credentials,
    setup: bool,
    tools: Vec<crate::protocol::ToolDefinition>,
) -> Value {
    hello_with_tools_and_history(creds, setup, None, tools)
}
/// Explicit history-query capability advertisement for a caller that has
/// already installed a native query backend. Stock agents use `hello` and do
/// not advertise this capability. The wire flag grants no approval or DB
/// authority by itself.
#[cfg(feature = "fleet-core")]
pub fn hello_with_history(creds: &Credentials, setup: bool, history: bool) -> Value {
    hello_with_tools_and_history(creds, setup, history.then_some(1), tools())
}
fn hello_with_tools_and_history(
    creds: &Credentials,
    setup: bool,
    history: Option<u16>,
    tools: Vec<crate::protocol::ToolDefinition>,
) -> Value {
    let platform = match std::env::consts::OS {
        "windows" => "win32",
        "macos" => "darwin",
        s => s,
    };
    let arch = match std::env::consts::ARCH {
        "x86_64" => "x64",
        "aarch64" => "arm64",
        s => s,
    };
    #[cfg(not(feature = "fleet-core"))]
    let _ = history;
    let mut value = json!({"type":"hello","protocol":VERSION,"device":{"deviceId":creds.device_id,"name":creds.name,"platform":platform,"arch":arch,
        "hostname":std::env::var("COMPUTERNAME").or_else(|_|std::env::var("HOSTNAME")).unwrap_or_else(|_|"ferroc-host".into()),
        "agentVersion":env!("CARGO_PKG_VERSION"),"coreVersion":concat!("ferroc-",env!("CARGO_PKG_VERSION"))},"tools":tools});
    if setup {
        value["fleetSetupProtocol"] = json!(1);
    }
    #[cfg(feature = "fleet-core")]
    if let Some(version) = history {
        value["fleetHistoryProtocol"] = json!(version);
    }
    value
}

#[cfg(feature = "fleet-core")]
type SetupArg<'a> = Option<&'a crate::fleet::setup_config::SetupProvision>;
#[cfg(not(feature = "fleet-core"))]
type SetupArg<'a> = Option<&'a ()>;
#[cfg(feature = "fleet-core")]
type TransferTask = (
    uuid::Uuid,
    Result<crate::fleet::transport_driver::TransferOutcome>,
);
#[cfg(not(feature = "fleet-core"))]
type TransferTask = (uuid::Uuid, Result<()>);
#[cfg(feature = "fleet-core")]
async fn next_mcp_start(
    rx: &mut Option<
        tokio::sync::mpsc::UnboundedReceiver<crate::fleet::mcp_transfer::ApprovedStart>,
    >,
) -> Option<crate::fleet::mcp_transfer::ApprovedStart> {
    match rx {
        Some(rx) => rx.recv().await,
        None => std::future::pending().await,
    }
}
#[cfg(not(feature = "fleet-core"))]
async fn next_mcp_start(_rx: &mut Option<tokio::sync::mpsc::UnboundedReceiver<()>>) -> Option<()> {
    std::future::pending().await
}
#[cfg(feature = "fleet-core")]
async fn next_local_activation(
    rx: &mut Option<tokio::sync::mpsc::Receiver<crate::fleet::local_rounds::LocalActivation>>,
) -> Option<crate::fleet::local_rounds::LocalActivation> {
    match rx {
        Some(rx) => rx.recv().await,
        None => std::future::pending().await,
    }
}
#[cfg(not(feature = "fleet-core"))]
async fn next_local_activation(_rx: &mut Option<tokio::sync::mpsc::Receiver<()>>) -> Option<()> {
    std::future::pending().await
}
/// One value headed for the socket, optionally with a setup write receipt.
struct Pending(Value, Option<tokio::sync::oneshot::Sender<()>>);

#[cfg(feature = "fleet-quic")]
fn present_candidate_round(
    id: uuid::Uuid,
    mut owner: crate::fleet::setup_lease::SetupLease,
    tx: &mpsc::Sender<Pending>,
    leases: &mut Vec<(uuid::Uuid, crate::fleet::setup_lease::SetupLease)>,
) -> Result<()> {
    let frame = owner.request_data_route(id)?;
    tx.try_send(Pending(frame, None))
        .map_err(|_| anyhow::anyhow!("DATA presentation queue unavailable"))?;
    leases.push((id, owner));
    eprintln!("fleet setup round {id}: candidates verified; DATA route requested");
    Ok(())
}
struct SetupCompletion {
    prepared: bool,
    #[cfg(feature = "fleet-core")]
    proof: Option<crate::fleet::setup::PreparedSetup>,
}
enum SessionMode {
    Ordinary,
    #[cfg(feature = "fleet-core")]
    HistoryRetry,
    #[cfg(all(feature = "fleet-core", any(windows, target_os = "linux")))]
    DirectoryTarget(Box<crate::fleet::directory_catalog::ConfirmedDirectoryTarget>),
    #[cfg(all(feature = "fleet-core", any(windows, target_os = "linux")))]
    DirectorySource,
}
fn session<'a>(
    runtime: Arc<Runtime>,
    creds: &'a Credentials,
    setup: SetupArg<'a>,
    #[cfg(feature = "fleet-core")] history: Option<HistorySession>,
    mode: SessionMode,
    observe: &'a (dyn Fn(AgentEvent) + Send + Sync),
    stop: tokio::sync::watch::Receiver<bool>,
) -> Pin<Box<impl Future<Output = Result<bool>> + Send + 'a>> {
    // Keep the large session state out of nested agent futures.
    Box::pin(session_inner(
        runtime,
        creds,
        setup,
        #[cfg(feature = "fleet-core")]
        history,
        mode,
        observe,
        stop,
    ))
}

async fn session_inner(
    runtime: Arc<Runtime>,
    creds: &Credentials,
    setup: SetupArg<'_>,
    #[cfg(feature = "fleet-core")] history: Option<HistorySession>,
    mode: SessionMode,
    observe: &(dyn Fn(AgentEvent) + Send + Sync),
    mut stop: tokio::sync::watch::Receiver<bool>,
) -> Result<bool> {
    if *stop.borrow() {
        return Ok(true);
    }
    #[cfg(feature = "fleet-core")]
    if let Some(provision) = setup {
        provision.validate_route_origin(&creds.relay_url)?;
    }
    #[cfg(feature = "fleet-quic")]
    let mut stock_candidate = setup
        .and_then(|p| p.candidate_exchange())
        .map(|config| {
            ensure!(
                history.is_none() && runtime.fleet_mcp()?.is_none(),
                "candidate exchange requires a dedicated stock session"
            );
            stock_candidate_session::StockCandidateSession::new(config, &runtime.policy.network)
        })
        .transpose()?;
    #[cfg(feature = "fleet-quic")]
    let mut candidate_deadline: Option<Instant> = None;
    #[cfg(feature = "fleet-quic")]
    let direct_round = setup
        .and_then(|p| p.candidate_exchange())
        .and_then(|c| c.direct.as_ref().map(|_| c.round));
    #[cfg(feature = "fleet-quic")]
    let mut candidate_ready = None;
    #[cfg(feature = "fleet-quic")]
    let mut stock_fallback = None;
    let retry_history = match &mode {
        #[cfg(feature = "fleet-core")]
        SessionMode::HistoryRetry => true,
        _ => false,
    };
    #[cfg(all(feature = "fleet-core", any(windows, target_os = "linux")))]
    let directory_only = matches!(
        &mode,
        SessionMode::DirectorySource | SessionMode::DirectoryTarget(_)
    );
    #[cfg(all(feature = "fleet-core", any(windows, target_os = "linux")))]
    let mut directory_target = match mode {
        SessionMode::DirectoryTarget(target) => Some(
            directory_target_session::DirectoryTargetSession::new(*target),
        ),
        _ => None,
    };

    #[cfg(not(all(feature = "fleet-core", any(windows, target_os = "linux"))))]
    let directory_only = false;
    let url = websocket_url(&creds.relay_url)?;
    let config = WebSocketConfig::default()
        .max_message_size(Some(MAX_FRAME))
        .max_frame_size(Some(MAX_FRAME));
    let connection = tokio::select! {
        result = runtime.policy.network.websocket(url, &creds.device_token, config) => result?,
        _ = stop.changed() => return Ok(true),
    };
    let Some(mut ws) = connection else {
        return Ok(false);
    };
    // A backend exists only for an explicitly provisioned agent; the wire
    // never enables it. Replacing a previous scope requires it to be retired.
    #[cfg(feature = "fleet-core")]
    let (mut setup_backend, mut setup_outbox, mut setup_rounds) = match setup {
        Some(provision) => {
            let rounds = if directory_only {
                Vec::new()
            } else {
                provision.rounds()?
            };
            let (backend, outbox) = runtime.open_fleet_setup(&creds.device_id, 4)?;
            (Some(backend), Some(outbox), rounds)
        }
        None => (None, None, Vec::new()),
    };
    #[cfg(feature = "fleet-core")]
    let (mut local_round_session, mut local_commands) = match (setup, setup_backend.as_ref()) {
        (Some(provision), Some(backend)) => {
            let (scope, receiver) =
                runtime.bind_fleet_local_rounds(provision, backend.scope(), &creds.relay_url)?;
            (Some(scope), Some(receiver))
        }
        _ => (None, None),
    };
    #[cfg(not(feature = "fleet-core"))]
    let mut local_commands: Option<tokio::sync::mpsc::Receiver<()>> = None;
    let flag = setup.is_some();
    #[cfg(feature = "fleet-core")]
    let history_enabled = history.is_some();
    #[cfg(not(feature = "fleet-core"))]
    let history_enabled = false;
    #[cfg(feature = "fleet-core")]
    let (
        mut history_backend,
        history_outbox,
        history_peer,
        history_completion,
        history_store,
        report_request_id,
        history_protocol_version,
    ) = history
        .map(HistorySession::into_parts)
        .map(
            |(backend, outbox, peer, completion, store, request_id, version)| {
                (
                    Some(backend),
                    Some(outbox),
                    Some(peer),
                    completion,
                    store,
                    request_id,
                    Some(version),
                )
            },
        )
        .unwrap_or((None, None, None, None, None, None, None));
    #[cfg(not(feature = "fleet-core"))]
    let history_protocol_version: Option<u16> = None;
    #[cfg(feature = "fleet-core")]
    let mut history_completion: Option<HistoryCompletionFuture> =
        history_completion.map(|receiver| {
            Box::pin(async move {
                let outcome = receiver
                    .await
                    .context("history completion observer dropped")??;
                Ok(match outcome {
                    HistoryBackendOutcome::SourceObservation(observation) => {
                        HistoryCompletion::SourceObservation(observation)
                    }
                    HistoryBackendOutcome::TargetReplyWritten => {
                        HistoryCompletion::TargetReplyWritten
                    }
                    HistoryBackendOutcome::TargetVerifiedSourceAcceptance => {
                        HistoryCompletion::TargetVerifiedSourceAcceptance
                    }
                })
            }) as HistoryCompletionFuture
        });
    #[cfg(not(feature = "fleet-core"))]
    let mut history_completion: Option<HistoryCompletionFuture> = None;
    let (tx, mut rx) = mpsc::channel::<Pending>(8);
    // A completed socket write is the ONLY success signal for an emission.
    #[cfg(feature = "fleet-core")]
    let mut setup_writer = JoinSet::new();
    #[cfg(feature = "fleet-core")]
    let mut history_writer = JoinSet::new();
    #[cfg(feature = "fleet-core")]
    if let Some(mut outbox) = setup_outbox.take() {
        let forward = tx.clone();
        setup_writer.spawn(async move {
            while let Some(item) = outbox.recv().await {
                let Ok(frame) = item.wire_frame() else { break };
                let (ack, wait) = tokio::sync::oneshot::channel();
                if forward.send(Pending(frame, Some(ack))).await.is_err() {
                    break;
                }
                if wait.await.is_err() {
                    break;
                }
                item.report_written();
            }
        });
    }
    #[cfg(feature = "fleet-core")]
    if let (Some(mut outbox), Some(peer)) = (history_outbox, history_peer) {
        let forward = tx.clone();
        history_writer.spawn(async move {
            while let Some(mut item) = outbox.recv().await {
                let payload = match item.prepare_frame().await {
                    Ok(payload) => payload,
                    Err(_) => break,
                };
                let Ok(value) = serde_json::from_slice::<Value>(&payload) else {
                    break;
                };
                let Some(stage) = value.get("stage").and_then(Value::as_str) else {
                    break;
                };
                let Some(id) = value.get("id").and_then(Value::as_str) else {
                    break;
                };
                let payload = match String::from_utf8(payload) {
                    Ok(payload) => payload,
                    Err(_) => break,
                };
                let frame = json!({
                    "type": "fleetHistory",
                    "request": {"stage": stage, "id": id, "peerDevice": peer, "payload": payload}
                });
                let (ack, wait) = tokio::sync::oneshot::channel();
                if forward.send(Pending(frame, Some(ack))).await.is_err() {
                    break;
                }
                if wait.await.is_err() {
                    break;
                }
                if item.report_written().is_err() {
                    break;
                }
            }
        });
    }
    let mut calls = JoinSet::new();
    let mut seen = HashSet::new();
    let mut welcomed = false;
    let mut setup_waiters: JoinSet<(uuid::Uuid, SetupCompletion)> = JoinSet::new();
    #[cfg(feature = "fleet-core")]
    let mut setup_leases: Vec<(uuid::Uuid, crate::fleet::setup_lease::SetupLease)> = Vec::new();
    #[cfg(feature = "fleet-core")]
    let mut setup_resumes: Vec<(uuid::Uuid, crate::fleet::resume_route::PendingResumeRoute)> =
        Vec::new();
    #[cfg(feature = "fleet-core")]
    let mcp = runtime.fleet_mcp()?;
    #[cfg(feature = "fleet-core")]
    let mut mcp_starts = mcp.as_ref().and_then(|m| m.take_starts());
    #[cfg(not(feature = "fleet-core"))]
    let mut mcp_starts: Option<tokio::sync::mpsc::UnboundedReceiver<()>> = None;
    #[cfg(feature = "fleet-core")]
    let mut mcp_tasks: HashMap<uuid::Uuid, uuid::Uuid> = HashMap::new();
    let mut transfer_tasks: JoinSet<TransferTask> = JoinSet::new();
    let mut deadline = Instant::now() + Duration::from_secs(if history_enabled { 45 } else { 15 });
    let outcome: Result<bool> = async {
    #[cfg(feature = "fleet-core")]
    let catalog=if retry_history || directory_only { Vec::new() } else { runtime.tools_for()? };
    #[cfg(not(feature = "fleet-core"))]
    let catalog=tools();
    let greeting=hello_with_tools_and_history(creds,flag,history_protocol_version,catalog);
    #[cfg(feature = "fleet-core")]
    let greeting=if setup.is_some_and(|p|p.data_routes_requested()){let mut v=greeting;v["fleetDataProtocol"]=json!(1);v}else{greeting};
    #[cfg(feature = "fleet-quic")]
    let greeting=if stock_candidate.is_some(){let mut v=greeting;v["fleetCandidateProtocol"]=json!(1);v}else{greeting};
    timeout(Duration::from_secs(5), ws.send(Message::Text(greeting.to_string().into()))).await??;
    loop {
        #[cfg(feature = "fleet-quic")]
        if let Some((id, ready)) = candidate_ready.take() {
            match ready {
                stock_candidate_session::CandidateReady::Relay(owner) => {
                    present_candidate_round(id, *owner, &tx, &mut setup_leases)?;
                }
                stock_candidate_session::CandidateReady::Preferred(candidate) => {
                    ensure!(direct_round == Some(id) && stock_fallback.is_none(), "unexpected preferred candidate round");
                    let config = setup.and_then(|p| p.candidate_exchange()).context("preferred candidate config missing")?;
                    stock_fallback = Some(stock_fallback_session::StockFallback::new(id, &config.peer, *candidate));
                }
                stock_candidate_session::CandidateReady::Direct(direct) => {
                    ensure!(direct_round == Some(id), "unexpected stock direct round");
                    let plan = setup.and_then(|p| p.transfer()).context("direct transfer plan missing")?;
                    let plan = crate::fleet::transport_driver::TransferPlanSnapshot::from_plan(plan, direct.role());
                    let runtime = Arc::clone(&runtime);
                    let stop = stop.clone();
                    transfer_tasks.spawn(async move {
                        let result = Box::pin(async move {
                            let (owner, link) = direct.connect().await.context("stock direct QUIC admission failed")?;
                            crate::fleet::transport_driver::run_direct_transfer(runtime, owner, link, plan, stop).await
                        }).await;
                        (id, result)
                    });
                }
            }
        }
        #[cfg(feature = "fleet-quic")]
        let control_deadline = candidate_deadline.or_else(|| {
            stock_fallback.as_ref().and_then(stock_fallback_session::StockFallback::deadline)
        });
        tokio::select! {
            _probe = async {
                #[cfg(feature = "fleet-quic")]
                { stock_fallback_session::StockFallback::next_probe(&mut stock_fallback).await }
                #[cfg(not(feature = "fleet-quic"))]
                { std::future::pending::<()>().await }
            } => {
                #[cfg(feature = "fleet-quic")]
                {
                    let fallback = stock_fallback.as_mut().context("preferred control missing")?;
                    let id = fallback.round();
                    match fallback.finish_probe(_probe.context("stock preferred QUIC probe failed")?)? {
                        stock_fallback_session::ProbeStep::Direct(owner) => {
                            let plan = setup.and_then(|p| p.transfer()).context("preferred direct transfer plan missing")?;
                            let plan = crate::fleet::transport_driver::TransferPlanSnapshot::from_plan(plan, owner.role());
                            let runtime = runtime.clone();
                            let stop = stop.clone();
                            eprintln!("fleet setup round {id}: preferred QUIC carrier selected locally");
                            transfer_tasks.spawn(async move {
                                let result = Box::pin(crate::fleet::transport_driver::run_preferred_direct_transfer(runtime, *owner, plan, stop)).await;
                                (id, result)
                            });
                        }
                        stock_fallback_session::ProbeStep::Write(frame) => {
                            tokio::select! {
                                biased;
                                _ = stop.changed() => return Ok(true),
                                result = fallback.write(&mut ws, Some(frame)) => result?,
                            }
                        }
                    }
                }
            },
            Some(_command)=next_local_activation(&mut local_commands), if welcomed=>{
                #[cfg(feature = "fleet-core")]
                {
                    let command = _command;
                    let id = command.round.id;
                    let activated = (|| -> Result<crate::fleet::local_rounds::LocalRoundActivation> {
                        #[cfg(feature = "fleet-quic")]
                        ensure!(stock_candidate.is_none(), "candidate exchange requires the configured static round");
                        #[cfg(any(windows, target_os = "linux"))]
                        if let Some(target) = directory_target.as_ref() {
                            target.expect_activation(id)?;
                            ensure!(command.round.directory.is_some() && command.round.role == crate::fleet::setup_config::RoleFile::Target, "directory target activation missing original owner");
                        }
                        let local = command.approval(&runtime)?;
                        match command.round.role {
                            crate::fleet::setup_config::RoleFile::Source => {
                                ensure!(mcp_starts.is_some() && mcp.as_ref().is_some_and(|m|setup.is_some_and(|p|Arc::ptr_eq(&m.rounds,&p.local_round_registry()))), "native source has no matching active MCP receiver");
                                #[cfg(any(windows,target_os="linux"))]
                                let directory_scope=command.round.directory.as_ref().and_then(|d|d.task_scope());
                                #[cfg(not(any(windows,target_os="linux")))]
                                let directory_scope=None;
                                mcp.as_ref().context("native MCP missing")?.check_native_source_admission(&command.round.proposal,directory_scope)?;
                                Ok(crate::fleet::local_rounds::LocalRoundActivation::SourceSelectable)
                            },
                            crate::fleet::setup_config::RoleFile::Target => {
                                let backend = setup_backend.as_ref().context("no current setup backend")?;
                                #[cfg(any(windows,target_os="linux"))]
                                let member=command.round.directory.as_ref().map(|b|b.member());
                                #[cfg(not(any(windows,target_os="linux")))]
                                let member=None;
                                let waiter = if let Some(member)=member{backend.start_directory(id,local,crate::fleet::protocol::Direction::TargetToSource,member)?}else{backend.arm_target(id,local)?};
                                setup_waiters.spawn(async move {
                                    let proof = waiter.await.ok().and_then(Result::ok);
                                    (id,SetupCompletion{prepared:proof.is_some(),proof})
                                });
                                Ok(crate::fleet::local_rounds::LocalRoundActivation::TargetArmed)
                            },
                        }
                    })();
                    // This acknowledgement only describes local activation, never
                    // an optimistic socket write, PreparedSetup or file lease.
                    let accepted = command.finish(&runtime, activated);
                    #[cfg(any(windows, target_os = "linux"))]
                    if let Some(target) = directory_target.as_mut() {
                        ensure!(accepted, "directory local target activation rejected");
                        target.armed(id, setup_backend.as_ref().context("no directory setup backend")?)?;
                    }
                    if accepted {
                        eprintln!("fleet setup round {id}: native approval activated locally");
                    }
                }
                #[cfg(not(feature = "fleet-core"))]
                { continue; }
            },
            Some(_start)=next_mcp_start(&mut mcp_starts)=>{
                #[cfg(feature = "fleet-core")]
                {
                    let start = _start;
                    if !mcp.as_ref().is_some_and(|service| service.start_allowed(start.round,start.task)) {
                        if let Some(service)=mcp.as_ref(){service.abandon(start.round);}
                        continue;
                    }
                    let approval = setup.and_then(|p| {
                        let rounds = p.local_round_registry();
                        let round = rounds.source(start.round).ok()?;
                        Some((rounds.local(&round).ok()?,round))
                    });
                    let Some((approval,round))=approval else {
                        if let Some(service)=mcp.as_ref(){service.abandon(start.round);}
                        continue;
                    };
                    let Some(backend)=setup_backend.as_ref() else {continue;};
                    #[cfg(any(windows,target_os="linux"))]
                    let member=round.directory.as_ref().map(|b|b.member());
                    #[cfg(not(any(windows,target_os="linux")))]
                    let member=None;
                    let waiter=if let Some(member)=member{backend.start_directory(start.round,approval,crate::fleet::protocol::Direction::SourceToTarget,member)?}else{backend.start_source(start.round,approval)?};
                    mcp_tasks.insert(start.round,start.task);
                    setup_waiters.spawn(async move {
                        let proof=waiter.await.ok().and_then(Result::ok);
                        (start.round,SetupCompletion{prepared:proof.is_some(),proof})
                    });
                    eprintln!("fleet setup round {}: started by local MCP",start.round);
                }
                #[cfg(not(feature = "fleet-core"))]
                { continue; }
            },
            result=transfer_tasks.join_next(), if !transfer_tasks.is_empty()=>{
                let (id,result)=result.context("transfer task missing")?.context("transfer task failed")?;
                #[cfg(feature = "fleet-quic")]
                if direct_round == Some(id) {
                    result?;
                    return Ok(true);
                }
                #[cfg(all(feature = "fleet-core", any(windows, target_os = "linux")))]
                if let Some(target) = directory_target.as_mut()
                    && target.drained(id, &result)?
                {
                    if let Some(directories) = target.finish_directory_mtime(|| {
                        ensure!(!*stop.borrow(), "directory target stopped before mtime completion");
                        Ok(())
                    })? {
                        observe(AgentEvent::DirectoryTargetMtimeObserved { directories });
                    }
                    observe(AgentEvent::DirectoryTargetDrained);
                }
                // Re-arm the idle window only once no transfer is running, so an
                // already-expired deadline cannot fire the moment a task drains.
                if transfer_tasks.is_empty(){deadline=Instant::now()+Duration::from_secs(45);}
                #[cfg(feature = "fleet-core")]
                match result {
                    Ok(crate::fleet::transport_driver::TransferOutcome::SourceObserved(observed))=>eprintln!("fleet setup round {id}: source observed peer completion bytes={}",observed.receipt().size),
                    Ok(crate::fleet::transport_driver::TransferOutcome::SourceStoppedRetained(observed))=>eprintln!("fleet setup round {id}: peer reported stopped bytes={}; cleanup retained",observed.bytes_received()),
                    #[cfg(any(windows, target_os = "linux"))]
                    Ok(crate::fleet::transport_driver::TransferOutcome::TargetSettled(receipt))=>eprintln!("fleet setup round {id}: target settled locally bytes={}",receipt.size),
                    #[cfg(any(windows, target_os = "linux"))]
                    Ok(crate::fleet::transport_driver::TransferOutcome::TargetStoppedRetained{bytes_received})=>eprintln!("fleet setup round {id}: target stopped locally bytes={bytes_received}; cleanup retained"),
                    Err(error)=>eprintln!("fleet setup round {id}: transfer failed locally; effects may exist: {error:#}"),
                }
                #[cfg(not(feature = "fleet-core"))]
                { let _=(id,result); }
            },
            result = async {
                history_completion
                    .as_mut()
                    .expect("history completion branch enabled")
                    .await
            }, if history_completion.is_some()=>{
                let result = result?;
                history_completion = None;
                #[cfg(feature = "fleet-core")]
                match result {
                    HistoryCompletion::SourceObservation(observation) => {
                        if let Some(store) = history_store.as_ref() {
                            observation.persist_remote_report(
                                store,
                                report_request_id.unwrap_or(observation.request_id()),
                            )?;
                        }
                        eprintln!("history round completed: SourceObservation({observation:?})");
                    }
                    HistoryCompletion::TargetReplyWritten => {
                        eprintln!("history round completed: TargetReplyWritten");
                    }
                    HistoryCompletion::TargetVerifiedSourceAcceptance => {
                        eprintln!("history round completed: target verified source-signed acceptance of this history result (not a DATA CommitAck)");
                    }
                }
                #[cfg(not(feature = "fleet-core"))]
                let _ = result;
                if retry_history { return Ok(true); }
            },
            result=setup_waiters.join_next(), if !setup_waiters.is_empty()=>{
                let (id, completed) = result.context("setup observer missing")?.context("setup observer failed")?;
                if completed.prepared { eprintln!("fleet setup round {id}: prepared locally"); }
                else { eprintln!("fleet setup round {id}: failed locally"); }
                ensure!(!directory_only || completed.prepared, "directory target setup failed locally");
                #[cfg(feature = "fleet-quic")]
                ensure!(stock_candidate.is_none() || completed.proof.is_some(), "candidate setup failed locally");
                #[cfg(feature = "fleet-core")]
                if completed.proof.is_none() {
                    mcp_tasks.remove(&id);
                    if let Some(service)=mcp.as_ref(){service.abandon(id);}
                }
                #[cfg(feature = "fleet-core")]
                if let (Some(provision), Some(proof)) = (setup, completed.proof)
                    && provision.lease_requested() {
                    ensure!(setup_leases.len() + setup_resumes.len() < 4, "setup lease capacity full");
                    if let Some(task)=mcp_tasks.get(&id).copied()
                        && !mcp.as_ref().is_some_and(|service|service.start_allowed(id,task)) {
                        mcp_tasks.remove(&id);
                        if let Some(service)=mcp.as_ref(){service.abandon(id);}
                        continue;
                    }
                    if provision.recovery(id).is_some() {
                        let pending=provision.prepare_resume_route(&runtime,id,proof)?;
                        tx.try_send(Pending(pending.request(),None)).map_err(|_|anyhow::anyhow!("resume DATA presentation queue unavailable"))?;
                        setup_resumes.push((id,pending));
                        eprintln!("fleet setup round {id}: resume proof presented locally");
                        continue;
                    }
                    match provision.authenticate_prepared(&runtime, id, proof) {
                        Ok(mut owner) => {
                            eprintln!("fleet setup round {id}: leased locally");
                            #[cfg(feature = "fleet-quic")]
                            if let Some(candidate) = stock_candidate.as_mut() {
                                let frame = tokio::select! {
                                    biased;
                                    _ = stop.changed() => return Ok(true),
                                    result = candidate.begin(id, owner) => result?,
                                };
                                let until = candidate_deadline.context("candidate deadline missing")?;
                                tokio::time::timeout_at(until, ws.send(Message::Text(frame.to_string().into())))
                                    .await.context("candidate write deadline expired")??;
                                candidate.report_written()?;
                                if let Some(ready) = candidate.finish_if_ready()? {
                                    candidate_ready = Some((id, ready));
                                    candidate_deadline = None;
                                }
                                continue;
                            }
                            if provision.data_routes_requested(){
                                let frame=owner.request_data_route(id)?;
                                tx.try_send(Pending(frame,None)).map_err(|_|anyhow::anyhow!("DATA presentation queue unavailable"))?;
                                eprintln!("fleet setup round {id}: DATA route requested");
                            }
                            setup_leases.push((id,owner));
                        },
                        Err(_) => {
                            eprintln!("fleet setup round {id}: lease rejected locally");
                            mcp_tasks.remove(&id);
                            if let Some(service)=mcp.as_ref(){service.abandon(id);}
                            bail!("local leased setup rejected");
                        }
                    }
                }
            },
            _=stop.changed()=>{
                #[cfg(feature = "fleet-core")]
                if let Some(backend) = history_backend.as_ref() { backend.shutdown().await?; }
                drop(rx); // Do not strand result senders while draining admitted calls.
                while let Some(result) = calls.join_next().await { result?; }
                // Never let a later connection inherit this one's pending rounds.
                #[cfg(feature = "fleet-core")]
                if let Some(backend)=setup_backend.take(){backend.shutdown().await?;}
                let _=timeout(Duration::from_secs(2),ws.close(None)).await;
                return Ok(true);
            },
            // The 45 s liveness window exists to recycle idle or dead sessions. It
            // must NOT abort an owned provisioned transfer: a congested relay can
            // delay pings behind DATA backpressure for minutes, and killing the
            // session mid-transfer (or right after settlement, before the local
            // completion line is written) turns a completed job into a spurious
            // failure. DATA itself stays bounded by its own link/lease budget.
            _=tokio::time::sleep_until(deadline),if transfer_tasks.is_empty()=>bail!("relay heartbeat/welcome timeout"),
            _=async {
                #[cfg(feature = "fleet-quic")]
                if let Some(until) = control_deadline {
                    tokio::time::sleep_until(until).await;
                    return;
                }
                std::future::pending::<()>().await;
            }=>bail!("candidate or fallback control deadline expired"),
            result=calls.join_next(),if !calls.is_empty()=>{result.context("call task missing")??;},
            Some(pending)=rx.recv(), if welcomed || !history_enabled=>{
                let Pending(value, ack)=pending;
                let text=value.to_string();
                let text=if text.len()>MAX_FRAME {json!({"type":"result","id":value["id"],"error":{"code":"OUTPUT_LIMIT","message":"Response exceeds 1 MiB; operation may have completed; request smaller pages"}}).to_string()}else{text};
                timeout(Duration::from_secs(5),ws.send(Message::Text(text.into()))).await??;
                if let Some(ack)=ack { let _=ack.send(()); }
            },
            message=ws.next()=>{
                #[cfg(feature = "fleet-core")]
                if retry_history && welcomed && (message.is_none() || message.as_ref().is_some_and(|m| m.as_ref().is_err_and(history_retry::read_lost))) {
                    return Err(history_retry::TransportLost.into());
                }
                let message=message.context("relay disconnected")??;
                let msg=match message {
                    Message::Text(t)=>{
                        if flag {
                            let value: Value = serde_json::from_str(&t).context("malformed setup relay frame")?;
                            if value["type"] == "welcome" {
                                ensure!(value["fleetSetupProtocol"] == 1, "relay did not negotiate setup control");
                                #[cfg(feature = "fleet-core")]
                                if setup.is_some_and(|p|p.data_routes_requested()){ensure!(value["fleetDataProtocol"]==1,"relay did not negotiate DATA routes");}
                                #[cfg(feature = "fleet-quic")]
                                if let Some(candidate) = stock_candidate.as_mut() {
                                    ensure!(value["fleetCandidateProtocol"] == 1, "relay did not negotiate candidate forwarding");
                                    ensure!(!welcomed, "duplicate candidate welcome");
                                    candidate_deadline = Some(candidate.arm(&runtime.policy.network)?);
                                }
                            } else {
                                ensure!(welcomed || value["type"] == "error", "setup frame before welcome");
                                #[cfg(feature = "fleet-quic")]
                                if value["type"] == "fleetSetup" && matches!(value["stage"].as_str(), Some("retirement" | "acceptance")) {
                                    let fallback = stock_fallback.as_mut().context("unexpected stock fallback message")?;
                                    let frame = fallback.receive(&t)?;
                                    tokio::select! {
                                        biased;
                                        _ = stop.changed() => return Ok(true),
                                        result = fallback.write(&mut ws, frame) => result?,
                                    }
                                    continue;
                                }
                                #[cfg(feature = "fleet-quic")]
                                if value["type"] == "fleetSetup" && value["stage"] == "candidate" {
                                    let candidate = stock_candidate.as_mut().context("unexpected candidate message")?;
                                    candidate.receive(&t)?;
                                    if let Some(ready) = candidate.finish_if_ready()? {
                                        candidate_ready = Some((candidate.round(), ready));
                                        candidate_deadline = None;
                                    }
                                    continue;
                                }
                            }
                        }
                        #[cfg(feature = "fleet-core")]
                        if let Some(expected_version) = history_protocol_version {
                            let value: Value = serde_json::from_str(&t).context("malformed history relay frame")?;
                            if value["type"] == "welcome" {
                                ensure!(value["fleetHistoryProtocol"] == expected_version, "relay did not negotiate requested history protocol version");
                            }
                        }
                        #[cfg(feature = "fleet-core")]
                        if let Some(backend) = history_backend.as_ref()
                            && serde_json::from_str::<Value>(&t)?["type"] == "fleetHistory" {
                            ensure!(welcomed, "history frame before negotiated welcome");
                            let value: Value = serde_json::from_str(&t)?;
                            let sender = value["fromDevice"].as_str().context("history relay sender missing")?;
                            let payload = value["payload"].as_str().context("history relay payload missing")?;
                            backend.receive(backend.scope(), sender, payload.as_bytes())?;
                            continue;
                        }
                        #[cfg(feature = "fleet-core")]
                        if serde_json::from_str::<Value>(&t)?["type"]=="fleetRoute" {
                            #[cfg(feature = "fleet-quic")]
                            if let Some(fallback) = stock_fallback.as_mut() {
                                let id = fallback.round();
                                let owner = fallback.ticket(t.as_bytes())?;
                                let plan = setup.and_then(|p| p.transfer()).context("fallback transfer plan missing")?;
                                let plan = crate::fleet::transport_driver::TransferPlanSnapshot::from_plan(plan, owner.role());
                                let runtime = runtime.clone();
                                let token = creds.device_token.clone();
                                let stop = stop.clone();
                                eprintln!("fleet setup round {id}: preferred relay ticket verified locally");
                                transfer_tasks.spawn(async move {
                                    let result = Box::pin(crate::fleet::transport_driver::run_stock_fallback_transfer(runtime, owner, token, plan, stop)).await;
                                    (id, result)
                                });
                                continue;
                            }
                            #[derive(serde::Deserialize)]
                            #[serde(rename_all="camelCase",deny_unknown_fields)]
                            struct Ticket {#[serde(rename="type")]kind:String,id:uuid::Uuid,grant_digest:[u8;32],ticket:String,resume:Option<crate::fleet::resume_route::ResumeRouteProofs>}
                            ensure!(welcomed && setup.is_some_and(|p|p.data_routes_requested()) && t.len()<=2048,"unexpected DATA route response");
                            let ticket:Ticket=serde_json::from_str(&t)?;
                            let secret=zeroize::Zeroizing::new(ticket.ticket);
                            ensure!(ticket.kind=="fleetRoute","unexpected DATA response");
                            if let Some(proofs)=ticket.resume {
                                let provision=setup.context("resume route without local setup")?;
                                let idx=setup_resumes.iter().position(|(id,_)|*id==ticket.id).context("unexpected resume DATA round")?;
                                let (_,pending)=setup_resumes.remove(idx);
                                let owner=provision.authenticate_resumed_route(&runtime,pending,ticket.grant_digest,proofs,secret)?;
                                let recovery=provision.recovery(ticket.id).context("local resume selection vanished")?.clone();
                                let plan=provision.transfer().context("local resume transfer plan vanished")?;
                                let snapshot=crate::fleet::transport_driver::TransferPlanSnapshot::from_plan(plan,owner.role());
                                if let Some(task)=mcp_tasks.remove(&ticket.id){
                                    let service=mcp.as_ref().context("MCP recovery service vanished")?;
                                    let delivered=service.deliver(ticket.id,crate::fleet::mcp_transfer::SourceHandoff{
                                        owner:crate::fleet::mcp_transfer::SourceOwner::Recovery(Box::new(owner)),
                                        token:creds.device_token.clone(),plan:snapshot,stop:stop.clone()
                                    });
                                    if delivered {
                                        let observer=Arc::clone(service);
                                        transfer_tasks.spawn(async move {
                                            let result=observer.wait_current_outcome(task).await;
                                            (ticket.id,result)
                                        });
                                    } else {service.abandon(ticket.id);}
                                    eprintln!("fleet setup round {}: handed to local MCP recovery task {task}: {delivered}",ticket.id);
                                    continue;
                                }
                                ensure!(!(plan.mcp() && owner.role()==crate::fleet::protocol::Direction::SourceToTarget),"MCP recovery task missing");
                                let rt=runtime.clone();let token=creds.device_token.clone();let stop=stop.clone();
                                transfer_tasks.spawn(async move {
                                    let result=crate::fleet::transport_driver::run_resumed_transfer(rt,owner,token,snapshot,recovery,Duration::from_secs(300),stop).await;
                                    (ticket.id,result)
                                });
                                eprintln!("fleet setup round {}: authenticated resume transfer started",ticket.id);
                                continue;
                            }
                            ensure!(!setup_resumes.iter().any(|(id,_)|*id==ticket.id),"fresh DATA ticket cannot replace resume proofs");
                            let (_,owner)=setup_leases.iter_mut().find(|(id,_)|*id==ticket.id).context("unknown DATA round")?;
                            owner.accept_data_route(ticket.id,ticket.grant_digest,secret)?;
                            eprintln!("fleet setup round {}: DATA ticket held locally",ticket.id);
                            if let Some(task)=mcp_tasks.remove(&ticket.id){
                                let plan=setup.and_then(|p|p.transfer()).context("MCP transfer plan vanished")?;
                                let snapshot=crate::fleet::transport_driver::TransferPlanSnapshot::from_plan(plan,owner.role());
                                let idx=setup_leases.iter().position(|(id,_)|*id==ticket.id).context("DATA round vanished")?;
                                let (_,owner)=setup_leases.remove(idx);
                                let service=mcp.as_ref().context("MCP transfer service vanished")?;
                                let delivered=service.deliver(ticket.id,crate::fleet::mcp_transfer::SourceHandoff{owner:crate::fleet::mcp_transfer::SourceOwner::Fresh(Box::new(owner)),token:creds.device_token.clone(),plan:snapshot,stop:stop.clone()});
                                eprintln!("fleet setup round {}: handed to local MCP task {task}: {delivered}",ticket.id);
                                if delivered {
                                    let observer=Arc::clone(service);
                                    transfer_tasks.spawn(async move {
                                        let result=observer.wait_current_outcome(task).await;
                                        (ticket.id,result)
                                    });
                                } else {service.abandon(ticket.id);}
                                continue;
                            }
                            if let Some(plan)=setup.and_then(|p|p.transfer()){
                                ensure!(!(plan.mcp() && owner.role()==crate::fleet::protocol::Direction::SourceToTarget),"MCP source task missing");
                                let role=owner.role();
                                let snapshot=crate::fleet::transport_driver::TransferPlanSnapshot::from_plan(plan,role);
                                #[cfg(any(windows, target_os = "linux"))]
                                let snapshot=snapshot.with_directory_scope(directory_target.as_ref().and_then(|target| target.stock_scope()));
                                let idx=setup_leases.iter().position(|(id,_)|*id==ticket.id).context("DATA round vanished")?;
                                let (_,owner)=setup_leases.remove(idx);
                                let rt=runtime.clone();let token=creds.device_token.clone();let stop=stop.clone();
                                transfer_tasks.spawn(async move {
                                    let result=crate::fleet::transport_driver::run_leased_transfer(rt,owner,token,snapshot,Duration::from_secs(300),stop).await;
                                    (ticket.id,result)
                                });
                                eprintln!("fleet setup round {}: transfer started",ticket.id);
                            }
                            continue;
                        }
                        #[cfg(all(feature = "fleet-core", any(windows, target_os = "linux")))]
                        if let Some(target) = directory_target.as_mut()
                            && serde_json::from_str::<Value>(&t)?["type"] == "fleetSetup"
                            && target.offer_if_present(&runtime, setup.context("no directory target provision")?, &t)?
                        { continue; }
                        #[cfg(feature = "fleet-core")]
                        if let Some(backend)=setup_backend.as_ref()
                            && backend.receive_if_setup(&t)? {continue;}
                        serde_json::from_str::<RelayMessage>(&t).context("malformed relay frame")?
                    },
                    Message::Ping(data)=>{timeout(Duration::from_secs(5),ws.send(Message::Pong(data))).await??;continue;},
                    Message::Pong(_)=>continue,
                    Message::Close(c)=>{
                        if c.is_some_and(|c| matches!(u16::from(c.code), 4401 | 4403)) {
                            return Ok(false);
                        }
                        bail!("relay closed connection");
                    },
                    _=>bail!("unexpected non-text relay frame"),
                };
                match msg {
                    RelayMessage::Welcome {protocol}=>{
                        ensure!(!welcomed && protocol==VERSION,"invalid relay protocol/welcome");
                        welcomed=true;observe(AgentEvent::Connected);deadline=Instant::now()+Duration::from_secs(45);
                        #[cfg(feature = "fleet-core")]
                        if let Some(backend)=setup_backend.as_ref(){
                            for (id,role,approval) in setup_rounds.drain(..){
                                #[cfg(feature = "fleet-core")]
                                if mcp.is_some() && role == crate::fleet::setup_config::RoleFile::Source {
                                    // The same provision registry supplies this decision
                                    // when a live MCP task consumes its start command.
                                    continue;
                                }
                                let waiter = match role {
                                    crate::fleet::setup_config::RoleFile::Source=>backend.start_source(id,approval)?,
                                    crate::fleet::setup_config::RoleFile::Target=>backend.arm_target(id,approval)?,
                                };
                                setup_waiters.spawn(async move {
                                    let proof = waiter.await.ok().and_then(Result::ok);
                                    (id, SetupCompletion { prepared: proof.is_some(), proof })
                                });
                                eprintln!("fleet setup round {id}: armed locally");
                            }
                        }
                    },
                    RelayMessage::Ping {ts}=>{
                        ensure!(welcomed,"ping before welcome");deadline=Instant::now()+Duration::from_secs(45);
                        timeout(Duration::from_secs(5),ws.send(Message::Text(json!({"type":"pong","ts":ts}).to_string().into()))).await??;
                    },
                    RelayMessage::Error {code,message,fatal}=>{eprintln!("relay error {code}: {message}");if fatal{return Ok(false);}},
                    RelayMessage::Call {id,tool,args,timeout_ms}=>{
                        ensure!(!retry_history, "history retry session does not accept tool calls");
                        ensure!(!directory_only, "directory target session does not accept tool calls");
                        ensure!(welcomed,"call before welcome");ensure!(id.len()<=128 && !id.is_empty(),"invalid call id");
                        ensure!(seen.len()<10000 && seen.insert(id.clone()),"duplicate call id or connection call limit reached");
                        if calls.len()>=4 || timeout_ms.is_some_and(|t|t==0 || t>120_000) {
                            let result=json!({"type":"result","id":id,"error":{"code":"BUSY_OR_INVALID_DEADLINE","message":"At most 4 in-flight calls; timeoutMs must be 1..120000"}});
                            timeout(Duration::from_secs(5),ws.send(Message::Text(result.to_string().into()))).await??;continue;
                        }
                        let runtime=runtime.clone();let tx=tx.clone();
                        calls.spawn(async move {
                            let result=timeout(Duration::from_millis(timeout_ms.unwrap_or(120_000)),runtime.call(&tool,args)).await;
                            let value=match result {Ok(result)=>json!({"type":"result","id":id,"result":result}),Err(_)=>json!({"type":"result","id":id,"error":{"code":"CALL_TIMEOUT","message":"Observation deadline exceeded; admitted operations may still have effects; inspect state before retrying"}})};
                            let _=tx.send(Pending(value,None)).await;
                        });
                    },
                }
            }
        }
    }
    }.await;
    #[cfg(feature = "fleet-quic")]
    {
        drop(stock_candidate);
        drop(stock_fallback);
    }
    #[cfg(feature = "fleet-core")]
    if let Some(scope) = local_round_session.as_mut() {
        scope.close();
    }
    #[cfg(feature = "fleet-core")]
    let mcp_drain_result = {
        // Drop automatic pumps and MCP observers first. Then drain the actual
        // task-registry workers; aborting an observer does not stop its worker.
        transfer_tasks.shutdown().await;
        let drained = if let Some(service) = mcp.as_ref() {
            service.stop_session().await
        } else {
            Ok(())
        };
        let released = setup_leases.len() + setup_resumes.len();
        setup_resumes.clear(); // drop actual pending resume ephemerals before backend retirement
        setup_leases.clear(); // revoke/drop live crypto BEFORE retiring this scope
        if released > 0 {
            eprintln!("fleet setup leases released locally: {released}");
        }
        drained
    };
    // Pending rounds belong to THIS connection: drain them before a reconnect
    // can advertise the capability again. Already handed-off proofs stand.
    #[cfg(feature = "fleet-core")]
    if let Some(backend) = setup_backend.take() {
        let _ = backend.shutdown().await;
    }
    #[cfg(feature = "fleet-core")]
    setup_writer.shutdown().await;
    #[cfg(feature = "fleet-core")]
    history_writer.shutdown().await;
    #[cfg(feature = "fleet-core")]
    if let Some(backend) = history_backend.take() {
        backend.shutdown().await?;
    }
    setup_waiters.shutdown().await;
    #[cfg(feature = "fleet-core")]
    mcp_drain_result.context("local MCP session drain failed")?;
    outcome
}
pub async fn run(runtime: Arc<Runtime>, creds: &Credentials, once: bool) -> Result<()> {
    let (_keepalive, stop) = tokio::sync::watch::channel(false);
    run_observed_until(runtime, creds, once, &|_| {}, stop).await
}
/// Configured agent path: same relay session plus the local setup backend.
/// The provision is loaded BEFORE this call and never derived from the wire.
#[cfg(feature = "fleet-core")]
pub async fn run_with_setup(
    runtime: Arc<Runtime>,
    creds: &Credentials,
    provision: &crate::fleet::setup_config::SetupProvision,
    once: bool,
) -> Result<()> {
    let (_keepalive, stop) = tokio::sync::watch::channel(false);
    run_inner(
        runtime,
        creds,
        Some(provision),
        #[cfg(feature = "fleet-core")]
        None,
        once,
        &|_| {},
        stop,
    )
    .await
}
/// Configured agent path with an explicit HistorySession. The backend and
/// approval are created by the caller before the relay connection opens.
#[cfg(feature = "fleet-core")]
pub async fn run_with_setup_and_history(
    runtime: Arc<Runtime>,
    creds: &Credentials,
    provision: &crate::fleet::setup_config::SetupProvision,
    history: HistorySession,
    once: bool,
) -> Result<()> {
    let (_keepalive, stop) = tokio::sync::watch::channel(false);
    run_inner(
        runtime,
        creds,
        Some(provision),
        Some(history),
        once,
        &|_| {},
        stop,
    )
    .await
}
/// Explicit CLI path with a one-shot HistorySession and no setup worker.
#[cfg(feature = "fleet-core")]
pub async fn run_with_history(
    runtime: Arc<Runtime>,
    creds: &Credentials,
    history: HistorySession,
    once: bool,
) -> Result<()> {
    let (_keepalive, stop) = tokio::sync::watch::channel(false);
    run_inner(runtime, creds, None, Some(history), once, &|_| {}, stop).await
}
pub async fn run_observed_until(
    runtime: Arc<Runtime>,
    creds: &Credentials,
    once: bool,
    observe: &(dyn Fn(AgentEvent) + Send + Sync),
    stop: tokio::sync::watch::Receiver<bool>,
) -> Result<()> {
    run_inner(
        runtime,
        creds,
        None,
        #[cfg(feature = "fleet-core")]
        None,
        once,
        observe,
        stop,
    )
    .await
}
/// Consume one locally confirmed target on one outbound setup/DATA connection.
/// No static rounds, remote tools, or automatic reconnect on this path.
#[cfg(all(feature = "fleet-core", any(windows, target_os = "linux")))]
pub async fn run_with_directory_target_until(
    runtime: Arc<Runtime>,
    creds: &Credentials,
    provision: &crate::fleet::setup_config::SetupProvision,
    mut target: crate::fleet::directory_catalog::ConfirmedDirectoryTarget,
    observe: &(dyn Fn(AgentEvent) + Send + Sync),
    stop: tokio::sync::watch::Receiver<bool>,
) -> Result<()> {
    target.validate_session(&runtime, provision, &creds.device_id)?;
    ensure!(
        runtime.fleet_mcp()?.is_none(),
        "directory target cannot reuse a source MCP attachment"
    );
    if *stop.borrow() {
        return Ok(());
    }
    provision.validate_route_origin(&creds.relay_url)?;
    target.bind_stock_partition(&runtime, provision)?;
    let created = target.prepare_directories(&crate::fleet::sync_exec::CancelToken::new())?;
    if created > 0 {
        observe(AgentEvent::DirectoryTargetPrepared { created });
    }
    if target.all_members_selected() {
        if let Some(directories) = target.finish_directory_mtime(|| {
            ensure!(
                !*stop.borrow(),
                "directory target stopped before mtime completion"
            );
            Ok(())
        })? {
            observe(AgentEvent::DirectoryTargetMtimeObserved { directories });
        }
        observe(AgentEvent::DirectoryTargetDrained);
        return Ok(());
    }
    observe(AgentEvent::Connecting);
    ensure!(
        session(
            runtime,
            creds,
            Some(provision),
            None,
            SessionMode::DirectoryTarget(Box::new(target)),
            observe,
            stop
        )
        .await?,
        "directory relay rejected the connection"
    );
    Ok(())
}

/// Same observed/stop session WITH the local setup backend. The provision is
/// loaded by the caller before this call and never derived from the wire; this is
/// the entry the GUI controller uses so it can be a fleet peer too.
#[cfg(feature = "fleet-core")]
pub async fn run_with_setup_observed_until(
    runtime: Arc<Runtime>,
    creds: &Credentials,
    provision: &crate::fleet::setup_config::SetupProvision,
    once: bool,
    observe: &(dyn Fn(AgentEvent) + Send + Sync),
    stop: tokio::sync::watch::Receiver<bool>,
) -> Result<()> {
    run_inner(runtime, creds, Some(provision), None, once, observe, stop).await
}
#[cfg(feature = "fleet-core")]
pub async fn run_with_history_observed_until(
    runtime: Arc<Runtime>,
    creds: &Credentials,
    history: HistorySession,
    observe: &(dyn Fn(AgentEvent) + Send + Sync),
    stop: tokio::sync::watch::Receiver<bool>,
) -> Result<()> {
    run_inner(runtime, creds, None, Some(history), true, observe, stop).await
}
#[cfg(feature = "fleet-core")]
pub async fn run_with_setup_and_history_observed_until(
    runtime: Arc<Runtime>,
    creds: &Credentials,
    provision: &crate::fleet::setup_config::SetupProvision,
    history: HistorySession,
    observe: &(dyn Fn(AgentEvent) + Send + Sync),
    stop: tokio::sync::watch::Receiver<bool>,
) -> Result<()> {
    run_inner(
        runtime,
        creds,
        Some(provision),
        Some(history),
        true,
        observe,
        stop,
    )
    .await
}
async fn run_inner(
    runtime: Arc<Runtime>,
    creds: &Credentials,
    setup: SetupArg<'_>,
    #[cfg(feature = "fleet-core")] mut history: Option<HistorySession>,
    once: bool,
    observe: &(dyn Fn(AgentEvent) + Send + Sync),
    mut stop: tokio::sync::watch::Receiver<bool>,
) -> Result<()> {
    // A history-only agent consumes its approved backend on the first attempt.
    // End that agent when the attempt fails instead of reconnecting without it.
    #[cfg(feature = "fleet-core")]
    let once = once || (history.is_some() && setup.is_none());
    #[cfg(feature = "fleet-quic")]
    let once = once || setup.is_some_and(|p| p.candidate_exchange().is_some());
    let mut backoff = 1;
    loop {
        let started = Instant::now();
        if *stop.borrow() {
            return Ok(());
        }
        observe(AgentEvent::Connecting);
        match session(
            runtime.clone(),
            creds,
            setup,
            #[cfg(feature = "fleet-core")]
            history.take(),
            SessionMode::Ordinary,
            observe,
            stop.clone(),
        )
        .await
        {
            Ok(false) => bail!(
                "relay rejected/revoked credentials or sent fatal error; no automatic re-pairing; use a new --home and explicitly pair"
            ),
            Ok(true) => return Ok(()),
            Err(e) if once => return Err(e),
            Err(e) => {
                observe(AgentEvent::Reconnecting {
                    delay_seconds: backoff,
                });
                eprintln!("relay connection lost: {e}; reconnecting in {backoff}s");
            }
        }
        // Do not leave a shell mutation running and then advertise a fresh connection/session.
        runtime.processes.shutdown().await;
        if started.elapsed() > Duration::from_secs(60) {
            backoff = 1;
        }
        tokio::select! {
            _ = tokio::time::sleep(Duration::from_secs(backoff)) => {},
            _ = stop.changed() => return Ok(()),
        }
        backoff = (backoff * 2).min(30);
    }
}
