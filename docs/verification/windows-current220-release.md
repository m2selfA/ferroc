# Current220 optimized Windows preview — #131

Updated: 2026-11-25.

## Same-source build

The optimized CLI and GUI use the same 220 Rust/Cargo inputs as #129/#127/#130: source manifest `1c4014d2892a8af08969d441829b16bf8da91121b62f660bcf9c2dd2d42b6ae1`. Seven auxiliary inputs are frozen: workflow, source ICO, LICENSE, NOTICE, SECURITY, WindUI MIT notice and the official Windows resource verifier. All source and auxiliary hashes match before/after the build and after native verification. No product source or lockfile changed; no registry dependency source was patched, and no current service was replaced.

Explicit MSVC locked release compilation with `--features gui,fleet-core --bins` passed in an isolated target. Cargo metadata reports opt-level 3 and default+gui+fleet-core features. A release GUI-only/no-default-features all-target check also passed separately; it is a compile boundary, not a GUI runtime qualification.

| Image | Bytes | SHA-256 |
|---|---:|---|
| ferroc.exe | 16727552 | e33f6702ad7a02b94b436dbbdd251fac4a0ee2d168320e2016f7eea0f8f62f14 |
| ferroc-gui.exe | 15605760 | c35e58f535af8926e0dea32444004d4ea26f536c344833d8afac869c452ef0d1 |

## Resources and package

Each image has nine resources: seven source-identical ICON payloads, one source-identical 104-byte GROUP_ICON and one 504-byte VERSIONINFO. LLVM dump parsing, a separate actual-PE resource-tree parser and the native official PowerShell resource script agree. Four in-memory modifications of actual ICON/GROUP_ICON bytes were refused; original PEs remain unchanged. Static icons do not prove live taskbar or tray appearance.

The twelve-file candidate includes both PEs, LICENSE/NOTICE/SECURITY, the NOTICE-referenced WindUI license, source manifest, BUILD-INFO, README, two resource reports and SHA256SUMS. The 13,135,479-byte ZIP has SHA-256 `4249fb4eabffb10bc768cbfc4fc9ca4671e09f4fe34f5b4f0ee49c640b7eba2a`. Payload membership and every checksum were read back. Native Authenticode state is NotSigned for both images; BUILD-INFO records uncommitted source, tagBuild=false, signed=false and optimizedFullRuntimeQualified=false.

## Actual controlled startup

Before the first product process or native resource script, controller recorded all verifier, helper, source-ICO, receipt and package hashes. They remain identical afterward. Five fresh product processes were created suspended, observed through the original process HANDLE for actual image path/SHA/creation FILETIME, resumed once and naturally exited 0 within the unchanged 10000 ms probe budget: CLI version, CLI help, fleet-inventory help, tools, and GUI help.

The unconfigured tool directory contains exactly 25 unique tools and no automatic send_file/sync_dir/transfer_get/transfer_cancel. GUI help exposes fleet setup, but no GUI window or transfer is claimed. Actual normalized-prefix process enumeration found zero matching candidate PEs. These are controlled process-creation checks, not ordinary startup timing or a full optimized suite.

## Independent original audit

Controller independently checked all original capture records, ordering, exact commands/budgets, native resources, unsigned state, before/after input hashes and cleanup. One positive and 17 evidence refusals passed, plus the four direct actual-resource tampering refusals. The 67 closed originals have SHA-256 `a330fdf64971ecad83a533d89fc0e30f0a8b7d25e53a4d4909db68efed4fa612` and were returned with every file hash matching.

3dv0 replayed the audit against the unchanged package and original records. Only the expected foreign Windows path was expressed as a PureWindowsPath constant and the report output received a new name; original and adapted auditor SHA values are recorded in `joint-replay-v1.json`. The same 17 refusals and four resource mutations passed. No native product process was repeated on Linux. Source/auxiliary hashes were checked again after the replay.

Evidence root: `artifacts/3dv0-main-development/windows-release-current220-v1`. This closes bounded child #131 under #86. Same-source debug native full (#127) and optimized Linux userspace/ABI verification (#130) remain distinct. Actual tag CI, signing, full optimized execution, manual GUI, additional DATA/recovery/TLS and production deployment remain open. No commit, push, tag or current-service replacement was performed.
