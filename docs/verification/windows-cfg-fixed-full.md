# Windows cfg-fixed native full gate and optimized candidate (#119)

## Qualified source and scope

Subsequent #120 changes the source to214 inputs (`f90ea03a...0200ebb`). This #119 report and its sealed905 originals remain qualified only for AE211. Current new-source Windows evidence is selected30 cases plus independent actual-MSVC crypto vectors, not an inherited full Windows result. See `fleet-history-query-owner.md`.

This record qualifies current **211 Rust/Cargo inputs** after #118's single-file `fleet-core`-only cfg repair. Source JSON-map SHA-256 is `ae8fff5423e0ab0ef96dbb0330c5201d4e0e41da3a4ca168810ca489ded452d7`; archive `d73f4e54b434ff17d491ecd465c05280c97d1562ad4faed288828497ee5a1b3b`. Only `src/fleet/mod.rs` differs from #116/#117's `7a3f...` cohort. No source changes occurred during #119. Those earlier results are not inherited.

The current default/gui-only/fleet-only/combined MSVC checks are separately recorded in #118. #119 builds and actually executes a new complete Windows native matrix, then validates same-source optimized PEs through a separately labelled controlled startup method. Neither qualification is a real tag CI run, signing, GUI mouse/tray/DATA or production deployment.

## New complete native matrix

Five original explicit-MSVC build groups exit0: all-feature test images, all-feature CLI, separate no-default gate, separate no-default CLI, and optimized CLI/GUI. Three target directories prevent CLI overwrite. Cargo JSON maps exactly17 unique test images; native pre-enumeration and every per-image actual execution/ignored set agree.

- All-feature17 images: **1122 passed / 0 failed / 40 ignored / 0 filtered**.
- Independent no-default gate: **1/0/0**, with its own default CLI and actual original-HANDLE identity.
- Aggregate including that one separate gate: **1123/0/40**, not another default pass added afterward.
- Library: **1059/0/38** from actual1097 members. The15 test-bearing images include one GUI-bin image whose only member is ignored. Two known empty images (`src/main.rs`, all-feature-disabled feature gate) contribute no passes.

The actual member and ignored sets also equal #116's pre-existing sets, as expected because its all-feature build already enabled gui. This equality is independently checked; no old pass result is reused. The new library original execution takes1386794ms in this run, within the unchanged2700000ms library wait budget; other images retain600000ms waits. These are process-wait bounds, not hard-real-time or performance guarantees.

Original inner and outer task `95d5c149-caa4-4a01-b88f-cc92ddebb4e7` exit0. Every test-bearing image has its new live original-process-HANDLE path/SHA/creation-FILETIME evidence. Library PE SHA-256 is `a7b0bd82b062884ff5c5ff6b32e0e663b00ab002d98ab7232de685b2a7ae07c1`. Twenty package PEs and original runner/helper hashes match before/after. The normalized cleanup predicate was correct from this run's start; independent postflight confirms no candidate processes and no temporary drive. The physical private shadow tree remains local and is not exported.

## Independent audit and retained staging refusal

The first terminal independent audit stopped with exit1 because20 original build records had not yet been copied under `audit-inputs/build-v1`. Preserve that original error, exit and controller state. This is an audit-input staging refusal, not a product test failure or a passing audit.

Exact closed3dv0 build originals were then returned in ZIP SHA-256 `3fccdf07b7c0c16af4ee4917c82e6b268538ccc727491abcbac58157d785bcb4`, verified file-by-file. The same unchanged auditor passes **1 positive + 33 counterfactual refusals**. Its exact count/member checks, deadlines and native-image requirements were not weakened. There was no native suite rerun.

**589 full-controller originals** are returned with matching SHA. The same auditor replays on3dv0 against the raw original Cargo mappings and package ZIP, reproducing counts and33 refusals. The340 native-output files remain unchanged during both audits. Cross-host audit replay is not a second Windows execution. Original pre-terminal exit1 also remains, and is not counted as a test failure or pass.

## Optimized images and package-layout correction

| Image | Bytes | SHA-256 |
|---|---:|---|
| `ferroc.exe` | 16317440 | `e1e9c36fec1b73877523a98521fdd3bef92e59550c446f42c6077af1fb12f0a4` |
| `ferroc-gui.exe` | 15320576 | `0e11f6fe3db755d92a4688559406d8ed62d8201c48033418643a6c6e5be0b2a9` |

