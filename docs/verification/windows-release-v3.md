# Windows release candidate v3

## Scope

This is a provenance record for the 3dv0 `cargo xwin` candidate. It is not a tag build, a signed release, a four-target deployment, or Windows full runtime qualification.

## Source and build identity

- Remote workspace: `/mnt/data/space/ferroc/repos/ferroc` on `3dv0`.
- Git HEAD: `235724a51546966000d5dac656929f36935472ca`.
- The candidate was built from the dirty working tree. Build-input SHA-256 of `git diff --binary`, captured before docs-only evidence edits: `378848671d47b2dab8047e07e7f1bd593727f7362b43332d239c9fced82772e9`.
- Features: `gui,fleet-core`.
- Target: `x86_64-pc-windows-msvc`.
- Build log SHA-256: `2d0a46c0082702ea197b30d1b6b1f157b96509da0e13f2de51f28a05dffb5fc1`.
- Build status: `cargo_rc=0`.

## Resource defect and fix

The predecessor v2 PE probe was retained as a rejected red-light: both cross-built PE files reported `Resources []`. Static inspection closed the cause: `build.rs` used a host-only `cfg(windows)` guard and `winresource` was target-specific, so a Linux host cross-build never ran the Windows resource step.

The fix is deliberately narrow:

- `winresource` is now an ordinary `[build-dependencies]` entry so the host build script can use it during a Windows target build.
- `build.rs` gates resource generation on `CARGO_CFG_TARGET_OS == windows`, which describes the requested target rather than the build-script host.

## v3 PE result

`llvm-readobj --coff-resources` returned the following for both `ferroc.exe` and `ferroc-gui.exe`:

- 9 total resources.
- 7 `ICON` payloads with sizes 591, 1009, 1408, 2428, 3774, 11400 and 39227 bytes.
- 1 `GROUP_ICON` payload of 104 bytes.
- 1 `VERSIONINFO` payload of 504 bytes.

Candidate files:

| File | Bytes | SHA-256 |
|---|---:|---|
| `ferroc.exe` | 15784960 | `ade3d7aab9face8c1def46a322872d6b0bbb4e2095bbf8e0009b649b0b746542` |
| `ferroc-gui.exe` | 14874112 | `e2417bdff0bcc90c29d7991194c92a91c5589283337f61435576c9877251da8c` |

## Verification

- `cargo fmt --all -- --check`: passed.
- `git diff --check`: passed.
- `cargo clippy --locked --all-features --all-targets -- -D warnings`: passed.
- Linux `cargo test --locked --all-features --all-targets -- --test-threads=1`: `882 passed / 0 failed / 24 ignored`; all subsequent targets reported zero failures. Test log SHA-256: `a0e7d96d4b17a8c3a59262a427a6f6617bffe3604e04af2c6f07f67ca355b41c`.
- CI validator: `13 passed / 0 failed`.
- cap00 isolated probe, using files downloaded after an SFTP dry-run: console `--help` exit 0, `fleet-inventory --help` exit 0, fleet command visible, `tools` did not auto-attach `send_file`, GUI `--help` exited 0 within 10 seconds, and no `ferroc` process remained. Probe JSON SHA-256: `AA18072D4205E96EB5712CFA44ECDFE3041AD42869015F19F77C361815C37626`.

## Windows v7 runtime follow-up

A unified v7 PE package was executed on cap00 from the same current source diff after the `FERROC_TEST_FIXTURE_ROOT` test-fixture compatibility fix. The package contained all 17 Windows test targets plus the default feature-gate executable; every executable was checked as PE32+ with `MZ` magic before execution.

- 16 of 17 test targets reached a terminal exit-0 result; the default feature-gate executable also exited 0.
- The completed targets produced 1039 passed, 38 ignored and 0 failed assertions before the remaining target was started.
- `ferroc-lib` reached `transfer::tests::full_99mb_crypto_roundtrip` and hit the independent 1,200,000 ms runner boundary. Static inspection identifies this as the 99,000,000-byte debug compatibility AES-GCM roundtrip in `src/transfer.rs`, not a fleet network or database path. No assertion failure was observed.
- A same-source optimized library test PE (`-C opt-level=3 -C lto=thin`, SHA-256 `8419387d5f7a8533f827d7ac0123c0f040e031abb33fa85884e277936f795688`) ran the exact test and exited 0 in 75 ms. This isolates the observed red light to debug test-harness performance; it is a diagnostic control and does not replace the debug all-target freeze.
- The timeout runner terminated the target process tree; a post-run process query found no residual cap00 test processes.
- Source diff SHA-256: `eeda86b95b3db463bac419a3f2c404d4fd10c6c63f026f4872994ce0f4723a31`.
- Evidence ledger: `artifacts/3dv0-main-development/windows-test-build-v7-full/acceptance.json`.

This is useful Windows runtime evidence, but it is not a full Windows freeze because one test target did not reach a terminal result. It must not be combined with the earlier focused 34-pass round as if they were one complete run.

## Remaining boundary

This closes the cross-build resource defect and candidate provenance block. It does not prove Windows full test execution, human GUI/tray interaction, four-role distribution, tag CI, archive packaging, release signing, or production qualification. The current tree remains uncommitted and unpushed.

## Windows v7 full runtime closure

The previously partial v7 cap00 matrix was completed from the same PE package. The final `ferroc-lib` harness ran without a filter under the PowerShell 5-compatible runner and reached exit 0 in 1,275.786 seconds. Its exact result was `982 passed / 0 failed / 37 ignored / 0 filtered`; it included `transfer::tests::full_99mb_crypto_roundtrip`. The other 16 test targets had already reached exit 0, so all 17 test targets and the default feature-gate executable are now terminal-successful.

- Corrected aggregate for the 17 terminal test images is `1045 passed / 0 failed / 39 ignored`; the default feature gate is a separate `1 passed / 0 failed`. The originally published `2021/0/75` is withdrawn: it added the before-timeout `1039/0/38` metric to the complete `982/0/37` library run, even though the other 16 terminal summaries total only `63/0/2`. Intermediate library progress is not an independent completed target. Independent raw-log recount and original ledger hashes: `artifacts/3dv0-main-development/windows-current-full-v1/historical-v7-aggregate-erratum.json` (SHA-256 `7e2ef7523f9bc7f9a7085ccc0669b4fddce170f87a03412fc90a91649ed35cd3`). Both original ledgers and all original logs retain their bytes; this correction does not confer current-source qualification.
- The final target PE SHA-256 is `5d3775d428db8730b109df1788717d38bc9d1b38b4d7103daac19618422ecc90`; stdout, stderr and summary hashes are recorded in `artifacts/3dv0-main-development/windows-test-build-v7-full/final-45m/`.
- The earlier 20-minute partial result remains preserved as a rejected historical ledger. A short-name `--exact` attempt that returned `0 tests` is also preserved as a rejected fixture round. Neither is merged into the final result.
- The optimized exact-test control passed in 75 ms, but was diagnostic only; the accepted result is the full debug harness above.
- A post-run process query found no residual cap00 test processes.

The immutable acceptance ledger is `artifacts/3dv0-main-development/windows-test-build-v7-full/final-45m/acceptance.json`. This closes the Windows full runtime freeze for this isolated candidate, but does not prove tag CI, archive/signature delivery, human GUI/tray interaction, two-host GUI acceptance, QUIC/NAT, or production qualification.
