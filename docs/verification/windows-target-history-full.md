# Current-source Windows native freeze: local target-history read correction (#116)

Scope update: subsequent #118 changes `src/fleet/mod.rs` to repair the fleet-core-only build. This report remains qualified only for its explicit `7a3f...` predecessor source; it does not qualify the new `ae8fff54...ed452d7` current bytes. New Windows native qualification is tracked separately as #119. The sealed original report is unchanged.

## Accepted scope

This record verifies the exact 211 Rust/Cargo input set after #115's local target-history transaction correction. It is a native Windows test-suite qualification, independently reconstructed from original Cargo mappings, per-image enumeration, execution logs, raw exits and original-process image evidence. It does not implement remote acknowledgement reconciliation, qualify a tag or optimized release, or replace native/manual GUI interaction acceptance.

Input JSON-map SHA-256: `7a3f2339890cb83649032c4b9e4479eff4b72f4ca0df5c3e2f5c4634eed3999d`; source archive SHA-256: `703b0fd83e559d94931c96f5718d639dc5391a7b1d9ac086f738c897ada1c6c5`. Only `src/fleet/host.rs`, `src/fleet/journal.rs` and `src/fleet/host_tests.rs` differ from source-final-v3. Its older Windows totals are not inherited.

## Native result

- All-features/all-targets: **17 Cargo images, 1122 passed / 0 failed / 40 ignored / 0 filtered**. Fifteen images have listed members, including one GUI-bin harness whose only member is explicitly ignored. The two expected empty images are `src/main.rs` and the all-feature-disabled `tests/fleet_feature_gate.rs`; neither contributes a pass.
- Separately built no-default gate: **1 passed / 0 failed / 0 ignored**, with its own no-default CLI and actual native image proof.
- Aggregate including that independent gate: **1123 passed / 0 failed / 40 ignored**. This is not 1123 plus another default-gate pass. The earlier five directed #115 passes are not added again.
- Main library: **1059/0/38**, matching **1097** original listed members. All four new local-history cases actually execute. The library wait budget remains 2700000 ms; other image waits remain 600000 ms. These bounded process waits and native checks are not hard real-time guarantees.
- Both original inner runner and outer task exit **0**. Each actual executed/ignored member set matches its pre-execution enumeration; every per-image raw exit is preserved. Test-bearing images have same-process-HANDLE `QueryFullProcessImageName` / `GetProcessTimes` path, SHA and creation-FILETIME proofs.

## Build and artifact provenance

Four original MSVC build groups completed with exit 0, using explicit `--target x86_64-pc-windows-msvc`. Cargo JSON maps 17 unique test artifacts, two feature-isolated CLIs and the independent no-default gate. The fleet and default CLIs use different build roots and package paths, so the later build cannot overwrite the earlier artifact.

All 20 actual PE files were checked against the package before and after execution. Primary library SHA-256 is `ecc4ce46bfa5207de5d068097cbad165ad356670d47ab66d74b53d11e42a8394`. Package JSON SHA-256 is `0dcef29400eb49178260330962796b1c5f028ef3daa40d32189f568a683d798d`; original package ZIP SHA-256 is `401e365a7d6b6c9bcffc0a6ed6e9b8d72d28a9f0014873077495be9ee832c20f`. Proxy CA fixture bytes are bound to that ZIP. This is a debug verification package, not an official release artifact.

The companion Linux qualification remains separately bound to these same source bytes: 17 targets **1021/0/26**, library **959/0/25**, doctests **7+97**, strict clippy/fmt/diff and CI **13/13**. #116 does not count those as additional Windows tests or rerun them by implication.

## Cleanup diagnostic fault and independent correction

The original runner's final `ownedProcesses=[]` diagnostic is **not qualified evidence**. It compares a root containing `/` with CIM executable paths containing native `\` separators using plain `StartsWith`, and can therefore miss a live test process. The same fault affected the earlier #115 directed diagnostic; its empty list alone cannot prove past cleanup. The earlier real HANDLE exits and executed test results remain separate facts.

This defect was actually reproduced while library PID 606196 was still running: the legacy selector returned none, while a normalized selector found the original PID/image. Five read-only path controls cover slash/backslash/case variants and exclude sibling-prefix/parent paths. A separately retained observation also checks the original running image and rejects wrong SHA and wrong existing path.

The native suite, original runner/helper bytes, assertions and deadlines were left unchanged. Only after the complete original outer/inner exits were 0 did `verify-postflight-v2.ps1` independently check normalized process paths, all 20 PE hashes, script-byte stability and actual temporary-drive removal. That fresh observation found **zero owned candidate processes** and **no remaining temporary drive**. The private physical shadow folder remains local; its entire tree is excluded from the returned evidence package. A current clean observation is not used to rewrite the earlier faulty empty-list claim.

## Independent audit and retained originals

The final auditor requires original build/outer/per-image exits, exact source/archive membership, native member sets, original loaded-image identity, default-gate isolation, unchanged PE bytes, the live cleanup-predicate control and the corrected independent postflight. **1 positive + 31 counterfactual negatives** pass; these are auditor controls, not 31 additional product tests. The separate live image observer has 1 positive + 2 refusals, and cleanup predicate validation has five controls.

**368 controller originals** were returned to 3dv0 with exact per-file SHA agreement. The same auditor replayed there against the original MSVC package and raw Cargo records, reproducing counts and all 31 refusals. The 340-file native-output set stayed unchanged during both audits. This is cross-host audit replay, not another native Windows execution.

Original pre-terminal audit exit 1, prior unaccepted auditor/postflight versions, failed tool calls, the slash-prefix defect and its reproducer remain explicit. No prior sealed #114/#115 ledger is overwritten. A failed raw suite or outer task would still reject acceptance; the cleanup correction does not turn a failed test into a pass.

Evidence root: `artifacts/3dv0-main-development/target-history-full-windows116/`; original build groups `build-v1/`, package mapping, controller original ZIP/manifest, `cap00-replay-v1/native-v1/`, native `audit-v2/`, `cross-host-audit-v2/`, and cleanup erratum. The final ledger and post-log-close SHA readback independently seal these scopes.

## Remaining work

#79's explicitly authorized remote target-history query / lost-ACK reconciliation, #78's bilateral approval coordinator, automatic reconnect/reapproval, manual tray/mouse work, optimized current-source release qualification, real tag CI/signing and production acceptance remain open. No product-source edit, commit, push, tag or production service replacement occurred during #116.
