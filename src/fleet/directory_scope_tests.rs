use super::*;

struct Fixture {
    root: PathBuf,
    ns: DirectoryNamespace,
    _temp: tempfile::TempDir,
}
impl Fixture {
    fn new() -> Result<Self> {
        let temp = tempfile::tempdir()?;
        let candidate = temp.path().canonicalize()?.join("scope");
        let ns = DirectoryNamespace::create(&candidate)?;
        let root = candidate.canonicalize()?;
        Ok(Self {
            _temp: temp,
            root,
            ns,
        })
    }
    fn paths(&self, name: &str) -> (PathBuf, PathBuf) {
        (
            self.root.join("data").join(name),
            self.root.join("state").join(name).join("host.db"),
        )
    }
}

#[test]
fn unmanaged_ancestor_does_not_authorize_planned_children_in_managed_scope() -> Result<()> {
    let f = Fixture::new()?;
    f.ns.create_partition("a")?;
    let (target, _) = f.paths("a");
    let broad = f.root.parent().unwrap();
    let policy = crate::config::Policy::new(vec![broad.into()], false)?;
    require_unmanaged_target(broad)?;
    let missing = target.join("missing");
    let mkdir = require_unmanaged_path(&policy, &missing).unwrap_err();
    assert!(mkdir.to_string().contains("explicit targetPartition"));
    let file = missing.join("new.bin");
    let receive = require_unmanaged_destination(&policy, file.to_str().unwrap()).unwrap_err();
    assert!(receive.to_string().contains("explicit targetPartition"));
    assert!(!missing.exists());
    require_unmanaged_path(&policy, &broad.join("unmanaged-new-directory"))?;
    Ok(())
}

#[test]
#[ignore = "independent-process helper"]
fn child_reopens_directory_partition() -> Result<()> {
    let root =
        PathBuf::from(std::env::var_os("FERROC_SCOPE_TEST_ROOT").context("missing helper root")?);
    let expect_busy = std::env::var("FERROC_SCOPE_TEST_BUSY")? == "1";
    let namespace = DirectoryNamespace::open(&root)?;
    let data = root.join("data/a");
    let db = root.join("state/a/host.db");
    match namespace.check_partition("a", &data, &db) {
        Ok(scope) if !expect_busy => scope.verify()?,
        Err(err) if expect_busy => {
            assert!(format!("{err:#}").contains("native owner fence busy or unsupported"))
        }
        _ => anyhow::bail!("independent process saw an unexpected directory scope state"),
    }
    println!(
        "\nDIRECTORY_SCOPE_CHILD pid={} busy={expect_busy}",
        std::process::id()
    );
    Ok(())
}

#[test]
fn independent_process_observes_busy_then_reopens_original_pair() -> Result<()> {
    let f = Fixture::new()?;
    f.ns.create_partition("a")?;
    let (data, db) = f.paths("a");
    let initial = fs::read(&db)?;
    let run = |busy| -> Result<u32> {
        let exe = std::env::current_exe()?;
        let ch = std::process::Command::new(exe)
            .args([
                "--exact",
                "fleet::directory_scope::tests::child_reopens_directory_partition",
                "--ignored",
                "--nocapture",
            ])
            .env("FERROC_SCOPE_TEST_ROOT", &f.root)
            .env("FERROC_SCOPE_TEST_BUSY", if busy { "1" } else { "0" })
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()?;
        let pid = ch.id();
        assert_ne!(pid, std::process::id());
        let out = ch.wait_with_output()?;
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let stdout = String::from_utf8(out.stdout)?;
        assert!(
            stdout
                .lines()
                .any(|l| l == format!("DIRECTORY_SCOPE_CHILD pid={pid} busy={busy}")),
            "{stdout}"
        );
        assert!(stdout.contains("1 passed; 0 failed"), "{stdout}");
        Ok(pid)
    };
    let owner = f.ns.check_partition("a", &data, &db)?;
    let busy = run(true)?;
    drop(owner);
    assert_ne!(busy, run(false)?);
    assert_eq!(fs::read(&db)?, initial);
    Ok(())
}

#[test]
fn disjoint_partitions_reopen_exact_objects_and_retain_original_native_fence() -> Result<()> {
    let f = Fixture::new()?;
    f.ns.create_partition("a")?;
    f.ns.create_partition("b")?;
    let (a, db_a) = f.paths("a");
    let (b, db_b) = f.paths("b");
    let reopened = DirectoryNamespace::open(&f.root)?;
    let before = fs::read(&db_a)?;
    let a_fence = reopened.check_partition("a", &a, &db_a)?;
    a_fence.verify()?;
    assert!(OwnerFence::acquire(&db_a).is_err());
    reopened.check_partition("b", &b, &db_b)?.verify()?;
    assert_eq!(fs::read(&db_a)?, before);
    drop(a_fence);
    assert!(OwnerFence::acquire(&db_a).is_ok());
    Ok(())
}

