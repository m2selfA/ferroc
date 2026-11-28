# Fleet history v2: source-signed result acceptance

Both role configurations must set `history.consumptionProof: true`. The history session checks the exact relay welcome before sending or accepting history frames. The existing history listener supports both versions without automatic downgrade. V1 still reports `TargetReplyWritten` after the four-phase exchange. V2 reports `TargetVerifiedSourceAcceptance` only after target-side verification under the original live reply owner. A local proof write is not a claim about target delivery. Neither outcome changes the original transfer's `remoteAckDelivery=Unknown` or proves source SQL durability.

## Executed checks

- Two stock Linux CLI processes used the existing loopback Relay/WS listener in each v1 and v2 case. The persisted source report matched the original target receipt; target database and file bytes were unchanged. The v2 case additionally checked the target's verified-acceptance outcome and both live connections' negotiated version.
- The backend discarded or corrupted the proof after the source accepted the result. The source still obtained its local observation, but the target did not report verified acceptance. A genuine WS routing test rejected v2 acceptance sent to a v1 peer.
- Independent Node/OpenSSL re-encoded a v1 vector and two v2 vectors: unresolved and an actual settled test receipt. V1 verified two signatures with 11 rejection controls. Each v2 vector verified three signatures with 17 controls. The new signature binds the signed Offer, signed Challenge, exact Result, and digest of the random challenge revealed inside the encrypted Result. The fifth frame is a signature, not another use of the Result AEAD key/nonce.
- The Windows AMD64 test PE ran ten native owner, backend and WS-route members. The original process HANDLE supplied image path and creation time before resuming each case. The three enumerators and three executors exited naturally. This is not Windows full regression or Windows stock CLI acceptance.

## Rejected runs

The first transport freeze emitted **1067/1/26** in the Linux library and raw Cargo exit **101**. Its settled-vector test unconditionally unwrapped an optional export path. The old executable reproduced that panic with no export variable. The isolated reproduction log has no separate exit file; the full rejected run supplies its original Cargo exit. The corrected test makes the export optional without removing receipt, proof, database-equivalence or debt checks. The next 249-input freeze differs from the predecessor in the test file alone.

An older Windows run timed out. A focused `MainModule` observer then failed to bind the image of a short-lived case. Neither round contributes to the accepted Windows count.

## Final gate

Linux: **1130 passed / 0 failed / 27 ignored** across 17 Cargo targets; library **1068/0/26**; doctests **7 + 99**; CI validators **13/13**. Strict Clippy, formatting and input readback passed. Windows: **10/0/0** native directed cases. Seven counterfactual evidence controls were rejected; all 104 sealed files matched on post-close SHA-256 readback.

Ledger: `artifacts/3dv0-main-development/history-consumption-final-v2/acceptance.json` (`1bdeef2122be3567f51801f6fa22b312af1d37f540c7f5b4bc2a0514fa500596`). Public two-host HistorySession TLS, automatic re-query with fresh paired approvals, and an MCP reconciliation entry remain open.

## History-only configuration guard

A file with `history` now requires `dataRoutes` to be false or absent and `transfer` to be absent. `SetupProvision::load` rejects the conflict before opening the identity store or connecting. This covers `transfer.mcp` as well as a transfer plan with MCP off. It does not remove the explicit native combined-session API.

A stock CLI test allowed transfers and gave the source a valid local grant and mixed configuration. The old executable connected to the loopback TCP listener; the test retained exit 101. The new executable refused before connecting and left both databases and the target file byte-identical. Same-source controls passed: Linux configuration 20/0, three stock CLI cases (mixed rejection, v1, v2), and the existing transfer MCP group 24/0/1. Formatting, strict Clippy, default compilation, CI 13/13, and an explicit Windows target check passed. This is a directed increment, not a new full regression or Windows run.

`artifacts/3dv0-main-development/history-exclusive-config-v1/acceptance.json` binds both CLIs and 249 inputs (three changed files). SHA-256: `d68e4b39cd4b2f0935b2765bfd199ae29fe5be48a9cb5647afff2f43d5e21069`. Forty-two archived files matched after log close. The earlier 104 originals also matched.

## Independent v2 requery after disconnect

On Linux and Windows, four independent test subprocesses ran the existing native v2 `HistorySession` adapter over two loopback relay instances. The first relay reached the result delivery boundary, then closed both current connections before source delivery. Both old query outcomes were errors, not operation timeouts. The processes exited, the failed request had no source report, and the source database, target database and target file matched their pre-query bytes.

The second generation used separate local source and target approvals, a new configured request ID and two new Runtime scopes. The source report matched both measured new scopes, the original job digest and the actual target receipt. Its authenticated wire request ID differed from the configured request ID. The v2 target reported `TargetVerifiedSourceAcceptance`; the first request still had no report. Target database and file bytes remained unchanged, and the original DATA `remoteAckDelivery` remained `Unknown`.

This was an explicit requery using the current adapter inside test subprocesses, not a stock CLI restart, automatic retry, or proof of a durable cross-process request-ID reuse gate. The only Rust change was `src/fleet/setup_relay_tests.rs`. Linux relay regression: **27/0/1**; Windows native: **one directed parent passed**, with four nested subprocess executions. Strict Clippy, formatting, and explicit MSVC compile passed. The public IP `134.175.154.64:8444` still returned `wrong version number` before IP certificate validation; there was no public query session.

Ledger: `artifacts/3dv0-main-development/history-v2-requery-v1/acceptance.json` (`056fe2be6822b5562b2cc49a3b09dd4baaae8f4f2796947ca4f6b59dd597a8c7`). Four falsified records were rejected. All 52 archived files and the 42 prior originals matched after log close.

## Stock CLI v2 explicit requery on one relay

Two generations of stock `ferroc agent --fleet-setup` processes used one loopback history-only Relay. None of the four processes used `--once`. The relay reached the first v2 result delivery boundary and disconnected both peers. The first source and target exited with code 1, without a history completion or reconnect log. Both SQLite databases and the target file matched their pre-query bytes. The first request had no persisted report.

The second pair loaded separate explicit local configurations with a new round, request and setup binding identifiers. Both authenticated relay connection generations changed. The new source report was the only report row; its wire request, source and target Runtime scopes, job digest and receipt matched the authenticated output and original target settlement. The target verified source acceptance. The original DATA `remoteAckDelivery` remained `Unknown`. Both later processes were stopped by the fixture after success; this is not a graceful-shutdown result. The first generation's Runtime scopes were not exported by the CLI.

Only `src/fleet/setup_relay_tests.rs` changed. Linux stock group **4/0/0**: ordinary v1, mixed-config rejection, ordinary v2 and the two-generation requery. The standalone run is a repeat of one group member, not an extra test. Formatting, strict Clippy and the explicit Windows MSVC target check passed. This is not Windows native stock verification, automatic retry or public two-host TLS.

Ledger: `artifacts/3dv0-main-development/history-stock-requery-v1/acceptance.json` (`7c17396243e45b6c4f3b9ba619378c815bdf21520bdf7f3b5726d0d5e4097fd0`). Five counterfactual evidence controls were rejected. All 24 originals and 52 previous originals matched on readback.
