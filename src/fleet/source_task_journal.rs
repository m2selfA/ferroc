//! Fence-gated source-side task history for local MCP recovery.
//!
//! This store records only the source process's own task observations. It is
//! deliberately separate from the target host journal: it cannot query a peer,
//! reopen a target, release debt, or recreate a live PeerCommitObservation.
use super::{
    fence::{FencedConnection, OwnerFence},
    journal::{JobKey, LocalTargetHistory, RemoteAckDelivery},
    transfer_tasks::{TaskFailure, TaskPhase, TaskSnapshot},
};
use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{path::Path, sync::Mutex};
use uuid::Uuid;

#[path = "source_request_journal.rs"]
mod request_use;
use request_use::{REQUEST_SCHEMA, verify_request_schema};
pub(crate) use request_use::{SourceDatabaseBinding, SourceRequestUse};

// Existing stores stay schema2 until explicit request admission commits.
const SCHEMA_VERSION: i64 = 2;
const MAX_BODY_BYTES: usize = 32 * 1024;
const MAX_RECOVERY_ROWS: i64 = 4096;
type StoredTaskIdentity = (Vec<u8>, Vec<u8>, Vec<u8>, i64);
type StoredTaskRow = (Vec<u8>, Vec<u8>, Vec<u8>, Vec<u8>, Vec<u8>, i64);
type StoredTaskMatchRow = (Vec<u8>, Vec<u8>, Vec<u8>, Vec<u8>, Vec<u8>, Vec<u8>, i64);
type StoredRecoveryRow = (Vec<u8>, Vec<u8>, i64);
type StoredRecoveryHead = (i64, Vec<u8>, Vec<u8>, i64);
type StoredRemoteHistoryRow = (Vec<u8>, Vec<u8>, Vec<u8>, Vec<u8>, Vec<u8>, i64);
type StoredRemoteHistoryIndexedRow = (Vec<u8>, Vec<u8>, Vec<u8>, Vec<u8>, Vec<u8>, Vec<u8>, i64);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum SourceRecoveryPhase {
    Started,
    Interrupted,
    PeerReportedCompleted,
    PeerReportedStoppedRetained,
    CancelledLocally,
}

impl SourceRecoveryPhase {
    fn ensure_successor_allowed(self) -> Result<()> {
        match self {
            Self::Started | Self::Interrupted => Ok(()),
            Self::PeerReportedCompleted => {
                anyhow::bail!("source recovery lineage already completed")
            }
            Self::PeerReportedStoppedRetained => {
                anyhow::bail!("source recovery lineage stopped with retained stage")
            }
            Self::CancelledLocally => {
                anyhow::bail!("source recovery lineage cancelled locally")
            }
        }
    }
    fn can_finish_as(self, next: Self) -> bool {
        match (self, next) {
            (
                Self::Started,
                Self::Interrupted
                | Self::PeerReportedCompleted
                | Self::PeerReportedStoppedRetained
                | Self::CancelledLocally,
            ) => true,
            // Local cancel intent is durable before peer outcome arrives; a
            // subsequent authenticated peer outcome from this same run may
            // still supersede it, while Interrupted never weakens it.
            (
                Self::CancelledLocally,
                Self::PeerReportedCompleted | Self::PeerReportedStoppedRetained,
            ) => true,
            _ => false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct SourceRecoveryHistory {
    pub(crate) lineage_id: Uuid,
    pub(crate) generation: u64,
    pub(crate) old_job_digest: [u8; 32],
    pub(crate) old_transfer_id: Uuid,
    pub(crate) old_file_id: Uuid,
    pub(crate) old_idempotency_key: String,
    pub(crate) new_job_digest: [u8; 32],
    pub(crate) new_transfer_id: Uuid,
    pub(crate) new_file_id: Uuid,
    pub(crate) new_idempotency_key: String,
    pub(crate) checkpoint_bytes: u64,
    pub(crate) checkpoint_sha256: [u8; 32],
    pub(crate) condition_digest: [u8; 32],
    pub(crate) phase: SourceRecoveryPhase,
    pub(crate) revision: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SourceRecoveryInput {
    pub(crate) lineage_id: Uuid,
    pub(crate) generation: u64,
    pub(crate) old_job_digest: [u8; 32],
    pub(crate) old_transfer_id: Uuid,
    pub(crate) old_file_id: Uuid,
    pub(crate) old_idempotency_key: String,
    pub(crate) new_job_digest: [u8; 32],
    pub(crate) new_transfer_id: Uuid,
    pub(crate) new_file_id: Uuid,
    pub(crate) new_idempotency_key: String,
    pub(crate) checkpoint_bytes: u64,
    pub(crate) checkpoint_sha256: [u8; 32],
    pub(crate) condition_digest: [u8; 32],
}

#[derive(Clone, Copy)]
struct RecoveryJobIdentity {
    digest: [u8; 32],
    keys: (Uuid, Uuid),
}
impl RecoveryJobIdentity {
    fn overlaps(self, other: Self) -> bool {
        self.digest == other.digest || self.keys == other.keys
    }
}

/// Historical source-side observation. It contains no path, token, lease owner,
/// or writable capability. The peer observation is descriptive and cannot be
/// converted back into the live authenticated type after a process restart.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SourceTaskHistory {
    pub task_id: Uuid,
    pub transfer_id: Uuid,
    pub file_id: Uuid,
    pub job_digest: [u8; 32],
    pub phase: TaskPhase,
    pub planned_bytes: u64,
    pub encoded_bytes: Option<u64>,
    pub peer_reported_coverage_bytes: Option<u64>,
    pub peer_reported_committed_bytes: Option<u64>,
    pub peer_observation: Option<HistoricalPeerObservation>,
    pub failure: Option<TaskFailure>,
    pub remote_cleanup_confirmed: bool,
    pub remote_ack_delivery: RemoteAckDelivery,
    pub revision: u64,
}

/// A serialized copy of an authenticated source observation. It is historical
/// evidence only; there is intentionally no conversion into PeerCommitObservation.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HistoricalPeerObservation {
    pub job_digest: [u8; 32],
    pub binding: super::protocol::Binding,
    pub receipt: super::control::Receipt,
}

/// A descriptive report accepted from a target during one authenticated
/// HistorySession. It is historical provenance only and cannot recreate a
/// live peer observation, CommitAck, lease, or target capability.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SourceRemoteHistoryReport {
    pub(crate) version: u16,
    pub(crate) request_id: Uuid,
    pub(crate) wire_request_id: Uuid,
    pub(crate) source_scope: Uuid,
    pub(crate) target_scope: Uuid,
    pub(crate) transfer_id: Uuid,
    pub(crate) file_id: Uuid,
    pub(crate) job_key: JobKey,
    pub(crate) job_digest: [u8; 32],
    pub(crate) target_history: LocalTargetHistory,
    pub(crate) result_digest: [u8; 32],
    pub(crate) revision: u64,
}

pub struct SourceTaskJournal {
    db: Mutex<FencedConnection>,
}

impl SourceTaskJournal {
    /// Open an existing private SQLite file under the native owner fence.
    /// Configuration never creates this file implicitly.
    pub fn open(path: &Path) -> Result<Self> {
        let db = OwnerFence::acquire(path)?.open_connection()?;
        let meta_exists: bool = db.connection.query_row("SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='ferroc_source_task_meta_v1')", [], |r|r.get(0))?;
        if meta_exists {
            verify_request_schema(&db.connection)?;
        }
        db.connection.execute_batch(
            "CREATE TABLE IF NOT EXISTS ferroc_source_task_meta_v1 (
                 id INTEGER PRIMARY KEY CHECK (id = 1),
                 schema_version INTEGER NOT NULL
             );
             CREATE TABLE IF NOT EXISTS ferroc_source_tasks_v1 (
                 task_id BLOB PRIMARY KEY NOT NULL,
                 transfer_id BLOB NOT NULL,
                 file_id BLOB NOT NULL,
                 job_digest BLOB NOT NULL,
                 revision INTEGER NOT NULL,
                 body BLOB NOT NULL,
                 body_sha256 BLOB NOT NULL
             );
             CREATE INDEX IF NOT EXISTS ferroc_source_tasks_job_idx
                 ON ferroc_source_tasks_v1(transfer_id, file_id);
             CREATE TABLE IF NOT EXISTS ferroc_source_remote_history_v1 (
                 request_id BLOB PRIMARY KEY NOT NULL,
                 transfer_id BLOB NOT NULL,
                 file_id BLOB NOT NULL,
                 job_digest BLOB NOT NULL,
                 revision INTEGER NOT NULL,
                 body BLOB NOT NULL,
                 body_sha256 BLOB NOT NULL
             );
             CREATE INDEX IF NOT EXISTS ferroc_source_remote_history_job_idx
                 ON ferroc_source_remote_history_v1(transfer_id, file_id);
             CREATE TABLE IF NOT EXISTS ferroc_source_recoveries_v1 (
                 lineage_id BLOB NOT NULL,
                 generation INTEGER NOT NULL,
                 revision INTEGER NOT NULL,
                 body BLOB NOT NULL,
                 body_sha256 BLOB NOT NULL,
                 PRIMARY KEY(lineage_id, generation)
             );",
        )?;
        let version: Option<i64> = db
            .connection
            .query_row(
                "SELECT schema_version FROM ferroc_source_task_meta_v1 WHERE id=1",
                [],
                |row| row.get(0),
            )
            .optional()?;
        match version {
            None => {
                db.connection.execute(
                    "INSERT INTO ferroc_source_task_meta_v1(id, schema_version) VALUES(1, ?1)",
                    [SCHEMA_VERSION],
                )?;
            }
            Some(found) => ensure!(
                found == SCHEMA_VERSION || found == REQUEST_SCHEMA,
                "unsupported source task journal schema"
            ),
        }
        verify_request_schema(&db.connection)?;
        db.fence.check_connection(&db.connection)?;
        Ok(Self { db: Mutex::new(db) })
    }

