# Local target-history observation: read-only transaction correction (#115)

## Result and scope

`FleetHost::observe_local_history` now reads the target's existing Journal without acquiring SQLite write admission or running schema initialization. It retains the original same-database native fence, validates the existing schema, and reads the requested row plus any reciprocal migration anchors in one `DEFERRED` read transaction. It neither creates a second database nor reopens any target file.

This is a correction to **local historical observation**. It implements no remote query, MCP tool, wire frame, source ACK, reapproval, retry, cleanup or publication permission. `remoteAckDelivery` remains `Unknown`; #79's authenticated remote history and lost-ACK reconciliation remain open.

## Observed defect and minimal change

Before the correction, `observe_local_history` called `db.journal()`, which runs the normal `Journal::attach_inner` initialization, including `BEGIN IMMEDIATE` and DDL checks. A real Host query with `PRAGMA query_only=ON` failed with SQLite error 8 (`attempt to write a readonly database`). The original red round executed exactly one test, failed, and retained raw Cargo exit 101 plus input hashes.

The correction changes only `src/fleet/host.rs`, `src/fleet/journal.rs`, and `src/fleet/host_tests.rs`. The Host routes this one observation to an existing-schema reader; other admission and mutation paths retain their original behavior. No busy-handler reset, schema migration or write fallback is introduced. A first green attempt encountered Rust lifetime compilation errors; its log and wrapper-exit gap are retained separately from successful execution.

## Native behavior verification

Four new public-API cases actually execute on both Linux and native Windows:

- `query_only` connection: known and unknown key, repeated read, paused Host, unchanged configured busy timeout/query-only mode and full allocation debt; close still refuses subsequent observation.
- Independent WAL writer: observation succeeds while another connection retains a real `BEGIN IMMEDIATE` transaction; its uncommitted value remains uncommitted and the Journal bodies/revisions and allocation remain unchanged.
- Missing/future schema: refusal without recreating a table, upgrading metadata or changing sentinel data.
- Corrupt indexed revision: refusal without repair, changed busy settings, leaked read transaction or lingering in-flight Host operation.

## Controller cleanup diagnostic erratum

The subsequent #116 native run exposed a controller diagnostic fault: a plain string-prefix comparison between a `/` root and CIM's native `\` paths can return an empty process list while that root's test image is running. The #115 directed runner used the equivalent diagnostic, so that empty list alone is not evidence of past process cleanup. Its original same-HANDLE process exits, exact five native test results, source hashes and retained failure records remain separate, checkable facts and are not rewritten.

The #116 evidence preserves a live same-PID reproduction and five normalized-path controls; its independent final cleanup must use `GetFullPath` with a trailing native separator. A later clean observation is labeled with its own time, rather than retroactively proving earlier absence. Prior sealed #115 originals remain byte-identical. See `artifacts/3dv0-main-development/target-history-full-windows116/` and the controller `CLEANUP-PATH-ERRATUM.md` collected there.

## Source and execution evidence

The qualified #115 source is 211 Rust/Cargo inputs; JSON-map SHA-256 `7a3f2339890cb83649032c4b9e4479eff4b72f4ca0df5c3e2f5c4634eed3999d`; archived bytes SHA-256 `703b0fd83e559d94931c96f5718d639dc5391a7b1d9ac086f738c897ada1c6c5`. Only the three files above differ from source-final-v3. The latter's JSON-map file SHA is `979157cd...9c68a0`, while its separate text hash manifest is `538d1783...714098`; these are distinct original files, not a hash contradiction.

- Linux all-features/all-targets serial: **17 actual Cargo images, 1021 passed / 0 failed / 26 ignored / 0 filtered**; main library **959/0/25**. Four new cases **4/0**, full Host group **28/0/1 ignored**, existing local settlement-history case **1/0**. Ignored and empty-image members are not passes.
- Doctests: **7 + 97 passed** in two actual groups. Formatter, strict all-target clippy, diff check and all **13 CI validator tests** exited 0. Source hash map was identical before/after execution.
- Explicit MSVC `x86_64-pc-windows-msvc` test build and all-target check exited 0. cap00 then executed **5 passed / 0 failed / 0 ignored**: the four new cases plus the actual Windows settlement-history baseline. Original member enumeration, raw exits and native same-HANDLE loaded-image path/SHA/creation FILETIME match PE SHA-256 `ecc4ce46bfa5207de5d068097cbad165ad356670d47ab66d74b53d11e42a8394`.
- Independent audit reparsed raw logs, all 17 image summaries, archive membership and source hashes, native member sets and process identity. **1 positive + 12 counterfactual negatives** passed. These are auditor controls, not 12 additional product tests.

Evidence root: `artifacts/3dv0-main-development/target-history-local-read-v1/`; red/green logs, `source-before.tar.gz`, source maps, `increment.patch`, raw Windows build mapping, `cap00-native-v1/`, and `independent-audit.json` remain distinct. The subsequent independent #116 full native qualification of these exact bytes is recorded in `windows-target-history-full.md`: 17 all-feature images1122/0/40 plus independent default1/0, aggregate1123/0/40, library1059/0/38. These are fresh native results; the five directed passes above are not added again, and historical GUI/source-final-v3 totals are not inherited. No commit, push, tag or production service change was performed.
