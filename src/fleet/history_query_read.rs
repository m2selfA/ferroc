//! Original-object binding and existing-schema history reads for confirmed
//! query-only owners. No Host initialization, schema writes or file publication.
use super::super::{
    fence::{self, FenceDomain, OwnerFence},
    identity::open_private,
    journal::{JobKey, Journal, LocalTargetHistory},
};
use crate::runtime::Runtime;
use anyhow::{Context, Result, ensure};
use rusqlite::Connection;
use std::{
    fs::{self, File},
    path::{Path, PathBuf},
    time::Duration,
};

/// Native local object approval, not serializable metadata. The original File
/// and parent remain alive until this query ticket is consumed/dropped.
/// Linux handles do not prohibit external rename; all path checks are read
/// observations, not an immutable snapshot or a hostile-same-user sandbox.
pub(in crate::fleet) struct ApprovedDatabase {
    original_path: PathBuf,
    canonical: PathBuf,
    database: File,
    parent: File,
    database_id: String,
    parent_id: String,
}
impl ApprovedDatabase {
    pub(super) fn bind(runtime: &Runtime, path: &Path) -> Result<Self> {
        fence::local_path(path)?;
        // Reject unsafe final objects BEFORE canonicalization; policy and native
        // identity/ACL checks are separate. No SQLite or fence is opened here.
        let database = open_private(path, false)?;
        let database_id = fence::file_id(&database)?;
        let canonical = fs::canonicalize(path)?;
        ensure!(
            runtime
                .policy
                .resolve(path.to_str().context("history DB path invalid")?)?
                == canonical,
            "history DB policy changed"
        );
        let parent = open_private(
            canonical.parent().context("history DB parent missing")?,
            true,
        )?;
        let parent_id = fence::directory_id(&parent)?;
        let value = Self {
            original_path: path.to_owned(),
            canonical,
            database,
            parent,
            database_id,
            parent_id,
        };
        value.check(runtime)?;
        Ok(value)
    }
    pub(super) fn check(&self, runtime: &Runtime) -> Result<()> {
        ensure!(
            runtime.policy.resolve(
                self.original_path
                    .to_str()
                    .context("history DB path invalid")?
            )? == self.canonical,
            "history DB escaped approved policy/path"
        );
        self.check_objects()
    }
    fn check_objects(&self) -> Result<()> {
        ensure!(
            fence::file_id(&self.database)? == self.database_id
                && fence::file_id(&open_private(&self.original_path, false)?)? == self.database_id
                && fence::file_id(&open_private(&self.canonical, false)?)? == self.database_id,
            "history approved DB object changed"
        );
        ensure!(
            fs::canonicalize(&self.original_path)? == self.canonical,
            "history approved DB alias changed"
        );
        ensure!(
            fence::directory_id(&self.parent)? == self.parent_id
                && fence::directory_id(&open_private(
                    self.canonical
                        .parent()
                        .context("history DB parent missing")?,
                    true
                )?)? == self.parent_id,
            "history approved DB parent changed"
        );
        Ok(())
    }
    pub(in crate::fleet) fn check_connection(
        &self,
        connection: &Connection,
        fence: &FenceDomain,
    ) -> Result<()> {
        self.check_objects()?;
        fence.check_connection(connection)?;
        ensure!(
            fence.database_id() == self.database_id
                && fence.database_parent_id()? == self.parent_id,
            "history reader does not own approved DB object/parent"
        );
        Ok(())
    }
    pub(super) fn read_cold(&self, key: &JobKey) -> Result<Option<LocalTargetHistory>> {
        self.check_objects()?;
        let fence = OwnerFence::acquire(&self.canonical)?;
        let mut db = fence.open_observation_connection()?;
        self.read_connection(&mut db.connection, &db.fence, key)
        // Connection is dropped (and fence released) before returning to the
        // caller's final registry->gate checks and single reply encryption.
    }
    pub(in crate::fleet) fn read_connection(
        &self,
        connection: &mut Connection,
        fence: &FenceDomain,
        key: &JobKey,
    ) -> Result<Option<LocalTargetHistory>> {
        // Caller holds only DB/fence, never Runtime registry/fs_gate here.
        // Keep zero wait through BOTH fence/connection checks, not just SELECT.
        let previous: i64 = connection.query_row("PRAGMA busy_timeout", [], |r| r.get(0))?;
        let restore = Duration::from_millis(
            u64::try_from(previous).context("invalid history reader timeout")?,
        );
        connection.busy_timeout(Duration::ZERO)?;
        let result = (|| {
            self.check_connection(connection, fence)?;
            let history = Journal::local_target_history(connection, fence, key)?;
            self.check_connection(connection, fence)?;
            Ok(history)
        })();
        connection.busy_timeout(restore)?;
        result
    }
}