    pub(crate) fn record(&self, snapshot: &TaskSnapshot, job_digest: [u8; 32]) -> Result<()> {
        let mut db = self
            .db
            .lock()
            .map_err(|_| anyhow::anyhow!("source task journal poisoned"))?;
        db.fence.check_connection(&db.connection)?;
        let existing: Option<StoredTaskIdentity> = db
            .connection
            .query_row(
                "SELECT transfer_id, file_id, job_digest, revision FROM ferroc_source_tasks_v1 WHERE task_id=?1",
                [snapshot.id.as_bytes().as_slice()],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )
            .optional()?;
        let revision = match existing {
            Some((transfer_id, file_id, stored_digest, revision)) => {
                ensure!(
                    transfer_id == snapshot.transfer_id.as_bytes(),
                    "source task transfer id changed"
                );
                ensure!(
                    file_id == snapshot.file_id.as_bytes(),
                    "source task file id changed"
                );
                ensure!(
                    stored_digest == job_digest,
                    "source task job digest changed"
                );
                u64::try_from(revision).context("source task revision overflow")? + 1
            }
            None => 1,
        };
        let history = SourceTaskHistory {
            task_id: snapshot.id,
            transfer_id: snapshot.transfer_id,
            file_id: snapshot.file_id,
            job_digest,
            phase: snapshot.phase,
            planned_bytes: snapshot.planned_bytes,
            encoded_bytes: snapshot.encoded_bytes,
            peer_reported_coverage_bytes: snapshot.peer_reported_coverage_bytes,
            peer_reported_committed_bytes: snapshot.peer_reported_committed_bytes,
            peer_observation: snapshot.peer_observation.as_ref().map(|observation| {
                HistoricalPeerObservation {
                    job_digest: observation.job_digest(),
                    binding: observation.binding().clone(),
                    receipt: observation.receipt().clone(),
                }
            }),
            failure: snapshot.failure,
            remote_cleanup_confirmed: snapshot.remote_cleanup_confirmed,
            remote_ack_delivery: RemoteAckDelivery::Unknown,
            revision,
        };
        let body = serde_json::to_vec(&history)?;
        ensure!(
            body.len() <= MAX_BODY_BYTES,
            "source task history exceeds limit"
        );
        let body_sha256 = Sha256::digest(&body);
        let tx = db.connection.transaction()?;
        tx.execute(
            "INSERT INTO ferroc_source_tasks_v1(task_id, transfer_id, file_id, job_digest, revision, body, body_sha256)
             VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT(task_id) DO UPDATE SET
                 transfer_id=excluded.transfer_id,
                 file_id=excluded.file_id,
                 job_digest=excluded.job_digest,
                 revision=excluded.revision,
                 body=excluded.body,
                 body_sha256=excluded.body_sha256",
            rusqlite::params![
                snapshot.id.as_bytes().as_slice(),
                snapshot.transfer_id.as_bytes().as_slice(),
                snapshot.file_id.as_bytes().as_slice(),
                job_digest.as_slice(),
                i64::try_from(revision).context("source task revision too large")?,
                &body,
                body_sha256.as_slice(),
            ],
        )?;
        tx.commit()?;
        db.fence.check_connection(&db.connection)?;
        Ok(())
    }

    fn validate_recovery_input(input: &SourceRecoveryInput) -> Result<()> {
        ensure!(
            !input.lineage_id.is_nil(),
            "source recovery lineage id is nil"
        );
        ensure!(input.generation > 0, "source recovery generation is zero");
        ensure!(
            input.generation <= i64::MAX as u64,
            "source recovery generation too large"
        );
        ensure!(
            input.old_job_digest != input.new_job_digest,
            "source recovery reuses the old job"
        );
        ensure!(
            !input.old_transfer_id.is_nil() && !input.new_transfer_id.is_nil(),
            "source recovery transfer id is nil"
        );
        ensure!(
            !input.old_file_id.is_nil() && !input.new_file_id.is_nil(),
            "source recovery file id is nil"
        );
        ensure!(
            !input.old_idempotency_key.is_empty() && !input.new_idempotency_key.is_empty(),
            "source recovery idempotency key is empty"
        );
        ensure!(
            input.old_transfer_id != input.new_transfer_id
                && input.old_file_id != input.new_file_id
                && input.old_idempotency_key != input.new_idempotency_key,
            "source recovery reuses old job identities"
        );
        super::recovery_proposal::validate_operation_keys(
            &input.old_idempotency_key,
            &input.new_idempotency_key,
            input.lineage_id,
            input.generation,
        )?;
        Ok(())
    }

    fn recovery_body(
        input: &SourceRecoveryInput,
        phase: SourceRecoveryPhase,
        revision: u64,
    ) -> Result<(SourceRecoveryHistory, Vec<u8>, [u8; 32])> {
        let history = SourceRecoveryHistory {
            lineage_id: input.lineage_id,
            generation: input.generation,
            old_job_digest: input.old_job_digest,
            old_transfer_id: input.old_transfer_id,
            old_file_id: input.old_file_id,
            old_idempotency_key: input.old_idempotency_key.clone(),
            new_job_digest: input.new_job_digest,
            new_transfer_id: input.new_transfer_id,
            new_file_id: input.new_file_id,
            new_idempotency_key: input.new_idempotency_key.clone(),
            checkpoint_bytes: input.checkpoint_bytes,
            checkpoint_sha256: input.checkpoint_sha256,
            condition_digest: input.condition_digest,
            phase,
            revision,
        };
        let body = serde_json::to_vec(&history)?;
        ensure!(
            body.len() <= MAX_BODY_BYTES,
            "source recovery history exceeds limit"
        );
        let body_sha256 = Sha256::digest(&body).into();
        Ok((history, body, body_sha256))
    }

