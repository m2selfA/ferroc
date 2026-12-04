# Four-partition stock directory apply and resource measurements (#90)

3dv0 native Linux ran the source and relay; delta WSL2 Linux ran the target via isolated loopback SSH forwarding. Both used the unchanged 279-input stock ELF `67c11746...f95e9`. Alpha, Beta, Gamma and Delta were four non-overlapping bound partitions, each with its own SQLite database, catalog, local approvals and relay approval. Each settled one 131,073-byte baseline file before `capacity-set` reviewed 64 additions per partition. The controller verified the catalog handoffs against the advisory report and executed the catalogs sequentially. No database pooled capacity or exceeded the 128-row cap.

The four catalogs settled 256 new files (9,088 logical payload bytes), leaving 65 rows in each database. All four preexisting rows were preserved column-for-column. The repeat scan and zero-file catalogs selected nothing, made no DATA transfers, and left the main databases and target trees unchanged. Independent replay bound 260 pairs of completion receipts, including the four baselines, to original SQLite rows, JobSpec digests and source/published bytes. Two altered handoffs and three invalid resource records were rejected by the auditor, not by new stock rejection probes.

## Observed Process Resources

Each of the 70 direct child records used Linux `wait4` to record maximum resident set size and CPU time, with monotonic elapsed time measured from launch to reaping. The table reports separate maxima; the RSS peak and longest elapsed time need not be from the same child. Elapsed time includes startup and any time spent waiting for shutdown.

| Role | Children | Max RSS (KiB) | Longest elapsed (s) |
| --- | ---: | ---: | ---: |
| Source agent | 8 | 35,064 | 68.553 |
| Target agent | 8 | 37,940 | 77.145 |
| Relay | 8 | 156,812 | 93.640 |
| Capacity-set CLI | 2 | 28,132 | 0.438 |
| Scan helper | 24 | 24,500 | 0.073 |
| Catalog draft CLI | 12 | 26,588 | 0.112 |
| Zero-file agent | 8 | 27,860 | 0.155 |

The relay RSS maximum was in `warm-alpha-relay`, a one-file baseline. These are per-process observations on the tested debug ELF, not host totals, hard bounds, per-byte costs or production throughput. The measured small files do not exercise large-payload behavior. Direct-child timeout, nonzero exit and natural success had separate controls before the run.

## Provenance And Limits

The first fixture round exited 1 before registering any transfer process: Git skipped the auxiliary patch from a nested directory, leaving a three-partition argument check in the built helper. It was not a product failure. The v2 auxiliary source used its own Git root; both hosts ran the rebuilt helper to prove actual four-partition initialization before running the unchanged product. Original v1 and v2 artifacts are separate. The controller and 3dv0 audit outputs agree as parsed JSON; all 1,060 sealed originals match their SHA-256 digests. V2 test processes and forwards exited, port 59539 could be rebound on both hosts, and the existing two agents retained their process generations and images.

Acceptance ledger: `artifacts/3dv0-main-development/directory-capacity-resource90-v1/acceptance-v2.json`. This qualifies 256 additions and zero-transfer repeats in the named topology. Automatic allocation, cross-database atomicity, public TLS, full regression, a production dataset and 100,000-file network verification remain separate. No product source or running service changed.
