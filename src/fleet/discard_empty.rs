//! Windows-only explicit discard of a pre-DATA named stage. Empty mode remains
//! default; nonempty content requires separate exact length and SHA approval.
//! No pathname deletion, v4 receive cleanup, anonymous inference or new schema.
use super::{
    allocation,
    fence::{FenceDomain, FencedConnection, file_id},
    identity::{open_stage, validate_private},
    journal::{JobKey, Journal, Snapshot},
    reconcile::{self, AbsenceApproval, AbsenceRelease, ObjectState},
};
use crate::config::Policy;
use anyhow::{Context, Result, ensure};
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    io::{Read, Seek, SeekFrom},
    sync::{Arc, Mutex},
    time::Duration,
};

/// Separate local approval: absence approval never authorizes deleting a file.
/// Private fields; not serializable, cloneable or importable from a remote DTO.
pub(crate) struct EmptyStageApproval {
    expected: [u8; 32],
    content: Option<(u64, [u8; 32])>,
}
impl EmptyStageApproval {
    pub(crate) fn approve_observed(expected: [u8; 32]) -> Self {
        Self {
            expected,
            content: None,
        }
    }
    /// Explicit destructive approval of this stage's actual bytes, not JobSpec's
    /// intended final digest. No receipt, wire authority, or content snapshot.
    pub(crate) fn approve_content(
        expected: [u8; 32],
        bytes: u64,
        sha256: [u8; 32],
    ) -> Result<Self> {
        ensure!(
            (1..=1u64 << 30).contains(&bytes),
            "content discard length must be 1..=1GiB"
        );
        Ok(Self {
            expected,
            content: Some((bytes, sha256)),
        })
    }
}

/// Reopen the already held object with DELETE, refusing any current writer or
/// delete owner. The original verification reader shares DELETE and is read-only.
pub(super) fn reopen_discard(original: &File) -> Result<File> {
    use std::os::windows::io::{AsRawHandle, FromRawHandle, RawHandle};
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn ReOpenFile(file: RawHandle, access: u32, share: u32, flags: u32) -> RawHandle;
    }
    // GENERIC_READ|DELETE; FILE_SHARE_READ only; no DELETE_ON_CLOSE or fallback.
    let raw = unsafe { ReOpenFile(original.as_raw_handle(), 0x8001_0000, 1, 0) };
    ensure!(
        raw != (-1isize as RawHandle) && !raw.is_null(),
        "empty stage delete-access reopen failed: {}",
        std::io::Error::last_os_error()
    );
    Ok(unsafe { File::from_raw_handle(raw) })
}
pub(super) fn require_only_default_stream(file: &File, expected_bytes: u64) -> Result<()> {
    use std::os::windows::io::AsRawHandle;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetFileInformationByHandleEx(
            handle: *mut std::ffi::c_void,
            class: i32,
            info: *mut std::ffi::c_void,
            bytes: u32,
        ) -> i32;
    }
    // FILE_STREAM_INFO requires8-byte alignment. Bounded buffer; extra streams,
    // unsupported enumeration or overflow all refuse, never assume no streams.
    let mut storage = [0u64; 512];
    ensure!(
        unsafe {
            GetFileInformationByHandleEx(file.as_raw_handle(), 7, storage.as_mut_ptr().cast(), 4096)
        } != 0,
        "cannot verify empty stage streams: {}",
        std::io::Error::last_os_error()
    );
    let raw = unsafe { std::slice::from_raw_parts(storage.as_ptr().cast::<u8>(), 4096) };
    let next = u32::from_le_bytes(raw[0..4].try_into().unwrap());
    let length = u32::from_le_bytes(raw[4..8].try_into().unwrap());
    let size = i64::from_le_bytes(raw[8..16].try_into().unwrap());
    let expected: Vec<u8> = "::$DATA"
        .encode_utf16()
        .flat_map(u16::to_le_bytes)
        .collect();
    ensure!(
        next == 0
            && length as usize == expected.len()
            && u64::try_from(size).ok() == Some(expected_bytes)
            && raw[24..24 + expected.len()] == expected,
        "discard refuses additional or unexpected-size data streams"
    );
    Ok(())
}

