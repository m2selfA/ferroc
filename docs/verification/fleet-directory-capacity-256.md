# Two-host fixed-manifest directory apply: 256 new jobs (#90)

The unchanged 281-input stock CLI (`a95930aa4e2590840c3741f3e3865c0179eda2aa4bb05effca79d88dba1425cb`) ran on 3dv0 native Linux and delta WSL2 over isolated SSH-forwarded loopback. The 17 target databases started at the [sealed 587-row mixed-directory state](fleet-directory-capacity-mixed.md). The two capacity-review groups had 9 and 8 partitions. Echo, Foxtrot, Golf and Hotel each executed one separately approved 64-file catalog. The advisory index was not an execution input; it was used to check each catalog against the reviewed plan and ordered file set. Each capacity report displayed two 32-file batches per participating partition, not two independently executed catalogs.

The fixture pinned the new path, size and SHA-256 of every file before seeding or transfer. The fixed synthetic manifest had 256 additions, 14,959,808 logical bytes and file sizes from 37 to 262,145 bytes. No overwrite was performed. The logical input budget was 16 MiB; both hosts had at least 1 GiB free in the test filesystem before and after the run. Free-space differences are filesystem observations, not attributable per-job usage. The controller checked a 900-second work budget at checkpoints; the measured work phase was 634.296 seconds and includes preparation, review, transfers and rescans before final cleanup/export. This check is not a hard wall-time deadline. The existing 30-second task budget and 120-second route TTL were unchanged.

All 256 new receipt pairs matched canonical JobSpec digests, both role events, full SQLite rows and the actual bytes at both endpoints. All 587 starting rows and previous target entries remained unchanged. The four active databases went from 20, 17, 17 and 21 rows to 84, 81, 81 and 85 rows, respectively, for 843 total rows across the 17 databases. No live stages remained. The 13 inactive partitions were unchanged. All 17 partitions had no selected files after rescan, and the four zero-file stock catalogs exited 0 without DATA connections. Database objects, binding records, main SQLite bytes and target-tree observations were unchanged across the zero-file operations.

| Networked role | Processes | Observed peak RSS (KiB) | Longest child elapsed (s) |
| --- | ---: | ---: | ---: |
| Source agent | 4 | 37,104 | 79.768 |
| Target agent | 4 | 37,436 | 84.047 |
| Relay | 4 | 160,900 | 102.196 |

The `wait4` records are per-child maxima for this run. Elapsed values include lifecycle and shutdown work, and the two maxima need not come from the same process. They are not memory limits or a throughput benchmark.

Controller audit and 3dv0 replay matched as parsed JSON. All 776 sealed originals were verified by SHA-256. Twelve native process receipts matched the stock image. The isolated processes and forwards exited, port 59539 was reusable and the existing agents retained their prior identities and loaded images. No product source changed.

Acceptance: `artifacts/3dv0-main-development/directory-capacity-25690-v1/acceptance-v1.json`, SHA-256 `97fa1d8164c00e088147e610ac215cba23e488ff6b25448af7e84aa626832f19`.

This qualifies the fixed 256-job synthetic run. It is not a 100,000-file network result, a real-dataset result, a deployment or a fresh full regression. Before another large run, size the real per-partition catalog sequence against both the 128-row journal cap and each catalog's time budget; measure the scan, review, execution and cleanup phases separately.
