# Local read-only disposal plan — #148 first increment

`fleet-inventory --disposal-plan` is implemented and integrated in the working tree after `56d96582c05e86a803db9a103a0ca83d86663125`. The published `v0.1.0-preview.8` binary does not include this increment. **#148 remains in progress**: this increment provides diagnostic planning and an executable capacity procedure, not deletion of existing stage objects.

## Behavior and safety boundary

The new explicit mode reuses `OwnerFence::open_observation_connection` (existing database, SQLITE_OPEN_READ_ONLY, query_only, busy_timeout0), bounded `Journal::inventory_rows`, and existing filesystem inventory/reconciliation. The Runtime holds its registry then real filesystem gate throughout the synchronous observation; shutdown closes subsequent admission. No gate-taking operation waits for a SQLite writer; an existing ordinary write transaction remains compatible with the read-only observation.

This avoids ordinary `open_fleet_host`, which configures WAL and attaches/initializes the journal. The previous default inventory path and recovery-draft modes keep their existing behavior. The new flag is mutually exclusive with recovery draft/proposal, works with transfers disabled and rejects empty/unknown schemas instead of creating/upgrading them. Runtime policy and explicit root scope constrain every recorded destination and live stage. Bounded journal parsing rejects corruption rather than ignoring rows.

Output is a local read sequence with `authority:false`, `snapshot:false`, `databaseReadOnly:true`, `ownerRecoveryPerformed:false`, `releasePerformed:false` and `deleteSupported:false`. It exposes no File, lease, approval token or reusable observation fingerprint. The normal native fence may create its persistent empty sidecar; SQLite can use existing WAL/SHM coordination files. This is not a promise of zero filesystem-metadata activity, a stable content snapshot or protection against hostile same-user/mmap changes.

A named absent v3 pre-DATA allocation may be reported as `recoverThenReinspectForAbsenceRelease`. This describes a supported request to the existing `fleet-release` operation; it is not current release eligibility. The operator still names the exact digest and stopped owner, and the mutating command re-observes under its own fence before an explicit absence release. File appearance after planning, unknown/bound substitutes, permissions, revision or approval drift cannot turn a cached plan into authority. A committed owner takeover may remain after a later release rejection; errors do not promise rollback.

Existing stage objects, unknown/unbound objects, received v4+ allocations with missing paths and anonymous allocations stay charged. Commit intent and receipt history are preserved. A zero-byte obligation still occupies a slot. Findings and incomplete inventory remain visible and can block new admission even after one supported row is released. No live file deletion, source-history reset, new network surface or automatic recovery is introduced. `release_cli.rs`, journal transition implementations and original permission checks are unchanged; `reconcile::observe` only changes internal visibility for reuse.

## Executed validation

| Group | Linux passed/failed/ignored | Windows passed/failed/ignored |
| --- | --- | --- |
| New disposal-plan cases | 15/0/1 | 13/0/1 |
| Existing inventory CLI | 8/0/0 | 8/0/0 |
| Existing release CLI | 3/0/0 | 3/0/0 |
| Existing reconciliation | 23/0/2 | 24/0/2 |
| Explicit actual stock CLI case | 1/0/0 | 1/0/0 |
| Unique passed members | **50** | **49** |

The stock case is initially marked ignored in the directed group and then explicitly executed once; ignored helpers are not passes. Linux has two extra native cases (anonymous allocation, Unix permission/symlink refusal); Windows has one extra pre-existing native ACL reconciliation case. Windows uses native Rust1.98 debug and default stack. Linux uses its native installed toolchain recorded by build artifacts; these are directed tests, not a newly frozen full release.

Assertions include unchanged database bytes and DELETE journal mode, unchanged owner/revision/rows, no initialization/upgrade on bad schema, active-fence refusal, explicit-root/policy refusal, hardlinked DB refusal, no write transaction while an independent writer is held, Runtime shutdown refusal, preserved unknown stage, preserved original and substitute objects, receiving-state absence refusal, commit-intent/receipt classification, zero-byte slot, stale-plan file appearance and release replay refusal. The commit/receipt test uses real journal transition APIs as a metadata fixture; it is not a publication or file-content proof.

Both platforms run actual CLI subprocesses from the same candidate build: the first command with transfers disabled reads a plan for4096B/1slot without modifying rows; the second explicitly requests owner recovery and absence release using that exact digest and ends Cancelled with0B/0slot. No local user data or real leftover stage was cleaned. The executable paths, pre/post hashes and Cargo JSON are retained; this increment does not claim independent OS-loaded module capture for each subprocess.

Strict all-features/all-targets Clippy passed on both platforms. Linux default all-target compile, fleet-core CLI build and format check passed. The exact integrated source passes format/diff checks and reverse-patch applicability; there is no full-regression or release qualification claim for the new code.

## Provenance

Evidence root: `artifacts/3dv0-main-development/disposal-plan148-v1/`. Baseline source archive `4de3b91d9fcf08b0091ca86bd82b7ca97f1071c69a68f4f6c5701e7eee282807` binds the pre-change clean commit. Final candidate archive `c812d37abe2e644b712688778f13d320f309066c6142e4558e91c6365c56512f`,228 Rust/Cargo inputs, manifest SHA `bbff87e6b147b49c8780f581faa769098340d47c89311cf73c0f3473e2e548ad`. All228 integrated bytes match this verified candidate. Two new Rust files, four modified Rust files and two operator documents form the implementation increment; subsequent verification-report/plan/AGENTS edits are documentation only.

Linux test ELF SHA `f527362dc71f7062ce5d12a6a6e356ede1838f7014b17d736f4a0c1b0fd3fba8`; CLI `5f5c9b43d8a26475ae3f4c1548d6b081c9f7430996925c16d95faca74412e8a8`. Windows test PE `ce19c3bbef3dc67d32ed98f4b1ee21aef6098ad1dfdd54798af4388d947996a1`; CLI `3d8b17fc76d60bed9dacd248cad06ae083c9a7c00ed453ec78953e002ff4209c`.

Linux64 original files were replayed on the controller; archive SHA `48d818921c48e1427935337a07576cb526746a37ef37be1aeb4655ef2e1140c2`, acceptance `199da8aa0e27fd7e93f3c5d3e194683359adc2e3c1b38c2a466ffa52dd71f25a`. Windows53 originals were replayed on3dv0; archive SHA `904150d21f30e594a31f149d5be2f8dd4ce9234983d38ce52505d377628ecb56`, acceptance `d6113bc0bd4613afaaa03af6706d45810adb6d28d90d899f74300eb49b278bfc`. Six counterfactual plan claims (authority, snapshot, deletion, release, read-only and ownership recovery) were rejected by the independent report checker. Earlier v1 tests and their exact inputs are separately retained and are not reused as v2 source qualification. Exploratory wrong-path searches and whole-file/range observation errors are tool records, not passed tests.

## Remaining #148 work

The [operator storage procedure](../operator-storage-recovery.md) documents16 route approvals,64 setup-history entries and4096 persistent source-query IDs without clearing spent tables or silently increasing limits. Scope retirement requires drained old activity, fresh identities/approvals as specified and operator control. Persistent query capacity currently has no compaction/reset command.

The next mutable increment must define an explicitly approved original-object-safe disposal path for supported existing named stages, preserve published/substitute objects and retain debt on partial failure, permission or deletion failure. Anonymous debt remains unobservable by path and cannot use absence release. Dual-end stop/cleanup confirmation is #80, separate from this local plan. No commit, push, tag or production replacement is part of this integration.