    fn recovery_row(
        lineage_id: Uuid,
        generation: u64,
        row: StoredRecoveryRow,
    ) -> Result<SourceRecoveryHistory> {
        let (body, body_sha256, revision) = row;
        ensure!(
            body.len() <= MAX_BODY_BYTES,
            "source recovery history body too large"
        );
        ensure!(
            Sha256::digest(&body).as_slice() == body_sha256,
            "source recovery history digest mismatch"
        );
        let history: SourceRecoveryHistory =
            serde_json::from_slice(&body).context("invalid source recovery history")?;
        ensure!(
            history.lineage_id == lineage_id && history.generation == generation,
            "source recovery history key mismatch"
        );
        ensure!(
            history.revision
                == u64::try_from(revision).context("source recovery revision invalid")?,
            "source recovery revision mismatch"
        );
        Ok(history)
    }

    fn ensure_recovery_identity(
        input: &SourceRecoveryInput,
        history: &SourceRecoveryHistory,
    ) -> Result<()> {
        ensure!(
            history.lineage_id == input.lineage_id
                && history.generation == input.generation
                && history.old_job_digest == input.old_job_digest
                && history.old_transfer_id == input.old_transfer_id
                && history.old_file_id == input.old_file_id
                && history.old_idempotency_key == input.old_idempotency_key
                && history.new_job_digest == input.new_job_digest
                && history.new_transfer_id == input.new_transfer_id
                && history.new_file_id == input.new_file_id
                && history.new_idempotency_key == input.new_idempotency_key
                && history.checkpoint_bytes == input.checkpoint_bytes
                && history.checkpoint_sha256 == input.checkpoint_sha256
                && history.condition_digest == input.condition_digest,
            "source recovery identity changed"
        );
        Ok(())
    }

