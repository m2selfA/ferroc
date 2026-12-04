# Bound multi-generation recovery end-to-end verification (#77)

This verification exercises the complete #77 bound recovery chain on unmodified stock CLI processes built from the current 306-file 3dv0 development tree (`27fb80fa1fdf2e90d3f142120dbfb9f67beef1001464ee4e32475ee3cf1e4843`, CLI SHA-256 `8e1ee34284be68c17f813afe0e5cf6a47f30629f427eab93388b7927d8485030`):

1. **Initial fresh 64 MiB transfer** with retained checkpoints (`4 MiB`) is frozen via `SIGSTOP` and terminated via `SIGKILL` after persisting a 4 MiB checkpoint.
2. **Generation 1 (`--retain-job-deadline --bind-recovery-operation` + `--bootstrap`)**:
   - Target `fleet-inventory --recovery-draft ... --propose-next --retain-job-deadline --bind-recovery-operation` generates an unsigned proposal preserving the exact original `deadlineMs` (`1796265005295`) and binding `idempotencyKey = resume-op-v1:<lineage>:1`.
   - `fleet-source-history --proposal ... --bootstrap` refuses an uninitialized 0-byte source DB without mutating it (exit 1) and accepts an empty schema-2 source DB without modifying its bytes (exit 0, `authority: false`).
   - Source, target, and relay each receive explicit local approvals; MCP `send_file` drives generation 1 until a new 8 MiB checkpoint is persisted, then processes are stopped (`SIGKILL`).
3. **Generation 2 (`fleet-source-history --selection` + `--proposal`)**:
   - Source read-only CLI selects `nextGeneration = 2` and checks the new bound proposal (`resume-op-v1:<lineage>:2`, same original `deadlineMs`).
   - MCP `send_file` drives generation 2 until a 12 MiB checkpoint is persisted, then processes are stopped (`SIGKILL`).
   - Cross-session idempotency controls: re-submitting spent generation 2's proposal to `fleet-source-history --proposal` is rejected (`source selection job is not the recorded head`, exit 1); re-running `--bootstrap` with generation 1's proposal on the populated source DB is rejected (`lineage already recorded`, exit 1).
4. **Generation 3 (settlement)**:
   - Source read-only CLI selects `nextGeneration = 3` and validates the bound proposal (`resume-op-v1:<lineage>:3`, same original `deadlineMs`).
   - MCP `send_file` encodes only the remaining suffix (`54,525,952 = 67,108,864 - 12,582,912` bytes) and settles.
   - Source completion event, target completion event, MCP current/history snapshots, target SQLite schema-13 row receipt, and published destination file SHA-256 (`f947b3922962fcfab850a6b1e11e4a6b6bbf638000d3141599593c1614674c9d`) all match; live debt is `0` bytes / `0` slots; all 3 migrated origin rows (`version = 10`) and 3 source recovery rows (`interrupted`, `interrupted`, `peerReportedCompleted`) are preserved under the original `deadlineMs`.
   - Post-completion `fleet-source-history` rejects any fourth generation (`already completed`, exit 1) without altering the source DB.

## Preserved Failure Rounds

- `run-v1` (rejected): fixture asserted `"not the next recorded generation"` on the generation-2 replay control, whereas the product rejected it earlier with `"source selection job is not the recorded head"`. Preserved unmodified in `run-v1/`; `run-v2` updated only that fixture assertion.
- `audit-v2` (rejected): direct `sqlite3 -readonly` read of the live WAL-mode source DB updated the `-shm` index file (main DB and WAL hashes remained unchanged). Preserved in `audit-v2/`; `audit-v3` copied DB/WAL/SHM to an isolated snapshot directory and confirmed all originals unchanged.

## Scope and Boundaries

- **Verified**: Linux single-host loopback 64 MiB 3-generation bound recovery using stock CLI processes (15 child processes, all exited, same binary SHA-256), plus the separate previously merged increments for `--bootstrap`, atomic source journal writes, same-DB cross-lineage reuse refusal, `--retain-job-deadline`, `--bind-recovery-operation`, `peerReportedStoppedRetained` (64 MiB stock cancel run), and `cancelledLocally` (dual-platform directed tests).
- **Not claimed**: automatic unattended approval or unattended automatic DATA reconnect (each generation still requires explicit local operator approval and fresh bilateral recovery proofs), Windows 3-generation stock restart for the new bound flags, anonymous-stage recovery, power-loss guarantees, full unfiltered regression on this tree, or release/production deployment.

Evidence root: `artifacts/3dv0-main-development/recovery-bound-e2e77-v1/`. Acceptance ledger: `artifacts/3dv0-main-development/recovery-bound-e2e77-v1/acceptance.json`.
