# Native history retry: successor checks

`transport::run_history_v2_with_retry` locks the local role, full job digest, local and peer identity keys, and normalized endpoint across attempts. Each attempt still needs a fresh Runtime and local approval. The fixed relay URL must also equal the approved endpoint before a connection opens. The existing CLI, GUI, and MCP entry points remain unchanged.

Only an unexpected negotiated WebSocket read loss can select another attempt. A Close frame, including 4401/4403, does not. Deadline expiry ends the run; it does not request a successor. The 90-second limit is an admission and connection budget, not a hard limit on synchronous I/O or draining work already admitted.

The Linux test relay dropped the first source socket immediately before writing the result and stopped the target socket through a test-only branch. Both ends presented new approvals in the second attempt. The persisted history report matched the second source and target scopes and the original receipt; the first request had no report. The target database and file were byte-identical, and the original DATA ACK remained `Unknown`.

One additional Linux test exercised six cases over real loopback WebSockets. Job drift, presented role mismatch, endpoint drift, and peer-key rotation each entered the second approval factory and failed before connecting again. The 4401 case and elapsed-budget case stopped after one factory call. All six preserved both SQLite databases and the target file.

## Evidence

- Linux retry group: five tests passed (three unit tests, two integration tests). The six rejection cases are assertions within one integration test, not six extra test results.
- Linux `history_query` regression: 89 passed. Formatting, `git diff --check`, strict Clippy, default all-target compilation, and explicit `x86_64-pc-windows-msvc` compilation passed. No new full regression or Windows native execution is claimed.
- `history-native-retry-v3/retry.log` retains the moved-binding compile failure. `history-native-retry-v4/retry.log` retains the run with all negative branches passing and the old positive fixture failing. That fixture removed the device while the result was pending, allowing relay validation to send a Close. The final injection discards the socket before the write and never treats ordinary Close as a retry trigger.
- The v2 integration report is historical. Its raw group count of three includes two unit tests and one integration test, not three unit tests. The v5 ledger is `artifacts/3dv0-main-development/history-native-retry-v5/acceptance.json`.

The native API remains opt-in. Stock CLI retry orchestration, public two-host TLS, and an MCP reconciliation entry remain open.
