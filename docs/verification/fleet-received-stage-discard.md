# Durable disposal of Windows received-stage residue — #148 schema14

**Integrated in the uncommitted worktree; not released.** This increment supports Windows unsealed v4 named receiving residues through a durable local disposal intent. It preserves received progress and checkpoint history and never converts a receiving row into v3 absence history. Preview.8 remains unchanged.

## Operation and persistent states

`--discard-received-stage` requires explicit stopped owner, reviewed revision, job digest, original FileID and current stage bytes/SHA. Only named, bound, single-link, no-clobber allocations without a seal, commit/receipt or migration history qualify. Content must be0..=1GiB and within reservation; only the default stream is accepted. Existing writers, substituted files, wrong content/identity or present targets refuse.

The current original File is fully verified before an IMMEDIATE/CAS transaction writes schema14 and boxed DisposalIntent. Same-transaction rereading checks the entire row and schema, rejecting SQLite RAISE(IGNORE), trigger rewrites and downgrade attempts. The pending row uses version14/CancelRequested, retains the full original live allocation/byte-slot debt and preserves received/checkpoint. The intent binds originalowner/revision/jobdigest/allocation and exact approved content.

After the intent COMMIT, the original retained File is rehashed and revalidated before original-handle FileDispositionInfo. The existing DELETE/shareREAD and no alternate-stream protection are reused. Fresh same-fence DB/parent/path absence and an absent destination are required before a separate transaction records Cancelled and removes the live allocation. Disposal-origin and completionowner/revision survive. This is not a Receipt or AbsenceRelease. SQL failure, reader-delayed removal, replacement or target appearance leaves pending intent/full debt.

After process exit, continuation is explicit: select the current owner/revision and the same intent/FileID/bytes/SHA. If the object exists, the command revalidates and attempts disposition. If missing, separate `--confirm-disposal-absence` requires that persisted intent and a new fresh observation. It does not infer approval from an arbitrary missing path. It does not auto-retry or bulk-recover unrelated rows. Generic recovery and ordinary mutation skip/refuse disposal rows; selected retained recovery also refuses, while existing migration/readback phase gates reject version14 CancelRequested/Cancelled.

The original v3 absence predicate, fence, identity checks, actual receiving/publication/settlement implementations and source task journal remain unchanged. Twelve existing target-journal schema update statements preserve14, independently executed in both Rust tests and Python SQLite audit. Old readers reject14 at entry. Validation reconstructs a temporary original v4 description solely to check original progress/checkpoint invariants, never to create a lease or IO owner.

## Verified results and exact sources

| Evidence | Result |
| --- | --- |
| Linux full, Rust1.100.0 native, v3 source | 17 targets **1216/0/32**; independent default **1/0**; docs **7+99** |
| Linux original audit | 269 verifier inputs including234 Rust/Cargo;20 actualELFs,64 raw exit receipts,477 original files cross-replayed on controller |
| Windows final v4 directed runtime | **142 unique passed**; Linux Rust1.100 xwin-built PE executed natively on Windows |
| Windows original audit | 88 originals cross-replayed on3dv0;9 forged-record controls rejected |
| Linux audit controls |5 altered-parent-log controls rejected |

The Windows groups were disposalSQL8/0/1ignored, physical-disposal8/0/2, realAEADreceiver1/0, legacyempty/content27/0/2, plan13/0/1, inventory8/0, release6/0, journal18/0/1, checkpoint25/0/1, reconciliation24/0/2, plus explicit received/content/empty CLI and archived-reader cases1/0 each. Explicitly executed ignored cases are counted once; helper ignores and nested child summaries are never added as passes. Cross-target strict Clippy passed. Linux directed SQL8/release7/journal18/inventory8/plan15/checkpoint27/resume42, default build and explicit MSVC check also passed before full verification.

Original Linux v3 manifest: `5c793ec7e882aeb1281d3b18c731d00431ab763c2df821460e4e7fb4a3ffc2df`; source archive `2e8485a7b53d39e6b3759f81dc37ddae67a0124c2855358a90919502ccf21a05`. Final v4 manifest: `de5146f3ab9cd1a851076024beae7d8c4d05639d03fd32ff0f63fe3efda3aa9b`; archive `8478922a58dcb1737948e296a8a1cdcef31f1127073f2de11b4a977a84fcacf6`. The sole difference is the Windows-only test readback helper described below. Production Rust and every Linux-compiled source byte are unchanged; the Linux full result remains labelled v3 and is not rewritten as an execution of a new source snapshot. Final integrated234 Rust/Cargo bytes exactly match v4, with reversible patches back to the preceding dirty230-input baseline.

## Actual filesystem, DATA and process checks

Native object tests cover0/3/131073/8MiB, explicit continuations after intent and deletion, wrongSHA/ADS before intent, substitution/target appearance after deletion, SQL writer fast refusal, final SQL abort and replay. Received counts and absence of a target Receipt are asserted. A separate fixture uses actual authenticated HostReceiver DATA and retained-checkpoint capture at0/3/131073B before dropping the receiver and closing the host. Disposal preserves the exact received/checkpoint/origin history and zeroes only live debt.

