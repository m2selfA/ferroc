//! Native Rust relay: bounded WS routing, SQLite, device pairing and remote MCP.
//! Browser/OAuth handlers live in relay_auth; no upstream Node code is imported.
use crate::{
    protocol::{MAX_FRAME, ToolDefinition, ToolResult},
    store::{Store, now},
};
use anyhow::{Context, Result, ensure};
use axum::{
    Json, Router,
    extract::{
        DefaultBodyLimit, State,
        ws::{Message, WebSocket, WebSocketUpgrade},
    },
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use futures_util::SinkExt;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
#[cfg(all(test, feature = "fleet-core"))]
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::{
    collections::{HashMap, HashSet},
    path::Path,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{
    sync::{mpsc, oneshot},
    time::{Instant, timeout},
};
use uuid::Uuid;

pub(crate) fn random() -> String {
    format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple())
}
pub(crate) fn hash(s: &str) -> String {
    format!("{:x}", Sha256::digest(s.as_bytes()))
}
pub(crate) fn escaped(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}
pub(crate) fn value_str<'a>(v: &'a Value, k: &str) -> WebResult<&'a str> {
    v[k].as_str()
        .ok_or_else(|| ApiError::bad("invalid_request"))
}
pub(crate) fn require(ok: bool, code: &'static str) -> WebResult<()> {
    if ok { Ok(()) } else { Err(ApiError::bad(code)) }
}
#[derive(Debug)]
pub(crate) struct ApiError(pub StatusCode, pub &'static str);
impl ApiError {
    pub(crate) fn bad(s: &'static str) -> Self {
        Self(StatusCode::BAD_REQUEST, s)
    }
}
impl From<anyhow::Error> for ApiError {
    fn from(_: anyhow::Error) -> Self {
        Self(StatusCode::INTERNAL_SERVER_ERROR, "internal_error")
    }
}
impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.0, Json(json!({"error":self.1}))).into_response()
    }
}
pub(crate) type WebResult<T> = std::result::Result<T, ApiError>;
#[derive(Clone)]
struct Connected {
    generation: String,
    tools: Vec<ToolDefinition>,
    tx: mpsc::Sender<Outbound>,
    #[cfg(feature = "fleet-core")]
    token_hash: String,
    #[cfg(feature = "fleet-core")]
    setup_scope: Option<Uuid>,
    #[cfg(feature = "fleet-core")]
    route_scope: Option<Uuid>,
    #[cfg(feature = "fleet-quic")]
    candidate_enabled: bool,
    #[cfg(feature = "fleet-core")]
    history_enabled: bool,
    #[cfg(feature = "fleet-core")]
    history_version: Option<u16>,
}
enum Outbound {
    #[cfg(feature = "fleet-core")]
    Setup(crate::fleet::setup_broker::Delivery),
    #[cfg(feature = "fleet-core")]
    Data(crate::fleet::route_control::RouteDelivery),
    #[cfg(feature = "fleet-core")]
    History(Value),
    Frame(Value),
    Close,
    #[cfg(all(test, feature = "fleet-core"))]
    DropConnection,
}
struct Pending {
    device: String,
    generation: String,
    tx: oneshot::Sender<ToolResult>,
}
struct PendingLease<'a> {
    table: &'a Mutex<HashMap<String, Pending>>,
    id: String,
}
impl Drop for PendingLease<'_> {
    fn drop(&mut self) {
        self.table.lock().expect("pending lock").remove(&self.id);
    }
}
#[cfg(feature = "fleet-core")]
#[path = "fleet/history_relay.rs"]
mod history_control;
#[cfg(feature = "fleet-core")]
#[derive(Clone, Copy)]
struct HistoryRouter;
#[cfg(feature = "fleet-core")]
#[path = "fleet/route_relay.rs"]
mod route_control;
#[cfg(feature = "fleet-core")]
#[path = "fleet/setup_relay.rs"]
mod setup_control;

