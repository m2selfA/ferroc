# GUI native operator review / fresh-round approval

## Current human acceptance (#24, 2026-11-28)

The operator subsequently performed the native GUI input directly. Seven idle lifecycle actions and a separate TARGET review/confirm →131073B stock-source/GUI-target transfer passed, followed by normal GUI exits and zero-debt SQL readback. #24 is complete within that single-host human acceptance scope. See [the exact report](gui-manual-acceptance-20261128.md). CUA session failures below remain rejected historical tool evidence; this does not claim the tool was repaired, two-host manual workflow, active drain, or full release qualification.

## #24 requested retry (2026-11-28)

A fresh isolated, unconfigured GUI was started before constructing any time-limited approval or transfer. The existing current226 GUI PE `04c3bc3e176a52517cf45bc692b1bfcfadb4e54093ff3496a54fdc041a677f74` ran as PID147912, with original creation FILETIME preserved as decimal string in `retry-result.json`. Its owned loopback HTTP listener54711 and native window were observed. No relay, source process, grant or DATA transfer was created.

The current CUA driver0.30.2 reports screen capture working, but UIAutomation desktop enumeration exceeded4000ms. RDP session2 was active, so this does not establish Session0 as the cause. A fresh named session returned active, then the next window snapshot was refused as session-ended. The final documented implicit-session control performed start_session → fresh screenshot → background Pause HTTP click with that exact `capture_id` in one Fabric program; click was refused **before dispatch**: `Capture-bound click refused: capture belongs to another runtime or session generation`.

No pause/resume, target approval, tray or natural-exit pass is claimed. No alternate controller or shell input bypass was used. The original-HANDLE supervisor force-stopped the owned GUI after its image/time/listener checks; GUI exit1 and controller exit0 are recorded separately. Own GUI/window/listener are absent after cleanup. At the end of this rejected retry, #24 remained pending on a working same-generation native input connection or legitimate operator interaction; the subsequent human acceptance above is separate. This retry does not invalidate the separately scoped historical source approval or process/controller evidence.

Evidence: `artifacts/3dv0-main-development/gui24-retry-20261128/`;12 closed local files were rehashed before transfer. `retry-result.json` SHA `1428bee9bd6a0b37072b4973eefe1814937db5d3c5f92aa85e8d59849ab4e4ef`. Screenshots were observed through the tool transcript; the exported capture JSON deliberately omits PNG bytes. No product code, driver, permission, plugin trust or production service was changed.

## Native source-card acceptance (#114, 2026-11-21)

The optimized source-final-v3 GUI was exercised in a separate cap00 Windows process against an isolated loopback Relay. This acceptance is **local SOURCE-role review and activation only**. No target agent, `send_file`, DATA route, file publication or remote approval participated.

- Actual loaded GUI SHA-256: `4bcee1fe0864658d4d9a6059a72a6c862d97be2514202182cb556cc1d630161c`; CLI companion `bad75a47ded43adc9847366decd79fe75ca91bc467d23009dfb264a97b5c96ac`. Both match the archived source-final-v3 package. Its text hash manifest is `538d1783...714098`; the separate JSON hash map has file SHA-256 `979157cd...9c68a0`. These are different serialization files describing the same 211 inputs.
- Native input was CUA SendInput **click plus Return on the focused button**, through the visible WindUI controls. It was not direct controller invocation or shell mouse injection; it does not establish pure mouse-only or human tray acceptance.
- A 38-byte no-clobber job entered Ready and, following explicit confirmation 4.613 seconds later, displayed **SourceSelectable** for the same review id. The same process wrote exactly one `native approval activated locally` line for the reviewed round. Original screenshots and input timestamps are retained.
- Between the Ready snapshot and confirmation, the candidate JSON was replaced with an invalid version. The original job still activated from the cached typed grant. Both byte sequences and hashes were preserved before mutation.
- The GUI exited naturally with code 0, confirmed through an independently retained original process HANDLE. The exact isolated Relay was then stopped after path/hash/native creation-time checks. Own test processes and monitored listeners were absent, as were the target file, target host DB and stage artifacts.
- Original expiry/no-effect/CUA capture failures remain separately rejected. A later replay-negative attempt was stopped by CUA before confirmation, so it is **not** a passed product replay test. The independent audit's 1 positive + 11 counterfactual checks are auditor checks, not additional native product cases.

Evidence: `artifacts/3dv0-main-development/gui-native-approval-v1/native-card-114/`; `ACCEPTANCE-SCOPE.md`, `attempt3/`, original GUI log, cleanup/exit receipts, controller-original hashes and cross-host audit. Identity stores, credentials and private environment files are excluded. The later #115 target-history code change is a different source snapshot; its qualification is recorded separately.


## Final source-v3 verification addendum

