# Windows native freeze for the 205-file Rust/Cargo source

The current 205 Rust/Cargo inputs passed a new, complete native Windows run on
cap00. The accepted run finished on November 19, 2026 at 23:55:19 UTC. It is
separate from the historical 201-input Windows freeze and from the optimized
CLI/GUI transfer candidates.

No Rust code, protocol, assertion, lease, deadline, production service, registry,
clock or trust setting changed for this verification. The existing dirty work
tree at HEAD `235724a51546966000d5dac656929f36935472ca` was preserved. There was
no commit, push, tag creation or production deployment.

## Source and executable binding

All 205 Rust/Cargo byte hashes match the source in the preceding GUI-source
ledger `882d94c4ed9fc4d1fc9b4ac667b7451171e9d8b880cacbd1a12fc91fc7fb9f12`.
The build snapshot contains 373 files. Later reporting-document changes are
recorded separately and do not replace those build inputs.

- Build-input manifest SHA-256: `c10c395c2473f4faa325100f2ef571e2448b73d5bf193dbc8975f6bda779ec9b`.
- Build-input archive SHA-256: `d468cd9a6bac8df5e32447faecf1dcb0c6d0495aa790bf00d9ffbfb5d7ea7d8a`.
- Library test PE SHA-256: `a46b9f6b9c9ee34ed7fcff6aeb598fb5b1c24eb5f15c5babaf10f5593cf135f8`.
- All-feature debug CLI supplied to the tests, SHA-256: `57fb420b0f22350030f2f01ef046cdf58890aa194f183685fd0ee8966204b803`.
- No-default CLI SHA-256: `764ab5599a4f3db8a47678618a23c4aa211d7f950b4de8293899e834750b2b90`.
- Fleet test package SHA-256: `701dd3a957b469e25073094bf168804a8fbd267a916a4c9573dd4eb4d53d1b41`.
- Default package SHA-256: `ca5a917fd0a723d7d872e63572310d8a6398c3dc29d5960d92e736e358a49cd7`.

Four build groups explicitly selected `x86_64-pc-windows-msvc`: all-feature
all-target test images, the homologous all-feature CLI, the no-default test
gate and its homologous CLI. All original Cargo exits are 0. Original Cargo
JSON, metadata, profile/features and PE32+ AMD64 headers bind the 17 test images
to their source targets. Source hashes were checked before and after building.
The native OS is Windows 11 Pro, version 10.0.28000, on cap00.

## Accepted full-v2 native run

Every image was enumerated with `--list` and `--list --ignored` before execution.
Each image then ran unfiltered with `--test-threads=1`. The actual executed and
ignored member sets match enumeration, with original per-image stdout, stderr,
PID and raw exit code retained. The library kept its 2,700-second budget; other
images kept their established 900-second budgets. The library process elapsed
1,359.896 seconds, including process startup and capture overhead.

| Cargo source target | Passed | Failed | Ignored |
|---|---:|---:|---:|
| `src/lib.rs` | 1026 | 0 | 38 |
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
| **17-image aggregate** | **1089** | **0** | **40** |
| **Separate no-default feature gate** | **1** | **0** | **0** |

All 17 images exited 0, but empty images are not test-case evidence:
`src/main.rs` contains no tests and the feature-gate integration file is
excluded by its `not(fleet-core)` cfg in the all-feature build. The GUI binary's
single ignored input test is not manual GUI acceptance. Neither these images
nor repeated execution from rejected rounds inflate the 1,089 passed cases.

The independent default phase ran after the full matrix. It executed its exact
one enumerated member. Fleet and default CLIs each advertised the expected 25
unconfigured tools, without the four fleet task tools. Only the fleet CLI's
help exposed `fleet-inventory`.

## Native identity, fixtures and cleanup

All 17 accepted processes have actual primary-image path, SHA-256 and creation
FILETIME observations obtained from the same process HANDLE with
`QueryFullProcessImageName` and `GetProcessTimes`. Paths and hashes must match
the frozen image; wrong expected path and SHA were independently rejected on a
live owned stdio process, with the same creation generation preserved afterward.
These are primary-image observations, not a claim to enumerate every loaded DLL.

`FERROC_TEST_BINARY` selected the homologous CLI; `FERROC_TEST_FIXTURE_ROOT`
selected the archived public test CA. Other inherited `FERROC_*` variables were
cleared only in the runner process. The sole active compiled-manifest output
path was isolated through a prechecked temporary drive mapping and a physical
marker readback. The full-v2 run used its own `drive-v2` root and working
directory. Its mapping was revoked, ownership marker preserved, and no owned
stage process remained after either phase.

