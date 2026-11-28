# Ferroc fleet: local MCP task surface

Current newer Linux evidence separately qualifies one explicitly preapproved
source recovery round through stock OAuth MCP `send_file`, with a shared
source journal fence and real128MiB three-generation/4-8-12MiB checkpoint
closure. A separate same-ELF16MiB fresh one-round MCP `sync_dir` control passes.
See [the dedicated report](fleet-mcp-recovery.md) for exact scope, counts,
rejected v1, platform/ABI boundaries and remaining automatic reconnect/remote
ACK gaps. Same-source cap00 native component tests additionally pass46 cases
(MCP23/0/1ignored, journal6/0, config17/0), separately from explicit target
compile checking. Historical Windows rounds below retain their original
source/image scope; current Windows full/stock-recovery/GUI qualification is
still open.

## Scope

`transfer.mcp: true` in the existing local setup file attaches a bounded MCP
task surface to that Runtime. The stock agent/default catalog is unchanged when
the flag or the service is absent.

Tools:

- `send_file` accepts either `{roundId, timeoutMs?}` or an explicit
  `{sourceDeviceId, targetDeviceId, sourcePath, destinationPath,
  idempotencyKey, timeoutMs?}` request. The explicit form is only a strict
  selector for exactly one locally preapproved SOURCE round and returns a local
  task id immediately. It cannot mint a grant, target authority, route ticket,
  hash or size from the wire.
- `sync_dir({rounds:[roundId...], timeoutMs?})` registers 1..=8 preapproved
  source rounds and starts them **one at a time**, waiting for each terminal task
  before the next. It does **not discover or authorize** a directory diff,
  overwrite or delete. Individual preapproved jobs may explicitly authorize
  replacement with a bound pre-image.
- `transfer_get` accepts exactly one of `{taskId}` or
  `{transferId,fileId}`. Both are local read selectors; the stable pair does
  not replace the task UUID or mint authority. With optional
  `transfer.sourceTaskDb`, a restarted source process can read its own bounded,
  fence-gated `sourceHistory` by either selector. The pair lookup is indexed and
  rejects duplicate matches rather than choosing an arbitrary history. The DTO
  has `remoteAckDelivery: unknown`, does not recreate live peer state, and
  cannot query the target or reconcile a lost final ACK. Without that file,
  stable-key history lookup is unavailable and task lookup remains in-memory
  only.
- `transfer_cancel` takes exactly one of `taskId`, `roundId` or `rounds` (1..=8
  unique local rounds). It requests local cancellation, not remote cleanup,
  rollback, debt release or resumption. Invalid selectors/batches fail before
  cancellation side effects; already completed tasks cannot be cancelled.

## Lifecycle

The local setup file's source rounds are not started at websocket welcome when
MCP is enabled. `send_file` registers the task, the live session starts the
same `SetupBackend` round from the cached local approval, and the resulting
`SetupLease` consumes its one-shot ticket. The session then delivers that same
owner to the waiting task; the source pump runs exactly as in automatic mode.
A failed setup, dropped session, cancelled task or failed dial ends the waiter;
the owner is closed/dropped and no reusable ticket remains. The MCP table is
the same Runtime task attachment, installed atomically with the service.
Runtime shutdown cancels/drains it before host drain; an existing task
attachment cannot be silently replaced. A cancelled first batch task stops
later setup starts and abandons remaining waiters.

## Evidence status

### Source-history observation scope

`source-history-scope-v1` adds `observationScope` to task snapshots. A
`currentRuntime` snapshot comes from the current Runtime task table, including
its terminal entries. A `sourceHistory` snapshot preserves the locally recorded
phase; `queued`, `running` and `cancelRequested` do not imply that a worker is
alive now. Stable-key queries are historical even while that job remains in
memory. The label is not persisted in SourceTaskHistory: source metadata
schema 2, protocol/auth bytes, setup configuration and Runtime dispatch source
remain unchanged from the preceding stable-key increment.

A parent-owned independent test process opened the source journal, registered
a real local MCP task and retained its native fence. A competing open returned
WouldBlock. After that helper was forcibly terminated and reaped, a fresh
Runtime in the parent read the identical queued row through both local stdio
MCP selectors. Both results carried `sourceHistory`; no task, setup start,
target database or destination file was reconstructed. Cancellation of the old
id and unknown-key lookups were refused without changing the stored row.
Separate DTO assertions preserve queued/running/cancelRequested phases. This
is a native two-process local component test, not a stock agent/relay transfer,
network restart recovery, target receipt query or final-ACK reconciliation.

Current 3dv0 Linux serial all-features/all-targets exits 0: main 893/0/25 and
17 terminal target summaries match actual image all/ignored enumeration. The
main result includes MCP 20/0 and source-journal 5/0; one added ignored entry is
the parent-only process helper. Doctests pass as separate 6/0 and 94/0 groups;
the no-default-features gate passes 1/0. Fmt, diff-check and strict clippy exit
0. A separate explicit Windows check also exits 0:
`cargo xwin check --target x86_64-pc-windows-msvc --locked --all-features --all-targets`.
Its target directory, Windows/WindUI dependency compilation and nonempty
Windows library metadata are bound to the ledger. This is compile-only;
current Windows native runtime remains untested.
Evidence: `artifacts/3dv0-main-development/source-history-scope-v1/final-v1/acceptance.json`.

