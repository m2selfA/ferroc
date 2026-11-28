# Linux GNU/glibc2.17 candidate after fleet-core-only cfg repair (#118)

## Result and source identity

The formal Linux feature combination exposed a real compile defect that earlier all-features/Windows-GUI checks had not exercised. It is repaired in **one Rust file**: `src/fleet/mod.rs` no longer adds a `gui` gate to `operator_approval`, whose existing GUI-independent consumer is already `fleet-core` gated. The parent fleet module remains default-off. The parser has no WindUI dependency; no Runtime trust check, permission, protocol, MCP tool, route, database schema or service is added or changed.

The current source still contains **211 Rust/Cargo inputs**, but the bytes are new: JSON-map SHA-256 `ae8fff5423e0ab0ef96dbb0330c5201d4e0e41da3a4ca168810ca489ded452d7`; archive SHA-256 `d73f4e54b434ff17d491ecd465c05280c97d1562ad4faed288828497ee5a1b3b`. Exactly `src/fleet/mod.rs` differs from #116/#117 source `7a3f...`. Those earlier Windows qualifications remain historical; they do not qualify these new bytes.

## Real red and minimal repair

The original `linux-release-current211-v1` build used `--features fleet-core` without `gui`, matching the formal Linux workflow. It exited **101**: E0432 identified the configured-out parser import, and E0599 was the downstream inferred-never-type `wait` error. The original source, Cargo JSON/rendered diagnostics and raw exit remain; no ELF, ABI or runtime pass was produced for that round. This was a product feature-cfg defect, not a glibc or Zig failure.

The corrected v2 executes the existing parser cases under fleet-core-only: **4 passed / 0 failed / 0 ignored**, with no zero-filter result counted as success. Linux and explicit-MSVC Windows checks each cover default, gui-only, fleet-only and combined profiles: **eight compile checks exit0**. Actual nonempty Windows target WindUI/ferroc metadata confirms the target, while empty bin/harness metadata is not counted as evidence. This is Windows compile-only evidence; current Windows native full remains #119.

## New-source Linux regression

The accepted `full-v2` run independently enumerates and executes all **17 Cargo images**: **1021 passed / 0 failed / 26 ignored / 0 filtered**. Main library is **959/0/25**, matching 984 original listed members. Four explicitly expected Linux-empty targets (`src/main.rs`, GUI bin, all-feature-disabled fleet feature gate, and Windows-only paths) contribute no passes. Actual executed/ignored members match original lists and all 17 image hashes remain identical before/after; actual test images are archived.

Doctests pass in two actual groups, **7+97**. A separately built no-default feature gate passes **1/0**, CI validator **13/13**, fmt/diff and strict clippy pass. These counts are fresh for `ae8f...`, even where their numbers happen to equal predecessor totals. The separate parser/default/CI checks are not added again to the all-feature 1021 total.

The first new-source full driver stopped before executing any full tests because its enumeration helper omitted `tests/windows_paths.rs` from the known Linux-empty list. The actual test is guarded by `#[cfg(windows)]`. That original enumeration exit1, full-runner exit1, partial enumeration and absence of a full-test log are retained. The corrected driver first proves the complete17-image/four-empty set, then starts a fresh full run in `full-v2`. No product assertion or test filter was relaxed.

## Optimized ELF, ABI and actual loaded runtime

Candidate ELF: **15230880 bytes**, SHA-256 `cd9007b533d69120bac72653a441105d862f4d06ebfe1e2f3c7530239b6c1474`. It is built with `--locked --release --features fleet-core --target x86_64-unknown-linux-gnu.2.17`; original Cargo profile/features/path and input-before/after hashes are retained. The unchanged repository ABI parser reads original readelf outputs: actual maximum GLIBC need is **2.17**, loader `/lib64/ld-linux-x86-64.so.2`, allowed shared libraries and no newer-loader RELR requirement.

The unchanged canonical Docker verifier actually rejects because the explicit local Docker daemon/socket is absent. Its nonzero original exit and `passed:false` report stay rejected. No wrapper's collector exit0 changes that fact.

The permitted local alternative uses the already cached exact image:

`quay.io/pypa/manylinux2014_x86_64@sha256:62eeff30ef134a85ec0f97109e008a319b0315ca5e8a6d754ee771556c02622a`

Existing rootless Podman runs with pull disabled, network none, a read-only candidate directory and configured512MiB/128pid limits, all checked in actual container inspection. Before feeding MCP input, the actual container PID1 executable is observed as `/verify/ferroc`; `/proc/1/exe` hashes to the exact candidate, and its actual mappings include libc2.17. This is stronger than inferring the loaded runtime from a filename or getconf alone.

That same original process then handles initialize, list25, write and read: reply IDs **1,2,3,4**, exact sentinel roundtrip, original exit0, no automatically mounted four fleet transfer tools. Its exact nonce-labelled container/image identity existed before cleanup, and an original successful query confirms that exact container ID is gone. ELF before/after hashes agree. This qualifies glibc2.17 userspace on the current host kernel; it is not DockerCI, a legacy kernel, fleet DATA/recovery or production qualification. Configured limits are not a separate stress/hard-real-time guarantee.

## Toolchain and package boundaries

Local cargo-zigbuild **0.23.4** / Zig **0.16.0** differ from the workflow's pinned **0.24.1/0.14.1**. Versions and all original diagnostics are preserved. This local candidate is not called an exact pinned-toolchain CI replay or warning-free release. No tool or global configuration was installed or changed.

The preview archive includes ELF, LICENSE, NOTICE, SECURITY.md, BUILD-INFO, source manifest, explicitly labelled Podman `linux-compat.json` and SHA256SUMS: eight files. Archive SHA-256 `cb33d7246c67e686d7a53949f4afe160e774dd3c81cdf347a56b4bfa1e973bb9`. Metadata says uncommitted source, no tag build, no signing, no current Windows-native qualification and no production deployment. Three native-host version/help/tools probes separately pass; they are startup checks, not additional full-suite tests. The unconfigured host tool directory is also exactly25 with no auto fleet4.

## Independent audit and remaining work

An independent original-data audit reparses the product red, exact one-file change, eight compile configurations, ELF needs, actual PID1/libc mapping, MCP bytes, created-container identity/cleanup, all17 original native members/exits and binary archive. **1 positive + 26 counterfactual checks** pass. A separate candidate-archive audit has **1 positive + 7 scope-tampering refusals**. These are auditor controls, not33 additional product tests.

Evidence roots: rejected `artifacts/3dv0-main-development/linux-release-current211-v1/` and current `linux-release-current211-v2/`, including source archive, `full-v2/`, real test-image archive, original readelf/Docker/Podman/module/RPC records, package and independent audits. Final ledgers separately bind originals after all captured logs close; predecessor #116/#117 seals stay unchanged.

Subsequent #119 independently qualifies these same ae8f source bytes on Windows: new complete native aggregate1123/0/40 (library1059/0/38),plus separately controlled optimized startup of5exactcommands and original-handle/native-resource evidence. Its ordinary fast-start observation rejection remains;do not infer ordinary startup timing or a full optimized suite. See `windows-cfg-fixed-full.md`. The immutable Linux candidate BUILD-INFO field about Windows qualification describes packaging-time status,not a later perpetual assertion. #79 remote ACK reconciliation, bilateral approval automation, automatic reconnect, manual GUI, formal tag/signing and production remain open. Existing services were not stopped or replaced; no commit, push or tag was performed.
