# Local storage recovery and capacity limits

The current unreleased241-input candidate has a [verified Windows cooperative-stop → separate local received-stage disposal example](verification/fleet-windows-stop-local-disposal.md). Stop observation retains full debt; it is never deletion approval. The operator independently reviews actual residual bytes/SHA, original FileID, owner and revision, then invokes the explicit local command. A wrong SHA leaves the entire row/file/debt unchanged; successful local disposition does not assert remote cleanup acknowledgement or physical space reclamation.

This procedure operates on the target's existing host database. Inspection does not contact a peer, reverse a receipt, resume DATA, delete files, reset request history, or grant transfer approval. Separate explicit Windows operations below can discard an empty pre-DATA stage or a nonempty pre-DATA stage whose exact bytes and SHA-256 were approved. Ordinary inventory and absence release never acquire deletion authority. Use the same local database and policy roots as the stopped target agent. The released preview.8 binary provides `fleet-inventory` and `fleet-release`; the new `--disposal-plan` mode described below belongs to the post-release candidate until separately released.

## Stop, preserve, inspect

1. Stop the agent that owns the host database through its normal drain path. For a crashed process, confirm its actual exit; an elapsed time or different PID alone is insufficient. Another live holder causes the native owner fence to refuse the inspection. Do not remove the fence sidecar to bypass it.
2. Preserve the database and any SQLite WAL/SHM companions together when collecting an offline copy. Keep the original stage and destination objects. A main-DB-only copy can omit committed WAL content; do not use it to infer missing debt or receipts.
3. Free unrelated expendable storage or add capacity before attempting a state-changing operation. Do not delete `.ferroc-fleet-*` objects, clear journal tables, overwrite the database, or change permissions to make admission pass. Restore space only through operator-approved actions on known unrelated data.
4. Request the local diagnostic plan with transfers disabled:

```text
ferroc --no-transfers --allow-dir <ROOT> fleet-inventory --db <ABSOLUTE_HOST_DB> --root <ROOT> --disposal-plan
```

The mode uses the existing database through a query-only SQLite connection and the normal native fence. It does not initialize an empty database, upgrade schema, switch DELETE to WAL, recover ownership, write a prefix or issue a release approval. The normal fence may create its persistent empty lock sidecar; SQLite can access its ordinary WAL/SHM coordination files. `databaseReadOnly` refers to journal access, not a promise that every filesystem metadata byte is untouched. `snapshot:false` means the output is a bounded sequence of local observations. It must not be reused as authorization in another process.

Both `--allow-dir` and the declared `--root` scope constrain the recorded destinations/stages. The plan rejects rows outside those scopes. Normal inventory and recovery-draft modes retain their prior behavior; the new flag cannot be combined with recovery draft/proposal flags. The command never repairs ACLs or silently ignores corrupted rows. Missing schema, unsupported schema, hardlinked/symlinked database, live fence, scope drift or stopped Runtime refuse without recovery or release.

## Interpret the plan

Every entry carries its job digest, recorded owner/revision, phase, live byte/slot debt and current object classification. `authority:false`, `deleteSupported:false` and `releasePerformed:false` remain explicit.

| `nextStep` | Action |
| --- | --- |
| `recoverThenReinspectForAbsenceRelease` | A named pre-DATA reservation is currently absent under the same database fence. After reviewing the exact digest and recorded owner, the existing explicit release command may take over and re-observe it. This is a request candidate, not an eligibility/cleanup capability. |
| `preserveNamedStage` | A named stage matches its recorded object IDs. Preserve it; matching IDs alone do not authorize deletion. Explicit retained recovery may be possible through its separate approved workflow. |
| `unboundObjectMustBePreserved` | An object exists without a recorded stage identity. Preserve it; do not guess ownership from its name. |
| `unsafeObservationMustBePreserved` / `inspectUnresolvedState` | Identity, parent, permission, scope or provenance checks did not establish the supported path. Keep debt and objects; inspect the actual finding. |
| `receiveStateDoesNotSupportAbsenceRelease` | Receiving began, so a missing named stage does not inherit the old pre-DATA absence-release contract. The plan does not rewrite its receive state. |
| `anonymousDebtCannotBeReleasedByAbsence` | The recorded stage is anonymous. A missing placeholder path cannot prove absence of its original FD/bytes; retain debt. |
| `preserveCommitOrReceipt` | A commit intent exists. Publication may have happened; preserve target/stage and query historical state. Missing files do not authorize rollback. |
| `preserveReceiptHistory` | A receipt is recorded. Preserve the historical settlement; the plan does not claim present file bytes or original DATA ACK delivery. |
| `noLiveAllocation` | This row has no live stage allocation. Historical rows are not cleanup paths and are not a new capacity grant. |

