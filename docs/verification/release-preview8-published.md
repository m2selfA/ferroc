# Published relay-only preview v0.1.0-preview.8

**Status: published and verified, unsigned prerelease.** [Release](https://github.com/m2selfA/ferroc/releases/tag/v0.1.0-preview.8) ID461857827 was published at2026-11-28T21:01:55Z from tag `v0.1.0-preview.8`, commit `9bf654ccc85f4ea7b3c7b761e089fb72c2d60c2a`. [Actual tag workflow46185293245](https://github.com/m2selfA/ferroc/actions/runs/46185293245) completed successfully for Windows, Linux and publication. This closes authorized delivery task#34. Later documentation commits describe this release; they do not move its tag or change its assets.

## Actual native gates

Both CI jobs used pinned Rust1.98.0. Each platform's261 verification input hashes match the exact tag source; before/after inputs, enumerated parent test members, ignored members, raw exits, log hashes and Cargo artifact mappings were independently reconciled.

| Platform | All-feature native targets | Independent default gate | Doc tests |
| --- | --- | --- | --- |
| Windows x86_64 MSVC | 17 targets,1290 passed/0 failed/44 ignored | 1 passed/0 failed | 7+103 passed |
| Linux x86_64 GNU | 17 targets,1189 passed/0 failed/30 ignored | 1 passed/0 failed | 7+99 passed |

Child subprocess summaries are not added to parent counts. CI verification images are debug-profile test artifacts; distributed binaries are separately built release artifacts. Diagnostics retain Cargo image hashes and paths, but exclude the full test PE/ELF files; this audit therefore does not claim independent CI OS-loaded module observation. Windows job took47m48s, Linux23m01s; publisher took10s. The enclosing Windows90-minute allowance let unchanged native checks and release/package gates complete; individual test-image2700s and verifier-build1200s limits remained intact.

## Published downloads

| Asset | Bytes | SHA-256 |
| --- | ---: | --- |
| `ferroc-windows-x86_64.zip` | 14371552 | `21500ad05a99be0f6e882454bd2628a7135e06412398966aaa2976e19b513dc3` |
| `ferroc-linux-x86_64-glibc2.17.tar.gz` | 6965594 | `4e03641632df8da8545771e56f35ec2ed159a1cfeeab9be94af1fa72092d91af` |
| `SHA256SUMS` | 195 | `43c650c988cf56b024f43270ae9046f6a01a7dfd7b6c46038714bb610038b9b7` |

Actual downloads match both GitHub asset digests and SHA256SUMS. Archive member whitelists contain only the intended executables, build/resource/compatibility receipts, README, LICENSE, NOTICE, SECURITY.md and referenced WindUI license. License/security bytes match the exact tag. BUILD-INFO binds the source commit, tag, features and Rust toolchain.

Binary SHA256:

- Windows CLI `ferroc.exe`: `3d8d084130947061c4f7815c26e9f094b8f1b7360df9ed8cbf98a63baff94d7c`.
- Windows GUI `ferroc-gui.exe`: `2f58021054019bbd7ba0246471191dbb8812722feb7e61dd243202e6780d6ab1`.
- Linux CLI `ferroc`: `9ba5df3500a9e990d73d7b949b2b4cfe1fb5c8ea77d77042b249396e102ef161`.

## Package-specific verification

Windows CLI/GUI are AMD64 PE32+ with `gui,fleet-core`. Each has seven icon payloads and seven group mappings verified against the exact tag ICO, plus version identity. Five controlled native launch probes used original CreateProcess HANDLE image path/SHA and creation time before ResumeThread: CLI version/help/inventory-help/tools and GUI help. All exited naturally0 within their10s budgets; stock tools were exactly25 with no automatically attached fleet transfer/reconciliation tools. Both binaries report `NotSigned`. Probe processes exited and the isolated runtime directory remained empty. This is bounded startup verification, not a new manual GUI session or deployment.

Linux is an ELF64 x86_64 fleet-core release built by pinned cargo-zigbuild0.24.1/Zig0.14.1 for GNU2.17. The published ELF's SHA matches its actual CI compatibility report: GLIBC requirements at most2.17, approved interpreter/shared libraries, actual glibc2.17 readback and stdio initialize/list25/write/read roundtrip inside the fixed-digest manylinux2014 Docker image with networking disabled. This is the canonical actual Docker CI gate, distinct from earlier local rootlessPodman substitution evidence. It does not establish an old Linux kernel or production-load qualification.

## Final evidence and retained failures

Controller evidence root: `E:/inter/Desktop/WIP/2026/10/25/ferroc-publish34-20261128/preview8-final/`. Independent replay root: `artifacts/3dv0-main-development/preview8-release-final-v1/`. The final acceptance ledger SHA is `46c931ae46e0ba35ba2af98bbdcb8bb18b43c5de863c87dd2af3408e9cc285f9`;875 original records were sealed and independently re-read on3dv0. Archive SHA `e0ef633683ba8257946e889f6481a20a7e8695a6678d2084aed39908bab3dc7c`; manifest SHA `1f4d07009e798e30057fa19b56c485cb8b402ecc27a6575633b03abfcacdeb4d`.

The independent replay recalculates native member/exit/log/input records, packaged executable bytes, source licenses, asset digests and five native HANDLE probe records. It does not rerun the product. Post-replay hashing found that the reused auditor rewrote its extracted summary using Linux LF instead of the original Windows CRLF. JSON values were identical and the immutable archive never changed. The derived output and output-path erratum were retained separately, exact archived summary bytes restored, and all875 originals were rehashed with0 differences. The accepted ledger was not rewritten.

The public release notes were updated within the release authorization to include capabilities, unsigned status, concrete counts, checksums and limitations; independent public readback confirmed the body and unchanged asset IDs/digests. Tags preview.1–preview.7 and all their original failures, cancelled jobs and diagnostic/tool errors remain immutable; none is retroactively promoted to pass. Network observer reconnects never reran or cancelled actual CI. The old-image cache mapping rejection, UAC cancellation, zero-filter errors, fixture red controls and outer-job cutoff retain their original records.

## Scope

This is the authorized **unsigned relay-only single-file preview**, with Windows CLI/GUI and Linux CLI downloads. Fleet remains explicit local configuration/approval; shell remains off by default. There is no production service replacement or global trust change. SHA256SUMS provides integrity checking, not publisher-signature authentication. Public HistorySession TLS, QUIC/NAT, directory apply at scale, unattended bootstrap, automatic DATA recovery, physical-media damage, power loss, uncontrolled late writeback and legacy-kernel/production qualification remain outside this release. Historical settlement can be authenticated while original DATA ACK delivery remainsUnknown; cancellation does not imply remote cleanup or debt forgiveness.
