//! Bounded imported scan pages. Digests establish consistency, not authentication.
#[cfg(all(test, any(windows, target_os = "linux")))]
#[path = "directory_mtime_observation_tests.rs"]
mod mtime_tests;
use super::{
    manifest::{EntryKind, Manifest, ManifestEntry, ManifestLimits},
    manifest_scan::{MAX_HASHED_BYTES, ScanLimits},
    manifest_view::{ManifestPage, PageLimits, ScanRules},
};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::io::{BufRead, Read};
use uuid::Uuid;
pub const MAX_RECORD: usize = 256 * 1024;
pub const MAX_IMPORT: usize = 64 * 1024 * 1024;
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields, default)]
pub struct ScanBudget {
    pub max_entries: usize,
    pub max_path_bytes: usize,
    pub max_depth: usize,
    pub max_hashed_bytes: u64,
    pub page_entries: usize,
    pub page_bytes: usize,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub include_directory_mtime: bool,
}
impl Default for ScanBudget {
    fn default() -> Self {
        Self {
            max_entries: 100000,
            max_path_bytes: 16 * 1024 * 1024,
            max_depth: 128,
            max_hashed_bytes: 64 * 1024 * 1024,
            page_entries: 256,
            page_bytes: 128 * 1024,
            include_directory_mtime: false,
        }
    }
}
impl ScanBudget {
    pub(crate) fn validate(&self) -> Result<()> {
        Manifest::new(
            vec![],
            ManifestLimits {
                max_entries: self.max_entries,
                max_total_path_bytes: self.max_path_bytes,
            },
        )?;
        ensure!(
            (1..=128).contains(&self.max_depth) && self.max_hashed_bytes <= MAX_HASHED_BYTES,
            "scan budget outside hard bounds"
        );
        ensure!(
            self.page_bytes <= 128 * 1024,
            "directory page budget exceeds transport bound"
        );
        PageLimits {
            max_entries: self.page_entries,
            max_json_bytes: self.page_bytes,
        }
        .validate()
    }
    pub(crate) fn scan_limits(&self) -> ScanLimits {
        ScanLimits {
            manifest: ManifestLimits {
                max_entries: self.max_entries,
                max_total_path_bytes: self.max_path_bytes,
            },
            max_depth: self.max_depth,
            max_hashed_bytes: self.max_hashed_bytes,
            include_directory_mtime: self.include_directory_mtime,
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ScanDescriptor {
    pub device_id: String,
    pub alias: String,
    pub root: String,
    pub exclusions: Vec<String>,
    pub limits: ScanBudget,
    pub files_hashed: usize,
    pub bytes_hashed: u64,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ScanReply {
    record: &'static str,
    version: u16,
    authorization: bool,
    apply_supported: bool,
    descriptor: ScanDescriptor,
    page: ManifestPage,
}
impl ScanReply {
    pub(crate) fn new(descriptor: ScanDescriptor, page: ManifestPage) -> Self {
        Self {
            record: "directoryScanPage",
            version: 1,
            authorization: false,
            apply_supported: false,
            descriptor,
            page,
        }
    }
}
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ImportedPage {
    scan_id: Uuid,
    rules_digest: [u8; 32],
    manifest_digest: [u8; 32],
    consistency: String,
    namespace: String,
    offset: usize,
    total_entries: usize,
    entries: Vec<ManifestEntry>,
    next_cursor: Option<String>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ImportedReply {
    record: String,
    version: u16,
    authorization: bool,
    apply_supported: bool,
    descriptor: ScanDescriptor,
    page: ImportedPage,
}
/// Complete historical read-sequence claim received through caller's chosen
/// transport. It cannot be deserialized directly into an IO/approval owner.
#[derive(Debug)]
pub struct ImportedObservation {
    pub(crate) descriptor: ScanDescriptor,
    pub(crate) scan_id: Uuid,
    pub(crate) manifest_digest: [u8; 32],
    pub(crate) stream_digest: [u8; 32],
    pub(crate) manifest: Manifest,
}
pub fn read_observation(mut input: impl BufRead) -> Result<ImportedObservation> {
    let mut total = 0usize;
    let mut lines = 0usize;
    let mut stream = Sha256::new();
    let mut records = Sha256::new();
    records.update(b"ferroc/manifest-records/v1\0");
    let mut descriptor = None;
    let mut scan_id = None;
    let mut digest = None;
    let mut expected_total = None;
    let mut offset = 0usize;
    let mut ended = false;
    let mut entries = Vec::new();
    let mut path_bytes = 0usize;
    loop {
        let mut line = Vec::new();
        input
            .by_ref()
            .take((MAX_RECORD + 2) as u64)
            .read_until(b'\n', &mut line)?;
        if line.is_empty() {
            break;
        }
        ensure!(!ended, "trailing record after complete scan");
        ensure!(
            line.len() <= MAX_RECORD + 1 && line.last() == Some(&b'\n'),
            "oversize or unterminated directory record"
        );
        total = total
            .checked_add(line.len())
            .context("scan stream overflow")?;
        ensure!(total <= MAX_IMPORT, "directory import exceeds64MiB");
        lines += 1;
        ensure!(lines <= 100001, "too many directory pages");
        stream.update(&line);
        let row: ImportedReply = serde_json::from_slice(&line)?;
        ensure!(
            row.record == "directoryScanPage"
                && row.version == 1
                && !row.authorization
                && !row.apply_supported,
            "unsupported or authoritative scan record"
        );
        let d = row.descriptor;
        d.limits.validate()?;
        ensure!(
            !d.device_id.is_empty()
                && d.device_id.len() <= 128
                && !d.alias.is_empty()
                && d.alias.len() <= 64
                && !d.root.is_empty()
                && d.root.len() <= 4096
                && !d.root.chars().any(char::is_control),
            "invalid scan description"
        );
        super::protocol::device_digest(&d.device_id)?;
        let rules = ScanRules::new(d.exclusions.clone())?;
        ensure!(
            d.files_hashed <= d.limits.max_entries && d.bytes_hashed <= d.limits.max_hashed_bytes,
            "scan statistics exceed local budget"
        );
        let page = row.page;
        ensure!(
            serde_json::to_vec(&page)?.len() <= d.limits.page_bytes,
            "page exceeds declared serialized byte budget"
        );
        ensure!(
            d.exclusions == rules.paths(),
            "scan exclusions not canonical"
        );
        ensure!(
            !page.scan_id.is_nil()
                && page.consistency == "readSequence"
                && page.namespace == "exactUtf8Unqualified"
                && page.rules_digest == rules.digest(),
            "scan mode/rules mismatch"
        );
        ensure!(
            page.entries.len() <= d.limits.page_entries
                && page.total_entries <= d.limits.max_entries
                && page.offset == offset,
            "page count/offset outside contract"
        );
        if let Some(prior) = &descriptor {
            ensure!(
                prior == &d
                    && scan_id == Some(page.scan_id)
                    && digest == Some(page.manifest_digest)
                    && expected_total == Some(page.total_entries),
                "mixed directory observation pages"
            );
        } else {
            descriptor = Some(d.clone());
            scan_id = Some(page.scan_id);
            digest = Some(page.manifest_digest);
            expected_total = Some(page.total_entries);
        }
        ensure!(
            !page.entries.is_empty()
                || (offset == 0 && page.total_entries == 0 && page.next_cursor.is_none()),
            "empty nonterminal scan page"
        );
        for entry in page.entries {
            if entry.kind.is_directory() {
                ensure!(
                    matches!(&entry.kind, EntryKind::DirectoryWithMtime { .. })
                        == d.limits.include_directory_mtime,
                    "directory mtime entry differs from scan profile"
                );
            }
            path_bytes = path_bytes
                .checked_add(entry.path.len())
                .context("path budget overflow")?;
            ensure!(
                path_bytes <= d.limits.max_path_bytes,
                "scan aggregate path budget exceeded"
            );
            ensure!(!rules.excludes(&entry.path), "excluded entry returned");
            ensure!(
                entry.path.split('/').count() <= d.limits.max_depth,
                "entry depth exceeds scan budget"
            );
            if let Some(previous) = entries.last() {
                let previous: &ManifestEntry = previous;
                ensure!(
                    previous.path < entry.path,
                    "directory pages not strictly ordered"
                );
            }
            let b = serde_json::to_vec(&entry)?;
            records.update((b.len() as u64).to_be_bytes());
            records.update(b);
            entries.push(entry);
        }
        offset = entries.len();
        ensure!(offset <= page.total_entries, "extra entries");
        if let Some(cursor) = page.next_cursor {
            ensure!(
                offset < page.total_entries
                    && cursor.len() == 80
                    && cursor.bytes().all(|b| b.is_ascii_hexdigit()),
                "invalid nonterminal cursor"
            );
            ensure!(
                u64::from_str_radix(&cursor[..16], 16)? == offset as u64,
                "cursor offset differs from returned prefix"
            );
        } else {
            ensure!(offset == page.total_entries, "truncated scan pages");
            ended = true;
        }
    }
    ensure!(ended, "missing complete directory observation");
    let d = descriptor.context("empty scan input")?;
    let actual: [u8; 32] = records.finalize().into();
    ensure!(Some(actual) == digest, "manifest digest mismatch");
    let manifest = Manifest::new(entries, d.limits.scan_limits().manifest)?;
    let mut files = 0usize;
    let mut bytes = 0u64;
    for (_, entry) in manifest.entries() {
        if let EntryKind::File { size, sha256, .. } = entry {
            ensure!(sha256.is_some(), "observed checksum missing");
            files += 1;
            bytes = bytes.checked_add(*size).context("observed byte overflow")?;
        }
    }
    ensure!(
        files == d.files_hashed && bytes == d.bytes_hashed,
        "scan statistics do not match manifest"
    );
    Ok(ImportedObservation {
        descriptor: d,
        scan_id: scan_id.unwrap(),
        manifest_digest: actual,
        stream_digest: stream.finalize().into(),
        manifest,
    })
}
