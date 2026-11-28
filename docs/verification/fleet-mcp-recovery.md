# Explicit preapproved MCP recovery — single source round

## Capability and boundaries

A `fleet-core` source agent can now start one **locally preapproved recovery
round** with the existing `send_file` tool. `transfer.mcp:true` must accompany
exactly one source recovery round and an existing private `sourceTaskDb`.
The tool still accepts a round selector or exact device/path/idempotency
selector; it does not accept an old checkpoint, grant, fingerprint, target
owner, signature, ticket or trusted time from MCP.

The target remains independently configured: its stopped owner/revision,
original named stage, current checkpoint and local role policy are rechecked
through the existing `RecoveryOnly`/schema13 path. No new listener, service,
wire record, grant issuer, automatic retry or deadline extension is added.
Anonymous-stage recovery, parent creation during recovery, mixed recovery
configs and recovery `sync_dir` batches remain rejected. Fresh `sync_dir`
continues to use its sequential preapproved-round contract.

## Ownership and lifecycle

- Fresh `SetupLease` and recovery `ResumeSetupLease` are separate boxed enum
  variants, without Clone/Deserialize. Delivery requires the exact local grant,
  source role, mode and, for recovery, condition digest.
- The MCP task receives the original Runtime-authenticated owner after BOTH
  proofs and the one-shot route ticket. It uses the selected local RecoveryPlan
  and shares the service's existing SourceTaskJournal Arc/OwnerFence; reopening
  that database would incorrectly compete with its own fence.
- A read-only indexed lineage-tail check rejects spent or non-next generations
  before task/queued-row registration. It does not consume a generation or
  create a live owner. The real owner path repeats the check under the journal
  lock before the existing transaction begins the new generation. Source
  metadata remains schema2; target metadata remains schema13.
- Task admission is rechecked before proof presentation and delivery. A source
  MCP ticket cannot fall through to an automatic pump when its task is absent.
- A current TransferTasks completion observer joins the existing session
  JoinSet, so MCP data work participates in its existing idle-window rule.
  On session exit, automatic pumps/observers are dropped, then the actual task
  registry is cancelled/drained through TransferTasks::shutdown. The one-shot
  MCP task queue stays closed; terminal queries remain readable. This is not
  automatic reconnect/retry. Neither cancellation nor drain confirms remote
  cleanup, deletes stages or releases target debt.

## Current Linux stock MCP evidence

Candidate CLI SHA-256:
`fbcc604e6232bbd9eb1d4ff76a1ae80e14403cabd2b8a10035f468b19c19818a`.
The native 3dv0 probe uses one loopback relay/store, real CLI pairing,
separately encrypted local identities, current local-clock approval and real
OAuth/PKCE `/mcp` calls. Each of three recovery source processes is explicitly
started by `send_file`; the controller does not automatically reconnect or mint
an operational grant service.

The accepted v2 run transfers a 128 MiB file across three fresh recovery
JobSpecs, with two successive target interruptions and persisted prefixes
4/8/12 MiB. SourceWindow reports 121,634,816 payload bytes encoded in the last
generation, plus its 12 MiB resume base. This is an actual encoder counter,
not network bytes or total disk reads; the registry's unmeasured encodedBytes
remains null.

All 15 recorded long-lived CLI process images match the candidate. Current
MCP peer observation, historical source copy, source/target completion events
and target SQL receipt match exactly. Target schema13 contains four rows,
three migrated origins and one Completed; file size/SHA match the receipt and
source, inventory is complete with authority=false and live debt0 bytes/slots.
Source schema2 contains three task records and three recovery records. The
first two source task records remain historically queued after hard kills;
they are not interpreted as running tasks. Recovery-history generations are
Interrupted/Interrupted/PeerReportedCompleted. Three recovery batch requests
and one replay are rejected for their exact intended reasons, without new task
rows. Secret-log scanning passes and every probe child exits.

