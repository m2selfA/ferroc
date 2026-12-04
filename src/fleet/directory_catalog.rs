//! Fixed, unsigned directory handoff material. Reconstructs observations/plan,
//! never a live approval, lease, IO owner or remote permission.
#[path = "directory_catalog_confirmation.rs"]
mod confirmation;
use super::{
    directory_observation::{MAX_IMPORT, read_observation},
    directory_plan::{self, PlanConstraints, ReviewPlan},
    issuance::{ProposalOptions, propose},
    job::{LeaseProfile, ValidatedGrant},
    protocol::device_digest,
    setup_config::{RoleFile, RoundFile},
    sync_plan::{SyncPlan, SyncTemplate, plan_add_only, plan_add_or_replace},
};
use anyhow::{Context, Result, ensure};
pub use confirmation::{CatalogConfirmation, ConfirmedDirectorySource, ConfirmedDirectoryTarget};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeSet,
    io::{Cursor, Read, Write},
    path::Path,
    sync::Arc,
};
use uuid::Uuid;
pub const MAX_CATALOG_BYTES: usize = 160 * 1024 * 1024;
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DraftOptions {
    pub fleet_id: Uuid,
    pub issued_at_ms: u64,
    pub deadline_ms: u64,
    pub idempotency_prefix: String,
    pub chunk_bytes: u32,
    pub clock_uncertainty_ms: u64,
    pub task_timeout_ms: u64,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub create_missing_directories: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_mtime: Option<super::file_mtime::FileMtimePolicy>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub directory_mtime: Option<super::file_mtime::FileMtimePolicy>,
}
impl DraftOptions {
    fn validate(&self) -> Result<()> {
        if let Some(policy) = self.file_mtime {
            policy.select(0)?;
        }
        ensure!(
            !self.fleet_id.is_nil() && self.deadline_ms > self.issued_at_ms,
            "invalid directory fixed time window/fleet"
        );
        ensure!(
            self.clock_uncertainty_ms >= 1
                && self.clock_uncertainty_ms <= 2000
                && self
                    .issued_at_ms
                    .checked_add(self.clock_uncertainty_ms * 2 + 1)
                    .is_some_and(|v| v < self.deadline_ms),
            "directory clock interval exceeds fixed window"
        );
        ensure!(
            (1..=300000).contains(&self.task_timeout_ms) && (1..=65536).contains(&self.chunk_bytes),
            "directory task/chunk bounds"
        );
        ensure!(
            !self.idempotency_prefix.is_empty()
                && self.idempotency_prefix.len() <= 96
                && self
                    .idempotency_prefix
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b"._:-".contains(&c)),
            "directory idempotency prefix invalid"
        );
        Ok(())
    }
}
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Round {
    index: usize,
    round_id: Uuid,
    source_session: Uuid,
    target_session: Uuid,
    authorization_id: Uuid,
    key_epoch: Uuid,
    job_digest: [u8; 32],
    grant_digest: [u8; 32],
}
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Body {
    version: u16,
    authority: bool,
    profile: String,
    plan_id: String,
    run_id: Uuid,
    source_observation: String,
    target_observation: String,
    constraints: PlanConstraints,
    options: DraftOptions,
    rounds: Vec<Round>,
}
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct File {
    catalog_id: String,
    body: Body,
}
/// Parsed data only. No identity store or clock sampled, file/DB owner acquired,
/// or network query. Each endpoint must independently reobserve/approve locally.
pub struct DirectoryCatalog {
    file: File,
    review: Arc<ReviewPlan>,
    plan: SyncPlan,
    grants: Vec<ValidatedGrant>,
}
fn review(body: &Body) -> Result<ReviewPlan> {
    ensure!(
        body.source_observation.len() <= MAX_IMPORT && body.target_observation.len() <= MAX_IMPORT,
        "directory observation import bound"
    );
    directory_plan::build(
        read_observation(Cursor::new(body.source_observation.as_bytes()))?,
        read_observation(Cursor::new(body.target_observation.as_bytes()))?,
        body.constraints.clone(),
    )
}
fn transfer_id(review: &ReviewPlan, options: &DraftOptions, run: Uuid) -> Uuid {
    use super::file_mtime::FileMtimePolicy;
    if options.file_mtime.is_none() && options.directory_mtime.is_none() {
        return run;
    }
    let mut hash = Sha256::new();
    if options.directory_mtime.is_some() {
        hash.update(b"ferroc/directory-mtime-transfer/v2\0");
    } else {
        hash.update(b"ferroc/directory-mtime-transfer/v1\0");
    }
    hash.update(run.as_bytes());
    hash.update(review.id().as_bytes());
    let mut encode = |policy| match policy {
        Some(FileMtimePolicy::Exact) => hash.update([0]),
        Some(FileMtimePolicy::RoundDown { quantum_ns }) => {
            hash.update([1]);
            hash.update(quantum_ns.to_be_bytes());
        }
        None => hash.update([2]),
    };
    encode(options.file_mtime);
    if options.directory_mtime.is_some() {
        encode(options.directory_mtime);
    }
    let bytes = hash.finalize();
    Uuid::from_bytes(bytes[..16].try_into().expect("fixed digest prefix"))
}
fn planned(review: &ReviewPlan, options: &DraftOptions, run: Uuid) -> Result<SyncPlan> {
    options.validate()?;
    ensure!(!run.is_nil(), "nil directory run");
    super::directory_apply::eligible(review)?;
    let t = SyncTemplate {
        fleet_id: options.fleet_id,
        transfer_id: transfer_id(review, options, run),
        source_device: device_digest(&review.source.descriptor.device_id)?,
        target_device: device_digest(&review.target.descriptor.device_id)?,
        source_root: &review.source.descriptor.root,
        target_root: &review.target.descriptor.root,
        deadline_ms: options.deadline_ms,
        idempotency_prefix: &options.idempotency_prefix,
        chunk_bytes: options.chunk_bytes,
    };
    ensure!(
        t.source_device != t.target_device,
        "directory endpoints must be different devices"
    );
    let d = super::manifest::diff(
        &review.source.manifest,
        &review.target.manifest,
        super::manifest::Comparison::Checksum,
    )?;
    let p = if review.constraints.allow_replace {
        plan_add_or_replace(&review.source.manifest, &review.target.manifest, &d, &t)?
    } else {
        plan_add_only(&review.source.manifest, &d, &t)?
    };
    ensure!(
        options.create_missing_directories || p.directories().is_empty(),
        "directory catalog needs existing target parents"
    );
    if let Some(policy) = options.directory_mtime {
        policy.select(0)?;
        ensure!(
            options.create_missing_directories
                && review.source.descriptor.limits.include_directory_mtime,
            "directoryMtime requires directory creation and timestamped source observations"
        );
        for path in p.directories() {
            selected_directory_time(review, path, policy)?;
        }
    }
    Ok(p)
}

