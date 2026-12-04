# Source-local first-generation recovery review (#77)

`fleet-source-history` normally selects the next generation of a recorded source lineage. An operator can now separately review an explicit generation-one target proposal using an existing private source task DB:

```text
ferroc --allow-dir <source-state-root> --no-transfers fleet-source-history --db <absolute-existing-source.db> --lineage-id <explicit-uuid> --proposal <absolute-proposal.json> --bootstrap
```

`--bootstrap` requires `--proposal` and conflicts with `--selection`. Existing proposal digest, role, local path and canonical grant/checkpoint checks still apply. It requires generation one and checks the exact selected lineage in a read-only transaction under the original source fence. A missing/uninitialized DB, a held fence, a mismatched proposal or an already recorded lineage is rejected; there is no implicit fallback from ordinary history selection. The observation supports existing source schema 2 or 3 and never initializes or upgrades it. As with the existing observer, SQLite/fence sidecar bookkeeping may occur.

The output is `observationScope: localSourceRecoveryBootstrap`, `authority: false`, `bootstrap.historyRows: 0`, `bootstrap.nextGeneration: 1`, and the checked proposal binding. It says only that the specified lineage had no rows in this DB at observation time. It does not prove another lineage is absent, that the old job never ran, that either process is stopped, or that source/stage bytes are still current. It does not create a generation, approve either role, lend a fence, sign, connect or start DATA. Existing per-attempt checks, independent local approvals and BOTH recovery proofs still apply.

## Verification

Integrated into the uncommitted 3dv0 development tree. Candidate Rust/Cargo manifest (`306` files): `e2253e77e69bf5e77a73f6274e8573db6ba3c9e4f276d22f70173d3ee2a83441`. Exact four-file patch: `bd9dec4182369d9758a2f6706e64ea500b915a7c14354610094f9ceede645c67`. The managed four-file preimage `backup-901d8ee6-6143-491c-a408-9684f9b92be7` was read back with SHA-256 `b0f77353280e95e765e8de8355ab205cf707c935033645ad8740e48900c89f63`.

Linux and cap00 native Windows each passed 28 directed cases: proposal 9, source-history CLI handler 4, and source-task journal 15. Two new cases cover first generation, argument exclusivity, refusal to silently bootstrap, non-first generation, missing/uninitialized DB, held fence, and refusal after the existing writer records the generation. The test compares the real source DB bytes, original target row and stage bytes. Separate actual CLI help/mixed-flag refusal on both hosts, Linux strict `fleet-core` Clippy, format and no-default check passed. Windows raw enumerations, parent-member logs and binary digests were rechecked on 3dv0; 39 originals matched. Initial compilation failures and a zero-member filter were rejected separately.

After integration the exact bootstrap read-only/refusal smoke passed (1/0/0). The active input manifest, reverse patch, format check, and staged diff recheck matched.

Original evidence: `artifacts/3dv0-main-development/recovery-bootstrap77-v1/`. This is not full regression, a live multi-generation DATA recovery, cross-session idempotency, deadline-preserving reconnect or release qualification. The rest of #77 remains open.

The later [source journal write verification](fleet-source-recovery-atomic-write.md) strengthens the separate generation-consumption transaction; it does not change this read-only command.