pub(super) fn verify_content(
    file: &mut File,
    path: &std::path::Path,
    expected: &str,
    bytes: u64,
    expected_sha: [u8; 32],
) -> Result<()> {
    ensure!(bytes <= 1u64 << 30, "discard content exceeds read budget");
    file.seek(SeekFrom::Start(0))?;
    require_only_default_stream(file, bytes)?;
    let mut hash = Sha256::new();
    let mut buffer = zeroize::Zeroizing::new([0u8; 65536]);
    let mut remaining = bytes;
    while remaining > 0 {
        ensure!(
            file_id(file)? == expected && file.metadata()?.len() == bytes,
            "discard object changed during content read"
        );
        let n = remaining.min(buffer.len() as u64) as usize;
        file.read_exact(&mut buffer[..n])?;
        hash.update(&buffer[..n]);
        remaining -= n as u64;
    }
    ensure!(
        <[u8; 32]>::from(hash.finalize()) == expected_sha,
        "discard content SHA-256 differs from explicit approval"
    );
    ensure!(
        file_id(file)? == expected
            && file.metadata()?.len() == bytes
            && allocation::stage_path_matches(path, expected, false)?,
        "discard object/path changed after content read"
    );
    require_only_default_stream(file, bytes)
}

pub(super) fn mark_delete(file: &File) -> Result<()> {
    use std::os::windows::io::{AsRawHandle, RawHandle};
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn SetFileInformationByHandle(
            file: RawHandle,
            class: i32,
            info: *const std::ffi::c_void,
            bytes: u32,
        ) -> i32;
    }
    // FILE_DISPOSITION_INFO contains BOOLEAN (one byte), not Win32 BOOL.
    let delete: u8 = 1;
    ensure!(
        unsafe {
            SetFileInformationByHandle(file.as_raw_handle(), 4, (&delete as *const u8).cast(), 1)
        } != 0,
        "empty stage disposition failed: {}",
        std::io::Error::last_os_error()
    );
    Ok(())
}

pub(super) fn remove(
    row: &Snapshot,
    fence: &FenceDomain,
    policy: &Policy,
    approval: &EmptyStageApproval,
) -> Result<(AbsenceRelease, File)> {
    remove_between(row, fence, policy, approval, || Ok(()), || Ok(()))
}
// Private observation seam for original-object and post-disposition failures.
fn remove_between(
    row: &Snapshot,
    fence: &FenceDomain,
    policy: &Policy,
    approval: &EmptyStageApproval,
    before_reopen: impl FnOnce() -> Result<()>,
    after_close: impl FnOnce() -> Result<()>,
) -> Result<(AbsenceRelease, File)> {
    ensure!(
        row.is_absence_candidate() && !row.job().overwrite,
        "discard supports only pre-DATA no-clobber named allocations"
    );
    let (observed, parent) = reconcile::observe(row, fence, policy)?;
    ensure!(
        observed.fingerprint() == approval.expected
            && observed.database_matches()
            && observed.origin_stopped()
            && observed.owner_recovered()
            && observed.state() == ObjectState::PresentBoundIdsMatch,
        "empty stage discard approval, owner, identity or observation changed"
    );
    let parent = parent.context("discard parent is not held")?;
    let stage = row.stage().context("discard stage missing")?;
    let allocation = stage
        .allocation()
        .context("discard allocation identity missing")?;
    ensure!(
        !allocation.is_anonymous(),
        "anonymous stage discard unsupported"
    );
    let expected = allocation
        .file_id()
        .context("unbound stage discard unsupported")?;
    let (_destination, _job_parent, parent_id) = allocation::observe_retained_parent(policy, row)?;
    ensure!(
        parent_id == allocation.parent_id(),
        "discard parent changed"
    );
    let expected_bytes = approval.content.map_or(0, |(bytes, _)| bytes);
    ensure!(
        expected_bytes <= stage.reserved_bytes(),
        "discard content exceeds reserved bytes"
    );
    let original = open_stage(stage.path())?;
    ensure!(
        file_id(&original)? == expected && original.metadata()?.len() == expected_bytes,
        "discard requires original stage with approved length"
    );
    before_reopen()?;
    let mut file = reopen_discard(&original)?;
    drop(original);
    validate_private(&file, false)?;
    ensure!(
        file_id(&file)? == expected
            && file.metadata()?.len() == expected_bytes
            && allocation::stage_path_matches(stage.path(), expected, false)?,
        "discard object/path/content changed"
    );
    let (current, _held) = reconcile::observe(row, fence, policy)?;
    ensure!(
        current.fingerprint() == approval.expected,
        "discard approval stale before disposition"
    );
    require_only_default_stream(&file, expected_bytes)?;
    if let Some((bytes, expected_sha)) = approval.content {
        verify_content(&mut file, stage.path(), expected, bytes, expected_sha)?;
        let (latest, _parent) = reconcile::observe(row, fence, policy)?;
        ensure!(
            latest.fingerprint() == approval.expected,
            "discard observation changed after content read"
        );
    }
    mark_delete(&file)?;
    drop(file);
    after_close()?;
    // A reader retaining the object, a recreated name or another observation
    // failure cannot be reported as successful absence/settlement.
    let (absent, _held) = reconcile::observe(row, fence, policy)?;
    let approved_absence = AbsenceApproval::approve_expected_fingerprint(absent.fingerprint());
    let (release, _parent) = reconcile::authorize(row, fence, policy, &approved_absence)?;
    Ok((release, parent))
}

