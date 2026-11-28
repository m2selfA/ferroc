# Simple operator request and complete handoff (#78)

Implemented in the current uncommitted 3dv0 workspace based on HEAD `235724a`. This increment modifies five existing Rust files, keeping the total Rust/Cargo input count at226. It is a directed functional increment, not another full release freeze.

`ferroc fleet-operator-draft --request /absolute/request.json` accepts fleet/device IDs, source/destination paths, declared size and 64-hex SHA, idempotency key, timeout and explicit clock uncertainty. Replacement additionally requires overwrite plus pre-image SHA. The existing `issuance::propose` generates the round/job/session/authorization/epoch identifiers; no new canonical encoding, wire frame or approval authority is added.

Output contains matching `sourceCard`, `targetCard`, `relayConfig`, and `sendFile` (`tools/call` params). The old `--description` preserves its supplied exact grant and deadline, with the same additional handoff fields. Both CLI modes are mutually exclusive and require one local absolute input. The generator performs no network operation, source/target payload read, identity creation, task registration, signature or approval; the output declares `authority:false` and `sourceContentVerified:false`. Actual local approval, authenticated dual-role presentation, file admission and receipt checks are unchanged.

A request generates one new unsigned proposal. Re-running is not an idempotent transfer retry: share one bundle rather than generating one at each endpoint. The deadline begins at generation time and includes review/setup time. The explicitly selected clock uncertainty bounds the beginning of the issue interval; it does not extend the job deadline or provide synchronization. Full workflow and input example: [operator approval design](../design/fleet-gui-operator-approval.md).

## Verification

| Group | Passed / failed / ignored |
|---|---:|
| Operator parser and handoff | 7 / 0 / 0 |
| Local round admission and real transfer | 16 / 0 / 0 |
| GUI controller approval boundary | 3 / 0 / 0 |
| Actual fleet CLI integration | 10 / 0 / 0 |
| Independent default feature gate | 1 / 0 / 0 |
| Unique total | 37 / 0 / 0 |

The existing real Relay/WS fixture now reads generated request cards and generated MCP arguments. It separately admits each local role and installs the same candidate through the native relay approval handle. Target-only admission still cannot create a source task. Both3B and131073B complete with source authenticated receipt equal to target local and reopened SQL receipt, target bytes/SHA matching, zero live debt, and target Host released before the next operation. This fixture is one process with real sockets, not actual GUI button input or two-host acceptance. The generated relay file also passes the existing strict `ApprovedDataRoutes::load` parser.

Input negative cases cover version, fleet/device mismatch, relative path, malformed SHA, budget/clock bounds, permission fields, internal identifier injection, missing/forbidden replacement pre-image and invalid idempotency key. Actual CLI tests reject absent/mixed input flags and unknown authority fields; generation with `--no-transfers` leaves payload paths untouched. Existing cached-review and activation/trust/shutdown tests remain in the executed groups.

Strict all-feature/all-target Clippy, default and fleet-only all-target check, formatting, diff check, and explicit `x86_64-pc-windows-msvc` all-feature/all-target compilation each exited0. The Windows result is compile-only; this increment has no new Windows native full or directed execution claim.

The initial10 CLI cases passed but used Cargo's mutable `target/debug/ferroc` path, later replaced by the default build. The original log remains; the same10 cases were rerun once with explicit `FERROC_TEST_BINARY` pointing to a separately preserved fleet binary. These are10 unique cases, not20. Final fleet CLI SHA `85e80c1fb4ac43fb1e8c71e39e05b4b20f5097dc19a30abb9489bc1a13fb1c51`; library test image SHA `d9e03e463f30fdf8fbc7d4aa546e756611cce472f02f226107ce1c0faea8b45b`.

Evidence: `artifacts/3dv0-main-development/operator-request78-v1/acceptance.json`, SHA `174e846d76eb3883dfbe9fde3aaa889b766da9820803ce9ca03d58d4da1b6e6b`. The verifier checked exact input delta, all unique test members/counts, both completion pairs and deterministic payload SHA, and48 evidence files including preserved images. Original logs and the first CLI observation remain. Six pre-edit source/document originals are pinned under controller temp item `temp-7624d3c4-0669-4239-8de5-5417773f9fae`; backup creation of that already-managed tree was rejected and is not represented as a successful backup.

