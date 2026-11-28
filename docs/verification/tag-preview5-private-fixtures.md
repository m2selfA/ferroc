# Preview.4 private-object fixture failures and preview.5 correction

Actual tag `v0.1.0-preview.4`, commit `02e37d57849c3fac37f3c379d7150b613718eeae`, run [46159795212](https://github.com/m2selfA/ferroc/actions/runs/46159795212) passed Linux, including Docker/glibc 2.17 verification. Windows ran all 17 test images: **1285 passed, 5 failed, 44 ignored**. Its library returned natural exit101 in2040.89s, **1220/5/42**, below the existing2700s budget. Publication was skipped. The native relay readiness case from preview.4 and the earlier default-stack case passed in this actual round. The rejected CI archive contains728 originals, SHA `30efce7a4b5ea23e42423b57d928142838da3fd9fb39c277221bf104e54d2c73`, independently read back on3dv0.

The five failures were the source request crash-commit and copied-database identity cases, and three preflight positive cases (existing private parent, declared missing child directories, and parent HANDLE rename refusal). Source DB copies used `std::fs::copy`; positive subdirectories used `fs::create_dir`. Those calls did not establish the explicit current-user owner required by the product. Elevated local controls reported default owner SID `S-1-5-32-544` (Administrators); all five original cases reproduced the same owner/ACL rejection with the original Rust1.98 debug image. The crash parent's `Disconnected` was accompanied by its child's explicit owner/ACL rejection, not an inferred timeout cause.

Only fixture construction changes:

- In `source_request_journal.rs`'s existing `cfg(test)` module, copy bytes into a fresh `new_private` file and sync it. The copied database remains a new file object; the original `object changed` negative assertion remains required.
- In `target_preflight_tests.rs`, create the three positive `sub` directories with existing `make_directory`. Deliberately wrong/non-private inputs and all original assertions remain intact.

No product permission policy, journal mutation logic, timeout, thread-stack size, original file identity, receipt or debt check changes. Exact source SHA256 values are `ff88667494f4c45521d618268f66c6c2a0af5d8bad55cba13480c61868c4a93e` for source_request_journal and `7163a749294e9213e2ae4d0fdd47810cb4487dd6aa57fed8d8c52502f0600701` for target_preflight_tests.

## Directed validation

Windows uses native Rust1.98 debug/default stack. The corrected PE was built in an initially empty, dedicated target directory; Cargo reports `fresh=false`, its root source path matches the candidate, and its SHA `4b38e942911f60b71fdbc0bf54000ab63628d790ef0d6299b1abeaf58fe6958d` differs from baseline `fb29e352b2a4755aac82d56192a277669c7ba45853299ef60d1dfeb630990413`. Same-process original HANDLE image/creation-time capture before ResumeThread binds elevated executions.

| Group | Ordinary passed/failed/ignored | Elevated passed/failed/ignored |
| --- | --- | --- |
| Source task journal | 26/0/1 | 26/0/1 |
| Target preflight | 21/0/2 | 21/0/2 |
| Identity | 22/0/1 | 22/0/1 |
| Host creator | 15/0/0 | 15/0/0 |
| Inventory | 24/0/1 | 24/0/1 |
| Total per context | **108/0/5** | **108/0/5** |

These are108 unique cases executed in two contexts, not216 unique cases. Strict Windows Clippy and format gates pass. Linux separately compiled the actual candidate and passed source26/0/1, native preflight14/0/0, identity19/0/1 (**59/0/2**); strict Clippy/format pass. The controller independently replayed20 Linux original records and the same two source hashes. The actual ELF was separately retained as `d683587caa97e566ee45ba100d266501f357d3679091d17d51d5cc313c909f07`.

## Retained rejected evidence

The first Windows candidate build reused a shared target directory and Cargo returned the old baseline image with `fresh=true`. Identical PE SHA and old panic line numbers revealed the error. Its ordinary108 passes and candidate-labelled elevated24/2/1 do **not** qualify the correction; their original logs remain. Five baseline elevated failures retain valid provenance. The new independent-target run repeated only candidate validation, not the baseline reds.

The first Linux preflight filter addressed the Windows-only `tests` module and executed0 cases; it is invalid evidence despite exit0. The real Linux `linux_tests` module subsequently executed14 cases. An intermediate UAC request was cancelled, creating no elevated process and executing0 corrected tests. The user then requested continuation and accepted a new UAC request; the same frozen PE completed all five groups. The original cancelled launch files are not overwritten. A delayed `cargo fmt` eventually exited0 naturally; same-version direct formatting controls do not retroactively attribute its latency.

Evidence root: `artifacts/3dv0-main-development/preview4-acl-v1/`. Final255 closed originals, including actual old/new PEs and every rejected round above, were hashed and independently replayed on3dv0. Archive SHA `ff2cb7760dce7d0b09ab34ebeecd81755e6d0c38be8ffe9e9646103faefda2a2`; acceptance SHA `460c70ca998ea0c996239763f098a4e2ced2a682e1b4234b867941e445f1995d`. Earlier193-file partial/cancelled archive stays separate and immutable.

This qualifies the bounded fixture correction. It does not convert preview.4 into a pass or substitute for the next full tagCI and final release-package checks. All earlier tags remain immutable; no production service or persistent OS security configuration was changed.
