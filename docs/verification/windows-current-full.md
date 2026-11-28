# Current-source Windows full native freeze

This is the historical **201-input** freeze. The later current **205-input**
Windows full run has its own [source and PE evidence](windows-current205-full.md);
its results do not overwrite or inherit this archive.

This report qualifies its exact archived source manifest and PE bytes. The later
`local-recovery-draft-v1` development delta changes Rust bytes despite retaining
the201-file count; that candidate needs its own gates and does not inherit this
report's full native qualification.

Verified on November 19, 2026, for the same 201 Rust/Cargo input files as the
qualified `mcp-recovery-entry-v1` Linux source. This is native Windows test
execution on cap00, not a cross-compilation-only result or an inheritance of
the historical v7 run. It changes no product code, protocol, test assertion,
lease, deadline or production deployment.

## Source and executable identity

The work tree remains at HEAD
`235724a51546966000d5dac656929f36935472ca` with its previously uncommitted
changes preserved. All 201 Rust/Cargo byte hashes match the prior source
ledger `db416ecd406adab91cee841775a6751c02b8b77e2ca35fe7a9eac51baf2d887f`.
The build captured 358 input files; later documentation corrections are a
separate reporting state, not replacement build inputs.

Four build commands explicitly selected `x86_64-pc-windows-msvc`: all-feature
17-target tests, a homologous all-feature debug CLI, a no-default-features
test gate and a homologous default CLI. All exited 0. Both rendered stderr and
Cargo compiler-message records were checked for warning/error diagnostics.
Cargo JSON maps each test image to one exact source target. The PE32+ x86-64
headers, file sizes and SHA-256 values are checked, including after transfer.

- Library test PE: `e3e846bf01747bb69dc3f1ddc3f470f5c67deaf69c0c93d9d4a28094b74cbeba`.
- Fleet-enabled debug CLI: `54fb0799127eb99d52accdf948282aef784d9e0682423cb6cf55e10882fb40b6`.
- Default CLI: `e71e16c4671b367c4f0495c36a1ec760548ebfced19fb7a637fa9800972b1692`.
- Default gate PE: `1dc92244d383da83087004897e6f7a535d0b8a2d3174e48cbd9dfcb6c1df1e8c`.

The running library process's actual `MainModule.FileName` was independently
read at PID 550768 and hashed to the library PE above. This is a live main-module
observation for that process, not a claim that every short process was sampled
through the same API.

## Actual unfiltered native matrix

Every image was enumerated with `--list` and `--list --ignored` before the run.
Execution used one thread and no test-name filter. The library retained its
45-minute budget and finished in 1,295.972 seconds; other targets retained a
15-minute budget. Original stdout/stderr bytes, native exit codes, process IDs,
image hashes and each target's complete executed-name set are saved separately.

| Surface | Passed | Failed | Ignored | Evidence boundary |
|---|---:|---:|---:|---|
| Current Windows library | 998 | 0 | 38 | All 1,036 enumerated cases accounted for; 0 filtered |
| Other 16 Windows test targets | 63 | 0 | 2 | Exact Cargo source map and image-specific enumeration |
| All 17 Windows targets | 1,061 | 0 | 40 | Target execution totals; not a count of assertion macros |
| Separate default feature gate | 1 | 0 | 0 | Uses the actual default CLI, not the fleet-enabled CLI |
| Same-source Linux library, separate archive | 898 | 0 | 25 | Prior exact 201-source native Linux run |

Intentional zero-case/ignored-only binaries remain visible in the 17-target
map and must match their own image enumeration. They are not misrepresented as
nonzero functional tests. The full library includes the 99 MB compatibility
crypto roundtrip and current MCP/session-drain/source-journal recovery cases.
The earlier 46 directed Windows cases are within this complete library result;
they are not added again.

Both actual Windows CLI variants expose exactly 25 unique default tools and
omit the exact four fleet tool names when no setup is configured. The
fleet-enabled CLI advertises `fleet-inventory`; the no-default CLI does not.
The actual runtime CA fixture and `FERROC_TEST_BINARY` / `FERROC_TEST_FIXTURE_ROOT`
are bound to this build, avoiding compile-host absolute paths.

## Isolation and cleanup

Some existing test evidence uses the compile-time Linux manifest root. A
preflight experimentally verified that a temporary `W:` drive alias backed by
the self-owned cap00 directory keeps that output inside this run. This is native
NTFS with a temporary drive alias, not an emulated filesystem or a product
path-policy change. Test code and assertions were not rewritten.

The runner removed its own drive alias in `finally`. A separate post-run OS
readback confirms no current-run test/CLI image remains, `W:` is absent, and the
physical volume is NTFS. The same readback records Windows version
`10.0.28000`, build `28000`, 64-bit. Existing agents/services were not replaced.

## Independent evidence audit

The returned original proof ZIP is 161,739 bytes, SHA-256
`e04797a59137e179fb3de4921f77e72eb9a7b3e8c61bc1da7f8ca225ad437380`.
The independent final auditor verifies original Cargo records and build-package
hashes, all 201 source hashes, actual PE bytes, source/target uniqueness,
pre-execution and executed test-name sets, every raw exit/stream hash, live
library module identity, source-ledger binding, per-target versus aggregate
records, default CLI identity, capability controls and cleanup.

Its isolated posterior passes one positive and 15 negative controls, without
rerunning any native test or altering original input bytes. Corruptions include
empty/zero/filtered/missing test results, duplicated or missing targets, wrong
image/source/module identity, nonzero native exit, retained drive, wrong default
CLI, unconfigured fleet exposure and false ignored/filter metadata. No weak
count threshold, skipped result or host-only check is accepted as a full run.

Evidence is gitignored under
`artifacts/3dv0-main-development/windows-current-full-v1/`: original build JSON,
PE packages, `cap00-native-proof-v1.zip`, `audit-v3.json`,
`posterior-v1/acceptance.json` and the independent post-run readback.

## Historical aggregate correction

The historical v7 ledger's published `2021/0/75` aggregate is withdrawn. Its
formula added the before-timeout `1039/0/38` metric to the complete
`982/0/37` library run; the other 16 terminal target logs actually total only
`63/0/2`. Recounting the 17 terminal original logs gives `1045/0/39`, plus a
separate default gate of one case. Intermediate progress from a nonterminal
library run cannot be added as an independent completed target.

The original historical ledgers and logs keep their byte hashes. The independent
correction is `historical-v7-aggregate-erratum.json`, SHA-256
`7e2ef7523f9bc7f9a7085ccc0669b4fddce170f87a03412fc90a91649ed35cd3`.
This correction does not grant that older source or this source any new stock,
GUI, release or production capability.

## Remaining boundaries

This closes the current-source automated Windows 17-target native runtime gate
and pairs it with the separate same-source Linux evidence. It does not execute
the opt-in ignored tests, qualify current Windows stock MCP recovery, human
tray/GUI interaction, two-host/TLS recovery, power-loss durability, automatic
reapproval/reconnect, remote historical ACK reconciliation, signed/tag-produced
release artifacts or production deployment. The separate GNU2.17 candidate's
retained Zig linker warning and Docker-versus-Podman boundary remain unchanged.
