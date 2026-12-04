//! Explicit LOCAL target-parent creation, not directory mirroring. The caller
//! must hold the real Runtime registry -> fs_gate and a live Target lease.
//! Only missing ancestors of the exact approved destination may be created,
//! below an existing locally approved private root. No delete/rollback, file
//! creation, grant, DB or publication capability. Failed/cancelled operations
//! can leave private directories; subsequent file admission must revalidate.
use super::{fence::local_path, manifest::MAX_DEPTH, target_preflight::portable_component};
use anyhow::{Context, Result, ensure};
use std::path::{Component, Path, PathBuf};

pub(crate) fn validate_scope(root: &Path, destination: &Path) -> Result<Vec<PathBuf>> {
    scoped_components(root, destination, false)
}

fn scoped_components(root: &Path, destination: &Path, include_leaf: bool) -> Result<Vec<PathBuf>> {
    local_path(root)?;
    local_path(destination)?;
    let relative = destination
        .strip_prefix(root)
        .context("destination outside approved parent-creation root")?;
    let components: Vec<_> = relative.components().collect();
    ensure!(
        !components.is_empty() && components.len() <= MAX_DEPTH,
        "invalid target parent depth"
    );
    for part in &components {
        let Component::Normal(name) = part else {
            anyhow::bail!("non-normal target component");
        };
        portable_component(name.to_str().context("non-UTF8 target component")?)?;
    }
    let mut current = root.to_path_buf();
    let count = components.len() - usize::from(!include_leaf);
    let mut parents = Vec::with_capacity(count);
    for part in &components[..count] {
        current.push(part.as_os_str());
        parents.push(current.clone());
    }
    Ok(parents)
}

/// Retain original ancestor/parent objects through the target pump. Windows
/// handles deny ordinary rename/delete; Linux FDs do not. Neither excludes
/// same-user external writes/mmap or claims a sandbox or directory durability.
#[cfg(any(windows, target_os = "linux"))]
pub(crate) struct TargetParents {
    _anchors: Vec<std::fs::File>,
    pub(crate) created: usize,
}
#[cfg(any(windows, target_os = "linux"))]
impl TargetParents {
    pub(crate) fn leaf_id(&self) -> Result<String> {
        super::fence::directory_id(
            self._anchors
                .last()
                .context("target directory anchor missing")?,
        )
    }
}

#[cfg(windows)]
pub(crate) fn prepare(
    policy: &crate::config::Policy,
    root: &Path,
    destination: &Path,
    check: impl FnMut() -> Result<()>,
) -> Result<TargetParents> {
    prepare_inner(policy, root, destination, Mode::Parents, check, |_| Ok(()))
}

#[cfg(windows)]
pub(crate) fn create_leaf(
    policy: &crate::config::Policy,
    root: &Path,
    destination: &Path,
    parent_id: &str,
    check: impl FnMut() -> Result<()>,
) -> Result<TargetParents> {
    prepare_inner(
        policy,
        root,
        destination,
        Mode::CreateLeaf(parent_id),
        check,
        |_| Ok(()),
    )
}

#[cfg(all(test, windows))]
fn prepare_with(
    policy: &crate::config::Policy,
    root: &Path,
    destination: &Path,
    check: impl FnMut() -> Result<()>,
    before_create: impl FnMut(&Path) -> Result<()>,
) -> Result<TargetParents> {
    prepare_inner(
        policy,
        root,
        destination,
        Mode::Parents,
        check,
        before_create,
    )
}

