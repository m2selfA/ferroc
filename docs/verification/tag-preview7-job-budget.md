# Preview.6 native gates passed; Windows release job exceeded its total budget

Tag `v0.1.0-preview.6`, commit `0433da2860d4db7aa486f00d81e083f56853becf`, [run46172991242](https://github.com/m2selfA/ferroc/actions/runs/46172991242), is not a completed release. Linux succeeded; Windows was cancelled by its outer job timeout, and publication was skipped. GitHub check-run141065356212 explicitly recorded: `The job has exceeded the maximum execution time of 45m0s`. This is an automatic job-budget cutoff, not user cancellation or a test failure.

## Actual native results

Both platforms' shared verification steps succeeded before cancellation. Independent audits reconciled every enumerated parent member, ignored member, original exit, log SHA, Cargo artifact path, before/after input map, and document-test summaries.

| Platform | All-feature targets | Independent default gate | Doc tests |
| --- | --- | --- | --- |
| Windows, Rust1.98 debug | 17 targets,1290/0/44 | 1/0/0 | 7+103, no failures |
| Linux, Rust1.98 debug | 17 targets,1189/0/30 | 1/0/0 | 7+99, no failures |

Counts are passed/failed/ignored. Both runs preserved261 verification inputs unchanged. Diagnostics contain original image hashes/paths and execution records; actual test executables are excluded from the Actions diagnostics artifact, so this audit does not claim independent OS-loaded module observation. The successful native gate does not by itself qualify final distribution packages.

Windows job started17:54:50Z. `Check and test` ran17:55:10Z–18:38:48Z (**2618s,43m38s**) and returned success. Diagnostic upload finished18:38:50Z. The additional default-release/GUI-only feature step began then and was cancelled18:39:51Z; job completion18:39:54Z. The fleet CLI/GUI release build, resource/package checks and asset upload were skipped. Therefore no Windows distribution or complete release exists for this round. Linux's entire build/package job, including its actual Docker/glibc2.17 gate, succeeded separately.

## Minimal CI correction

The Windows job total budget changes45→90minutes, with a comment separating native verification from setup, release builds, resource checks and packaging. No step command, platform, toolchain, feature, permission, action pin, condition, test assertion or publication dependency changes. Linux remains45minutes; publish remains10minutes.

`scripts/verify.py` remains byte-for-byte unchanged: **2700s per test image** and **1200s per verification build phase**. All product Rust/Cargo bytes remain unchanged. Increasing the enclosing CI job allowance does not extend an individual test, the process-output observation limits or any fleet deadline. The next tag still runs all original checks and cannot publish unless both platform jobs succeed.

The existing34 verification/ABI/workflow tool tests are run on each platform for this configuration change. A separate exact-diff audit permits only the Windows job allowance and explanatory comment; the before-source archive and runner hash bind the unchanged inner limits. The final tool receipts are in the evidence root below. No product test rerun is attributed to this local one-line workflow adjustment; actual successor tagCI remains the full execution gate.

## Evidence

`artifacts/3dv0-main-development/preview6-job-budget-v1/` holds the original check annotations, job timelines, native audit, exact before-source archive and workflow tests. **773 preview.6 originals** were closed, hashed and independently re-read on3dv0. Archive SHA: `b97bd4d5751041d98d2e580ede86f3cd3415f779a3aaa89cf467a5ec2a6682f5`; annotation SHA: `63dc6b25a68e3e1aa02b2189ca384fc87c40f96f8fb14d35fad735743c348758`. Cross-audit independently recalculates both17-target totals and both default gates.

The original full-CI auditor still requires total workflow success. A separate scoped native auditor checks the explicit post-verification cancellation and labels it `PASS_NATIVE_GATES_RELEASE_JOB_CANCELLED`; it does not alter the workflow result or claim package success. Preview.6 and all earlier tags remain immutable. No production service or global machine configuration changes.
