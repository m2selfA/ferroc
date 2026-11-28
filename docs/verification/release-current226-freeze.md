# Current226 local frozen release candidate (#86)

**Local candidate verification passed. No commit, tag CI, signing, publication or production replacement has occurred.** Candidate source is the dirty3dv0 workspace based on HEAD235724a, not a committed revision identified by that HEAD alone.

Frozen v2 archive: `2b12a2690be50040ae546c977d1ce65da4dea4c10aa340032ae7706bef5f96dc`;450 files, including226 Rust/Cargo inputs. Full manifest SHA `d13601b662df201e74d79135c3cf4d01273e33d905959a5e298514165357cad7`. The test/input manifests and code archive are immutable in `artifacts/3dv0-main-development/release-freeze86-current226-v2/`.

## Native verification

Both platforms run actual native Rust1.100.0 / release profile using the exact shared `scripts/verify.py` (`256ca28c...93ef1ad`), same serial strategy, explicit target/features and phase budgets. Each all-feature/default CLI is separate. Native parent libtest files reconcile exactly against enumeration and ignored sets; child output is not a count source.

| Evidence | Linux x86_64 | Windows MSVC x86_64 |
|---|---:|---:|
| All-feature/all-targets,17 images |1189 passed /0 failed /30 ignored|1290 passed /0 failed /44 ignored|
| Library subset, included above |1125/0/29|1225/0/42|
| Independent default gate |1/0/0|1/0/0|
| Doctests |7+99, all pass|7+103, all pass|
| Verification-tool tests |31/0|31/0|
| Actual Cargo test/CLI artifacts |20|20|

fmt, strict clippy, explicit features/target mappings, original exit/log hashes, input stability and per-image membership were independently recalculated. Windows full library actual loaded image SHA `86318d9174f100450b9cf17416d07bea8ed6d475a81cedf66f92add182df3c96`, PID665328 / creation FILETIME134403407182371252. The original retained HANDLE exited0 and its PID matches the full `run/receipt.json` invocation (`--test-threads=1 --logfile`), not enumeration. Linux library SHA `adda70d406c430636e40ce1c28977145f9c9281dd9d1aaffda89c336592a4f1f`; actual image mapping is additionally bound by six native oracle export executions. Per-platform native audits each reject six member/exit corruption controls.

Eight independently invoked Node/OpenSSL oracles passed: P0, control, setup, resume, historyv1, historyv2, native SQL-history resultv1 and consumption-resultv2. Six PUBLIC test exports come from the current actual native ELF; they are not operational identities or extra unique full-regression members. The v2 consumption oracle verifies expected receipt/proof semantics but does not inherit the v1 SQL export's broader external SQL assertion surface.

## Local distribution candidates

| Package | Archive SHA256 |
|---|---|
|Windows CLI+GUI ZIP|`6b95a2ee873807cca127eada1f54a41557a7c94429e00a2d5b600ba4e1b0846b`|
|Linux glibc2.17 TAR.GZ|`af1fb62df7a08c8eaa73d0c936fc1e6440e69b589e9604d21bf2d67c4a8212c2`|

Windows CLI SHA `babc445a08919aeef829a033aff0d5f40ff95c289c721a7237a4e6e3a6c66d39`; GUI SHA `dffbcf7e7e93f155bdffd2efa8c98c5d87c60c1b6d0d263aa8b82e39ab368a55`. Built with gui,fleet-core, independently built GUI-only check passed. Each PE has7 source-ICO-matching icon payloads,1 group and1 version resource; native and independent parsers agree, four resource mutations reject. Six controlled native starts capture the original HANDLE/path/SHA/creation time before ResumeThread, then exit0: CLI version/help/inventory-help/tools, GUI help and draft round-trip. These are controlled startup probes, not new GUI mouse or ordinary startup latency evidence. Both Authenticode statuses are **NotSigned**.

