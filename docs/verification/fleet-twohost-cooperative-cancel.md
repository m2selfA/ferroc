# Fresh two-host cooperative cancellation — #80

**Verified for3dv0 native Linux source/relay → delta WSL2 Linux target through controller-owned SSH loopback forwards.** Same optimized stock ELF on both hosts; no product Rust/Cargo change, new service, production replacement, commit, push or tag. This extends [configured cooperative cancellation](fleet-cooperative-cancel-mcp.md), not the scope of its original ledger.

## Actual topology and authority

The source host is3dv0, kernel7.2.9-1-MANJARO; target isdelta, kernel6.18.33.1-microsoft-standard-WSL2. Both use glibc2.44; their distinct kernel boot IDs and real process image records bind the two endpoints. The controller opens an SSH `-L` to source and `-R` to target, exposing the same loopback relay origin. No public TLS endpoint or native Windows DATA role is exercised. Existing production processes remained7948 on3dv0 and596607 ondelta, with original creation ticks/path/SHA unchanged.

The artifact is the already-built241-input optimized CLI, SHA `b7b8cba5353365b0c7e46fa88aaacf182545706cc5688ab35883961cc3892ae2`, source manifest `6e8b489f9ea331a6ad80d6c2f5fcd4f9cbb77c5d87ebef319af69ec5fc6bbf22`. Both hosts independently verify/exercise that ELF before testing. Every scenario uses new isolated role directories, identity keys, pins, actual relay-assigned device credentials, local expected-grant descriptions, fresh sessions/auth/epoch and real relay OAuth MCP. This fixture constructs the exact matching local descriptions; it does not claim a new product-generated draft workflow.

Each endpoint explicitly selects its local `cooperativeCancel` setting. Source hasMCP and a private sourceTaskDb outside target host DB's inventory parent. Target uses the existing explicit anonymous Linux stage mode. The test observes real host clocks and chooses one fixed300s grant window containing both; no clock is changed or peer time imported. Slow/fast-host remaining common headroom was approximately190s when configured; existing setup30s and stop/IO deadlines are unchanged.

## Results

| Fresh scenario | Source/MCP result | Target historical facts |
| --- | --- | --- |
|1MiB normal control |PeerReportedCompleted; source authenticated receipt equals target event, SQL and MCP receipt |Completed; complete fileSHA equals source; zero byte/slot debt |
|32MiB both roles opt in |Interrupted/LocalStop plus authenticated PeerStopObservation,cleanupRetained |CancelRequested;4390912B received;33554432B+1slot debt; no published target or receipt |
|32MiB target stays defaultfalse |Interrupted without PeerStopObservation; remote stop unknown |Transferring;4194304B recorded;33554432B+1slot debt; no published target or receipt |

Before every accepted transfer, a wrong idempotency key is refused through real MCP and target remains absent. For cancellation, a bounded target-local readonly SQLite watcher is armed before send_file; after actual incompleteDATA progress it binds target PID/startTicks/ELF, uses pidfd SIGSTOP, verifies stopped state and snapshots the row. Controller requests MCPcancel then immediately resumes that same target via pidfdSIGCONT before waiting for the result. The watcher is test-only; neither SIGSTOP nor sending Cancel is the peer-stop proof. Actual source cryptographic observation, target stop event and SQL received count must match. Duplicate cancel returnsfalse. Task terminal polling retains the original12s fixture ceiling.

Both cancelled source files remain byte-identical. Source history after stopping processes records Interrupted, no completionreceipt, no live peerStopObservation and original DATAACK deliveryUnknown. The target's full recorded allocation remains even though anonymous stage bytes may be reclaimed when the last FD closes; this is not confirmation of remote physical cleanup or releasable debt.

The normal transfer has full five-way agreement (source bytes, source authenticated observation, target observation, MCP and targetSQL/fileSHA). Each JobSpec digest is independently re-encoded from original fields and compared with raw target digest/source history/peerStop or completion frames. Host archives preserve stopped SQLite DB/WAL/SHM where present and actual process/worker exit records. Receipt/publication results are not inferred from file presence alone.

## Evidence, cleanup and limits

Controller original manifest has410 files, including6 independent host archives. Their bytes were verified on controller and re-read on3dv0; the same audit re-executed against fresh archive extraction, yielding identical acceptance.18 forged outcomes were rejected: fakecleanup/debtrelease/publication/completion/DATAACKdelivery/servicechange/tunnelresidue on both cancellation scenarios, wrongstopdigest/count/cleanup on cooperative mode, and inventedpeerstop on defaulttarget.

Every owned candidate/worker and SSH forward exited. Source/target/relay DATA processes were explicitly terminated by the test fixture after observations (SIGTERM exit-15), not claimed as natural exits. Three ports40239/45507/53501 were freshly reusable on controller and both hosts after testing. Production process sets, startup generations, paths and hashes were unchanged. Private credential, identity and environment roots were excluded from exports; persistent test debt/database records were preserved, not silently cleaned.

A post-cleanup observer v1 failed `KeyError: port` because it appended host results into its port-record list then recomputed ports for the second host. Its original script/first-host output/rejection are retained. v2 freezes the port list before collecting hosts and repeated only readonly checks; no product transfer was rerun. Some SSH health probes logged connection-refused while a fresh listener was starting; all final readiness, role and cleanup gates passed. No timeout or assertion was relaxed.

Evidence root: `artifacts/3dv0-main-development/twohost-cancel80-v1/`. Controller archive `181d7ad8d625bf0c8965453780d823b01ace5d5ea8cb6ed211caca19567b4748`; original acceptance `ec32048e69f6fd2f2e4d7dd0958e20195dd0abd36c95351c2df168856626dc58`. Final joint ledger `acceptance.json` SHA-256 is `fc9556c8b10e1933fec93222dfb60752435f59af52a01abcd8dd1d09f6c58c51`. These measurements do not qualify nativeWindows/GUI/publicTLS, recovery/checkpoint cancellation, persistent live peer-stop reconstruction, target-local disposal, physical cleanup, full new regression or release.

#80 remainsin_progress for those explicit successor paths. The default remains local cancellation and `remoteCleanupConfirmed:false`; a remote Cancel cannot authorize deletion.
