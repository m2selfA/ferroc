#[test]
fn substituted_prepared_parent_refuses_the_file_before_setup() -> Result<()> {
    use crate::fleet::{
        issuance::{ProposalOptions, propose},
        job::LeaseProfile,
        protocol::device_digest,
        setup_lease::ApprovedLocalClock,
    };
    use uuid::Uuid;
    let f = Fixture::with_nested_file(true)?;
    let cancel = CancelToken::new();
    let template = SyncTemplate {
        fleet_id: f.inner.base.job().fleet_id,
        transfer_id: Uuid::new_v4(),
        source_device: device_digest("dev-a")?,
        target_device: device_digest("dev-b")?,
        source_root: f.source.to_str().unwrap(),
        target_root: f.target.to_str().unwrap(),
        deadline_ms: 60000,
        idempotency_prefix: "created-parent",
        chunk_bytes: 65536,
    };
    let mut target = f
        .approve(Direction::TargetToSource)?
        .into_catalog_endpoint(&f.inner.target, f.review.clone(), &template, true)?;
    assert_eq!(
        target.prepare_catalog_directories(2, &cancel, || Ok(()))?,
        2
    );
    let nested = f.target.join("empty/nested");
    fs::rename(&nested, f.target.join("empty/original"))?;
    make_directory(&nested)?;
    let job = target.plan().files()[0].job().clone();
    let grant = propose(
        job,
        ProposalOptions {
            source_session: Uuid::new_v4(),
            target_session: Uuid::new_v4(),
            profile: LeaseProfile::SingleOwner,
            issued_at_ms: 100,
            lease_ms: 59000,
            chunk_bytes: 65536,
        },
    )?;
    let error = target
        .admit_next(
            Uuid::new_v4(),
            grant,
            ApprovedLocalClock::single_owner_system_clock(1)?,
        )
        .err()
        .context("substitute admitted")?;
    assert!(
        error
            .to_string()
            .contains("prepared target directory object changed"),
        "{error:#}"
    );
    assert!(target.is_closed());
    assert!(!nested.join("file.bin").exists());
    assert_eq!(
        fs::metadata(f.inner.root.path().join("work/host.db"))?.len(),
        0
    );
    Ok(())
}
use super::*;
use crate::fleet::{
    directory_observation::{ScanBudget, ScanDescriptor, ScanReply, read_observation},
    directory_plan::{EndpointExpectation, PlanConstraints, build},
    identity::make_directory,
    local_rounds::tests::F,
    manifest_view::{ManifestPages, PageLimits},
};

struct Fixture {
    inner: F,
    source: PathBuf,
    target: PathBuf,
    review: Arc<ReviewPlan>,
}
impl Fixture {
    fn new() -> Result<Self> {
        Self::with_nested_file(false)
    }

    fn with_nested_file(nested_file: bool) -> Result<Self> {
        let inner = F::new();
        let source = inner.root.path().join("work/metadata-source");
        let target = inner.root.path().join("work/metadata-target");
        for dir in [
            &source,
            &target,
            &source.join("empty"),
            &source.join("empty/nested"),
            &source.join("excluded"),
            &target.join("retained"),
        ] {
            make_directory(dir)?;
        }
        fs::write(target.join("retained/old.bin"), b"retained")?;
        if nested_file {
            fs::write(source.join("empty/nested/file.bin"), b"new")?;
        }
        let endpoint = |device: &str, root: &Path| EndpointExpectation {
            device_id: device.into(),
            alias: "metadata".into(),
            root: root.to_str().unwrap().into(),
        };
        let source_endpoint = endpoint("dev-a", &source);
        let target_endpoint = endpoint("dev-b", &target);
        let observe = |rt: &Runtime, e: &EndpointExpectation| -> Result<ImportedObservation> {
            let limits = ScanBudget::default();
            let exclusions = vec!["excluded".to_string()];
            let obs = rt.scan_fleet_manifest_with_rules(
                Path::new(&e.root),
                limits.scan_limits(),
                &ScanRules::new(exclusions.clone())?,
                &CancelToken::new(),
            )?;
            let desc = ScanDescriptor {
                device_id: e.device_id.clone(),
                alias: e.alias.clone(),
                root: e.root.clone(),
                exclusions,
                limits,
                files_hashed: obs.files_hashed(),
                bytes_hashed: obs.bytes_hashed(),
            };
            let pages = ManifestPages::observed(obs, PageLimits::default())?;
            let page = pages.page(None)?;
            ensure!(page.next_cursor.is_none(), "test observation overflow");
            let mut bytes = serde_json::to_vec(&ScanReply::new(desc, page))?;
            bytes.push(b'\n');
            read_observation(std::io::Cursor::new(bytes))
        };
        let review = build(
            observe(&inner.source, &source_endpoint)?,
            observe(&inner.target, &target_endpoint)?,
            PlanConstraints {
                version: 1,
                source: source_endpoint,
                target: target_endpoint,
                quick: false,
                allow_replace: false,
                max_selected_files: 10,
                max_selected_bytes: 1024,
            },
        )?;
        Ok(Self {
            inner,
            source,
            target,
            review: Arc::new(review),
        })
    }
    fn approve(&self, role: Direction) -> Result<ApprovedDirectory<'_>> {
        let (rt, device) = if role == Direction::TargetToSource {
            (&self.inner.target, "dev-b")
        } else {
            (&self.inner.source, "dev-a")
        };
        rt.approve_fleet_directory_apply(
            &self.review,
            role,
            ApplyApproval {
                local_device_id: device.into(),
                allow_replace: false,
                max_files: 10,
                max_bytes: 1024,
            },
            &CancelToken::new(),
        )
    }
}