#[cfg(windows)]
fn prepare_inner(
    policy: &crate::config::Policy,
    root: &Path,
    destination: &Path,
    mode: Mode<'_>,
    mut check: impl FnMut() -> Result<()>,
    mut before_create: impl FnMut(&Path) -> Result<()>,
) -> Result<TargetParents> {
    use super::{
        identity::{make_directory, open_private},
        source_file::{object_id, open_object},
    };
    use std::fs;
    let parents = scoped_components(root, destination, !matches!(mode, Mode::Parents))?;
    check()?;
    let resolved_root = policy.resolve(root.to_str().context("non-UTF8 root")?)?;
    let resolved_dest = policy.resolve(destination.to_str().context("non-UTF8 destination")?)?;
    ensure!(
        resolved_dest.starts_with(&resolved_root) && resolved_dest != resolved_root,
        "target resolves outside approved root"
    );
    let ancestors: Vec<_> = root.ancestors().collect();
    ensure!(
        ancestors.len() <= MAX_DEPTH + 1,
        "target root depth exceeded"
    );
    let mut anchors = Vec::with_capacity(ancestors.len() + parents.len());
    // Retain original spelling all the way to the root; canonicalize alone
    // would hide an intervening reparse point.
    for path in ancestors.iter().rev() {
        check()?;
        anchors.push(open_object(path, true)?);
    }
    let private_root = open_private(root, true)?;
    ensure!(
        object_id(&private_root, true)? == object_id(&open_private(&resolved_root, true)?, true)?,
        "target root resolves elsewhere"
    );
    anchors.push(private_root);
    let mut created = 0;
    for path in parents {
        check()?;
        let was_missing = match fs::symlink_metadata(&path) {
            Ok(_) => false,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => true,
            Err(error) => return Err(error).context("target parent observation failed"),
        };
        if matches!(mode, Mode::ObserveLeaf) {
            ensure!(!was_missing, "timestamp directory or parent missing");
        }
        if let Mode::CreateLeaf(id) = mode {
            if path == destination {
                ensure!(was_missing, "planned target directory already exists");
                ensure!(
                    super::fence::directory_id(anchors.last().context("missing plan parent")?)?
                        == id,
                    "planned target parent changed"
                );
            } else {
                ensure!(!was_missing, "unplanned target parent missing");
            }
        }
        if was_missing {
            before_create(&path)?;
            check()?;
            // CREATE_NEW-style directory creation with private DACL AT creation;
            // a concurrent creator is an error, never adopted as our creation.
            make_directory(&path)
                .context("target private directory creation failed; directories may remain")?;
            created += 1;
            check()?;
        }
        let directory = open_private(&path, true)?;
        let resolved = policy.resolve(path.to_str().context("non-UTF8 target parent")?)?;
        ensure!(
            resolved.starts_with(&resolved_root),
            "target parent escaped root"
        );
        ensure!(
            object_id(&directory, true)? == object_id(&open_private(&resolved, true)?, true)?,
            "target parent resolves elsewhere"
        );
        anchors.push(directory);
        check()?;
    }
    check()?;
    Ok(TargetParents {
        _anchors: anchors,
        created,
    })
}

#[cfg(all(test, windows))]
#[path = "target_directories_tests.rs"]
mod tests;

#[cfg(target_os = "linux")]
#[path = "target_directories_linux.rs"]
mod linux;

#[cfg(target_os = "linux")]
pub(crate) use linux::{create_leaf, prepare};

#[cfg(any(windows, target_os = "linux"))]
#[derive(Clone, Copy)]
enum Mode<'a> {
    Parents,
    CreateLeaf(&'a str),
    ObserveLeaf,
}

#[cfg(windows)]
fn observe_leaf(
    policy: &crate::config::Policy,
    root: &Path,
    path: &Path,
    check: impl FnMut() -> Result<()>,
) -> Result<TargetParents> {
    prepare_inner(policy, root, path, Mode::ObserveLeaf, check, |_| Ok(()))
}
#[cfg(target_os = "linux")]
use linux::observe_leaf;

#[cfg(any(windows, target_os = "linux"))]
pub(super) fn set_leaf_mtime(
    policy: &crate::config::Policy,
    root: &Path,
    path: &Path,
    expected: &str,
    mtime: super::file_mtime::FileMtime,
    mut check: impl FnMut() -> Result<()>,
) -> Result<()> {
    let anchor = observe_leaf(policy, root, path, &mut check)?;
    ensure!(
        anchor.leaf_id()? == expected,
        "created directory object changed before mtime write"
    );
    let original = anchor
        ._anchors
        .last()
        .context("timestamp directory anchor missing")?;
    check()?;
    #[cfg(windows)]
    {
        use std::{fs::OpenOptions, os::windows::fs::OpenOptionsExt};
        // The private no-delete-share chain stays live throughout this attribute-only open.
        let attr = OpenOptions::new()
            .access_mode(0x180)
            .share_mode(3)
            .custom_flags(0x0220_0000)
            .open(path)?;
        ensure!(
            super::source_file::object_id(&attr, true)? == expected,
            "timestamp attribute handle is not the created directory"
        );
        check()?;
        mtime.apply(&attr)?;
        mtime.verify(&attr)?;
    }
    #[cfg(target_os = "linux")]
    mtime.apply(original)?;
    mtime.verify(original)?;
    let verified = observe_leaf(policy, root, path, &mut check)?;
    ensure!(
        verified.leaf_id()? == expected,
        "created directory object changed after mtime write"
    );
    mtime.verify(
        verified
            ._anchors
            .last()
            .context("timestamp readback anchor missing")?,
    )?;
    check()
}
