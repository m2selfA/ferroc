# Stock directory scale baseline (#90)

## Observed on 3dv0

The unchanged 272-input product (`0e299143772dd0f4f36faa7055ada8ed98dcb84848af66455734dcca6f7d5f52`) used the already frozen Linux stock CLI (`d353c52f9f9dd9b0173ff1caee8fd5f69d4a8973753b4f0c148388b8e518de57`). Two disjoint private subtrees each used its own source/target scan, catalog, local confirmations and stock relay run. Both batches used the same target host DB. The fixture changed only the tested product's test harness, not its executable. This is same-host XFS/loopback with synthetic input, not a two-host or production data qualification.

- Batch A: 33 files, 33 SQLite rows. Batch B: 32 files, 65 rows, with all original A rows unchanged. Each batch created two missing directories, preserved its target-side excluded payload, and kept its approved empty directory empty.
- Independent re-scans for A and B each produced zero new members. Source and target exited 0, the held listener accepted no connection, and the target DB bytes did not change.
- One 3-byte source file was changed without changing length or mtime. The checksum plan selected exactly that file with its original pre-image; the resulting replacement added one historical receipt. All 65 earlier rows remained byte-identical at the SQL field level. The test asserts no live reservations and that the excluded subtree remains unchanged.
- The auditor independently recalculated the canonical catalog and 66 JobSpec digests; checked 132 role completion events, five original SQLite snapshots and 66 published payload copies (131268 transferred bytes total); and rejected four counterfactuals. Three transfer runs provided nine process-image receipts; the offline runs provided four additional child exit receipts. All 13 owned child PIDs were gone, the isolated loopback port was rebound, and the existing agent PID and executable path still matched. The 294.99 s duration is the whole multi-case debug test, not a bandwidth measurement.

The first harness build (private import path) and a later auditor launch (Git ignored a patch from the wrong directory) are kept separately. 187 preserved files were read back from `originals.sha256`. Acceptance: `artifacts/3dv0-main-development/directory-scale90-v1/acceptance-v1.json`, SHA-256 `225ffc1ebc2b4597b57f3cf0ea453f6bfd3f9213e4c7db16da2ac2086bef63d5`.

## Capacity bounds before scaling

`src/fleet/sync_plan.rs:15` caps one execution plan at 4096 files. Separately `src/fleet/job.rs:19` and `src/fleet/journal.rs:1006` count **all** job rows in one persistent target DB, including completed ones, and refuse new admission at 128 without evicting existing history. The same-source native capacity test passed: 128 admissions, next new admission rejected, old idempotent lookup remained valid. This test uses local journal admission; it is not a measurement of a 129th network file. The stock target additionally uses default inventory budgets of 4096 observed entries and 128 directories (`src/fleet/inventory.rs:30`). Scoping catalogs does not reset any of these budgets.

Next: verify the actual stock refusal boundary or an equally faithful stock replay, then qualify a bounded partition with disjoint local approval and retained target history. Do not clear job history, bypass unresolved stage obligations, or treat a new process as added capacity. 100000-file network apply, collected scale performance, cross-machine coverage, cancel after partial settlement at scale, and real EMPIAR acceptance remain separate and open.