Both new debug CLIs contain nine resources: seven icon payloads, a
104-byte group icon and 504-byte version info. Icon bytes and group entries
match the archived source ICO. This does not qualify a new optimized GUI asset.

## Independent checks and preserved rejected rounds

Windows and Linux replay audits independently read the original Cargo mapping,
archived 373-file snapshot, 205-file source baseline, PE bytes, enumeration,
executed members, raw exits, primary-image observations, fixture selection,
working directories, deadlines and final process/drive cleanup. The 651
controller files were transferred in a package whose SHA-256 is
`1f4e8d56ad08f75115918560d6c8fda9b785a15164a1bd6d3e0021c52166f673`;
every package member was read back and checked before Linux replay.

The final posterior-v3 suite passed one positive and 32 causal counterfactual
negative controls. These are auditor controls, not additional native test
cases or 32 live transfer faults. They include false native platforms, changed
Cargo executable/profile mappings, hidden filters, empty or zero-case logs,
missing/duplicate members, incorrect ignored sets/counts, image identity,
residual processes, retained drive mappings, default capability exposure,
quality/oracle feed changes and erasure of rejected evidence.

Rejected evidence remains separate and unchanged:

- The first preparer wrongly allowed only the cfg-excluded feature gate to be
  empty; source inspection established that `src/main.rs` also has no tests.
  Original enumeration remained valid and empty images were never counted as
  passed cases.
- A runner-generation anchor was ambiguous and failed before writing or
  starting tests. An early auditor draft failed AST validation because a
  JavaScript replacement expanded a literal dollar-apostrophe sequence.
- The original full-v1 run was rejected after 11 terminal records when the
  managed `MainModule` identity guard refused `native_relay` startup. Its
  contemporaneous module path was not saved, so its unique cause remains
  unproven. Original stage hashes were unchanged. Forty later enumeration-only
  controls found no incorrect native primary image and did not reproduce the
  managed mismatch; they are not proof of that historical cause. Full-v2 reran
  all 17 images from scratch with the same PE bytes and strict same-HANDLE
  native identity checks. No first-round results were stitched into full-v2.
- Posterior-v2 exited 1: its purported host-build mutation changed the first
  dependency's `target.test`, not an actual executable's `profile.test` or
  Windows path. An unrelated metadata change was not a valid counterfactual.
  The diagnosis's first inline command also had a quoting SyntaxError. Both
  original errors are retained. V3 separately targets the actual library
  artifact's test profile and output path and reruns the entire suite; earlier
  partial negative controls are not added to its 32.

Same-source fmt, diff-check and strict all-feature/all-target clippy all exited
0. CI validators ran 13 cases. Current PUBLIC setup and resume exports each
executed one exact enumerated Rust test; the four Node/OpenSSL groups passed.
Setup verified three canonical messages/five signatures with auth suite 2
unchanged; resume verified three messages/two signatures. These checks remain
separate from the Windows count and from Runtime/network transfer evidence.

## Evidence and remaining boundaries

The evidence family is
`artifacts/3dv0-main-development/windows-current205-full-v1/`.
The final ledger and closed-file SHA manifest are in `final-v2/`. The first
sealer rejected a container-manifest counting error before creating an
acceptance ledger; its partial `final-v1/` and original failure log are retained. The previous
GUI-source ledger's 702 sealed files were independently re-read unchanged.
The existing 3dv0 agent PID 7948 retained image
`c7f0acba6608af571e827be2b1c925d845d88cbef15ba50770c11be2a55443f9`
when observed; the original process-image receipt is authoritative for the
full hash. No production process was replaced.

This closes the current 205-source Windows automated native freeze. It does
not run tag CI or sign/publish archives, qualify every optimized PE by
inheritance, add manual tray input or GUI-local HTTP MCP recovery initiation,
or implement dynamic bilateral approval, automatic reconnect, remote ACK
reconciliation, QUIC/NAT or additional scale/failure matrices. The historical
[201-source freeze](windows-current-full.md) and the separate
[GUI source](fleet-gui-source-recovery.md) /
[GUI target](fleet-gui-target-recovery.md) transfer reports retain their own
source, executable and scope boundaries.
