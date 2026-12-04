use super::*;
use crate::{
    config::Policy,
    fleet::{
        directory_cli,
        directory_plan::tests::stream,
        manifest::{EntryKind, ManifestEntry},
    },
    runtime::Runtime,
};
use clap::Parser;
use serde_json::{Value, json};

struct Fixture {
    _tmp: tempfile::TempDir,
    root: PathBuf,
    namespace: PathBuf,
}

impl Fixture {
    fn new() -> Result<Self> {
        let temp = tempfile::tempdir()?;
        let root = temp.path().canonicalize()?;
        let namespace = root.join("absent-namespace");
        Ok(Self {
            _tmp: temp,
            root,
            namespace,
        })
    }

    fn member(&self, name: &str, device: &str) -> Result<Value> {
        let source_root = self.root.join("absent-source").join(name);
        let target_root = self.namespace.join("data").join(name);
        let source = self.root.join(format!("{name}-source.ndjson"));
        let target = self.root.join(format!("{name}-target.ndjson"));
        let constraints = self.root.join(format!("{name}-constraints.json"));
        let entries = vec![ManifestEntry {
            path: "leaf.bin".into(),
            kind: EntryKind::File {
                size: 3,
                mtime_ns: 100,
                sha256: Some([3; 32]),
            },
        }];
        for (file, data) in [
            (
                &source,
                stream("source", source_root.to_str().unwrap(), entries),
            ),
            (
                &target,
                stream(device, target_root.to_str().unwrap(), vec![]),
            ),
        ] {
            fs::write(
                file,
                data.into_iter()
                    .map(|p| p.to_string() + "\n")
                    .collect::<String>(),
            )?;
        }
        fs::write(
            &constraints,
            serde_json::to_vec(
                &json!({"version":1,"source":{"deviceId":"source","root":source_root,"alias":"data"},"target":{"deviceId":device,"root":target_root,"alias":"data"},"maxSelectedFiles":16,"maxSelectedBytes":100}),
            )?,
        )?;
        Ok(
            json!({"name":name,"sourceObservation":source,"targetObservation":target,"constraints":constraints,"batchFiles":2}),
        )
    }

    fn group(&self, group: &str, entries: &[(&Value, usize)]) -> Result<Value> {
        let request = self.root.join(format!("{group}-request.json"));
        let report = self.root.join(format!("{group}-report.json"));
        let raw = serde_json::to_vec(
            &json!({"version":1,"namespace":self.namespace,"partitions":entries.iter().map(|(part,_)|part).collect::<Vec<_>>() }),
        )?;
        let mut plans = Vec::new();
        for (part, used) in entries {
            let part: capacity_set::Partition = serde_json::from_value((*part).clone())?;
            let review = directory_plan::from_files(
                &part.source_observation,
                &part.target_observation,
                &part.constraints,
            )?;
            let plan = directory_capacity::build(&review, &part.name, *used, part.batch_files)?;
            plans.push((part.name, plan));
        }
        let mut result = serde_json::to_vec(&capacity_set::summarize(plans))?;
        result.push(b'\n');
        fs::write(&request, &raw)?;
        fs::write(&report, &result)?;
        Ok(
            json!({"request":request,"requestSha256":sha(&raw),"report":report,"reportSha256":sha(&result)}),
        )
    }

    fn run(&self, expected: &[&str], groups: &[Value], out: &mut Vec<u8>) -> Result<()> {
        #[derive(Parser)]
        struct Command {
            #[command(flatten)]
            args: directory_cli::DirectoryArgs,
        }
        let request = self.root.join("index.json");
        fs::write(
            &request,
            serde_json::to_vec(
                &json!({"version":1,"namespace":self.namespace,"expectedPartitions":expected,"groups":groups}),
            )?,
        )?;
        let args = Command::try_parse_from([
            "fleet-dir",
            "capacity-index",
            "--request",
            request.to_str().unwrap(),
        ])?
        .args;
        directory_cli::run(
            &Runtime::new(Policy::new(vec![self.root.clone()], false)?),
            args,
            out,
        )
    }

    fn rejects(&self, expected: &[&str], groups: &[Value], error: &str) -> Result<()> {
        let mut out = vec![];
        let err = self.run(expected, groups, &mut out).unwrap_err();
        assert!(format!("{err:#}").contains(error), "{err:#}");
        assert!(out.is_empty());
        Ok(())
    }
}

fn replace_json(group: &mut Value, kind: &str, edit: impl FnOnce(&mut Value)) -> Result<()> {
    let path = PathBuf::from(group[kind].as_str().unwrap());
    let mut data = serde_json::from_slice(&fs::read(&path)?)?;
    edit(&mut data);
    let mut raw = serde_json::to_vec(&data)?;
    raw.push(b'\n');
    fs::write(path, &raw)?;
    group[format!("{kind}Sha256")] = json!(sha(&raw));
    Ok(())
}