The inventory findings remain alongside the per-row suggestions. Unknown stage files, incomplete/truncated scans or unresolved objects can still prevent future admission even after one supported allocation is released. Zero-byte reservations still occupy a slot; zero bytes alone is not zero debt.

## Explicit supported release

For a reviewed named pre-DATA absent reservation only, run the existing operation in one process:

```text
ferroc --allow-dir <ROOT> fleet-release --db <ABSOLUTE_HOST_DB> --root <ROOT> --recover-owner <RECORDED_OWNER_UUID> --release --digest <EXACT_JOB_DIGEST>
```

This command mutates metadata. The exact digest and explicit flags are the local operator's approval; it obtains its own fresh observation. A fingerprint from another inventory process cannot be carried over because it binds that process's fence owner. If a file appeared, permissions changed or a stale/replayed request no longer qualifies, release fails and the allocation remains charged. Metadata takeover may already have committed before a later rejection; inspect current rows rather than assuming rollback. No existing file is deleted by this command.

After success, run a fresh plan or inventory and verify the requested row has no live stage and the expected debt totals decreased. Do not infer other rows or unknown files are resolved. A failed/uncertain SQL operation requires fresh inspection, not automatic retry. A published target or receipt cannot be withdrawn by cancellation or release.

## Platform support and unavailable operations

The plan's `localMaintenanceCapabilities` describes available maintenance paths on this host, **not approval of the selected row**. `deleteSupported:false` means this plan does not delete; destructive commands require separate approval and fresh checks.

| Operation | Windows | Linux |
| --- | --- | --- |
| Read-only disposal plan | Supported | Supported |
| Absent pre-DATA v3 allocation release | Explicit fresh approval | Explicit fresh approval |
| Empty/content-approved v3 original-object disposal | Explicit approval | Refused before host DB/fence open |
| Unsealed v4 residue / schema14 continuation | Explicit approval / absence confirmation | Refused before host DB/fence open |
| Anonymous absence, sealed/commit/receipt, overwrite or migrated disposal | Unsupported | Unsupported |

A pending intent on an unsupported platform is reported as `preserveDisposalIntentUnsupportedPlatform`, not a recommendation to run an unavailable command. Completed rows remain `preserveDisposalHistory`. File/parent/database identities are local: moving a Windows DB to Linux cannot bypass the boundary.

Current Linux primitives do not supply a qualified deletion path. `unlinkat(parentFd,name,0)` selects the name at syscall time, not a previously checked inode. Real native controls demonstrated that retained FD, inode checks and advisory flock do not stop a replacement name from being removed. `renameat2(...,RENAME_NOREPLACE)` also selected a substituted source; post-check can preserve it but does not provide original-object deletion. `unlinkat(fileFd,"",AT_EMPTY_PATH)` returned EINVAL. These are bounded observations of tested interfaces/kernel/filesystem, not a claim about all possible Linux isolation designs.

For unsupported Linux residues, preserve DB/stage/published targets and stop scheduling into that occupied host inventory. A retained named stage may use the existing explicit recovery workflow when its complete conditions hold; a cancelled intent cannot be revived. Anonymous debt cannot be absence-released. Do not erase SQL/spent rows, switch the same job to an empty database, or delete a pathname expecting received debt to be forgiven. There is no automatic repair or hidden deletion fallback. The supported local-maintenance workflow is qualified under #148; Linux original-object disposal is the separate unimplemented #150. See [native boundary evidence](verification/linux-disposal-boundary.md).

## Explicit Windows empty pre-DATA stage disposal

Post-preview.8 candidate builds add a **separate destructive option**, supported only on Windows. It permanently removes an empty, recorded named stage through its original file handle; it does not use the recycle bin or promise physical disk-space reclamation. Only the empty default `::$DATA` stream is accepted: any named/alternate data stream is refused, even when the ordinary file length is zero. Stream enumeration failure/overflow refuses disposal. Nonempty files, unbound/substituted objects, anonymous stage, overwrite jobs, receiving v4+ states, and commit/receipt history are rejected. The original destination must be absent. The selected stopped owner must have exactly one journal row, because this operation does not approve bulk recovery of unrelated rows.

First review a fresh `--disposal-plan` and independently confirm the former owner process has stopped. Record the exact digest, owner, revision and `recordedFileId`. If the planned stage is already absent, use the previous absence-release path. If it is present and you intend to discard it, use:

