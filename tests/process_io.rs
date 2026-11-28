use ferroc::{config::Policy, protocol::ToolResult, runtime::Runtime};
use serde_json::{Value, json};
use std::time::Duration;
fn unpack(r: ToolResult) -> Value {
    assert_ne!(r.is_error, Some(true), "{:?}", r);
    serde_json::from_str(r.content[0]["text"].as_str().unwrap()).unwrap()
}
fn fixture_delay(name: &str) -> u32 {
    let ms = std::env::var(name)
        .map(|value| value.parse().expect("fixture delay must be an integer"))
        .unwrap_or(0);
    assert!(ms <= 5000, "bounded test-only producer delay");
    ms
}

async fn observe_output(
    r: &Runtime,
    pid: u64,
    label: &str,
    ready: impl Fn(&Value) -> bool,
) -> Value {
    let mut last = json!({});
    // This bounds fixture readiness, not a product read/interaction timeout.
    let observed = tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            last = unpack(
                r.call(
                    "read_process_output",
                    json!({"pid":pid,"timeout_ms":0,"offset":-1,"length":1}),
                )
                .await,
            );
            if last["running"] != true {
                return false;
            }
            if ready(&last) {
                return true;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await;
    if !matches!(observed, Ok(true)) {
        r.shutdown().await;
        panic!(
            "{label} not observed: running={} exitCode={} droppedBytes={} outputBytes={}",
            last["running"],
            last["exitCode"],
            last["droppedBytes"],
            last["output"].as_str().map(str::len).unwrap_or(0)
        );
    }
    last
}

#[tokio::test]
async fn stdin_roundtrip_and_output_cap() {
    let dir = tempfile::tempdir().unwrap();
    let r = Runtime::new(Policy::new(vec![dir.path().to_owned()], true).unwrap());
    let startup_ms = fixture_delay("FERROC_TEST_PROCESS_IO_STARTUP_MS");
    #[cfg(windows)]
    let command = format!(
        "Start-Sleep -Milliseconds {startup_ms}; [Console]::WriteLine('process-io-ready'); $line=[Console]::ReadLine(); [Console]::WriteLine(('received:'+$line)); Start-Sleep -Seconds 30"
    );
    #[cfg(not(windows))]
    let command = format!(
        "sleep {}; printf 'process-io-ready\\n'; read line; printf 'received:%s\\n' \"$line\"; sleep 30",
        f64::from(startup_ms) / 1000.0
    );
    let v = unpack(
        r.call("start_process", json!({"command":command,"timeout_ms":0}))
            .await,
    );
    let pid = v["pid"].as_u64().unwrap();
    observe_output(&r, pid, "stdin producer readiness", |v| {
        v["droppedBytes"] == 0
            && v["output"]
                .as_str()
                .unwrap()
                .lines()
                .any(|line| line == "process-io-ready")
    })
    .await;
    let v = unpack(
        r.call(
            "interact_with_process",
            json!({"pid":pid,"input":"hello-native","timeout_ms":1500}),
        )
        .await,
    );
    r.shutdown().await;
    assert!(
        v["output"]
            .as_str()
            .unwrap()
            .contains("received:hello-native"),
        "{v}"
    );
    let output_ms = fixture_delay("FERROC_TEST_PROCESS_IO_OUTPUT_MS");
    #[cfg(windows)]
    let command = format!(
        "Start-Sleep -Milliseconds {output_ms}; [Console]::Write(('x' * 1200000)); Start-Sleep -Seconds 30"
    );
    #[cfg(not(windows))]
    let command = format!(
        "sleep {}; head -c 1200000 /dev/zero | tr '\\0' x; sleep 30",
        f64::from(output_ms) / 1000.0
    );
    let v = unpack(
        r.call("start_process", json!({"command":command,"timeout_ms":0}))
            .await,
    );
    let pid = v["pid"].as_u64().unwrap();
    observe_output(&r, pid, "complete bounded producer output", |v| {
        v["droppedBytes"].as_u64() == Some(1_200_000 - 1024 * 1024)
            && v["output"].as_str().unwrap().len() == 1024 * 1024
    })
    .await;
    // The observations above do not consume the cursor; retain the original
    // ordinary read and its output-cap assertions below.
    let v = unpack(r.call("read_process_output", json!({"pid":pid})).await);
    r.shutdown().await;
    assert!(v["droppedBytes"].as_u64().unwrap() > 0, "{v}");
    assert_eq!(v["output"].as_str().unwrap().len(), 1024 * 1024);
}
#[tokio::test]
async fn wrong_optional_types_do_not_default_into_mutations() {
    let dir = tempfile::tempdir().unwrap();
    let r = Runtime::new(Policy::new(vec![dir.path().to_owned()], true).unwrap());
    let file = dir.path().join("safe.txt");
    std::fs::write(&file, "original").unwrap();
    assert_eq!(
        r.call("write_file", json!({"path":file,"content":"bad","mode":3}))
            .await
            .is_error,
        Some(true)
    );
    assert_eq!(std::fs::read_to_string(file).unwrap(), "original");
    assert_eq!(
        r.call(
            "start_process",
            json!({"command":"echo no","timeout_ms":0,"shell":false})
        )
        .await
        .is_error,
        Some(true)
    );
    assert_eq!(
        r.call(
            "start_search",
            json!({"path":dir.path(),"pattern":"x","searchType":false})
        )
        .await
        .is_error,
        Some(true)
    );
    assert_eq!(
        r.call(&"x".repeat(129), json!({})).await.is_error,
        Some(true)
    );
    r.shutdown().await;
}
