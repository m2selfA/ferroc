# Current 225-input release-profile runtime matrix

This round ran fresh native release-profile tests for #86/#94 from the exact 225 Rust/Cargo inputs at `cbb74c30652c1e60953c0c8251a0b4d6fbe34b37e781899824d7b658c296ddbf` and 27 verified auxiliary inputs. The source archive SHA-256 is `2e4d771d1a79a119e7ad0ba754acc6aad33c4a6b03ced110e6c936b96eb598b8`. Builds used isolated output directories. Cargo recorded optimization level 3; tests were unfiltered and serial, with separate default-feature builds and a distinct CLI for each feature configuration.

| Native runtime | Main library passed/failed/ignored | All 17 targets passed/failed/ignored | Separate default gate |
|---|---:|---:|---:|
| 3dv0 Linux | 1119/0/29 | 1182/0/30 | 1/0 |
| cap00 Windows (explicit MSVC target) | 1219/0/42 | 1283/0/44 | 1/0 |

Linux also passed strict Clippy, formatting, doctests (7 + 99), 13 CI validator tests, and six Node oracle groups. Its original supervised run, Cargo run and independent audit all exited 0. The live library image was read by `/proc` and checked against the same process start ticks and pre-run ELF. The closed archive includes 124 originals and 20 ELF images; independent replay checked the original hashes, execution against Cargo and test enumeration, 16 refusal controls in the matrix auditor, and zero remaining test images in `/proc`.

Windows ran the real AMD64 MSVC PEs on cap00. Original process HANDLEs bound each observed image to its native creation time and file hash before execution. All 17 targets and the distinct default gate exited 0. The workflow ended naturally, no candidate process or temporary drive remained, and 3dv0 independently replayed 578 cap00 originals with 31 refusal controls.

Evidence root: `artifacts/3dv0-main-development/release-current225-full-opt-v1/`.

- `linux/replay-acceptance.json`: `e9eda47ea292737d83bf9010597927309eba4fcdda1a42e3ef5135f363db5ad0`
- `windows/replay-acceptance.json`: `0e35833971b7aa1f502a2d46cf455cd1e2e0e9f2b45712f62fedb653261c77e6`

These are new release-profile test images, not the previously sealed [optimized distribution packages](release-current225-candidates.md). The test CLI hashes (`897d4300d7846eebad13361744ab5a7d3a7b5b89db738229ebd182c8e7b40368` Linux and `a3634bc9b9b8f408cff7dafbe661f650b333330d020384464669d90f596e9baa` Windows) differ from the packaged CLI hashes. The Linux test ELF is a native host build, not the glibc 2.17 distribution ELF. Older debug and rejected runs retain their original claims. This round did not run pushed-tag CI, sign artifacts, qualify desktop GUI interaction or public TLS, or touch production deployment.