```text
ferroc --no-transfers --allow-dir <ROOT> fleet-release --db <ABSOLUTE_HOST_DB> --root <ROOT> --recover-owner <RECORDED_OWNER_UUID> --release --digest <EXACT_JOB_DIGEST> --discard-empty-stage --expected-revision <REVIEWED_REVISION> --expected-file-id <RECORDED_FILE_ID>
```

The four selectors are checked before owner recovery. Actual empty default-stream length, absence of alternate streams, private permissions, one link, parent identity and original object are checked again under the native database fence and Runtime gate. An active writer, incompatible sharing or read-only file attribute prevents disposal. The command obtains its write transaction before attempting disposition; SQL contention must not delete the object.

A successful delete-mark is not completion. If another reader delays removal, or a replacement appears, the command refuses release and retains debt. Closing the final reader can remove the marked empty object later. If SQL fails after actual deletion, the original full debt remains even though the empty object is gone. In either case, re-run inspection; if the unchanged v3 absence contract now qualifies, use a separate explicit absence release. Do not blindly retry a cached revision or delete a replacement. Owner takeover may already have committed and is not rolled back by a later refusal.

Successful output reports the original file ID, Windows original-handle disposition method, Cancelled allocation state and resulting debt. `physicalBytesReclaimed:0` describes this empty-file-only operation, not allocator metadata or measured free-space change. It is not a receipt, remote stop confirmation, durability/power-loss guarantee or authority to discard another object. No ACL repair, larger timeout or pathname-delete fallback is attempted. Linux refuses this option before opening or changing the host DB. The published preview.8 executable does not provide this new option.

## Explicit Windows nonempty pre-DATA content approval

`--discard-stage` is a distinct destructive option. It requires the **actual current stage's length and full SHA-256**, in addition to the reviewed row digest/owner/revision/file ID. Do not copy the JobSpec final-file hash or reserved byte count: a partial stage may have different bytes. The command does not derive approval from the data it is about to delete. Only one default stream is supported; alternate streams remain refused.

```text
ferroc --no-transfers --allow-dir <ROOT> fleet-release --db <ABSOLUTE_HOST_DB> --root <ROOT> --recover-owner <RECORDED_OWNER_UUID> --release --digest <EXACT_JOB_DIGEST> --discard-stage --expected-revision <REVIEWED_REVISION> --expected-file-id <RECORDED_FILE_ID> --expected-bytes <ACTUAL_STAGE_LENGTH> --expected-sha256 <ACTUAL_STAGE_SHA256>
```

Review the stage independently before approving this permanent operation. Length must be1..=1GiB and no greater than the original reservation. Mixing this option with `--discard-empty-stage`, missing content fields, malformed SHA or excessive length refuses before metadata takeover. The empty flag retains zero-length-only behavior.

The existing native original-object handle is reopened with DELETE and FILE_SHARE_READ. After obtaining that handle, the command hashes every approved byte in64KiB blocks, checking identity/length along the read sequence and verifying the sole default stream before/after. The expected digest must match exactly; then path/object/row/parent checks precede disposition. Ordinary existing/new writers remain excluded by sharing checks; this read sequence is not a stable snapshot against mmap/privileged interference.

Only version3 allocations that have **never entered DATA receiving** are supported. Real receive admission promotes to v4 before DATA, so this option cannot clean up an ordinary interrupted transfer's v4 bytes, even if the operator supplies the matching SHA. Nonempty v3 content may have been written outside the receive path; approving it does not turn it into verified DATA.

Success returns `discardedStage` with observed byte count/SHA, `observationScope:localReadSequence`, `dataReceipt:false` and `physicalBytesReclaimed:null`, followed by Cancelled/remaining-debt fields. These content observations are not added to a persistent target completion receipt or authenticated peer ACK. Original AbsenceRelease history records the allocation's absence and cancellation, not a durable attestation of deleted content. As with empty disposal, owner takeover can persist after later refusal, and post-delete SQL failure retains full debt until fresh explicit absence release. Do not retry a stale plan or treat an error as rollback.


## Windows received-stage disposal (schema14, uncommitted and unreleased)

This is a separate workflow for **unsealed v4 named receiving residues**. It never rewrites the row as v3 and does not use the ordinary absence-release contract. It excludes anonymous stages, migrated lineages, overwrite jobs, DATA-sealed states, commit intents and target receipts. This path is integrated after Linux full regression and Windows native directed verification; it is not committed or included in preview.8. See the [verification report](verification/fleet-received-stage-discard.md) for the exact tested source and platform scope.

