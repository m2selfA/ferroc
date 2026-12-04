# Two-host managed directory scale and partial stop (#90)

## Stock transfer and zero rescans

On 3dv0 native Linux/XFS to delta Linux/WSL2 over isolated loopback SSH forwarding, the unchanged stock ELF `e677487e2bf50f9635e64e9bca018610f3f20044da9ab7074345571d6bacae79` (275 product inputs, manifest `4d60fed8994a042785a07184db1e48f4528d27bb8a69e8ea4ea06e95c0e73082`) settled 32 and 65 files in two explicitly bound target partitions. Each catalog ran through its stock source, target and relay processes. The same two databases returned zero files on offline stock rescans. Main SQLite bytes, full job rows, target tree and excluded payloads were unchanged during the rescans. The 97 historical SQL rows and receipts remained unchanged after the independent third partition was stopped.

## Source stop after a committed prefix

On the third partition, an independent 17-file catalog ran through the original stock transfer path. A source-host observer read the first `running` status with one settled file, verified the original image and process generation, and sent SIGINT. The source exited 1 after reporting `cancelled`, with one observed settlement (`131073` bytes) and `remoteCleanupConfirmed=false`. After target shutdown, the original SQLite and file matched that first receipt, with no next job row or target publication, no live stage, and zero byte/slot debt. This is an observed stop after the first settlement, not evidence that an already admitted second job can be cleaned up or that the target acknowledged cleanup. The target's own stop and relay exit were collected separately.

## Independent evidence

The controller and 3dv0 replayed the original source and target archives, recalculated catalog/job digests, and matched 98 distinct source/target receipt pairs with SQLite and actual file bytes. Two history mutation controls (missing or changed old row) were rejected. The first auditor expected the extracted archive to contain empty directories, but the fixture archive contains regular files only. Its rejected log was preserved; v2 uses original tree readbacks for directory facts and the original archives for payload, journal and receipt evidence. Three empty directories were separately rechecked on delta by native file identity and contents. No transfer was rerun for the corrected audit.

The post-run audit showed no candidate processes on either host, forwarding stopped, port 54537 rebound, and both preexisting agent generations retained the same PID, startup ticks, image path and SHA-256. All 357 sealed originals passed independent readback on 3dv0. Acceptance: `artifacts/3dv0-main-development/directory-twohost-stock90-v1/acceptance-scale-v1.json`.

This scope is synthetic 32/65-file network apply with bounded stop evidence in one topology. It does not change the 128-row per-database limit, qualify automatic partition assignment, public TLS, native Windows, 100000-file or production/EMPIAR apply, or deploy a build.