#[test]
fn refuses_scope_and_database_cross_pairs_nested_roots_and_invalid_names() -> Result<()> {
    let f = Fixture::new()?;
    f.ns.create_partition("a")?;
    f.ns.create_partition("b")?;
    let (a, db_a) = f.paths("a");
    let (b, db_b) = f.paths("b");
    assert!(f.ns.check_partition("a", &b, &db_a).is_err());
    assert!(f.ns.check_partition("a", &a, &db_b).is_err());
    assert!(f.ns.check_partition("b", &a, &db_a).is_err());
    assert!(
        f.ns.check_partition("a", &f.root.join("data"), &db_a)
            .is_err()
    );
    assert!(DirectoryNamespace::create(&a.join("nested")).is_err());
    assert!(!a.join("nested").exists());
    for name in ["", "../a", "a/b", "A", "con", "a.", "-a"] {
        assert!(f.ns.create_partition(name).is_err(), "{name}");
    }
    assert!(f.ns.create_partition("a").is_err());
    Ok(())
}

#[test]
fn creation_refuses_existing_unowned_tree_and_partial_records() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let old = temp.path().join("old");
    make_directory(&old)?;
    assert!(DirectoryNamespace::create(&old).is_err());
    assert!(DirectoryNamespace::open(&old).is_err());
    assert!(fs::read_dir(&old)?.next().is_none());
    let f = Fixture::new()?;
    let (data, db) = f.paths("partial");
    make_directory(db.parent().unwrap())?;
    make_directory(&data)?;
    drop(new_private(&db)?);
    assert!(f.ns.check_partition("partial", &data, &db).is_err());
    assert!(f.ns.create_partition("partial").is_err());
    assert_eq!(fs::metadata(&db)?.len(), 0);
    assert!(fs::read_dir(db.parent().unwrap())?.all(|e| e.unwrap().file_name() == "host.db"));
    Ok(())
}

#[test]
fn refuses_byte_identical_database_that_is_a_different_object() -> Result<()> {
    let f = Fixture::new()?;
    f.ns.create_partition("a")?;
    let (data, db) = f.paths("a");
    let previous = db.with_file_name("retired.db");
    fs::rename(&db, &previous)?;
    let original = fs::read(&previous)?;
    let mut replacement = new_private(&db)?;
    replacement.write_all(&original)?;
    drop(replacement);
    assert_ne!(
        file_id(&open_private(&db, false)?)?,
        file_id(&open_private(&previous, false)?)?
    );
    assert_eq!(fs::read(&db)?, original);
    let e = f.ns.check_partition("a", &data, &db).err().unwrap();
    assert!(e.to_string().contains("object changed"));
    assert_eq!(fs::read(&previous)?, original);
    Ok(())
}

#[test]
fn refuses_same_path_replaced_data_directory() -> Result<()> {
    let f = Fixture::new()?;
    f.ns.create_partition("a")?;
    let (data, db) = f.paths("a");
    fs::rename(&data, data.with_file_name("retired"))?;
    make_directory(&data)?;
    assert!(f.ns.check_partition("a", &data, &db).is_err());
    assert!(fs::read_dir(&data)?.next().is_none());
    Ok(())
}

#[test]
fn wrong_or_additional_nonce_does_not_rebind_database() -> Result<()> {
    let f = Fixture::new()?;
    f.ns.create_partition("a")?;
    let (data, db) = f.paths("a");
    {
        let original = f.ns.check_partition("a", &data, &db)?;
        let writer = original.fence.open_connection()?;
        writer.connection.execute(
            "INSERT INTO ferroc_directory_scope_v1 VALUES (?1)",
            [Uuid::new_v4().to_string()],
        )?;
        drop(writer);
        assert!(original.verify().is_err());
    }
    {
        let fence = OwnerFence::acquire(&db)?;
        let writer = fence.open_connection()?;
        writer
            .connection
            .execute("DELETE FROM ferroc_directory_scope_v1", [])?;
        writer.connection.execute(
            "INSERT INTO ferroc_directory_scope_v1 VALUES (?1)",
            [Uuid::new_v4().to_string()],
        )?;
    }
    let before = fs::read(&db)?;
    assert!(f.ns.check_partition("a", &data, &db).is_err());
    assert_eq!(fs::read(&db)?, before);
    Ok(())
}

#[test]
fn concurrent_same_name_create_has_one_winner_and_no_adoption() -> Result<()> {
    let f = Fixture::new()?;
    let a = DirectoryNamespace::open(&f.root)?;
    let b = DirectoryNamespace::open(&f.root)?;
    let barrier = std::sync::Barrier::new(2);
    let (won_a, won_b) = std::thread::scope(|s| {
        let first = s.spawn(|| {
            barrier.wait();
            a.create_partition("partition").is_ok()
        });
        let second = s.spawn(|| {
            barrier.wait();
            b.create_partition("partition").is_ok()
        });
        (first.join().unwrap(), second.join().unwrap())
    });
    assert_ne!(won_a, won_b);
    let (data, db) = f.paths("partition");
    f.ns.check_partition("partition", &data, &db)?.verify()?;
    Ok(())
}

#[cfg(target_os = "linux")]
#[test]
fn refuses_symlink_root_and_hardlinked_database() -> Result<()> {
    let f = Fixture::new()?;
    f.ns.create_partition("a")?;
    let (data, db) = f.paths("a");
    let alias = f.root.join("data/alias");
    std::os::unix::fs::symlink(&data, &alias)?;
    assert!(f.ns.check_partition("a", &alias, &db).is_err());
    fs::hard_link(&db, db.with_file_name("hardlink.db"))?;
    assert!(f.ns.check_partition("a", &data, &db).is_err());
    Ok(())
}
