# Capacity review at the 16/17-partition boundary (#90)

The unchanged 279-input stock ELF `67c11746d1a2ba8f693e02cad02a29c3051e04460c659b1913882af5bf0f95e9` ran locally on delta WSL2 Linux. The fixture reused the original eight target databases from the [eight-partition stock continuation](fleet-directory-capacity-eight.md) rather than restoring copies. It verified their main SQLite and binding bytes against that run's sealed target archive before creating nine separate sibling partitions with initialized zero-row journals. The stock commands did not initialize those journals. Prior source observations were reused byte for byte; the target was rescanned locally. A synthetic single-file source observation gave each new partition one nonempty planning case, without transferring any files.

| Stock `capacity-set` input | Actual exit | Result |
| --- | ---: | --- |
| First 16 valid partitions | 0 | Complete 16-member advisory report |
| All 17 valid partitions | 1 | `invalid capacity set version or partition count`; empty stdout |
| Last 1 partition by itself | 0 | Complete advisory report for the partition omitted from the first group |
| Interleaved groups of 9 and 8 | 0 each | The same complete per-partition results as 16+1 |

Each successful request granted no authorization, reservation or apply capability. The per-partition results matched across groupings, including `planId`, observed rows, available slots and ordered batch paths. In particular, the 17th partition was valid on its own and in a different group. The four original full databases remained at 128 rows each, the other four original databases at one each, and all nine new databases at zero. Independent SQLite readback verified all 516 historical rows column-for-column against the predecessor, identical before/after main database bytes, binding bytes and original target-tree observations. The before/after identity records also agree; these are local sequential observations, not a cross-database transaction or snapshot.

The controller and 3dv0 replayed the same sealed delta archive and obtained identical parsed audit results. They independently recomputed 17 plan IDs from the canonical plan details and compared the input stream digests across 290 observed pages. Four auditor-only counterfactuals were rejected: an omitted member, an incorrect slot count, forged authorization, and partial output on the over-limit path. The exact 49 operation records and 288 original files were accounted for. The runner exited 0; no relay or DATA session was started. The delta agent's PID, start ticks and image remained unchanged. No product source was modified.

Acceptance: `artifacts/3dv0-main-development/directory-capacity-seventeen90-v1/acceptance-v1.json`, SHA-256 `553600c1e0e072ecc4a1f85765fb836fda88fef013aaaa98a52661e9bb488ebc`.

This qualifies offline capacity review grouping, not grouped execution, automatic partition assignment, cross-group atomicity, a 100,000-file network transfer or a production dataset. The next scale increment should make grouping reproducible with a review-only index that checks complete, nonoverlapping membership and binds each group's inputs and results, without converting advisory output into execution permission.
