use super::*;
use crate::config::Policy;
fn fixture() -> (tempfile::TempDir, Arc<Runtime>, PathBuf) {
    let t = tempfile::tempdir().unwrap();
    let root = t.path().join("root");
    std::fs::create_dir(&root).unwrap();
    std::fs::write(root.join("a"), b"abc").unwrap();
    std::fs::write(root.join("b"), b"defg").unwrap();
    let rt = Arc::new(Runtime::new(
        Policy::new(vec![root.clone()], false).unwrap(),
    ));
    (t, rt, root)
}
fn config(rt: &Arc<Runtime>, root: &Path) {
    let c:DirectoryConfig=serde_json::from_value(json!({"version":1,"deviceId":"test-device","roots":[{"alias":"data","root":root,"exclusions":[],"limits":{"pageEntries":1}}]})).unwrap();
    rt.open_fleet_directory(c).unwrap();
}
fn service(rt: &Runtime) -> Arc<DirectoryService> {
    rt.fleet_source_guard()
        .unwrap()
        .directory
        .as_ref()
        .unwrap()
        .clone()
}
#[tokio::test]
async fn optin_scan_pages_are_readonly_and_keep_actual_hashes() {
    let (_t, rt, root) = fixture();
    assert!(
        !rt.tools_for()
            .unwrap()
            .iter()
            .any(|x| x.name == "directory_scan")
    );
    config(&rt, &root);
    assert_eq!(
        rt.tools_for()
            .unwrap()
            .iter()
            .filter(|x| x.name == "directory_scan")
            .count(),
        1
    );
    let svc = service(&rt);
    let first = svc
        .call(json!({"action":"start","alias":"data"}))
        .await
        .unwrap();
    assert_eq!(first["page"]["totalEntries"], 2);
    assert_eq!(first["descriptor"]["bytesHashed"], 7);
    let next=svc.call(json!({"action":"page","scanId":first["page"]["scanId"],"cursor":first["page"]["nextCursor"]})).await.unwrap();
    assert_eq!(next["page"]["offset"], 1);
    assert!(next["page"]["nextCursor"].is_null());
    assert_eq!(std::fs::read(root.join("a")).unwrap(), b"abc");
    assert_eq!(std::fs::read(root.join("b")).unwrap(), b"defg");
    assert_eq!(std::fs::read_dir(&root).unwrap().count(), 2);
    println!("DIRECTORY_LOCAL_SCAN two_entries bytes7 pages2 target_writes0");
}
#[tokio::test]
async fn remote_root_injection_unknown_alias_cursor_and_restart_owner_are_refused() {
    let (_t, rt, root) = fixture();
    config(&rt, &root);
    let svc = service(&rt);
    assert!(
        svc.call(json!({"action":"start","alias":"data","root":"/"}))
            .await
            .is_err()
    );
    assert!(
        svc.call(json!({"action":"start","alias":"unknown"}))
            .await
            .is_err()
    );
    let a = svc
        .call(json!({"action":"start","alias":"data"}))
        .await
        .unwrap();
    assert!(
        svc.call(json!({"action":"page","scanId":Uuid::new_v4(),"cursor":a["page"]["nextCursor"]}))
            .await
            .is_err()
    );
    assert!(
        svc.call(json!({"action":"page","scanId":a["page"]["scanId"],"cursor":"00".repeat(40)}))
            .await
            .is_err()
    );
    let b = svc
        .call(json!({"action":"start","alias":"data"}))
        .await
        .unwrap();
    assert_ne!(a["page"]["scanId"], b["page"]["scanId"]);
    assert!(
        svc.call(
            json!({"action":"page","scanId":a["page"]["scanId"],"cursor":a["page"]["nextCursor"]})
        )
        .await
        .is_err()
    );
}
#[tokio::test]
async fn failed_scan_invalidates_previous_cache_and_never_means_empty() {
    let (_t, rt, root) = fixture();
    config(&rt, &root);
    let svc = service(&rt);
    let a = svc
        .call(json!({"action":"start","alias":"data"}))
        .await
        .unwrap();
    std::fs::rename(&root, root.with_extension("moved")).unwrap();
    assert!(
        svc.call(json!({"action":"start","alias":"data"}))
            .await
            .is_err()
    );
    assert!(
        svc.call(
            json!({"action":"page","scanId":a["page"]["scanId"],"cursor":a["page"]["nextCursor"]})
        )
        .await
        .is_err()
    );
}
#[tokio::test]
async fn expiration_busy_and_shutdown_never_reopen_scan() {
    let (_t, rt, root) = fixture();
    config(&rt, &root);
    let svc = service(&rt);
    let a = svc
        .call(json!({"action":"start","alias":"data"}))
        .await
        .unwrap();
    svc.state.lock().unwrap().cached.as_mut().unwrap().until =
        Instant::now() - Duration::from_secs(1);
    assert!(
        svc.call(
            json!({"action":"page","scanId":a["page"]["scanId"],"cursor":a["page"]["nextCursor"]})
        )
        .await
        .is_err()
    );
    svc.busy.store(true, Ordering::SeqCst);
    assert!(
        svc.call(json!({"action":"start","alias":"data"}))
            .await
            .is_err()
    );
    svc.busy.store(false, Ordering::SeqCst);
    rt.shutdown().await;
    assert!(
        svc.call(json!({"action":"start","alias":"data"}))
            .await
            .is_err()
    );
}
#[test]
fn config_rejects_role_drift_unbounded_input_and_outside_policy() {
    let (t, rt, root) = fixture();
    let p = t.path().join("cfg.json");
    let v = json!({"version":1,"deviceId":"test-device","roots":[{"alias":"data","root":root,"limits":{"maxHashedBytes":0}}]});
    std::fs::write(&p, serde_json::to_vec(&v).unwrap()).unwrap();
    assert!(DirectoryConfig::load(&p, "other-device").is_err());
    assert!(DirectoryConfig::load(&p, "test-device").is_ok());
    let mut v = v;
    v["roots"][0]["root"] = json!(t.path().join("outside"));
    let c: DirectoryConfig = serde_json::from_value(v.clone()).unwrap();
    assert!(rt.open_fleet_directory(c).is_err());
    v["roots"][0]["limits"]["pageBytes"] = json!(1048576);
    std::fs::write(&p, serde_json::to_vec(&v).unwrap()).unwrap();
    assert!(DirectoryConfig::load(&p, "test-device").is_err());
    std::fs::write(&p, vec![b' '; 65537]).unwrap();
    assert!(DirectoryConfig::load(&p, "test-device").is_err());
}
#[tokio::test]
async fn checksum_budget_failure_and_exclusions_are_real_scan_behavior() {
    let (_t, rt, root) = fixture();
    let c:DirectoryConfig=serde_json::from_value(json!({"version":1,"deviceId":"test-device","roots":[{"alias":"too-small","root":root,"limits":{"maxHashedBytes":2}},{"alias":"exclude","root":root,"exclusions":["b"],"limits":{"maxHashedBytes":3}}]})).unwrap();
    rt.open_fleet_directory(c).unwrap();
    let svc = service(&rt);
    assert!(
        svc.call(json!({"action":"start","alias":"too-small"}))
            .await
            .is_err()
    );
    let page = svc
        .call(json!({"action":"start","alias":"exclude"}))
        .await
        .unwrap();
    assert_eq!(page["page"]["totalEntries"], 1);
    assert_eq!(page["descriptor"]["bytesHashed"], 3);
}
