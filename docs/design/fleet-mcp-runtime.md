# Fleet MCP task lifecycle and explicit provisioning

## Explicit cooperative DATA cancellation (#80, current241 increment)

Local `transfer.cooperativeCancel:true` selects the cooperative task/driver path on each endpoint; defaultfalse preserves local cancellation. Source requiresMCP and only fresh/no-retained-checkpoint rounds are currently allowed. `transfer_cancel` reports request acceptance. After actual worker drain, `transfer_get` may include CurrentRuntime-only `peerStopObservation` with Interrupted/LocalStop and cleanupRetained. It is not a completionreceipt, cleanup confirmation or originalDATAACK proof. Lost reply or target withoutoptin leaves that field absent. SourceTaskHistory schema stays unchanged and cannot rebuild this live observation afterrestart.

The outer task retains the actual sourceworker for a bounded send+stop attempt (at most10s within originaltaskbudget); Runtime/session hardshutdown remains independent and drains actual owners. Cancelled batches do not advance; completion afterFINISH can still be accepted. Keep sourceTaskDb in its own private directory outside the targethost inventory domain. This path has sameprocess dualplatform and samehost three independent stockCLI/OAuthMCP evidence; twohost/recoverycheckpoint/cleanup remain open. See [the current verification report](../verification/fleet-cooperative-cancel-mcp.md). Historical sections below retain their original source/evidence scope.


## Explicit GUI local HTTP history action (#133)

Source-only local history configuration may opt into `history.mcp:true` with explicit v2 result acceptance and the existing2–3 attempt/at-most90s plan. Only that query-only Runtime adds `transfer_reconcile(operation,requestId)` on the GUI service's existing authenticated loopback HTTP MCP. Default25 and the four preapproved DATA tools retain their own opt-ins. Attach/list/get do not open a HistorySession; start admits one in-memory batch, each attempt with a fresh Runtime and current local approval. Get reads only existing source reports; cancel requests local stop/drain and never target cleanup. Original DATA ACK stays Unknown. Normal agent refuses this GUI-host configuration before connecting. See `../verification/fleet-history-mcp-action.md` for the original operation entry. Task134 separately verifies real HTTP-triggered successor-after-EOF and local cancel/drain on e80 source; the old stock fixture regression was repaired without product changes. Exact completeLinux1163/0/28 and nativeWindows3 directed evidence are in `../verification/fleet-history-mcp-retry.md`; current Windows full135 and public twohostTLS remain separate.

## Native fresh expected-round registration (#111)

An explicitly configured current Runtime may accept a fresh job through the
native-only `approve_fleet_fresh_round(id, role, proposal, clock)` method.
`SetupProvision`, MCP selection/owner matching and session activation share one
`Arc<ProvisionedRound>` registry; the old immutable `RoundInfo` and connection
`mcp_approvals` copies were removed. Static file rounds load into that same
registry and retain their existing setup/recovery behavior.

A local admission observer resolves only when the current session makes the
source selectable or actually arms the target backend. Queueing is not
activation or setup completion. Registry entries are bounded64/lifetime,
activation commands4; all id/job/grant/binding histories stay spent without
replacement or eviction. Dynamic fresh requests require SingleOwner/RelayOnly,
a current local peer/endpoint/path decision and the Runtime's approved transfer
plan. Both source and target approve independently; source selection does not
arm a target or approve the separate relay route.

The trusted native caller explicitly provides the NEW job's initial
`ApprovedLocalClock`. Existing jobs and static/recovery grants keep their
original anchors. Current trust is checked under registry→real fs_gate before
activation and its acknowledgement; queued peer revocation/endpoint drift
refuses and retains spent history. Disconnect retires dynamic entries and a
one-shot MCP source queue cannot reopen. Static-only provisions may still be
reused by a different fresh Runtime. Shutdown seals admission before existing
worker drain, with no rollback, stage deletion or debt release.

