# Current 211-source optimized Windows candidate (#117)

Scope update: subsequent #118 changes `src/fleet/mod.rs` to repair the fleet-core-only build. This report remains qualified only for its explicit `7a3f...` predecessor source; it does not qualify the new `ae8fff54...ed452d7` current bytes. New Windows native qualification is tracked separately as #119. The sealed original report is unchanged.

## Result and scope

The optimized Windows CLI and GUI were rebuilt from exactly the source qualified by #116. Their resource payloads and five actual cap00 native startup/help/tool-catalog probes pass. This is a new **local optimized candidate**, not a signed/tagged release, a full optimized-runtime regression, GUI window/tray acceptance, DATA/recovery acceptance or production deployment.

- Source: 211 Rust/Cargo inputs, JSON-map SHA-256 `7a3f2339890cb83649032c4b9e4479eff4b72f4ca0df5c3e2f5c4634eed3999d`; source archive `703b0fd83e559d94931c96f5718d639dc5391a7b1d9ac086f738c897ada1c6c5`.
- Same-source native full qualification is the separate #116 ledger `e28a29af292fef2f6d8a8fbaeabd7c6652db40467422be8227ff0ee0fdf95185`: debug test-suite 1123/0/40 including independent default gate. It is not relabeled as an optimized full-suite run; the five probes here are not added to that test count.
- Build: explicit `x86_64-pc-windows-msvc`, `--locked --release --features gui,fleet-core --bins`, matching the current Windows workflow. Linux cargo-xwin cross-build and native Windows execution remain distinct evidence tiers. A new target directory and four-job process-local limit preserve earlier candidate bytes. Source and four auxiliary inputs (workflow, ICO, LICENSE, NOTICE) match before/after.

## Candidate identities

| Image | Bytes | SHA-256 |
|---|---:|---|
| `ferroc.exe` | 16317440 | `cf9f5768efe2dceb735b3579b2233fc548a77d2d89d34b09557edb259fcb4d3f` |
| `ferroc-gui.exe` | 15320576 | `d531dbde206e779717896d473b21471489cefa444a2d463c3fecaf3abbaa56fc` |

Candidate ZIP SHA-256: `a3b21415f29777c4479f5b3e2c2519f164ecc8e7e387f35df4c2a64009083256`. `BUILD-INFO.json`, `SOURCE-MANIFEST.json`, LICENSE, NOTICE and SHA256SUMS accompany the PEs. `tagBuild=false` and `signed=false` remain explicit; actual native Authenticode checks report **NotSigned** for both images.

## Packaging erratum from subsequent #119 audit

The original local preview package here omitted `SECURITY.md` and `docs/licenses/windui-LICENSE-MIT`, which its NOTICE references and the formal workflow already ships. Its sealed original ZIP, static resources and bounded native-startup facts remain unchanged;they are not a complete-distribution or signing conclusion. The later #119 independent package-v2 corrects those paths for its new ae8f cohort while retaining this old package. See `windows-cfg-fixed-full.md`.

## Resources and native probes

Each PE contains exactly nine resources: seven ICONs, one GROUP_ICON and one VERSIONINFO. LLVM raw resource dumps compare every icon payload and group structure to the captured source ICO. A separate binary PE resource-tree parser independently repeats the byte comparisons. Group size is 104 bytes and VERSIONINFO is 504 bytes. Console/GUI subsystems are checked separately. Static embedded resources do not prove live taskbar/tray rendering.

The accepted `native-v3` runs five exact probes, each under a 10000 ms process-wait budget and actual same-process-HANDLE image path/SHA/creation-FILETIME proof: CLI version, CLI help, `fleet-inventory --help`, `tools`, and GUI `--help`. All have raw inner exits 0 and outer probe-runner exit 0. GUI help completed in 191 ms in this run; that observation is not a performance guarantee.

The unconfigured tool directory actually contains exactly 25 unique tools and does not mount `send_file`, `sync_dir`, `transfer_get` or `transfer_cancel`. GUI help exposes the explicit fleet setup option; no GUI window, listener, relay connection or transfer was started. Final normalized path-based process observation finds zero remaining candidate PEs.

## Rejected attempts and unchanged verification criteria

- V1 stopped before any candidate probe because the controller used `$home`, conflicting with PowerShell's read-only HOME variable. The original script, empty native-v1 directory state and tool-error receipt remain. No per-image raw exit was created; the receipt does not invent one.
- V2 actually ran CLI `--version` to exit 0, but the first observer initialization reached image query after process exit (WinError31). The whole attempt remains **rejected** with original raw exit and missing-live-image classification. A correct version string was not accepted as a loaded-image proof.
- V3 first warms the same capture/stream/native-observer path using one bounded fixture shell with a 500 ms sleep and 5000 ms budget. This warms observation only; it is not a product test or candidate success. V3 then reruns all five probes in fresh stage/result directories, retaining the original strict requirement that every candidate image is actually observed. The original product bytes and ten-second probe budgets are unchanged. This supports the improved observation method without claiming the earlier exact timing failure had a uniquely proven cause.

## Joint audit and preservation

All **68 controller originals** (including V1/V2 rejection records) return with matching per-file SHA. An independent joint audit re-encodes source/candidate bindings, parses actual PE resource bytes independently of the LLVM-hex parser, and reparses original native exits, paths, FILETIMEs, tool JSON and signing state. **1 positive + 16 counterfactual checks** pass, plus two direct actual-binary ICON/GROUP_ICON tampering refusals. These are auditor controls, not extra native product probes. Original records remain unchanged.

Evidence root: `artifacts/3dv0-main-development/windows-release-current211-v1/`; build and source maps, raw LLVM dumps, `package-v1/`, original candidate ZIP, `cap00-originals-v1/native-v3/`, retained rejected attempts, resource verification and joint audit are preserved separately. The final ledger and post-log-close SHA readback seal the collected originals. Private runtime-work directories and duplicate staged PEs are not exported from Windows.

#86/#94 still retain real tag CI, signing/archive policy, any current-source Linux optimized distribution and production qualification. #79 remote query/ACK reconciliation, bilateral approval automation, reconnect and manual GUI scope are unchanged. No Rust edit, commit, push, tag or production-service replacement occurred in #117.