### Platform-check erratum

The earlier stable-job-query-v1 ledger retained exit 0 for an untargeted
`cargo xwin check` and incorrectly described it as Windows compilation. The
actual output is host-only: no Windows target directory or Windows/WindUI
entries. That Windows claim is withdrawn. The original ledger/logs remain
unchanged, with a separate `ERRATUM-windows-target.json` beside its acceptance.
Its Linux observations remain raw Linux evidence; the earlier cross-platform
gate claim is not accepted. The later explicit-target success qualifies only
the current source and cannot retroactively qualify the earlier source.
Historical v3 actual PE and v7 Windows native runtime results keep their own
separate provenance. Future Windows checks must explicitly select the target
and inspect actual platform outputs.

### Earlier source-local stable-key history increment

`stable-job-query-v1` adds the indexed `(transferId,fileId)` history selector
with a two-row ambiguity check and the same row digest/revision/identity
validation as task-id history. Task-id reads remain memory-first; stable-key
reads return historical `sourceHistory` even when that task is still in memory.
The current source journal metadata schema is 2; its SQL table names retain
`_v1`. This is a local historical lookup, not a target query or final-ACK
reconciliation channel.

The 3dv0 Linux serial `--all-features --all-targets` gate exits 0: main
891 passed / 0 failed / 24 ignored, with all 17 target summaries checked against
each actual image's all/ignored test enumeration. The main result includes all
5 source-journal and 18 MCP tests. Doctests pass in separate 6-test and 94-test
groups; the no-default-features CLI gate executes 1/0. Fmt, diff-check and
strict all-target clippy pass. The untargeted xwin exit 0 was misclassified as
Windows compilation; that claim is withdrawn by the platform-check erratum
above. Previous Windows v7 native evidence is not inherited by this increment.

The initial serial gate is retained as failed (890/1/24, Cargo 101). Controlled
runs with the same identity and ELF showed that inherited `RUST_TEST_THREADS=1`
puts libtest progress and `IDENTITY-PROBE:` on one line; two threads put the
proof at line start. Both children exit 0 with the same public key/signature.
A leading newline in the test helper fixes framing while preserving the parent
parser, signature assertions and 30-second timeout. Exact parents pass with
both thread settings. This is a deterministic helper defect, not a crypto
failure or an unexplained intermittent result. Independent verifier controls
accept one valid copy and reject seven specific corruptions without changing
the original logs or source inputs. Raw initial ELF bytes were not retained
after rebuilding; its observed hash, old source and control logs are retained.
Evidence (gitignored):
`artifacts/3dv0-main-development/stable-job-query-v1/final-v2/acceptance.json`.
No new stock cross-process/MCP network restart query, remote ACK reconciliation,
automatic reconnect, two-host recovery or production qualification is claimed.

### Earlier task-surface evidence

Local component tests cover: exact four tool names, default catalog unchanged,
explicit Runtime attachment, local stdio `tools/list` + `tools/call` dispatch,
explicit request selection and rejection-before-registration for changed device,
path, idempotency or budget fields, unknown round rejection, unknown task id
error, batch bound and local cancellation.

A separate live probe used relay OAuth 2.1 PKCE against `/mcp`, selected the
source device with `deviceId`, called `send_file`, then `transfer_get`. It
completed 3 B and 8 MiB through the real loopback relay and two agent processes:
target `settled locally`, one destination file, matching SHA-256, and
`peerReportedCompleted`. A separate 8 MiB immediate-cancel probe returned
`cancelled: true`, `transfer_get` phase `interrupted`, no destination file and a
retained private stage. A one-round `sync_dir` live probe also reached
`peerReportedCompleted` with matching SHA. A two-round `sync_dir` probe
transferred `a.bin` and `b.bin`, both `peerReportedCompleted`, with two
destination files and matching SHA-256. This proves the sequential preapproved
batch path, not a directory diff/apply. The live probe did **not** exercise a
directory scan/diff/overwrite/delete, a full cancellation race matrix, two
machines, Linux, scale or deployment. Evidence:
`mcp-live-verification.json` under the lease-handoff evidence directory.

The Windows GUI peer test now sends the explicit device/path/idempotency form
through the same HTTP MCP surface, while keeping the target SetupProvision and
relay route approval independent. The v2 source diff was compiled and executed on
cap00 Windows: the test passed with 1/0/0 and 1017 filtered, and the separate
Windows MCP group passed 16/0/0. The live run transferred 131073 bytes, matched
source and target receipts by id/size/SHA/parentDurability, verified target SQL and
file bytes, rejected late cancel, and verified listener/task cleanup on restart.
This qualifies the same-process GUI HTTP MCP component path only; it is not an
independent GUI/CLI process, two-host, native-window or production result.

The subsequent [target-parent and cancellation increment](windows-fleet-target-directories.md)
adds explicit `transfer.createParentsBelow`, whole-batch prevalidation,
pre-start/queued cancellation and Runtime lifecycle closure. Its final candidate
hash, live matrices and native SQL readbacks are recorded separately; old
085254 evidence is not attributed to the new binary. Directory scan/diff-driven
apply, deletion and empty-directory mirroring are still not MCP capabilities.

The four tools are absent from the stock/default catalog and from builds without
`fleet-core`; the relay cannot mint grants or paths for them.
