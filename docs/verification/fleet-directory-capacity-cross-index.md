# Two-host stock execution from separate indexed capacity groups (#90)

The unchanged 281-input CLI (`a95930aa4e2590840c3741f3e3865c0179eda2aa4bb05effca79d88dba1425cb`) ran on 3dv0 native Linux and delta WSL2. The source and relay ran on 3dv0, with the target reached over isolated SSH-forwarded loopback. The fixture reused the 17 original databases from the [16/17-partition capacity review](fleet-directory-capacity-seventeen.md). Fresh observations from both hosts fed stock `capacity-set` requests in groups of 16 and 1. `capacity-index` verified their archived membership and digests. The index was never passed to the execution path: Echo from the first group and Hotel from the second each used a separate catalog, independent source/target confirmations and separate local relay approval.

| Phase | Echo added | Hotel added | Target journal rows (17 databases) |
| --- | ---: | ---: | ---: |
| Sealed starting state | 0 | 0 | 516 |
| Rejected first run, actual settlement | 1 | 0 | 517 |
| Successful continuation | 2 | 4 | 523 |
| Rescan and two zero-file catalogs | 0 | 0 | 523 |

The first controller failed because its fixture's local `state` variable shadowed a process-status function. Cleanup stopped the source (exit -9); the target exited 1. Echo already had one authenticated 131,073-byte settlement. Read-only SQL, both end events and the published file verified the settlement before any continuation. The corrected run used that exact database as its starting point, re-observed the remaining paths, and did not retransmit the completed file. It executed only the other two Echo files and four Hotel files. All 516 original rows and the first run's completed row remained identical. The other 15 databases and target trees did not change.

The final two capacity reports covered all 17 partitions and selected zero files. Echo and Hotel also executed separate zero-file stock catalogs without connecting for DATA. The 17 database objects, binding records, main SQLite bytes and target tree observations matched before/after these zero-file operations. The independent audit checked 34 member digest records, seven receipt pairs, actual source/target bytes (983,055 bytes total), full SQL rows, and the six native agent/relay process records from the continuation.

The controller and 3dv0 replay matched from 314 SHA-256-verified originals. The first remote replay failed because its launcher passed a relative path to Python's `as_uri`; the same sealed auditor passed with absolute paths. Both the rejected fixture run and the replay error remain recorded. The isolated processes and forwards exited, port 59539 was reusable, and existing agent generations and images were unchanged.

Acceptance: `artifacts/3dv0-main-development/directory-capacity-cross-index90-v1/acceptance-v2.json`, SHA-256 `050ac1290f51b8c52ccc6db7cc5433853d683446159c09b3c1105ea056d57494`.

The test exercises two independently approved catalogs in different review groups, not joint execution or cross-group atomicity. It does not imply throughput, 100,000 files over the network, a production dataset, public TLS, deployment, or a fresh full regression. No product source changed.
