# Windows empty pre-DATA stage disposal — #148 bounded increment

**Integrated, not committed or released.** This increment adds `fleet-release --discard-empty-stage` for Windows empty, recorded, single-link v3 named stages. It is not in preview.8 and does not complete general #148 storage cleanup. Baseline is main56d96582 plus the earlier uncommitted228-input read-only disposal plan.

## Contract

Explicit `--release --discard-empty-stage` requires digest, stopped owner, reviewed revision and recorded file ID. Those selectors are checked before ownership recovery; an owner with multiple rows refuses rather than bulk recovering unrelated jobs. Only pre-DATA no-clobber v3 is accepted. Nonempty files, additional streams, unbound/substituted/anonymous objects, overwrite, receiving v4+, commit/receipt/history and an already-existing destination are rejected.

The original stage is read-only opened then reopened by `ReOpenFile` with GENERIC_READ|DELETE, FILE_SHARE_READ, flags0. No pathname delete, truncate, permission repair or fallback is used. File/parent identity, private ACL, single link and empty length are rechecked. A bounded4096-byte,8-byte-aligned FileStreamInfo query requires exactly one zero-length `::$DATA` stream; additional streams, unsupported enumeration and overflow refuse. `SetFileInformationByHandle(FileDispositionInfo)` uses the existing File and a one-byte BOOLEAN. All owned stage handles close before a fresh absence observation can create the unchanged AbsenceRelease record.

SQL IMMEDIATE/CAS is acquired before disposition with zero busy timeout, restored afterward. The direct parent stays held through commit/rollback. No schema, existing absence predicate, migration, fence or ordinary receive/publish behavior changes. Local maintenance uses the existing `observe_retained_parent`, retaining filesystem policy/object checks when transfers are disabled. A cfg(test)-only raw FileInfo helper does not relax the production single-link identity gate.

A held reader may delay removal. Delete-mark success alone cannot settle debt. If actual deletion precedes SQL failure, the full allocation remains even though the empty object may be gone; a later explicit absence check/release is separate. A replacement is never deleted. Metadata takeover may already have committed before later refusal. This operation reports zero reclaimed data bytes, not measured free-space change or durability. Hostile same-user/mmap/ID reuse, physical device failure and power loss remain outside these cooperative local checks.

## Actual final verification

| Group | Windows passed/failed/ignored | Linux passed/failed/ignored |
| --- | --- | --- |
| New empty-discard tests | 19/0/1 | Windows-only |
| Disposal plan | 13/0/1 | 15/0/1 |
| Inventory CLI | 8/0/0 | unchanged; not repeated in this increment |
| Release CLI | 4/0/0 | 5/0/0 |
| Reconciliation | 24/0/2 | 23/0/2 |
| Explicit stock CLI case | 1/0/0 | platform refusal above |
| Unique passed members | **69** | **43** |

The ignored stock case is executed explicitly once and counted once. Other ignored helpers/archived-reader cases are not passes. Windows uses native Rust1.98 debug/default stack. Strict all-features/all-targets Clippy passed on both platforms, Linux default compile and explicit MSVC all-target cross-check passed, and integrated format/diff checks passed. These are directed gates, not a new full-regression or release qualification.

Tests include original empty object removal and0/4096-byte job slots, live/unrecovered owner refusal, wrong fingerprint/revision/scope, unbound and nonempty objects, existing writer or deny-delete reader, read-only attributes, substituted path before reopen, content changed before exclusive reopen, replacement after close, single-link rejection, SQL writer before effects, SQL ABORT after deletion, receive/commit/receipt states, stale CLI selectors and replay. Final tests additionally prove maintenance under disabled transfers, existing destination preservation, pending-reader semantics, and named-stream preservation.

The pending-reader native control records the same volume/FileIndex while link count changes1→0. Production `file_id` still rejects it. The full SQL row remains unchanged while the reader is held; after its final close, the fresh existing absence-release path succeeds. The actual CLI uses `--no-transfers`, exact reviewed selectors and the same built CLI image, removes its empty stage, returns Cancelled/zero live byte-slot debt, and rejects replay. This is not a target receipt or remote cleanup proof. Cargo paths and executable SHA bind the tests; no independent per-child OS module-load capture is claimed.

## Defects and rejected evidence retained

