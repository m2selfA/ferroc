use super::*;
use crate::{config::Policy, fleet::file_mtime::unix_nanos, runtime::Runtime};
use serde_json::{Value, json};
use std::{fs, io::Cursor, sync::Arc};

fn read(value: &Value) -> Result<ImportedObservation> {
    let mut bytes = serde_json::to_vec(value)?;
    bytes.push(b'\n');
    read_observation(Cursor::new(bytes))
}

#[tokio::test]
async fn native_directory_mtime_profile_is_local_bounded_and_digest_bound() -> Result<()> {
    use crate::fleet::directory_service::DirectoryConfig;
    let temp = tempfile::tempdir()?;
    let root = temp.path().join("root");
    fs::create_dir(&root)?;
    fs::create_dir(root.join("empty"))?;
    fs::create_dir(root.join("skipped"))?;
    fs::write(root.join("skipped/private.bin"), b"excluded")?;
    fs::write(root.join("payload"), b"abc")?;
    let before = fs::metadata(root.join("empty"))?.modified()?;
    let observed_ns = i64::try_from(unix_nanos(before))?;
    let runtime = Arc::new(Runtime::new(Policy::new(vec![root.clone()], false)?));
    let config: DirectoryConfig = serde_json::from_value(
        json!({"version":1,"deviceId":"local-meta-test","roots":[
            {"alias":"legacy","root":root,"exclusions":["skipped"]},
            {"alias":"dated","root":root,"exclusions":["skipped"],"limits":{"includeDirectoryMtime":true}}
        ]}),
    )?;
    runtime.open_fleet_directory(config)?;
    let injected = runtime
        .call(
            "directory_scan",
            json!({"action":"start","alias":"legacy","includeDirectoryMtime":true}),
        )
        .await;
    assert_eq!(injected.is_error, Some(true));
    let default = runtime
        .call(
            "directory_scan",
            json!({"action":"start", "alias":"legacy"}),
        )
        .await;
    let actual = runtime
        .call("directory_scan", json!({"action":"start", "alias":"dated"}))
        .await;
    assert_eq!(default.is_error, None);
    assert_eq!(actual.is_error, None);
    let default: Value = serde_json::from_str(
        default.content[0]["text"]
            .as_str()
            .context("scan result text missing")?,
    )?;
    let actual: Value = serde_json::from_str(
        actual.content[0]["text"]
            .as_str()
            .context("scan result text missing")?,
    )?;
    assert!(
        default["descriptor"]["limits"]
            .get("includeDirectoryMtime")
            .is_none()
    );
    assert_eq!(
        default["page"]["entries"][0],
        json!({"path":"empty","kind":{"kind":"directory"}})
    );
    assert_eq!(
        actual["descriptor"]["limits"]["includeDirectoryMtime"],
        true
    );
    assert_eq!(
        actual["page"]["entries"][0],
        json!({"path":"empty","kind":{"kind":"directoryWithMtime","mtimeNs":observed_ns}})
    );
    let old = read(&default)?;
    let current = read(&actual)?;
    assert_ne!(old.manifest_digest, current.manifest_digest);
    assert_eq!(current.manifest.len(), 2);
    assert_eq!(current.descriptor.bytes_hashed, 3);
    let diff = super::super::manifest::diff(
        &old.manifest,
        &current.manifest,
        super::super::manifest::Comparison::Checksum,
    )?;
    assert!(diff.changes().is_empty() && diff.retained_target_only().is_empty());
    let mut changed = actual.clone();
    changed["page"]["entries"][0]["kind"]["mtimeNs"] = json!(observed_ns - 1);
    assert!(
        read(&changed)
            .unwrap_err()
            .to_string()
            .contains("manifest digest mismatch")
    );
    let mut wrong_profile = actual;
    wrong_profile["descriptor"]["limits"]["includeDirectoryMtime"] = json!(false);
    assert!(
        read(&wrong_profile)
            .unwrap_err()
            .to_string()
            .contains("differs from scan profile")
    );
    let mut false_claim = default;
    false_claim["descriptor"]["limits"]["includeDirectoryMtime"] = json!(true);
    assert!(
        read(&false_claim)
            .unwrap_err()
            .to_string()
            .contains("differs from scan profile")
    );
    assert_eq!(fs::metadata(root.join("empty"))?.modified()?, before);
    assert_eq!(fs::read(root.join("skipped/private.bin"))?, b"excluded");
    runtime.shutdown().await;
    Ok(())
}
