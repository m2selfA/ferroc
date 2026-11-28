# History query backend verification (#123)

## Implemented boundary

`HistoryQueryBackend` is an explicit native per-connection adapter. It consumes an already approved `HistoryQueryScope` and role-specific `HistoryQueryApproval`. It does not mount a WebSocket route, MCP tool, relay endpoint or new service. Incoming message fields cannot provide a grant, database path, peer pin, clock, profile or sender identity.

The four phases remain Offer, Challenge, Confirm and Result. Source results carry a descriptive target-history observation or `unresolved`. `TargetReplyWritten` records only the local transport write. Neither result is a CommitAck, current-file proof, source completion fact, lease renewal or debt release.

The backend bounds active/history entries, inbound and outbound queues, message sizes, write reporting and local deadlines. Synchronous trust, file and SQL work runs through tracked blocking owners. A cancellation, timeout, panic, observer drop or shutdown keeps the real worker, blocking owner and handed writer counted until they release. A handed `HistoryEmission` holds the backend strongly after the outbox transfers it to the writer. The queue itself retains only a weak reference, avoiding a backend cycle.

## Verification

- Backend lifecycle and protocol group: **24 passed / 0 failed**, including the handed-writer lifetime regression, queued cancellation, five-second write report, queue saturation, blocking panic, shutdown drain, peer drift, phase ordering and replay controls.
- Source journal group: **14/0**.
- History query owner and target resolver group: **55/0**. This is the real mounted path `fleet::history_query::owner::tests`. An earlier `fleet::history_query::tests` filter matched zero tests and remains invalid evidence.
- HTTP MCP regression: **4/0**.
- Default feature compilation, fleet-only compilation, strict clippy and rustfmt pass. Explicit Windows MSVC `cargo xwin check --locked --target x86_64-pc-windows-msvc --all-features --all-targets` passes.
- Current-tree serial all-targets regression: **17 actual targets, 1101 passed / 0 failed / 26 ignored**, with **1039/0/25** in the main library. Doctests are **7+99**, the standalone default gate is **1/0**, and the CI validator runs **13/13**.

The current backend source SHA-256 values are `3490dc584090002a23297521d9f4813247b811d46f2017b279239b823c406097` for `src/fleet/history_query_backend.rs` and `b6a372e82d272d8d692b5050eee3e50d61825a45f711c203bd0598c4cdb275e8` for its tests. The source hashes match before and after the serial gate.

## Retained rejected records

The first handoff test failed because a handed writer retained only a weak backend reference. The first queued-cancellation attempt also failed before the owner release fix. An initial format/clippy round failed before the final lint gate. A combined Cargo filter was rejected by Cargo without running product tests. The wrong history-query module filter returned zero tests and was voided. The final runner wrapper wrote a literal `0n` to `runner.exit`, while each stage exit and `complete.exit` contains canonical `0` and the Cargo logs pass. The wrapper defect remains retained as a tooling rejection.

## Scope

This closes the local backend component and current-tree regression for #123. It does not add a network query route, automatic reconnect, remote ACK reconciliation, persistent query-result journal, two-host query evidence or a new MCP tool. Those remain separate work.