pub struct Relay {
    pub(crate) store: Store,
    pub(crate) origin: String,
    pub(crate) password_hash: String,
    pub(crate) login_gate: tokio::sync::Mutex<(u32, i64)>,
    devices: Mutex<HashMap<String, Connected>>,
    pending: Mutex<HashMap<String, Pending>>,
    #[cfg(all(test, feature = "fleet-core"))]
    drop_history_results: AtomicBool,
    #[cfg(all(test, feature = "fleet-core"))]
    history_result_delay_ms: AtomicU64,
    #[cfg(all(test, feature = "fleet-core"))]
    history_result_ready: Arc<tokio::sync::Notify>,
    #[cfg(all(test, feature = "fleet-core"))]
    hold_next_history_result: AtomicBool,
    #[cfg(all(test, feature = "fleet-core"))]
    history_result_release: Arc<tokio::sync::Notify>,
    #[cfg(all(test, feature = "fleet-core"))]
    drop_next_history_result_socket: AtomicBool,
    #[cfg(all(test, feature = "fleet-core"))]
    hold_dropped_history_result: AtomicBool,
}
impl Relay {
    pub fn new(db: &Path, public_url: &str, password: &str) -> Result<Arc<Self>> {
        let url = crate::transport::relay_url(public_url)?;
        ensure!(
            url.path() == "/" || url.path().is_empty(),
            "native relay public URL must be an origin, without a path prefix"
        );
        ensure!(
            password.len() >= 16 && password.len() <= 1024,
            "admin password must be 16..1024 bytes"
        );
        use scrypt::{
            Scrypt,
            password_hash::{PasswordHasher, SaltString, rand_core::OsRng},
        };
        let salt = SaltString::generate(&mut OsRng);
        let password_hash = Scrypt
            .hash_password(password.as_bytes(), &salt)
            .map_err(|_| anyhow::anyhow!("password hashing failed"))?
            .to_string();
        Ok(Arc::new(Self {
            store: Store::open(db)?,
            origin: url.to_string().trim_end_matches('/').to_owned(),
            password_hash,
            login_gate: tokio::sync::Mutex::new((0, 0)),
            devices: Mutex::new(HashMap::new()),
            pending: Mutex::new(HashMap::new()),
            #[cfg(all(test, feature = "fleet-core"))]
            drop_history_results: AtomicBool::new(false),
            #[cfg(all(test, feature = "fleet-core"))]
            history_result_delay_ms: AtomicU64::new(0),
            #[cfg(all(test, feature = "fleet-core"))]
            history_result_ready: Arc::new(tokio::sync::Notify::new()),
            #[cfg(all(test, feature = "fleet-core"))]
            hold_next_history_result: AtomicBool::new(false),
            #[cfg(all(test, feature = "fleet-core"))]
            history_result_release: Arc::new(tokio::sync::Notify::new()),
            #[cfg(all(test, feature = "fleet-core"))]
            drop_next_history_result_socket: AtomicBool::new(false),
            #[cfg(all(test, feature = "fleet-core"))]
            hold_dropped_history_result: AtomicBool::new(false),
        }))
    }
    #[cfg(all(test, feature = "fleet-core"))]
    pub(crate) fn set_drop_history_results_for_test(&self, enabled: bool) {
        self.drop_history_results.store(enabled, Ordering::SeqCst);
    }

    #[cfg(all(test, feature = "fleet-core"))]
    pub(crate) fn drop_history_results_for_test(&self) -> bool {
        self.drop_history_results.load(Ordering::SeqCst)
    }

    #[cfg(all(test, feature = "fleet-core"))]
    pub(crate) fn set_history_result_delay_for_test(&self, millis: u64) {
        self.history_result_delay_ms.store(millis, Ordering::SeqCst);
    }

    #[cfg(all(test, feature = "fleet-core"))]
    pub(crate) fn history_result_delay_for_test(&self) -> u64 {
        self.history_result_delay_ms.load(Ordering::SeqCst)
    }

    #[cfg(all(test, feature = "fleet-core"))]
    pub(crate) fn hold_next_history_result_for_test(&self) -> Arc<tokio::sync::Notify> {
        self.hold_next_history_result.store(true, Ordering::SeqCst);
        self.history_result_release.clone()
    }

    #[cfg(all(test, feature = "fleet-core"))]
    pub(crate) fn history_result_ready_for_test(&self) -> Arc<tokio::sync::Notify> {
        self.history_result_ready.clone()
    }

    #[cfg(all(test, feature = "fleet-core"))]
    pub(crate) fn notify_history_result_ready_for_test(&self) {
        self.history_result_ready.notify_one();
    }

