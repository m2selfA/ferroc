# Explicit configured MCP cooperative cancellation — #80 candidate

This report binds the historical241-input batch. The later [242-input recovery/checkpoint cancellation](fleet-resume-cooperative-cancel.md) has its own full Linux, directed Windows and stock restart evidence. The first-batch fresh-only restriction below is not the current support boundary.

**Integrated, uncommitted and unreleased.** The241-input configured MCP increment passed Linux95 and Windows97 distinct directed cases, same-source Linux full1248/0/33, and three independent stock CLI scenarios.764 originals were cross-replayed before exact integration. This does not qualify two-host cancellation, recovery/checkpoint combinations, target cleanup, full Windows regression or a release. The predecessor native-only238-input increment remains separately qualified in [fleet-peer-stop-native.md](fleet-peer-stop-native.md).

## Operator-visible behavior

`transfer.cooperativeCancel: true` is a local opt-in on each endpoint, defaultfalse. In this first batch source must use MCP, and all rounds must be fresh without retained checkpoints. Recovery/checkpoint combinations reject before networking. Existing grant/pin/setup/ticket permissions remain mandatory. A target which does not opt in refuses Cancel; the source then reports local interruption/unknown, never peer stopped.

`transfer_cancel` still returns whether the request was accepted, not whether the peer stopped. Use `transfer_get` after terminal drain. An authenticated retained-stop result has `phase: interrupted`, `failure: localStop`, and optional `peerStopObservation`, with `remoteCleanupConfirmed:false`, no completion receipt and no peer-reported committed bytes. Failure/lost reply has no peerStopObservation. Completion after FINISH can still return a normal authenticated receipt; cancellation cannot withdraw target completion.

Stop observations are CurrentRuntime only. SourceTaskHistory keeps its existing schema and serialization; reopening history does not reconstruct a live stop observation or falsely persist peerStopped. History retains descriptive Interrupted/LocalStop and peer-reported coverage, not a cleanup/ACK-delivery proof. This is a deliberate bounded API scope, not persistent remote reconciliation.

## Ownership and limits

The actual MCP task owns the same SourceHandoff/SetupLease/ticket/SourceWindow. The outer task table retains that worker for soft user cancellation rather than dropping it before Cancel can be sent. Its10s ceiling covers the existing admittedsend5s and stopwait5s, always inside the original task deadline. Original send future is not restarted. Runtime/session shutdown uses an independent hard stop and still drains owned captures before terminal publication. OS-blocking IO retains its existing cancellation latency limitations.

Target uses the native stop path only with its local opt-in and closes host before reporting targetStoppedLocally. The source reports peerReportedStoppedRetained only after authentication. Separate fleetTransferStop events never masquerade as fleetTransferCompletion. Queue cancellation before handoff/connection does not create a network stop proof; sequential batches cannot advance past Interrupted. Remote Cancel is never a target-local permanent-disposal approval, and no stage/debt deletion is added.

## Directed evidence

| Platform | Exact groups | Unique passing |
| --- | --- | --- |
| Linux |configuration25, tasks20, Runtime7, sourcehistory15, MCP28 |95 |
| Windows |configuration24, tasks21, Runtime9, sourcehistory15, MCP28 |97 |

Both MCP groups also enumerate1 ignored child helper. Extra runs of9 cooperative members and2 live members are subsets, not added to totals. The new cooperative ownership cases cover retained worker until actual result, hard shutdown, original deadline, queued capture release, wrong/unrequested peer result, late receipt, lost reply and realRelay/WS worker+history reopening. Existing task/lifecycle/history/MCP tests continue to pass. Strict Clippy, default compilation and explicit MSVC compilation passed.

The real configured fixture uses initialized stdio JSON-RPC tools/call dispatch, two authenticated agent WS sessions, independent local identities/pins/approvals, actual setup proofs/route tickets and real DATA. Both actual welcome events precede send_file. A per-job cfg(test)-only gate holds target after a DATA write so cancellation is deterministic. That gate is absent from production.

For2MiB jobs, Linux cancellation observed262144B and Windows196608B; these are separate in-flight observations, not a fixed expected transfer quantity. With target opt-in, MCP reports stop and the target row is CancelRequested; without it, MCP has no stop observation and row remains Transferring. Both retain2097152B+1slot debt, no target path and no completion receipt. Source bytes remain unchanged. Assertions validate actual target SQL/File states during fixtures; those transient trees were not exported as independent target-state archives. These are same-process integration cases, not independent CLI processes, two-host, GUI HTTP or cleanup qualification.

Windows PE was built by Linux Rust1.100 xwin and executed natively. The original five executions all exited0. A first auditor wrongly demanded Linux's25 configuration tests on Windows, which has24 because `linux_target_requires_explicit_anonymous_stage_and_rejects_replace` is explicitly Linux-only. That audit exit1/log/script remain. The corrected audit enumerates the actual unchanged PE and matches every original parent member, including ignored members; no product test rerun.46 original files were independently replayed on3dv0;5 result forgeries rejected (falsepeerstop/completion/debtrelease/receipt/publication). Windows owned processes are gone.

## Identity and retained rounds

Source241 manifest SHA `6e8b489f9ea331a6ad80d6c2f5fcd4f9cbb77c5d87ebef319af69ec5fc6bbf22`; candidate archive `ae700d7cff89e8bbd6c8189899e8e7649d120ce57fd85fa7929d87f43b9d3e05`. Wire/auth/lease, sourcehistory serialization/schema, target Journal and disposal implementations remain byte-identical to native238 baseline. The relay_io change is a cfg(test) deterministic gate; native pump semantics are unchanged.

