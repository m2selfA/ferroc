# Two-host fixed-manifest directory apply: 512 settlements with a separate rescan (#90)

The unchanged 281-input stock CLI (`a95930aa4e2590840c3741f3e3865c0179eda2aa4bb05effca79d88dba1425cb`) ran on 3dv0 native Linux and delta WSL2 over isolated SSH-forwarded loopback. The 17 databases started at the [sealed 843-row state](fleet-directory-capacity-256.md). In two review groups (9 and 8 partitions), wave A settled 320 jobs in eight independent catalogs, and wave B settled 192 jobs in four further catalogs, after a new scan and review. Indexes were advisory and were not used as execution credentials. Each stock transfer used its own local confirmations and relay approval.

The audit matched all 512 source/target receipt pairs, canonical job digests, SQLite rows and actual source/target bytes to a fixed synthetic add-only manifest with 29,919,616 logical bytes. The 843 original rows remained unchanged; the first wave's rows also survived the second wave. The four repeated partitions retained their native database and binding objects and went from 0 to 48 to 96 rows. Total rows were 843, 1,163 and 1,355. Nine inactive partitions were unchanged. No live stages remained.

## Separate verdicts

- The original controller recorded `OSError(22, 'Invalid argument')` after the final catalog's database and tree readbacks and before its next aggregate snapshot. Its stdout/stderr were empty; the outer launcher exit code and traceback were not retained. The exact failing operation and root cause are not established. This orchestration run remains **rejected**. Original agent and relay records independently establish the 12 catalog completions with 36 image-bound process exits.
- A separate zero-file check first verified live database bytes, objects and trees against the original final per-catalog readbacks, or against the unchanged starting snapshot for inactive partitions. It exited 0. All 17 partitions returned zero selected files, and eight stock zero-file catalogs completed without DATA connections. The fixture forbade starting networked children, and no test relay or tunnel was started. The 17 database bindings, main SQLite bytes and target trees were unchanged across the check. No files were retransmitted.

## Timing observations

| Measured phase | Original run (s) | Separate zero-file check (s) |
| --- | ---: | ---: |
| Scans, source and target RPCs summed | 58.388 | 32.612 |
| Capacity review and index | 10.720 | 10.015 |
| Catalog execution, including lifecycle and observations | 1,000.080 | 43.755 |
| Process and forwarding cleanup | 2.488 | 2.642 |
| Archive export | 6.248 | 13.177 |

Original elapsed time through the last successful readback was 1,239.506 s, not a successful end-to-end timing. The separate offline work phase was 223.351 s before cleanup and export. Phase durations are controller observations with RPC and supervision overhead. Per-process wait4 maximum RSS was 36,780 KiB for source, 39,532 KiB for target and 160,828 KiB for relay. These are not resource bounds or throughput measurements. The 30-second task timeout and 120-second route TTL were unchanged; the 1,500-second work checkpoint was not a hard wall-clock deadline.

Controller and 3dv0 audits agreed after SHA-256 readback of all 1,780 sealed originals. Both rounds' cleanup receipts showed no test candidate processes left, and the production agent generations and images were unchanged. No product source changed.

Acceptance: `artifacts/3dv0-main-development/directory-capacity-51290-v1/acceptance-v1.json`.

This qualifies the observed stock settlements and the independently executed offline check, not a pass for the original orchestration, a release, a production dataset or a 100,000-file network run. Before the next scale increment, record phase, traceback and exit receipts independently of progress output, and preflight a partition schedule against the remaining per-database slots.
