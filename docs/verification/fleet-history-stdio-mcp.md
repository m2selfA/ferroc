# #146 Stdio MCP History Reconciliation

Status: completed for this bounded increment. The candidate is an uncommitted dirty worktree based on 3dv0 HEAD `235724a51546966000d5dac656929f36935472ca`; qualification is bound to the exact 226-input candidate manifest SHA below, not to that base commit. No commit, push, tag, signing operation, production replacement, or service restart was performed.

## Implemented surface

- `ferroc stdio` keeps its default catalog unchanged at 25 tools.
- With `--fleet-setup FILE --home HOME` and `fleet-core`, the CLI loads an existing paired `device.json` and an explicit history provision. Both flags are required; stdio never pairs and never starts a query automatically.
- The explicit provision installs the existing History MCP path in the same Runtime. It reuses the existing approval, HistoryQueryBackend, HistorySession, report, retry/drain, and target-history semantics. No new service or listener was added.
- The directed test module is mounted from `src/fleet/setup_relay_tests.rs` and lives in `src/fleet/history_stdio_tests.rs`.

## Verification

Candidate source accounting:

- Baseline manifest: 225 inputs; candidate: 226 inputs.
- Candidate manifest SHA-256: `6d128626c5dcaa9ea77456f515381c2ee309fa4604369362996931208ded3d3d`.
- Canonical baseline mismatches: none.
- Integrated source hashes: `src/main.rs` `8a8ca1c0c501c7470b907b038ae123c9c04c4b38002b37019393bb6dd6af46ee`; `src/fleet/setup_relay_tests.rs` `f21e0eb8e4d8bc5a4e88e67af73f1350b8bf02b124f049e1fb53db1798f1f499`; `src/fleet/history_stdio_tests.rs` `04dfb9c14745624754c4ec1f910cca6a0ca685a108ef3ca41faf889845a53527`.

Directed stdio group: **4 passed / 0 failed / 0 ignored**, cargo exit 0. It covers the default 25-tool catalog, explicit 26-tool catalog with `transfer_reconcile`, offline-only `get`, `start` launching the query and `get` returning the authenticated target history receipt, cancellation, EOF drain, no successor request, partial flags, missing paired home, and target-only provision rejection. `remoteAckDelivery` remains `unknown`.

Canonical current-tree full regression:

- Command: `RUST_TEST_THREADS=1 cargo test --locked --all-features --all-targets`.
- 17 test targets: **1186 passed / 0 failed / 30 ignored**. The main library contributed **1123/0/29**; integration targets contributed **63/0/1**.
- Cargo exit: 0. Log SHA-256: `73e28132fabb4bdbd699fc540e3973c0ec10a011059e081f953e19479cac028a`.

Independent post-gates all exited 0: default serial tests, strict Clippy, explicit `x86_64-pc-windows-msvc` fleet-core check, CI validator, rustfmt, and diff-check. The default main library was **13 passed / 0 failed / 1 ignored**; its full log SHA-256 is `b3b317e5777fe2003276034ce14ef6cd6a822cd748a29bb528b1b559ebf13815`. Strict Clippy log SHA-256: `c4349b2450b5858feac0143a9ccc37cd1e85dde3f6b1b36edd24e90f1fc66c87`. Windows target-check log SHA-256: `cb21e07fcf6232059571bda85508ae2d4001986101e7eb65b320344ad85e09ff`. CI validator log SHA-256: `d9cf28446d87611f6a400ea0be8302334259c53044c99522b5857f1ef31318da` (13 tests). Acceptance ledger SHA-256: `aba4a6395339307472b03b79b7abd51f56d7ae100862999d1c876f3697b11aa2`.

## Rejected Evidence

The first canonical-tree directed attempt used the pre-integration `target/debug/ferroc` binary without `fleet-core`; `--fleet-setup` was rejected as an unknown option. That stale-binary harness failure is retained at `integration-v1/stdio-directed.log`, SHA-256 `44f77c773ef55a6f1b1dfc9d79a8a3def4cc2afc072a32ba419e39804f0b83be`. The final run explicitly rebuilt and selected the fleet-core binary, SHA-256 `45653d62e2dc1ab21272aee0a98d241739f970879c1aca19f3acf38b550215f7`. The original ELF was independently reverse-read at `target/debug/build/ferroc/9014ee562c62984e/out/ferroc` (200,350,272 bytes, BuildID `3c258fddba9c435e24ab23f889912ece73412452`). The later `target/debug/ferroc` has a different SHA and is not attributed to the directed run.

## Post-seal Audit

The final read-only post-seal audit passed **291 checks**: all 226 candidate input hashes, the 17-target **1186/0/30** aggregate, directed **4/0/0** log, six post-gate logs, report references, the original directed ELF SHA above, and the acceptance ledger/digest. Receipt: `artifacts/3dv0-main-development/stdio-mcp-postseal-audit-final-v7.json`. The acceptance ledger itself was not rewritten.

Eight checker failures are retained as `stdio-mcp-postseal-audit-rejected-v1.json` through `v8.json`; each was an audit-tool/schema, wrapper-parsing, bounded-search, or documentation-reference defect, not a product test failure. The initial conclusion that the ELF was unavailable was corrected after searching Cargo build outputs and finding the exact recorded SHA. Two earlier read-only post-seal audits each passed **289 checks**; receipts `artifacts/3dv0-main-development/stdio-mcp-postseal-audit-final-v5.json` and `artifacts/3dv0-main-development/stdio-mcp-postseal-audit-final-v6.json`. After correcting the full v6 path reference, final audit v7 passed **291 checks** and verified all eight retained checker-rejection receipts; receipt `artifacts/3dv0-main-development/stdio-mcp-postseal-audit-final-v7.json`. The acceptance ledger remains unchanged.

## Boundaries

- Network evidence is the authenticated loopback Relay/WS fixture only. Public two-host HistorySession TLS remains blocked by the separately recorded infrastructure state: 8441/8443 are not safe HistoryRouter entries, 8444 is plaintext-only, and 9444 is externally unreachable.
- Target history remains a historical observation, not proof of the original DATA ACK delivery, current target bytes, or publisher durability. No DATA ACK, lease, stage debt, or completion fact is upgraded.
- This does not qualify public two-host TLS, automatic reconnect, a signed/formal release, or production deployment. Parent #79 remains open for public-TLS remote-query acceptance and any stronger remote-ACK claim.

Evidence root: `artifacts/3dv0-main-development/history-stdio-mcp-v1`.
