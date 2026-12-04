use super::*;
use crate::{
    fleet::{
        directory_plan::{EndpointExpectation, PlanConstraints, tests::stream},
        fence::OwnerFence,
        job::{JobSpec, RoutePolicy},
        manifest::{EntryKind, ManifestEntry},
    },
    runtime::Runtime,
};
use std::fs;
use uuid::Uuid;

struct Fixture {
    root: PathBuf,
    args: CapacityArgs,
    runtime: Runtime,
    _temp: tempfile::TempDir,
}
impl Fixture {
    fn new() -> Result<Self> {
        let temp = tempfile::tempdir()?;
        let work = temp.path().canonicalize()?;
        let ns = work.join("managed");
        DirectoryNamespace::create(&ns)?.create_partition("alpha")?;
        let root = ns.join("data/alpha");
        let db = ns.join("state/alpha/host.db");
        let runtime = Runtime::new(Policy::new(
            vec![root.clone(), db.parent().unwrap().into()],
            false,
        )?);
        let args = CapacityArgs {
            source_observation: work.join("source.ndjson"),
            target_observation: work.join("target.ndjson"),
            constraints: work.join("constraints.json"),
            namespace: ns,
            partition: "alpha".into(),
            db,
            batch_files: 2,
        };
        Ok(Self {
            root,
            args,
            runtime,
            _temp: temp,
        })
    }
    fn job(&self, i: usize) -> JobSpec {
        let destination = self.root.join(format!("history-{i:03}"));
        let path = destination.to_str().unwrap();
        let path = path.strip_prefix(r"\\?\").unwrap_or(path);
        JobSpec {
            version: 2,
            fleet_id: Uuid::new_v4(),
            source_device: [1; 32],
            target_device: [2; 32],
            transfer_id: Uuid::new_v4(),
            file_id: Uuid::new_v4(),
            source_path: "/source/history".into(),
            destination_path: path.into(),
            bytes_total: 3,
            sha256: [3; 32],
            overwrite: false,
            pre_image_sha256: None,
            route: RoutePolicy::RelayOnly,
            deadline_ms: 10000,
            idempotency_key: format!("history-{i}"),
        }
    }
    fn initialize(&self, from: usize, to: usize) -> Result<()> {
        let owner = OwnerFence::acquire(&self.args.db)?;
        let mut conn = owner.open_connection()?;
        let mut j = conn.journal()?;
        for i in from..to {
            assert!(j.admit(self.job(i), 100)?.0);
        }
        Ok(())
    }
    fn input(&self, count: usize, quick: bool) -> Result<()> {
        let root = self.root.to_str().unwrap();
        let files = (0..count)
            .map(|i| ManifestEntry {
                path: format!("next-{i}"),
                kind: EntryKind::File {
                    size: i as u64 + 1,
                    mtime_ns: 100,
                    sha256: Some([1; 32]),
                },
            })
            .collect();
        for (p, records) in [
            (
                &self.args.source_observation,
                stream("source", "/source", files),
            ),
            (
                &self.args.target_observation,
                stream("target", root, vec![]),
            ),
        ] {
            fs::write(
                p,
                records
                    .into_iter()
                    .map(|r| r.to_string() + "\n")
                    .collect::<String>(),
            )?;
        }
        let constraints = PlanConstraints {
            version: 1,
            source: EndpointExpectation {
                device_id: "source".into(),
                root: "/source".into(),
                alias: "data".into(),
            },
            target: EndpointExpectation {
                device_id: "target".into(),
                root: root.into(),
                alias: "data".into(),
            },
            quick,
            allow_replace: false,
            max_selected_files: 16,
            max_selected_bytes: 1024,
        };
        fs::write(&self.args.constraints, serde_json::to_vec(&constraints)?)?;
        Ok(())
    }
    fn plan(&self) -> Result<serde_json::Value> {
        Ok(serde_json::to_value(
            self.runtime.plan_directory_capacity(&self.args)?,
        )?)
    }
}

#[test]
fn capacity_does_not_replenish_at_batch_boundaries() -> Result<()> {
    let f = Fixture::new()?;
    f.initialize(0, 124)?;
    f.input(4, false)?;
    let db = fs::read(&f.args.db)?;
    let p = f.plan()?;
    assert_eq!(p["observedRows"], 124);
    assert_eq!(p["remainingSlots"], 4);
    assert_eq!(p["rowLimit"], 128);
    assert_eq!(p["status"], "fitsObservedCapacity");
    assert_eq!(
        p["batches"],
        serde_json::json!([
            {"firstFileIndex":0,"paths":["next-0","next-1"],"bytes":3},
            {"firstFileIndex":2,"paths":["next-2","next-3"],"bytes":7}
        ])
    );
    for k in ["authorization", "reservation", "applySupported"] {
        assert_eq!(p[k], false);
    }
    f.input(5, false)?;
    let refused = f.plan()?;
    assert_eq!(refused["status"], "exceedsObservedCapacity");
    assert_eq!(refused["selectedFiles"], 5);
    assert_eq!(refused["batches"], serde_json::json!([]));
    assert_eq!(fs::read(&f.args.db)?, db);
    assert!(f.root.read_dir()?.next().is_none());
    Ok(())
}

#[test]
fn exact_row_boundaries_include_zero_file_plan() -> Result<()> {
    let f = Fixture::new()?;
    f.initialize(0, 127)?;
    f.input(1, false)?;
    assert_eq!(f.plan()?["status"], "fitsObservedCapacity");
    f.initialize(127, 128)?;
    assert_eq!(f.plan()?["status"], "exceedsObservedCapacity");
    f.input(0, false)?;
    let zero = f.plan()?;
    assert_eq!(zero["observedRows"], 128);
    assert_eq!(zero["remainingSlots"], 0);
    assert_eq!(zero["status"], "fitsObservedCapacity");
    assert_eq!(zero["batches"], serde_json::json!([]));
    Ok(())
}

#[test]
fn virgin_and_busy_databases_never_report_spare_capacity() -> Result<()> {
    let f = Fixture::new()?;
    f.input(1, false)?;
    let db = fs::read(&f.args.db)?;
    assert!(format!("{:#}", f.plan().unwrap_err()).contains("initialized, valid target journal"));
    assert_eq!(fs::read(&f.args.db)?, db);
    f.initialize(0, 0)?;
    let owner = OwnerFence::acquire(&f.args.db)?;
    assert!(format!("{:#}", f.plan().unwrap_err()).contains("owner fence busy"));
    drop(owner);
    assert_eq!(f.plan()?["remainingSlots"], 128);
    Ok(())
}

#[test]
fn debt_and_wrong_scope_do_not_produce_a_capacity_plan() -> Result<()> {
    let mut f = Fixture::new()?;
    f.input(1, false)?;
    let scope = DirectoryNamespace::open(&f.args.namespace)?
        .check_partition("alpha", &f.root, &f.args.db)?;
    let host = f
        .runtime
        .open_directory_host(std::sync::Arc::new(scope), InventoryLimits::default())?;
    host.resume()?;
    assert!(host.admit(f.job(0), 100)?.new_job);
    host.close()?;
    drop(host);
    let before = fs::read(&f.args.db)?;
    assert!(format!("{:#}", f.plan().unwrap_err()).contains("unresolved inventory or debt"));
    assert_eq!(fs::read(&f.args.db)?, before);
    f.args.partition = "other".into();
    assert!(format!("{:#}", f.plan().unwrap_err()).contains("differs from the assigned partition"));
    Ok(())
}

#[test]
fn rejects_quick_mode_and_invalid_batch_size() -> Result<()> {
    let mut f = Fixture::new()?;
    f.input(1, true)?;
    assert!(format!("{:#}", f.plan().unwrap_err()).contains("unblocked checksum plan"));
    f.args.batch_files = 0;
    assert!(format!("{:#}", f.plan().unwrap_err()).contains("invalid capacity batch size"));
    Ok(())
}

#[test]
fn cli_capacity_command_dispatches_actual_observation() -> Result<()> {
    use clap::Parser;
    #[derive(Parser)]
    struct Command {
        #[command(flatten)]
        args: crate::fleet::directory_cli::DirectoryArgs,
    }
    let f = Fixture::new()?;
    f.initialize(0, 2)?;
    f.input(1, false)?;
    let p = &f.args;
    let argv = [
        "fleet-dir",
        "capacity-plan",
        "--source-observation",
        p.source_observation.to_str().unwrap(),
        "--target-observation",
        p.target_observation.to_str().unwrap(),
        "--constraints",
        p.constraints.to_str().unwrap(),
        "--namespace",
        p.namespace.to_str().unwrap(),
        "--partition",
        "alpha",
        "--db",
        p.db.to_str().unwrap(),
    ];
    let mut out = Vec::new();
    crate::fleet::directory_cli::run(&f.runtime, Command::try_parse_from(argv)?.args, &mut out)?;
    let result: serde_json::Value = serde_json::from_slice(&out)?;
    assert_eq!(result["kind"], "directoryCapacityPlan");
    assert_eq!(result["observedRows"], 2);
    assert_eq!(result["remainingSlots"], 126);
    assert_eq!(result["authorization"], false);
    Ok(())
}
