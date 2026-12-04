# #80 closeout: cooperative stop and separately approved local disposal

**Completed for the supported operational contract; uncommitted and unreleased.** This is a closeout of the original task, not a new protocol or deployment qualification. The current working tree has242 Rust/Cargo inputs, SHA `93a37bc4dc4c50f48b8fb446f3e75cdf77ae7507a8420f1e12640782ef93a3f3`.

## What callers can rely on

Default `transfer_cancel` remains local cancellation. With explicit `cooperativeCancel` at both locally approved endpoints and a source MCP task owner, cancellation during DATA preserves the original worker for a bounded authenticated stop attempt. A successful `transfer_get` stop observation means the current authenticated peer declared it stopped and retained cleanup. Missing/failed confirmation stays unknown. It is not remote attestation or deletion permission.

Once FINISH has been selected, source code continues the original completion-receipt path. A concurrent cancel may still end in authenticated completion, or source uncertainty if the final ACK is lost; it cannot retract a committed target receipt or manufacture a peer-stopped claim. Local target cancellation before/after commit intent retains the existing conservative journal rules.

Cleanup is a **separate target-local operation** on an explicitly reviewed original object and actual residual content. The supported Windows named/unsealed received stage path uses schema14 disposal intent, original HANDLE identity and current length/SHA. Wrong approval, unknown outcome or unsupported record preserves debt. Remote Cancel does not construct that approval. Local completion does not claim a remote cleanup ACK or physical bytes reclaimed.

## Original task coverage

| Required boundary | Evidence and actual meaning |
| --- | --- |
| Before DATA and partial DATA | Current full execution includes real WS pre-DATA0/nonzero-slot and partialDATA tests. Configured stock and two-host cases demonstrate local task ownership, authentic stop and full retained debt. |
| Stop result missing or peer not enabled | Current WS and real stock negative controls leave source without peerStop, with target actual state recorded separately. No fabricated success. |
| Before intent / during hash | Current Linux full members `cancel_before_hash_cannot_create_intent` and `real_cancel_runs_at64k_without_db_held_across_full_hash`. These are local commit guards, not additional network Cancel messages after FINISH. |
| After intent | Current full members `cancel_after_sql_commit_settles_unknown_and_preserves_intent` and `cancellation_keeps_unknown_and_denies_observe_renew` preserve intent/debt and deny resurrection. |
| After observation / before final settlement | Three same242-source Windows supplemental native cases cover observation-history cancellation and cancellation before final commit; no final receipt or debt relief is invented. |
| Completed target / late cancel / lost final ACK | Real WS finalACK delivered/lost controls preserve target completed bytes/receipt/zero debt while source completes or stays unknown. Windows supplemental `late_cancel_keeps_completion_and_historical_ack_usable` preserves historical completion. |
| Recovery and checkpoint race | New242-source tests and64MiB stock restart/MCP chain:4→8MiB checkpoints, authenticated stop at10158080B, sourcegenerationInterrupted/targetCancelRequested, same stage/migration/full64MiB+slot; new-fence recovery/draft refuses after cancellation. |
| Explicit original-object cleanup | Native Windows target stock stop→wrongSHA refusal→correct independent local approval→schema14 Cancelled/debt0/no transferreceipt→replay refusal. Default/failed residuals remain. Original #148 identity/content/alternate-stream/uncertain-deletion guards remain unchanged. |
| Drain / permissions / failure | Existing native stop tests verify File closes before host Operation, SQLwriter/abort returns no false status, wrong/session/revoked/clock-semantic inputs reject. Task/Runtime tests verify cooperative user stop vs hard shutdown and no successor work after cancellation. |

Current full execution membership was independently selected from exact parent logs for17 relevant members; they are a subset of1254, not17 additional tests. The actual code's FINISH cutoff is explicitly reviewed: `run_source_with_stop` checks cancellation only while it still owns the SourceWindow, then calls original `finish_source` without opening another Cancel owner. No concurrent cleanup rights are introduced in that interval.

## Evidence separation

- Native238 predecessor: [peer-stop primitives](fleet-peer-stop-native.md), ledger `4a793e34…f59a67`.
- Configured241 batch: [MCP/stock cancellation](fleet-cooperative-cancel-mcp.md), ledger `68b2ac1e…7c0c452`.
- Fresh Linux→WSL2 two-host acceptance: [two-host cancellation](fleet-twohost-cooperative-cancel.md), ledger `fc9556c8…f6c58c51`.
- Native Windows target plus separately approved local disposal: [combined path](fleet-windows-stop-local-disposal.md), ledger `66658660…edbac58`.
- Current242 increment: [recovery/checkpoint cancellation](fleet-resume-cooperative-cancel.md), ledger `e907bfe4…208a0fde`; Linux17 targets1254/0/33, independent default1/0, docs7+101; Windows145/0/1 directed;718 closed originals with20 audit counterexamples.
- Closeout supplement: **3/0 Windows native** on the same PE `4c04a4a3af6ad648501e8cf91f6438f448cfbea1314420d52add853286380b7a`. Exact names, original HANDLE image/FILETIME and parent results checked;17 additional originals independently replayed on3dv0. The3 members do not overlap the145, so current directed total is148/0/1, **not full Windows qualification**. Original145 ledger and718-file archives remain unchanged.

All five prior ledgers were SHA-verified unchanged. Their then-current `task80Complete:false` fields remain historical; this separate closeout records final task status instead of rewriting those ledgers. Pre-closeout24-document snapshot preserves the previous living-doc hashes.

## Explicit limits

No claims of two-host resumed cancellation, native Windows source stock-cancel, Windows-stock resumed cancellation, publicTLS/GUI cancellation, current fullWindows/tag release, power-loss or physical reclamation. Linux existing-object removal remains #150; anonymous/sealed/commit/migrated/receipt/overwrite disposal stays unsupported where the original local maintenance contract refuses it. These limits do not make `remoteCleanupConfirmed:false` an error: no new confirmation layers are necessary to expose retained or unknown status accurately.

All executable test processes and forwards ended, service identity unchanged. Existing failed test/fixture/auditor rounds remain rejected. Managed backup registration was unconfirmed after tooltimeouts; the independently verified original241 source archive and reverse patch provide actual recovery bytes, without a managed-backup success claim. No commit, push, tag, production replacement or old preview.8 mutation.

Final closeout ledger `acceptance.json` SHA-256: `220080222cdc3ad998b3b53f74c636bd4a4935451ea1213ed0961cfc5f68c54f`.

Closeout originals: `artifacts/3dv0-main-development/cancel80-closeout-v1/`. Supplemental files remain under `resume-cancel80-v1/commit-supplement*`.