This adds no remote grant issuer, wire/HTTP/MCP approval endpoint, service or
operator UI. `send_file` can select a dynamically admitted fresh source job only
after actual activation; unmatched/unapproved requests still refuse. The
current stock config still needs explicit bootstrap rounds. Parent #78 still
needs an operator-facing request/approval coordinator. See
[the native registration report](../verification/fleet-native-round-admission.md).
Current207-source Linux full1010/0/26 and Windows directed75/0/1 are separate
from the preceding #110 full Windows result.

## Native local per-job route admission

`Relay::router_with_local_route_approvals(ApprovedDataRoutes::empty())` explicitly
mounts the existing setup and DATA routes on the same Relay, listener and Store,
and returns a weak, nonserializable `LocalRouteApprovals` handle. `approve_fresh`
is a native local policy call; it is not exposed over HTTP, MCP, WebSocket or
the stock CLI. It does not sign/authenticate a grant, import peer time, install
either endpoint's expected grant, reserve a target, or grant file access.
The original file-driven `router_with_approved_routes(local)` remains compatible
and default/unconfigured routers remain closed.

Local admission requires SingleOwner/RelayOnly, exact device bindings, non-nil
round ID and integer TTL in1..=300000 ms. A scope retains at most16 lifetime
IDs/job/grant digests, including failed and disconnected entries, without
eviction or revival. Fresh local admission carries no resume condition;
existing file-approved recovery keeps its separate mode. Two current
authenticated sockets must independently present the exact grant before the
original distinct one-use tickets are issued. Authentication, device tokenHash,
pause/revocation, generation and current route/setup scope checks remain.

`stop` shares the admission/presentation lock, closes route bindings and rejects
future approval/presentation and ticket delivery. It does not retract already
accepted writes, wait for socket drain, delete stage/debt, or reverse a completed
settlement. Dropping a weak handle alone does not revoke admitted approvals;
an explicit host stop and existing outer worker-drain lifecycle remain needed.

This remains one local relay part of #78. The source MCP selector must still
match exactly one existing local approved round. Source and target must each
approve the same expected grant using their own pins, endpoint, profile, local
authority time and setup proof; an unmatched request cannot become authority.
The local TCP/WS test uses PUBLIC invalid E2E signatures and proves routing,
not lease or file-transfer consent.

