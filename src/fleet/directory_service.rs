//! Explicit local root aliases over the EXISTING authenticated MCP transport.
//! Read-only observations, never peer grants or write/apply permissions.
use super::{
    directory_observation::{ScanBudget, ScanDescriptor, ScanReply},
    manifest_view::{ManifestPages, PageLimits, ScanRules},
    sync_exec::CancelToken,
};
use crate::{protocol::ToolDefinition, runtime::Runtime};
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    io::Read,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, Weak,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
use uuid::Uuid;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DirectoryConfig {
    version: u16,
    device_id: String,
    roots: Vec<RootApproval>,
}
#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct RootApproval {
    alias: String,
    root: PathBuf,
    #[serde(default)]
    exclusions: Vec<String>,
    #[serde(default)]
    limits: ScanBudget,
}
impl DirectoryConfig {
    pub fn load(path: &Path, device: &str) -> Result<Self> {
        let mut bytes = Vec::new();
        std::fs::File::open(path)?
            .take(65537)
            .read_to_end(&mut bytes)?;
        ensure!(bytes.len() <= 65536, "directory config exceeds64KiB");
        let c: Self = serde_json::from_slice(&bytes)?;
        ensure!(
            c.device_id == device,
            "directory config device differs from paired identity"
        );
        c.validate()?;
        Ok(c)
    }
    fn validate(&self) -> Result<()> {
        ensure!(
            self.version == 1 && !self.device_id.is_empty() && self.device_id.len() <= 128,
            "invalid directory config version/device"
        );
        super::protocol::device_digest(&self.device_id)?;
        ensure!(
            (1..=8).contains(&self.roots.len()),
            "directory config needs1..8 local roots"
        );
        let mut aliases = std::collections::BTreeSet::new();
        for r in &self.roots {
            ensure!(
                !r.alias.is_empty()
                    && r.alias.len() <= 64
                    && r.alias
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b)),
                "invalid directory alias"
            );
            ensure!(aliases.insert(&r.alias), "duplicate directory alias");
            super::fence::local_path(&r.root)?;
            ensure!(
                r.root.to_str().is_some_and(|s| s.len() <= 4096),
                "directory root UTF8/length invalid"
            );
            ScanRules::new(r.exclusions.clone())?;
            r.limits.validate()?;
        }
        Ok(())
    }
}
struct Cached {
    descriptor: ScanDescriptor,
    pages: ManifestPages,
    until: Instant,
}
struct State {
    cached: Option<Cached>,
}
pub(crate) struct DirectoryService {
    runtime: Weak<Runtime>,
    config: DirectoryConfig,
    busy: AtomicBool,
    stop: CancelToken,
    state: Mutex<State>,
}
struct Busy<'a>(&'a AtomicBool);
impl Drop for Busy<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst)
    }
}
#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "camelCase", deny_unknown_fields)]
enum Request {
    Start {
        alias: String,
    },
    Page {
        #[serde(rename = "scanId")]
        scan_id: Uuid,
        cursor: String,
    },
}
impl DirectoryService {
    pub(crate) fn open(runtime: &Arc<Runtime>, config: DirectoryConfig) -> Result<Arc<Self>> {
        config.validate()?;
        for r in &config.roots {
            runtime
                .policy
                .resolve(r.root.to_str().context("nonUTF8 root")?)?;
        }
        Ok(Arc::new(Self {
            runtime: Arc::downgrade(runtime),
            config,
            busy: AtomicBool::new(false),
            stop: CancelToken::new(),
            state: Mutex::new(State { cached: None }),
        }))
    }
    pub(crate) fn stop(&self) -> Result<()> {
        self.stop.cancel();
        self.state
            .lock()
            .map_err(|_| anyhow::anyhow!("directory cache poisoned"))?
            .cached = None;
        Ok(())
    }
    pub(crate) async fn call(self: &Arc<Self>, args: Value) -> Result<Value> {
        ensure!(
            serde_json::to_vec(&args)?.len() <= 512,
            "directory request exceeds bound"
        );
        let request: Request = serde_json::from_value(args)?;
        let this = self.clone();
        tokio::task::spawn_blocking(move || this.execute(request)).await?
    }
    fn execute(&self, request: Request) -> Result<Value> {
        let runtime = self.runtime.upgrade().context("directory Runtime ended")?;
        match request {
            Request::Start { alias } => {
                let approval = self
                    .config
                    .roots
                    .iter()
                    .find(|r| r.alias == alias)
                    .context("directory alias not locally approved")?
                    .clone();
                {
                    let _life = runtime.fleet_source_guard()?;
                    ensure!(!self.stop.is_cancelled(), "directory scan stopped");
                    ensure!(
                        self.busy
                            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
                            .is_ok(),
                        "directory scan already in flight"
                    );
                }
                let _busy = Busy(&self.busy);
                self.state
                    .lock()
                    .map_err(|_| anyhow::anyhow!("directory cache poisoned"))?
                    .cached = None;
                let rules = ScanRules::new(approval.exclusions.clone())?;
                let observation = runtime.scan_fleet_manifest_with_rules(
                    &approval.root,
                    approval.limits.scan_limits(),
                    &rules,
                    &self.stop,
                )?;
                let descriptor = ScanDescriptor {
                    device_id: self.config.device_id.clone(),
                    alias: approval.alias,
                    root: approval.root.to_str().context("rootUTF8")?.to_owned(),
                    exclusions: rules.paths().to_vec(),
                    limits: approval.limits,
                    files_hashed: observation.files_hashed(),
                    bytes_hashed: observation.bytes_hashed(),
                };
                let pages = ManifestPages::observed(
                    observation,
                    PageLimits {
                        max_entries: descriptor.limits.page_entries,
                        max_json_bytes: descriptor.limits.page_bytes,
                    },
                )?;
                let reply = ScanReply::new(descriptor.clone(), pages.page(None)?);
                let value = bounded_reply(&reply)?;
                let _life = runtime.fleet_source_guard()?;
                ensure!(!self.stop.is_cancelled(), "directory scan stopped");
                self.state
                    .lock()
                    .map_err(|_| anyhow::anyhow!("directory cache poisoned"))?
                    .cached = Some(Cached {
                    descriptor,
                    pages,
                    until: Instant::now() + Duration::from_secs(300),
                });
                Ok(value)
            }
            Request::Page { scan_id, cursor } => {
                let _life = runtime.fleet_source_guard()?;
                ensure!(!self.stop.is_cancelled(), "directory scan stopped");
                let mut state = self
                    .state
                    .lock()
                    .map_err(|_| anyhow::anyhow!("directory cache poisoned"))?;
                if state
                    .cached
                    .as_ref()
                    .is_some_and(|c| Instant::now() >= c.until)
                {
                    state.cached = None;
                }
                let cache = state.cached.as_ref().context(
                    "directory observation missing or expired; start an explicit new scan",
                )?;
                let page = cache.pages.page(Some(&cursor))?;
                ensure!(page.scan_id == scan_id, "directory scan owner mismatch");
                bounded_reply(&ScanReply::new(cache.descriptor.clone(), page))
            }
        }
    }
}
fn bounded_reply(reply: &ScanReply) -> Result<Value> {
    let v = serde_json::to_value(reply)?;
    ensure!(
        serde_json::to_vec(&v)?.len() <= super::directory_observation::MAX_RECORD,
        "directory reply too large"
    );
    ensure!(
        serde_json::to_vec(&crate::protocol::ToolResult::json(v.clone()))?.len()
            < crate::protocol::MAX_FRAME - 4096,
        "directory tool result exceeds transport frame"
    );
    Ok(v)
}
pub(crate) fn tool() -> ToolDefinition {
    ToolDefinition{name:"directory_scan".into(),description:"Read one explicitly approved local directory alias using bounded checksum scan; start returns page0, page uses same scanId and opaque cursor. ReadSequence, not snapshot/permission. One cached scan per Runtime,300s expiry; new scan invalidates old even on failure. No writes/apply.".into(),input_schema:json!({"type":"object","properties":{"action":{"enum":["start","page"]},"alias":{"type":"string","minLength":1,"maxLength":64},"scanId":{"type":"string"},"cursor":{"type":"string","minLength":80,"maxLength":80}},"additionalProperties":false,"oneOf":[{"properties":{"action":{"const":"start"}},"required":["action","alias"],"not":{"anyOf":[{"required":["scanId"]},{"required":["cursor"]}]}},{"properties":{"action":{"const":"page"}},"required":["action","scanId","cursor"],"not":{"required":["alias"]}}]})}
}
#[cfg(test)]
#[path = "directory_service_tests.rs"]
mod tests;
