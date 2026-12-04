//! One-shot local creation of exact directory entries already reviewed as absent.
use super::*;
use crate::fleet::{
    fence, identity,
    manifest::{self, Difference},
    target_directories,
};
use std::{collections::BTreeSet, fs, io::ErrorKind};

impl ApprovedDirectory<'_> {
    /// Consumes the original target-side approval. The independent local count
    /// limit does not come from the reviewed plan. This never creates a file,
    /// opens a journal, or authorizes the DATA path. An error can leave earlier
    /// directories or one unverified creation; there is no automatic rollback.
    pub fn create_planned_directories(
        self,
        review: &ReviewPlan,
        max_directories: usize,
        cancel: &CancelToken,
    ) -> Result<usize> {
        Ok(self
            .create_exact_directories(review, max_directories, cancel, || Ok(()))?
            .len())
    }

    pub(super) fn create_exact_directories(
        &self,
        review: &ReviewPlan,
        max_directories: usize,
        cancel: &CancelToken,
        mut check_window: impl FnMut() -> Result<()>,
    ) -> Result<BTreeMap<PathBuf, String>> {
        ensure!(
            self.role == Direction::TargetToSource && self.plan_id == review.id(),
            "directory creation requires the exact local target approval"
        );
        ensure!(
            max_directories <= MAX_PLAN_FILES,
            "directory creation limit exceeds hard bound"
        );
        eligible(review)?;
        let diff = manifest::diff(
            &review.source.manifest,
            &review.target.manifest,
            manifest::Comparison::Checksum,
        )?;
        let planned: Vec<_> = diff
            .changes()
            .iter()
            .filter_map(|c| {
                matches!(c.difference, Difference::EnsureDirectory).then_some(c.path.as_str())
            })
            .collect();
        ensure!(
            planned.len() <= max_directories,
            "plan exceeds local directory creation limit"
        );
        let local = &review.target;
        let root = Path::new(&local.descriptor.root);
        let rules = ScanRules::new(local.descriptor.exclusions.clone())?;
        let existing = local
            .manifest
            .entries()
            .filter_map(|(name, kind)| kind.is_directory().then_some(name))
            .collect::<BTreeSet<_>>();
        let _life = self.runtime.fleet_source_guard()?;
        let _gate = self
            .gate
            .lock()
            .map_err(|_| anyhow::anyhow!("directory gate poisoned"))?;
        let mut check = || {
            self.check_root_under_gate(cancel)?;
            check_window()
        };
        check()?;
        if planned.is_empty() {
            return Ok(BTreeMap::new());
        }
        let private_id = |p: &Path| {
            let file = identity::open_private(p, true)?;
            fence::directory_id(&file)
        };
        let mut parents = BTreeMap::from([("", private_id(root)?)]);
        let mut seen = BTreeSet::new();
        for &relative in &planned {
            check()?;
            ensure!(
                !rules.excludes(relative),
                "excluded target directory in creation plan"
            );
            let leaf = root.join(relative);
            let resolved = self
                .runtime
                .policy
                .resolve(leaf.to_str().context("non-UTF8 planned directory")?)?;
            let resolved_root = self.runtime.policy.resolve(&local.descriptor.root)?;
            ensure!(
                resolved.starts_with(&resolved_root) && resolved != resolved_root,
                "planned directory resolves outside target root"
            );
            match fs::symlink_metadata(&leaf) {
                Err(e) if e.kind() == ErrorKind::NotFound => (),
                Err(e) => return Err(e).context("planned directory preflight failed"),
                Ok(_) => anyhow::bail!("planned target directory already exists"),
            }
            let parent = relative.rsplit_once('/').map_or("", |(p, _)| p);
            if !parents.contains_key(parent) && !seen.contains(parent) {
                ensure!(
                    existing.contains(parent),
                    "planned target parent not in reviewed tree"
                );
                parents.insert(parent, private_id(&root.join(parent))?);
            }
            ensure!(seen.insert(relative), "duplicate planned target directory");
        }
        let mut created = BTreeMap::new();
        for relative in planned {
            let parent = relative.rsplit_once('/').map_or("", |(p, _)| p);
            let observed = target_directories::create_leaf(
                &self.runtime.policy,
                root,
                &root.join(relative),
                parents
                    .get(parent)
                    .context("target parent not created in plan order")?,
                &mut check,
            )
            .context("planned directory creation interrupted; directories may remain")?;
            ensure!(observed.created == 1, "expected exactly one new directory");
            let id = observed.leaf_id()?;
            parents.insert(relative, id.clone());
            created.insert(root.join(relative), id);
        }
        for (path, id) in &created {
            check()?;
            ensure!(
                &private_id(path)? == id,
                "new target directory changed during preparation"
            );
        }
        check()?;
        Ok(created)
    }
}

#[cfg(test)]
#[path = "directory_creation_tests.rs"]
mod tests;