    fn verify_recovery_write(
        conn: &Connection,
        history: &SourceRecoveryHistory,
        body: &[u8],
        hash: &[u8],
    ) -> Result<()> {
        let matches: bool = conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM ferroc_source_recoveries_v1
             WHERE lineage_id=?1 AND generation=?2 AND revision=?3 AND body=?4 AND body_sha256=?5)",
            rusqlite::params![
                history.lineage_id.as_bytes().as_slice(),
                i64::try_from(history.generation)?,
                i64::try_from(history.revision)?,
                body,
                hash,
            ],
            |r| r.get(0),
        )?;
        ensure!(matches, "source recovery write readback mismatch");
        Ok(())
    }

    // The existing schemas store identities in hash-checked row bodies. Bound both
    // row count and allocation, and refuse rather than truncate on exhaustion.
    fn check_recovery_identity_reuse(conn: &Connection, input: &SourceRecoveryInput) -> Result<()> {
        let old = RecoveryJobIdentity {
            digest: input.old_job_digest,
            keys: (input.old_transfer_id, input.old_file_id),
        };
        let new = RecoveryJobIdentity {
            digest: input.new_job_digest,
            keys: (input.new_transfer_id, input.new_file_id),
        };
        let mut stmt = conn.prepare(
            "SELECT CASE WHEN length(lineage_id)=16 THEN lineage_id END,generation,
             CASE WHEN length(body)<=32768 THEN body END,
             CASE WHEN length(body_sha256)=32 THEN body_sha256 END,revision
             FROM ferroc_source_recoveries_v1 LIMIT ?1",
        )?;
        let mut rows = stmt.query([MAX_RECOVERY_ROWS])?;
        let mut count = 0;
        while let Some(row) = rows.next()? {
            count += 1;
            let lineage = Uuid::from_slice(row.get_ref(0)?.as_blob()?)?;
            let generation = u64::try_from(row.get::<_, i64>(1)?)?;
            let history =
                Self::recovery_row(lineage, generation, (row.get(2)?, row.get(3)?, row.get(4)?))?;
            ensure!(
                !lineage.is_nil() && generation > 0 && history.revision > 0,
                "source recovery identity history invalid"
            );
            let used = [
                RecoveryJobIdentity {
                    digest: history.old_job_digest,
                    keys: (history.old_transfer_id, history.old_file_id),
                },
                RecoveryJobIdentity {
                    digest: history.new_job_digest,
                    keys: (history.new_transfer_id, history.new_file_id),
                },
            ];
            ensure!(
                !used.iter().any(
                    |&id| new.overlaps(id) || (lineage != input.lineage_id && old.overlaps(id))
                ),
                "source recovery job identity already recorded"
            );
        }
        ensure!(
            count < MAX_RECOVERY_ROWS,
            "source recovery journal capacity exhausted; no history evicted"
        );
        Ok(())
    }

    /// Read the latest indexed lineage row; an unused older generation is not
    /// an invitation to fork history after a later row already exists.
    fn previous_recovery(
        conn: &Connection,
        input: &SourceRecoveryInput,
    ) -> Result<Option<SourceRecoveryHistory>> {
        let row: Option<StoredRecoveryHead> = conn
            .query_row(
                "SELECT generation,
                 CASE WHEN length(body)<=32768 THEN body END,
                 CASE WHEN length(body_sha256)=32 THEN body_sha256 END,revision
                 FROM ferroc_source_recoveries_v1
             WHERE lineage_id=?1 ORDER BY generation DESC LIMIT 1",
                [input.lineage_id.as_bytes().as_slice()],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )
            .optional()?;
        let Some((generation, body, digest, revision)) = row else {
            ensure!(
                input.generation == 1,
                "source recovery generation skips history"
            );
            return Ok(None);
        };
        let generation =
            u64::try_from(generation).context("invalid source recovery tail generation")?;
        ensure!(generation > 0, "invalid source recovery tail generation");
        let previous = Self::recovery_row(input.lineage_id, generation, (body, digest, revision))?;
        ensure!(
            input.generation
                == generation
                    .checked_add(1)
                    .context("source recovery generation overflow")?,
            "source recovery generation already recorded or not next"
        );
        previous.phase.ensure_successor_allowed()?;
        ensure!(
            input.old_job_digest == previous.new_job_digest
                && input.old_transfer_id == previous.new_transfer_id
                && input.old_file_id == previous.new_file_id
                && input.old_idempotency_key == previous.new_idempotency_key
                && input.new_job_digest != previous.new_job_digest
                && input.new_transfer_id != previous.new_transfer_id
                && input.new_file_id != previous.new_file_id
                && input.new_idempotency_key != previous.new_idempotency_key
                && input.checkpoint_bytes >= previous.checkpoint_bytes,
            "source recovery generation is not a continuation"
        );
        if input.checkpoint_bytes == previous.checkpoint_bytes {
            ensure!(
                input.checkpoint_sha256 == previous.checkpoint_sha256,
                "source recovery checkpoint changed at the same offset"
            );
        }
        Ok(Some(previous))
    }

    /// Read-only local eligibility check before registering an MCP task. It
    /// neither consumes a generation nor installs any recovery authority.
    pub(crate) fn check_recovery_start(&self, input: &SourceRecoveryInput) -> Result<()> {
        Self::validate_recovery_input(input)?;
        let db = self
            .db
            .lock()
            .map_err(|_| anyhow::anyhow!("source task journal poisoned"))?;
        db.fence.check_connection(&db.connection)?;
        let tx = db.connection.unchecked_transaction()?;
        Self::previous_recovery(&tx, input)?;
        Self::check_recovery_identity_reuse(&tx, input)?;
        tx.commit()?;
        db.fence.check_connection(&db.connection)?;
        Ok(())
    }

    /// Record one fresh generation under the same lock as the final tail
    /// check. The actual BOTH-proof owner is still required by the caller.
    pub(crate) fn begin_recovery(
        &self,
        input: &SourceRecoveryInput,
    ) -> Result<SourceRecoveryHistory> {
        Self::validate_recovery_input(input)?;
        let mut db = self
            .db
            .lock()
            .map_err(|_| anyhow::anyhow!("source task journal poisoned"))?;
        db.fence.check_connection(&db.connection)?;
        let (history, body, body_sha256) =
            Self::recovery_body(input, SourceRecoveryPhase::Started, 1)?;
        let tx = db
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let previous_history = Self::previous_recovery(&tx, input)?;
        Self::check_recovery_identity_reuse(&tx, input)?;
        let handoff = if let Some(previous) =
            previous_history.filter(|history| history.phase == SourceRecoveryPhase::Started)
        {
            let revision = previous
                .revision
                .checked_add(1)
                .context("source recovery revision overflow")?;
            let mut interrupted = previous;
            interrupted.phase = SourceRecoveryPhase::Interrupted;
            interrupted.revision = revision;
            let previous_body = serde_json::to_vec(&interrupted)?;
            ensure!(
                previous_body.len() <= MAX_BODY_BYTES,
                "source recovery history exceeds limit"
            );
            let previous_sha256 = Sha256::digest(&previous_body);
            ensure!(
                tx.execute(
                    "UPDATE ferroc_source_recoveries_v1
                     SET revision=?1,body=?2,body_sha256=?3
                     WHERE lineage_id=?4 AND generation=?5",
                    rusqlite::params![
                        i64::try_from(revision).context("source recovery revision too large")?,
                        previous_body,
                        previous_sha256.as_slice(),
                        input.lineage_id.as_bytes().as_slice(),
                        i64::try_from(input.generation - 1)
                            .context("source recovery generation underflow")?
                    ],
                )? == 1,
                "source recovery crash handoff update lost"
            );
            Some((interrupted, previous_body, previous_sha256))
        } else {
            None
        };
        ensure!(
            tx.execute(
                "INSERT INTO ferroc_source_recoveries_v1(lineage_id,generation,revision,body,body_sha256)
                 VALUES(?1,?2,?3,?4,?5)",
                rusqlite::params![
                    input.lineage_id.as_bytes().as_slice(),
                    i64::try_from(input.generation).context("source recovery generation too large")?,
                    1i64,
                    body,
                    body_sha256.as_slice(),
                ],
            )? == 1,
            "source recovery generation insert lost"
        );
        // Confirm both rows after the final write, before either can commit.
        Self::verify_recovery_write(&tx, &history, &body, &body_sha256)?;
        if let Some((previous, body, hash)) = &handoff {
            Self::verify_recovery_write(&tx, previous, body, hash.as_slice())?;
        }
        tx.commit()?;
        db.fence.check_connection(&db.connection)?;
        Ok(history)
    }

    /// Record an explicit local cancel for a bound recovery step. If this step
    /// was not yet started, reserve it directly as `CancelledLocally` under the
    /// same checks; if `Started`, close it as `CancelledLocally`. Does not
    /// rewrite a completed, peer-stopped, interrupted or already-cancelled row
    /// and never claims peer state or cleanup.
    pub(crate) fn record_local_cancel(
        &self,
        input: &SourceRecoveryInput,
    ) -> Result<Option<SourceRecoveryHistory>> {
        Self::validate_recovery_input(input)?;
        ensure!(
            super::recovery_proposal::validate_operation_keys(
                &input.old_idempotency_key,
                &input.new_idempotency_key,
                input.lineage_id,
                input.generation,
            )?,
            "source cancel history requires a bound recovery operation"
        );
        let mut db = self
            .db
            .lock()
            .map_err(|_| anyhow::anyhow!("source task journal poisoned"))?;
        db.fence.check_connection(&db.connection)?;
        let tx = db
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let existing: Option<StoredRecoveryRow> = tx
            .query_row(
                "SELECT body,body_sha256,revision FROM ferroc_source_recoveries_v1
                 WHERE lineage_id=?1 AND generation=?2",
                rusqlite::params![
                    input.lineage_id.as_bytes().as_slice(),
                    i64::try_from(input.generation)
                        .context("source recovery generation too large")?,
                ],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .optional()?;
        if let Some(row) = existing {
            let current = Self::recovery_row(input.lineage_id, input.generation, row)?;
            Self::ensure_recovery_identity(input, &current)?;
            if current.phase != SourceRecoveryPhase::Started {
                tx.commit()?;
                db.fence.check_connection(&db.connection)?;
                return Ok(None);
            }
            let revision = current
                .revision
                .checked_add(1)
                .context("source recovery revision overflow")?;
            let (history, body, body_sha256) =
                Self::recovery_body(input, SourceRecoveryPhase::CancelledLocally, revision)?;
            ensure!(
                tx.execute(
                    "UPDATE ferroc_source_recoveries_v1 SET revision=?1,body=?2,body_sha256=?3
                     WHERE lineage_id=?4 AND generation=?5",
                    rusqlite::params![
                        i64::try_from(revision).context("source recovery revision too large")?,
                        body,
                        body_sha256.as_slice(),
                        input.lineage_id.as_bytes().as_slice(),
                        i64::try_from(input.generation)
                            .context("source recovery generation too large")?,
                    ],
                )? == 1,
                "source recovery cancel update lost"
            );
            Self::verify_recovery_write(&tx, &history, &body, &body_sha256)?;
            tx.commit()?;
            db.fence.check_connection(&db.connection)?;
            return Ok(Some(history));
        }
        let previous_history = Self::previous_recovery(&tx, input)?;
        Self::check_recovery_identity_reuse(&tx, input)?;
        let handoff = if let Some(previous) =
            previous_history.filter(|history| history.phase == SourceRecoveryPhase::Started)
        {
            let revision = previous
                .revision
                .checked_add(1)
                .context("source recovery revision overflow")?;
            let mut interrupted = previous;
            interrupted.phase = SourceRecoveryPhase::Interrupted;
            interrupted.revision = revision;
            let previous_body = serde_json::to_vec(&interrupted)?;
            ensure!(
                previous_body.len() <= MAX_BODY_BYTES,
                "source recovery history exceeds limit"
            );
            let previous_sha256 = Sha256::digest(&previous_body);
            ensure!(
                tx.execute(
                    "UPDATE ferroc_source_recoveries_v1
                     SET revision=?1,body=?2,body_sha256=?3
                     WHERE lineage_id=?4 AND generation=?5",
                    rusqlite::params![
                        i64::try_from(revision).context("source recovery revision too large")?,
                        previous_body,
                        previous_sha256.as_slice(),
                        input.lineage_id.as_bytes().as_slice(),
                        i64::try_from(input.generation - 1)
                            .context("source recovery generation underflow")?,
                    ],
                )? == 1,
                "source recovery crash handoff update lost"
            );
            Some((interrupted, previous_body, previous_sha256))
        } else {
            None
        };
        let (history, body, body_sha256) =
            Self::recovery_body(input, SourceRecoveryPhase::CancelledLocally, 1)?;
        ensure!(
            tx.execute(
                "INSERT INTO ferroc_source_recoveries_v1(lineage_id,generation,revision,body,body_sha256)
                 VALUES(?1,?2,?3,?4,?5)",
                rusqlite::params![
                    input.lineage_id.as_bytes().as_slice(),
                    i64::try_from(input.generation).context("source recovery generation too large")?,
                    1i64,
                    body,
                    body_sha256.as_slice(),
                ],
            )? == 1,
            "source recovery cancel insert lost"
        );
        Self::verify_recovery_write(&tx, &history, &body, &body_sha256)?;
        if let Some((previous, body, hash)) = &handoff {
            Self::verify_recovery_write(&tx, previous, body, hash.as_slice())?;
        }
        tx.commit()?;
        db.fence.check_connection(&db.connection)?;
        Ok(Some(history))
    }

    /// Close only the matching Started generation. This is a historical source
    /// observation, never a target receipt or remote cleanup confirmation.
    pub(crate) fn finish_recovery(
        &self,
        input: &SourceRecoveryInput,
        phase: SourceRecoveryPhase,
    ) -> Result<SourceRecoveryHistory> {
        Self::validate_recovery_input(input)?;
        ensure!(
            matches!(
                phase,
                SourceRecoveryPhase::Interrupted
                    | SourceRecoveryPhase::PeerReportedCompleted
                    | SourceRecoveryPhase::PeerReportedStoppedRetained
                    | SourceRecoveryPhase::CancelledLocally
            ),
            "invalid source recovery terminal phase"
        );
        if matches!(
            phase,
            SourceRecoveryPhase::PeerReportedStoppedRetained
                | SourceRecoveryPhase::CancelledLocally
        ) {
            ensure!(
                super::recovery_proposal::validate_operation_keys(
                    &input.old_idempotency_key,
                    &input.new_idempotency_key,
                    input.lineage_id,
                    input.generation,
                )?,
                "source stop history requires a bound recovery operation"
            );
        }
        let mut db = self
            .db
            .lock()
            .map_err(|_| anyhow::anyhow!("source task journal poisoned"))?;
        db.fence.check_connection(&db.connection)?;
        let tx = db
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let row: StoredRecoveryRow = tx
            .query_row(
                "SELECT body,body_sha256,revision FROM ferroc_source_recoveries_v1
                 WHERE lineage_id=?1 AND generation=?2",
                rusqlite::params![
                    input.lineage_id.as_bytes().as_slice(),
                    input.generation as i64
                ],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .context("source recovery generation missing")?;
        let current = Self::recovery_row(input.lineage_id, input.generation, row)?;
        Self::ensure_recovery_identity(input, &current)?;
        ensure!(
            current.phase.can_finish_as(phase),
            "source recovery generation already finished"
        );
        let revision = current
            .revision
            .checked_add(1)
            .context("source recovery revision overflow")?;
        let (history, body, body_sha256) = Self::recovery_body(input, phase, revision)?;
        ensure!(
            tx.execute(
                "UPDATE ferroc_source_recoveries_v1 SET revision=?1,body=?2,body_sha256=?3
                 WHERE lineage_id=?4 AND generation=?5",
                rusqlite::params![
                    i64::try_from(revision).context("source recovery revision too large")?,
                    body,
                    body_sha256.as_slice(),
                    input.lineage_id.as_bytes().as_slice(),
                    i64::try_from(input.generation)
                        .context("source recovery generation too large")?
                ],
            )? == 1,
            "source recovery terminal update lost"
        );
        Self::verify_recovery_write(&tx, &history, &body, &body_sha256)?;
        tx.commit()?;
        db.fence.check_connection(&db.connection)?;
        Ok(history)
    }

    #[cfg(test)]
    pub(crate) fn get_recovery(
        &self,
        lineage_id: Uuid,
        generation: u64,
    ) -> Result<Option<SourceRecoveryHistory>> {
        ensure!(!lineage_id.is_nil(), "source recovery lineage id is nil");
        ensure!(generation > 0, "source recovery generation is zero");
        let db = self
            .db
            .lock()
            .map_err(|_| anyhow::anyhow!("source task journal poisoned"))?;
        db.fence.check_connection(&db.connection)?;
        let row: Option<StoredRecoveryRow> = db
            .connection
            .query_row(
                "SELECT body,body_sha256,revision FROM ferroc_source_recoveries_v1
                 WHERE lineage_id=?1 AND generation=?2",
                rusqlite::params![lineage_id.as_bytes().as_slice(), generation as i64],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .optional()?;
        row.map(|row| Self::recovery_row(lineage_id, generation, row))
            .transpose()
    }

    fn decode_task_row(task_id: Uuid, row: StoredTaskRow) -> Result<SourceTaskHistory> {
        let (transfer_id, file_id, job_digest, body, body_sha256, revision) = row;
        ensure!(
            body.len() <= MAX_BODY_BYTES,
            "source task history body too large"
        );
        ensure!(
            Sha256::digest(&body).as_slice() == body_sha256,
            "source task history digest mismatch"
        );
        let history: SourceTaskHistory =
            serde_json::from_slice(&body).context("invalid source task history")?;
        ensure!(
            history.task_id == task_id,
            "source task history id mismatch"
        );
        ensure!(
            transfer_id == history.transfer_id.as_bytes(),
            "source task transfer column mismatch"
        );
        ensure!(
            file_id == history.file_id.as_bytes(),
            "source task file column mismatch"
        );
        ensure!(
            job_digest == history.job_digest,
            "source task digest column mismatch"
        );
        ensure!(
            history.revision == u64::try_from(revision).context("source task revision invalid")?,
            "source task revision mismatch"
        );
        Ok(history)
    }

    pub(crate) fn get(&self, task_id: Uuid) -> Result<Option<SourceTaskHistory>> {
        let db = self
            .db
            .lock()
            .map_err(|_| anyhow::anyhow!("source task journal poisoned"))?;
        db.fence.check_connection(&db.connection)?;
        let row: Option<StoredTaskRow> = db
            .connection
            .query_row(
                "SELECT transfer_id, file_id, job_digest, body, body_sha256, revision
                 FROM ferroc_source_tasks_v1 WHERE task_id=?1",
                [task_id.as_bytes().as_slice()],
                |row| {
                    Ok((
                        row.get(0)?,
                        row.get(1)?,
                        row.get(2)?,
                        row.get(3)?,
                        row.get(4)?,
                        row.get(5)?,
                    ))
                },
            )
            .optional()?;
        let Some(row) = row else {
            return Ok(None);
        };
        let history = Self::decode_task_row(task_id, row)?;
        db.fence.check_connection(&db.connection)?;
        Ok(Some(history))
    }

    /// Read one source history record by stable job identifiers. A repeated
    /// `(transfer_id,file_id)` pair is an ambiguity, never a reason to choose
    /// one historical task arbitrarily.
    pub(crate) fn get_by_job(
        &self,
        transfer_id: Uuid,
        file_id: Uuid,
    ) -> Result<Option<SourceTaskHistory>> {
        ensure!(
            !transfer_id.is_nil() && !file_id.is_nil(),
            "source task job id is nil"
        );
        let db = self
            .db
            .lock()
            .map_err(|_| anyhow::anyhow!("source task journal poisoned"))?;
        db.fence.check_connection(&db.connection)?;
        let row: Option<StoredTaskMatchRow> = {
            let mut statement = db.connection.prepare(
                "SELECT task_id, transfer_id, file_id, job_digest, body, body_sha256, revision
                 FROM ferroc_source_tasks_v1
                 WHERE transfer_id=?1 AND file_id=?2
                 LIMIT 2",
            )?;
            let mut rows = statement.query(rusqlite::params![
                transfer_id.as_bytes().as_slice(),
                file_id.as_bytes().as_slice(),
            ])?;
            let first = rows
                .next()?
                .map(|row| -> rusqlite::Result<StoredTaskMatchRow> {
                    Ok((
                        row.get(0)?,
                        row.get(1)?,
                        row.get(2)?,
                        row.get(3)?,
                        row.get(4)?,
                        row.get(5)?,
                        row.get(6)?,
                    ))
                })
                .transpose()?;
            if first.is_some() {
                ensure!(rows.next()?.is_none(), "source task job key is ambiguous");
            }
            first
        };
        let Some((task_id, transfer_column, file_column, job_digest, body, body_sha256, revision)) =
            row
        else {
            return Ok(None);
        };
        let task_id = Uuid::from_slice(&task_id).context("source task id column invalid")?;
        let history = Self::decode_task_row(
            task_id,
            (
                transfer_column,
                file_column,
                job_digest,
                body,
                body_sha256,
                revision,
            ),
        )?;
        ensure!(
            history.transfer_id == transfer_id && history.file_id == file_id,
            "source task job key mismatch"
        );
        db.fence.check_connection(&db.connection)?;
        Ok(Some(history))
    }

    fn decode_remote_history_row(
        request_id: Uuid,
        row: StoredRemoteHistoryRow,
    ) -> Result<SourceRemoteHistoryReport> {
        let (transfer_id, file_id, job_digest, body, body_sha256, revision) = row;
        ensure!(
            body.len() <= MAX_BODY_BYTES,
            "source remote history report body too large"
        );
        ensure!(
            Sha256::digest(&body).as_slice() == body_sha256,
            "source remote history report digest mismatch"
        );
        let report: SourceRemoteHistoryReport =
            serde_json::from_slice(&body).context("invalid source remote history report")?;
        ensure!(
            report.version == 1
                && report.request_id == request_id
                && transfer_id == report.transfer_id.as_bytes()
                && file_id == report.file_id.as_bytes()
                && job_digest == report.job_digest
                && report.revision
                    == u64::try_from(revision).context("source remote history revision invalid")?,
            "source remote history report columns do not match body"
        );
        ensure!(
            report.job_key.transfer_id() == report.transfer_id
                && report.job_key.file_id() == report.file_id
                && report.target_history.job_key() == &report.job_key
                && report.target_history.job_digest() == report.job_digest
                && report.target_history.remote_ack_delivery() == RemoteAckDelivery::Unknown
                && report.result_digest != [0; 32]
                && !report.wire_request_id.is_nil()
                && !report.source_scope.is_nil()
                && !report.target_scope.is_nil(),
            "source remote history report semantics invalid"
        );
        Ok(report)
    }

    pub(crate) fn record_remote_history_report(
        &self,
        report: &SourceRemoteHistoryReport,
    ) -> Result<SourceRemoteHistoryReport> {
        ensure!(
            report.version == 1,
            "unsupported source remote history version"
        );
        ensure!(
            !report.request_id.is_nil()
                && !report.source_scope.is_nil()
                && !report.target_scope.is_nil()
                && report.result_digest != [0; 32]
                && !report.wire_request_id.is_nil()
                && report.job_key.transfer_id() == report.transfer_id
                && report.job_key.file_id() == report.file_id
                && report.target_history.job_key() == &report.job_key
                && report.target_history.job_digest() == report.job_digest
                && report.target_history.remote_ack_delivery() == RemoteAckDelivery::Unknown,
            "source remote history report semantics invalid"
        );
        let body = serde_json::to_vec(report)?;
        ensure!(
            body.len() <= MAX_BODY_BYTES,
            "source remote history report exceeds limit"
        );
        let body_sha256 = Sha256::digest(&body);
        let mut db = self
            .db
            .lock()
            .map_err(|_| anyhow::anyhow!("source task journal poisoned"))?;
        db.fence.check_connection(&db.connection)?;
        let existing: Option<StoredRemoteHistoryRow> = db
            .connection
            .query_row(
                "SELECT transfer_id,file_id,job_digest,body,body_sha256,revision
                 FROM ferroc_source_remote_history_v1 WHERE request_id=?1",
                [report.request_id.as_bytes().as_slice()],
                |row| {
                    Ok((
                        row.get(0)?,
                        row.get(1)?,
                        row.get(2)?,
                        row.get(3)?,
                        row.get(4)?,
                        row.get(5)?,
                    ))
                },
            )
            .optional()?;
        if let Some(row) = existing {
            let stored = Self::decode_remote_history_row(report.request_id, row)?;
            ensure!(
                stored == *report,
                "source remote history request already has a different result"
            );
            return Ok(stored);
        }
        let tx = db.connection.transaction()?;
        Self::check_request_report(&tx, report)?;
        tx.execute(
            "INSERT INTO ferroc_source_remote_history_v1
             (request_id,transfer_id,file_id,job_digest,revision,body,body_sha256)
             VALUES(?1,?2,?3,?4,?5,?6,?7)",
            rusqlite::params![
                report.request_id.as_bytes().as_slice(),
                report.transfer_id.as_bytes().as_slice(),
                report.file_id.as_bytes().as_slice(),
                report.job_digest.as_slice(),
                i64::try_from(report.revision)
                    .context("source remote history revision too large")?,
                &body,
                body_sha256.as_slice(),
            ],
        )?;
        tx.commit()?;
        db.fence.check_connection(&db.connection)?;
        Ok(report.clone())
    }

    pub fn get_remote_history_report(
        &self,
        request_id: Uuid,
    ) -> Result<Option<SourceRemoteHistoryReport>> {
        ensure!(
            !request_id.is_nil(),
            "source remote history request id is nil"
        );
        let db = self
            .db
            .lock()
            .map_err(|_| anyhow::anyhow!("source task journal poisoned"))?;
        db.fence.check_connection(&db.connection)?;
        let row: Option<StoredRemoteHistoryRow> = db
            .connection
            .query_row(
                "SELECT transfer_id,file_id,job_digest,body,body_sha256,revision
                 FROM ferroc_source_remote_history_v1 WHERE request_id=?1",
                [request_id.as_bytes().as_slice()],
                |row| {
                    Ok((
                        row.get(0)?,
                        row.get(1)?,
                        row.get(2)?,
                        row.get(3)?,
                        row.get(4)?,
                        row.get(5)?,
                    ))
                },
            )
            .optional()?;
        let Some(row) = row else {
            return Ok(None);
        };
        let report = Self::decode_remote_history_row(request_id, row)?;
        db.fence.check_connection(&db.connection)?;
        Ok(Some(report))
    }

    pub fn get_remote_history_by_job(
        &self,
        transfer_id: Uuid,
        file_id: Uuid,
    ) -> Result<Vec<SourceRemoteHistoryReport>> {
        ensure!(
            !transfer_id.is_nil() && !file_id.is_nil(),
            "source remote history job id is nil"
        );
        let db = self
            .db
            .lock()
            .map_err(|_| anyhow::anyhow!("source task journal poisoned"))?;
        db.fence.check_connection(&db.connection)?;
        let mut statement = db.connection.prepare(
            "SELECT request_id,transfer_id,file_id,job_digest,body,body_sha256,revision
             FROM ferroc_source_remote_history_v1
             WHERE transfer_id=?1 AND file_id=?2 ORDER BY request_id LIMIT 65",
        )?;
        let rows = statement.query_map(
            rusqlite::params![
                transfer_id.as_bytes().as_slice(),
                file_id.as_bytes().as_slice()
            ],
            |row| -> rusqlite::Result<StoredRemoteHistoryIndexedRow> {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                    row.get(5)?,
                    row.get(6)?,
                ))
            },
        )?;
        let mut reports = Vec::new();
        for row in rows {
            let (request, transfer, file, digest, body, body_sha256, revision) = row?;
            let request_id = Uuid::from_slice(&request)
                .context("source remote history request column invalid")?;
            let report = Self::decode_remote_history_row(
                request_id,
                (transfer, file, digest, body, body_sha256, revision),
            )?;
            ensure!(
                report.transfer_id == transfer_id && report.file_id == file_id,
                "source remote history job index mismatch"
            );
            reports.push(report);
        }
        ensure!(
            reports.len() <= 64,
            "source remote history report limit exceeded"
        );
        db.fence.check_connection(&db.connection)?;
        Ok(reports)
    }
}

