# Eight-partition stock directory continuation (#90)

3dv0 native Linux ran the source and relay, and delta WSL2 ran the target through isolated SSH-forwarded loopback. Both used the unchanged 279-input stock ELF `67c11746d1a2ba8f693e02cad02a29c3051e04460c659b1913882af5bf0f95e9`. The starting point was the sealed [four-partition run](fleet-directory-capacity-resource.md), with 65 completed jobs per original database.

The fixture verified the previous target tree, main SQLite bytes and binding before adding four new sibling partitions to the same namespace. Each new partition settled one file. A stock capacity review across all eight partitions reported 63 remaining slots and 63 selected files in each original database; it selected nothing in the new four. Each original database then settled those 63 files using its own catalog and local approvals without replacing the database or changing the binding. The final databases held 128, 128, 128, 128, 1, 1, 1 and 1 rows. This run did not attempt job 129 again.

The independent audit found 260 unchanged historical rows and verified 256 new receipt pairs against the two completion streams, SQLite and the actual source and target bytes. All 516 receipt IDs in the final rows were distinct. All eight repeat scans and zero-file catalogs produced no DATA work. They preserved the database objects, main SQLite bytes, full rows and target trees. The auditor rejected two cross-partition catalog substitutions; those are auditor checks, not new stock rejection probes.

## Observed Resources

Linux `wait4` collected 98 direct-child records. Maxima are per process and are not required to come from the same child; elapsed time includes startup and waiting for shutdown.

| Role | Children | Peak RSS (KiB) | Longest elapsed (s) |
| --- | ---: | ---: | ---: |
| Source agent | 8 | 36,480 | 81.532 |
| Target agent | 8 | 39,316 | 85.789 |
| Relay | 8 | 156,700 | 102.046 |
| Capacity-set CLI | 2 | 28,748 | 0.672 |
| Scan helper | 40 | 24,548 | 0.103 |
| Catalog draft CLI | 16 | 26,684 | 0.152 |
| Zero-file agent | 16 | 27,848 | 0.204 |

These are resource observations for this fixture and image, not system peaks, hard limits or throughput measurements. The new files totaled 549,240 logical payload bytes.

## Evidence And Next Scale Gate

The stock controller exited 0. The first auditor exited 1 when a module-level batch counter shadowed its integer encoder during canonical JobSpec recomputation. Its source and original traceback remain sealed; the corrected auditor used the same transfer archives and exited 0. The controller and 3dv0 replay agreed, and 3dv0 checked all 1,488 sealed originals by SHA-256. Owned test processes and forwards exited, the isolated port rebound, and the two existing agent generations and images were unchanged.

Acceptance: `artifacts/3dv0-main-development/directory-capacity-eight90-v1/acceptance-v1.json`. No product source changed, and no deployment or new full regression is implied.

At one durable job row per newly delivered file, 100,000 new files would require at least 782 initially empty 128-row databases if the current cap stays unchanged. With a 16-partition review limit this is at least 49 requests, even before counting any existing history or accounting for the real tree's layout. This is a static lower bound, not a recommended task layout or a time estimate. Next verify the 16/17-partition review boundary and how multiple groups preserve their manifests and histories before scaling the stock path further. The 100,000-file network and real-dataset gates stay open.
