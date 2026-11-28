# Tag-only build and preview publication

## Published preview

[v0.1.0-preview.8](https://github.com/m2selfA/ferroc/releases/tag/v0.1.0-preview.8), source `9bf654ccc85f4ea7b3c7b761e089fb72c2d60c2a`, is a public unsigned prerelease. Actual Rust1.98 tagCI46185293245 passed both platforms and publication: Windows17 targets1290/0/44, Linux17 targets1189/0/30, independent default1 each, docs7+103 and7+99. Downloaded assets match SHA256SUMS and GitHub digests; the actual Linux Docker/glibc2.17 gate and five downloaded Windows HANDLE startup probes passed. [Published release evidence](verification/release-preview8-published.md) records exact package hashes and boundaries. This closes authorized preview delivery, not production deployment or signing.

## Contract

`.github/workflows/ci.yml` runs **only on pushed tags** (`**`, including names with slashes). Branch pushes, pull requests, schedules and manual dispatch do not start it. Deleted tags do not build. Publishing this source repository or pushing `main` does not create a release or a version tag.

| Asset | Contents |
|---|---|
| `ferroc-windows-x86_64.zip` | MSVC CLI `ferroc.exe` and WindUI GUI `ferroc-gui.exe`, both built with `gui,fleet-core`; licenses, Windows resource receipts and `BUILD-INFO.json` |
| `ferroc-linux-x86_64-glibc2.17.tar.gz` | GNU/glibc CLI `ferroc` built with `fleet-core`, compatibility receipt, licenses and `BUILD-INFO.json`; no Linux GUI |
| `SHA256SUMS` | SHA-256 of the two archives |

Both packages include LICENSE, NOTICE and SECURITY.md. The Linux package also
includes `docs/licenses/windui-LICENSE-MIT` so the shipped NOTICE reference
resolves, matching the existing Windows layout. This two-command packaging
fix was verified with the actual isolated run block; it did not execute tag CI.
See [Linux package license verification](verification/linux-ci-license-packaging.md).

Release binaries contain the fleet-core command and library surface, but fleet remains runtime opt-in: no setup route, DATA route, MCP task table or transfer starts without explicit local configuration. The CI matrix separately checks a default build with no fleet subcommands and a Windows GUI-only build.

There is no macOS, ARM or musl artifact. All automatically created GitHub releases are **prereleases**, not full BRC equivalence or independent security certification. GUI mouse/tray/copy-path acceptance is separate from CI. Runtime does not need Node/Python/Docker; Python and Docker are build/verification tools only.

Both platform jobs must succeed before the publication job runs. Assets first upload to a draft prerelease, which is published only after upload succeeds. Existing releases/assets are not silently overwritten; an incomplete draft requires operator inspection before retrying. Job tokens are read-only except the final publisher's `contents: write`; checkout credentials are not persisted. Actions are pinned to commit SHA.

## CI time budgets

The Windows job has a90-minute total budget for setup, native verification, additional release-feature builds, packaging and upload. The shared verifier independently retains its2700-second limit per test image and1200-second limit per build phase; the larger job allowance does not change either limit. Linux retains45minutes and publication10minutes.

Preview.6 passed both platforms' native verification, but its original45-minute Windows job expired after verification during the additional release-feature build. It did not publish a complete release. See [original timing and budget correction](verification/tag-preview7-job-budget.md). A successor tag must still pass every unchanged test, resource, feature, ABI and packaging gate.

## Linux glibc gate

- Build host: Ubuntu 24.04; pinned Rust 1.98.0, cargo-zigbuild 0.24.1 and Zig 0.14.1.
- Explicit target: `x86_64-unknown-linux-gnu.2.17`, generic x86-64 CPU. A new Ubuntu runner alone **does not** produce an old-glibc-compatible executable.
- `scripts/verify-linux-compat.py` checks the actual ELF64 x86_64 file, version **requirements** (not definitions), `GLIBC_* <= 2.17`, supported dynamic libraries, interpreter and absence of DT_RELR. Missing/unrecognized/private ABI labels fail closed.
- Then the same binary is mounted read-only in the immutable manylinux2014 x86_64 image. `getconf` must report glibc 2.17. Network is disabled; actual stdio initialize, exact 25 unique tools, write and exact readback must all succeed. Failure cannot leave a previous passing receipt.
- Runtime image: `quay.io/pypa/manylinux2014_x86_64@sha256:62eeff30ef134a85ec0f97109e008a319b0315ca5e8a6d754ee771556c02622a` (Quay tag `2026.11.07-1` when inspected).
- Node-based Actions run on the modern host, **not inside** the old-glibc container. This is native GNU/glibc userspace validation on the CI host kernel, not proof of an old distribution kernel, all optional features or production load.

Sources: [cargo-zigbuild target/caveats](https://github.com/rust-cross/cargo-zigbuild#specify-glibc-version), [Rust GNU platform baseline](https://doc.rust-lang.org/rustc/platform-support.html), [manylinux project](https://github.com/pypa/manylinux), [Quay tag metadata](https://quay.io/api/v1/repository/pypa/manylinux2014_x86_64/tag/?limit=3&onlyActiveTags=true).

## Cross-build Windows resource gate

A Windows candidate cross-built from Linux must run the resource build step for the requested target. `Cargo.toml` therefore keeps `winresource` in ordinary `[build-dependencies]`, while `build.rs` gates resource generation on `CARGO_CFG_TARGET_OS == windows`; a host-only `cfg(windows)` is insufficient for `cargo xwin`.

Linux-host Windows checks must name the target explicitly:
`cargo xwin check --target x86_64-pc-windows-msvc --locked --all-features --all-targets`.
Require the Windows target output directory and Windows/WindUI dependency
compilation as platform evidence. An untargeted `cargo xwin check` can check
only the host and its exit 0 must not be recorded as Windows qualification.
See the platform-check erratum in the [MCP verification record](verification/windows-fleet-mcp-tasks.md).

The 3dv0 v3 candidate verified this boundary after the v2 red-light where both PE files reported `Resources []`. Both v3 PE files report 9 resources: seven icon payloads, one group icon and one version-info resource. The candidate source, dirty diff, PE SHA-256 values, Linux regression, and cap00 smoke probe are recorded separately in [windows-release-v3](verification/windows-release-v3.md). The later v7 cap00 run also closed that v7 source candidate's isolated Windows full runtime matrix: 17/17 test targets and the default feature gate reached exit 0; the immutable acceptance ledger is recorded in the same verification family. Neither candidate evidence nor the isolated runtime run replaces the pushed-tag build, archive SHA256SUMS, release signing, or production qualification gates.

## Shared local and tag-CI native verification

Both platform Check and test stages call `scripts/verify.py` with the explicit native target. Local Windows uses `scripts/verify.ps1`; Linux uses `python3 -B scripts/verify.py --target x86_64-unknown-linux-gnu`. `--release` selects the release test profile; `--output` must be a new directory and `--plan` is read-only. The runner preserves actual Cargo JSON/CLI mappings, separate all-feature/default build roots, serial member enumeration and libtest parent-only logs, original exit codes, budgets and failure receipts. See [the verification contract](verification/shared-verification-runner.md).

This shared stage is native source verification, not packaging/signing/GUI or ABI qualification. Existing Windows resource/feature/package and Linux glibc/container/package gates still run separately in CI. Local `verify.ps1 -Release` now selects this same native release-profile gate; run the dedicated resource/ABI tools for package qualification. The original wiring checks were local-only. Actual tagCI and final package verification have now completed for preview.8; see the published release record above.

## Current-source and historical native runtime gates

The historical pre-release local frozen candidate #86 had226 Rust/Cargo inputs /450 archived files, including #146/#78 and a Windows cfg(test)-only creation-time comparison correction. Archive `2b12a2690be50040ae546c977d1ce65da4dea4c10aa340032ae7706bef5f96dc` independently passed native Rust1.100 release matrices Linux1189/0/30 and Windows1290/0/44 (17 targets each), default1 each, docs7+99/7+103 and verifier31 each. Its separately checked Windows CLI/GUI and GNU2.17 packages are local unsigned candidates. See [the current freeze report](verification/release-current226-freeze.md); the older225 qualification below is historical. That Rust1.100 local candidate remains separate from the later Rust1.98 tag build. Preview.8 has its own completed tagCI and asset evidence; neither result implies signing or production deployment.

The historical integrated source was the 225-input `cbb74c30652c1e60953c0c8251a0b4d6fbe34b37e781899824d7b658c296ddbf` manifest. Linux ran 17 targets (1182 passed, 30 ignored) and Windows ran 17 images (1283 passed, 44 ignored), each with a separate passing default gate. The older #145 `95e0c4` matrix and the earlier Windows draft rejection remain separate historical results. See [source and debug verification](verification/fleet-operator-draft.md).

[Current optimized candidates](verification/release-current225-candidates.md) also bind to `cbb74c`. Linux verified glibc 2.17 and real MCP read/write in fixed-digest rootless Podman; the canonical Docker command failed because the local Docker socket was absent. Windows verified CLI/GUI resources and six native startup commands, including a real draft round-trip; both PEs are `NotSigned`.

The separate [native release-profile matrix](verification/release-current225-full-opt.md) passed from the same 225 inputs: Linux 1182/0/30 and Windows 1283/0/44 across 17 targets each, plus each platform's independent default gate (1 passed). These test images are distinct from the packaged binaries. This does not qualify the pinned CI builds, tag CI, signing, or production deployment.

#140's `0e7924` 224-input optimized candidates and
[#136's earlier optimized evidence](verification/release-current222-candidates.md)
retain their original, separate build provenance.

The historical #111 implementation changed source to207 Rust/Cargo inputs,
manifest`b5e92ef4693d8bc906628d797e608acc22e94c3f48336e42ee5a278a72b43eb1`.
It has Linux full1010/0/26 and Windows native directed75/0/1 only; the preceding
#110 full-native result below does not carry forward to these new bytes.
See [native round admission](verification/fleet-native-round-admission.md).
A new complete Windows gate must bind the frozen final source before delivery.

The preceding #109 source manifest
`3b609afb2ecae86f5017f708575b8af456460e828e44c1decf93d9f719c9734d`
now independently passed the #110 cap00 Windows full-native gate:
library1032/0/38, aggregate1095/0/40 across17 images, plus separate default1/0.
Original Cargo/PE mappings, isolated fleet/default CLIs, pre-enumerated and
executed member sets, primary-image readback, cleanup and1+26 auditor controls
are documented in [windows-local-route-full](verification/windows-local-route-full.md).
The initial shared-output CLI package was rejected before native execution;
accepted variants use separate build roots and pass actual feature probes.
Same-source Linux full994/0/26 belongs to the separate
[local route-admission record](verification/fleet-local-route-approval.md).

The preceding [#108 full freeze](verification/windows-current205-full.md)
retains its exact source ledger327b678b...5846c20, library1026/0/38 and
aggregate1089/0/40. Neither result qualifies optimized release binaries by
inheritance, runs tag CI, removes the retained GNU2.17 linker diagnostic,
or replaces signing/production gates.
The historical v7 aggregate is separately corrected to1045/0/39 plus default1;
the old2021/75 arithmetic must not be reused.

## Creating a preview tag

Only when ready to build/publish a version (example, not automatically executed):

```sh
git tag -a v0.1.0-preview.1 -m "ferroc 0.1.0 preview 1"
git push origin v0.1.0-preview.1
```

Align Cargo.toml's version when preparing a new version; tag and actual source commit are both recorded in package metadata. Do not move/reuse a published version tag. Inspect Actions logs and archive SHA256SUMS before distribution. Build provenance and ABI/runtime receipts belong to the actual tag build; historical Windows executable hashes must not be relabeled as new CI assets.

## Verification status at setup

At the original CI setup, parser/RPC/failed-receipt tests and workflow lint were only setup evidence, and the controller lacked a Linux container runtime. Subsequent remote candidate builds have actual glibc2.17 container evidence, including #136 and #140 above; rootless Podman substitution is explicitly separated from Docker CI. That original requirement is now satisfied by the actual preview.8 tag workflow and published assets above; earlier failed tags remain failed, and historical candidate builds retain their separate scope. Public repository creation and the earlier main push remain separate from release. The initial CI increment's independent review timed out at240 seconds; later source/binary/runtime evidence does not retrospectively turn that review into approval.
