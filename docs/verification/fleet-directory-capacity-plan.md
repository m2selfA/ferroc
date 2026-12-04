# Managed directory capacity planning (#90)

`fleet-dir capacity-plan` reviews one existing managed target partition. Run it on the target with the complete source and target observation streams, their checksum plan constraints, and the original namespace/partition/database pair. The local policy must allow exactly the target data directory and the database parent. Paths must be absolute.

```sh
ferroc --allow-dir /scope/data/beta --allow-dir /scope/state/beta \
  fleet-dir capacity-plan --source-observation /review/source.ndjson \
  --target-observation /review/target.ndjson --constraints /review/constraints.json \
  --namespace /scope --partition beta --db /scope/state/beta/host.db \
  --batch-files 32
```

The command imports and validates the two observations, then checks the original binding and opens a logically read-only connection under the existing native fence. It counts every journal row, not just unsettled jobs. `remainingSlots` is `128 - observedRows`. A batch boundary never returns a row slot to that database. Busy, uninitialized, invalid, or differently bound journals and incomplete or indebted inventories fail without producing a plan. This does not promise the absence of incidental SQLite sidecars or fence files.

- `fitsObservedCapacity`: the whole file set fits the observed slots; `batches` lists deterministic groups in checksum-plan order, capped by `--batch-files` (default 32, range 1–128). Zero files produce an empty batch list, including at capacity.
- `exceedsObservedCapacity`: the whole file set does not fit. The command exits 0 with an empty batch list, not a partial schedule.
- The `planId` is the underlying checksum review identifier, not a signed or reserved capacity claim. `plannedDirectories` is a count only. The command does not create directories, split a catalog for execution, or re-observe the entire filesystem. It emits `authorization`, `reservation`, and `applySupported` as `false`. Capacity can change after the read; stock admission remains authoritative.

## Evidence

Linux passed 6 new capacity cases, 10 scope cases and 6 plan cases. Windows NTFS ran the same 6 capacity cases, 9 scope cases and 6 plan cases. Each platform had one ordinary scope helper ignore. The exact 277 inputs passed formatting, strict Clippy, default build, and explicit MSVC compile checks.

On delta, the new Linux CLI (`7213b12a...d0429`) read the same Beta database used by the prior two-host 128/129 acceptance. At 128 rows the zero-file input fit, while the one-file input exceeded capacity; neither scheduled a batch. The main DB SHA-256, native device/inode/mode, and target file tree were unchanged. 3dv0 independently read the returned SQLite archive and found 128 completed rows with receipts, no live stage, and the same main-file bytes as the prior sealed snapshot. A first manifest included itself; the failure was preserved and only the seal was redone. The 17 delta originals and 49 Windows originals were checked on 3dv0.

The six-file patch was applied after verifying recovery point `backup-4c0734dd-b5a9-42c0-a094-8931aa2b0493`. Acceptance: `artifacts/3dv0-main-development/directory-capacity-plan90-v1/integration-v1.json` (`fbdb10887d9a391723d9558aef1a9661a84f42eec9422790e68bfe86d4a9cafe`). The exact source manifest is `a844bde03c9da939107e9e5b98f006e93f5b72c4e4c997412adc50ba0278f3fe`.

No stock admission change, automatic partition selection, deployment, full regression, or large-scale apply is claimed. A later multi-partition plan must retain each distinct binding and reject overlap rather than treat one partition's observed slots as another's.
