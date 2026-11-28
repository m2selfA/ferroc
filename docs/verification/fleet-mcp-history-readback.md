# Persisted remote-history report readback through MCP

## Capability and boundary

`transfer_get` accepts exactly one `historyRequestId` as an alternative to the existing task and stable-job selectors. The explicitly registered local transfer attachment must already have a configured `sourceTaskDb`. The response has `observationScope: sourceRemoteHistory`, the configured request ID, and the existing `SourceRemoteHistoryReport`, or `report: null` if absent.

The selector follows Runtime dispatch to `McpTransfer::read_remote_history_report` and the existing fenced source journal SELECT. It verifies the persisted body, columns, job digest, request binding and ACK state. It does not create a query worker, contact the peer, open the target Journal or file, change task phase, or upgrade the original DATA ACK. `remoteAckDelivery` remains `Unknown`. Database setup at attachment registration is a separate existing lifecycle; this claim concerns the report-read operation on that attachment.

Mixed selectors, nil/malformed IDs, unconfigured source databases and tampered report rows reject. The tool catalog still has no `transfer_reconcile` command. A persisted authenticated target-history description is distinct from a live transfer completion or a new remote authorization.

## Current-source verification

Evidence root: `artifacts/3dv0-main-development/mcp-history-report-v1`.

The final source manifest contains **220 Rust/Cargo inputs**, SHA-256 `3f192e4c52b84bd5982e8e0cf4da0f43e8c1bc55e19197a46683d83a892256a1`. The complete manifest was captured immediately after the final full run started; selected files had pre-run hashes. It is not labeled a complete pre-run freeze. Subsequent full readback verified source membership and all bytes unchanged. The warning correction changed only `src/transport.rs` and `src/relay.rs` relative to the first run's source manifest, so that earlier full run was not inherited.

| Gate | Final result |
| --- | --- |
| Linux serial all-features/all-targets | **17 targets, 1141 passed / 0 failed / 27 ignored** |
| Linux main library, included above | **1079 / 0 / 26** |
| Independent default feature gate | **1 / 0 / 0** |
| Rustdoc normal / compile-fail groups | **7 + 99 passed** |
| CI validator | **13 / 0** |
| MCP directed group | **26 / 0 / 1** |
| Source journal directed group | **15 / 0 / 0** |
| History relay/retry impact group | **3 / 0 / 0** |
| Windows native selected MCP/source-journal groups | **41 / 0 / 1** |

The full Linux recount maps every Cargo target to its actual test image, checks each image's `--list` members, and excludes **21 nested child-process summaries** from parent totals. Empty platform/feature-gated Cargo targets remain enumerated but do not count as executed product cases. Directed cases overlap full-suite membership and are not added to its total.

Default and fleet-only checks, strict Clippy, fmt, diff-check and explicit `x86_64-pc-windows-msvc` compilation passed. Final gate logs have no compiler warnings. The default warning cleanup removed an unconstructable completion variant and aligned test-only relay atomic imports/state with `test + fleet-core`.

The same-source native Windows PE SHA-256 is `1655761552dc7b33a52d495157fab0526c2a3022aee96d6987cf8eca44d269a5`. Each selected execution used controlled suspended creation, original process HANDLE image/path/SHA and creation-time verification before resuming the primary thread, followed by actual execution and natural exit 0. These are native component tests, not a current-source full Windows matrix or ordinary startup timing. A real process enumeration found no owned candidate process; normalized-prefix controls rejected an adjacent directory.

## Independent audits and provenance

The Linux audit passed one positive and **11 causal rejection controls**, covering empty/truncated logs, filtered or failed outer results, omitted members/images, unsuccessful or malformed exits, and altered source hashes/membership. The native Windows audit passed one positive and **9 rejection controls**, independently checking source/PE binding, groups, members, raw exits, creation time, load path and totals. Capture-fixture positive/wrong-SHA/wrong-path controls are separate from product test counts.

All **77 returned Windows originals** matched their controller SHA manifest. The manifest retains its original Windows relative-path spelling; the Linux readback uses validated `PureWindowsPath` parts rather than rewriting that original. The first POSIX-only reader failure is preserved in closeout notes.

`current-full-v2/`, `after-warning-fix-v5/` and `current-final-v3/` identify the final full run, directional/lint gates and final audits respectively. `windows-native-v1/` contains Cargo build JSON, PE packaging evidence and returned native originals. `acceptance.json` and `seal/manifest.json` bind these independent layers; the seal is reread only after writing logs have closed.

## Rejected records and open parent work

Earlier cfg/compile failures, the incomplete wrapper terminal receipt, audit-parser/regex errors, v3 audit syntax failure and the cross-platform collection reader error are retained. A temporary-directory tool reported an unregistered managed directory; it was preserved and not maintained or repurposed. Native evidence was written to a permanent repository artifact directory instead. Later passing results do not relabel any rejected round.

This completes todo **#126**, the local persisted-report MCP selector. Parent **#79** and session work **#125** remain in progress for stock/MCP orchestration of a new authenticated query, public two-host HistorySession TLS, and further retry/reconnect qualification. The native caller-owned retry API and prior bounded requery tests retain their own evidence. This increment does not claim a delivered original DATA ACK, durable peer consumption, production deployment, signing, or tag CI execution. No commit, push, tag or service replacement was performed.
