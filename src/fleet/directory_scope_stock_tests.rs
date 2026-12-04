use super::*;
use crate::fleet::{directory_scope::DirectoryNamespace, fence::OwnerFence};
use rusqlite::{Connection, OpenFlags};

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "requires a same-source FERROC_TEST_BINARY stock CLI"]
async fn stock_bound_partition_holds_fence_and_rejects_fallback() -> Result<()> {
    let mut f = Fixture::new(2)?;
    let namespace_path = f.f.root.path().join("work/namespace");
    let ns = DirectoryNamespace::create(&namespace_path)?;
    ns.create_partition("alpha")?;
    ns.create_partition("other")?;
    f.target = namespace_path.join("data/alpha");
    f.constraints.target.root = f.target.to_str().unwrap().into();
    let db_parent = namespace_path.join("state/alpha");
    let db = db_parent.join("host.db");
    let other = namespace_path.join("state/other");
    let wrong_db = other.join("host.db");
    let before = fs::read(&db)?;
    let (dir, catalog) = f.prepare("bound-scope")?;
    assert_eq!(catalog.plan().files().len(), 2);
    let approval = dir.join("confirm.json");
    let mut decision: Value = serde_json::from_slice(&fs::read(&approval)?)?;
    decision["targetPartition"] = json!({"namespace":namespace_path,"name":"alpha"});
    let bound = dir.join("bound-confirm.json");
    save(&bound, &decision)?;
    let config: Value =
        serde_json::from_slice(&fs::read(f.f.root.path().join("directory-b.json"))?)?;
    let cmd =
        |name: &str, selected_db: &Path, confirmation: &Path, broad: bool| -> Result<Command> {
            let mut config = config.clone();
            config["transfer"]["hostDb"] = json!(selected_db);
            let path = dir.join(format!("{name}-setup.json"));
            save(&path, &config)?;
            let mut cmd = Command::new(&f.binary);
            cmd.arg("--allow-dir")
                .arg(&f.target)
                .arg("--allow-dir")
                .arg(selected_db.parent().unwrap());
            if broad {
                cmd.arg("--allow-dir").arg(&namespace_path);
            }
            cmd.args([
                "agent",
                "--relay",
                &f.url,
                "--device-id",
                "dev-b",
                "--no-proxy",
                "--home",
            ])
            .arg(dir.join(name))
            .arg("--fleet-setup")
            .arg(path)
            .arg("--fleet-directory-target")
            .arg(confirmation)
            .env("FERROC_TOKEN", token("dev-b"))
            .env("FERROC_NATIVE_ROUND_TEST_KEY", "11".repeat(32));
            Ok(cmd)
        };
    let listener = tokio::net::TcpListener::bind(f.bind).await?;
    for (name, path, confirmation, broad, expected) in [
        (
            "missing-binding",
            db.as_path(),
            approval.as_path(),
            false,
            "requires an explicit targetPartition",
        ),
        (
            "cross-partition",
            wrong_db.as_path(),
            bound.as_path(),
            false,
            "differs from the assigned partition",
        ),
        (
            "broad-policy",
            db.as_path(),
            bound.as_path(),
            true,
            "exactly its target and database directories",
        ),
    ] {
        let mut target = Process::spawn(cmd(name, path, confirmation, broad)?, &dir, name)?;
        assert_eq!(target.exit(35).await?.code(), Some(1));
        let log = fs::read_to_string(&target.err)?;
        assert!(log.contains(expected), "{name}: {log}");
    }
    assert!(
        timeout(Duration::from_millis(100), listener.accept())
            .await
            .is_err()
    );
    drop(listener);
    assert!(fs::read_dir(&f.target)?.next().is_none());
    assert_eq!(fs::read(&db)?, before);
    let mut relay = f.relay(&dir).await?;
    let mut target = Process::spawn(cmd("target", &db, &bound, false)?, &dir, "target")?;
    target
        .wait_line("fleet directory target connected", 20)
        .await?;
    target.image(&f.binary)?;
    assert!(OwnerFence::acquire(&db).is_err());
    let mut source = Process::spawn(f.agent(&dir, true), &dir, "source")?;
    source.wait_line("started by local MCP", 20).await?;
    source.image(&f.binary)?;
    assert!(
        source.exit(90).await?.success(),
        "{}",
        fs::read_to_string(&source.err)?
    );
    target
        .wait_line("fleet directory target drained locally", 15)
        .await?;
    assert!(OwnerFence::acquire(&db).is_err());
    target.signal(libc::SIGINT)?;
    assert!(target.exit(15).await?.success());
    relay.signal(libc::SIGINT)?;
    assert!(relay.exit(15).await?.success());
    let scope = ns.check_partition("alpha", &f.target, &db)?;
    scope.verify()?;
    drop(scope);
    let c = Connection::open_with_flags(&db, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    assert_eq!(
        c.query_row("PRAGMA integrity_check", [], |r| r.get::<_, String>(0))?,
        "ok"
    );
    assert_eq!(
        c.query_row("SELECT COUNT(*) FROM ferroc_fleet_jobs_v1", [], |r| r
            .get::<_, i64>(0))?,
        2
    );
    for index in 0..2 {
        let (_, grant) = catalog.member(index)?;
        let job = grant.job();
        let digest = job.digest()?;
        let body: String = c.query_row(
            "SELECT body FROM ferroc_fleet_jobs_v1 WHERE digest=?1",
            [digest.as_slice()],
            |r| r.get(0),
        )?;
        let body: Value = serde_json::from_str(&body)?;
        assert_eq!(body["phase"], "completed");
        assert!(body["stage"].is_null());
        assert_eq!(
            fs::read(&job.source_path)?,
            fs::read(&job.destination_path)?
        );
        for (log, label) in [
            (&source.err, "peerReportedCompleted"),
            (&target.err, "targetSettledLocally"),
        ] {
            let hits = fs::read_to_string(log)?
                .lines()
                .filter_map(|l| serde_json::from_str::<Value>(l).ok())
                .filter(|v| {
                    v["event"] == "fleetTransferCompletion" && v["jobDigest"] == json!(digest)
                })
                .collect::<Vec<_>>();
            assert_eq!(hits.len(), 1);
            assert_eq!(hits[0]["evidence"], label);
            assert_eq!(hits[0]["receipt"], body["receipt"]);
        }
    }
    if let Some(path) = std::env::var_os("FERROC_SCOPE_STOCK_EVIDENCE") {
        let out = PathBuf::from(path);
        for file in fs::read_dir(&dir)? {
            let file = file?;
            if file.file_type()?.is_file()
                && !file.file_name().to_string_lossy().starts_with("relay.db")
            {
                fs::copy(file.path(), out.join(file.file_name()))?;
            }
        }
        drop(c);
        for extension in ["", "-shm", "-wal"] {
            let name = format!("host.db{extension}");
            let file = db_parent.join(&name);
            if file.exists() {
                fs::copy(file, out.join(name))?;
            }
        }
        for entry in fs::read_dir(&f.target)? {
            let entry = entry?;
            fs::copy(entry.path(), out.join(entry.file_name()))?;
        }
    }
    eprintln!("STOCK_SCOPE_PASS THREE_PRE_NETWORK_REFUSALS TWO_RECEIPTS FENCE_HELD_THROUGH_DRAIN");
    Ok(())
}