Linux distribution ELF SHA `7a73df18844b990edb1c701e6868758d8d2c45d97024efbcdd983e1531f47b41`, independently built fleet-core through cargo-zigbuild target x86_64-unknown-linux-gnu.2.17. Fleet-only check, exact ELF header, version-needs ABI≤2.17, interpreter/library/RELR refusal and stock25-tool/default boundary all pass. Canonical Docker command failed due to missing local socket; its exit1 remains rejected. The existing rootless Podman substitute uses the same fixed manylinux2014 image, no network,512MiB/128-PID limits and read-only candidate mount. Actual container PID1 ELF SHA, loaded libc-2.17.so, glibc readback and initialize/list25/write/read all match. No leftover container remains. This is current-kernel glibc2.17 userspace qualification, not DockerCI, old-kernel or production qualification. Same resulting ELF SHA as prior images is independently observed; no old runtime result was reused.

Actual archives were reopened and checked against exact member whitelists (Windows11/Linux9), payload hashes/SHA256SUMS, frozen LICENSE/NOTICE/SECURITY and WindUI license reference. No credential/home/database/config/evidence files are present in package whitelists; text-file private-key/token-pattern scan passed. Test images are separate from package binaries; successful full tests do not establish the package's runtime identity without these separate checks.

## Rejected attempts retained

- v1 Windows rustc-vV30s empty-output startup timeout occurred before compilation. Same-cwd/shim/direct/other-cwd controls also stalled; later identical-image controls all passed. No root cause is assigned and no timeout was increased.
- v1 Windows retry failed strict Clippy on cmp_owned in `history_cli_native.rs`, a Windows cfg(test) observer. The canonical fix validates/parses the captured creation time once and stores its canonical String, then compares str exactly. No product path or identity assertion is weakened. This is the sole Rust input change in frozenv2; v1 Linux1189/0/30 remains only v1 evidence, andv2 independently reran both platforms.
- Initial supplement misrouted v2 consumption export to the v1-only SQL oracle. Its scope/version checks correctly rejected it. The v2 invocation uses the existing version-aware crypto oracle; no oracle assertion changed.
- Initial Windows observer matched the library executable without invocation flags and captured enumeration PID200360. That actual image observation is not full-run exit evidence. It is retained rejected; replacement required full-run flags and final PID equality with the original stage receipt. The full test process was not restarted.
- First Windows package auditor required LF-only SHA256SUMS; actual package uses CRLF. Rejected checker retained, v2 accepts exactly pure LF or pure CRLF with identical lines and rejects a modified hash. The archive and probes were not rerun or rewritten.
- Tool argument-shape/read-path failures are retained separately; no shell-exit/parent-count or source-manifest error is silently reclassified as product success.

## Independent evidence and release boundary

Linux1004 closed files were rehashed/recomputed on cap00; Windows1044 closed files were rehashed/recomputed on3dv0. Both cross-replays independently recounted17+default image members, actual artifacts, phase raw exits, docs and package contents; neither executes the other platform's binary. Each manifest remains byte-consistent after audit. Acceptance: `acceptance.json`, SHA `f8a15e8d586096750fd185dfc52f97fe192d235885d425f4d848ef390148eff5`.

Current working Rust/Cargo inputs match frozenv2. Living documentation updated after sealing does not alter the immutable archive or claim those later text bytes were compiled. Exact-package tests, historical human GUI/#78/#89 matrices and this frozen full matrix remain separate evidence layers.

The tag workflow pins Rust1.98.0 while local qualification used native1.100.0. This difference is explicit and must be settled through #34's authorized tag/build decision; these local packages cannot be labelled tag artifacts. Same shared runner contract does not mean the toolchain or debug/release profiles are identical. #34 still needs source commit inventory/secret and license review, toolchain/signing decision, actual tagCI/final package acceptance and release authorization. No default, pin, trust,300s deadline or production configuration changed.

Physical-media damage, power-loss/uncontrolled late-writeback, untested failure schedules, public HistorySession TLS, two-desktop human cross-host workflow, unattended consent/bootstrap, automatic DATA recovery, directory apply, QUIC and full BRC parity remain unclaimed. #24 manual GUI and #89 bounded fault matrices are linked rather than extrapolated. Source test-helper correction is not a release or independent security certification.