#109 supplies same-source Linux full17=994/0/26 and Windows directed14+1.
The later [#110 full native freeze](../verification/windows-local-route-full.md)
independently passed Windows17=1095/0/40 and default1 for those exact new source
hashes. It does not inherit #108 or turn the local API into bilateral job
coordination. See [local route admission](../verification/fleet-local-route-approval.md).

## Independent GUI source verification

The sameGUI2a44 nowactuallyownsSourceWindow/SourceOwner::Recovery/MCPtask and
nativeSourceTaskJournal in16MiBthree-generationpublicTLS acceptance toLinux3dv0.
ExactsetupArc/Runtime registration→typedowner exacttaskhandoff isverified by
actualGUIimages/logs;sourcehistoryisnotliveauthority. DuringGUIoperation,
auxiliaryread-onlyCLI hitsnativefencebusy twice;afterGUIExit0 itsnewfenceopens
butCompletedlineage selectionrefuses,wholeSQLunchanged. SourceMCPusesexisting
relayOAuthroute;GUIlocalHTTPismerelyPID-owned/unauth401,notlocalHTTPinitiation.
See [GUI source evidence](../verification/fleet-gui-source-recovery.md). Together
with106targetcase,thisdoesnotadddynamicapproval/reconnect/remoteACKcapability.

## Independent GUI target verification

The realGUI2a44 process nowexecutes the same explicit recovery targetRuntime
path in16MiB/three-generation publicTLS acceptance;auxiliaryCLI43ba is not the
DATAowner. All4targetGUIimages/windows/ownedHTTP3221/401 andactualfinalnative
Exit/drain/fence release are observed. Source initiates fromrelayOAuthMCP;
GUIlocalHTTPsource initiation is not exercised andno token/clipboard is read.
Exactlocalapproval/BOTHproof/route/newjob/originalstage gates remain. See
[the GUI target report](../verification/fleet-gui-target-recovery.md). No new
product authorization/reconnect/historyquery feature is introduced.

## Native Windows target verification

The exact same43ba PE has additionally executed WindowsTARGET/DPAPI/nativehost
fence/checkpoint/publisher through realMCP3gen16/32MiB publicTLS fromLinux3dv0.
Oldtarget is nativeHANDLE/FILETIME/image guardedTerminateProcess+wait;onlythen
is SQL/currentCP and the sameoriginalREADHANDLE/nativeFileIndex/prefix accepted.
No target owner is reconstructed from a copied snapshot. ActualBOTHproof/local
configs/newjobandroute admission stay required. Fullpublishedbyte copies/
dual-MCP-rawSQLreceipt-jobSHA and0debt match. See [native target evidence](../verification/fleet-windows-target-recovery.md).
No GUI/autoapproval/reconnect/remotehistoryquery capability is added.

## Native Windows source verification

The same205-source MCP recovery path is additionally executed as nativecap00
Windows MSVC PE43ba source withCurrentUserDPAPI andnativeOwnerFence/sourcejournal,
againstLinuxfabb named retained target overtecs publicTLS.16MiBv2/32MiB each
three generations4/8/12MiB complete with nativeFILETIME/loadedPE/oldsourceexit,
originaltargetinode/dual-MCP-rawSQLreceipt+SHA/0debt. SourceCLIselection/target
proposal/localapprovals/BOTHproofs remain explicit. No newwire/query/dynamic
authority or reconnect is added;Windowsreceiver/GUI notqualified. See [the
actual native source evidence](../verification/fleet-windows-source-recovery.md).

## Public-TLS explicit MCP recovery verification

The same preapproved recovery path is additionally verified across certificate-
validating HTTPS/WSS/DATA:3dv0Linux source,deltaWSL2Linux target andtecs isolated
relay.16/32MiB three-generation4/8/12MiB cases complete with matching MCP/dual/
rawSQL receipts and SHA; no SSH data forwarding or production Caddy reload.
Source history/target proposal and each role's real setup approval remain
explicit. This verification adds no wire/query/authorization or automatic
reconnect capability. See [public TLS evidence](../verification/fleet-tls-mcp-recovery.md).

## Explicit MCP recovery across two OS hosts

The existing preapproved MCP recovery path is now exercised across nativeLinux
3dv0 and WSL2Linux delta for32/128MiB three-generation transfers, with each
host's own identity/setup/lease and controller SSH transport. Independent local
configuration installation remains explicit. Source history selection/target
proposal are actual local CLI operations; this does not add dynamic approval,
remote-history queries or automatic reconnect. See [the exact verification](../verification/fleet-twohost-mcp-recovery.md).

## Source-local next-generation observation

`fleet-source-history` opens only an existing private source schema2 through a
READ_ONLY/query_only native-fenced connection. A bounded version1 oldJob and
checkpoint description selects historical facts for an explicitly specified
lineage, then returns nextGeneration without changing Started, schema, mode or
spending a generation. Target bytes/signatures, source file and process stop
are explicitly unverified; ACK delivery remains unknown. Missing history does
not silently bootstrap. The resulting integer can guide an operator's target
proposal, but actual source-tail/BOTH-proof admission checks remain. See [the
source-only contract and native/stock evidence](../verification/fleet-source-recovery-selection.md).

## Explicit local next-recovery proposal

The local `fleet-inventory --recovery-draft ... --propose-next` command can
construct one unsigned shared next JobSpec/grant/source-target-relay candidate
from an actual original-object prefix observation and explicit operator lineage,
generation and NEW time window. It does not approve it, spend a source generation
or change MCP request authority. Source and target still independently approve
exact local configuration; existing source-tail/BOTH-proof checks remain.
See [the verified operator contract](../verification/fleet-next-recovery-proposal.md).

## Independent-process explicit selector evidence

The existing explicit-field `send_file` selector now has a same-host16MiB
stock-process OAuth MCP result with six actual refusals before task
registration and exact dual/MCP/SQL/fileSHA completion. This advances the earlier
same-process HTTP component proof without granting dynamic path approval or
minting a new JobSpec. Both endpoints still load their own preapproved exact
configuration. See [the scoped stock report](../verification/fleet-explicit-request-stock.md).

## Local target recovery draft facts

`fleet-inventory --recovery-draft` is an explicit LOCAL operator observation of
an exact persisted target job/owner/revision. It hashes the original retained
named prefix under the same native fence without metadata takeover. Its
`authority:false`/`localRetainedReadSequence` result does not create a grant,
select source-lineage generation, reconstitute a lease or query a remote peer.
The existing MCP single-source recovery round still needs independent local
approval and BOTH fresh recovery proofs. See [the current scoped verification](../verification/fleet-local-recovery-draft.md).

## Current capability versus planned directory synchronization

Only an explicitly configured `fleet-core` agent with `transfer.mcp:true`
attaches the four tools. Default agent, default build and unconfigured GUI do
not advertise them. The existing Runtime, `/ws`, relay listener and OAuth MCP
surface are reused; no additional service is required. The local configuration
CLI initializes encrypted identities and explicit peer pins/endpoints; it does
not itself start a transfer or trust a wire-provided grant.

`send_file` accepts either a legacy `roundId` or an explicit
`sourceDeviceId`, `targetDeviceId`, `sourcePath`, `destinationPath` and
`idempotencyKey` request. The explicit form is only a strict selector for
exactly one locally preapproved source round; it does not accept a grant, hash,
size, permission, peer pin or trusted time from MCP. Each configured round
binds the same exact grant at both endpoints, with independent local-role
policy approval and signatures. Three-phase setup is not DATA permission:
separate locally approved route presentations must yield the one-shot ticket
held by the original typed owner: `SetupLease` for fresh work or
`ResumeSetupLease` for explicit recovery. That same owner consumes the ticket
into `FleetLink` and hands its original records to the existing pump.

`sync_dir` currently registers 1..=8 unique preapproved fresh rounds (the setup
file currently supplies at most four), then starts one at a time. It is **not** the
planned checksum manifest/diff/dry-run/apply API. Explicit per-file replace
jobs can carry a bound target pre-image, but the tool does not discover or
mint replace authority. No automatic deletion, rename or empty-directory mirror.

The separate `fleet-dir scan/dry-run` CLI now exposes LOCAL read-only Windows/Linux
observations, exact-subtree rules and bounded manifest pages under the same Runtime
policy. It neither changes this MCP API nor imports observations as transfer
approvals. See [entry contract](../verification/windows-fleet-directory-entry.md).

## Explicit single-round recovery

`send_file` can also select one locally configured source recovery round. That
MCP configuration must contain exactly one source recovery round, an existing
private `sourceTaskDb`, named-stage mode and existing parents; target recovery
stays independently approved and automatic. Recovery batches/mixed configs
are rejected. A read-only indexed source-history tail check rejects spent or
non-next generations before registering a task. It neither consumes a generation
nor provides a lease. The actual BOTH-proof owner path rechecks that tail under
the same source journal lock before its generation transaction.

Fresh/resume owners remain different boxed types and delivery matches the local
grant/role/mode/condition. The recovery task shares the MCP service's existing
SourceTaskJournal Arc/OwnerFence instead of reopening its own database. A
missing/cancelled MCP task cannot fall through to an automatic source pump.
This is explicit preapproved entry, not automatic recovery selection/reapproval,
reconnect or retry. See [the actual stock MCP recovery evidence](../verification/fleet-mcp-recovery.md).

Explicit `transfer.cooperativeCancel` now also supports that recovery owner and named target checkpoint cadence. The same task token/ResumeSetupLease/source journal drive the existing bounded stop pump. An authenticated peer stop records the source generation as Interrupted and leaves the target CancelRequested with full debt/checkpoint/migration history; it cannot revive a cancelled row or authorize stage disposal. Default cancellation stays local. See [the 242-input recovery cancellation evidence](../verification/fleet-resume-cooperative-cancel.md).

## One Runtime task table and cancellation

The MCP table is installed as the same `Runtime::fleet_tasks()` attachment,
atomically with MCP service registration. An existing table is not overwritten.
A short registration lock validates the whole batch, job uniqueness, retained
capacity and budget before any launch. Shutdown races after validation cancel
any already registered ids; no remote IO is hidden behind a failed request.

Each call returns a task id promptly: the existing agent RPC observation cap
is 120 seconds while transfer task budgets can be up to 300 seconds. An RPC
observer disconnect is not task cancellation. Retained terminal entries still
occupy capacity and prevent duplicate jobs; no auto-retry/reconnect/resurrection.

`transfer_cancel` takes exactly one of taskId, roundId or a unique bounded
round list. Invalid requests are rejected before cancellation effects. The
local task is marked cancelled before dropping the undelivered owner waiter.
Setup enqueue and session consumption recheck the exact task. If setup already
began, cancellation cannot retract its historical messages or remote effects.
An interrupted/failed batch stops subsequent starts and abandons remaining
waiters. Late cancellation cannot withdraw a completed receipt.

Runtime stop closes task/setup/host admission, requests cancellation, drains
owned futures before host Operations, and preserves readable terminal history.
Workers must not await their own Runtime shutdown. External receiver/DB/fence
owners remain explicitly Drop/close responsibilities. Current-task completion
observers join the session's existing transfer JoinSet so its original idle rule
also covers MCP pumps. Session termination drops automatic pumps/observers,
then actually cancels/drains the shared task registry and retires crypto owners.
Its one-shot task queue remains stopped while terminal reads remain available;
a fresh Runtime and current local approval are required for a later session in
this increment. No operation deletes a retained stage or forgives debt.

## Target parent preparation

The optional target-only `transfer.createParentsBelow` approves creation of
missing ancestors of each exact local job destination below an existing private
root. It defaults off, supplies no new peer path authority, creates nothing
at config load, and is executed by the original live Target owner under the
real registry -> gate. Native private ACL and pinned original ancestors are
retained through host admission/publication. Partial directories remain after
failure/cancel; file publication and journal settlement stay on the original
path. Linux anonymous targets use checked openat/mkdirat0700; retained Linux
FDs do not exclude ancestor rename. See [Windows boundaries](../verification/windows-fleet-target-directories.md)
and [Linux boundaries and separate evidence](../verification/linux-fleet-target-directories.md).

## Observations are not proof of current remote bytes

`transfer_get` exposes local phase and descriptive peer observation. It accepts
exactly one of `taskId` or the stable `(transferId,fileId)` pair; the pair is a
read selector, not a new authority or a replacement task identity. Those UUIDs
are identifiers only: they do not expose paths or device/token material. When
`transfer.sourceTaskDb` is explicitly configured, it is an existing private
source-side SQLite file under its own OwnerFence; it is not `hostDb`, is never
read by the target path, and is not created by config loading. The source task
row records only local task state and an immutable historical copy of the peer
observation. The pair query uses a bounded indexed lookup and rejects duplicate
matches instead of choosing one history arbitrarily. It is bounded and
hash-checked on readback, and a restarted `transfer_get` result labels it
`sourceHistory` with `remoteAckDelivery: unknown`; it does not recreate a live
`PeerCommitObservation`, query the target, or claim target settlement. Without
`sourceTaskDb`, stable-key history lookup is unavailable and `transfer_get`
retains its original in-memory-only behavior.

Every returned task snapshot also carries `observationScope`:
`currentRuntime` identifies a snapshot from this Runtime's task table, including
its terminal entries; `sourceHistory` identifies a persistent local record.
The latter preserves the recorded phase even when it is `queued`, `running`
or `cancelRequested`. Such a phase is not a claim that a worker is alive now,
and a query cannot resume or cancel a historical owner. A stable-key lookup is
historical even if a matching task remains in memory. This label is additive
query metadata, not authorization, a wire message or a persisted task-body
field; source-journal metadata remains schema 2.

Planned, encoded, coverage and committed counters are distinct; unknown is
null, not zero. Source-authenticated receipts are peer statements, target SQL
receipts are historical local native events, and parent durability remains
Unsupported.

The local observations above do not prevent external writers/mmap or prove
current content after return.

`FleetHost::observe_local_history(JobKey)` is the corresponding bounded local
readback for a target journal row. It is fence-gated and returns only the job
key/digest, local phase, local historical receipt, `targetSettledLocally`, and
`remoteAckDelivery: unknown`. It does not add a source-side persistent task
index, contact a peer, recover a lost final ACK, reopen the target, or authorize
reconciliation. A caller must not turn this DTO into `PeerReportedCompleted` or
claim end-to-end completion when the source-side ACK delivery is unknown. A
proposed, not implemented target-history query contract is tracked in
[`fleet-remote-history-query.md`](fleet-remote-history-query.md); current
`StatusRequest` and these local DTOs are not a remote query path.

`control::Status::Cancelled` requires confirmed cleanup; local pump interruption
retains stage/debt and cannot use that stronger label. A target settlement may
precede source interruption; cancellation cannot undo v9 history or zero debt.
Uncertain final-ACK delivery must not be converted into source success.

## Evidence and open work

[Four-tool evidence](../verification/windows-fleet-mcp-tasks.md) includes real
loopback relay OAuth `/mcp` send_file/get and sequential rounds, not just stdio.
[The current increment](../verification/windows-fleet-target-directories.md)
adds native parent creation, cancellation/admission negatives and lifecycle/schema
repairs. Its final receipts must be evaluated separately from older frozen CLIs.

Remote directory scan/diff-driven apply, general deletion/renames, restart resume,
Linux target primitives, two-machine TLS/production-scale qualification and
operational deployment remain separate work. Default pumps still use NoRenewal;
SingleOwner profile and fixed deadline require explicit local approval. Existing
parallel 2-second SQL scheduling failures and final-ACK gaps are not closed by
an unrelated successful native or scale probe.


## Persisted source remote-history report selector

`transfer_get` also accepts exactly one `historyRequestId` when the explicitly registered local MCP transfer has a configured `sourceTaskDb`. It reads one already-persisted `SourceRemoteHistoryReport` through the existing source journal fence and returns `observationScope: sourceRemoteHistory`, the configured request ID, and either the report or `null` when no row exists. The selector never contacts the peer, opens the target Journal or target file, creates a task, changes task state, or turns `remoteAckDelivery: unknown` into an ACK claim. Mixed selectors, nil or malformed IDs, missing source database configuration, and tampered report rows fail closed. `transfer_reconcile` and automatic retry remain absent from the tool catalog.

The final 220-input verification passed Linux **17 targets, 1141/0/27** (library **1079/0/26**), docs **7+99**, default gate **1/0**, CI **13/13**, and same-source Windows native MCP/source-journal **41/0/1**. Directed MCP **26/0/1**, source journal **15/0**, strict Clippy/fmt/diff and explicit MSVC compilation also passed. Counts, rejected cfg/tool rounds, read-only scope and source-capture timing are recorded in [the current readback report](../verification/fleet-mcp-history-readback.md). Evidence remains under `artifacts/3dv0-main-development/mcp-history-report-v1`; this does not close remote-query orchestration or public two-host TLS.
