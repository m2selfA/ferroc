# Cooperative cancellation with retained checkpoints and recovery — #80

**Integrated, uncommitted and unreleased.** The current 242-input working tree matches the qualified candidate byte-for-byte. Exact 7-file edits plus one new test module passed reverse-patch, formatting and diff checks. Base HEAD56d96582 and preview.8 tag9bf654cc remain unchanged.

## Behavior

Explicit `transfer.cooperativeCancel` can accompany named-target `retainedCheckpointBytes` and a single MCP source recovery round. Default false remains immediate local cancellation. Source still requires MCP task ownership, and recovery MCP requires the same fenced sourceTaskDb and exactly one approved source round. Target chooses its own opt-in. Anonymous checkpoint mode, mixed fresh/recovery target cadence, invalid intervals and missing source DB still reject.

The same ResumeSetupLease consumes actual setup ephemeral, BOTH recovery proofs and route ticket. The same SourceWindow/HostReceiver enters the existing pump; no new trust anchor, grant, IO owner, schema or wire type. Target checkpoint cadence reuses the original-file writer. User cancellation remains separate from Runtime/session hard shutdown. Valid peer stop records this source generation as Interrupted; only the original authenticated completion receipt records PeerReportedCompleted. A journal failure returns an error, not a successful typed stop. Killing/dropping a worker can still leave Started; no new crash-result inference is claimed.

Target stop records CancelRequested/current logical coverage, releases File/host Operation and returns authenticated cleanup-retained status. Checkpoint, reciprocal migration links and full allocation remain. A new fenced owner cannot revive CancelRequested via recovery. Migrated receivers remain outside ordinary local disposal eligibility. No source-authorized deletion, cleanup ACK, debt release, settlement rollback or auto-retry.

## Directed verification

Linux: config 26/0, MCP 29/0/1 ignored helper, source history 15/0, recovery 46/0 including four new TCP/WS tests. Strict Clippy, default compile and explicit MSVC check exited 0. These groups overlap full regression and are not added to its count.

Windows: Linux Rust 1.100 xwin build, explicit x86_64-pc-windows-msvc, executed natively on CAP00. Six disjoint groups: config25, MCP29+1helper, history15, recovery46, tasks21, Runtime9 — **145/0/1**. Loaded image SHA/path and original HANDLE creation FILETIME checked per group; exact PE enumeration matched parent logs. Five forged exit/timeout/PID/image/generation records rejected.48 originals independently replayed on3dv0. This is directed Windows evidence, not a new full Windows gate.

New WS cases cover prefix Some(0)/65536 before suffix,65536 suffix advancing checkpoint to131072, lost stop reply/source unknown, and normal completion with receipt parity. Different-fence takeover after cancel fails with the entire row unchanged. A real setup/route/MCP DATA-gate case verifies fresh named checkpoint cancellation and full retained debt.

Linux full verification subsequently completed:17 targets **1254/0/33**, main library **1190/0/32**, independent default **1/0**, doctests **7+101**. The shared verifier bound277 inputs (242Rust/Cargo),20 actualELFs and64 original exit receipts; strictClippy, formatter and verifier tests passed. Independent controller replay checked462 originals and5 parent-log forgeries. The totals are unique per actual test image; nested child summaries are excluded. No current-source full Windows or release qualification is claimed.

## Stock process evidence

Optimized Linux CLI `cdde38eeb2692a1baee422908850c3f365f7ab7cd4959e64f9f44622d9e7dea2`;242-input manifest `93a37bc4dc4c50f48b8fb446f3e75cdf77ae7507a8420f1e12640782ef93a3f3`.

64MiB fresh transfer persisted4MiB checkpoint; old target was SIGSTOP-observed/SIGKILLed and old source confirmed exited. Product `fleet-inventory --recovery-draft --propose-next` generated an unapproved new JobSpec/grant/role bundle. Fixture operator independently installed exact source/target/relay approvals. New processes/MCP task recovered original stage and advanced checkpoint to8MiB. Fixture bound actual target PID/startTicks/ELF, temporarily SIGSTOPed the Linux target at that checkpoint, sent MCPcancel, then immediately SIGCONTed it to process Cancel.

Actual stop:10,158,080 logical bytes. Source current task Interrupted with authenticated peerStop, source recovery generation1 Interrupted/revision2, target CancelRequested/no receipt/no destination. Full64MiB+1slot debt retained. Target schema13 preserves old migration origin and new successor with identical reciprocal link and original FileID/dev+ino. New checkpoint SHA and full residual bytes match source. Source history contains no live peerStop/completion; DATA ACK stays Unknown. Cancelled recovery draft refuses without row/stage changes; read-only disposal plan reports full debt.9 long-lived process images/exits retained; fixture termination is not natural-exit evidence.

Independent re-encoding of JobSpec/grant/resume-condition matches proposal, raw SQL digest, both admission/stop events and source history.208 closed originals, including rejectedv1/v2, replayed on Windows controller.10 forgeries rejected: completion/debt/revival/missingmigration/sourcecompletion/livehistory/ACKdelivery/cleanup/stalecheckpoint/wrongreceived. Same-host stock restart/MCP only; no two-host or Windows-stock resumed cancellation claim.

## Retained failures

- linux-v1: nonexistent test migration getter, compile101/no test execution.
- linux-v2: new nested fixture futures exhausted default stack/SIGABRT; original ELF/source/log retained. Fixed by boxing fixture futures, without stack/deadline increases; subsequent default-stack WS4/0 passed.
- stock-v1: overbroad fixture replacement enabled cooperativeCancel on automatic bootstrap source. Product correctly rejected before DATA without MCP owner. v2 restricted option to recovery generation.
- stock-v2: cooperative recovery worked, but final disposal-plan omitted separate DB-parent allow-dir. Whole round rejected. v3 added only testDB parent to that local read-only invocation; transfer policy unchanged.
- Audit wait600000ms exceeded tool maximum300000ms, rejected before audit. Native producer unaffected; original145/0/1 then audited directly. Other syntax/search/argument failures remain tool records, not product passes.

Final evidence:462 Linux full originals +48 Windows directed originals +208 stock originals =718 sealed files across three separate archives, with5+5+10 audit controls. Counts describe archive members, not additional product tests. Both platforms report zero owned executable processes; existing3dv0 productionPID7948/startTicks122248/imageSHA unchanged. Source and retained stage data remain.

Managed backup registration timed out twice; a subsequent read-only query also timed out. No backup ID or success is claimed and no lock was removed. Original241-source archive SHA `b7b96244d969303262a27e6ddc5814eeca6432ce42029e796266441a3ce60359` is independently stored on3dv0 and controller; every baseline file was checked against that archive before integration, and exact reverse patch remains valid. These existing recovery bytes are distinct from managed-tool registration.

Final joint ledger `acceptance.json` SHA-256: `e907bfe4bb5663dec37baec2fb9e5b6b65e4e66eab1c9eae7bebdfd1208a0fde`.

Evidence root: `artifacts/3dv0-main-development/resume-cancel80-v1/`; full manifest `93a37bc4dc4c50f48b8fb446f3e75cdf77ae7507a8420f1e12640782ef93a3f3`. This qualifies the stated implementation, native directed and Linux stock restart path. Two-host resumed cancellation, Windows-stock resumed cancellation, fullWindows candidate and release qualification remain separate. No new network cleanup acknowledgement is required to interpret the existing local/peer/retained/unknown results. No commit/push/tag/production change.