/// Real native-fence source eligibility for query-only approval. Never accepts a
/// caller's SourceTaskHistory as authority and never initializes/upgrades SQL.
pub(crate) fn read_existing_query_history(
    path: &Path,
    selector: super::history_query::HistoryTaskSelector,
) -> Result<(SourceTaskHistory, SourceDatabaseBinding)> {
    let db = OwnerFence::acquire(path)?.open_observation_connection()?;
    let history = read_query_history(&db, selector)?;
    Ok((history, SourceDatabaseBinding::from_db(&db)?))
}
impl SourceTaskJournal {
    pub(crate) fn read_history_query_bound(
        &self,
        selector: super::history_query::HistoryTaskSelector,
    ) -> Result<(SourceTaskHistory, SourceDatabaseBinding)> {
        let db = self
            .db
            .lock()
            .map_err(|_| anyhow::anyhow!("source task journal poisoned"))?;
        let history = read_query_history(&db, selector)?;
        Ok((history, SourceDatabaseBinding::from_db(&db)?))
    }
    #[cfg(test)]
    pub(crate) fn history_query_busy_timeout_for_test(&self) -> Result<u64> {
        let db = self
            .db
            .lock()
            .map_err(|_| anyhow::anyhow!("source task journal poisoned"))?;
        Ok(db
            .connection
            .query_row("PRAGMA busy_timeout", [], |r| r.get(0))?)
    }
    #[cfg(test)]
    pub(crate) fn read_history_query(
        &self,
        selector: super::history_query::HistoryTaskSelector,
    ) -> Result<SourceTaskHistory> {
        let db = self
            .db
            .lock()
            .map_err(|_| anyhow::anyhow!("source task journal poisoned"))?;
        read_query_history(&db, selector)
    }
}
fn read_query_history(
    db: &FencedConnection,
    selector: super::history_query::HistoryTaskSelector,
) -> Result<SourceTaskHistory> {
    use super::history_query::HistoryTaskSelector;
    use rusqlite::types::Value;
    db.fence.check_connection(&db.connection)?;
    let previous: i64 = db
        .connection
        .query_row("PRAGMA busy_timeout", [], |r| r.get(0))?;
    let restore = std::time::Duration::from_millis(
        u64::try_from(previous).context("invalid source busy timeout")?,
    );
    db.connection.busy_timeout(std::time::Duration::ZERO)?;
    let result = (|| {
        let tx = db.connection.unchecked_transaction()?;
        let mut meta =
            tx.prepare("SELECT id,schema_version FROM ferroc_source_task_meta_v1 LIMIT 2")?;
        let versions = meta
            .query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        ensure!(
            versions == [(1, SCHEMA_VERSION)] || versions == [(1, REQUEST_SCHEMA)],
            "history query requires existing source schema2/3;no initialization or upgrade"
        );
        drop(meta);
        verify_request_schema(&tx)?;
        let (where_sql, args) = match selector {
            HistoryTaskSelector::Task(id) => {
                ensure!(!id.is_nil(), "nil query source task");
                ("task_id=?1", vec![Value::Blob(id.as_bytes().to_vec())])
            }
            HistoryTaskSelector::Job {
                transfer_id,
                file_id,
            } => {
                ensure!(
                    !transfer_id.is_nil() && !file_id.is_nil(),
                    "nil query source job"
                );
                (
                    "transfer_id=?1 AND file_id=?2",
                    vec![
                        Value::Blob(transfer_id.as_bytes().to_vec()),
                        Value::Blob(file_id.as_bytes().to_vec()),
                    ],
                )
            }
        };
        let sql = format!(
            "SELECT CASE WHEN length(task_id)=16 THEN task_id ELSE NULL END,CASE WHEN length(transfer_id)=16 THEN transfer_id ELSE NULL END,CASE WHEN length(file_id)=16 THEN file_id ELSE NULL END,CASE WHEN length(job_digest)=32 THEN job_digest ELSE NULL END,CASE WHEN length(body)<=32768 THEN body ELSE NULL END,CASE WHEN length(body_sha256)=32 THEN body_sha256 ELSE NULL END,revision FROM ferroc_source_tasks_v1 WHERE {where_sql} LIMIT 2"
        );
        let mut statement = tx.prepare(&sql)?;
        let rows = statement
            .query_map(
                rusqlite::params_from_iter(args.iter()),
                |r| -> rusqlite::Result<StoredTaskMatchRow> {
                    Ok((
                        r.get(0)?,
                        r.get(1)?,
                        r.get(2)?,
                        r.get(3)?,
                        r.get(4)?,
                        r.get(5)?,
                        r.get(6)?,
                    ))
                },
            )?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        ensure!(rows.len() == 1, "query source history missing/ambiguous");
        let (task, transfer, file, digest, body, hash, revision) =
            rows.into_iter().next().expect("one source query row");
        let task_id = Uuid::from_slice(&task).context("invalid query source task id")?;
        let history = SourceTaskJournal::decode_task_row(
            task_id,
            (transfer, file, digest, body, hash, revision),
        )?;
        match selector {
            HistoryTaskSelector::Task(id) => {
                ensure!(history.task_id == id, "query source task mismatch")
            }
            HistoryTaskSelector::Job {
                transfer_id,
                file_id,
            } => ensure!(
                history.transfer_id == transfer_id && history.file_id == file_id,
                "query source job mismatch"
            ),
        };
        drop(statement);
        tx.commit()?;
        db.fence.check_connection(&db.connection)?;
        Ok(history)
    })();
    let restored = db.connection.busy_timeout(restore);
    restored?;
    result
}

