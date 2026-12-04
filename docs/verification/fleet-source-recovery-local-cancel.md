# Bound recovery: local cancel intent persistence (#77)

For a recovery round using the explicit bound operation key (`resume-op-v1:<lineage>:<generation>`), explicit MCP cancellation (`transfer_cancel` by task or round) and cancelled bound worker exits now persist `cancelledLocally` under the existing fenced source task journal.

- If the bound generation has not yet entered `begin_recovery`, `record_local_cancel` reserves that generation directly as `cancelledLocally` after running the existing tail and same-DB identity checks (and closing any prior crashed `Started` generation as `Interrupted` in the same immediate transaction).
- If the bound generation is `Started`, `record_local_cancel` updates it to `cancelledLocally` with readback verification before commit.
- Once `cancelledLocally` is persisted, source history selection (`fleet-source-history`), MCP preflight (`check_recovery_start`), and `begin_recovery` all reject re-starting that generation or advancing to a successor generation in the same source DB, including after process restart / DB reopen.
- If the same active run subsequently receives an authenticated peer outcome before exiting, `finish_recovery` still allows upgrading `cancelledLocally` to `peerReportedStoppedRetained` or `peerReportedCompleted`. `Interrupted` never weakens `cancelledLocally`, and `record_local_cancel` never overwrites an already-completed, peer-stopped, interrupted, or cancelled row.
- Unbound manual recovery rounds cannot record `cancelledLocally` and keep their existing behavior.

`cancelledLocally` records local source intent only: it is not a peer stop observation, target receipt, or remote cleanup confirmation (`remoteCleanupConfirmed` stays `false`). Best-effort journal write failures or crashes before the cancel write commits are not guaranteed to be persisted. No new wire message, schema version, or automatic DATA reconnect was added.

## Verification

- Candidate v1 failed in `bound_mcp_recovery_cancel_before_handoff_persists_and_blocks_restart_after_reopen` due to a test fixture ownership bug (attempting to reopen the source DB fence before dropping `mcp` and `runtime`). Preserved in `linux-v1/` (exit 101; 29 passed / 1 failed / 1 ignored in `mcp_transfer`).
- Candidate v2 fixed only the fixture drop order. Linux and native cap00 Windows each passed **77 directed tests** (28 source journal, 30 MCP transfer + 1 existing helper ignored, 15 proposal, 4 source history CLI) with identical named members. Linux strict `fleet-core` Clippy, formatting, and default build checks exited 0.
- The 42 Windows v2 originals, test PE hash (`4295bcc35fee21600844ab6e909616f095a1096dcdabac73a1215660a1c7a5b9`), process handle receipts, enumerations, and parent logs were rechecked on 3dv0.
- After applying the five-file patch to the uncommitted 3dv0 development tree, all three new cases (`bound_local_cancel*` and `bound_mcp_recovery_cancel*`) passed again against the integrated tree.

Evidence root: `artifacts/3dv0-main-development/recovery-cancel-intent77-v1/`. 306-file candidate manifest SHA-256 `27fb80fa1fdf2e90d3f142120dbfb9f67beef1001464ee4e32475ee3cf1e4843`; reversible five-file patch `44df3d67ad12f8c98689e78c85eee80fa320837e74328c654a7b6f68fc039c46`. Managed preimage `backup-0ad5c77e-3ebb-401d-b097-0dc50ea3b8df` was read back against `a4c05f77bc15ff208f7b1647d0d914883a18bdd9b3e4744d3c2398249a1c5c79`. No full regression, commit, push, tag, or production deployment.
