# Authenticated remote target-history query: contract and native component status

**Current status (including #146).** Explicit history queries reuse the opt-in Relay/WS path: v1 retains four stages, and both roles may explicitly negotiate v2 source-signed result acceptance. Stock CLI query and bounded caller-approved retry are implemented (#129); source-side report persistence and the offline `transfer_get(historyRequestId)` selector are separate capabilities. GUI local HTTP MCP (#133) and, in the uncommitted 226-input candidate based on HEAD `235724a` (#146), explicitly configured stdio MCP expose `transfer_reconcile` start/get/cancel. The stdio entry requires both `--fleet-setup FILE` and `--home HOME`, leaves the default 25-tool catalog unchanged, and does not pair or query automatically. Its evidence is local authenticated loopback Relay/WS only; see `../verification/fleet-history-stdio-mcp.md` and `../verification/fleet-history-mcp-action.md`. Public two-host HistorySession TLS remains blocked by current routing reachability (#132): 8441/8443 are not safe history routes, 8444 is plaintext, and 9444 is externally unreachable. Source-local durable request admission is bounded and does not provide global/target-wide replay protection. The original DATA ACK remains `Unknown`; a target history result does not prove ACK delivery, current bytes or publisher durability. #79 remains open for public two-host TLS and broader operational qualification. Historical milestones below retain their original scope.

## Current code evidence

- `src/fleet/mcp_transfer.rs` keeps the source task table and may read `SourceTaskJournal` after process restart. Its historical return is `observationScope=sourceHistory`; `remoteAckDelivery=unknown`. It deliberately does not reconstruct a live `PeerCommitObservation` from serialized bytes.
- `src/fleet/source_task_journal.rs` stores source-side task/recovery history and supports local, fence-gated lookup by task ID or stable `(transferId,fileId)` key. It is not the target `hostDb`.
- `src/fleet/journal.rs` owns target-local `Snapshot.receipt()`. `LocalTargetHistory` is a separate, fence-gated descriptive view; it does not send a query or establish that the source received the final ACK.
- `src/fleet/control.rs` contains the legacy E2E `StatusRequest` enum kind, and `src/fleet/source_window.rs` can observe a peer-authenticated `Status`. The normal `HostReceiver` DATA API exposes READY/ACK/renewal handling but no post-process Journal query handler. These types alone are not a remote history service.

Therefore, `transfer_get` reads source-local current/runtime state, persisted source-task history, or an already-persisted authenticated remote-history report. Its new selector does not start a remote query or establish delivery of an original DATA ACK. Reading target SQL over SSH, querying a colocated target DB from the source, inspecting an existing target file, or trusting a copied MCP snapshot are not product-side remote reconciliation.

## Local-reader prerequisite correction (#115)

The target-local observation previously reached `Journal::attach_inner` through `db.journal()`, inadvertently requesting SQLite write admission. That local-only defect is corrected with existing-schema validation and a single `DEFERRED` read transaction for the row and its migration anchors. Native query-only/WAL-writer and corruption controls are recorded in `../verification/fleet-local-target-history.md`. This does not implement the remote operation below or change `transfer_get` networking.

## Active-data status is not a history-query shortcut

The frozen source's actual call chain closes this boundary:

- `control::Status` can carry a receipt, and `ControlBody::StatusRequest(Empty)` exists, but neither declaration opens a target Journal or creates query authority.
- `relay_io::run_target_inner` dispatches DATA, renewal and FINISH. FINISH consumes the live receiver into settlement, attempts the final ACK, briefly observes peer close, drops the finished owner and returns. A status request falls through to the explicit DATA/FINISH-only refusal. There is no post-terminal history resolver in that pump.
- The existing `/ws` session keeps connection-scoped setup owners and worker JoinSets. On session retirement it drains the original workers and drops the live crypto owners before retiring the backend. Historical JSON and a surviving relay login cannot reconstruct those owners.

Consequently, do not authorize an after-restart query by replaying an old `FileGrant`, reviving an expired setup lease, installing a fresh DATA round merely to read history, or attaching a Journal lookup to the old status enum. The next implementation must specify an explicit, bounded **query-only local approval** for the exact existing peer/job digest and a new authenticated request scope. Whether its transport uses the existing control session or a separately named opt-in operation on that session remains a design decision; no new endpoint, permission or implementation is established by this document.

The #116 Windows full-source gate runs independently of this design refinement. These are static call-chain findings, not native remote-query acceptance.

## Historical proposed narrow query (design snapshot preceding #120/#121)

The only remote fact in scope is a target agent's own historical Journal row, read locally on the target under its existing owner fence. The reply must carry the row's exact approved `JobKey` and job digest and may describe `Snapshot.receipt()` as **target-local recorded history**. It must not export file paths, grant secrets, bearer tokens, owner/fence identifiers, raw SQL, or a target file handle.

Source-side eligibility is derived from an existing source journal row, not from caller-supplied target identifiers alone. Before a request is sent, source and target must agree on exact `transferId + fileId + jobDigest`; the returned key/digest must exactly match the source row. The query has a fresh non-reusable request ID/nonce, a short local deadline, bounded DTO, and a result bound to the authenticated peer device and current session scope. A mismatch, replay, expiry, peer drift, missing row or transport failure returns an explicit unresolved result—never `targetNotSettled` or “no receipt” by inference.

## Authority and evidence rules

1. The target-side resolver runs inside the existing target Runtime and owner-fenced host database. It uses a read-only existing-schema path and does not reopen or hash the target filename.
2. Query authorization uses the existing local device pin, endpoint, role/policy and current authenticated session. No wire body can select a new peer, lease profile, clock, grant, target DB or filesystem path.
3. The query is strictly observational. It cannot allocate a stage, resume data, publish, change Journal rows, alter debt, extend a lease, or manufacture a source `PeerCommitObservation`.
4. Results retain independent labels: `sourceHistory` for the source process's stored observation, and `targetSettledLocally` only for a target-signed/peer-authenticated response backed by the target's same-DB Journal read. The source cannot upgrade the target fact to “source received ACK.”
5. `remoteAckDelivery` remains `unknown` unless a separate source-authenticated fact proves delivery. A successful query showing a target receipt does not retroactively prove final ACK receipt, current file bytes, or publisher durability.
6. Query timeout, disconnect, authentication failure, or a target that has restarted without an authorized running query handler all remain `unknown`; there is no automatic retry/reconnect and no “not found” downgrade.

## Historical integration boundary at #121 (before transport implementation)

The existing setup/data path is a candidate transport, not yet an approved design. Before implementation, verify that one already-configured relay/listener and current target Runtime can route a bounded query after the data task is terminal, while preserving the existing trusted source/target identity, avoiding DATA lease renewal and leaving existing permissions unchanged. Any new query-only approval must be separately explicit; it cannot be inferred from the existing session. If the existing session cannot do that, stop and present the minimal protocol/API change separately; do not smuggle network I/O into `transfer_get` or add an implicit relay service.

Prefer a separately named, explicitly invoked reconciliation operation over making the read-only `transfer_get` selector silently perform network I/O. It may be an optional `transfer_reconcile` operation on the existing MCP/Runtime surface only after its local opt-in, peer/session binding, idempotency, timeout, duplicate-query and stop/drain contracts are reviewed. Default builds and unconfigured agents must remain unchanged.

## Required verification before claiming remote reconciliation

- Same-process source and target real relay fixture, then separate OS-process source/target with restart between transfer and query; bind each result to exact image hashes and process identity.
- Positive: lost final ACK after target Completed receipt; authorized query returns exact target receipt; source history remains unchanged and query result stays distinct from source ACK delivery.
- Negative controls: wrong device, wrong `fileId`, same IDs with different job digest, wrong session/scope, replayed nonce, expired query, peer revocation/endpoint drift, unknown job, missing target host owner, malformed/oversized reply, concurrent database writer, target restart without an active Runtime handler, requester cancellation and shutdown.
- Every negative request must leave SQL rows, target file/stage bytes, debt and source-history rows unchanged. No query may call `prepare_commit`, publish, mutate completion state or generate a final ACK.
- Keep local target history DTO tests, source-history restart tests and live remote-query acceptance as separate evidence tiers. SSH/controller-side inspection is only test audit evidence, never the product query result.

At this historical design-plan snapshot, #79 remained in progress and #80 stayed blocked pending those gates. The current implementation status and remaining public-TLS boundary are summarized at the top and in the later #146 section; `remoteAckDelivery=unknown` remains the safe state when original DATA ACK delivery is unobserved.

## Historical implementation snapshot at #121: native approval, crypto and resolver

The revision2 material below remains the historical design contract and its sealed36-file record. #120's native approval/source-history eligibility and closed crypto owner are qualified on their own214-input source; #121 adds an explicit existing-object target approval and confirmed native same-fence history resolver on216 inputs. See `../verification/fleet-history-query-owner.md` and `../verification/fleet-history-query-resolver.md` for their independent source and evidence scopes. These native components do not constitute remote history-query or lost-ACK acceptance.

At the #121 snapshot there was not yet a `fleetHistoryProtocol`/`fleetHistory` WS dispatch, reconciliation MCP action or persistent peer-query report; later increments supersede that status. At that point, `approve_target_history` pinned an existing private database's original File/parent under local Policy; it performed no SQL/fence admission before Confirm. The confirmed ticket could then consume that object approval through the same Runtime's attached host or a new native read-only fence. The old descriptor-only `approve_target` remained unable to read target SQL. Caller-supplied LocalTargetHistory was not authority. Query results retained recorded phase/receipt separately and kept `remoteAckDelivery=unknown`.

Source eligibility is a real read at approval time, not a continuous DB snapshot. The later network adapter must obtain a fresh native approval at activation rather than accepting old sourceHistory JSON. #121's existing-object binding and final rechecks provide native read-sequence/object evidence, not an immutable snapshot or external-writer sandbox. Existing DATA clocks, permissions and services remain separate. The32 historical scenarios remain the end-to-end plan: native subcases have real results in #120/#121, while actual remote-query scenarios remain unexecuted.

## Revision 2: historical implementation contract after static chain closure

This revision is a proposed implementation contract, not a new query capability. It was prepared while #119's ae8f-source Windows native suite remained running; no Rust/Cargo input is edited. The earlier statement about #116 refers to its historical source cohort. Current source identity is `ae8fff5423e0ab0ef96dbb0330c5201d4e0e41da3a4ca168810ca489ded452d7`.

### Two additional constraints established from actual source

`SourceTaskHistory` preserves `JobKey` and `job_digest`, but does not persist `source_device` or `target_device` as independent fields. A `HistoricalPeerObservation` contains a binding only when that optional observation exists. In the lost-ACK case it may be absent. Therefore a persistent row alone cannot select or authenticate the original target peer.

For the initial implementation, require a **native/local query approval carrying the complete original JobSpec**, an explicitly selected current peer fingerprint and endpoint slot. Recompute the JobSpec digest and key, and require exact equality to the existing source history before any network request. JobSpec already binds both device digests. The full local preimage is never transmitted as a query or used as a FileGrant. This avoids silently deriving a target from bare stable keys, and avoids inventing a stored original key pin that the legacy row does not contain. The explicitly selected current key authenticates the new query; it is not represented as proof of which private key signed the original settlement.

`FleetHost::open` calls `OwnerFence::open_connection`, which configures WAL/FULL, then `db.journal()`, which may initialize schema. It is not a cold read-only query entry. For an already attached host, use only its existing `observe_local_history` capability. For a cold, explicitly approved database, use a dedicated reader that owns the same native fence and existing `open_observation_connection` (READ_ONLY, zero busy timeout, query_only), with existing-schema validation only. It must not call the writable Host constructor, source-journal `open`, resume/recover, schema migration, `journal()`, absence release or publication. An already held fence means unresolved/unavailable, not permission to force takeover. A new read-only lock holder is not a stopped-owner recovery event.

### Explicit opt-in on the existing service

The existing `/ws` agent connection is the selected transport candidate. A separately named, optional `fleetHistoryProtocol:1` capability and `fleetHistory` application frame would be added to that connection only when an explicit local query backend is installed. The relay needs a corresponding explicit opt-in on its **same Relay/Store/listener**. Default routers, agents and existing setup/DATA flags alone do not imply history permission; no extra service/listener or automatic endpoint discovery is needed.

Relay routing identity must come from authenticated sockets and their current connection generations. Validate both current device-token hashes, pause/revocation and negotiated capabilities before enqueue and again before actual write. The relay forwards bounded query envelopes and never claims to validate the target's private DB or settlement. Query metadata must not add paths, host DB selectors, pins or time authority supplied by a peer.

The only operator-facing network action should be an explicitly invoked, separately named reconciliation operation after native local approval. `transfer_get` stays source-local and does not silently start network I/O. Until that operation is implemented and live-qualified, no new tool appears in the catalog.

### Query-only authority and fresh cryptography

Use a closed native `LocalHistoryQueryApproval`, distinct from `ValidatedGrant`, `SetupLease`, `ResumeLease` and DATA registration. It binds the exact original JobSpec/key/digest, local role, local IdentityStore, explicit expected current peer fingerprint, endpoint slot and current Runtime/backend scope. Source history eligibility is rechecked before start. Target DB choice is local-only and fixed by its approval; no wire field selects a DB or filesystem path. Reuse the existing current identity/pin/endpoint trust checks, not the old transfer's expired lease or serialized owner.

A signature over history is not confidential on an opaque relay. Introduce fresh per-query X25519 material and separate HKDF/AEAD domains; do not retain, derive or revive old DATA keys. Keep the existing auth-suite2, setup/resume canonical bytes, control frame kinds, FileGrant permissions and golden vectors unchanged.

The proposed exchange has four bounded messages:

1. **Offer**: source signs the exact key/digest, both approved device and identity keys, random request ID, source Runtime scope and fresh source ephemeral. Target validates its independently installed exact query approval and signature before creating a bounded pending owner. It does not read SQL yet.
2. **Challenge**: target signs the Offer hash, its current backend scope, fresh challenge nonce and fresh target ephemeral. The challenge binds the whole original Offer; it supplies no remote time authority or filesystem handle.
3. **Confirm**: the original source owner verifies Challenge against its explicit target pin and active local deadline, then authenticates the exact Offer/Challenge hashes using the fresh query key and a closed `readLocalTargetHistory` body. Target must verify this fresh challenge response before consuming query-only authority and reading history. Replayed old Offers alone therefore cannot trigger a history read after target restart.
4. **Result**: after one same-fence read transaction and a final local trust/deadline/scope check, target returns a bounded AEAD-protected response bound to the entire exchange. Only the pending original source owner may accept it. The result remains a peer-authenticated report of target-local historical metadata, not current target bytes, original ACK delivery or a reissued CommitAck.

Each handshake phase has a distinct closed signing/authentication domain. Expose only typed message signing, following the existing setup/resume pattern; do not add an arbitrary-byte identity signing oracle. Direction-specific query keys and at-most-one encryption per phase prevent nonce reuse. Duplicate delivery in the same active scope may return the exact cached ciphertext; it may not reread SQL, reencrypt under a reused key/nonce, extend a deadline or claim a fresh observation. Retired, different-scope, restarted or nonidentical duplicate rounds are rejected. Private ephemerals and pending owners are never serialized or reconstructed from history.

Use only local monotonic deadlines for this new short query scope; there is no wall-time import from the peer and no extension of a past job deadline. Proposed limits reuse the existing control-plane scale: four active per local backend/device, 64 spent/history entries with no eviction, 30-second total round and 5-second write reporting. Limit each decoded query frame to 8KiB before full deserialization. Relay combined setup/query admission and queue accounting must preserve the existing overall bounded budget rather than quietly doubling it. These are proposed query limits, not a change to DATA's existing deadlines or a hard-real-time guarantee.

### Read, trust and shutdown ordering

Do not hold the Runtime registry/fs_gate while waiting on a DB mutex or native fence. Check the installed query approval and current trust under the established registry→gate order, release those locks, then perform the single bounded same-fence read transaction in an owned blocking operation. Release DB state before the final registry→gate check and reply encoding. Recheck the same approval owner, source/target pin, endpoint, deadline, cancellation and Runtime/backend generation before emission. Revoke, shutdown, drift or deadline expiry after the read suppresses the reply; it does not change rows or reverse historical settlement.

An explicit stop first cuts query admission, cancels unstarted pending owners, then drains actual query workers/writers through the existing Runtime/session lifecycle. Do not report drained while a handed-off worker is still reading or writing. No idle owner may resurrect on reconnect. Failure, cancellation or Drop never deletes a target/stage, releases debt, marks a source transfer complete or schedules a retry.

### Result semantics and persistence

Return separate observations: unchanged source-local history; a newly authenticated target-history report; and an explicit unresolved query outcome. The historical target report includes only exact JobKey/digest, recorded phase, optional receipt and `remoteAckDelivery=unknown`. If phase changed to Unknown on restart but the same DB still retains a historical receipt, report those two facts faithfully rather than requiring or manufacturing a current Completed phase. A successful read without a receipt means only that this read produced no receipt; missing rows, DB contention/corruption, authorization/transport failure or unsupported capability remain unresolved and cannot become `notSettled` or “file absent.”

Do not convert the reply to `PeerCommitObservation`, change a stored source TaskPhase to completed, replace sourceHistory, or generate CommitAck. In the #121 proposal, the first live version could keep the reconciliation result in its explicit current query object; subsequent work added a separately versioned descriptive report with query provenance. Loading that report uses a historical scope and does not recreate a live authenticated owner. The current report and MCP entry status is summarized in the later #126/#146 sections; it does not by itself close #79.

### Planned verification matrix

At this #121 planning snapshot, the machine-readable companion had **32 planned scenarios**; execution status has since advanced and is recorded in the later implementation sections. They cover true lost-ACK receipt lookup, source/target process restart, legacy source rows without peer observation, identity/key/scope substitution, nonce replay, confidentiality/tampering, frame limits, real WAL/read-only/fence behavior, lifecycle races, default-off capability, combined capacity, unchanged golden domains and independent canonical/signature verification. Every applicable scenario requires target DB/schema/journal mode/rows, stage/target bytes, debt and source history to remain unchanged. Native Linux/Windows components, independent processes, two-host TLS and persistent report readback stay separate gates.

The safe next coding increment in the #121 proposal was the typed query-only approval and closed canonical/cryptographic owner, followed by the resolver and an optional transport/MCP adapter. Those increments were implemented later and are documented below. This historical plan does not close parent #79 or release dependent #80.


## #124 implementation and verification update

The existing authenticated `/ws` transport now has an explicit history capability marker. `fleetHistoryProtocol:1` is accepted only on routers carrying `HistoryRouter`, which is mounted by `router_with_fleet` and `router_with_local_route_approvals`. `router_with_setup` and the stock router do not carry the marker. The client has a separate `hello_with_history` constructor and stock `hello` remains history-off.

`history_relay.rs` forwards bounded `fleetHistory` offer, challenge, confirm and result envelopes through the existing `Outbound` queue. Sender identity is taken from the authenticated socket and inserted into `fromDevice`. Both sender and recipient are checked against current token rows, pause/revocation state, negotiated capability and connection generation. Queue exhaustion fails closed with `try_send`. The relay does not validate grants, signatures, database rows, query approvals or result semantics.

The final source gate passed with **17 targets, 1104 passed / 0 failed / 26 ignored**, including **1042/0/25** in the main library. The history relay positive case and default-router negative case each ran and passed. Existing setup/data relay tests passed in the same full run. Default and fleet-only checks, rustfmt, strict clippy and an explicit MSVC target check passed. The final source manifest contains 219 Rust/Cargo inputs. Key final source hashes are recorded in the acceptance ledger.

The final source gate required four independent rounds. v1 was superseded when the history marker was added. v2 failed in the history positive fixture because the manual router omitted the marker and produced **1041/1/25**. Adding the marker exposed a second type mismatch between `Arc<HistoryRouter>` and the extracted zero-sized marker. v3 passed the history case but was superseded by the `socket` eight-argument clippy failure. `SocketOptions` closed that quality gate and v4 is the final source-bound round. These rejected rounds remain in their original evidence roots.

This closes the existing Relay/WS opt-in transport plumbing only. No agent session installs a backend automatically, no MCP or HTTP tool was added, no target Journal is queried over the wire, and no lost-ACK, independent-process, two-host TLS or remote reconciliation claim is made. #79 remains open for backend binding and live reconciliation evidence.


## Relay/WS opt-in transport increment (#124)

The current tree now contains a narrow relay forwarding increment on the existing `/ws` listener. An explicit `fleetHistoryProtocol:1` hello capability is accepted only when the router has the existing fleet setup extension. The welcome repeats the capability only for that opted-in connection. The stock router, stock hello, default tool catalog and existing `fleetSetupProtocol`/`fleetDataProtocol` paths do not advertise it.

`src/fleet/history_relay.rs` accepts only a bounded `fleetHistory` envelope with one of `offer`, `challenge`, `confirm` or `result`. The relay takes the sender from the authenticated socket and current generation, validates the current token row and pause/revocation state on both enqueue and delivery, requires an opted-in recipient, inserts `fromDevice` itself, and uses `try_send` so queue exhaustion fails closed. It does not verify grants, signatures, query approvals, database state, result semantics, or file authority. A stale replaced socket cannot receive a queued frame because delivery rechecks its generation.

The native `relay::setup_control::tests::native_history_protocol_is_explicit_bounded_and_socket_authenticated` case forwards an offer from source to target and a result back over two authenticated opted-in sockets. `relay::history_control::tests::history_envelope_requires_bounded_explicit_peer_and_payload` validates the envelope boundary. `default_router_does_not_negotiate_history_protocol` confirms the stock router does not advertise the capability. Default and fleet-only compilation, all-feature compilation, rustfmt and strict clippy pass.

This increment is transport plumbing only. No agent session automatically installs a history backend, no MCP tool or HTTP route was added, no query result is read from SQL, and no lost-ACK or two-host reconciliation claim is made. The next gate must bind the existing `HistoryQueryBackend` to an explicitly approved agent connection, then execute independent-process and TLS lost-ACK cases before #79 can close.


## #125 explicit agent-session binding update

The existing Relay/WS transport now has an explicit native `HistorySession` adapter in `src/transport.rs`. A caller must provide a pre-approved `HistoryQueryBackend` together with its `HistoryQueryOutbox`. The adapter verifies that both objects carry the same scope and peer binding, consumes the session once, and does not reuse it after reconnect. Stock agents and existing `run`/`run_with_setup` entry points remain history-off.

The adapter advertises `fleetHistoryProtocol:1` only for that explicit session. It converts each backend Envelope into the existing bounded `fleetHistory` relay request, waits for the actual WebSocket send, then calls `report_written`. On receive, it trusts only the relay-inserted authenticated `fromDevice`, and passes the complete inner Envelope through to `HistoryQueryBackend::receive`. The inner `version`, request ID, stage and encrypted body remain intact. The initial implementation accidentally forwarded only the encrypted body. The real target backend rejected that frame before SQL, and the source ended with `WriteUnavailable`. That rejected round is retained in the #125 verification record.

A same-process real WS test now drives a source and target backend through two authenticated agent sessions and the existing `HistoryRouter`. Backend work is queued before session connection, the four encrypted phases complete, the source returns target-local history with `remoteAckDelivery=unknown`, and the target reports `TargetReplyWritten`. The relay/setup group passed 11/0 and the backend group passed 24/0. The current serial all-targets gate passed 1043/0/25 in the main library with zero integration failures.

This is explicit session plumbing only. It does not add MCP or HTTP operations, automatically install a backend, retry or reconnect, persist a remote report, query target history after process restart, or qualify lost-ACK recovery, independent processes or two-host TLS. #79 remains open.


## #125 independent process update

The explicit `HistorySession` binding now has a separate-process positive verification. `relay::setup_control::tests::independent_agent_processes_drive_history_backend_over_authenticated_ws` launches source and target as separate child processes from the current test image. The parent prepares a real settled target Journal row and source task history, starts the existing loopback Relay with `HistoryRouter`, and passes each child its own persisted identity root, peer fingerprint, exact JobSpec, source/target database path and request ID.

Each child reopens its identity store, constructs a new Runtime history scope and backend, and connects through an authenticated WebSocket session. The source receives an `authenticatedTargetHistoryAtQuery` result with the target receipt matching the actual settlement receipt field by field. `remoteAckDelivery` remains `unknown`. The target reports `TargetReplyWritten`. Parent-side before/after byte comparisons show unchanged source journal, target Journal and target file contents. The directed process test passed, and the same test passed again in the current serial all-targets run.

Current-source v3 evidence is in `artifacts/3dv0-main-development/history-session-v3`. Its main library result is **1044 passed / 0 failed / 25 ignored**, every integration target has zero failures, and explicit `x86_64-pc-windows-msvc` check exited 0. The preceding default-concurrency round with two setup-config environment races is retained as rejected evidence. The next #125 gate is the negative lifecycle matrix for result loss, disconnect, restart, duplicate/expiry, revocation, endpoint drift and certificate rejection, followed by two-host TLS and persistent report design.

## #125 v4 negative lifecycle update

The independent process fixture now includes a recipient-unavailable negative. A source child starts with a real local source-history approval while the target recipient remains disconnected. Relay closes the unavailable route, the source records an expected `history query interrupted or failed` result, and source Journal, target Journal and target file bytes remain unchanged.

The fixture explicitly classifies the corresponding session-close error as part of the expected failure. The positive path also uses a one-second source startup delay after backend creation so target can complete authenticated WebSocket login before source sends its queued offer. Backend creation still precedes source session creation. This removes an observed startup race without changing product routing or adding retry behavior.

The v4 current-source serial gate passed **1045/0/25** in the main library with zero integration failures. Explicit MSVC target check, fmt, diff-check and strict clippy passed. Independent target-settled lost-result, process restart, duplicate/expiry, revocation, endpoint drift, certificate rejection and two-host TLS remain open.


## #125 v5 target-settled lost-result negative

The independent process fixture now includes a target-settled/source-unresolved case. A test-only relay switch drops only `result` frames after normal authenticated source validation and recipient validation. The target child completes its local backend operation and reports `TargetReplyWritten`. The source child does not receive the final result and exits with the expected `deadline has elapsed` error. Source Journal, target Journal and target file bytes remain unchanged before and after the run.

The switch is compiled only for tests and does not change production relay forwarding. Offer, challenge and confirm frames continue through the real HistoryRouter. This negative distinguishes a target-local completion with lost result delivery from an unavailable recipient and from target-side failure.

The v5 current-source serial all-targets gate passed **1046/0/25** in the main library with zero integration failures. Explicit MSVC target check, fmt, diff-check and strict clippy passed. Automatic retry, persistent remote-report reconciliation, process restart recovery and two-host TLS remain open.


## #125 v6 process-restart explicit requery

The independent fixture now runs two process generations. Generation one drops the target result after target-local completion, so target reports `TargetReplyWritten` and source ends with `deadline has elapsed`. The relay and both child processes are then closed.

Generation two starts a new relay/listener and new source and target Runtime processes. It reopens the same persisted identity roots and source/target databases, creates a fresh request ID, and explicitly recreates both local approvals and HistorySessions. Source receives `authenticatedTargetHistoryAtQuery` with `remoteAckDelivery=unknown`, target reports `TargetReplyWritten`, and source/target database bytes plus target file bytes remain unchanged across both generations.

The rejected fixture lineage includes an initial target identity-root inheritance error and a source bearer-token inheritance error. The final configuration binds target device `b` to `identity-b` and `token("b")`. The v6 serial current-source gate passed **1047/0/25** in the main library with zero integration failures. Explicit MSVC target check and strict clippy passed.

This is explicit operator-driven requery after a new process and relay generation. It does not add automatic restart recovery, retry, persistent remote-report reconciliation or two-host TLS.


## #125 v7 expired approval cannot reactivate HistorySession

The independent process fixture creates both local approval owners and their HistorySession backends, waits 31 seconds, then attempts the authenticated query. The approval budget is 30 seconds. Both processes return the generic non-empty worker error `history query interrupted or failed`, with no session error and no successful result. Source Journal, target Journal and target file bytes remain unchanged.

The initial error-specific assertion was too narrow because the worker intentionally redacts the concrete expiry cause. That rejected fixture round remains archived. The corrected test records the full child result and binds expiry to the explicit 31-second delay and 30-second approval budget.

The v7 current-source serial gate passed **1048/0/25** in the main library with zero integration failures. Explicit MSVC target check, strict clippy, fmt and diff-check passed.

This is an expired-approval rejection only. It does not establish automatic retry, automatic restart recovery, persistent remote-report reconciliation, peer-revocation/endpoint-drift/certificate-error handling or two-host TLS.


## #125 v8 duplicate request ID admission

A source and target HistoryQueryBackend were both started with one request ID. Repeating `start_source` and `arm_target` with that same ID returned errors while the original entries stayed `Running`. Runtime shutdown drained the original workers. Source Journal, target Journal and target file bytes remained unchanged.

The grouped impact command initially used an invalid module filter and executed zero tests. It is retained as a rejected tool round. Exact member enumeration and reruns passed, including the duplicate case, owner replay, revoked peer and endpoint drift.

The v8 current-source serial gate passed **1049/0/25** in the main library with zero integration failures. Explicit MSVC target check, strict clippy, fmt and diff-check passed.

This is local backend duplicate admission evidence. It does not establish duplicate behavior across process restart, automatic retry, persistent remote-report reconciliation or two-host TLS.


## #125 v9 peer revocation invalidates pre-approved HistorySession

The source and target child processes create local approvals, revoke their current peers, and then attempt backend admission. Both return `history peer not enrolled`, with no session transport error or successful worker. Source Journal, target Journal and target file bytes remain unchanged.

The first fixture result was rejected because both children reached a dummy network URL. Static audit identified the missing `trust_current` call in `HistoryQueryApproval::backend_admission`. The corrected product path revalidates current identity, pin and endpoint before role-specific admission.

The v9 current-source serial gate passed **1050/0/25** in the main library with zero integration failures. Explicit MSVC target check, strict clippy, fmt and diff-check passed.

This covers revocation before a query starts. It does not cover revocation during an already-running query, automatic retry, persistent remote-report reconciliation or two-host TLS.


## #125 v10 endpoint drift invalidates pre-approved HistorySession

The source and target child processes create local approvals, rotate their approved primary endpoint, and attempt backend admission. Both return `history identity/pin/endpoint changed`, with no session error or successful worker. Source Journal, target Journal and target file bytes remain unchanged.

This reuses the `trust_current` admission check added for peer revocation. Exact peer-revocation, duplicate request and owner endpoint-drift tests also pass.

The v10 current-source serial gate passed **1051/0/25** in the main library with zero integration failures. Explicit MSVC target check, strict clippy, fmt and diff-check passed.

This covers endpoint drift before a query starts. It does not cover endpoint drift during an already-running query, automatic retry, persistent remote-report reconciliation or two-host TLS.


## #125 v11 certificate validation failure does not fall back

Two independent child processes create local approvals and backend workers, then connect to separate loopback TLS listeners serving the test leaf certificate. Their default trust roots reject the fixture CA. Both return the sanitized TLS-class transport error, with no plaintext fallback and no local Journal or target file mutation.

The test uses real TCP and rustls handshakes with explicit loopback proxy bypass. Port refusal is not used as the certificate control.

The v11 current-source serial gate passed **1052/0/25** in the main library with zero integration failures. Explicit MSVC target check, strict clippy, fmt and diff-check passed.

This covers certificate rejection before a history query is delivered. It does not cover certificate rotation, certificate failure during an already-running query, automatic retry, persistent remote-report reconciliation or two-host TLS.


## #125 v13 explicit agent configuration

The existing `--fleet-setup` JSON can now contain an explicit `history` block with `roundId`, `requestId`, and exactly one of `sourceTaskDb` or `targetDb`. Source and target roles are derived from the selected pre-approved round. The configuration loader rejects a wrong database direction, nil request ID, unknown round, relative database path, or both database fields before opening the relay connection.

A configuration with `history` must not enable `dataRoutes` or include `transfer`, even with MCP off. `SetupProvision::load` refuses the combination before opening the identity store or connecting. The explicit native combined-session API is unchanged. See [`fleet-history-acceptance-v2.md`](../verification/fleet-history-acceptance-v2.md#history-only-configuration-guard).

The binary reuses the existing identity, peer, round grant, `HistoryQueryScope`, `HistoryQueryApproval`, `HistoryQueryBackend`, `HistorySession`, and history-only `run_inner` path. The ordinary setup backend and setup round workers are not created for this mode. The backend is created and consumed once for this connection. Ordinary agents and setup configurations without `history` remain history-off.

The v13 current-source serial gate passed **1053/0/25** in the main library with zero integration failures. Setup config passed **19/0**, same-process HistorySession **1/0**, independent process HistorySession **1/0**, and the certificate rejection case **1/0**. Explicit MSVC target check and strict clippy passed. Evidence is under `artifacts/3dv0-main-development/history-cli-v2`.

The v13 record is retained as the pre-live-wiring boundary. The current v14 directed live case starts two actual `ferroc` CLI child processes from the same target binary. Each process loads its own `--fleet-setup` history configuration, explicit token/device identity, persistent identity store, and local database. The target reports `TargetReplyWritten`. The source reports `authenticatedTargetHistoryAtQuery` with the real target `receiptId`, `size: 3`, and `remote_ack_delivery: Unknown`. Source Journal, target Journal, and target file bytes are unchanged after the query. The test log records both child PIDs and the harness terminates them only after observing terminal outcomes.

The full `relay::setup_control::tests` group passed **21/0** on the current source. The current-tree serial all-targets gate then passed **1054/0/25** in the main library with zero integration failures. The preceding **20/1** group is retained as a rejected harness round because the test required an external `FERROC_TEST_BINARY` variable when run as part of the group. The test now searches the current test binary's ancestor target directories for the same `ferroc` binary. The source fixture contains exactly one Job-selector match, and its settled target row is generated before the CLI run with a current valid deadline. Final fmt, diff-check, strict clippy and explicit MSVC target check passed. Evidence is under `artifacts/3dv0-main-development/history-cli-v2`.

This closes the live CLI-configured two-process loopback Relay/WS boundary. It does not establish two-host TLS, persistent remote-report reconciliation, automatic retry, reconnection, certificate rotation or active-query certificate failure handling. v12 and v13 evidence remain preserved separately.


## #125 v15 source-side persistence of authenticated remote history reports

The explicit CLI HistorySession path now holds its completion receiver inside `HistorySession` until the worker reaches a terminal outcome. A source `SourceObservation` can be bound to the configured local `requestId` and written to the existing source task SQLite database. The report stores the actual authenticated wire request ID separately, source and target scopes, transfer/file/job identifiers, complete job digest, target `LocalTargetHistory`, final result digest and a versioned revision. It remains historical description with `remoteAckDelivery=Unknown` and cannot recreate a lease, `CommitAck`, target capability or source completion.

Reports use the new `ferroc_source_remote_history_v1` table in the existing fenced source task database. Writes are atomic and idempotent for one configured request. A different result for the same request is rejected. Body, column, size, job-key, digest and ACK-state checks run on write and read. Readback is available by request or by `(transferId,fileId)` with a bounded result count. The target Journal and target file are not opened or modified by this path.

The wire request ID and configured request ID are recorded separately because the existing approval slot supplies the wire `HistoryOffer.requestId`, while the CLI configuration supplies the local query key. This distinction prevents a report from being read under the wrong identity layer.

Directed verification passed source journal **15/0**, including idempotent write, conflict rejection and reopen readback. The full `relay::setup_control::tests` group passed **21/0/1 ignored**. The current-tree serial all-targets gate passed **1055/0/26 ignored** in the main library, with all integration targets at zero failures. Explicit MSVC target checking, fleet-core check, strict clippy, fmt and diff-check passed. The live CLI test verifies that the source report is readable after both child processes release their database fences. Logs are under `artifacts/3dv0-main-development/history-report-v1`, with setup-control SHA-256 `89009e608c5ff18cb5654f0cad73b6c0d86260ffc3a355649905c51f84b587c0` and full-regression SHA-256 `1d4a921208738c280cf4457af8b956f5f9fc368b09a9251b9bbe0886054137fe`.

This closes local persistence and restart readback of an authenticated remote history report. It does not reconcile a lost final result, prove that a peer consumed a report, add automatic retry or reconnect, handle certificate rotation or in-flight certificate failure, or establish two-host TLS.


## #125 v16 explicit requery after a lost final result

The independent two-generation fixture now binds a source journal to the source HistorySession caller and exercises a target-settled result whose final result frame is dropped by the test-only relay switch. Generation one returns `deadline has elapsed` at the source, reports `TargetReplyWritten` at the target, and leaves the source remote-history table without a report for that configured request ID.

Generation two starts new source and target processes with a new relay generation and a new configured request ID. It performs an explicit HistorySession requery against the same target Journal. The source receives `authenticatedTargetHistoryAtQuery`, persists a `SourceRemoteHistoryReport`, and reads it back after the query. The report receipt matches the target settlement receipt field by field, the configured request ID and authenticated wire request ID remain distinct, and `remoteAckDelivery` remains `Unknown`. Target Journal bytes and target file bytes remain unchanged. Source database bytes change only through the descriptive report row.

The current source also guards `HistorySession` and its completion branch behind `fleet-core`, so the default history-off build compiles without fleet-only types. Default `cargo check`, explicit fleet-core compilation, fmt, diff-check and strict clippy passed. The targeted independent HistorySession group passed **7/0**, source journal passed **15/0**, and the current serial all-features/all-targets gate passed **1055/0/26 ignored** with all integration targets at zero failures. The full-regression log SHA-256 is `522df433388269b4ca2db9be9aabd7279d8e9485322e145f9db040d6399ffbce`. The source diff SHA-256 is `3f8a491b19275dcf5413c50186e7950d4e76f24338dba15eccd5fc88f4766a05`.

The first v16 full-regression round is retained as a rejected fixture round. Its old success assertion still required source database bytes to remain unchanged after the new report was deliberately persisted. The corrected exact test and second full regression passed without changing the product report contract.

This closes bounded explicit requery after a lost final result and persistent source-side report readback. Peer consumption proof, automatic retry or reconnect, certificate rotation, active-query certificate failure, public two-host TLS and a remote ACK state remain open.


## #125 v17 result delivery invalidation during an active query

The relay test path now exposes a synchronization point immediately before a `result` frame is checked and written to the recipient WebSocket. The target result is held at that point, the target device is paused and disconnected, and the relay rejects the pending result through its existing token and device-state checks.

The target still reports `TargetReplyWritten`. That outcome records the local transport handoff into the target agent's relay writer. It does not prove that the result reached the source WebSocket or that the source consumed it. The source terminates with `history query interrupted or failed` and does not produce `SourceObservation`. No new wire stage or production service was added. `remoteAckDelivery` remains `Unknown`.

The complete `relay::setup_control::tests` group passed **22/0/1 ignored**, including the new active-query pause case, the existing lost-result and explicit-requery cases, restart, expiry, peer revoke, endpoint drift and certificate rejection controls. The current serial all-features/all-targets gate passed **1056/0/26 ignored** with all integration targets at zero failures. Strict clippy, fmt, diff-check and explicit `x86_64-pc-windows-msvc` target checking passed. The full-regression log SHA-256 is `1ad0910725c74b6bd937cb3c77f0c19c6e47ab0ff9fddc7400add4d333be111c`, and the source diff SHA-256 before and after the run is `d76a03c187ddcac8e1e2b3ce68d5c46ed3e96d6539f00748562ac0e00f5b70cf`.

The active-query device invalidation test establishes the handoff boundary at result delivery. The following test addresses stock connection teardown.

## Current #128 history-only time admission

The stock history-only selector now returns `LocalHistoryQueryDescriptor`: the loaded local identity, configured peer and exact original `JobSpec`, alongside the configured role, request and database selectors. It does not call `LocalRoundRegistry::local` or construct `LocalSetupApproval`. The separate `HistoryQueryScope` still performs its current trust, role, selector and local-history approval before any query worker starts. An expired original job or an expired structural DATA grant therefore does not require a new DATA lease to read historical observations.

A configuration containing `history` rejects `leaseAuthority`, `dataRoutes: true`, and any `transfer` section. The old round fields remain structurally validated; they cannot install a lease, clock anchor, ticket or setup worker through this path. Ordinary setup and DATA still use the unchanged local time-admission gate, including rejection of an expired grant. Query result acceptance remains distinct from a DATA CommitAck, and `remoteAckDelivery` stays `Unknown`.

The repair and its verification scope are recorded in [history-only CLI time admission](../verification/fleet-history-cli-time-admission.md). The earlier v13/v14 evidence above retains its original source and configuration scope.

## Stock history-only disconnect

The stock CLI enters `run_with_history`. A connection attempt consumes its `HistorySession`. In the original supervisor, a non-fatal transport error could enter the generic reconnect loop after that consumption. The next attempt started without the query backend. A history-only session now uses one attempt and returns its transport failure to the caller. A fresh query needs fresh local approval and a new session. The explicit setup-plus-history entry retains its existing caller-selected retry policy for setup.

The established WSS disconnect regression uses the production client and the repository fixture CA. The source supervisor exits after the loss of its TLS stream, and the target's local write report remains distinct from an authenticated source observation. The four-stage contract continues to leave `remoteAckDelivery=Unknown`. A peer-consumption message would need an independently reviewed wire negotiation and cryptographic contract before it can become a supported outcome. See `docs/verification/fleet-history-session-v1.md` for the controlled run and rejected predecessor.

`--fleet-history` now negotiates through its own `HistoryRouter` mount. An authenticated history hello does not require a setup broker. The stock CLI fixture exercises that route and also checks that setup-only hello remains rejected. On one host, two distinct certificate chains for the same IP were verified with newly started stock agents. The old trust store rejected the replacement chain before any application stream reached the relay. A new explicitly trusted CA allowed a fresh query. Stable report and receipt evidence retains `remoteAckDelivery=Unknown`.

## Native history result acceptance

See [`fleet-history-acceptance-v2.md`](../verification/fleet-history-acceptance-v2.md) for the v1/v2 stock controls, final regression, and platform scope.

The native v2 owner API now requires explicit local selection at both ends through `begin_source_with_consumption` and `accept_offer_with_consumption`. The existing APIs still select v1. An offer's signed version is checked against the local selection. Challenge, Confirm and Result must carry that same version, and the version is included in the transcript and AEAD binding. An absent `history.consumptionProof` selects the existing four-stage v1 transport. With `history.consumptionProof: true`, the source and target each explicitly request `fleetHistoryProtocol:2`. The relay echoes the exact requested version and forwards only between matching versions. No automatic downgrade or retry is performed. Both versions use the existing explicit history listener.

For a v2 result, the target prepends a fresh random 32-byte challenge inside the existing Result encryption. After decrypting the result and validating the body against the approved job, the source uses its pinned Ed25519 identity to sign a closed domain containing the signed Offer digest, signed Challenge digest, exact Result frame digest and SHA-256 of the hidden challenge. The proof carries a 64-byte signature. The target checks it against the context retained by its original reply owner and consumes that owner. Both export and verification recheck the live scope, deadline and pin. Existing v1 results have no proof.

V2 transports the signature as an unpadded base64 `accepted` frame after the target's `result`. The source completion reports its own observation after the local proof write; the target only reports `TargetVerifiedSourceAcceptance` after verifying the proof under the original live reply owner. Missing, corrupted or cross-version acceptance does not yield that target outcome. The acknowledgement conveys no SQL persistence, target mutation, DATA permission or original DATA acknowledgement. The same 30-second budget, read-only resolver and message limits apply. A result is still a historical observation with `remoteAckDelivery=Unknown`.


## MCP readback of persisted source remote-history reports

The existing local `transfer_get` surface now has one additional explicit selector, `historyRequestId`. It is mutually exclusive with task and stable-job selectors and reads an already-persisted `SourceRemoteHistoryReport` from the configured source task database under its existing fence. The response is labeled `sourceRemoteHistory` and includes the configured request ID plus the historical report or `null`. It never performs network I/O, opens target state, starts a task, or upgrades `remoteAckDelivery: Unknown`.

The real stdio MCP test creates a target settlement and authenticated source report, releases the original journal owner, reopens it through a new Runtime, and reads the report by request ID. It verifies the configured and wire request IDs, target receipt, source/target scope, Unknown ACK state, unchanged task table, unchanged target database and file, missing-report null results, mixed-selector rejection, missing database rejection and tampered-row rejection. The #126 directed group passed **26/0/1 ignored**, source journal **15/0**, strict Clippy and explicit MSVC checking passed. This subsection covers only the local persisted-report readback selector, not the later `transfer_reconcile` entry (#133 GUI HTTP and #146 stdio). Network evidence remains limited by the separately documented public-TLS blocker; retry is explicit and bounded, not automatic reconnect.

## Current #146 stdio MCP entry

The uncommitted 226-input candidate based on HEAD `235724a` adds explicit stdio registration of the existing History MCP path. Both `--fleet-setup FILE` and `--home HOME` are required; partial configuration rejects before networking, default stdio remains at 25 tools, and the explicit history configuration exposes `transfer_reconcile` as tool 26. `get` stays offline; `start` begins the approved query, and `get` reads the resulting authenticated target-history report. The implementation reuses the existing Runtime, approvals, HistorySession, retry policy and shutdown drain; it adds no service.

The candidate passed 4/0 directed stdio cases and the serial 17-target regression (1186/0/30), plus default, strict Clippy, explicit MSVC target-check, CI 13/13, fmt and diff-check. The source candidate manifest SHA-256 is `6d128626c5dcaa9ea77456f515381c2ee309fa4604369362996931208ded3d3d`; acceptance ledger SHA-256 is in `docs/verification/fleet-history-stdio-mcp.md`. This is loopback Relay/WS evidence, not public two-host TLS. Target-history results remain historical observations and `remoteAckDelivery` remains `Unknown`; #79 stays open.
