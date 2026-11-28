# Windows full native freeze for the local route-approval source (#110)

The exact 205 Rust/Cargo inputs used by #109 passed a new full native Windows
matrix on cap00 on November 20, 2026. All 17 test images exited 0, with
**1,095 passed / 0 failed / 40 ignored**. The library result is
**1,032/0/38**, and the independent no-default feature gate is **1/0/0**.
These are newly executed results for the source manifest below, separate from
#108 and from #109's earlier 15-case Windows directed run.

No Rust code, test assertion, protocol, lease/deadline, registry, clock, trust
setting or production service changed during this verification. HEAD remains
`235724a51546966000d5dac656929f36935472ca` with the existing dirty work preserved.
No commit, push or tag was made.

## Source and executable provenance

The current source manifest SHA-256 is
`3b609afb2ecae86f5017f708575b8af456460e828e44c1decf93d9f719c9734d`.
It contains205 Rust/Cargo files and differs from #108 at exactly four files:
`src/fleet/route_control.rs`, `src/fleet/route_control_tests.rs`,
`src/fleet/setup_relay_tests.rs`, and `src/relay.rs`. The other201 files remain
identical to the prior #108 source. Source archives were read back and their
individual file hashes checked; gzip archive hash changes during preliminary
freeze-helper runs were not treated as source changes or a stable archive ID.
The accepted package binds the final source archive bytes and the complete
205-file map. Fifty-six non-Rust build inputs, including the public proxy CA,
source ICO and protocol fixtures, were independently archived and checked.

Source authority is the exact #109 source map in the original ledger
`7592c2d44568170ae928598447b8665cd6c133044d1c05cdcd30693b3d6b408e`.
The later path-provenance correction sealed as
`22c082940f71fc0dcfa8cadc74300f3a419899132bd695a17d9298452f7a603c` fixes
the attribution of eight reporting files, with identical source/test bytes.
All271 files in that corrected predecessor manifest were re-read unchanged.
Neither a file count nor the prior Windows result was used as qualification
for the new source.

Builds explicitly selected `x86_64-pc-windows-msvc`. Original Cargo JSON maps
17 test-profile executables to current Cargo metadata, source paths, features
and PE32+ AMD64 headers. The feature gate and both CLIs have separate mappings.
The full matrix uses the homologous all-feature debug CLI; the no-default
feature gate uses a separately built no-default CLI. Their actual native
`--help` and `tools` results were checked before the full run.

| Artifact | SHA-256 |
|---|---|
| Library test PE | `85c788e4d2c1af1ae571ac40da67149ed9469d4132fd698e87d52c4de1924053` |
| Fleet CLI, isolated build root | `585aa6eeb15c773288dad4d6b6f386191a80fe5d3311e07fd4491fef71ceeb96` |
| No-default CLI, isolated build root | `0781e941f2d2a7bf1069a24a7416edb98ef5653e940265de80dc137bfdc7c2c1` |
| Accepted fleet package | `51be23dac9050608a9e6b9354645739e4be2f43c30a74b8072286c88124d2f2e` |
| Accepted default package | `a820d4972a06ee4b889a849e19b655f7c2819cfa7fbf50f98f28b390cc556b06` |

## Actual native execution

Each image was enumerated using `--list` and `--list --ignored` before test
execution. Execution was serial, unfiltered, with `--test-threads=1`. The library
retained the established2700-second budget; every other target retained900
seconds. The library process elapsed1,322.443 seconds including observation
startup/stream drain overhead. The complete run lasted from
03:07:37.5216829 UTC to03:32:00.4574809 UTC.

| Target | Passed | Failed | Ignored |
|---|---:|---:|---:|
| `src/lib.rs` | 1032 | 0 | 38 |
| `src/bin/ferroc-gui.rs` | 0 | 0 | 1 |
| `src/main.rs` | 0 | 0 | 0 |
| `tests/agent_proxy.rs` | 7 | 0 | 0 |
| `tests/core.rs` | 18 | 0 | 0 |
| `tests/fleet_admin_cli.rs` | 8 | 0 | 0 |
| `tests/fleet_directory_cli.rs` | 6 | 0 | 0 |
| `tests/fleet_feature_gate.rs` | 0 | 0 | 0 |
| `tests/gui_service.rs` | 2 | 0 | 1 |
| `tests/http_mcp.rs` | 4 | 0 | 0 |
| `tests/icon_assets.rs` | 2 | 0 | 0 |
| `tests/native_relay.rs` | 2 | 0 | 0 |
| `tests/process_io.rs` | 2 | 0 | 0 |
| `tests/proxy_upgrade_lifetime.rs` | 1 | 0 | 0 |
| `tests/transfer_defaults.rs` | 2 | 0 | 0 |
| `tests/transports.rs` | 8 | 0 | 0 |
| `tests/windows_paths.rs` | 1 | 0 | 0 |
| **17-image aggregate** | **1095** | **0** | **40** |
| **Separate no-default gate** | **1** | **0** | **0** |

