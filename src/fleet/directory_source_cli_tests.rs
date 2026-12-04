use super::*;
#[path = "directory_scope_stock_tests.rs"]
mod scope_stock;
use crate::fleet::{
    directory_catalog::{DirectoryCatalog, DraftOptions},
    inventory::InventoryLimits,
    journal::JobKey,
};
use serde_json::Value;
use std::{
    fs,
    process::{ExitStatus, Stdio},
    time::Duration,
};
use tokio::{
    process::{Child, Command},
    time::{sleep, timeout},
};

const PASSWORD: &str = "PUBLIC STOCK DIRECTORY TEST";
fn token(device: &str) -> String {
    format!("PUBLIC_STOCK_DIRECTORY_{device}")
}

fn observe(rt: &Runtime, root: &Path, device: &str, directory_mtime: bool) -> Result<Vec<u8>> {
    let limits = ScanBudget {
        include_directory_mtime: directory_mtime,
        ..ScanBudget::default()
    };
    let obs = rt.scan_fleet_manifest(root, limits.scan_limits(), &CancelToken::new())?;
    let sd = ScanDescriptor {
        device_id: device.into(),
        alias: "data".into(),
        root: root.to_str().unwrap().into(),
        exclusions: vec![],
        limits,
        files_hashed: obs.files_hashed(),
        bytes_hashed: obs.bytes_hashed(),
    };
    let pages = ManifestPages::observed(
        obs,
        PageLimits {
            max_json_bytes: 128 * 1024,
            ..PageLimits::default()
        },
    )?;
    let page = pages.page(None)?;
    assert!(page.next_cursor.is_none());
    let mut bytes = serde_json::to_vec(&ScanReply::new(sd, page))?;
    bytes.push(b'\n');
    Ok(bytes)
}

fn save(path: &Path, object: &Value) -> Result<()> {
    fs::write(path, serde_json::to_vec_pretty(object)?)?;
    Ok(())
}

fn status_lines(path: &Path) -> Result<Vec<Value>> {
    Ok(fs::read_to_string(path)?
        .lines()
        .map(serde_json::from_str)
        .collect::<std::result::Result<_, _>>()?)
}
struct Process {
    child: Child,
    pid: u32,
    out: PathBuf,
    err: PathBuf,
}
impl Process {
    fn spawn(mut cmd: Command, base: &Path, name: &str) -> Result<Self> {
        let out = base.join(format!("{name}.stdout"));
        let err = base.join(format!("{name}.stderr"));
        let child = cmd
            .stdin(Stdio::null())
            .stdout(fs::File::create(&out)?)
            .stderr(fs::File::create(&err)?)
            .kill_on_drop(true)
            .spawn()?;
        let pid = child.id().unwrap();
        Ok(Self {
            child,
            pid,
            out,
            err,
        })
    }
    async fn wait_line(&mut self, needle: &str, secs: u64) -> Result<()> {
        timeout(Duration::from_secs(secs), async {
            loop {
                if fs::read_to_string(&self.err)?
                    .split_inclusive('\n')
                    .any(|l| l.ends_with('\n') && l.contains(needle))
                {
                    return Ok(());
                }
                ensure!(
                    self.child.try_wait()?.is_none(),
                    "child exited before {needle}: {}",
                    fs::read_to_string(&self.err)?
                );
                sleep(Duration::from_millis(20)).await;
            }
        })
        .await?
    }
    fn image(&self, binary: &Path) -> Result<()> {
        use sha2::Digest;
        let proc_exe = PathBuf::from(format!("/proc/{}/exe", self.pid));
        let path = fs::read_link(&proc_exe)?;
        let sha = sha2::Sha256::digest(fs::read(&proc_exe)?);
        assert_eq!(path, binary);
        assert_eq!(sha, sha2::Sha256::digest(fs::read(binary)?));
        save(
            &self.out.with_extension("image.json"),
            &json!({"pid":self.pid,"path":path,"sha256":format!("{sha:x}")}),
        )?;
        Ok(())
    }
    fn signal(&mut self, signal: libc::c_int) -> Result<()> {
        ensure!(
            self.child.try_wait()?.is_none(),
            "owned child is already stopped"
        );
        ensure!(
            unsafe { libc::kill(self.pid as libc::pid_t, signal) } == 0,
            "owned child signal failed"
        );
        Ok(())
    }
    async fn exit(&mut self, secs: u64) -> Result<ExitStatus> {
        let status = timeout(Duration::from_secs(secs), self.child.wait()).await??;
        save(
            &self.out.with_extension("exit.json"),
            &json!({"pid":self.pid,"code":status.code()}),
        )?;
        Ok(status)
    }
}