#[test]
fn exact_empty_tree_created_parent_first_and_exclusions_preserved() -> Result<()> {
    let f = Fixture::new()?;
    let approved = f.approve(Direction::TargetToSource)?;
    assert!(!f.target.join("empty").exists(), "approval is read-only");
    assert_eq!(
        approved.create_planned_directories(&f.review, 2, &CancelToken::new())?,
        2
    );
    assert!(f.target.join("empty/nested").is_dir());
    assert!(
        fs::read_dir(f.target.join("empty/nested"))?
            .next()
            .is_none()
    );
    crate::fleet::identity::open_private(&f.target.join("empty/nested"), true)?;
    assert!(!f.target.join("excluded").exists());
    assert!(f.source.join("excluded").is_dir());
    assert_eq!(fs::read(f.target.join("retained/old.bin"))?, b"retained");
    assert_eq!(
        fs::metadata(f.inner.root.path().join("work/host.db"))?.len(),
        0
    );
    assert!(
        f.approve(Direction::TargetToSource).is_err(),
        "old observation cannot reapprove the created tree"
    );
    Ok(())
}

#[test]
fn role_limit_cancellation_and_exact_plan_checked_before_mkdir() -> Result<()> {
    let f = Fixture::new()?;
    let other = Fixture::new()?;
    let c = CancelToken::new();
    assert!(
        f.approve(Direction::SourceToTarget)?
            .create_planned_directories(&f.review, 2, &c)
            .is_err()
    );
    assert!(
        f.approve(Direction::TargetToSource)?
            .create_planned_directories(&other.review, 2, &c)
            .is_err()
    );
    assert!(
        f.approve(Direction::TargetToSource)?
            .create_planned_directories(&f.review, 1, &c)
            .is_err()
    );
    let owner = f.approve(Direction::TargetToSource)?;
    c.cancel();
    assert!(owner.create_planned_directories(&f.review, 2, &c).is_err());
    assert!(!f.target.join("empty").exists());
    Ok(())
}

#[test]
fn concurrent_leaf_is_never_adopted() -> Result<()> {
    let f = Fixture::new()?;
    let owner = f.approve(Direction::TargetToSource)?;
    fs::write(f.target.join("empty"), b"concurrent")?;
    let error = owner
        .create_planned_directories(&f.review, 2, &CancelToken::new())
        .unwrap_err();
    assert!(error.to_string().contains("already exists"), "{error:#}");
    assert_eq!(fs::read(f.target.join("empty"))?, b"concurrent");
    Ok(())
}

#[test]
fn directory_mtime_on_original_object_and_replaced_leaf_refusal() -> Result<()> {
    use crate::fleet::{
        fence::directory_id, file_mtime::FileMtime, identity::open_private,
        target_directories::set_leaf_mtime,
    };
    use std::time::{Duration, UNIX_EPOCH};
    let f = Fixture::new()?;
    let leaf = f.target.join("new-dir");
    make_directory(&leaf)?;
    let original = directory_id(&open_private(&leaf, true)?)?;
    fs::write(leaf.join("child"), b"test")?;
    let ns = 1_700_000_000_123_456_700;
    let value = FileMtime::exact(ns);
    let policy = &f.inner.target.policy;
    set_leaf_mtime(policy, &f.target, &leaf, &original, value, || Ok(()))?;
    let expected = UNIX_EPOCH + Duration::from_nanos(ns as u64);
    assert_eq!(fs::metadata(&leaf)?.modified()?, expected);
    let moved = f.target.join("original-dir");
    fs::rename(&leaf, &moved)?;
    make_directory(&leaf)?;
    let before = fs::metadata(&leaf)?.modified()?;
    assert_ne!(directory_id(&open_private(&leaf, true)?)?, original);
    let error = set_leaf_mtime(policy, &f.target, &leaf, &original, value, || Ok(())).unwrap_err();
    assert!(
        error
            .to_string()
            .contains("directory object changed before mtime")
    );
    assert_eq!(fs::metadata(&leaf)?.modified()?, before);
    assert_eq!(fs::metadata(&moved)?.modified()?, expected);
    Ok(())
}