/// LOCAL untrusted target-description summary used only for selecting a
/// historical source generation. It carries no target observation authority.
pub(crate) struct SourceRecoverySelectionRequest {
    pub lineage_id: Uuid,
    pub job_digest: [u8; 32],
    pub transfer_id: Uuid,
    pub file_id: Uuid,
    pub idempotency_key: String,
    pub checkpoint_bytes: u64,
    pub checkpoint_sha256: [u8; 32],
    pub max_generations: usize,
}
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SourceRecoverySelection {
    pub lineage_id: Uuid,
    pub observed_generation: u64,
    pub observed_revision: u64,
    pub observed_phase: SourceRecoveryPhase,
    pub next_generation: u64,
    pub job_digest: [u8; 32],
    pub transfer_id: Uuid,
    pub file_id: Uuid,
    pub checkpoint_bytes: u64,
    pub checkpoint_sha256: [u8; 32],
    pub history_rows: usize,
    pub history_digest: [u8; 32],
}
fn verify_source_recovery_observation_schema(tx: &rusqlite::Transaction<'_>) -> Result<()> {
    let versions: Vec<(i64, i64)> = {
        let mut q = tx
            .prepare("SELECT id,schema_version FROM ferroc_source_task_meta_v1 LIMIT 2")
            .context("source observation requires existing schema2")?;
        q.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?
    };
    ensure!(
        versions == [(1, SCHEMA_VERSION)] || versions == [(1, REQUEST_SCHEMA)],
        "source observation requires existing schema2/3;no upgrade performed"
    );
    verify_request_schema(tx).map(|_| ())
}