struct Fixture {
    binary: PathBuf,
    f: F,
    source: PathBuf,
    target: PathBuf,
    constraints: PlanConstraints,
    url: String,
    bind: std::net::SocketAddr,
}
impl Fixture {
    fn new(count: usize) -> Result<Self> {
        let binary =
            PathBuf::from(std::env::var_os("FERROC_TEST_BINARY").expect("FERROC_TEST_BINARY"))
                .canonicalize()?;
        let reservation = std::net::TcpListener::bind("127.0.0.1:0")?;
        let bind = reservation.local_addr()?;
        let url = format!("http://{bind}");
        let f = F::for_relay(&url);
        let (review, source, target, _, _) = setup_material(&f, count);
        for role in ["a", "b"] {
            let config = f.root.path().join(format!("{role}.json"));
            let mut value: Value = serde_json::from_slice(&fs::read(&config)?)?;
            value["rounds"] = json!([]);
            if role == "a" {
                value["transfer"].as_object_mut().unwrap().remove("hostDb");
            }
            save(
                &f.root.path().join(format!("directory-{role}.json")),
                &value,
            )?;
        }
        let mut constraints = review.constraints.clone();
        constraints.allow_replace = true;
        Ok(Self {
            binary,
            f,
            source,
            target,
            constraints,
            url,
            bind,
        })
    }
    fn prepare(&self, name: &str) -> Result<(PathBuf, DirectoryCatalog)> {
        self.prepare_with_directories(name, false)
    }
    fn prepare_with_directories(
        &self,
        name: &str,
        create: bool,
    ) -> Result<(PathBuf, DirectoryCatalog)> {
        self.prepare_with_mtime(name, create, None)
    }
    fn prepare_with_mtime(
        &self,
        name: &str,
        create: bool,
        mtime: Option<crate::fleet::file_mtime::FileMtimePolicy>,
    ) -> Result<(PathBuf, DirectoryCatalog)> {
        self.prepare_with_times(name, create, mtime, None)
    }
    fn prepare_with_times(
        &self,
        name: &str,
        create: bool,
        mtime: Option<crate::fleet::file_mtime::FileMtimePolicy>,
        directory_mtime: Option<crate::fleet::file_mtime::FileMtimePolicy>,
    ) -> Result<(PathBuf, DirectoryCatalog)> {
        let dir = self.f.root.path().join(name);
        fs::create_dir(&dir)?;
        let now = epoch();
        let catalog = DirectoryCatalog::draft(
            observe(
                &self.f.source,
                &self.source,
                "dev-a",
                directory_mtime.is_some(),
            )?,
            observe(&self.f.target, &self.target, "dev-b", false)?,
            self.constraints.clone(),
            DraftOptions {
                fleet_id: self.f.base.job().fleet_id,
                issued_at_ms: now - 1000,
                deadline_ms: now + 150000,
                idempotency_prefix: name.into(),
                chunk_bytes: 65536,
                clock_uncertainty_ms: 1,
                task_timeout_ms: 30000,
                create_missing_directories: create,
                file_mtime: mtime,
                directory_mtime,
            },
        )?;
        let path = dir.join("catalog.json");
        fs::write(&path, catalog.to_bytes()?)?;
        save(
            &dir.join("confirm.json"),
            &json!({"version":1,"catalog":path,"catalogId":catalog.id(),"fleetId":catalog.options().fleet_id,"clockUncertaintyMs":1,"allowReplace":true,"maxFiles":65,"maxBytes":200000}),
        )?;
        save(
            &dir.join("relay-approval.json"),
            &json!({"version":1,"catalog":path,"catalogId":catalog.id(),"ttlMs":60000}),
        )?;
        let db = dir.join("relay.db");
        let relay = crate::relay::Relay::new(&db, &self.url, PASSWORD)?;
        for d in ["dev-a", "dev-b"] {
            let h = crate::relay::hash(&token(d));
            relay
                .store
                .put("device", d, &json!({"tokenHash":h,"paused":false}), 600)?;
            relay
                .store
                .put("device_token", &h, &json!({"deviceId":d}), 600)?;
        }
        Ok((dir, catalog))
    }
    fn agent(&self, dir: &Path, source: bool) -> Command {
        let (d, role, flag) = if source {
            ("dev-a", "a", "--fleet-directory-source")
        } else {
            ("dev-b", "b", "--fleet-directory-target")
        };
        let work = self.f.root.path().join("work");
        let mut cmd = Command::new(&self.binary);
        cmd.arg("--allow-dir")
            .arg(work)
            .args([
                "agent",
                "--relay",
                &self.url,
                "--device-id",
                d,
                "--no-proxy",
                "--home",
            ])
            .arg(dir.join(d))
            .arg("--fleet-setup")
            .arg(self.f.root.path().join(format!("directory-{role}.json")))
            .arg(flag)
            .arg(dir.join("confirm.json"));
        cmd.env("FERROC_TOKEN", token(d))
            .env("FERROC_NATIVE_ROUND_TEST_KEY", "11".repeat(32));
        cmd
    }
    async fn relay(&self, dir: &Path) -> Result<Process> {
        let mut cmd = Command::new(&self.binary);
        cmd.args([
            "relay",
            "--public-url",
            &self.url,
            "--bind",
            &self.bind.to_string(),
            "--db",
        ])
        .arg(dir.join("relay.db"))
        .args(["--fleet-setup", "--fleet-directory-routes"])
        .arg(dir.join("relay-approval.json"));
        cmd.env("FERROC_ADMIN_PASSWORD", PASSWORD);
        let mut p = Process::spawn(cmd, dir, "relay")?;
        p.wait_line("native relay preview listening on", 30).await?;
        p.image(&self.binary)?;
        Ok(p)
    }
    fn export(&self, dir: &Path, snapshot: bool) -> Result<()> {
        let Some(root) = std::env::var_os("FERROC_DIRECTORY_SOURCE_EVIDENCE") else {
            return Ok(());
        };
        let out = PathBuf::from(root).join(dir.file_name().unwrap());
        fs::create_dir(&out)?;
        for file in fs::read_dir(dir)? {
            let file = file?;
            let name = file.file_name();
            if file.file_type()?.is_file() && !name.to_str().unwrap().starts_with("relay.db") {
                fs::copy(file.path(), out.join(&name))?;
            }
        }
        if snapshot {
            for name in ["host.db", "host.db-wal", "host.db-shm"] {
                let from = self.f.root.path().join("work").join(name);
                if from.is_file() {
                    fs::copy(from, out.join(name))?;
                }
            }
            let files = out.join("target-files");
            fs::create_dir(&files)?;
            for file in fs::read_dir(&self.target)? {
                let file = file?;
                assert!(file.file_type()?.is_file());
                fs::copy(file.path(), files.join(file.file_name()))?;
            }
        }
        Ok(())
    }
    async fn transfer(&self, dir: &Path, cat: &DirectoryCatalog, count: usize) -> Result<()> {
        let mut relay = self.relay(dir).await?;
        let mut target = Process::spawn(self.agent(dir, false), dir, "target")?;
        target
            .wait_line("fleet directory target connected", 15)
            .await?;
        target.image(&self.binary)?;
        let mut source = Process::spawn(self.agent(dir, true), dir, "source")?;
        source.wait_line("started by local MCP", 15).await?;
        source.image(&self.binary)?;
        let code = source.exit(90).await?;
        assert!(
            code.success(),
            "{code}: {}",
            fs::read_to_string(&source.err)?
        );
        target
            .wait_line("fleet directory target drained locally", 10)
            .await?;
        target.signal(libc::SIGINT)?;
        assert!(target.exit(10).await?.success());
        relay.signal(libc::SIGINT)?;
        assert!(relay.exit(10).await?.success());
        assert_ne!(source.pid, target.pid);
        assert_ne!(source.pid, relay.pid);
        assert_ne!(target.pid, relay.pid);
        let states = status_lines(&source.out)?;
        assert_eq!(states.len(), count + 1);
        for (i, x) in states.iter().enumerate() {
            assert_eq!(x["event"], "fleetDirectorySourceStatus");
            assert_eq!(x["settled"], i);
            assert_eq!(x["planned"], count);
            assert_eq!(x["state"], if i == count { "complete" } else { "running" });
            assert_eq!(x["remoteCleanupConfirmed"], false);
        }
        let events = |p: &Path, tag: &str| -> Result<Vec<Value>> {
            Ok(fs::read_to_string(p)?
                .lines()
                .filter_map(|l| serde_json::from_str::<Value>(l).ok())
                .filter(|v| v["event"] == "fleetTransferCompletion" && v["evidence"] == tag)
                .collect())
        };
        let s = events(&source.err, "peerReportedCompleted")?;
        let t = events(&target.err, "targetSettledLocally")?;
        assert_eq!((s.len(), t.len()), (count, count));
        let host = self.f.target.open_fleet_host(
            &self.f.root.path().join("work/host.db"),
            InventoryLimits::default(),
        )?;
        for i in 0..count {
            let (_, g) = cat.member(i)?;
            let d = json!(g.job().digest()?);
            let row = host.get(&JobKey::from_job(g.job()))?.unwrap();
            let receipt = json!(row.receipt().unwrap());
            assert!(
                s.iter()
                    .any(|e| e["jobDigest"] == d && e["receipt"] == receipt)
            );
            assert!(
                t.iter()
                    .any(|e| e["jobDigest"] == d && e["receipt"] == receipt)
            );
            assert_eq!(
                fs::read(&g.job().source_path)?,
                fs::read(&g.job().destination_path)?
            );
        }
        assert_eq!(host.inventory()?.recorded_usage(), (0, 0));
        host.close()?;
        self.export(dir, true)?;
        Ok(())
    }