Evidence (gitignored):
`artifacts/3dv0-main-development/mcp-recovery-entry-v1/live-v2/run-128m-v2/verification.json`.
Independent raw log/SQL/image/MCP/file readback:
`artifacts/3dv0-main-development/mcp-recovery-entry-v1/live-v2/independent-readback.json`.
These are same-host stock MCP results, not two-host/TLS, GUI, power-loss,
parent-directory durability, remote attestation or production qualification.

## Fresh MCP regression control

The same ELF separately passes a16 MiB fresh MCP `sync_dir` one-round control,
using the `SourceOwner::Fresh` branch and the original sequential task path.
Six recorded CLI images match. The current MCP observation, source/target
receipts, schema12 single Completed row and file SHA agree, inventory live debt
is0 bytes/slots, no recovery-history rows are created, and all children stop.
This is a same-host fresh compatibility control, not a directory diff/apply or
a second recovery lineage. Evidence:
`artifacts/3dv0-main-development/mcp-recovery-entry-v1/fresh-control-v1/run-16m-v1/verification.json`.

## Current source checks

Linux serial all-features/all-targets exits0: main898 passed/0 failed/25 ignored,
with all integration targets at0 failures. Main includes MCP23/0, source
journal6/0, setup config18/0 and resume receiver42/0; these groups are not added
a second time. Doctests6+94, default feature gate1/0, strict clippy/fmt/diff-check
and the13 CI validator tests pass. Explicit Windows target
`x86_64-pc-windows-msvc` all-features/all-targets check exits0 with actual
Windows/WindUI outputs. The same201 Rust/Cargo inputs are additionally built
into a current Windows PE and run natively on cap00: MCP23/0 (one ignored
helper), source journal6/0, config17/0, total46 passed. Its1036-case whole-image
enumeration, original logs, PE hash and original27,270-byte archive are
independently checked. That initial result was directed component coverage.
The later same201-source full native Windows run now passes998/0/38 in the
library and1061/0/40 across17 images, with independent default1 and1positive/
15negative auditor controls. The46 directed cases are within that full result,
not added again. See [the current native freeze](windows-current-full.md).
Windows stock recovery, human GUI and two-host qualification remain separate.
Current Node/OpenSSL P0/control/setup/resume oracles pass. Setup re-encodes3
messages/verifies5 signatures; resume re-encodes3/verifies2 with6 negative
controls. PUBLIC/synthetic export fixtures remain distinct from stock IO.

The same ELF passes the canonical ABI constraints and an actual fixed-digest
manylinux2014 glibc2.17 userspace initialize/list25/write/read roundtrip through
existing rootless Podman. Docker's missing socket refusal is retained; this is
not Docker CI or legacy-kernel evidence. The first adapter's lowercase-error
classification failure is retained separately. A true Zig0.16 linker warning
about ignored deprecated optimization setting1 is retained; no warning-free,
signed, tag-produced or production artifact is claimed.

## Rejected evidence and remaining work

The first MCP v1 run reached final data settlement but its verifier used
`peerObservation.jobDigest`; the existing live serde field is `job_digest`.
That entire run remains rejected with its original logs/database/fixture.
The accepted v2 uses a new root, identities, jobs and grants and preserves the
producer interface. A later pass does not retroactively accept v1.

Two final-audit revisions also remain rejected: v1 guessed four integration
source names instead of using the real Cargo set, and v2 assumed Windows rmeta
files were under debug/deps rather than this build's actual target/debug/build
output layout. v3 fixes those factual assumptions without changing counts or
target requirements. Later audit strengthening also binds every extracted
cap00 member byte-for-byte to the original archive. The final auditor passes
one positive and11 isolated negative controls: empty/zero/filtered/missing-MCP
logs, wrong source hash, host masquerading as Windows, changed MCP receipt,
history masquerading as live, false suffix counter/cleanup and native log
modification after archive. Original evidence stays unchanged.

Automatic recovery selection/reapproval, bounded reconnect/retry, GUI/two-host
recovery and production remain open. Authenticated remote target-history query
now has an explicit HistorySession and source-side descriptive report store.
Final-ACK reconciliation is still absent. sourceHistory, persisted remote reports
and local target history remain descriptive observations.