- Linux all-features/all-targets serial run: **1017 passed / 0 failed / 26 ignored**, no filtered members. Main library **955/0/25**; 17 Cargo target summaries; 211 Rust/Cargo inputs match the pre/post run receipts. `artifacts/3dv0-main-development/gui-native-approval-v1/linux-final-v3-audit.json` records each command exit and the 17 parsed summaries.
- Windows cap00 native run used the exact source-v3 PE package: 15 test-bearing all-feature images plus the separately compiled no-default feature gate. **1119 passed / 0 failed / 40 ignored / 0 filtered** across 1159 listed tests. The other two all-feature Cargo images are deliberately not counted as tests: `src/main.rs` has no test members, and `tests/fleet_feature_gate.rs` is `cfg(not(feature="fleet-core"))`; the latter's separate no-default image ran its one real test. Library image: **1055/0/38** (1093 listed). Per-image logs are under local `E:\\inter\\Desktop\\WIP\\2026\\10\\25\\ferroc-windows-native-results-v7`; hashes map to the 538d source manifest. No duplicate compile-only artifacts or ignored cases were counted as passes.
- Historical startup-only probe: the matching GUI release candidate launched on cap00 with isolated root/home, no relay and no auto-start. Screenshot confirmed ordinary startup has no approval card when fleet setup is absent. UIA did not respond, so the approval control itself was **not clicked**. The exact owned PID was closed and probe port 3237 confirmed absent. This is limited startup/readback and cleanup evidence, not native approval-card interaction acceptance.


## Implementation

A configured `fleet-core` GUI now has a local approval card in the existing WindUI window. The operator supplies a local job-description JSON, reviews the typed `RoundFile`, and separately confirms the exact review id. The controller reuses the active `GuiService` runtime, existing relay/setup scope and `LocalRoundRegistry`; it introduces no process, endpoint, MCP tool or protocol frame.

`src/fleet/operator_approval.rs` accepts only a bounded (≤64 KiB), strict version-1 description for a live `SingleOwner` fresh round. Device labels must hash to the exact grant endpoints. Recovery rounds, unknown authority fields, bad labels, out-of-range local clock uncertainty, expired grants, and non-local paths are rejected. It presents role, round id, devices, source and destination, bytes, content SHA, replace pre-image SHA/no-clobber, grant digest/expiry and local clock uncertainty. The exact typed grant is cached in memory; confirming does not reopen a mutable file. A one-use review id is tied to the current setup scope for at most 60 seconds.

Confirmation enters `Runtime::approve_fleet_fresh_round` and waits for the existing connected session to acknowledge source selection or target arm. That status is not peer approval or a transfer receipt. Stop closes local HTTP admission and relay first, then cancels/drains the in-memory approval observer; it does not promise rollback of accepted side effects. A reconnect/new runtime invalidates the review.

The `Review job` and `Approve this local role` actions are only `GuiControl` commands consumed by the existing native controller queue. HTTP/MCP still exposes no approval tool or route; relay data cannot create a native approval. The counterpart must independently approve/arm the same job, and source transfer still uses the existing MCP transfer tool.

## Implementation baseline (source-final-v3)

Frozen source-final-v3 contains 211 Rust/Cargo inputs, SHA-256 manifest `538d1783f9447cff1fceaf659bbf5c65ee50917c134bdca7be633d4b28714098`; archived input SHA-256 `ef5069dd962024eb7844c08a8d5b451e8d64ea3e38ded04287a6c49a684e56e5`. Linux exact-source full `--locked --all-features --all-targets` exited 0 across 17 Cargo targets; main library 955 passed / 0 failed / 25 ignored; all 211 inputs were unchanged before and after. Formatter, strict clippy, docs/default/CI checks, and four independently invoked Node/OpenSSL oracles in `artifacts/3dv0-main-development/gui-native-approval-v1/final-gates-v3/` all exited 0. The independent log audit is `linux-final-v3-audit.json`.

Four parser cases and three GUI-controller cases pass. They cover the cached grant surviving file replacement, no task registration before confirmation, mismatched review-id rejection, old setup-scope rejection after reconnect, no new approval MCP tool, and a real registry activation acknowledgement before the source becomes selectable. Existing GUI startup, MCP transfer, setup-agent and native-round regression groups pass. Explicit Windows MSVC target build/check and all-target test-image compilation exited 0 from source-final-v3.

**Source-final-v3 cap00 native execution completed in v7, as recorded above.** Runner iterations that stopped on test-fixture discovery are preserved separately (`windows-native-results-v3` through `v6`) and are not acceptance results. Source mapping identified two all-features images with zero test members: the `src/main.rs` bin test harness contains no tests, and `tests/fleet_feature_gate.rs` is intentionally cfg-disabled when `fleet-core` is enabled. Neither contributes a pass count; the latter has a separately compiled no-default-features image and is executed as an independent gate. The completed v7 run was evaluated against per-image `--list`, raw exit, test summary and PE hash.

## Remaining boundaries

- #114 verifies native SOURCE-role button activation by CUA click plus Return, with original UI/Runtime evidence. Pure mouse-only/manual tray input, TARGET-role card acceptance and bilateral transfer remain outside that record.
- No second-party dynamic proposal distributor/coordinator exists here: the operator supplies a previously created fresh RoundFile. No issuer, bilateral automation, batch approval, automatic reconnect, remote acknowledgement reconciliation or recovery-round UI is added.
- The parent todo #78 remains open until its bilateral native request/approval orchestration contract and its live validation are addressed. No commit, push, tag or production qualification was performed.
