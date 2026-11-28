//! Test-only child stderr observation. Never used by a product transport.
use std::{
    io,
    ops::{Deref, DerefMut},
    process::Output,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tokio::{io::AsyncReadExt, process::Child, sync::mpsc, task::JoinHandle};

#[cfg(windows)]
#[path = "history_cli_native.rs"]
mod native;

const RETAIN: usize = 64 * 1024;
const LINE: usize = 32 * 1024;
const EVENTS: usize = 200;
#[derive(Default)]
struct Trace {
    prefix: Vec<u8>,
    bytes_seen: u64,
    truncated: bool,
    line_truncated: bool,
    dropped_events: u64,
    eof: bool,
    read_error: Option<String>,
}
/// The original Child retains kill_on_drop. Reader ownership never detaches.
pub(super) struct ObservedCli {
    child: Child,
    #[cfg(windows)]
    native: io::Result<native::NativeChild>,
    pid: u32,
    started: Instant,
    trace: Arc<Mutex<Trace>>,
    reader: Option<JoinHandle<io::Result<()>>>,
    lines: Option<mpsc::Receiver<String>>,
}
impl Deref for ObservedCli {
    type Target = Child;
    fn deref(&self) -> &Child {
        &self.child
    }
}
impl DerefMut for ObservedCli {
    fn deref_mut(&mut self) -> &mut Child {
        &mut self.child
    }
}
fn event(tx: &mpsc::Sender<String>, trace: &Arc<Mutex<Trace>>, line: String) {
    if tx.try_send(line).is_err() {
        trace.lock().expect("CLI test trace").dropped_events += 1;
    }
}
impl ObservedCli {
    pub(super) fn new(mut child: Child) -> Self {
        let started = Instant::now();
        let pid = child.id().expect("new fixture child PID");
        #[cfg(windows)]
        let native = native::NativeChild::capture(&child, pid);
        let mut stderr = child.stderr.take().expect("fixture stderr pipe");
        let trace = Arc::new(Mutex::new(Trace::default()));
        let saved = trace.clone();
        let (tx, rx) = mpsc::channel(EVENTS);
        let reader = tokio::spawn(async move {
            let mut chunk = [0u8; 4096];
            let mut line = Vec::new();
            let mut oversized = false;
            loop {
                let n = match stderr.read(&mut chunk).await {
                    Ok(n) => n,
                    Err(e) => {
                        saved.lock().expect("CLI trace").read_error =
                            Some(format!("{:?}", e.kind()));
                        event(&tx, &saved, format!("<stderr-read-error: {:?}>", e.kind()));
                        return Err(e);
                    }
                };
                if n == 0 {
                    if !line.is_empty() || oversized {
                        event(
                            &tx,
                            &saved,
                            if oversized {
                                "<stderr-line-truncated>".into()
                            } else {
                                String::from_utf8_lossy(&line).into_owned()
                            },
                        );
                    }
                    saved.lock().expect("CLI trace").eof = true;
                    event(&tx, &saved, "<stderr-eof>".into());
                    return Ok(());
                }
                {
                    let mut s = saved.lock().expect("CLI trace");
                    s.bytes_seen += n as u64;
                    let keep = n.min(RETAIN.saturating_sub(s.prefix.len()));
                    s.prefix.extend_from_slice(&chunk[..keep]);
                    s.truncated |= keep < n;
                }
                for &b in &chunk[..n] {
                    if b == b'\n' {
                        if line.last() == Some(&b'\r') {
                            line.pop();
                        }
                        event(
                            &tx,
                            &saved,
                            if oversized {
                                "<stderr-line-truncated>".into()
                            } else {
                                String::from_utf8_lossy(&line).into_owned()
                            },
                        );
                        line.clear();
                        oversized = false;
                    } else if line.len() < LINE {
                        line.push(b);
                    } else if !oversized {
                        oversized = true;
                        saved.lock().expect("CLI trace").line_truncated = true;
                    }
                }
            }
        });
        Self {
            child,
            #[cfg(windows)]
            native,
            pid,
            started,
            trace,
            reader: Some(reader),
            lines: Some(rx),
        }
    }
    pub(super) fn take_lines(&mut self) -> mpsc::Receiver<String> {
        self.lines.take().expect("one CLI event consumer")
    }
    pub(super) async fn finish_stderr(&mut self) -> io::Result<()> {
        if let Some(task) = self.reader.as_mut() {
            let result = task.await.map_err(io::Error::other);
            self.reader.take();
            result??;
        }
        Ok(())
    }
    pub(super) fn require_complete_stderr(&self) -> io::Result<()> {
        let trace = self
            .trace
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if !trace.eof
            || trace.truncated
            || trace.line_truncated
            || trace.dropped_events != 0
            || trace.read_error.is_some()
        {
            return Err(io::Error::other(format!(
                "incomplete CLI stderr: eof={}, bytes={}, retained={}, truncated={}, line_truncated={}, dropped_events={}, read_error={:?}",
                trace.eof,
                trace.bytes_seen,
                trace.prefix.len(),
                trace.truncated,
                trace.line_truncated,
                trace.dropped_events,
                trace.read_error
            )));
        }
        Ok(())
    }
    pub(super) async fn verify_stderr_complete(&mut self) -> io::Result<()> {
        self.finish_stderr().await?;
        self.require_complete_stderr()
    }
    pub(super) async fn wait_with_output(&mut self) -> io::Result<Output> {
        let status = self.child.wait().await?;
        self.verify_stderr_complete().await?;
        let stderr = self.trace.lock().expect("CLI trace").prefix.clone();
        Ok(Output {
            status,
            stdout: Vec::new(),
            stderr,
        })
    }
    pub(super) fn snapshot(&mut self, phase: &str) -> serde_json::Value {
        let status = self.child.try_wait().map(|v| v.map(|s| s.to_string()));
        let s = self
            .trace
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        #[cfg(windows)]
        let native = match &self.native {
            Ok(value) => value.snapshot(),
            Err(error) => {
                serde_json::json!({"status":"unavailable","osError":error.raw_os_error(),"error":error.to_string()})
            }
        };
        #[cfg(not(windows))]
        let native = serde_json::Value::Null;
        serde_json::json!({"phase":phase,"pid":self.pid,"nativeProcess":native,"elapsedMs":self.started.elapsed().as_millis(),"exit":format!("{status:?}"),"stderrBytes":s.bytes_seen,"retainedBytes":s.prefix.len(),"truncated":s.truncated,"lineTruncated":s.line_truncated,"droppedEvents":s.dropped_events,"eof":s.eof,"readError":s.read_error,"stderrPrefix":String::from_utf8_lossy(&s.prefix)})
    }
    pub(super) async fn stop_for_diagnostic(&mut self, phase: &str) -> serde_json::Value {
        let before = self.snapshot(phase);
        let kill = self.child.start_kill().map_err(|e| e.kind());
        // Cleanup only after the original readiness deadline has already failed.
        let wait = tokio::time::timeout(Duration::from_secs(5), self.child.wait()).await;
        let drain = tokio::time::timeout(Duration::from_secs(5), self.finish_stderr()).await;
        serde_json::json!({"before":before,"cleanupKill":format!("{kill:?}"),"cleanupWait":format!("{wait:?}"),"cleanupDrain":format!("{drain:?}"),"after":self.snapshot(phase),"readinessStillFailed":true})
    }
}
impl Drop for ObservedCli {
    fn drop(&mut self) {
        if std::thread::panicking() {
            // Preserve the bounded observed prefix before kill_on_drop closes
            // the child. This is partial evidence, not a cleanup confirmation.
            use std::io::Write as _;
            let value = self.snapshot("test assertion unwind");
            let _ = writeln!(std::io::stderr(), "CLI_DIAGNOSTIC_UNWIND={value}");
        }
        if let Some(task) = self.reader.take() {
            task.abort();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{Read, Write},
        process::Stdio,
    };
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpListener,
        process::Command,
    };

    const PAYLOAD: usize = 2 * 1024 * 1024;
    const HELPER: &str = "relay::setup_control::tests::cli_fixture::tests::stderr_pipe_child";

    #[test]
    #[ignore = "explicit PUBLIC stderr pipe child; invoked only by parent fixture"]
    fn stderr_pipe_child() {
        let Ok(address) = std::env::var("FERROC_CLI_PIPE_CONTROL") else {
            return;
        };
        let address: std::net::SocketAddr = address.parse().unwrap();
        assert!(address.ip().is_loopback());
        let mut socket = std::net::TcpStream::connect(address).unwrap();
        socket.write_all(b"started").unwrap();
        let mut error = std::io::stderr().lock();
        match std::env::var("FERROC_CLI_PIPE_MODE").as_deref() {
            Ok("small") => error.write_all(b"fixture-error\n").unwrap(),
            Ok("events") => {
                for _ in 0..EVENTS + 1 {
                    error.write_all(b"tick\n").unwrap();
                }
            }
            _ => {
                error.write_all(&vec![b'x'; PAYLOAD]).unwrap();
                error.write_all(b"\nfixture-ready\n").unwrap();
            }
        }
        error.flush().unwrap();
        socket.write_all(b"ready").unwrap();
        // A local write is not proof that the parent's readiness read completed.
        // Keep the socket/process alive until the parent consumes the exact tail.
        socket
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        let mut consumed = [0u8; 1];
        socket.read_exact(&mut consumed).unwrap();
        assert_eq!(&consumed, b"1", "readiness confirmation differs");
        std::process::exit(7);
    }

    async fn pipe_control() -> (ObservedCli, tokio::net::TcpStream) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let child = Command::new(std::env::current_exe().unwrap())
            .args([
                "--ignored",
                "--exact",
                HELPER,
                "--nocapture",
                "--test-threads=1",
            ])
            .env(
                "FERROC_CLI_PIPE_CONTROL",
                listener.local_addr().unwrap().to_string(),
            )
            .env("FERROC_CLI_PIPE_MODE", "small")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .unwrap();
        let child = ObservedCli::new(child);
        let (socket, _) = tokio::time::timeout(Duration::from_secs(5), listener.accept())
            .await
            .unwrap()
            .unwrap();
        (child, socket)
    }
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn readiness_tail_survives_stderr_completion_until_parent_confirmation() {
        let (mut child, mut socket) = pipe_control().await;
        tokio::time::timeout(Duration::from_secs(5), async {
            while child.snapshot("stderr-before-readiness")["stderrBytes"] != 14 {
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap();
        assert!(child.try_wait().unwrap().is_none());
        let mut messages = [0; 12];
        tokio::time::timeout(Duration::from_secs(5), socket.read_exact(&mut messages))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(&messages, b"startedready");
        // Delivery of all readiness bytes still does not release the child.
        assert!(child.try_wait().unwrap().is_none());
        tokio::time::timeout(Duration::from_secs(5), socket.write_all(b"1"))
            .await
            .unwrap()
            .unwrap();
        let output = tokio::time::timeout(Duration::from_secs(5), child.wait_with_output())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(output.status.code(), Some(7));
        assert_eq!(output.stderr, b"fixture-error\n");
    }
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn missing_wrong_or_closed_confirmation_never_returns_success_marker() {
        for mode in ["wrong", "closed", "missing"] {
            let (mut child, mut socket) = pipe_control().await;
            let mut messages = [0; 12];
            tokio::time::timeout(Duration::from_secs(5), socket.read_exact(&mut messages))
                .await
                .unwrap()
                .unwrap();
            assert_eq!(&messages, b"startedready");
            if mode == "wrong" {
                socket.write_all(b"0").await.unwrap();
            }
            if mode == "closed" {
                drop(socket);
            }
            let output = tokio::time::timeout(Duration::from_secs(8), child.wait_with_output())
                .await
                .unwrap()
                .unwrap();
            assert_eq!(output.status.code(), Some(101), "confirmation mode {mode}");
            assert!(output.stderr.starts_with(b"fixture-error\n"));
            assert_eq!(child.snapshot("refused confirmation")["eof"], true);
        }
    }

    #[cfg(windows)]
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn original_child_handle_preserves_identity_and_counters_after_wait() {
        let (mut child, mut socket) = pipe_control().await;
        let before = child.snapshot("native pre-confirm");
        let native = &before["nativeProcess"];
        assert_eq!(native["status"], "observed");
        assert_eq!(native["pid"], child.pid);
        assert_eq!(native["image"]["status"], "observed");
        let expected = std::env::current_exe().unwrap();
        assert_eq!(
            native["image"]["actualPath"]
                .as_str()
                .unwrap()
                .to_lowercase(),
            expected.to_str().unwrap().to_lowercase()
        );
        let generation = native["now"]["creationFileTime"].clone();
        assert_ne!(generation, "0");
        assert_eq!(native["now"]["exited"], false);
        let mut messages = [0; 12];
        tokio::time::timeout(Duration::from_secs(5), socket.read_exact(&mut messages))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(&messages, b"startedready");
        socket.write_all(b"1").await.unwrap();
        let output = tokio::time::timeout(Duration::from_secs(5), child.wait_with_output())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(output.status.code(), Some(7));
        let after = child.snapshot("native post-wait");
        let native = &after["nativeProcess"];
        assert_eq!(native["status"], "observed");
        assert_eq!(native["now"]["creationFileTime"], generation);
        assert_eq!(native["now"]["exited"], true);
        assert_eq!(native["now"]["rawExit"], 7);
        assert!(
            native["now"]["io"]["writeBytes"].as_u64().unwrap()
                >= native["atSpawn"]["io"]["writeBytes"].as_u64().unwrap()
        );
        println!("NATIVE_CHILD_HANDLE_EVIDENCE {}", after);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn event_loss_is_refused_and_small_nonzero_output_stays_exact() {
        for mode in ["events", "small"] {
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let child = Command::new(std::env::current_exe().unwrap())
                .args([
                    "--ignored",
                    "--exact",
                    HELPER,
                    "--nocapture",
                    "--test-threads=1",
                ])
                .env(
                    "FERROC_CLI_PIPE_CONTROL",
                    listener.local_addr().unwrap().to_string(),
                )
                .env("FERROC_CLI_PIPE_MODE", mode)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::piped())
                .kill_on_drop(true)
                .spawn()
                .unwrap();
            let mut child = ObservedCli::new(child);
            let (mut socket, _) = tokio::time::timeout(Duration::from_secs(5), listener.accept())
                .await
                .unwrap()
                .unwrap();
            let mut messages = [0; 12];
            tokio::time::timeout(Duration::from_secs(5), socket.read_exact(&mut messages))
                .await
                .unwrap()
                .unwrap();
            assert_eq!(&messages, b"startedready");
            tokio::time::timeout(Duration::from_secs(5), socket.write_all(b"1"))
                .await
                .unwrap()
                .unwrap();
            let result = tokio::time::timeout(Duration::from_secs(5), child.wait_with_output())
                .await
                .unwrap();
            let trace = child.snapshot("bounded queue output");
            assert_eq!(trace["eof"], true);
            assert_eq!(trace["truncated"], false);
            assert_eq!(trace["lineTruncated"], false);
            if mode == "events" {
                assert!(result.is_err(), "dropped event must not appear complete");
                assert_eq!(trace["droppedEvents"], 2);
                assert_eq!(trace["stderrBytes"], (EVENTS + 1) * 5);
            } else {
                let output = result.unwrap();
                assert_eq!(output.status.code(), Some(7));
                assert_eq!(output.stderr, b"fixture-error\n");
                assert_eq!(trace["droppedEvents"], 0);
            }
        }
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn truncated_capture_is_not_complete_child_output() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let child = Command::new(std::env::current_exe().unwrap())
            .args([
                "--ignored",
                "--exact",
                HELPER,
                "--nocapture",
                "--test-threads=1",
            ])
            .env(
                "FERROC_CLI_PIPE_CONTROL",
                listener.local_addr().unwrap().to_string(),
            )
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .unwrap();
        let mut child = ObservedCli::new(child);
        let (mut socket, _) = tokio::time::timeout(Duration::from_secs(5), listener.accept())
            .await
            .unwrap()
            .unwrap();
        let mut messages = [0; 12];
        tokio::time::timeout(Duration::from_secs(5), socket.read_exact(&mut messages))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(&messages, b"startedready");
        tokio::time::timeout(Duration::from_secs(5), socket.write_all(b"1"))
            .await
            .unwrap()
            .unwrap();
        let result = tokio::time::timeout(Duration::from_secs(5), child.wait_with_output())
            .await
            .unwrap();
        assert!(
            result.is_err(),
            "bounded prefix must not masquerade as complete child Output"
        );
        let trace = child.snapshot("rejected incomplete output");
        assert_eq!(trace["truncated"], true);
        assert_eq!(trace["retainedBytes"], RETAIN);
        assert_eq!(trace["stderrBytes"], PAYLOAD + 15);
        assert_eq!(trace["eof"], true);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn real_pipe_pressure_is_drained_before_readiness_with_bounded_retention() {
        // Raw original pattern: a live child cannot report ready while its
        // pipe exceeds capacity and nobody consumes stderr. No product used.
        for observed in [false, true] {
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let child = Command::new(std::env::current_exe().unwrap())
                .args([
                    "--ignored",
                    "--exact",
                    HELPER,
                    "--nocapture",
                    "--test-threads=1",
                ])
                .env(
                    "FERROC_CLI_PIPE_CONTROL",
                    listener.local_addr().unwrap().to_string(),
                )
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::piped())
                .kill_on_drop(true)
                .spawn()
                .unwrap();
            if observed {
                let mut child = ObservedCli::new(child);
                let (mut socket, _) =
                    tokio::time::timeout(Duration::from_secs(5), listener.accept())
                        .await
                        .unwrap()
                        .unwrap();
                let mut started = [0; 7];
                socket.read_exact(&mut started).await.unwrap();
                assert_eq!(&started, b"started");
                let mut ready = [0; 5];
                tokio::time::timeout(Duration::from_secs(5), socket.read_exact(&mut ready))
                    .await
                    .unwrap()
                    .unwrap();
                assert_eq!(&ready, b"ready");
                tokio::time::timeout(Duration::from_secs(5), socket.write_all(b"1"))
                    .await
                    .unwrap()
                    .unwrap();
                let status = tokio::time::timeout(Duration::from_secs(5), child.wait())
                    .await
                    .unwrap()
                    .unwrap();
                child.finish_stderr().await.unwrap();
                assert_eq!(status.code(), Some(7));
                let saved = child.trace.lock().unwrap();
                assert_eq!(saved.prefix.len(), RETAIN);
                assert!(saved.prefix.iter().all(|b| *b == b'x'));
                drop(saved);
                assert!(child.require_complete_stderr().is_err());
                let proof = child.snapshot("completed pipe control");
                assert_eq!(proof["stderrBytes"], (PAYLOAD + 15) as u64);
                assert_eq!(proof["truncated"], true);
                assert_eq!(proof["lineTruncated"], true);
                assert_eq!(proof["eof"], true);
                assert_eq!(proof["droppedEvents"], 0);
            } else {
                let mut child = child;
                let (mut socket, _) =
                    tokio::time::timeout(Duration::from_secs(5), listener.accept())
                        .await
                        .unwrap()
                        .unwrap();
                let mut started = [0; 7];
                socket.read_exact(&mut started).await.unwrap();
                assert_eq!(&started, b"started");
                let mut ready = [0; 5];
                assert!(
                    tokio::time::timeout(Duration::from_millis(100), socket.read_exact(&mut ready))
                        .await
                        .is_err()
                );
                let mut error = child.stderr.take().unwrap();
                let drain = tokio::spawn(async move {
                    let mut total = 0usize;
                    let mut buffer = [0; 4096];
                    loop {
                        let n = error.read(&mut buffer).await.unwrap();
                        if n == 0 {
                            break;
                        }
                        total += n;
                    }
                    total
                });
                tokio::time::timeout(Duration::from_secs(5), socket.read_exact(&mut ready))
                    .await
                    .unwrap()
                    .unwrap();
                assert_eq!(&ready, b"ready");
                tokio::time::timeout(Duration::from_secs(5), socket.write_all(b"1"))
                    .await
                    .unwrap()
                    .unwrap();
                assert_eq!(
                    tokio::time::timeout(Duration::from_secs(5), child.wait())
                        .await
                        .unwrap()
                        .unwrap()
                        .code(),
                    Some(7)
                );
                assert_eq!(drain.await.unwrap(), PAYLOAD + 15);
            }
        }
    }
}
