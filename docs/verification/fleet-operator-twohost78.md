# Two-host operator approval and stock handoff (#78)

#78's bounded relay-only single-file workflow is complete across separately qualified surfaces: human target-window/lifecycle acceptance (#24), independent native role approval on two hosts (this report), and stock CLI local-config handoff on those hosts (this report). This is not a claim of one end-to-end experiment with two human desktop operators, automatic provisioning/distribution or production release qualification.

## Exact inputs and topology

Canonical workspace: `3dv0:/mnt/data/space/ferroc/repos/ferroc`, dirty base HEAD235724a. All226 Rust/Cargo product inputs match the preceding operator-request/GUI acceptance and remain unchanged. A separate227-input test candidate changes only the test mount in `local_round_tests.rs` and adds the already-used `operator_process_tests.rs` helper. The helper now optionally loads actual locally paired credentials and has a40..180s bounded external-observation setting; original default40s, setup30s, review60s, transfer/grant/route limits and assertions are unchanged. No canonical Rust source was edited.

CAP00 native Windows source reaches the3dv0 native Linux relay/target over one temporary OpenSSH `-L` forwarding58789→58789. Both endpoint URL slots use the identical loopback origin. This is two hosts with SSH transport, not public HTTPS/TLS validation. Production agent PID7948's start ticks and image hash are unchanged; test PIDs and58789 listeners are absent after cleanup.

- Native Windows helper PE SHA `8ed9a327df530dea577740f3d845e6ef831624af36023320cf291d686fe376a1`.
- Native Linux helper ELF SHA `306df58942eeb74c63004e2015631c5a6dfbc1c7cb1dd129e6c504a92cd27073`.
- Windows optimized stock CLI SHA `af5e1031f105ac415612b2226b043595759a36bd400ff29f8fac9ec6e7eef8c3`.
- Linux optimized stock CLI/relay SHA `7a73df18844b990edb1c701e6868758d8d2c45d97024efbcdd983e1531f47b41`.

Cargo reports and process HANDLE/procfs image records bind actual executables. The explicit Windows target build, Linux build, strict clippy and formatting exited0. Stock CLI input manifests independently match the same226 product inputs. A full product regression was not repeated for test-harness adaptation.

## Case A: independent runtime approvals, 131073 bytes

The one generated bundle was handed to each machine. Each separate `GuiService` process read its own card, local encrypted identity, peer pin/endpoint and scope. A test supervisor drove the native `GuiControl.review_fleet_job`/`confirm_fleet_job` queue; it did not bypass Runtime approval or claim human desktop input.

Linux target first reached TargetArmed. Windows then issued the generated request over its real local authenticated HTTP MCP: it was refused with `request does not match exactly one locally approved source round`, with no task registered. Windows independently confirmed SourceSelectable; both activation records name the same round and grant digest. Only then did the source call the generated `send_file` parameters.

Source MCP, source authenticated event, target local event and actual SQLite receipt match field-for-field. Independent canonical JobSpec re-encoding matches all event/SQL digests. Target schema11 is Completed, live stage absent, inventory0 bytes/0 slots; actual bytes/SHA and Linux dev/inode match SQL target observation and settlement origin. Parent0700, file0600, one link.

Receipt `736289ad-ab33-411d-875f-e5ea9489bc0c`;131073 bytes; SHA `dd84db969f4ff2abb79c8c2fbc06e8d8e02c46d6481c958e057f7ad7a24c58a7`; job digest `67f62f9c986adb08767f3779827d7b9153fb7427aa19f38485411b8025c443f0`. Actual source PID92296 and target PID617764 each exited0 after native GuiControl.quit; no forced worker stop.

## Case B: stock local-config approval, 8 MiB

A separate fresh bundle was generated once. Each operator-owned setup file explicitly selected its local card's exact `round` while retaining its own store/device/peer/clock/transfer configuration. Source auto-transfer was explicitly selected (`mcp:false`); target anonymous stage was explicitly selected on Linux. Both used normal `ferroc agent --fleet-setup` entry points and original release-profile CLI images. This is local file/config approval, not runtime GUI confirmation.

Source and target completion receipts match actual target SQL and bytes. Target schema11 Completed/no live stage, zero byte/slot debt, actual object identity and0700/0600 modes all match. Receipt `85eca2c1-6468-495d-9328-3a97c3ce6b00`;8388608 bytes; SHA `bdf23837181f5808331800c1ae2b4f7d7a839536b10d58491471c50dde23833a`; job digest `4aa22b4a7e6ae49ecae51758cb6d1aa0d109017b1287a6ab717040b73a61c971`.

Both stock agents and relay were deliberately stopped after the complete events to release their fences. Windows supervisor exit1 and Linux SIGTERM are cleanup outcomes, not natural-shutdown passes. Their actual Completed/receipt/zero-debt state was read after stop. All owned forwarding/listeners/processes were removed.

## Rejected iterations and operational consequence

- First test-only compile failed on incorrect Result.transpose use; no test ran. Corrected explicit VarError handling compiled in build-v2; original exit101/log retained.
- Live1 reached both role approvals but tool-paced handoff took longer than the target setup30s tenure. Source ended failed/workerFailed; target rejected setup round not receiving; no DATA completion. Internal timeout had no timestamped diagnostic, so the recorded attribution is limited to the retired-round/coordination evidence, not a measured inner scheduler cause. The later success does not turn this round into a pass.
- Live2 source supervisor still pointed at round1 while its output folder was source2. It read the expired first card and exited101 before session setup. Actual source creation time was in the second card's valid interval; this was a fixture root-binding defect. Live3 validates exact root, card SHA and current approval interval before spawn.
- Non-reuse bind preflight returned EADDRINUSE after owned relay exit. Subsequent no-LISTEN inspection and SO_REUSEADDR bind passed. No foreign process was stopped; the initial precheck rejection is retained.
- TypeScript string-method, rg regex and Python/PowerShell inline-quote observation errors are retained in `controller/tool-failures.json`. These are not product failures or extra test cases.

Operationally, finish pairing/pins/paths/provisioning before generating a time-limited bundle. Review source first, arm target last, then initiate immediately. TargetArmed is not an indefinite reservation. No product deadline was increased. See [the operator handoff procedure](../operator-single-file.md).

## Audit and scope

Evidence: `artifacts/3dv0-main-development/operator-twohost78-v1/`. The controller independently re-read123 Linux originals, then3dv0 re-read90 controller originals and replayed the identical audit. Eighteen counterfactual controls were rejected: ten for dynamic approval and eight for stock handoff, including false draft authority, route drift, wrong MCP selector, receipt/digest substitutions, unsettled SQL, debt, false source approval/no-task and mislabelled exits. These are evidence-audit checks, not additional product tests. Private role roots, DPAPI stores, paired credentials and supplied wrapping keys were excluded from exports.

Case A and B are distinct executions; neither replaces the human #24 record. #78 closes the bounded explicit operator workflow; automatic provisioning, unattended bilateral consent, two-desktop human cross-host operation, directory apply, public HistorySession TLS, automatic DATA recovery and new-source full release qualification remain outside it. No commit, push, tag, permanent service, firewall or production configuration changed.