## Independent process follow-up and native-window blocker

The same226 product inputs were reused in `operator-request-process78-v1`. The isolated227-input test candidate changes only the existing test mount and adds the prior dual-process fixture, adapted to use `draft_request` and its generated `sendFile` arguments. No canonical product or test source was changed by this follow-up.

Linux and native Windows each passed **one parent test with two independent GuiService child processes**. Each child loaded its own identity/Runtime/setup, reviewed and confirmed the generated role card through the native controller API. Target-only approval produced a real HTTP MCP source rejection with no task. After independent source confirmation and the separate native relay approval,131073B transferred. Source MCP, both completion events, actual target SQL and payload bytes/SHA matched, live byte/slot debt was zero, and both children exited naturally0. Linux used schema11; Windows used schema9. These are two same-host process scenarios, not two hosts and not WindUI input. The parent count is one per platform, not three by counting helpers again.

The independent audit re-encoded the JobSpec digest from the original card, compared exact grant/card/route/request bindings, and rejected8 counterfactual controls on each platform. Windows19 exported originals were replayed on3dv0 with the same result; Linux also has19. The final78-file manifest reread without differences. Strict Linux Clippy passed; Windows test PE SHA `06fc2edb3e9b9be9e28ab79d204950670339a637d2a6954e3198d2a52293d72d` was read from the actual parent process. The first isolated compile omitted `tests/fixtures` and exited101 before any test; its original log remains, and exact fixture bytes were added for the new run directory.

Acceptance: `artifacts/3dv0-main-development/operator-request-process78-v1/acceptance.json`, SHA `86205738879bf98ae9dd4a04cb5e221f96e5aeff628207949b593a7e1ce3a154`.

A separate real-window attempt used same-product optimized Windows GUI `04c3bc3e...a677f74` and CLI `af5e1031...e7eef8c3`. Fresh isolated relay pairing, DPAPI identities, generated target card, actual GUI process/FILETIME/window and HTTP listener were observed. CUA could capture the window but rejected input with `session has ended`, `session is not available to this transport`, and screenshot-not-owned-by-session errors. An explicit implicit-session start→capture→input within one Fabric program also failed before dispatch. No approval input, dynamic TargetArmed, source process, DATA or receipt occurred.

The test GUI was force-stopped after its original image/creation-time check, then the controller's finally block terminated the owned relay. Both ports and processes were absent; target file was absent and hostDB remained0 bytes. The controller's `cleanup.json` originally used `natural:true` for 'already exited before finally'; `cleanup-correction.json` records the actual forced stop. It is not a native-exit/drain pass. Worker exit1 and all CUA errors remain separate from the successful process tests.18 exported controller files were SHA-verified on3dv0; identity/home/private paths were excluded as a whole tree. Evidence: `artifacts/3dv0-main-development/operator-target-ui78-v1/controller-readback-v2.json`. The readback's initial Windows-backslash/tar-slash field mismatch is retained as a tool correction.

## Bounded #78 closure and operating boundaries

The command reduces manual protocol fields and produces compatible handoff objects. Pairing, encrypted identities, pins/endpoints, local policy and bootstrap transfer provisioning still use existing setup. It does not distribute files or hot-reload a live relay. Both local approvals and the relay operator decision remain explicit.

The earlier CUA-driven attempts above remain rejected at the input-session boundary. The operator then performed actual TARGET review/confirmation in the real GUI; its generated request/card fed a131073B independent stock-source/GUI-target transfer, with full receipt/SQL/SHA/native-object parity and zero debt. Seven idle manual lifecycle actions and normal GUI exits also passed; #24 is closed for that scope. See [the human acceptance report](gui-manual-acceptance-20261128.md). The subsequent [two-host acceptance](fleet-operator-twohost78.md) independently verified Windows source/Linux target runtime approvals (131073B) and actual stock CLI local-file handoff (8MiB), with complete receipts/SQL/SHA/object identity and zero debt. The [operator procedure](../operator-single-file.md) closes explicit prerequisite preparation, exact bundle distribution and prompt start ordering. #78 is complete for that bounded explicit relay-only workflow. These separate runs do not claim two human desktop clicks in a single cross-host execution or unattended bootstrap/distribution; the earlier #24 source remains fixture-preapproved. No production service, firewall, global trust, tag, commit or push was changed.