The actual executed/ignored member sets match each image's pre-execution list.
All summaries have zero filtered and measured cases. The two source-explained
empty harnesses do not add passed tests; the GUI binary's ignored test does
not qualify manual GUI input. #109's 15 directed cases and earlier failed
wrappers are not added to these totals. All six new #109 members, including
its real TCP/WS integration test, executed successfully in this full run.

All17 accepted processes have primary-image path, SHA and creation-FILETIME
readback from the same process HANDLE via `QueryFullProcessImageName` and
`GetProcessTimes`. The observation binds the actual main image, not every DLL.
`FERROC_TEST_BINARY` and the public fixture root select exact packaged inputs.
The compiled-manifest test output was isolated in a prechecked temporary drive
mapping with physical marker readback. The mapping was revoked and all owned
stage processes were absent after both full and default phases.

Both CLIs reported exactly25 unconfigured tools with no fleet task tools.
Only the fleet CLI exposed `fleet-inventory`. Each CLI contains nine Windows
resources: seven icon payloads byte-identical to the source ICO, a104-byte
group icon and504-byte version info. This is executable feature/resource
verification, not optimized GUI or manual tray acceptance.

## Independent audit and rejected attempts

The original-evidence auditor recomputes source205/auxiliary56 bytes, Cargo
metadata and original test-profile mappings, both isolated CLI variants,
archived PE bytes, pre-execution enumeration, every executed/ignored member,
raw process exits, native image identity, cwd/budgets, independent default gate
and final process/drive cleanup. Its positive case and all26 causal
counterfactual negative cases passed; the source packages stayed unchanged.
These are auditor controls, not extra native cases or live transfer faults.

The controller transferred444 closed files in an archive with SHA-256
`242e3d9529421b0f2d567fdfeec1105be474a776c6f44edc44cc37c860418a5a`.
Every ZIP member was hashed after transfer and the independent auditor was
replayed on3dv0 against the original bytes. Both runs derived the same
1,095/0/40 total and separate default1.

Retained rejected records:

- The first build runner exited98 before Cargo because the source-freeze step
  had already created its output directory. Its launcher and exit are retained;
  the corrected runner then completed all four Cargo groups with original0
  exits and successful `build-finished` records.
- Initial packagers required a nonexistent check receipt, then guessed the
  wrong check path. The earlier explanation that the receipt merely lived in
  a parent directory was premature. A separate explicit Windows-target check
  was subsequently executed and recorded in `check-v1`; the missing-receipt
  failures were not reclassified as successful checks.
- A real packaging defect was found before any native full run: sequential
  all-feature and default CLI builds shared the same output pathname, so the
  first manifest hashed the final default PE while retaining earlier fleet
  feature metadata. That manifest remains rejected. Accepted CLIs were rebuilt
  in two isolated target roots; their distinct actual bytes, Cargo profiles and
  native feature behavior were checked before tests. None of the full-native
  results use the overwritten package.
- The original rejected #109 test/verification-tool attempts and its earlier
  reporting-path mistake remain in the predecessor archives. The corrected271
  predecessor paths were explicitly checked; their test/source facts were not
  manufactured from the new run.

## Scope and evidence

Evidence root:
`artifacts/3dv0-main-development/windows-current109-full-v1/`.
The final ledger and closed-file SHA manifest are under `final-v1/`.
Build-input hashes, current reporting-document hashes and native-image hashes
are separate evidence layers. The original3dv0 agent PID7948 retained SHA
`c7f0acba6608af571e827be2b1c925d845d88cbef15ba50770c11be2a55443f9`.
No production process or configuration was replaced.

This closes automated Windows native verification of this exact source. The
[local route-admission report](fleet-local-route-approval.md) still qualifies a
local routing API, not dynamic bilateral file authorization. #78 still needs
source/target expected-grant approval and bounded orchestration on the existing
setup route. Dynamic grant approval, automatic reconnect, remote ACK
reconciliation, manual GUI acceptance, GUI-local HTTP MCP recovery initiation,
QUIC/NAT, further scale/failure cases and actual signed tag delivery are not
implemented or qualified by these test counts. Optimized release binaries and
historical [#108](windows-current205-full.md) keep their own byte identities.
