# Multi-partition managed directory capacity review (#90)

`fleet-dir capacity-set --request FILE` reviews 1–16 existing partitions in one managed namespace. Run it locally on the target. Give `--allow-dir` for each selected target data directory and that partition's database parent, with no broader policy roots. The version-1 request uses absolute paths:

```json
{
  "version": 1,
  "namespace": "/scope",
  "partitions": [
    {
      "name": "alpha",
      "sourceObservation": "/review/alpha-source.ndjson",
      "targetObservation": "/review/alpha-target.ndjson",
      "constraints": "/review/alpha-constraints.json",
      "batchFiles": 32
    },
    {
      "name": "beta",
      "sourceObservation": "/review/beta-source.ndjson",
      "targetObservation": "/review/beta-target.ndjson",
      "constraints": "/review/beta-constraints.json"
    }
  ]
}
```

Target roots and database paths come from the namespace assignment; the request cannot override them. The reviewed target root must match its assigned partition, and target device labels must agree. The command rejects duplicate partitions, conflicting roots/objects, mismatched reviews, busy or invalid databases, and incomplete or indebted inventories without emitting partial JSON. A target device label comes from the imported observations and is not a network authentication claim.

The command checks each partition in request order and releases its fence before examining the next one. `observationScope` is `sequentialLocalPartitionReads`; this is not a cross-database snapshot. The single-partition batching rules and the 128-row cap are unchanged. Slots are never pooled. If any partition exceeds its observed capacity, the command exits 0, reports `exceedsObservedCapacity` and `shortfalls`, and clears every partition's batch list. In either result, `authorization`, `reservation`, and `applySupported` are false. No directory, partition, journal row, or grant is created. Incidental SQLite sidecars or existing native fence machinery are outside the logical-read-only claim.

## Verification

- Linux: 4 capacity-set, 6 capacity-plan, 10 scope and 6 directory-plan tests passed. Windows NTFS: 4, 6, 9 and 6 respectively. Each platform had one scope helper ignore. Strict Clippy, formatting, default build and explicit Windows MSVC compilation passed on the exact 279 inputs.
- The candidate Linux CLI (`67c11746...f95e9`) read the original 32-row Alpha and 128-row Beta fixture databases on delta. The no-change set fit. One new Beta file produced a one-slot shortfall, with no batches even though Alpha had spare slots. Pairing Beta with Alpha observations exited 1 with an empty stdout. Both main database files and native identities and both target file trees were unchanged; 3dv0 independently verified SQLite integrity, completed receipts, zero live stages, and exact byte equality to the previous sealed SQLite originals.
- Seven-file reversible patch; the 277-input recovery archive was independently read back (`backup-8705a777-89b6-48e5-b7c7-58b7f3977d21`). The 70 Linux/delta evidence files and 58 Windows originals were SHA-256 verified. Acceptance: `artifacts/3dv0-main-development/directory-capacity-set90-v1/integration-v1.json`, SHA-256 `d1971270e6103d168310baaacf4a0606328e6810f92b8f8f43d9bb9407aef8d1`.

Neither `capacity-set` nor `capacity-plan` creates executable catalogs or changes stock admission. Automatic assignment, orchestration, a 100000-file network run, real-data acceptance, full regression and deployment remain out of scope.