    pub fn router(self: Arc<Self>) -> Router {
        self.router_extra(Router::new())
    }
    /// Explicit setup-only control on existing /ws. No DATA/renew routes.
    #[cfg(feature = "fleet-core")]
    pub fn router_with_setup(self: Arc<Self>) -> Router {
        self.router().layer(axum::Extension(Arc::new(
            crate::fleet::setup_broker::SetupBroker::default(),
        )))
    }
    /// Explicit history-query forwarding on this same relay/listener/store.
    /// No setup or DATA capability is advertised by this route alone.
    #[cfg(feature = "fleet-core")]
    pub fn router_with_history(self: Arc<Self>) -> Router {
        self.router_extra(Router::new())
            .layer(axum::Extension(HistoryRouter))
    }
    /// Explicit default-off candidate route on this SAME relay/listener/store.
    #[cfg(feature = "fleet-core")]
    pub fn router_with_fleet(
        self: Arc<Self>,
        fleet: Arc<crate::fleet::relay_channel::FleetRelay>,
    ) -> Router {
        self.router_extra(crate::fleet::relay_channel::routes(fleet))
            .layer(axum::Extension(HistoryRouter))
            .layer(axum::Extension(Arc::new(
                crate::fleet::setup_broker::SetupBroker::default(),
            )))
    }
    /// Separate explicit local grant-bound route authority; setup alone never
    /// creates DATA tickets. No new listener/process/store or MCP tool.
    #[cfg(feature = "fleet-core")]
    pub fn router_with_approved_routes(
        self: Arc<Self>,
        local: crate::fleet::route_control::ApprovedDataRoutes,
    ) -> Router {
        self.router_with_local_route_approvals(local).0
    }
    /// Explicit native LOCAL route-approval control on the same listener/store.
    /// The returned weak scope handle is never exposed over HTTP/MCP or /ws.
    /// Approval does not sign a grant or establish either peer's file authority.
    #[cfg(feature = "fleet-core")]
    pub fn router_with_local_route_approvals(
        self: Arc<Self>,
        local: crate::fleet::route_control::ApprovedDataRoutes,
    ) -> (Router, crate::fleet::route_control::LocalRouteApprovals) {
        let broker = Arc::new(crate::fleet::setup_broker::SetupBroker::default());
        let fleet = Arc::new(crate::fleet::relay_channel::FleetRelay::new());
        let control = Arc::new(crate::fleet::route_control::RouteControl::new(
            broker.scope(),
            fleet.clone(),
            local,
        ));
        let approvals = control.local_approvals();
        let router = self
            .router_extra(crate::fleet::relay_channel::routes(fleet))
            .layer(axum::Extension(HistoryRouter))
            .layer(axum::Extension(broker))
            .layer(axum::Extension(control));
        (router, approvals)
    }
    fn router_extra(self: Arc<Self>, extra: Router<Arc<Self>>) -> Router {
        let router = Router::new()
            .route("/health", get(health))
            .route(
                "/favicon.ico",
                get(|| async { ([("content-type", "image/x-icon")], crate::icons::ICO) }),
            )
            .route(
                "/icon.png",
                get(|| async { ([("content-type", "image/png")], crate::icons::PNG_32) }),
            )
            .route("/ws", get(upgrade))
            .route("/device/start", post(pair_start))
            .route("/device/poll", post(pair_poll))
            .route("/mcp", post(mcp))
            .merge(extra);
        let secure = self.origin.starts_with("https:");
        let metadata_url = format!("{}/.well-known/oauth-protected-resource/mcp", self.origin);
        crate::relay_auth::routes(router)
            .layer(DefaultBodyLimit::max(MAX_FRAME))
            .with_state(self)
            .layer(axum::middleware::from_fn(
                move |req: axum::extract::Request, next: axum::middleware::Next| {
                    let metadata_url = metadata_url.clone();
                    async move {
                        let is_mcp = req.uri().path() == "/mcp";
                        let mut res = next.run(req).await;
                        if secure {
                            res.headers_mut().insert(
                                "strict-transport-security",
                                "max-age=31536000".parse().expect("header"),
                            );
                        }
                        if is_mcp && res.status() == StatusCode::UNAUTHORIZED {
                            res.headers_mut().insert(
                                "www-authenticate",
                                format!("Bearer resource_metadata=\"{metadata_url}\"")
                                    .parse()
                                    .expect("metadata header"),
                            );
                        }
                        for (k, v) in [
                            ("x-content-type-options", "nosniff"),
                            ("x-frame-options", "DENY"),
                            ("referrer-policy", "no-referrer"),
                            ("cache-control", "no-store"),
                        ] {
                            res.headers_mut().insert(
                                axum::http::HeaderName::from_static(k),
                                axum::http::HeaderValue::from_static(v),
                            );
                        }
                        res
                    }
                },
            ))
    }
    pub fn disconnect_all(&self) {
        for d in self.devices.lock().expect("devices lock").values() {
            let _ = d.tx.try_send(Outbound::Close);
        }
    }
    pub(crate) fn disconnect(&self, id: &str) {
        if let Some(d) = self.devices.lock().expect("devices lock").remove(id) {
            let _ = d.tx.try_send(Outbound::Close);
        }
    }
    #[cfg(all(test, feature = "fleet-core"))]
    pub(crate) fn drop_connection_for_test(&self, id: &str) {
        let devices = self.devices.lock().expect("devices lock");
        let d = devices.get(id).expect("fixture connection exists");
        assert!(d.tx.try_send(Outbound::DropConnection).is_ok());
    }
    pub(crate) fn listed_devices(&self) -> Result<Value> {
        let records = self.store.list("device")?;
        let live = self.devices.lock().expect("devices lock");
        Ok(json!(
            records
                .into_iter()
                .map(|(id, mut v)| {
                    v.as_object_mut()
                        .expect("device object")
                        .remove("tokenHash");
                    v["deviceId"] = json!(id);
                    v["online"] =
                        json!(live.contains_key(v["deviceId"].as_str().unwrap_or_default()));
                    v
                })
                .collect::<Vec<_>>()
        ))
    }
    async fn invoke(&self, client: &str, name: &str, mut args: Value) -> ToolResult {
        if !args.is_object() || name.len() > 128 {
            return ToolResult::error("invalid tool call");
        }
        let requested = args.as_object_mut().expect("args").remove("deviceId");
        let selected = {
            let devices = self.devices.lock().expect("devices lock");
            match requested {
                Some(Value::String(id)) => devices.get(&id).cloned().map(|d| (id, d)),
                None if devices.len() == 1 => {
                    devices.iter().next().map(|(id, d)| (id.clone(), d.clone()))
                }
                _ => None,
            }
        };
        let Some((device, d)) = selected else {
            return ToolResult::error(
                "No unambiguous online device; specify deviceId from list_devices",
            );
        };
        match self.store.get("device", &device) {
            Ok(Some(v)) if v["paused"] != true => {}
            _ => return ToolResult::error("device paused or revoked"),
        };
        if !d.tools.iter().any(|t| t.name == name) {
            return ToolResult::error("unknown tool on selected device");
        }
        let id = random();
        let (tx, rx) = oneshot::channel();
        {
            let mut p = self.pending.lock().expect("pending lock");
            if p.len() >= 256 {
                return ToolResult::error("relay call capacity exceeded");
            }
            p.insert(
                id.clone(),
                Pending {
                    device: device.clone(),
                    generation: d.generation,
                    tx,
                },
            );
        }
        let _lease = PendingLease {
            table: &self.pending,
            id: id.clone(),
        };
        let start = Instant::now();
        let sent=timeout(Duration::from_secs(5),d.tx.send(Outbound::Frame(json!({"type":"call","id":id,"tool":name,"args":args,"timeoutMs":120000,"client":{"name":client}})))).await;
        let result = if matches!(sent, Ok(Ok(()))) {
            match timeout(Duration::from_secs(120), rx).await {
                Ok(Ok(r)) => r,
                _ => ToolResult::error(
                    "call disconnected or timed out; operation may already have effects",
                ),
            }
        } else {
            ToolResult::error("device connection unavailable")
        };
        self.pending.lock().expect("pending lock").remove(&id);
        if self
            .store
            .audit(
                &device,
                client,
                name,
                &hash(&args.to_string()),
                result.is_error != Some(true),
                start.elapsed().as_millis() as i64,
            )
            .is_err()
        {
            return ToolResult::error("audit persistence failed; operation may have completed");
        }
        result
    }
}
async fn health(State(s): State<Arc<Relay>>) -> Json<Value> {
    Json(
        json!({"status":"ok","name":"ferroc","version":env!("CARGO_PKG_VERSION"),"devices":s.devices.lock().expect("devices lock").len()}),
    )
}
async fn pair_start(State(s): State<Arc<Relay>>, Json(v): Json<Value>) -> WebResult<Json<Value>> {
    let name = v
        .get("client_name")
        .and_then(Value::as_str)
        .unwrap_or("ferroc");
    require(name.len() <= 80, "invalid_request")?;
    let code = random();
    let user = Uuid::new_v4().simple().to_string()[..8].to_uppercase();
    let user = format!("{}-{}", &user[..4], &user[4..]);
    s.store.put(
        "pair",
        &hash(&code),
        &json!({"name":name,"user_code":user,"approved":false,"denied":false}),
        900,
    )?;
    Ok(Json(
        json!({"device_code":code,"user_code":user,"verification_uri":format!("{}/device/verify",s.origin),"verification_uri_complete":format!("{}/device/verify?user_code={user}",s.origin),"expires_in":900,"interval":5}),
    ))
}
async fn pair_poll(State(s): State<Arc<Relay>>, Json(v): Json<Value>) -> WebResult<Json<Value>> {
    let code = value_str(&v, "device_code")?;
    let key = hash(code);
    let row = s
        .store
        .get("pair", &key)?
        .ok_or_else(|| ApiError::bad("expired_token"))?;
    if row["denied"] == true {
        s.store.delete("pair", &key)?;
        return Err(ApiError::bad("access_denied"));
    }
    if row["approved"] != true {
        return Err(ApiError::bad("authorization_pending"));
    }
    let id = value_str(&v, "device_id")?;
    require(!id.is_empty() && id.len() <= 128, "invalid_request")?;
    require(s.store.get("device", id)?.is_none(), "device_id_exists")?;
    let name = v.get("name").and_then(Value::as_str).unwrap_or("ferroc");
    require(name.len() <= 80, "invalid_request")?;
    require(s.store.take("pair", &key)?.is_some(), "expired_token")?;
    let token = random();
    let token_hash = hash(&token);
    s.store.insert_new(
        "device",
        id,
        &json!({"name":name,"platform":v.get("platform"),"tokenHash":token_hash,"paused":false}),
        10 * 365 * 86400,
    )?;
    s.store.put(
        "device_token",
        &token_hash,
        &json!({"deviceId":id}),
        10 * 365 * 86400,
    )?;
    Ok(Json(
        json!({"device_token":token,"device_id":id,"token_type":"bearer"}),
    ))
}
pub(crate) fn bearer(h: &HeaderMap) -> WebResult<&str> {
    h.get("authorization")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.strip_prefix("Bearer "))
        .filter(|s| s.len() <= 256 && !s.is_empty())
        .ok_or(ApiError(StatusCode::UNAUTHORIZED, "invalid_token"))
}
async fn upgrade(
    State(s): State<Arc<Relay>>,
    #[cfg(feature = "fleet-core")] setup: Option<
        axum::Extension<Arc<crate::fleet::setup_broker::SetupBroker>>,
    >,
    #[cfg(feature = "fleet-core")] data: Option<
        axum::Extension<Arc<crate::fleet::route_control::RouteControl>>,
    >,
    #[cfg(feature = "fleet-core")] history_router: Option<axum::Extension<HistoryRouter>>,
    #[cfg(feature = "fleet-core")] axum::extract::OriginalUri(uri): axum::extract::OriginalUri,
    h: HeaderMap,
    ws: WebSocketUpgrade,
) -> WebResult<Response> {
    let token = bearer(&h)?;
    let row = s
        .store
        .get("device_token", &hash(token))?
        .ok_or(ApiError(StatusCode::UNAUTHORIZED, "invalid_token"))?;
    let id = value_str(&row, "deviceId")?.to_owned();
    require(s.store.get("device", &id)?.is_some(), "invalid_token")?;
    #[cfg(feature = "fleet-core")]
    let token_hash = hash(token);
    #[cfg(feature = "fleet-core")]
    let setup_headers = !h.contains_key("origin")
        && h.get_all("authorization").iter().count() == 1
        && uri.query().is_none();
    #[cfg(feature = "fleet-core")]
    let setup = setup.map(|v| v.0);
    #[cfg(feature = "fleet-core")]
    let history_mounted = history_router.is_some();
    Ok(ws
        .max_message_size(MAX_FRAME)
        .max_frame_size(MAX_FRAME)
        .on_upgrade(move |ws| {
            #[cfg(feature = "fleet-core")]
            {
                socket(
                    s,
                    id,
                    ws,
                    SocketOptions {
                        setup,
                        data: data.map(|v| v.0),
                        token_hash,
                        setup_headers,
                        history_mounted,
                    },
                )
            }
            #[cfg(not(feature = "fleet-core"))]
            {
                socket(s, id, ws)
            }
        })
        .into_response())
}
async fn send(ws: &mut WebSocket, v: Value) -> Result<()> {
    timeout(
        Duration::from_secs(5),
        ws.send(Message::Text(v.to_string().into())),
    )
    .await??;
    Ok(())
}
#[cfg(feature = "fleet-core")]
struct SocketOptions {
    setup: Option<Arc<crate::fleet::setup_broker::SetupBroker>>,
    data: Option<Arc<crate::fleet::route_control::RouteControl>>,
    token_hash: String,
    setup_headers: bool,
    history_mounted: bool,
}
async fn socket(
    s: Arc<Relay>,
    id: String,
    mut ws: WebSocket,
    #[cfg(feature = "fleet-core")] options: SocketOptions,
) {
    #[cfg(feature = "fleet-core")]
    let SocketOptions {
        setup,
        data,
        token_hash,
        setup_headers,
        history_mounted,
    } = options;
    let generation = random();
    let run=async {
        let msg=timeout(Duration::from_secs(15),ws.recv()).await?.context("no hello")??;
        let Message::Text(text)=msg else{anyhow::bail!("hello must be text");};let hello:Value=serde_json::from_str(&text)?;
        ensure!(hello["type"]=="hello" && hello["protocol"]==1 && hello["device"]["deviceId"]==id,"hello identity/protocol mismatch");
        let tools:Vec<ToolDefinition>=serde_json::from_value(hello["tools"].clone())?;
        ensure!(tools.len()<=256,"too many tools");let mut names=HashSet::new();
        for t in &tools{ensure!(!t.name.is_empty() && t.name.len()<=128 && names.insert(t.name.clone()) && t.input_schema.is_object(),"invalid tool definition");}
        #[cfg(feature = "fleet-core")]
        let setup_enabled = if let Some(cap) = hello.get("fleetSetupProtocol") {
            if !(cap.as_u64() == Some(1) && setup_headers && setup.is_some()) {
                // A stable public code, not raw errors/credentials/hello contents.
                send(&mut ws,json!({"type":"error","code":"FLEET_SETUP_UNAVAILABLE","message":"Setup control is disabled or negotiation is invalid","fatal":true})).await?;
                anyhow::bail!("native setup unavailable or invalid negotiation");
            }
            setup_control::device_valid(&s, &id, &token_hash)?;
            crate::fleet::setup_broker::Peer::new(&id, &generation)?;
            true
        } else { false };
        #[cfg(feature = "fleet-quic")]
        let candidate_enabled = if let Some(cap) = hello.get("fleetCandidateProtocol") {
            ensure!(cap.as_u64() == Some(1) && setup_enabled, "candidate forwarding requires native setup and protocol 1");
            true
        } else {
            false
        };
        #[cfg(not(feature = "fleet-quic"))]
        ensure!(hello.get("fleetCandidateProtocol").is_none(), "candidate forwarding unavailable");
        #[cfg(feature = "fleet-core")]
        let history_version = if let Some(cap) = hello.get("fleetHistoryProtocol") {
            let version = cap.as_u64().context("history protocol version missing")?;
            ensure!(matches!(version, 1 | 2) && history_mounted, "history control unavailable or invalid negotiation");
            setup_control::device_valid(&s, &id, &token_hash)?;
            Some(version as u16)
        } else {
            None
        };
        #[cfg(feature = "fleet-core")]
        let history_enabled = history_version.is_some();
        #[cfg(feature = "fleet-core")]
        let data_enabled=if let Some(cap)=hello.get("fleetDataProtocol"){
            if !(cap.as_u64()==Some(1) && setup_enabled && data.is_some()){
                send(&mut ws,json!({"type":"error","code":"FLEET_DATA_UNAVAILABLE","message":"DATA routing disabled or invalid negotiation","fatal":true})).await?;
                anyhow::bail!("DATA control unavailable");
            }
            true
        }else{false};
        let(tx,mut rx)=mpsc::channel(32);
        {let mut live=s.devices.lock().expect("devices lock");ensure!(live.len()<1024 || live.contains_key(&id),"device limit");if let Some(old)=live.insert(id.clone(),Connected{generation:generation.clone(),tools,tx,
            #[cfg(feature = "fleet-core")] token_hash:token_hash.clone(),
            #[cfg(feature = "fleet-core")] setup_scope:setup.as_ref().filter(|_|setup_enabled).map(|b|b.scope()),
            #[cfg(feature = "fleet-core")] route_scope:data.as_ref().filter(|_|data_enabled).map(|b|b.scope()),
            #[cfg(feature = "fleet-quic")] candidate_enabled,
            #[cfg(feature = "fleet-core")] history_enabled,
            #[cfg(feature = "fleet-core")] history_version,
        }){let _=old.tx.try_send(Outbound::Close);}}
        let welcome=json!({"type":"welcome","protocol":1,"relayVersion":env!("CARGO_PKG_VERSION"),"serverTime":now()*1000});
        #[cfg(feature = "fleet-core")]
        let welcome=if setup_enabled {let mut v=welcome;v["fleetSetupProtocol"]=json!(1);v}else{welcome};
        #[cfg(feature = "fleet-quic")]
        let welcome=if candidate_enabled {let mut v=welcome;v["fleetCandidateProtocol"]=json!(1);v}else{welcome};
        #[cfg(feature = "fleet-core")]
        let welcome=if data_enabled{let mut v=welcome;v["fleetDataProtocol"]=json!(1);v}else{welcome};
        #[cfg(feature = "fleet-core")]
        let welcome=if let Some(version)=history_version{let mut v=welcome;v["fleetHistoryProtocol"]=json!(version);v}else{welcome};
        send(&mut ws,welcome).await?;
        let mut heartbeat=tokio::time::interval(Duration::from_secs(20));let mut seen=Instant::now();
        loop{
            tokio::select!{
                _=heartbeat.tick()=>{
                    ensure!(seen.elapsed()<Duration::from_secs(45),"stale agent");
                    ensure!(s.store.get("device",&id)?.is_some(),"revoked");
                    #[cfg(feature = "fleet-core")]
                    {
                        if let Some(b)=setup.as_ref(){b.expire(std::time::Instant::now());}
                        if setup_enabled{setup_control::device_valid(&s,&id,&token_hash)?;}
                    }
                    send(&mut ws,json!({"type":"ping","ts":now()*1000})).await?;
                },
                msg=rx.recv()=>match msg{
                    Some(Outbound::Frame(v))=>send(&mut ws,v).await?,
                    #[cfg(feature = "fleet-core")]
                    Some(Outbound::Data(delivery))=>{
                        let control=data.as_ref().context("DATA control unavailable")?;
                        if route_control::may_deliver(&s,control,&delivery,&id,&generation).is_err(){control.failed(delivery.id());continue;}
                        let result=send(&mut ws,delivery.frame()).await;
                        if result.is_err(){control.failed(delivery.id());}
                        result?;control.sent(&delivery);
                    },
                    #[cfg(feature = "fleet-core")]
                    Some(Outbound::History(frame))=>{
                        ensure!(history_enabled, "native history not negotiated");
                        #[cfg(test)]
                        if frame["stage"] == "result" {
                            s.notify_history_result_ready_for_test();
                            if s.drop_next_history_result_socket.swap(false, Ordering::SeqCst) {
                                // Preserve the original successor hold. Only the
                                // explicit MCP fixture may hold a dropped result.
                                if s.hold_dropped_history_result.swap(false, Ordering::SeqCst) {
                                    s.history_result_release.notified().await;
                                }
                                break;
                            }
                            if s.hold_next_history_result.swap(false, Ordering::SeqCst) {
                                s.history_result_release.notified().await;
                            }
                            let delay = s.history_result_delay_for_test();
                            if delay != 0 {
                                tokio::time::sleep(Duration::from_millis(delay)).await;
                            }
                        }
                        history_control::delivery_allowed(&s, &id, &generation, &token_hash)?;
                        timeout(Duration::from_secs(5), ws.send(Message::Text(frame.to_string().into()))).await??;
                    },
                    #[cfg(feature = "fleet-core")]
                    Some(Outbound::Setup(delivery))=>{
                        let broker=setup.as_ref().context("native setup unavailable")?;
                        if setup_control::may_deliver(&s,broker,&delivery,&id,&generation).is_err(){broker.failed(&delivery);continue;}
                        #[cfg(feature = "fleet-quic")]
                        let cutoff = match setup_control::fallback_write_cutoff(&s,broker,data.as_deref(),&delivery) {
                            Ok(cutoff) => cutoff,
                            Err(_) => { broker.failed(&delivery); continue; }
                        };
                        #[cfg(feature = "fleet-quic")]
                        let result = if let Some(until) = cutoff {
                            match tokio::time::timeout_at(until.into(),send(&mut ws,delivery.frame())).await {
                                Ok(result) => result,
                                Err(e) => Err(e.into()),
                            }
                        } else { send(&mut ws,delivery.frame()).await };
                        #[cfg(not(feature = "fleet-quic"))]
                        let result=send(&mut ws,delivery.frame()).await;
                        if result.is_err(){broker.failed(&delivery);}
                        result?;broker.sent(&delivery);
                    },
                    #[cfg(all(test, feature = "fleet-core"))]
                    Some(Outbound::DropConnection)=>break,
                    _=>{let _=ws.send(Message::Close(Some(axum::extract::ws::CloseFrame{code:4401,reason:"device revoked or connection replaced".into()}))).await;break;}
                },
                msg=ws.recv()=>{
                    let msg=msg.context("closed")??;
                    match msg{
                        Message::Text(text)=>{
                            let v:Value=serde_json::from_str(&text)?;
                            ensure!(s.devices.lock().expect("devices lock").get(&id).is_some_and(|d|d.generation==generation),"stale socket");
                            match v["type"].as_str(){
                                #[cfg(feature = "fleet-core")]
                                Some("fleetRoute")=>{
                                    ensure!(data_enabled,"DATA routing not negotiated");
                                    if route_control::forward(&s,data.as_ref().context("DATA control unavailable")?,&id,&generation,&text,
                                        #[cfg(feature = "fleet-quic")] setup.as_deref().context("native setup unavailable")?,
                                    ).is_err(){
                                        data.as_ref().context("DATA control unavailable")?.disconnected(&crate::fleet::setup_broker::Peer::new(&id,&generation)?);
                                        send(&mut ws,json!({"type":"error","code":"FLEET_DATA_REJECTED","message":"DATA routing declaration rejected; no retry in this approval","fatal":true})).await?;
                                        anyhow::bail!("DATA declaration rejected");
                                    }
                                },
                                #[cfg(feature = "fleet-core")]
                                Some("fleetHistory")=>{
                                    ensure!(history_enabled, "native history not negotiated");
                                    history_control::forward(&s, &id, &generation, &token_hash, &text)?;
                                },
                                #[cfg(feature = "fleet-core")]
                                Some("fleetSetup")=>{
                                    ensure!(setup_enabled,"native setup not negotiated");
                                    setup_control::forward(&s,setup.as_ref().context("native setup unavailable")?,data.as_ref(),&id,&generation,&text).await?;
                                },
                                Some("pong")=>{ensure!(v["ts"].is_u64(),"invalid pong");seen=Instant::now();},
                                Some("result")=>{
                                    let call_id=v["id"].as_str().context("invalid result id")?;
                                    let mut pending=s.pending.lock().expect("pending lock");
                                    if pending.get(call_id).is_some_and(|p|p.device==id && p.generation==generation){
                                        let p=pending.remove(call_id).expect("pending");
                                        let result=if !v["error"].is_null(){ToolResult::error("agent reported a transport error")}else{serde_json::from_value(v["result"].clone())?};
                                        let _=p.tx.send(result);
                                    }
                                },
                                _=>anyhow::bail!("unexpected agent message"),
                            }
                        },
                        Message::Ping(p)=>{timeout(Duration::from_secs(5),ws.send(Message::Pong(p))).await??;},
                        Message::Pong(_)=>{},Message::Close(_)=>break,_=>anyhow::bail!("unexpected binary frame"),
                    }
                },
            }
        }
        Ok::<_,anyhow::Error>(())
    }.await;
    if run.is_err() {
        let _ = timeout(Duration::from_secs(2), ws.close()).await;
    }
    {
        let mut live = s.devices.lock().expect("devices lock");
        if live.get(&id).is_some_and(|d| d.generation == generation) {
            live.remove(&id);
        }
    }
    #[cfg(feature = "fleet-core")]
    if let Some(broker) = setup.as_ref() {
        broker.disconnected(&crate::fleet::setup_broker::Peer {
            device: id.clone(),
            generation: generation.clone(),
        });
    }
    #[cfg(feature = "fleet-core")]
    if let Some(control) = data.as_ref() {
        control.disconnected(&crate::fleet::setup_broker::Peer {
            device: id.clone(),
            generation: generation.clone(),
        });
    }
    let mut pending = s.pending.lock().expect("pending lock");
    pending.retain(|_, p| p.device != id || p.generation != generation);
}
async fn mcp(
    State(s): State<Arc<Relay>>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> WebResult<Response> {
    if let Some(origin) = h.get(axum::http::header::ORIGIN)
        && origin.to_str().ok() != Some(s.origin.as_str())
    {
        return Err(ApiError(StatusCode::FORBIDDEN, "origin_mismatch"));
    }
    let token = bearer(&h)?;
    let row = s
        .store
        .get("access", &hash(token))?
        .ok_or(ApiError(StatusCode::UNAUTHORIZED, "invalid_token"))?;
    let client = value_str(&row, "client_id")?;
    require(s.store.get("client", client)?.is_some(), "invalid_client")?;
    require(
        row["resource"] == format!("{}/mcp", s.origin),
        "invalid_target",
    )?;
    let valid_id = v
        .get("id")
        .is_none_or(|id| id.is_string() || id.is_i64() || id.is_u64());
    if v["jsonrpc"] != "2.0"
        || !v["method"].is_string()
        || !valid_id
        || v.get("params").is_some_and(|p| !p.is_object())
    {
        return Ok(Json(
            json!({"jsonrpc":"2.0","id":null,"error":{"code":-32600,"message":"Invalid Request"}}),
        )
        .into_response());
    }
    let Some(id) = v.get("id") else {
        return Ok(StatusCode::ACCEPTED.into_response());
    };
    let result = match v["method"].as_str().unwrap_or_default() {
        "initialize" => {
            json!({"protocolVersion":"2025-06-18","capabilities":{"tools":{}},"serverInfo":{"name":"ferroc-relay","version":env!("CARGO_PKG_VERSION")}})
        }
        "ping" => json!({}),
        "tools/list" => {
            let mut all = vec![
                json!({"name":"list_devices","description":"List paired device status and IDs","inputSchema":{"type":"object","properties":{}}}),
            ];
            let mut names = HashSet::new();
            let snapshots: Vec<_> = s
                .devices
                .lock()
                .expect("devices lock")
                .iter()
                .map(|(id, d)| (id.clone(), d.clone()))
                .collect();
            for (device, d) in snapshots {
                if s.store
                    .get("device", &device)?
                    .is_some_and(|v| v["paused"] != true)
                {
                    for mut t in d.tools {
                        if names.insert(t.name.clone()) {
                            if let Some(props) = t
                                .input_schema
                                .get_mut("properties")
                                .and_then(Value::as_object_mut)
                            {
                                props.insert("deviceId".into(),json!({"type":"string","description":"Target paired device ID"}));
                            }
                            all.push(serde_json::to_value(t).map_err(anyhow::Error::from)?);
                        }
                    }
                }
            }
            json!({"tools":all})
        }
        "tools/call" => {
            let name = value_str(&v["params"], "name")?;
            let args = v["params"].get("arguments").cloned().unwrap_or(json!({}));
            if name == "list_devices" {
                serde_json::to_value(ToolResult::json(json!({"devices":s.listed_devices()?})))
                    .map_err(anyhow::Error::from)?
            } else {
                serde_json::to_value(s.invoke(client, name, args).await)
                    .map_err(anyhow::Error::from)?
            }
        }
        _ => return Ok(Json(
            json!({"jsonrpc":"2.0","id":id,"error":{"code":-32601,"message":"Method not found"}}),
        )
        .into_response()),
    };
    let result = json!({"jsonrpc":"2.0","id":id,"result":result});
    if result.to_string().len() > MAX_FRAME {
        return Ok(Json(json!({"jsonrpc":"2.0","id":id,"error":{"code":-32000,"message":"Response too large; operation may have effects; request smaller pages"}})).into_response());
    }
    Ok(Json(result).into_response())
}