/// Checks the specified lineage in an existing fenced source journal. Absence
/// here does not prove that the job never ran or that another lineage is absent.
pub(crate) fn preview_initial_source_recovery(
    path: &Path,
    input: &SourceRecoveryInput,
) -> Result<()> {
    SourceTaskJournal::validate_recovery_input(input)?;
    ensure!(
        input.generation == 1,
        "source bootstrap requires generation one"
    );
    let db = OwnerFence::acquire(path)?.open_observation_connection()?;
    db.fence.check_connection(&db.connection)?;
    let tx = db.connection.unchecked_transaction()?;
    verify_source_recovery_observation_schema(&tx)?;
    let recorded: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM ferroc_source_recoveries_v1 WHERE lineage_id=?1)",
        [input.lineage_id.as_bytes().as_slice()],
        |row| row.get(0),
    )?;
    ensure!(!recorded, "source bootstrap lineage already recorded");
    SourceTaskJournal::check_recovery_identity_reuse(&tx, input)?;
    tx.commit()?;

    db.fence.check_connection(&db.connection)
}
/// Opens an EXISTING source schema2 through a genuinely read-only SQLite
/// connection under the native fence. No DDL, migration, Started handoff or
/// implicit generation1 bootstrap. SQLite/fence sidecar bookkeeping may occur;
/// no database content, authorization or task liveness is changed.
pub(crate) fn select_existing_recovery_generation(
    path: &Path,
    request: &SourceRecoverySelectionRequest,
) -> Result<SourceRecoverySelection> {
    ensure!(
        !request.lineage_id.is_nil() && !request.transfer_id.is_nil() && !request.file_id.is_nil(),
        "source selection needs non-nil explicit identity"
    );
    ensure!(
        !request.idempotency_key.is_empty()
            && (1..=1024).contains(&request.max_generations)
            && request.checkpoint_bytes <= 1u64 << 30,
        "source selection limits invalid"
    );
    let db = OwnerFence::acquire(path)?.open_observation_connection()?;
    db.fence.check_connection(&db.connection)?;
    let tx = db.connection.unchecked_transaction()?;
    verify_source_recovery_observation_schema(&tx)?;
    let histories: Vec<(SourceRecoveryHistory, [u8; 32])> = {
        // SQL bounds the body BEFORE Row::get allocates a Rust Vec. Source is a
        // private local DB, but corrupt oversized blobs still must fail closed.
        let mut q = tx.prepare(
            "SELECT generation,
            CASE WHEN length(body)<=32768 THEN body ELSE NULL END,
            CASE WHEN length(body_sha256)=32 THEN body_sha256 ELSE NULL END,revision
            FROM ferroc_source_recoveries_v1 WHERE lineage_id=?1 ORDER BY generation LIMIT ?2",
        )?;
        let rows = q.query_map(
            rusqlite::params![
                request.lineage_id.as_bytes().as_slice(),
                (request.max_generations + 1) as i64
            ],
            |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, Vec<u8>>(1)?,
                    r.get::<_, Vec<u8>>(2)?,
                    r.get::<_, i64>(3)?,
                ))
            },
        )?;
        let mut out = Vec::new();
        for row in rows {
            let (generation, body, digest, revision) = row?;
            let generation =
                u64::try_from(generation).context("source observation generation invalid")?;
            let checksum: [u8; 32] = digest
                .as_slice()
                .try_into()
                .context("source observation digest length")?;
            let h = SourceTaskJournal::recovery_row(
                request.lineage_id,
                generation,
                (body, digest, revision),
            )?;
            ensure!(h.revision > 0, "source observation revision invalid");
            let identity = SourceRecoveryInput {
                lineage_id: h.lineage_id,
                generation: h.generation,
                old_job_digest: h.old_job_digest,
                old_transfer_id: h.old_transfer_id,
                old_file_id: h.old_file_id,
                old_idempotency_key: h.old_idempotency_key.clone(),
                new_job_digest: h.new_job_digest,
                new_transfer_id: h.new_transfer_id,
                new_file_id: h.new_file_id,
                new_idempotency_key: h.new_idempotency_key.clone(),
                checkpoint_bytes: h.checkpoint_bytes,
                checkpoint_sha256: h.checkpoint_sha256,
                condition_digest: h.condition_digest,
            };
            SourceTaskJournal::validate_recovery_input(&identity)?;
            out.push((h, checksum));
        }
        out
    };
    ensure!(
        !histories.is_empty(),
        "source lineage has no history;initial generation needs explicit bootstrap"
    );
    ensure!(
        histories.len() <= request.max_generations,
        "source lineage exceeds observation budget"
    );
    let mut hasher = Sha256::new();
    let mut previous: Option<&SourceRecoveryHistory> = None;
    for (index, (h, checksum)) in histories.iter().enumerate() {
        ensure!(
            h.generation == index as u64 + 1,
            "source lineage has a generation gap"
        );
        if let Some(p) = previous {
            ensure!(
                p.phase == SourceRecoveryPhase::Interrupted
                    && h.old_job_digest == p.new_job_digest
                    && h.old_transfer_id == p.new_transfer_id
                    && h.old_file_id == p.new_file_id
                    && h.old_idempotency_key == p.new_idempotency_key
                    && h.checkpoint_bytes >= p.checkpoint_bytes,
                "source lineage history is not a continuous interrupted chain"
            );
            ensure!(
                h.checkpoint_bytes != p.checkpoint_bytes
                    || h.checkpoint_sha256 == p.checkpoint_sha256,
                "source lineage checkpoint changed at same offset"
            );
        }
        hasher.update(h.generation.to_be_bytes());
        hasher.update(h.revision.to_be_bytes());
        hasher.update(checksum);
        previous = Some(h);
    }
    let head = &histories
        .last()
        .context("source lineage history missing")?
        .0;
    head.phase.ensure_successor_allowed()?;
    ensure!(
        head.new_job_digest == request.job_digest
            && head.new_transfer_id == request.transfer_id
            && head.new_file_id == request.file_id
            && head.new_idempotency_key == request.idempotency_key,
        "source selection job is not the recorded head"
    );
    ensure!(
        request.checkpoint_bytes >= head.checkpoint_bytes,
        "source selection checkpoint regresses"
    );
    ensure!(
        request.checkpoint_bytes != head.checkpoint_bytes
            || request.checkpoint_sha256 == head.checkpoint_sha256,
        "source selection checkpoint changed at same offset"
    );
    let next_generation = head
        .generation
        .checked_add(1)
        .filter(|g| *g <= i64::MAX as u64)
        .context("source selection generation overflow")?;
    let selection = SourceRecoverySelection {
        lineage_id: request.lineage_id,
        observed_generation: head.generation,
        observed_revision: head.revision,
        observed_phase: head.phase,
        next_generation,
        job_digest: request.job_digest,
        transfer_id: request.transfer_id,
        file_id: request.file_id,
        checkpoint_bytes: request.checkpoint_bytes,
        checkpoint_sha256: request.checkpoint_sha256,
        history_rows: histories.len(),
        history_digest: hasher.finalize().into(),
    };
    tx.commit()?;
    db.fence.check_connection(&db.connection)?;
    Ok(selection)
}