Windows testPE `d0790c206733e1b9088027500b2aee3233c2ef9dcf4c4320a9bc216544ecc97c`; CLI `e5a7438c6410007af9b31a7ea5ea912b628d431c781677804742ac0ddb96017f`.46-original archive `5ef3209bd59332b3572fe48b04c35a4dfc11249d3ba0b469e7a335db3b032c1d`, acceptance SHA `86cd65586c9738012ff23d014a6f794c971bcbe7926173a56e261671ff4dd724`. This is file/Cargo provenance and native execution, not independent OS-module-load or stockCLI evidence.

Root `artifacts/3dv0-main-development/cooperative-task80-v1/` retains: configv3 7/18 (newfixture issued=now failed correct clock-uncertainty gate, then17 poisoned shared-lock failures; fixed fixture timestamp only), v4 strict Clippy collapsible-condition error, v5 E0599 reserved getter typo before execution, v6 lowercase UUID environment-name rejection before connection. Nonunique edits/tool payload schema errors were rejected before writes. Product clock/permissions/assertions and original limits were not relaxed.

## Full gate and independent stock process acceptance

Linux17targets: **1248/0/33**, mainlibrary **1184/0/32**; independent default1/0, docs7+101. Original full-v7 and independent audit exits0.532 originals,20 actualELF images,64 raw gate receipts and276 verifier inputs were sealed and replayed on the Windows controller;5 parent-log forgeries rejected. Full archive `215e9b79a378708b1237a837f8f9d3c6cdb7911eaaab2e17b1099b7ac9650497`. This qualifies the debug test images, not the optimized stock artifact by inheritance.

A separate same241-source `--release --features fleet-core` stock CLI was built with actual Cargo mapping and ELF SHA `b7b8cba5353365b0c7e46fa88aaacf182545706cc5688ab35883961cc3892ae2`. Three fresh local relay/source/target process groups used product-generated request cards and real relay OAuth `/mcp`:

| Scenario | Source observation | Target facts |
| --- | --- | --- |
|1MiB normal completion + late cancel |authenticated receipt; late cancel returnsfalse |Completed, targetSHA and source/MCP/target/SQL receipts equal, zero debt |
|32MiB cooperative cancellation |Interrupted + authenticated retained peerStop |CancelRequested,6619136B received, full33554432B+1slot debt, no target or receipt |
|32MiB target remains default |Interrupted, no peerStop |Transferring,4194304B recorded, full33554432B+1slot debt, no target or receipt |

The fixture pauses the actual target PID/image/create-time generation before settlement, requests cancellation, then resumes it before waiting for peer stop. SIGSTOP/SIGCONT are fixture controls, not product remote-stop evidence. Real process images, complete stoppedSQLite snapshots, MCPtaskID/jobkeys, independently re-encoded JobSpec digest, sourcehistory and targetrows were reconciled. Source fileSHA remains unchanged. Sourcehistory contains no live peerStop field and DATA ACK delivery remainsUnknown.186 stock originals, including rejected rounds, were cross-replayed with10 counterfactual controls. Archive `23eb412532cdd35ff6e2eb13bcec6ddae61f506fe011b7150c90f6940fdd1b38`; audit `789bf2adf51a678611c985a344ebf6ada6580a86dea67bd21785b57f8cb12f3c`.

All three role processes in each successful scenario were terminated by the fixture after result capture (exit-15); no natural-exit claim. Cleanup verifies all exact PIDs gone. Private identity/token/config directories were excluded from export. These are same-host independent stock processes and real OAuthMCP, not two hosts, GUI, TLS, cleanup or formalrelease.

Additional retained failures: stock-v1 debug CLI did not reach relayhealth in10s, only relay started and was fixture-terminated; cause unassigned. The release round's original10s health gate passed, but stock-v2 correctly rejected ForeignControl because the new fixture sourceTaskDb shared target host DB's parent and its sourcefence was active. stock-v3 moved source tasks into a separate private root allowed only on source; inventory checks and all10/12/100s fixture limits unchanged. Controller stock replay initially hit30s, and a same-script diagnostic also timed out; AST-expanded control completed in8.85s then exposed Windows backslash path-key false rejection. Only audit path keys changed toas_posix. Final replay kept30s, all186 hashes remained unchanged, original timeout cause remains unassigned. No product tests were rerun for these auditor corrections.

Total original-artifact cross-replay:532Linux+46Windows+186stock = **764**, with20 distinct audit counterexamples (5Linux,5Windows,10stock). Exact241 Rust/Cargo bytes integrated; patches reverse to previous238 dirty baseline; fmt/diff pass. No user data cleanup or release operation occurred. Final joint ledger `artifacts/3dv0-main-development/cooperative-task80-v1/acceptance-v7.json` SHA-256: `68b2ac1e83647ec89b1f2544423a4b7beb43710ee9fd9a95d7c7099b47c0c452`.25 additional controller-tool diagnostic originals were sealed separately from the764 engineering/stock originals.

The later [fresh two-host cancellation increment](fleet-twohost-cooperative-cancel.md) independently verifies the same ELF on3dv0→deltaWSL2 with SSH forwarding; its410-original/18-control ledger is separate from this original764-artifact batch. Remaining #80: nativeWindows cancellation direction, recovery/checkpoint combinations, approved target-local disposal and cleanup confirmation. Full current-source Windows regression remains a separate qualification. No commit/push/tag/production change.