- V1 passed65 Windows/43 Linux directed cases but used a receive-parent helper requiring transfers enabled. A controlled red build restoring that one call fails the disabled-policy case; the new local-observer call preserves all underlying path checks.
- V2 native result17/1/1 is rejected: after correct error/full-debt assertions, the test used the production single-link identity function on a delete-pending HANDLE. Link count was no longer1. It had not yet executed its post-reader-close checks. Original PE/log/archive retained, SHA `f72c6850d213a3d3d2e2d82d01c59e4a841d42ca78c4d090d59c4c0aa7b9b0c6`.
- V3 functional group18/0 passed, but strict Clippy rejected the test's duplicate Win32 extern declared with a different Rust pointer type. CLI tail gates did not run. A cfg(test) helper now reuses the exact existing FileInfo/extern; no lint suppression. Original archive `19821fbb0f85d7d00a68f027b1cb9c2b52b6ce7c5bc9b8cc9057098741d9c489`.
- A real unaccepted-candidate defect was exposed: zero default-stream length did not exclude NTFS alternate data. The controlled red without the new stream guard returned a Cancelled row and removed the stage containing named-stream data. Final v4 refuses that object and preserves both the named-stream bytes and full debt. This defect was never integrated or released.
- A packaging script used `Path('.').parent`, placing output inside candidate. No v2 test had run. Wrong artifacts were retained in `pack-v2-path-rejected/`; absolute-root repacking corrected it. Fabric argument-shape errors occurred before the intended writes and remain tool failures.

Microsoft primary references inspected: [ReOpenFile](https://learn.microsoft.com/en-us/windows/win32/api/winbase/nf-winbase-reopenfile), [SetFileInformationByHandle](https://learn.microsoft.com/en-us/windows/win32/api/fileapi/nf-fileapi-setfileinformationbyhandle), [FILE_DISPOSITION_INFO](https://learn.microsoft.com/en-us/windows/win32/api/winbase/ns-winbase-file_disposition_info), [FILE_STREAM_INFO](https://learn.microsoft.com/en-us/windows/win32/api/winbase/ns-winbase-file_stream_info). The first crawler failed credentials; direct public fetches succeeded. Only self-created private fixtures were deleted.

## Provenance and scope

Evidence root: `artifacts/3dv0-main-development/discard-empty148-v1/`. Final v4 has230 Rust/Cargo inputs, manifest SHA `7d825600103e187ba8a02e4f2a2f6d9e54d092e77bfc5553e0131f9f44ea87c1`, source archive `3c921118c1fac73c819207801c5357d986bde4d3dbc445f71655a076c8afd231`. Integrated Rust/Cargo bytes match exactly. Post-verification report changes are documentation-only and do not relabel archived source bytes.

Windows test PE SHA `86648f4aa7fc450d0a8a541935d8488e0efa11b0a97ab0e831d2fc107fa2be11`; CLI `9c6b7d5b329419b5cb87e57d7694d25ade1e98427ab6f8ddd528b9ce55c8a6a6`. Windows65 originals cross-replayed on3dv0: archive `3f934f8435e923d9de6816aa95fd0a36058af16b0839d3e5b509c0f2504eb616`, acceptance `57881796f9854db09f539b501fa235e426e63cdf99541131f0199e79a8e07a33`. Linux32 originals cross-replayed on the controller: archive `cb2f4c9ddbcc4b1a38c139380de3f9d57af6a7f79eff516ce29438d084ea9013`. All97 original hashes and member counts matched. Final joint ledger `acceptance-v4.json` SHA-256 is `9a287e6253d4807e564eb3d94f96cc0ce10c8dc768e8c1e795c47bc62a81e008`; summary manifest `c743363d9da6b456707f9fc2338ea65eb2acfbed333c3d70473c38dc47eebb07`. All owned native test/CLI processes were absent at closeout. Four forged-result controls (remaining debt/stage, Completed instead of Cancelled, fake reclaimed data) were rejected. The Linux seal's pending-Windows field describes sealing time; the later joint acceptance carries the completed cross-platform conclusion without rewriting that receipt.

See [operator procedure](../operator-storage-recovery.md). #148 remains in progress for nonempty/received-stage accounting and Linux existing-object disposal. Anonymous paths cannot prove absence; spent tables are not reset. Remote stop/cleanup confirmation is #80. No commit, push, tag or production replacement is included.