#[cfg(test)]
#[path = "source_task_journal_tests.rs"]
mod tests;

/// Bounded, existing-schema, READ_ONLY report read. Never creates a missing DB,
/// initializes a report table or contends on a live source writer's own fence.
pub(crate) fn read_existing_remote_reports(
    path: &Path,
    ids: &[Uuid],
) -> Result<Vec<SourceRemoteHistoryReport>> {
    ensure!(
        (1..=3).contains(&ids.len())
            && ids
                .iter()
                .enumerate()
                .all(|(i, id)| !id.is_nil() && !ids[..i].contains(id)),
        "invalid local history report selection"
    );
    let db = OwnerFence::acquire(path)?.open_observation_connection()?;
    db.fence.check_connection(&db.connection)?;
    let tx = db.connection.unchecked_transaction()?;
    let versions = {
        let mut q =
            tx.prepare("SELECT id,schema_version FROM ferroc_source_task_meta_v1 LIMIT 2")?;
        q.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?
    };
    ensure!(
        versions == [(1, SCHEMA_VERSION)] || versions == [(1, REQUEST_SCHEMA)],
        "history reports require existing source schema2/3"
    );
    verify_request_schema(&tx)?;
    let exists: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='ferroc_source_remote_history_v1')", [], |r| r.get(0))?;
    let mut reports = Vec::new();
    if exists {
        let mut q = tx.prepare("SELECT CASE WHEN length(transfer_id)=16 THEN transfer_id ELSE NULL END,CASE WHEN length(file_id)=16 THEN file_id ELSE NULL END,CASE WHEN length(job_digest)=32 THEN job_digest ELSE NULL END,CASE WHEN length(body)<=32768 THEN body ELSE NULL END,CASE WHEN length(body_sha256)=32 THEN body_sha256 ELSE NULL END,revision FROM ferroc_source_remote_history_v1 WHERE request_id=?1")?;
        for &id in ids {
            let row: Option<StoredRemoteHistoryRow> = q
                .query_row([id.as_bytes().as_slice()], |r| {
                    Ok((
                        r.get(0)?,
                        r.get(1)?,
                        r.get(2)?,
                        r.get(3)?,
                        r.get(4)?,
                        r.get(5)?,
                    ))
                })
                .optional()?;
            if let Some(row) = row {
                reports.push(SourceTaskJournal::decode_remote_history_row(id, row)?);
            }
        }
    }
    tx.commit()?;
    db.fence.check_connection(&db.connection)?;
    Ok(reports)
}