    fn assert_no_target_row(&self, cat: &DirectoryCatalog) -> Result<()> {
        let host = self.f.target.open_fleet_host(
            &self.f.root.path().join("work/host.db"),
            InventoryLimits::default(),
        )?;
        assert!(
            host.get(&JobKey::from_job(cat.member(0)?.1.job()))?
                .is_none()
        );
        assert_eq!(host.inventory()?.recorded_usage(), (0, 0));
        host.close()?;
        Ok(())
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "requires a same-source FERROC_TEST_BINARY stock CLI"]
async fn stock_directory_three_processes_apply_repeat_replace_and_stop() -> Result<()> {
    let f = Fixture::new(65)?;
    let (first, c) = f.prepare("stock-first")?;
    f.transfer(&first, &c, 65).await?;
    let (empty, c) = f.prepare("stock-zero")?;
    assert!(c.plan().files().is_empty());
    let listener = tokio::net::TcpListener::bind(f.bind).await?;
    let mut source = Process::spawn(f.agent(&empty, true), &empty, "source")?;
    assert!(source.exit(10).await?.success());
    let statuses = status_lines(&source.out)?;
    assert_eq!(statuses.len(), 1);
    assert_eq!(statuses[0]["state"], "complete");
    assert_eq!(statuses[0]["settled"], 0);
    fs::write(f.source.join("a.bin"), b"new")?;
    let (stale, _) = f.prepare("stock-stale")?;
    fs::write(f.source.join("a.bin"), b"newer")?;
    let mut source = Process::spawn(f.agent(&stale, true), &stale, "source")?;
    assert!(!source.exit(10).await?.success());
    assert!(fs::read_to_string(&source.err)?.contains("stale at local approval"));
    assert!(
        timeout(Duration::from_millis(100), listener.accept())
            .await
            .is_err()
    );
    drop(listener);
    f.export(&empty, false)?;
    f.export(&stale, false)?;
    let (changed, c) = f.prepare("stock-preimage")?;
    let mut relay = f.relay(&changed).await?;
    let mut target = Process::spawn(f.agent(&changed, false), &changed, "target")?;
    target
        .wait_line("fleet directory target connected", 15)
        .await?;
    target.image(&f.binary)?;
    fs::write(f.target.join("a.bin"), b"changed-after-local-approval")?;
    let mut source = Process::spawn(f.agent(&changed, true), &changed, "source")?;
    source.wait_line("started by local MCP", 15).await?;
    source.image(&f.binary)?;
    assert!(!target.exit(15).await?.success());
    assert!(!source.exit(40).await?.success());
    assert_eq!(
        status_lines(&source.out)?.last().unwrap()["state"],
        "blocked"
    );
    assert_eq!(
        fs::read(f.target.join("a.bin"))?,
        b"changed-after-local-approval"
    );
    relay.signal(libc::SIGINT)?;
    assert!(relay.exit(10).await?.success());
    f.assert_no_target_row(&c)?;
    f.export(&changed, true)?;
    let (replacement, c) = f.prepare("stock-replace")?;
    assert_eq!(c.plan().files().len(), 1);
    assert!(c.member(0)?.1.job().overwrite);
    f.transfer(&replacement, &c, 1).await?;
    fs::write(f.source.join("a.bin"), b"not-sent")?;
    let (cancelled, cancel_catalog) = f.prepare("stock-cancel")?;
    let mut relay = f.relay(&cancelled).await?;
    let mut target = Process::spawn(f.agent(&cancelled, false), &cancelled, "target")?;
    target
        .wait_line("fleet directory target connected", 15)
        .await?;
    target.image(&f.binary)?;
    target.signal(libc::SIGSTOP)?;
    let mut source = Process::spawn(f.agent(&cancelled, true), &cancelled, "source")?;
    source.wait_line("started by local MCP", 15).await?;
    source.image(&f.binary)?;
    source.signal(libc::SIGINT)?;
    assert!(!source.exit(15).await?.success());
    let rows = status_lines(&source.out)?;
    assert_eq!(rows.last().unwrap()["state"], "cancelled");
    assert_eq!(rows.last().unwrap()["settled"], 0);
    assert_eq!(rows.last().unwrap()["cancelled"], 1);
    target.signal(libc::SIGCONT)?;
    if target.child.try_wait()?.is_none() {
        // The original source closed; the target may already exit on setup failure.
        let _ = target.signal(libc::SIGINT);
    }
    let _ = target.exit(12).await?;
    relay.signal(libc::SIGINT)?;
    assert!(relay.exit(10).await?.success());
    assert_eq!(fs::read(f.target.join("a.bin"))?, b"newer");
    f.assert_no_target_row(&cancel_catalog)?;
    f.export(&cancelled, true)?;
    eprintln!(
        "STOCK_DIRECTORY_THREE_PROCESS_PASS FIRST65 REPEAT0 REPLACE1 STALE_REJECT PREIMAGE_REJECT CANCEL_BEFORE_DATA"
    );
    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "requires a same-source FERROC_TEST_BINARY stock CLI"]
async fn stock_directories_only_and_nested_file_apply() -> Result<()> {
    let f = Fixture::new(2)?;
    let source_root = &f.source;
    let target_root = &f.target;
    fs::remove_file(source_root.join("a.bin"))?;
    fs::remove_file(source_root.join("b.bin"))?;
    let db = f.f.root.path().join("work/host.db");
    let initial_db = fs::read(&db)?;
    make_directory(&source_root.join("empty"))?;
    make_directory(&source_root.join("empty/nested"))?;
    let listener = tokio::net::TcpListener::bind(f.bind).await?;
    let (empty, catalog) = f.prepare_with_directories("stock-dir-only", true)?;
    assert_eq!(catalog.plan().directories(), ["empty", "empty/nested"]);
    assert!(catalog.plan().files().is_empty());
    let mut target = Process::spawn(f.agent(&empty, false), &empty, "missing-budget")?;
    assert_eq!(target.exit(10).await?.code(), Some(1));
    assert!(fs::read_to_string(&target.err)?.contains("maxDirectories"));
    assert!(!target_root.join("empty").exists());
    let path = empty.join("confirm.json");
    let mut approval: Value = serde_json::from_slice(&fs::read(&path)?)?;
    approval["maxDirectories"] = json!(1);
    save(&path, &approval)?;
    let mut target = Process::spawn(f.agent(&empty, false), &empty, "insufficient-budget")?;
    assert_eq!(target.exit(10).await?.code(), Some(1));
    assert!(fs::read_to_string(&target.err)?.contains("maxDirectories"));
    assert!(!target_root.join("empty").exists());
    approval["maxDirectories"] = json!(2);
    save(&path, &approval)?;
    let mut target = Process::spawn(f.agent(&empty, false), &empty, "target")?;
    assert!(
        target.exit(10).await?.success(),
        "{}",
        fs::read_to_string(&target.err)?
    );
    let report = fs::read_to_string(&target.err)?;
    assert!(report.contains("target prepared locally: 2 directories"));
    assert!(!report.contains("fleetTransferCompletion"));
    assert!(
        fs::read_dir(target_root.join("empty/nested"))?
            .next()
            .is_none()
    );
    assert_eq!(fs::read(&db)?, initial_db);
    let mut source = Process::spawn(f.agent(&empty, true), &empty, "source")?;
    assert!(
        source.exit(10).await?.success(),
        "{}",
        fs::read_to_string(&source.err)?
    );
    let status = &status_lines(&source.out)?[0];
    assert_eq!(status["settled"], 0);
    assert_eq!(status["plannedDirectories"], 2);
    assert_eq!(status["targetDirectoryPreparationObserved"], false);
    assert!(
        timeout(Duration::from_millis(100), listener.accept())
            .await
            .is_err()
    );
    drop(listener);
    make_directory(&source_root.join("with-files"))?;
    make_directory(&source_root.join("with-files/nested"))?;
    fs::write(
        source_root.join("with-files/nested/example.bin"),
        vec![7; 131073],
    )?;
    let (mixed, catalog) = f.prepare_with_directories("stock-dir-mixed", true)?;
    assert_eq!(
        catalog.plan().directories(),
        ["with-files", "with-files/nested"]
    );
    assert_eq!(catalog.plan().files().len(), 1);
    let path = mixed.join("confirm.json");
    let mut approval: Value = serde_json::from_slice(&fs::read(&path)?)?;
    approval["maxDirectories"] = json!(2);
    save(&path, &approval)?;
    f.transfer(&mixed, &catalog, 1).await?;
    let report = fs::read_to_string(mixed.join("target.stderr"))?;
    let ready = report
        .find("target prepared locally: 2 directories")
        .context("missing target directory event")?;
    let connected = report
        .find("target connected")
        .context("missing target connected event")?;
    assert!(ready < connected);
    assert!(
        fs::read_dir(target_root.join("empty/nested"))?
            .next()
            .is_none()
    );
    assert_eq!(
        fs::read(target_root.join("with-files/nested/example.bin"))?,
        vec![7; 131073]
    );

    eprintln!("STOCK_DIRECTORIES_PASS OFFLINE_TWO MIXED_TWO_AND_131073B NO_LOCAL_BUDGET_REFUSED");
    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "requires a same-source FERROC_TEST_BINARY stock CLI"]
async fn stock_file_mtime_requires_bilateral_policy_and_preserves_selected_ticks() -> Result<()> {
    use crate::fleet::file_mtime::FileMtimePolicy;
    use std::{fs::FileTimes, time::UNIX_EPOCH};
    let f = Fixture::new(2)?;
    let requested = UNIX_EPOCH + Duration::from_nanos(1_700_000_000_123_456_789);
    let selected = UNIX_EPOCH + Duration::from_nanos(1_700_000_000_000_000_000);
    let set_mtime = |p: &Path, t| -> Result<()> {
        fs::OpenOptions::new()
            .write(true)
            .open(p)?
            .set_times(FileTimes::new().set_modified(t))?;
        assert_eq!(fs::metadata(p)?.modified()?, t);
        Ok(())
    };
    set_mtime(&f.source.join("a.bin"), requested)?;
    set_mtime(&f.source.join("b.bin"), requested)?;
    let policy = FileMtimePolicy::RoundDown {
        quantum_ns: 1_000_000_000,
    };
    let (run, catalog) = f.prepare_with_mtime("stock-mtime", false, Some(policy))?;
    let path = run.join("confirm.json");
    let original: Value = serde_json::from_slice(&fs::read(&path)?)?;
    let listener = tokio::net::TcpListener::bind(f.bind).await?;
    for source in [true, false] {
        for (i, value) in [None, Some(FileMtimePolicy::Exact)].into_iter().enumerate() {
            let mut approval = original.clone();
            if let Some(value) = value {
                approval["fileMtime"] = json!(value);
            }
            save(&path, &approval)?;
            let name = format!("mtime-denied-{source}-{i}");
            let mut process = Process::spawn(f.agent(&run, source), &run, &name)?;
            assert_eq!(process.exit(10).await?.code(), Some(1));
            assert!(fs::read_to_string(&process.err)?.contains("local fileMtime approval differs"));
        }
    }
    assert!(
        timeout(Duration::from_millis(100), listener.accept())
            .await
            .is_err()
    );
    drop(listener);
    assert!(fs::read_dir(&f.target)?.next().is_none());
    let mut approved = original;
    approved["fileMtime"] = json!(policy);
    save(&path, &approved)?;
    f.transfer(&run, &catalog, 2).await?;
    for name in ["a.bin", "b.bin"] {
        assert_eq!(fs::metadata(f.target.join(name))?.modified()?, selected);
        assert_eq!(fs::metadata(f.source.join(name))?.modified()?, requested);
    }
    let (_, next) = f.prepare_with_mtime("stock-mtime-repeat", false, Some(policy))?;
    assert!(
        next.plan().files().is_empty(),
        "equal contents must not be copied for mtime alone"
    );
    eprintln!(
        "STOCK_FILE_MTIME_PASS TWO_ROUNDED RECEIPTS MATCHED FOUR_LOCAL_REFUSALS NO_MTIME_ONLY_COPY"
    );
    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "requires a same-source FERROC_TEST_BINARY stock CLI"]
async fn stock_directory_mtime_applies_after_final_children() -> Result<()> {
    use crate::fleet::file_mtime::FileMtimePolicy;
    use std::{fs::FileTimes, time::UNIX_EPOCH};
    let policy = FileMtimePolicy::RoundDown {
        quantum_ns: 1_000_000_000,
    };
    let f = Fixture::new(2)?;
    let stamp = |p: &Path, ns| -> Result<()> {
        fs::File::open(p)?
            .set_times(FileTimes::new().set_modified(UNIX_EPOCH + Duration::from_nanos(ns)))?;
        Ok(())
    };
    let approve = |run: &Path, catalog: &DirectoryCatalog| -> Result<()> {
        let path = run.join("confirm.json");
        let mut approval: Value = serde_json::from_slice(&fs::read(&path)?)?;
        approval["maxDirectories"] = json!(catalog.plan().directories().len());
        approval["directoryMtime"] = json!(policy);
        save(&path, &approval)
    };
    fs::remove_file(f.source.join("a.bin"))?;
    fs::remove_file(f.source.join("b.bin"))?;
    make_directory(&f.source.join("empty"))?;
    make_directory(&f.source.join("empty/nested"))?;
    stamp(&f.source.join("empty/nested"), 1_700_000_001_900_000_001)?;
    stamp(&f.source.join("empty"), 1_700_000_000_123_456_789)?;
    let (offline, catalog) =
        f.prepare_with_times("stock-dir-mtime-only", true, None, Some(policy))?;
    let confirmation = offline.join("confirm.json");
    let mut missing_policy: Value = serde_json::from_slice(&fs::read(&confirmation)?)?;
    missing_policy["maxDirectories"] = json!(catalog.plan().directories().len());
    save(&confirmation, &missing_policy)?;
    let listener = tokio::net::TcpListener::bind(f.bind).await?;
    for source in [true, false] {
        let mut denied = Process::spawn(
            f.agent(&offline, source),
            &offline,
            if source {
                "source-denied"
            } else {
                "target-denied"
            },
        )?;
        assert_eq!(denied.exit(10).await?.code(), Some(1));
        let error = fs::read_to_string(&denied.err)?;
        assert!(
            error.contains("local directoryMtime approval differs"),
            "source={source}: {error}"
        );
    }
    assert!(!f.target.join("empty").exists());
    approve(&offline, &catalog)?;
    let db = f.f.root.path().join("work/host.db");
    let initial_db = fs::read(&db)?;
    let mut target = Process::spawn(f.agent(&offline, false), &offline, "target")?;
    assert!(
        target.exit(10).await?.success(),
        "{}",
        fs::read_to_string(&target.err)?
    );
    let offline_log = fs::read_to_string(&target.err)?;
    assert!(offline_log.contains("target mtime verified locally: 2 directories"));
    assert!(!offline_log.contains("fleetTransferCompletion"));
    let mut source = Process::spawn(f.agent(&offline, true), &offline, "source")?;
    assert!(source.exit(10).await?.success());
    assert!(
        timeout(Duration::from_millis(100), listener.accept())
            .await
            .is_err()
    );
    drop(listener);
    assert_eq!(fs::read(&db)?, initial_db);
    for (name, secs) in [("empty", 1_700_000_000), ("empty/nested", 1_700_000_001)] {
        assert_eq!(
            fs::metadata(f.target.join(name))?.modified()?,
            UNIX_EPOCH + Duration::from_secs(secs)
        );
    }
    let retained = fs::metadata(f.target.join("empty"))?.modified()?;
    stamp(&f.source.join("empty"), 1_700_000_009_987_654_321)?;
    make_directory(&f.source.join("mixed"))?;
    make_directory(&f.source.join("mixed/child"))?;
    fs::write(f.source.join("mixed/child/payload.bin"), vec![7; 131073])?;
    stamp(&f.source.join("mixed/child"), 1_700_000_003_123_456_789)?;
    stamp(&f.source.join("mixed"), 1_700_000_002_987_654_321)?;
    let (mixed, catalog) =
        f.prepare_with_times("stock-dir-mtime-mixed", true, None, Some(policy))?;
    assert_eq!(catalog.plan().directories(), ["mixed", "mixed/child"]);
    approve(&mixed, &catalog)?;
    f.transfer(&mixed, &catalog, 1).await?;
    let log = fs::read_to_string(mixed.join("target.stderr"))?;
    let receipt = log
        .find("targetSettledLocally")
        .context("missing target receipt event")?;
    let mtimes = log
        .find("target mtime verified locally: 2 directories")
        .context("missing directory result")?;
    assert!(receipt < mtimes);
    for (name, secs) in [("mixed", 1_700_000_002), ("mixed/child", 1_700_000_003)] {
        assert_eq!(
            fs::metadata(f.target.join(name))?.modified()?,
            UNIX_EPOCH + Duration::from_secs(secs)
        );
    }
    assert_eq!(fs::metadata(f.target.join("empty"))?.modified()?, retained);
    eprintln!(
        "STOCK_DIRECTORY_MTIME_PASS OFFLINE2 MIXED2_131073B MATCHED_RECEIPTS EXISTING_UNCHANGED"
    );
    Ok(())
}
