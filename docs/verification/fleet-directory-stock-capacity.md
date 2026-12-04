# Stock directory journal capacity (#90)

## Same-database stock boundary

On 3dv0 XFS, the existing 272-input stock CLI (`d353c52f...8de57`) settled 128 distinct files into one target database using four 32-file catalogs with non-overlapping subtrees. The fixture used real stock source, target and relay processes over loopback with isolated local approvals. It changed no product code. After each batch the earlier SQLite rows were identical, including body, revision, job identity and indexed digests. All 128 source/target receipt pairs matched their canonical JobSpecs, SQLite receipts and published payload hashes. The full debug fixture took 448.39 s across all cases; this is not a throughput result.

The separately approved 129th job acquired a DATA ticket and reached the target transfer entry. The target reported a complete inventory with zero debt, then exited 1 with `directory target did not settle its active member`; the source exited 1 with `blocked` and zero files settled for that catalog. Neither emitted a completion receipt. There was no new database row, stage or destination file. The entire 128-row table was unchanged.

Stock directory stderr does not propagate the underlying capacity error. After both agents and the relay exited, a separate local `FleetHost::admit` control used the same DB and the same JobSpec under the native fence. It returned `journal capacity exhausted; no automatic receipt eviction`. A third readback confirmed the same 128 rows. This control corroborates the cause; it is not a stock wire error or an extra network attempt. The relevant admission count is in `src/fleet/journal.rs:1006`; the stock generic error is in `src/directory_target_session.rs:47`.

## Evidence and remaining scope

The audit independently re-encoded each catalog and canonical JobSpec, checked six SQLite snapshots and 256 role completion events, and rejected six counterfactuals. All 250 files named in the originals manifest passed hash readback. All 15 child PIDs and the runner exited, the loopback port could be bound again, and the existing agent's PID and executable path remained present. Sealed acceptance: `artifacts/3dv0-main-development/directory-capacity-stock90-v1/acceptance-v1.json`, SHA-256 `402a69c8b4726c95b7b3c89a8c63a60ff73cacc867cb9518899f3f7a577d42c1`.

Splitting catalogs alone does not increase a target database's capacity. Next, qualify explicit disjoint target database scopes with retained receipts and prove that an existing unresolved stage cannot be bypassed by changing database scope. This run does not qualify database partitioning, two-host transfers, 100000-file apply, production data, or a release. The earlier 33+32/zero/replacement verification remains an independent baseline.
