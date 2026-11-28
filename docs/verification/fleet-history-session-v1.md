# #125 explicit HistoryQueryBackend agent-session binding

**Status**

The same-process and independent-process/stock CLI history paths, bounded explicit requery, descriptive report persistence and negotiated v2 result acceptance have separate verified milestones. `transfer_get(historyRequestId)` now reads an existing local report; [the #126 closeout](fleet-mcp-history-readback.md) binds the current 220-input Linux full and Windows native selected gates. #125 remains open for public two-host HistorySession TLS and stock/MCP retry/query orchestration. Original DATA ACK delivery stays `Unknown`. Earlier sections retain their historical source and test scope.

## Implementation

- `src/transport.rs` adds an explicit `HistorySession` containing a pre-created `HistoryQueryBackend` and its `HistoryQueryOutbox`. The caller must provide this object. Stock `run`, `run_with_setup`, the default hello, and unconfigured agents do not install or advertise history capability.
- The session advertises `fleetHistoryProtocol:1` only when the explicit session exists and uses the existing Relay/WS connection. It sends each backend envelope only after `prepare_frame`, the actual WebSocket send, and `report_written`.
- Relay-delivered `fleetHistory` frames use the authenticated `fromDevice` inserted by the relay. The session passes the complete inner backend Envelope as the payload to `HistoryQueryBackend::receive`, preserving `version`, request ID, stage, and encrypted body. It does not accept a peer identity or approval from the payload.
- `HistorySession::new` checks that backend and outbox share both scope and peer binding. A session is consumed once by the connection loop. Reconnect does not reuse the backend or reauthorize the query.
- Explicit history sessions get a bounded 45-second connection-start window. Existing stock sessions retain the 15-second window.

## Directed evidence

- `relay::setup_control::tests::real_agent_sessions_drive_history_backend_over_authenticated_ws` passed with backend work queued before the agent sessions connected.
- The real four-phase exchange traversed two authenticated agent sessions, the existing `HistoryRouter`, relay forwarding, and both backend writers. Source finished with `SourceObservation` containing the target-local receipt and `remoteAckDelivery=Unknown`. Target finished with `TargetReplyWritten`.
- The existing history backend group passed **24/0**. The existing relay/setup group passed **11/0**. `cargo fmt --check`, strict clippy, default-feature check, all-feature check, and `git diff --check` passed.
- The current serial all-targets regression exited 0. The main library passed **1043/0/25**, and every integration target reported zero failures. The raw log is `artifacts/3dv0-main-development/history-session-v1/full-serial.log` with exit receipt `full-serial.exit` containing `0`.

## Rejected rounds retained

- The first WS round used relay device IDs that did not match the backend fixture IDs. It was rejected as fixture identity mismatch.
- The next round exposed a product transport defect. The outer relay envelope contained only the encrypted body, so the target backend could not parse the required inner `version`, `id`, and `stage` fields. The source ended as `WriteUnavailable` and the target never read SQL. This round remains a failure record.
- A later concurrent full directed run had one shutdown observation failure while the isolated test passed. The session startup window was made explicit and the relay/setup group was rerun successfully. The original observation remains historical.

## Boundaries

This evidence covers one process per role inside one test process and the existing loopback Relay/WS. It does not qualify separate OS processes, process restart, lost final ACK after target settlement, two-host TLS, peer certificate deployment, or persistent remote reconciliation. No MCP tool, HTTP route, automatic backend installation, retry, reconnect, or target Journal mutation was added.


## Independent source/target process verification

The test `relay::setup_control::tests::independent_agent_processes_drive_history_backend_over_authenticated_ws` now launches two separate child processes from the same test image. The parent prepares a real settled target Journal row and source task history, starts the existing loopback Relay with its explicit HistoryRouter, and supplies each child with its own persisted identity root, peer fingerprint, source/target database path, exact JobSpec, selector and request ID.

The source child and target child reopen their identity stores with the configured protection keys, construct fresh Runtime scopes, create their own HistoryQueryBackend and HistorySession, and connect through authenticated WebSocket sessions. The source process PID was `1350261` and the target process PID was `1350262` in the directed round. The source result contained `authenticatedTargetHistoryAtQuery`, the target receipt matched the real settlement receipt field by field, and `remoteAckDelivery` remained `unknown`. The target process returned `TargetReplyWritten`.

The parent re-read source journal bytes, target Journal bytes and the target file after both children exited. All three byte sequences matched their pre-run snapshots. The directed test passed in 14.06 seconds. The same test passed again inside the current serial all-targets regression.

The current-source quality and regression receipts are under `artifacts/3dv0-main-development/history-session-v3`. The concurrent v2 round produced `1042 passed / 2 failed / 25 ignored` because two setup-config tests raced on their test-only wrapping-key environment. Both failures passed in isolated serial reruns. The v3 serial run exited 0 with **1044 passed / 0 failed / 25 ignored** in the main library, zero integration failures, explicit MSVC target check exit 0, and no owned cargo or child processes remaining.

This closes the independent-process positive query path over loopback Relay/WS. The failure matrix for lost final result, source/target disconnect, process restart, duplicate or expired request, peer revocation, endpoint drift and certificate rejection remains open. No two-host TLS or persistent reconciliation claim follows from this round.

## v3 evidence bindings

- `worktree.patch`: `98bcfd3887d2463a291696e1ab9e23d6a8c0cb3f011c3377b07732e025ea0374`
- `full-serial.log`: `24990085f544b6b450441f10663ad1f72cd65882737d9dac166a08d6f038a16b2`
- `full-serial.exit`: `0`
- `xwin.log`: `e2346e82e495d7b9308c7df2eeb92478a1d77b14d15a804fd3506f45a5036cfe`
- `clippy.log`: `2b34696728dc82b03cbf6311d7e3a6a41658bbde097834c3010a78bc82842c1a`

## v4 independent lifecycle negative update

The independent process fixture now includes `independent_history_recipient_unavailable_preserves_local_state`. It launches a separate source process while the target recipient remains unconnected. The source receives the relay close path and records `history query interrupted or failed` as an expected backend failure. The process exits cleanly after the failure is recorded. Source journal bytes, target Journal bytes and target file bytes match their pre-run snapshots.

The first negative round exposed a fixture lifecycle issue. The expected backend failure was followed by a relay session-close error, and the child treated that expected close as an unhandled test failure. The fixture now classifies both the backend failure and the corresponding session close under the explicit expected-failure mode. The original failed round remains retained.

The positive process round exposed a separate startup race. Source could send its offer before target had completed authenticated WebSocket login, causing the relay to close source because the recipient was absent. The fixture now delays source session startup by one second after backend creation. Backend work remains queued before source connection. Target starts without the delay. The stabilized positive and negative directed tests both passed.

The current v4 serial all-targets run exited 0 with **1045 passed / 0 failed / 25 ignored** in the main library and zero integration failures. Explicit MSVC target check, fmt, diff-check and strict clippy passed. v4 evidence is under `artifacts/3dv0-main-development/history-session-v4`.

- `worktree.patch`: `93e622b1e931a527309109ca1fa1bc2fcca75e27e1fc9835524c611d95af26a6`
- `full-serial.log`: `7a81c18b6ec1d037041a7531daf0f465335b035ced764a0f1aa58ae0bef5b503`
- `full-serial.exit`: `0`
- `xwin.log`: `03d536b5f0ad8a4d4d998b340307bcd64f6dcd6175d02525c8c363ffa4daa844`
- `clippy.log`: `92e6af0c52aa8fe94ea41eb2612c3f54c34582f394b2a239e9244373a1f1b460`

This adds an independent recipient-unavailable negative and stabilizes the positive process fixture. It does not establish lost final-result behavior after target settlement, process restart reconciliation, two-host TLS or persistent remote reporting.


## v5 target-settled lost-result negative

The independent process fixture now includes `independent_history_target_settles_but_source_loses_final_result`. A test-only relay switch drops only the target-to-source `result` frame after normal source authentication and recipient validation. Offer, challenge and confirm frames continue through the real loopback HistoryRouter.

The target child completes its local backend operation and reports `TargetReplyWritten`. The source child never receives the final result and exits with the expected `deadline has elapsed` error. The parent verifies that source Journal bytes, target Journal bytes and the target file bytes match their pre-run snapshots. This separates a target-settled but source-unresolved result from recipient-unavailable and target-not-settled failures.

The relay drop switch is compiled only for tests and does not alter production forwarding. The directed target-settled lost-result test passed, the independent positive and recipient-unavailable tests passed again, and the new lost-result case passed inside the full regression.

The v5 current-source serial all-targets run exited 0 with **1046 passed / 0 failed / 25 ignored** in the main library and zero integration failures. Explicit MSVC target check, fmt, diff-check and strict clippy passed. v5 evidence is under `artifacts/3dv0-main-development/history-session-v5`.

- `source-code.patch`: `58b58c6ba9503a2f9b52f326b49276c51a699c385e08dc994187b5795fc9fe0b`
- `full-serial.log`: `5e8d092fe6aa5dce4abcb3dca641a3861fc859a9c3caa40787b810658f198f5e`
- `full-serial.exit`: `0`
- `xwin.log`: `3380a4a8349a82865e0784d1d7fdcaa3ce820acbe9535121f7a61a3b8854123e`
- `clippy.log`: `be4176d8eb9f3980e5596ebe0f7676a3c8bd7f3330c1c920067f891fee09219e`

This closes the bounded target-settled/source-unresolved negative over separate processes and loopback Relay/WS. It does not implement automatic retry, persistent remote-report reconciliation, process restart recovery or two-host TLS.


## v6 process-restart explicit requery

The independent process fixture now includes `independent_history_restart_requires_explicit_requery`. The first process generation uses the result-drop control. The target reports `TargetReplyWritten`, while the source exits with `deadline has elapsed`. Both child processes then exit and the original relay/listener is closed.

A second generation starts a new relay/listener and new source and target Runtime processes. It reopens the same persisted identity roots and the same source and target databases, uses a fresh request ID, and explicitly recreates both local approvals and HistorySessions. The source receives `authenticatedTargetHistoryAtQuery` with `remoteAckDelivery=unknown`, and the target again reports `TargetReplyWritten`. The first and second source request IDs differ. Source Journal, target Journal and target file bytes remain unchanged across both generations.

The first restart fixture rounds exposed two configuration errors and remain rejected records. The second target initially inherited `identity-a` while using the target wrapping key. After that was corrected, the target initially inherited source bearer token `a` while advertising device `b`, which the relay correctly rejected as `hello identity/protocol mismatch`. The final fixture uses `identity-b` and token `b`. Temporary relay diagnostics were removed after root cause closure.

The v6 current-source serial all-targets run exited 0 with **1047 passed / 0 failed / 25 ignored** in the main library and zero integration failures. Explicit MSVC target check, fmt, diff-check and strict clippy passed. v6 evidence is under `artifacts/3dv0-main-development/history-session-v6`.

- `source-code.patch`: `de18797f361da128ac2ac9016daeff24bacceaf2e20ba88b7e6a2255f0bcf3e7`
- `full-serial.log`: `e12f8997ea4c8dbdcd17c5ddec05f647f121ef4f8cb5c59d0a6f5beb8ecc5bb1`
- `full-serial.exit`: `0`
- `xwin.log`: `ab4c87e70110b64f1e1144ea456473096226ef2f4918dc7606b0e6def90cde4b`
- `clippy.log`: `4117a74d15fca18d3c38ff2d7c284462cc5a2561b1921889d00318da6ec0b82e`

This provides bounded process-restart and explicit requery evidence over separate source and target processes and loopback Relay/WS. It does not establish automatic restart recovery, automatic retry, persistent remote-report reconciliation or two-host TLS.


## v7 expired approval cannot reactivate HistorySession

The independent source and target processes now create their real local HistoryQuery approvals and HistorySession backends before waiting 31 seconds. The local approval budget is 30 seconds. Only after that delay do the processes attempt the authenticated session query.

Both child processes finish with the non-empty worker error `history query interrupted or failed`, with no session transport error. Neither process returns a successful history result. Source Journal bytes, target Journal bytes and target file bytes are identical before and after the attempt. The real child PIDs were `1404321` for target and `1404322` for source. The directed test ran for 45.03 seconds and passed.

The initial v7 assertion incorrectly required the generic worker error to contain `expired` or `closed`. That rejected round is retained. The corrected assertion records the full child result and binds expiry to the 31-second delay and 30-second approval budget.

The current-source v7 serial all-targets run exited 0 with **1048 passed / 0 failed / 25 ignored** in the main library and zero integration failures. Explicit MSVC target check, strict clippy, fmt and diff-check passed. Evidence is under `artifacts/3dv0-main-development/history-session-v7`.

- `source-code.patch`: `be3c207e29643c6a625464c721c313895a3af66025a92779613e1d1c60c4297d`
- `full-serial.log`: `70aef7db0ac3259a523eee8ef58511235b88def11fd22840bc4b9c48ce394ace`
- `xwin.log`: `476a638ae40a24e9abf807ad2414b8f80eecd2762a514e15988f330f3af68aee`
- `clippy.log`: `5604fc8f0c276397a55db4bd7008236712075c0ad37d3b3a0f1fe362b1b85a36`

This closes the bounded expired-approval negative. It does not add automatic retry, automatic restart recovery, persistent remote-report reconciliation, peer-revocation/endpoint-drift/certificate-error cases or two-host TLS.


## v8 duplicate request ID admission

The real source and target HistoryQueryBackend entries were started with one shared `requestId`. A second source start and a second target arm using that same ID were both rejected by the backend spent gate. The original entries remained `Running`, proving that duplicate admission did not replace or cancel the first worker. Runtime shutdown then drained both original workers successfully. Source Journal bytes, target Journal bytes and target file bytes were unchanged.

The directed duplicate case passed in 0.06 seconds. Existing owner replay, revoked-peer and endpoint-drift cases also passed with exact test paths. The first grouped impact command used an invalid module filter and returned zero tests. That tool round is retained. Correct exact-member runs passed afterward.

The current-source v8 serial all-targets run exited 0 with **1049 passed / 0 failed / 25 ignored** in the main library and zero integration failures. Explicit MSVC target check, strict clippy, fmt and diff-check passed. Evidence is under `artifacts/3dv0-main-development/history-session-v8`.

- `source-code.patch`: `51a8ea9905a00f36b27264d5fa1a0ab1a46249fd8057225c52c3ead5aebaafe4`
- `full-serial.log`: `1e1f0a1af8cc2a6ae59e63811b1ae1af91241ce98a40d334fee34d735f658584`
- `xwin.log`: `d84a120e33e12c2e522c7d99f46478b63cfd9abb1ffff5e73f6d47b23e3573c2`
- `clippy.log`: `2b34696728dc82b03cbf6311d7e3a6a41658bbde097834c3010a78bc82842c1a`

This closes duplicate request admission at the local HistoryQueryBackend boundary. It does not establish duplicate behavior across process restart, automatic retry, persistent remote-report reconciliation or two-host TLS.


## v9 peer revocation invalidates pre-approved HistorySession

The independent source and target child processes created their local approval after opening persistent identity stores and Runtime history scopes. The fixture then revoked the current peer in each child before calling `start_source` or `arm_target`. Both backend admissions returned `history peer not enrolled`, wrote an error result with `sessionError=null`, and exited without constructing a HistorySession or opening a relay connection. Source Journal bytes, target Journal bytes and target file bytes remained unchanged. The child PIDs were `1448216` and `1448217`.

The first v9 fixture run appeared to pass while both children reached a dummy network URL. Its result contained outbound connection errors, so it was rejected as masked by the network layer. Static audit found that `HistoryQueryApproval::backend_admission` checked scope, role, slot and target object but did not re-run `trust_current`. The product fix added that current identity/pin/endpoint check before role-specific admission. The corrected child result is the accepted evidence.

The v9 current-source serial all-targets run exited 0 with **1050 passed / 0 failed / 25 ignored** in the main library and zero integration failures. Explicit MSVC target check, strict clippy, fmt and diff-check passed. Evidence is under `artifacts/3dv0-main-development/history-session-v9`.

- `source-code.patch`: `c90ca9b6c4b7f616eb5ce9c139705fe9f04070e9c4999ec5bb959356681f51fc`
- `full-serial.log`: `871c96cf156f2f5ede6f74f7499e46806a558c34a2a5c87b0709c25be69d4a98`
- `xwin.log`: `595628925707d6f4c63b95e025417069d29a24639de90ba37c72f06ed3a7d14c`
- `clippy.log`: `f0788aa36d1c86b6ccdfb7f4042a5574102d82061c046422a2d42e008a1e4710`

This closes the peer-revocation admission boundary for the local HistorySession backend. It does not establish peer revocation during an already-running query, automatic retry, persistent remote-report reconciliation or two-host TLS.


## v10 endpoint drift invalidates pre-approved HistorySession

The independent source and target child processes created local approvals, then atomically rotated their approved peer primary endpoint to `https://changed.example` before backend admission. Both returned `history identity/pin/endpoint changed`, wrote `sessionError=null`, and exited without constructing a HistorySession or opening a relay connection. Source Journal bytes, target Journal bytes and target file bytes remained unchanged. The child PIDs were `1457492` and `1457493`.

The precise peer-revocation and duplicate request cases also passed after the same admission trust check. The current-source v10 serial all-targets run exited 0 with **1051 passed / 0 failed / 25 ignored** in the main library and zero integration failures. Explicit MSVC target check, strict clippy, fmt and diff-check passed. Evidence is under `artifacts/3dv0-main-development/history-session-v10`.

- `source-code.patch`: `eb5183372437e7abc4ddaba41d432923e79e5920e43ebc42d05c336daa29dcee`
- `full-serial.log`: `f63e5b30a0cdff25ad87ffa344d70ad2d9fc837fb8531279bc791bd129f3bdab`
- `xwin.log`: `ade5be96ecdfc7a8a9784614701049a119cf26603c99955d22c340ef81463330`
- `clippy.log`: `f0788aa36d1c86b6ccdfb7f4042a5574102d82061c046422a2d42e008a1e4710`

This closes endpoint drift before query admission. It does not establish endpoint drift during an already-running query, automatic retry, persistent remote-report reconciliation or two-host TLS.


## v11 certificate validation failure does not fall back

The independent source and target child processes created local approvals and backend workers, then connected to separate real loopback TLS listeners serving the repository fixture leaf certificate. Each child used the normal default trust roots, which do not trust the fixture CA. Both sessions failed with `outbound HTTP connection/proxy/DNS/TLS failure`. The source and target result files recorded `sessionError` with the same TLS-class error, and neither child used a plaintext fallback. Source Journal bytes, target Journal bytes and target file bytes remained unchanged. The child PIDs were `1465165` and `1465166`.

The TLS listener accepted a real TCP connection and attempted a rustls handshake. The test used `https://127.0.0.1:<port>` and explicitly set loopback proxy bypass in both child environments. It did not use port refusal as the certificate control.

The current-source v11 serial all-targets run exited 0 with **1052 passed / 0 failed / 25 ignored** in the main library and zero integration failures. Explicit MSVC target check, strict clippy, fmt and diff-check passed. Evidence is under `artifacts/3dv0-main-development/history-session-v11`.

- `source-code.patch`: `616467072b23e5cc546e97d23bc94dd87d3f3d6eaf9383e1fa8ed4b13dab5e83`
- `full-serial.log`: `99c836dde87044f38778906dfa363a7f4068dc480ac9bb6d9d596136a26e53e6`
- `xwin.log`: `f769ae1e0e5ce7d94cce7ae80575d5ed2549a663267796825a50a72d7ca90b50`
- `clippy.log`: `f0788aa36d1c86b6ccdfb7f4042a5574102d82061c046422a2d42e008a1e4710`

The same certificate case was then executed by the native Windows controller using an explicit `x86_64-pc-windows-msvc` PE from the current source. The PE exited 0, source and target child PIDs were `631296` and `500112`, both result outcomes were `error` with the same TLS-class session error, and no ferroc processes remained. The PE SHA-256 was `1b600089d35e1fa96a165b9b762244932e48d6f7dcbb2132a7fce20732f0c0b`. The raw log is `artifacts/3dv0-main-development/history-session-v11/windows-cert-native.log`.

This closes the pre-query certificate validation failure and no-fallback boundary. It does not establish certificate rotation, certificate failure during an already-running query, automatic retry, persistent remote-report reconciliation or two-host TLS.


## v13 explicit agent configuration for HistorySession

The `fleet-core` agent now accepts an optional `history` block inside the existing `--fleet-setup` configuration. The block selects one configured round by `roundId`, binds a caller-supplied non-nil `requestId`, and accepts exactly one local database field. A source round requires an absolute `sourceTaskDb`. A target round requires an absolute `targetDb`. The opposite field is rejected before the relay connection opens.

The CLI reuses the loaded identity store and configured peer. It creates the existing `HistoryQueryScope`, performs the same local source or target approval as the directed tests, starts exactly one backend worker, and passes the resulting `HistorySession` to the history-only transport loop. This mode does not create the ordinary setup backend or setup round workers. The default agent remains history-off. No new service, MCP tool, HTTP route, grant issuer, retry or reconnect path was added.

Directed verification passed setup config **19/0**, same-process HistorySession **1/0**, independent source/target HistorySession **1/0**, and certificate rejection **1/0**. The v13 current-source serial all-targets gate passed **1053/0/25** in the main library with zero integration failures. Explicit MSVC target check, strict clippy, fmt and diff-check passed. Evidence is under `artifacts/3dv0-main-development/history-cli-v2`.

The v13 record is retained as the pre-live-wiring boundary. The current v14 directed live case now starts two actual `ferroc` CLI child processes from the same target binary, each with its own `--fleet-setup` history configuration, explicit token/device identity, persistent identity store, and local database. The target child reports `TargetReplyWritten`. The source child reports `authenticatedTargetHistoryAtQuery` with the real target `receiptId`, `size: 3`, and `remote_ack_delivery: Unknown`. Source Journal, target Journal, and target file bytes are unchanged after the query. Child PIDs are recorded in the test log, and the harness terminates them only after the terminal outcomes have been observed.

The full `relay::setup_control::tests` group passed **21/0** on the current source after the live case was added. The current-tree serial all-targets gate then passed **1054/0/25** in the main library with zero integration failures. The earlier **20/1** group is retained as a rejected harness round because the test required an external `FERROC_TEST_BINARY` variable when run as part of the group. The test now searches the current test binary's ancestor target directories for the same `ferroc` binary. The source fixture also now contains exactly one Job-selector match, and its settled target row is generated before the CLI run with a current valid deadline. Final fmt, diff-check, strict clippy and explicit MSVC target check passed. Evidence is under `artifacts/3dv0-main-development/history-cli-v2`.

This closes the live CLI-configured two-process loopback Relay/WS boundary. It does not establish two-host TLS, persistent remote-report reconciliation, automatic retry, reconnection, certificate rotation or active-query certificate failure handling. The v12 and v13 records remain preserved separately.

## Current-tree regression and direct-IP TLS attempt

The current source tree serial all-targets regression exited 0 with **1054 passed / 0 failed / 26 ignored** in the main library. Integration targets reported zero failures. The `relay::setup_control::tests` group remained **21 passed / 0 failed / 1 ignored**, including the real CLI history configuration case. `cargo fmt --all -- --check`, `git diff --check`, strict clippy with `-D warnings`, and explicit `x86_64-pc-windows-msvc` checking also exited 0. The full regression log is bound by SHA-256 `cd19788532ef37245306659db7784ab5e7bdfae42601f328000f4bf781b065c6`.

For the requested test-stage address change, the direct probe used `https://134.175.154.64:8444/health` with proxy variables removed. The TCP endpoint answered immediately, but the TLS ClientHello failed with `wrong version number`, HTTP status `000`, and curl exit `35`. The captured probe log SHA-256 is `aeaf7ee65174ae43643cc427e0912f1a877b3fccb68c8cec789319895c364b1b`. The current `:8444` endpoint is therefore serving a non-TLS protocol from this test environment. The independent `:9444` listener used in the rejected round was stopped after its external connectivity probe timed out. No source or target HistorySession reached the application protocol in this IP round, and no database or target file was changed.

This direct-IP round is retained as rejected infrastructure evidence. It does not reclassify the earlier hostname-based TLS evidence, and it does not establish two-host TLS for HistorySession. A future positive round requires an externally reachable TLS listener on the requested IP and port with a certificate accepted by the clients. The current source diff summary SHA-256 is `c537c8385b01b29751bbffbc2e2873677362d708df0a202eab94f9507b485b08`.

## #125 v15 source-side persistence of authenticated remote history reports

The explicit CLI HistorySession path now holds its completion receiver inside `HistorySession` until the worker reaches a terminal outcome. A source `SourceObservation` can be bound to the configured local `requestId` and written to the existing source task SQLite database. The report stores the actual authenticated wire request ID separately, source and target scopes, transfer/file/job identifiers, complete job digest, target `LocalTargetHistory`, final result digest and a versioned revision. It is a historical description with `remoteAckDelivery=Unknown`. It cannot recreate a lease, `CommitAck`, target capability or source completion.

Reports use the new `ferroc_source_remote_history_v1` table in the existing fenced source task database. Writes are atomic and idempotent for one configured request. A different result for the same request is rejected. Body, column, size, job-key, digest and ACK-state checks run on write and read. Readback is available by request or by `(transferId,fileId)` with a bounded result count. The target Journal and target file are not opened or modified by this path.

The wire request ID and configured request ID are recorded separately because the existing approval slot supplies the wire `HistoryOffer.requestId`, while the CLI configuration supplies the local query key. This distinction prevents a report from being read under the wrong identity layer.

Directed verification passed source journal **15/0**, including idempotent write, conflict rejection and reopen readback. The full `relay::setup_control::tests` group passed **21/0/1 ignored**. The current-tree serial all-targets gate passed **1055/0/26 ignored** in the main library, with all integration targets at zero failures. Explicit MSVC target checking, fleet-core check, strict clippy, fmt and diff-check passed. The live CLI test now verifies that the source report is readable after both child processes release their database fences. Logs are under `artifacts/3dv0-main-development/history-report-v1`, with setup-control SHA-256 `89009e608c5ff18cb5654f0cad73b6c0d86260ffc3a355649905c51f84b587c0` and full-regression SHA-256 `1d4a921208738c280cf4457af8b956f5f9fc368b09a9251b9bbe0886054137fe`.

This v15 round established local persistence and restart readback of an authenticated remote history report. Later recovery and delivery tests are recorded separately in the remote history query design.

## Active WSS disconnect in the stock history-only entry

A loopback TLS frontend presents the repository fixture leaf. The source trusts the fixture CA through the normal `Network` client, and the target joins the same test Relay. The positive control receives the actual target receipt over the authenticated query session and keeps `remoteAckDelivery=Unknown`.

The negative control closes the source TLS stream after the Relay reaches the result delivery point. It exercises `run_with_history` with `once=false`, the stock CLI default. The original runner recorded the Rustls EOF and three automatic reconnect backoffs of 1, 2 and 4 seconds before the test failed with exit 101. The corrected stock entry treats the explicit history-only session as single-use and exits with the disconnect error. The source returns no history observation, target `TargetReplyWritten` retains its local meaning, and both databases and the target file match their original bytes. The test also waits for the source supervisor to terminate and drains the target session.

The result qualifies an established WSS connection interrupted before result delivery. Certificate replacement and public two-host HistorySession TLS are still open. A direct recheck from 3dv0 to `https://134.175.154.64:8444/health` returned `wrong version number` at the TLS handshake (`curl` exit 35). The production service was outside the test.

Evidence is under `artifacts/3dv0-main-development/history-active-wss-v3`. The original failing regression is under `history-active-wss-v2-red` and the raw IP probe is under `history-ip8444-recheck-v1`, both in the same artifact parent directory. The abandoned five-frame prototype is archived under `history-consumed-rejected-v1`. Its reused AES-GCM key/nonce and unnegotiated protocol change disqualify its passing tests as evidence of peer consumption.

## Stock history-only Relay and certificate replacement between connections

`--fleet-history` mounts `HistoryRouter` without a setup broker. The relay previously required both at the `fleetHistoryProtocol:1` hello, so the stock CLI closed an authenticated socket while the combined test router accepted the same hello. Negotiation now follows the explicit history mount, with the existing authenticated-device check. The stock CLI regression uses `router_with_history()` and separately verifies that a setup hello on that listener yields `FLEET_SETUP_UNAVAILABLE`.

On 3dv0, isolated stock relay, source and target processes used real WSS and two separately generated CA and leaf pairs for the same `127.0.0.1` origin. The original pair completed a query. After replacing the server chain, the original CA rejected the new leaf with OpenSSL verification code 20. The stock source exited 1, the server accepted zero stock TLS streams, no report was written, and the source database matched both its byte and logical baselines. A fresh source and target explicitly trusted the second CA and completed another query at the same origin. The two persisted reports match the target's SQLite receipt and the SHA-256 of the sampled target file. `remoteAckDelivery` remained `Unknown`. Independent OpenSSL checks verified both intended chains and rejected the wrong CA and wrong IP.

The rotation fixture preserved the startup observation timeout, missing CA key-usage extension, formal history-only route refusal and source database byte-baseline mismatch. The accepted round took each new baseline after the previous processes exited and the fixture checkpointed their WAL. An audit that required main database bytes to change after every WAL commit was rejected separately. The corrected audit reads the normalized SQLite originals with immutable access. The zero-byte WAL files and SHM sidecars generated by an earlier read-only diagnostic are retained as diagnostic outputs.

Evidence is under `artifacts/3dv0-main-development/history-cert-rotation-v6`. This scope covers certificate replacement between new connections on one host. The active WSS cut is the separate preceding regression. Public two-host history TLS, automatic retry and a peer-consumption protocol remain open.

The first serial regression finished at **1056 passed / 1 failed / 26 ignored** in the library. The failing existing WS fixture started its source before waiting for target login and logged `relay closed connection`. The original exit 101 and input readback are retained. The final test waits for the actual target welcome before starting the source. The corrected member passed in isolation and in the new full regression. The final 227-input run passed **1119/0/27** across **17 Cargo targets**, including **1057/0/26** in the library. Strict Clippy, fmt, diff checks, the default compile check, the fleet-core CLI build, CI validators **13/13**, and the explicit `x86_64-pc-windows-msvc` compile passed. The final audit rejected four variants with missing, filtered or contradictory evidence. The acceptance receipt under `artifacts/3dv0-main-development/history-final-v1/acceptance.json` has SHA-256 `b0b96027fa7dec00a72038ca2280f59401605e518436f373c4626292dc6425e1`.