Stop the owner and review a fresh `--disposal-plan`. Independently review the current stage bytes/SHA, exact file ID, row owner/revision and job digest. The target path must be absent. To approve abandonment of that local receiving residue:

```text
ferroc --no-transfers --allow-dir <ROOT> fleet-release --db <HOST_DB> --root <ROOT> --release --recover-owner <STOPPED_OWNER> --digest <JOB_DIGEST> --discard-received-stage --expected-revision <REVIEWED_REVISION> --expected-file-id <ORIGINAL_FILE_ID> --expected-bytes <CURRENT_STAGE_BYTES> --expected-sha256 <CURRENT_STAGE_SHA256>
```

The file content can be0..=1GiB, bounded by the original reservation. Do not substitute JobSpec's final expected hash for the actual partial stage hash. Only the default data stream is accepted. Active writers, alternate streams, wrong SHA, wrong ID/revision or an existing target cause refusal.

The command first validates the actual original object/content, commits a durable disposal intent and upgrades this host DB to schema14, rechecks the held content, then attempts original-handle disposition. The old preview.8 reader refuses schema14. Upgrade is intentional and not rolled back after successful intent commit. Record the output/error and inspect the same DB before taking any further action.

After any error or process exit, a pending row may have phase CancelRequested and retain the entire original stage debt even if the file was already removed. `disposal` contains the intent ID, original allocation/owner/revision, approved stage bytes/SHA and completion status; received progress and checkpoint remain as history. Ordinary resume, generic owner recovery, DATA and publication cannot revive a disposal row.

To continue when the original object still exists, rerun with **freshly reviewed current** owner/revision and the same original FileID, bytes/SHA, adding `--disposal-intent <ID>`. To finalize after the path is confirmed absent, use **`--confirm-disposal-absence` instead of `--discard-received-stage`**, supplying the same exact selectors and intent ID. Do not guess or create an intent ID. This is an explicit abandonment decision tied to the earlier durable intent, not inference from any arbitrary missing filename.

Missing-object finalization still checks same DB/parent identity, target absence and absence of the selected stage. A replacement name, pending-delete reader, target appearance or unsafe observation retains debt. SQL failure after deletion likewise retains debt. A new invocation must review the changed owner/revision; blindly replaying cached flags is rejected. No cleanup retries automatically, and no unrelated owner rows are recovered.

Completion is local **Cancelled**, with `hasReceipt:false`, `remoteCleanupConfirmed:false`, `physicalBytesReclaimed:null` and remaining debt counts. It preserves historical received/checkpoint and the disposal-origin record while removing the live allocation. It does not manufacture a transfer receipt, reverse an existing receipt, prove remote cancellation or measure reclaimed disk space. The journal row/history capacity is not recycled. Media failure, power loss, privileged/mmap mutation and physical reclamation are not guaranteed.


## Finite capacity is not permission to erase history

| Capacity | Meaning | Supported next operation |
| --- | --- | --- |
| 16 DATA route approvals | Limit of one explicit relay approval scope; historical entries are retained, not evicted. | Stop scheduling into the full scope. Drain the controlled sessions and plan an operator-approved new configuration/scope with fresh jobs and approvals. Do not disturb unrelated production routes or replay old approvals. |
| 64 setup round history entries | Spent IDs/jobs/bindings for one setup backend; active capacity1..4 is a separate limit. | Stop scheduling; drain/close that backend before explicitly starting a fresh configured session. Fresh jobs and approvals are still required. A process restart is not a durable replay ledger. |
| 4096 source history query IDs | Persistent spent request IDs in the source task database, reserved before network start. | Pause new queries. Existing report reads remain available. Restarting the process does not free entries. There is no supported compaction/rotation/reset command in this increment; do not truncate the table or point the same task history at an empty DB to evade it. |
| Stage byte/slot debt | Target journal obligations, independent of in-memory route/setup limits. | Use supported pre-DATA absence release, or on Windows the separately approved v3/v4 original-object disposal. Unsupported states retain their obligations. Increasing route capacity or restarting cannot forgive this debt. |

The post-release worktree supports Windows pre-DATA v3 named stages through either empty approval or the distinct exact-content approval above. The separate schema14 path above supports Windows v4 unsealed receiving residues. Sealed/commit/receipt/migrated/overwrite states and existing-stage disposal on Linux remain unsupported. The supported Windows paths have bounded native verification; they are not in preview.8. It must not delete substitute or published objects, use anonymous path absence as proof, or clear spent history. Remote stop/cleanup confirmation remains #80. These missing operations do not reopen the already published relay-only preview acceptance.
