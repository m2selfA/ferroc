use super::*;
use crate::{
    config::Policy,
    fleet::{
        directory_plan::tests::stream,
        fence::OwnerFence,
        job::{JobSpec, RoutePolicy},
        manifest::{EntryKind, ManifestEntry},
    },
};
use serde_json::{Value, json};
use std::fs;
use uuid::Uuid;

struct Fixture {
    ns: PathBuf,
    files: PathBuf,
    runtime: Runtime,
    _temp: tempfile::TempDir,
}

impl Fixture {
    fn new(rows: [usize; 2]) -> Result<Self> {
        let temp = tempfile::tempdir()?;
        let files = temp.path().canonicalize()?;
        let ns = files.join("managed");
        let namespace = DirectoryNamespace::create(&ns)?;
        let mut roots = Vec::new();
        for (name, count) in ["alpha", "beta"].into_iter().zip(rows) {
            namespace.create_partition(name)?;
            let (data, db) = namespace.partition_paths(name)?;
            roots.extend([data.clone(), db.parent().unwrap().into()]);
            let owner = OwnerFence::acquire(&db)?;
            let mut conn = owner.open_connection()?;
            let mut j = conn.journal()?;
            for i in 0..count {
                let path = data.join(format!("history-{i:03}"));
                let path = path.to_str().unwrap();
                let path = path.strip_prefix(r"\\?\").unwrap_or(path);
                let job = JobSpec {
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
                };
                assert!(j.admit(job, 100)?.0);
            }
        }
        Ok(Self {
            ns,
            files,
            runtime: Runtime::new(Policy::new(roots, false)?),
            _temp: temp,
        })
    }

    fn entry(
        &self,
        tag: &str,
        name: &str,
        root: &str,
        device: &str,
        count: usize,
    ) -> Result<Value> {
        let target = self.ns.join("data").join(root);
        let root = target.to_str().unwrap();
        let source = format!("/source/{tag}");
        let src = self.files.join(format!("{tag}-source.ndjson"));
        let dst = self.files.join(format!("{tag}-target.ndjson"));
        let constraints = self.files.join(format!("{tag}-constraints.json"));
        let entries = (0..count)
            .map(|i| ManifestEntry {
                path: format!("next-{i:02}"),
                kind: EntryKind::File {
                    size: 3,
                    mtime_ns: 100,
                    sha256: Some([1; 32]),
                },
            })
            .collect();
        for (file, pages) in [
            (&src, stream("source", &source, entries)),
            (&dst, stream(device, root, vec![])),
        ] {
            fs::write(
                file,
                pages
                    .into_iter()
                    .map(|p| p.to_string() + "\n")
                    .collect::<String>(),
            )?;
        }
        fs::write(
            &constraints,
            serde_json::to_vec(
                &json!({"version":1,"source":{"deviceId":"source","root":source,"alias":"data"},"target":{"deviceId":device,"root":root,"alias":"data"},"maxSelectedFiles":16,"maxSelectedBytes":100}),
            )?,
        )?;
        Ok(
            json!({"name":name,"sourceObservation":src,"targetObservation":dst,"constraints":constraints,"batchFiles":2}),
        )
    }

    fn request(&self, entries: Vec<Value>) -> Value {
        json!({"version":1,"namespace":self.ns,"partitions":entries})
    }

    fn run(&self, request: Value, out: &mut Vec<u8>) -> Result<()> {
        use clap::Parser;
        #[derive(Parser)]
        struct Command {
            #[command(flatten)]
            args: crate::fleet::directory_cli::DirectoryArgs,
        }
        let path = self.files.join("set.json");
        fs::write(&path, serde_json::to_vec(&request)?)?;
        let command = Command::try_parse_from([
            "fleet-dir",
            "capacity-set",
            "--request",
            path.to_str().unwrap(),
        ])?;
        crate::fleet::directory_cli::run(&self.runtime, command.args, out)
    }

    fn db(&self, name: &str) -> PathBuf {
        self.ns.join("state").join(name).join("host.db")
    }
}

#[test]
fn separate_partitions_keep_request_order_batches_and_db_bytes() -> Result<()> {
    let f = Fixture::new([124, 127])?;
    let before = [fs::read(f.db("alpha"))?, fs::read(f.db("beta"))?];
    let b = f.entry("b", "beta", "beta", "target", 1)?;
    let a = f.entry("a", "alpha", "alpha", "target", 3)?;
    let mut out = vec![];
    f.run(f.request(vec![b, a]), &mut out)?;
    let v: Value = serde_json::from_slice(&out)?;
    assert_eq!(v["kind"], "directoryCapacitySet");
    assert_eq!(v["status"], "fitsObservedCapacity");
    assert_eq!(v["observationScope"], "sequentialLocalPartitionReads");
    assert_eq!(v["shortfalls"], json!([]));
    for key in ["authorization", "reservation", "applySupported"] {
        assert_eq!(v[key], false);
    }
    assert_eq!(v["partitions"][0]["partition"], "beta");
    assert_eq!(v["partitions"][0]["observedRows"], 127);
    assert_eq!(
        v["partitions"][0]["batches"][0]["paths"],
        json!(["next-00"])
    );
    assert_eq!(v["partitions"][1]["partition"], "alpha");
    assert_eq!(v["partitions"][1]["observedRows"], 124);
    assert_eq!(
        v["partitions"][1]["batches"][1]["paths"],
        json!(["next-02"])
    );
    assert_eq!([fs::read(f.db("alpha"))?, fs::read(f.db("beta"))?], before);
    Ok(())
}

#[test]
fn spare_slots_are_not_pooled_and_all_batches_are_suppressed() -> Result<()> {
    let f = Fixture::new([0, 128])?;
    let a = f.entry("a", "alpha", "alpha", "target", 1)?;
    let b = f.entry("b", "beta", "beta", "target", 2)?;
    let mut out = vec![];
    f.run(f.request(vec![a, b]), &mut out)?;
    let v: Value = serde_json::from_slice(&out)?;
    assert_eq!(v["status"], "exceedsObservedCapacity");
    assert_eq!(
        v["shortfalls"],
        json!([{"partition":"beta","missingSlots":2}])
    );
    assert_eq!(v["partitions"][0]["remainingSlots"], 128);
    assert!(
        v["partitions"]
            .as_array()
            .unwrap()
            .iter()
            .all(|p| p["batches"] == json!([]))
    );
    Ok(())
}

#[test]
fn wrong_scope_mixed_device_or_busy_db_never_emits_partial_json() -> Result<()> {
    let f = Fixture::new([0, 0])?;
    let a = f.entry("a", "alpha", "alpha", "target", 1)?;
    let other = f.entry("wrong", "beta", "alpha", "target", 1)?;
    let device = f.entry("device", "beta", "beta", "other", 1)?;
    let b = f.entry("b", "beta", "beta", "target", 1)?;
    let owner = OwnerFence::acquire(&f.db("beta"))?;
    for (item, expected) in [
        (other, "different partition"),
        (device, "mixes target devices"),
        (b, "owner fence busy"),
    ] {
        let mut out = vec![];
        let err = f
            .run(f.request(vec![a.clone(), item]), &mut out)
            .unwrap_err();
        assert!(format!("{err:#}").contains(expected), "{err:#}");
        assert!(out.is_empty());
    }
    drop(owner);
    Ok(())
}

#[test]
fn duplicate_names_unknown_fields_and_oversized_sets_are_rejected() -> Result<()> {
    let f = Fixture::new([0, 0])?;
    let a = f.entry("a", "alpha", "alpha", "target", 0)?;
    let mut db_override = a.clone();
    db_override["db"] = json!(f.db("beta"));
    for (request, expected) in [
        (
            f.request(vec![a.clone(), a.clone()]),
            "duplicate capacity set partition",
        ),
        (
            f.request(vec![a; MAX_PARTITIONS + 1]),
            "invalid capacity set version or partition count",
        ),
        (f.request(vec![db_override]), "unknown field"),
    ] {
        let mut out = vec![];
        let err = f.run(request, &mut out).unwrap_err();
        assert!(format!("{err:#}").contains(expected), "{err:#}");
        assert!(out.is_empty());
    }
    Ok(())
}