Both PEs contain exactly nine resources: seven source-ICO-identical ICONs, one104-byte GROUP_ICON and one504-byte VERSIONINFO. Original LLVM dumps, an independent direct PE binary parser and the actual repository resource verifier on Windows agree. Four actual-binary ICON/GROUP mutations are refused. Static resource verification does not prove live taskbar/tray rendering.

Original local optimized-v1 ZIP `b3112c9c...e34f04e` omitted SECURITY.md and the WindUI license referenced by NOTICE. The formal workflow already includes these. Preserve that original ZIP/payload and package erratum. #117's older local preview layout has the same limited-distribution scope; do not retroactively call it a complete formal package.

New optimized-package-v2 ZIP SHA-256 is `768e8afbc321de998f196fa47d97c2fbb7c0d7e2935805c2b74feb6952055cf8`. It holds12 files with11 payload-SHA entries: unchanged PEs, LICENSE, NOTICE, SECURITY.md, original `docs/licenses/windui-LICENSE-MIT`, README, source manifest, BUILD-INFO and clearly static resource reports. A separate package audit checks original license bytes, safe paths and full nested SHA coverage, with **1 positive + 8 refusals**. Package v1 remains unchanged. BUILD-INFO records Windows native status at its build time as pending; this later report supplies the actual completed gate without rewriting that historical metadata. `tagBuild=false`, `signed=false` remain, corroborated by actual native Authenticode **NotSigned** for both PEs.

## Optimized execution: rejected ordinary observation, qualified controlled method

Do not call this an ordinary-startup performance qualification. The first current-package ordinary observer actually ran CLI version successfully, then CLI help exited0 in49ms before its live image could be queried (WinError31). The entire ordinary `native-v1` stays rejected. A preceding parse-only preparation error caused by JavaScript replacement-token expansion also remains and launched no candidate. Neither refusal is overwritten by later success.

The documented Windows controlled method creates only new owned processes with CREATE_SUSPENDED. It verifies the original CreateProcess-returned process HANDLE path/SHA/creation-FILETIME before ResumeThread, checks previous suspend count1, then runs the exact requested command and requires natural exit0 through the same original HANDLE. The10000ms process-wait budget is unchanged; observed elapsed time includes deliberate control and is not an ordinary startup metric. The helper does not suspend or modify a running agent, alter execution policy or attach to another owner's process. Original-handle evidence is bounded provenance, not whole-RAM attestation.

Four separate actual fixture processes first verify: positive proof→resume→natural exit; wrong SHA and wrong existing path refused before resume with no output and owned-process exit125; and timeout cleanup with actual forced exit124. These are fixture controls, not four product passes. The helper's output/handle-lifecycle code and API source provenance are preserved.

Accepted controlled `native-v3` then executes all **five product commands** once: CLI version, CLI help, inventory help, tools, GUI help. All have exact new PE/argument/creation identity, initial proof before resume, previous count1, original raw exit0 and natural terminal state. The catalog is exactly25 unique unconfigured tools, without auto-mounted send_file/sync_dir/transfer_get/transfer_cancel. Both PEs' actual native resource reports verify7 payloads/group entries and product identity. Whole119 path-scoped postflight sees zero remaining candidate processes.

**120 optimized/controller originals** return with matching SHA. A joint original-data audit has **1 positive + 25 evidence-tampering refusals**, checking original lifecycle/resume/budgets, natural exits, fixture-negative cleanup, package scope, native resource/signing state, and preservation of the rejected ordinary/parse rounds. These controls are not additional product commands. This is controlled native startup execution; full optimized-runtime suite, ordinary startup timing, GUI window/tray/mouse and DATA/recovery acceptance are not inferred.

## Provenance and next work

Evidence root: `artifacts/3dv0-main-development/windows-cfg-fixed-full119/`. It preserves raw five builds, new source archive, actual20-PE package, local/3dv0 full audit originals, two optimized package revisions, resource cross-checks,709 returned controller originals, rejected observations, API grounding, joint audits and report copies. Final ledger and post-log-close file SHA readback seal exact scopes; previous #118/#116/#117 originals remain byte-identical.

Source ae8f's independent Linux qualification remains #118 (17images1021/0/26, lib959/0/25, docs7+97, default1, CI13, actual glibc2.17 PID1/libc mapping/MCP roundtrip). It is not added to Windows totals. No Rust/Cargo, production service, credentials, commit, push or tag changes occur in #119.

#79 now has a source-bound DESIGN-ONLY revision2 and32 planned/zero executed product query scenarios. Its closed approval/crypto/read-only resolver, transport and persistent-report implementation remain next; #79/#80 are not complete. Real tag/signing, automatic approval/reconnect, manual GUI and production qualification remain open.