impl FencedConnection {
    pub(crate) fn inspect_empty_discard(
        &mut self,
        key: &JobKey,
        policy: &Policy,
        gate: Arc<Mutex<()>>,
    ) -> Result<reconcile::Reconciliation> {
        let prior: i64 = self
            .connection
            .query_row("PRAGMA busy_timeout", [], |r| r.get(0))?;
        let restore =
            Duration::from_millis(u64::try_from(prior).context("invalid SQLite busy timeout")?);
        self.connection.busy_timeout(Duration::ZERO)?;
        let result = (|| {
            let _gate = gate
                .lock()
                .map_err(|_| anyhow::anyhow!("filesystem gate poisoned"))?;
            self.fence.check_connection(&self.connection)?;
            let row = Journal::existing_fenced(&mut self.connection, &self.fence)?
                .get(key)?
                .context("unknown discard job")?;
            let observed = reconcile::observe(&row, &self.fence, policy)?.0;
            self.fence.check_connection(&self.connection)?;
            Ok(observed)
        })();
        self.connection.busy_timeout(restore)?;
        result
    }
    pub(crate) fn discard_empty_stage(
        &mut self,
        key: &JobKey,
        revision: u64,
        policy: &Policy,
        gate: Arc<Mutex<()>>,
        approval: EmptyStageApproval,
    ) -> Result<Snapshot> {
        // Preserve the established DB->gate order; no gate->SQLite busy wait.
        let prior: i64 = self
            .connection
            .query_row("PRAGMA busy_timeout", [], |r| r.get(0))?;
        let restore =
            Duration::from_millis(u64::try_from(prior).context("invalid SQLite busy timeout")?);
        self.connection.busy_timeout(Duration::ZERO)?;
        let result = (|| {
            let _gate = gate
                .lock()
                .map_err(|_| anyhow::anyhow!("filesystem gate poisoned"))?;
            self.fence.check_connection(&self.connection)?;
            Journal::existing_fenced(&mut self.connection, &self.fence)?
                .discard_empty_reference(key, revision, policy, &approval)
        })();
        self.connection.busy_timeout(restore)?;
        result.context("stage discard may have removed the approved object; inspect current debt before any retry")
    }
}

#[cfg(test)]
#[path = "discard_empty_tests.rs"]
mod tests;
