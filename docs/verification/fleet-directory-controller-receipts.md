# Test controller receipts and the next directory scale preflight (#90)

The original [512-job controller](fleet-directory-capacity-512.md) remains rejected. It recorded `OSError(22)` after its last per-catalog readback, without an outer exit code or traceback. The fault controls below were injected deliberately; none identifies the original failing operation. The previous 512 settlements and separate offline rescan remain the same evidence.

## Receipt supervisor

The isolated test helper is `artifacts/3dv0-main-development/directory-controller-receipts90-v1/controller_receipts.py`. Run a trusted synchronous fixture with `python -B controller_receipts.py run NEW_RECEIPT_DIR TIMEOUT_SECONDS FIXTURE.py [ARGS ...]`. The worker injects `RUN_RECEIPTS`. Use `RUN_RECEIPTS.phase(label)` around distinct operations, `failure(label, exc)` for an exception intercepted before cleanup, and `progress(message)` only for optional display. Run with a new receipt directory. The wrapper does not know the required product phases or validate the product result, which remain the calling fixture's responsibility.

Phase records and tracebacks are stored independently of stdout/stderr. The parent records the actual direct-child exit before deciding success. A zero OS exit is insufficient without the matching worker terminal receipt and complete, balanced phase records. A timeout records the actual direct-child termination status; this does not prove local descendants or remote transfer processes drained. The receipt store uses file fsync and exclusive publication on the tested filesystems; power-loss durability and disk-failure recovery were not qualified.

| Control | Windows and Linux wrapper outcome |
| --- | --- |
| Normal completion | Exit 0; complete receipts |
| Injected `EINVAL` in optional progress output | Exit 0; display failure trace preserved |
| Injected `EINVAL` in actual work | Exit 1; work failure trace preserved |
| Display failure followed by work failure | Exit 1; the display failure does not mask the work failure |
| Worker calls `os._exit(0)` before writing its terminal receipt | Exit 1; raw child exit remains 0 |
| Worker exceeds its timeout | Exit 124; preserved raw child exit -9 on Linux and 1 on Windows |

3dv0 also passed the stock `capacity-index --help` control. On delta, the wrapper ran the original stock `capacity-index` against the 17-member archived request and reproduced the previous output byte for byte. No DATA or relay was started. All 17 live database and binding object pairs matched the sealed snapshot before and after the probe; the production process identities were unchanged. The 281 Rust/Cargo inputs remained unchanged.

## Read-only capacity preflight

The 1,355-row baseline has 821 aggregate slots across separate databases. The static schedule uses 768 of those slots without pooling them: five empty databases each take 48 + 48 + 32 jobs, and four 96-row databases each take 32 jobs. It has 19 independent catalogs across three waves (368, 240 and 160 jobs), no catalog above 48 and no database above 128 rows. Its projected total is 2,123 rows. It rejects an over-capacity partition, a 49-job catalog and a late extra job after a partition reaches 128.

The schedule is advisory. It does not check dates, reserve slots or authorize execution. Before running it, pin fresh file manifests, check capacity against the live objects again, and budget the per-catalog and complete-run elapsed times separately. Existing 30-second task timeouts and 120-second route TTLs were not changed. The 768 jobs were not transferred.

Acceptance: `artifacts/3dv0-main-development/directory-controller-receipts90-v1/acceptance-v1.json`, SHA-256 `2c7dfe46248f3534a952382e102c45b0c5e90b7ae7a84f669f1b2c22da1fe06e`. 3dv0 re-read 83 Windows and 19 delta members; the main manifest has 110 entries. A first cross-platform comparison exited 5 due to jq scope; its correction compared the same original records. No product source change, deployment, new network scale qualification or real-data acceptance is claimed.
