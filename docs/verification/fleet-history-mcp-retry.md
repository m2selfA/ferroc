# HTTP MCP successor and cancellation — task134

Completed and integrated on2026-11-25. Exact222 Rust/Cargo manifest: `e80aeea9ab6b2a59ab3bf9a315c519f8b11c4f6fad19fe27b0d18d3604fb9cee`. Two test files changed; production behavior, wire protocol and retry budgets are unchanged. Windows full qualification is tracked separately by135.

## Verified behavior

Two tests exercise the existing authenticated local HTTP MCP `transfer_reconcile` action. A real target settlement fixture supplies its receipt and Journal; the source has real fenced history. The successor case holds the first actual result before relay delivery, terminates the target socket, and waits for the target's separately approved new scope and authenticated connection generation. It then releases the first source socket as EOF. Only the configured second request produces a source report. The report matches the target receipt and new target scope, and target verifies source-signed acceptance. Ordering uses actual connection generation, not a sleep interval. This is a controlled local loss schedule, not arbitrary network-loss convergence.

The cancellation case invokes HTTP cancel while the first result is held. It requires cancelledLocally, no successor report, only one target approval scope, and successful reopening of the source database fence. Both cases preserve target Journal and target-file bytes, keep original DATA ACK Unknown, and show duplicate start cannot revive the terminal batch.

## Rejected predecessor and correction

Initial b1f...e7824/222 inputs passed its new directed cases but failed full library **1100/1/27**, Cargo101. The failed member was `real_cli_history_v2_explicit_retry_reprovisions_after_socket_loss`, under its unchanged8s successor assertion. No subsequent integration harness was executed in that rejected full run.

Cause: the old stock fixture arms a drop for the first result and a hold for its successor. Moving hold ahead of drop consumed the hold on the first result, so source never received EOF and could not create a successor. This was an introduced cfg(test) injection regression. The rejected source, actual test ELF/CLI, original exit101/logs and cause are retained in46 originals, archive SHA256 `b858402af3c71ab5e8c6dcc8700918f68612cee98e9dc03b710413c66564e825`. The b1f Windows full package was superseded before native full execution.

Corrected e80 restores drop-before-hold. A distinct `hold_dropped_history_result` flag exists only under `cfg(all(test,fleet-core))`, enabled by the new HTTP cases. The old stock helper and all preceding tests are byte-identical to sealed c42. No product timeout or assertion changed. Static-auditv0 initially expected a single-line store expression; rustfmt had split it across lines. The source was unchanged; a whitespace-aware scoped matcher corrected that audit error.

## Verification

Linux directed: former failing stock1/0 at original8s assertion, MCP11/0/1 helper ignored, original native retry1/0, fmt and strict all-feature/all-target Clippy0. These groups overlap and are not added.

Complete Linux execution from exact e80 isolated build inputs: **17 targets1163/0/28**, main library **1101/0/27**, docs **7+99**, independent default **1/0**. Raw Cargo and all image/member/source checks passed. The old stock failure is included in the successful full result.

The original pipeline next failed at CI because the ignored candidate lacked `scripts/tests`; no CI members ran there. Original ci.exit1/full.exit1 remain. A separate verification-inputs snapshot binds7 scripts, one workflow and8 fixtures; fixture bytes match the build candidate. CI13 and six independent oracles then passed from this snapshot. Complete-v2/audit-v2 exits are0; Cargo full was not repeated. Producer audit passed1 positive+14 negative controls.

The126-original full archive includes18 actual ELF images (17 tests plus CLI), complete222 source and16 auxiliary inputs. SHA256: `c4c5da0479169919fdbd1b365ac414c0c7bfbbbb011e25eabf224faa32d2803e`. Controller returned and independently verified every member, source/actual ELF mapping, all17 target member sets and original loaded-image record;1 positive+21 counterfactual controls passed. Raw producer scope text inherited Windowsdirected2 from b1f; this is a retained label error, not the current native count.

Actual e80 Windows native directed **3/0/0**: new MCP2 plus the exact former stock regression1. Original CreateProcess HANDLE proves image path/SHA and creation FILETIME before ResumeThread; both selected commands exited naturally. Candidate processes and W mapping cleared. Independent audit1+12 passed. All29 originals returned unchanged in archive `368962b2ec744d115f6a77257b046ba3aca13b7dc649118b9fa5711eacfe898c`. These are native directed results, not Windows full qualification.

## Integration and provenance

After all above gates, integration checked every canonical c42 before-hash, every e80 candidate hash, the managed recovery archive, and all191 old133 sealed files. Only `src/relay.rs` and `src/fleet/setup_relay_tests.rs` were applied by a checked patch. Canonical222 after-hashes exactly equal e80. Build paths remain the actual isolated paths in Cargo evidence; integration does not pretend those binaries were rebuilt at canonical root.

Recovery ID: `backup-37008e5c-9741-48b6-9731-5826f29b330c`; c42 archive SHA256 `5a5851d592d42e7c8dc3e750b40777e05833b3983ebbd390170cd89edcac707d`. Candidate `git diff --check` only inspects the enclosing repository, so the two-file patch separately passed `git apply --check --whitespace=error-all`. Canonical post-integration diff-check also passed.

Evidence roots: `artifacts/3dv0-main-development/history-mcp-retry134-v2` and its `full-v1`/`final-v1`. Initial b1f remains in `history-mcp-retry134-v1`. The current e80 Windows package SHA256 is `6c3a83b8494bd6d8a513027afb7aa60fb5cddb5673d127ec2171467a82fc43cc`; its17-test-image native full matrix is task135 and has its own acceptance.

This e80 milestone predates source-local durable request admission, later integrated and independently verified in #139/#145 (`fleet-history-durable-requests.md`). Public two-host HistorySession TLS132 remains blocked before TLS; manual GUI, global/target-wide replay protection, optimized delivery/tag/signature and production qualification remain separate. No commit, push, tag or current-service replacement.