Two independent child processes exit23 without Rust unwinding at distinct seams: after intent COMMIT and after actual handle deletion. The new owner reopens the persistent same DB, observes full debt and the expected file presence/absence, then explicitly continues that intent to cancellation. Actual final child PIDs501512 and357556 are in original logs. These are process-exit fixtures, not power-loss or physical-media fault qualification.

The same-source CLI disposes131073B, returns Cancelled, retains received131073 and the full disposal-origin record, with zero recorded bytes/slots, `hasReceipt:false`, `remoteCleanupConfirmed:false`, `physicalBytesReclaimed:null`; replay refuses. Its approved SHA is independently recomputed as `02bea565a35f177fd8fab0d67196733ae5e4f4f426a78a72fca910fe273c4e38`. Existing v3 empty/content CLI paths also pass. Native test PE SHA `257b0faca021dc4c2d2faa410a63c15b52c7c425b3d3dda99e46013a96060d89`; CLI SHA `cfc08542fb7fd0802b8683b994952229e283fa59b3361ba8c59f246fd6ef75d9`. Cargo image/source mappings and file hashes bind execution; no independent OS-loaded module capture is claimed for this increment.

Actual published preview8 Linux ELF `9ba5df3500a9e990d73d7b949b2b4cfe1fb5c8ea77d77042b249396e102ef161` accepts old metadata then refuses14 with `unsupported/ambiguous fleet journal schema version`, preserving the selected row. Its original package SHA is `4e03641632df8da8545771e56f35ec2ed159a1cfeeab9be94af1fa72092d91af`. The Windows actual prior schema13 CLI `f76e576e5561e9e40b2295bd129d4c11babd31439c3df4dc329aa5a2b176ebf4` passes the same old/new refusal control.

## Preserved failures and corrections

- Initial compilation failed E0624 because validation in the child module was not visible to its parent. Fixed with parent-only visibility; no tests executed in that rejected round.
- Native Windows Rust1.98 build reached the original1200s budget at1200.33s; zero product tests executed, and original Cargo/rustc processes exited. WCT observed only an internal thread wait, not a proven root cause. The first WCT observer's manually calculated FILETIME was off one day and rejected before querying; v2 computed exact100ns from the original UTC creation record.17 originals retained, archive `70a3e55f2890d20b91d424528722d481761412083ae56ac5d6aaa0c36b1427b2`.
- First cross-built PE ran on Windows: SQLgroup passed, physicalgroup **7/1/2**. The failed test used `db.journal()` for readback while its own writer remained active. Product fast-refusal/file-preservation had passed, but the helper attempted a new write transaction and got `database is locked`; later tail groups had not run.20 originals retained, archive `f886c0a53f1a4ddb20a3821a4e1105a7080476f7e3f08182a15ea978f14d6f2b`.
- V4 changes only that Windows test helper to `existing_fenced`, replacing timeout resetting with an assertion that1357ms was restored. Original2s deadline and all row/file assertions stay. The corrected complete Windows directed matrix passed. This does not turn the old native1.98 build into a pass.
- Tool-only rejects occurred before intended writes: misplaced payload, nonunique edit anchor, and final patch JSON truncated by the50KB SSH read limit. The last was verified to have changed no canonical files before splitting metadata into bounded per-file reads. A read-only path query also named a nonexistent diagnostic file; no source was changed by it. No rejection is counted as a product test pass.

## Evidence and scope

Root: `artifacts/3dv0-main-development/discard-received148-v1/`. Linux477-original archive SHA `903424f78e972ce7e463a4943a41b17890121027f68395f68f955d05205e2332`; manifest `9b63d3e4e849cf2fbc7a58cdaf8c7a031eec2b7b0ad197ab1f204f5829be649a`. Windows88-original archive `d0d9de37f6dc2abaae20b2a6ca3cca58a13d5522af617eb983668ee560bf3355`; acceptance `cb997fcc8e5868da9b1af726ac318de0ccff5a6c107dac524acadadba3f026da`. Total565 original files passed bidirectional hashing and independent recount. Historical failure originals are additional, separately retained. Final joint ledger `acceptance-v4.json` SHA-256: `dcad845ee0b44f13fe5dc57524ecdd0c5a43d74827aff7520a4b0f0c3a8bfa81`; summary manifest: `3bd78b7062a61582cc5935b0c39818d7bf328467f57ccb77220f3a9beb9a3df0`. Both platforms had zero owned test processes at closeout.

[Operator procedure](../operator-storage-recovery.md). Linux destructive disposal remains closed; only its reader supports14. Sealed/commit/receipt/migrated/overwrite/anonymous residues remain excluded. Named absence is a current local observation, not proof of physical reclamation or resistance to privileged/mmap interference. No remote cleanup confirmation, DATA ACK change, full Windows regression, media/power-loss, new package or release qualification is claimed. #148 remains in progress for unsupported local operations; #80 remote cancellation remains separate. No commit, push, tag or production replacement accompanies this increment.