pub(super) fn selected_directory_time(
    review: &ReviewPlan,
    path: &str,
    policy: super::file_mtime::FileMtimePolicy,
) -> Result<super::file_mtime::FileMtime> {
    use super::manifest::EntryKind;
    let Some(EntryKind::DirectoryWithMtime { mtime_ns }) = review.source.manifest.get(path) else {
        anyhow::bail!("planned directory lacks an observed source mtime");
    };
    policy.select(*mtime_ns)
}
struct DigestWriter(Sha256);
impl Write for DigestWriter {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.update(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}
fn digest(body: &Body) -> Result<String> {
    let mut out = DigestWriter(Sha256::new());
    out.write_all(b"ferroc/directory-handoff/v1\0")?;
    serde_json::to_writer(&mut out, body)?;
    Ok(format!("catalog-{:x}", out.0.finalize()))
}
fn bounded_file(path: &Path, limit: usize) -> Result<Vec<u8>> {
    super::fence::local_path(path)?;
    let mut b = vec![];
    std::fs::File::open(path)?
        .take((limit + 1) as u64)
        .read_to_end(&mut b)?;
    ensure!(b.len() <= limit, "directory input exceeds bound");
    Ok(b)
}
impl DirectoryCatalog {
    pub fn draft(
        source: Vec<u8>,
        target: Vec<u8>,
        constraints: PlanConstraints,
        options: DraftOptions,
    ) -> Result<Self> {
        options.validate()?;
        ensure!(
            source.len() <= MAX_IMPORT && target.len() <= MAX_IMPORT,
            "directory observation import bound"
        );
        let mut body = Body {
            version: 1,
            authority: false,
            profile: "singleOwner".into(),
            plan_id: String::new(),
            run_id: Uuid::new_v4(),
            source_observation: String::from_utf8(source)?,
            target_observation: String::from_utf8(target)?,
            constraints,
            options,
            rounds: vec![],
        };
        let r = review(&body)?;
        body.plan_id = r.id().into();
        let p = planned(&r, &body.options, body.run_id)?;
        for (index, file) in p.files().iter().enumerate() {
            let g = propose(
                file.job().clone(),
                ProposalOptions {
                    source_session: Uuid::new_v4(),
                    target_session: Uuid::new_v4(),
                    profile: LeaseProfile::SingleOwner,
                    issued_at_ms: body.options.issued_at_ms,
                    lease_ms: body.options.deadline_ms - body.options.issued_at_ms,
                    chunk_bytes: body.options.chunk_bytes,
                },
            )?;
            let b = &g.grant().binding;
            body.rounds.push(Round {
                index,
                round_id: Uuid::new_v4(),
                source_session: b.source_session,
                target_session: b.target_session,
                authorization_id: b.authorization_id,
                key_epoch: b.key_epoch,
                job_digest: file.job_digest()?,
                grant_digest: g.digest(),
            });
        }
        let id = digest(&body)?;
        Self::validate(File {
            catalog_id: id,
            body,
        })
    }
    pub fn draft_files(
        source: &Path,
        target: &Path,
        constraints: &Path,
        options: &Path,
    ) -> Result<Self> {
        let limits: PlanConstraints = serde_json::from_slice(&bounded_file(constraints, 16384)?)?;
        let opts: DraftOptions = serde_json::from_slice(&bounded_file(options, 16384)?)?;
        Self::draft(
            bounded_file(source, MAX_IMPORT)?,
            bounded_file(target, MAX_IMPORT)?,
            limits,
            opts,
        )
    }
    pub fn from_bytes(bytes: &[u8]) -> Result<Self> {
        ensure!(
            bytes.len() <= MAX_CATALOG_BYTES,
            "directory catalog exceeds160MiB"
        );
        Self::validate(serde_json::from_slice(bytes).context("invalid directory catalog")?)
    }
    pub fn load(path: &Path) -> Result<Self> {
        Self::from_bytes(&bounded_file(path, MAX_CATALOG_BYTES)?)
    }
    fn validate(file: File) -> Result<Self> {
        let b = &file.body;
        ensure!(
            b.version == 1 && !b.authority && b.profile == "singleOwner",
            "directory catalog is not unsigned single-owner version1"
        );
        b.options.validate()?;
        ensure!(
            b.rounds.len() <= super::sync_plan::MAX_PLAN_FILES,
            "catalog member count exceeds4096"
        );
        let r = Arc::new(review(b)?);
        ensure!(
            r.id() == b.plan_id,
            "catalog planId differs from complete observations"
        );
        let p = planned(&r, &b.options, b.run_id)?;
        ensure!(
            p.files().len() == b.rounds.len(),
            "catalog missing or extra member"
        );
        let mut ids = BTreeSet::new();
        let mut grants = vec![];
        for (index, (round, file)) in b.rounds.iter().zip(p.files()).enumerate() {
            ensure!(
                round.index == index && round.job_digest == file.job_digest()?,
                "catalog job order/digest differs"
            );
            for id in [
                round.round_id,
                round.source_session,
                round.target_session,
                round.authorization_id,
                round.key_epoch,
            ] {
                ensure!(
                    !id.is_nil() && ids.insert(id),
                    "catalog reused/nil internal identity"
                );
            }
            let g = materialize(b, &p, index, RoleFile::Source)?;
            let target = materialize(b, &p, index, RoleFile::Target)?;
            ensure!(
                g.digest() == round.grant_digest && target.digest() == g.digest(),
                "catalog grant digest differs"
            );
            grants.push(g);
        }
        ensure!(file.catalog_id == digest(b)?, "catalog checksum differs");
        Ok(Self {
            file,
            review: r,
            plan: p,
            grants,
        })
    }
    pub fn id(&self) -> &str {
        &self.file.catalog_id
    }
    pub fn review(&self) -> Arc<ReviewPlan> {
        self.review.clone()
    }
    pub fn plan(&self) -> &SyncPlan {
        &self.plan
    }
    pub fn options(&self) -> &DraftOptions {
        &self.file.body.options
    }
    pub fn run_id(&self) -> Uuid {
        self.file.body.run_id
    }
    pub fn member(&self, index: usize) -> Result<(Uuid, ValidatedGrant)> {
        let r = self
            .file
            .body
            .rounds
            .get(index)
            .context("catalog index outside plan")?;
        Ok((r.round_id, self.grants[index].clone()))
    }
    pub fn template(&self) -> Result<SyncTemplate<'_>> {
        let b = &self.file.body;
        Ok(SyncTemplate {
            fleet_id: b.options.fleet_id,
            source_device: device_digest(&b.constraints.source.device_id)?,
            target_device: device_digest(&b.constraints.target.device_id)?,
            transfer_id: transfer_id(&self.review, &b.options, b.run_id),
            source_root: &b.constraints.source.root,
            target_root: &b.constraints.target.root,
            deadline_ms: b.options.deadline_ms,
            idempotency_prefix: &b.options.idempotency_prefix,
            chunk_bytes: b.options.chunk_bytes,
        })
    }
    /// Exact per-role material, not independently operative setup configs/approval.
    pub fn role_round(&self, index: usize, role: RoleFile) -> Result<serde_json::Value> {
        let b = &self.file.body;
        let round = b.rounds.get(index).context("catalog index outside plan")?;
        Ok(round_value(b, &self.plan, round, role))
    }
    pub fn summary(&self) -> serde_json::Value {
        let mut summary = serde_json::json!({"catalogId":self.id(),"planId":self.file.body.plan_id,"runId":self.run_id(),"source":self.file.body.constraints.source,"target":self.file.body.constraints.target,"files":self.grants.len(),"plannedBytes":self.plan.planned_bytes(),"plannedDirectories":self.plan.directories(),"retainedTargetOnly":self.plan.retained_target_only(),"issuedAtMs":self.options().issued_at_ms,"deadlineMs":self.options().deadline_ms,"taskTimeoutMs":self.options().task_timeout_ms,"clockUncertaintyMs":self.options().clock_uncertainty_ms,"allowReplace":self.file.body.constraints.allow_replace,"authority":false,"contentObservedNow":false,"requiresIndependentLocalApproval":true,"requiresSeparateRelayApproval":true});
        if let Some(policy) = self.options().file_mtime {
            summary["fileMtime"] = serde_json::json!(policy);
        }
        if let Some(policy) = self.options().directory_mtime {
            summary["directoryMtime"] = serde_json::json!(policy);
        }
        if self.options().file_mtime.is_some() || self.options().directory_mtime.is_some() {
            summary["transferId"] =
                serde_json::json!(transfer_id(&self.review, self.options(), self.run_id()));
        }
        summary
    }
    pub fn to_bytes(&self) -> Result<Vec<u8>> {
        struct Bounded(Vec<u8>);
        impl Write for Bounded {
            fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
                if b.len() > MAX_CATALOG_BYTES.saturating_sub(self.0.len()) {
                    return Err(std::io::Error::other("directory catalog exceeds160MiB"));
                }
                self.0.extend_from_slice(b);
                Ok(b.len())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        let mut out = Bounded(vec![]);
        serde_json::to_writer(&mut out, &self.file)?;
        out.write_all(b"\n")?;
        Ok(out.0)
    }
}
fn round_value(body: &Body, plan: &SyncPlan, r: &Round, role: RoleFile) -> serde_json::Value {
    serde_json::json!({"id":r.round_id,"role":if role==RoleFile::Source{"source"}else{"target"},"job":plan.files()[r.index].job(),"sourceSession":r.source_session,"targetSession":r.target_session,"authorizationId":r.authorization_id,"keyEpoch":r.key_epoch,"chunkBytes":body.options.chunk_bytes,"issuedAtMs":body.options.issued_at_ms,"leaseMs":body.options.deadline_ms-body.options.issued_at_ms})
}
fn materialize(
    body: &Body,
    plan: &SyncPlan,
    index: usize,
    role: RoleFile,
) -> Result<ValidatedGrant> {
    let r = &body.rounds[index];
    let file: RoundFile = serde_json::from_value(round_value(body, plan, r, role))?;
    file.materialize(LeaseProfile::SingleOwner)
}
#[cfg(test)]
#[path = "directory_catalog_tests.rs"]
mod tests;
