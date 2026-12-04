# Stock agent pre-ticket candidate exchange (#84)

Integrated into the uncommitted 3dv0 development worktree. The explicit `candidateExchange` section is accepted only by `fleet-quic`. It requires DATA routing, a separately approved local lease clock, and exactly one static, fresh, non-MCP `DirectPreferred` round. It is incompatible with directory, history, and recovery modes. No capability is advertised for ordinary configurations. The fields are `server`, `observedLocal`, `observedPeer`, `issuedAtMs`, and `expiresAtMs`; each endpoint supplies its own observations. The config rejects invalid IPv4 addresses or ports and windows outside the configured grant. These local inputs describe observations, not socket reachability or network authority.

## Behavior

The dedicated agent session validates its existing relay endpoint and local proxy policy before connecting. It requires negotiated setup, DATA routing and `fleetCandidateProtocol: 1`. The existing Auto route plan supplies a five-second candidate cutoff from welcome; it covers the setup wait and candidate round and is not restarted per message. Both sides use the original setup lease. The session can hold at most one early 146-byte payload for the configured round and peer, until the lease is installed and verifies it. The local write report follows the actual WebSocket send. Only after local write, authenticated peer observation and joint window verification does the agent present the original lease for a relay DATA ticket. A rejected or timed-out exchange ends the session; the dedicated path does not auto-reconnect. No new relay service or framing was added in this increment.

This config is an exchange precondition for the existing relay carrier, not a QUIC attempt. It does not bind or observe the actual UDP DATA socket. It does not select `DirectOnly`, authorize dial, switch carriers or claim fallback. An unconfigured agent follows the original setup and relay path.

## Verification

The final isolated `run-v4/` passed 38 distinct Linux test members, with 39 executions because one config member ran under both feature sets. They cover stock candidate sessions, setup config, candidate exchange, signed relay exchange, and the legacy setup control. Strict Clippy for `fleet-core` and `fleet-quic`, default test compilation, formatting, and explicit `x86_64-pc-windows-msvc` cross-check passed. No Windows-native or full regression run was performed.

The stock test loads two real setup configs and runs two stock agent session functions against the existing relay on real TCP/WebSocket within one fixture process. When configured observations agreed, the relay admitted exactly one DATA route for the two expected device identities. With both peer observations conflicting with local observations, the endpoints stopped, the relay admitted zero DATA routes, and the target file did not exist in either case. There was no transfer configuration in the fixture, so this does not establish ticket consumption, receipt generation, QUIC DATA, or cross-host acceptance. On the integrated Linux tree the stock comparison, config gate and original setup/AEAD test each executed one real member and exited 0.

Earlier evidence remains separate: `check-v1/` failed at the test-only missing configuration field; `run-v1/` failed at the fixture's missing `Digest` import; `run-v2/` passed the stock comparison before later validation changes; `run-v3/` passed runtime probes but failed strict `fleet-core` lint on a timer that was always absent. `run-v4/` removes the QUIC timer from that build path and repeats the affected gates.

## Provenance and rollback

Evidence: `artifacts/3dv0-main-development/quic-stock-candidate-v1/`. Dirty baseline SHA-256: `e776d66fa5fe71e3afab36f8fbcbf91bb44c00ff69717f9848224a8a62f23cca`. Exact patch SHA-256: `76fd524bf128baeaa13950d64bedbb10ed937cf6c89cf001bb40e9825e7f2f65`. Four existing files and two new files match the tested candidate byte for byte; reverse dry-run passed. The four-file original archive SHA-256 is `6f8eb4ab93a6bd202336b88fbb8744b805cc0ff08dff306e2051f983fd9818f0`, also verified by read-back from managed backup `backup-0d5fe326-5901-43a0-86f8-9cfeca53e2f9`.

#84 remains open for observations from the actual DATA socket, QUIC selection and the native/cross-host matrix. #85 remains open for coordinated single pre-DATA fallback after a connectivity failure, preserving the original total deadline. No commit, deployment, or #90 evidence or database change.