#[test]
fn indexed_groups_rebuild_from_archives_without_existing_db_or_namespace() -> Result<()> {
    let f = Fixture::new()?;
    let a = f.member("alpha", "target")?;
    let b = f.member("beta", "target")?;
    let groups = [f.group("one", &[(&b, 128)])?, f.group("two", &[(&a, 127)])?];
    let mut out = vec![];
    f.run(&["alpha", "beta"], &groups, &mut out)?;
    let v: Value = serde_json::from_slice(&out)?;
    assert_eq!(v["kind"], "directoryCapacityIndex");
    assert_eq!(v["observationScope"], "archivedCapacitySetReports");
    assert_eq!(v["partitions"], 2);
    assert_eq!(v["groups"][0]["members"][0]["partition"], "beta");
    assert_eq!(v["groups"][0]["members"][0]["missingSlots"], 1);
    assert_eq!(v["groups"][1]["reportSha256"], groups[1]["reportSha256"]);
    assert_eq!(v["groups"][1]["members"][0]["observedRows"], 127);
    for (key, path) in [
        ("sourceObservationSha256", "sourceObservation"),
        ("targetObservationSha256", "targetObservation"),
        ("constraintsSha256", "constraints"),
    ] {
        assert_eq!(
            v["groups"][1]["members"][0][key],
            sha(&fs::read(a[path].as_str().unwrap())?)
        );
    }
    for flag in ["authorization", "reservation", "applySupported"] {
        assert_eq!(v[flag], false);
    }
    assert!(!f.namespace.exists());
    Ok(())
}

#[test]
fn duplicate_missing_and_unexpected_partitions_emit_nothing() -> Result<()> {
    let f = Fixture::new()?;
    let a = f.member("alpha", "target")?;
    let g = f.group("one", &[(&a, 0)])?;
    f.rejects(
        &["alpha", "beta"],
        std::slice::from_ref(&g),
        "missing expected",
    )?;
    f.rejects(
        &["alpha", "beta"],
        &[g.clone(), g.clone()],
        "unexpected or repeated",
    )?;
    f.rejects(
        &["beta"],
        std::slice::from_ref(&g),
        "unexpected or repeated",
    )?;
    f.rejects(&["alpha", "alpha"], &[g], "duplicate expected")?;
    Ok(())
}

#[test]
fn validates_exact_archive_pins_and_rejects_repinned_report_forgery() -> Result<()> {
    let f = Fixture::new()?;
    let a = f.member("alpha", "target")?;
    let mut group = f.group("one", &[(&a, 0)])?;
    for k in ["requestSha256", "reportSha256"] {
        let mut invalid = group.clone();
        invalid[k] = json!("0".repeat(64));
        f.rejects(&["alpha"], &[invalid], "SHA-256 mismatch")?;
    }
    replace_json(&mut group, "report", |v| v["authorization"] = json!(true))?;
    f.rejects(&["alpha"], &[group], "report differs")
}

#[test]
fn changed_observation_and_misrouted_partition_are_rejected() -> Result<()> {
    let f = Fixture::new()?;
    let a = f.member("alpha", "target")?;
    let report = f.group("one", &[(&a, 0)])?;
    let src = a["sourceObservation"].as_str().unwrap();
    let mut bytes = fs::read(src)?;
    bytes.insert(0, b' ');
    fs::write(src, bytes)?;
    f.rejects(&["alpha"], &[report], "report differs")?;
    let mut moved = a;
    moved["name"] = json!("beta");
    let invalid = f.group("two", &[(&moved, 0)])?;
    f.rejects(&["beta"], &[invalid], "target root does not match")
}

#[test]
fn rejects_cross_group_device_and_namespace_drift() -> Result<()> {
    let f = Fixture::new()?;
    let a = f.member("alpha", "target")?;
    let b = f.member("beta", "other-target")?;
    let one = f.group("one", &[(&a, 0)])?;
    let mut two = f.group("two", &[(&b, 0)])?;
    f.rejects(
        &["alpha", "beta"],
        &[one.clone(), two.clone()],
        "mixes target devices",
    )?;
    replace_json(&mut two, "request", |v| {
        v["namespace"] = json!(f.root.join("different"))
    })?;
    f.rejects(
        &["alpha", "beta"],
        &[one, two],
        "namespace, version or size mismatch",
    )
}

#[test]
fn file_and_total_artifact_limits_are_enforced_before_read() -> Result<()> {
    let f = Fixture::new()?;
    let p = f.root.join("bounded");
    fs::write(&p, b"1234")?;
    let mut budget = 8;
    assert_eq!(read_artifact(&p, 4, &mut budget)?, b"1234");
    assert_eq!(budget, 4);
    assert!(read_artifact(&p, 3, &mut budget).is_err());
    assert_eq!(read_artifact(&p, 4, &mut budget)?, b"1234");
    assert!(read_artifact(&p, 4, &mut budget).is_err());
    Ok(())
}
