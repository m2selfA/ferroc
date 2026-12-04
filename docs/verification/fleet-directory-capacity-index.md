# Offline capacity group index (#90)

`ferroc fleet-dir capacity-index --request FILE` indexes original `capacity-set` JSON reports and checks coverage against a caller-supplied partition list. It does not open the named namespace or a target database. Run it with the original absolute input paths available on the same path platform. A version-1 index request has this shape (replace the digest placeholders with trusted lowercase SHA-256 hex):

```json
{
  "version": 1,
  "namespace": "/scope",
  "expectedPartitions": ["alpha", "beta"],
  "groups": [
    {
      "request": "/archive/group-request.json",
      "requestSha256": "<request SHA-256>",
      "report": "/archive/group-report.stdout",
      "reportSha256": "<report SHA-256>"
    }
  ]
}
```

The index checks that each expected partition appears exactly once, all group requests identify the same namespace, each target root matches the partition's `data/<name>` assignment, and the target device label is consistent. It verifies both original file digests, rebuilds plans from the referenced observation streams and constraints, and reproduces the report's batch/shortfall logic and exact stock encoding. Keep the report's original compact JSON and final newline. The output binds each group to its original request and report digests and each member to its `planId`, both observation digests, and the digest of the constraints actually read. Reports or streams that cannot reproduce the same plan fail the whole command without partial index JSON. The parsed constraint values enter `planId`; the index records the exact constraints bytes read but does not claim an older report attested their whitespace.

This is an offline consistency check against caller-pinned artifacts, not provenance authentication, a namespace discovery tool, or a fresh capacity check. `observedRows` comes from the archived report. No index grants, reserves, creates work, or contains actionable batches. The output flags `authorization`, `reservation` and `applySupported` are always false. Limits are 64 groups, 16 partitions per group, 1,024 total listed members, 64 KiB per request, 64 MiB per report or observation stream, 16 KiB per constraints artifact, and 512 MiB cumulative artifact input. The cumulative input limit is not a heap or execution-time guarantee; the maximum group count was not exercised in this round.

## Verification

- Exact 281 Rust/Cargo inputs: Linux 6 index and 4 adjacent capacity-set tests passed; Windows NTFS 22 native tests passed, including the two groups above, 6 capacity-plan and 6 directory-plan cases. Strict Clippy, formatting and the default build check passed.
- The new CLI on delta read the original, unchanged `16+1` and `9+8` requests and report stdout from the [16/17-partition review](fleet-directory-capacity-seventeen.md). Both covered the same 17 partitions; all normalized member records matched and referenced 516 archived job rows. Missing coverage, repeated membership, a report digest mismatch, and a modified batch path in a re-pinned report each exited 1 with no stdout. The 17 database and binding objects and their bytes were unchanged across the probe. No new file transfer or deployment was involved.
- 3dv0 independently matched 34 member records and four group bindings against the predecessor's sealed artifacts, and read back the 28 delta originals and 58 native Windows originals. The reversible six-file patch was applied after the 279-input managed recovery point was verified. Acceptance: `artifacts/3dv0-main-development/directory-capacity-index90-v1/integration-v1.json`, SHA-256 `3c00e35963fa4adeb523eff2e7f9061cd5584f459dc84a1a8a26e6a2b58c3bd6`.

The next scale check should exercise many archived groups under the cumulative input limit before using the index for a larger stock test. No change to the stock apply path, no full regression, and no 100,000-file or real-dataset qualification are claimed.
