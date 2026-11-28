# Current Windows history/retry full matrix — #127

Updated: 2026-11-25.

## Frozen source and execution

The current 220 Rust/Cargo inputs have manifest SHA-256 `1c4014d2892a8af08969d441829b16bf8da91121b62f660bcf9c2dd2d42b6ae1`, the same source as the completed #129 Linux full gate. The explicitly targeted MSVC package has SHA-256 `71726a878e4cf30fbfa70c9c2aae88e8d4debb29cb0e024db97181f460fc18ff`. Independent Cargo mapping binds 17 full-feature test images, a fleet CLI, a separately built default CLI and a default-gate PE. This is 20 distinct PE artifacts; enumeration and build alone were not counted as tests.

The original v3 native run completed all 17 targets: **1252 passed, 0 failed, 41 ignored**. The separate default feature gate passed **1/0/0**, giving 1253 passed only when that separate gate is explicitly included. Library result is **1189/0/39** from 1228 members. Its 21 nested process summaries were excluded from the parent totals. No selected rerun or nested child count is added to the full unique totals.

The actual library PE was `c9a7319beda225db38fcb1b2c15c1b64c01a537a6d166e3ac86d9f731bd57370`, original PID 392796, creation FILETIME `134400607684425514`. Every enumeration and execution uses a new owned process with `CREATE_SUSPENDED`; the original process handle supplies path/hash/creation proof before a single resume, and the same handle confirms natural exit. Full library execution retains its 2700000 ms controller budget; no hidden case filter or product deadline extension was introduced. This controlled creation method is not an ordinary startup benchmark.

Four same-source native screens also passed separately: original active WSS, deliberate aborted TCP prelude, actual stock retry and caller-owned cancellation/drain. Each is one naturally exited test and is excluded from the full totals above. Physical Windows console Ctrl+C and manual tray/mouse interaction remain outside this evidence.

## Independent audit, cleanup and return

Controller independently checked exact pre-enumeration membership, all 17 full target results, the default gate, feature isolation, original-HANDLE lifecycle, the four screens and the honest input-hash observation taken during the full library. That input observation is not represented as pre-start evidence. Its one positive and 32 counterfactual refusals passed; the parser separately passed one positive and five synthetic format refusals.

Actual process enumeration found zero matching candidate PE processes. The temporary W: drive was restored and confirmed absent; a positive path test and an adjacent-directory negative test qualified the cleanup prefix. No unrelated process or service was stopped.

The 526 closed originals have archive SHA-256 `c9e03c3e9d57627d4db6e1236280ab6a6375af83068e4773b57aff09e6ef588d`. They were returned to 3dv0; all 526 file hashes, original 20-PE package and full audit were checked again. The same one-positive/32-refusal audit replay passed without re-running a product test. Evidence root: `artifacts/3dv0-main-development/windows-history-mcp-full127-v3`; returned record: `returned-replay-v1.json`.

## Preserved refusals

The old v1 proxy-fixture run and v2 initial Windows TLS abort remain rejected and source-scoped. The unchanged old PE's later one-case pass does not complete either old matrix. The initial Windows 10053 trigger remains unproven; the current test frontend only bounds rejected transport preludes and forwards a completed TLS session, with no product trust, reconnect or deadline change.

The first v3 postflight wrapper also remains preserved as a controller-only refusal. It required LF and rejected the original Python-written zero marker `0\r\n`; the outer marker was `0\n`. Both numeric exits were genuinely zero. No product run or raw marker was changed. Separate v2 postflight accepts exactly zero-LF or zero-CRLF, with two positive and eight negative byte-format controls; nonzero exits, missing/extra newlines, BOM and extra whitespace are still refused. The original failing wrapper, its log readback, byte diagnosis and corrected wrapper are included in the 526 originals.

## Scope

This closes #127 current-source Windows native full verification. It does not qualify optimized Windows binaries, a tag build, signature, ordinary startup latency, manual GUI acceptance, cross-host HistorySession TLS or production deployment. The #129 Linux debug full gate and #130 optimized Linux bounded candidate remain separate evidence. No commit, push, tag or production replacement was performed.
