# Bounded QUIC candidate exchange (#84)

This increment is integrated into the uncommitted 3dv0 development worktree under `fleet-quic`. Stock CLI, GUI and MCP still use the existing relay carrier. No relay protocol, service, or production configuration changed.

## Exchange contract

`src/fleet/candidate_exchange.rs` owns the original `SetupLease` during one explicit exchange. The caller supplies both local observations before starting, and must enforce the original `RoutePlan::direct_until()` on transport waits. The adapter itself opens no socket. There is one outbound payload and one inbound payload per lease. It returns the original lease only after the transport reports the local write and the peer claim verifies. Local write completion does not prove peer acceptance. On rejection or timeout it drops the owner; transport failure or disconnect must cause the caller to drop the exchange. No second exchange can start on the same owner.

The payload has exactly 146 unpadded Base64URL bytes representing 109 binary bytes. The version, structural fields, and supplied local round value are checked before the claim reaches the lease. The round field is a routing label, not a signature input. The signature remains bound to the exact setup transcript and pinned role; matching the round value alone cannot authenticate a frame. Returning the lease rechecks trust, signature, the joint live interval of both observations, and the original probe cutoff. A successful exchange grants no address permission, ticket, carrier or fallback.

## Verification

The final isolated Linux run passed 66 distinct tests: 31 setup (including eight new exchange tests), six claim tests and 29 lease tests. Strict Clippy with `fleet-core` and `fleet-quic`, default test compilation, formatting and explicit MSVC target cross-check all passed. No Windows native execution or full suite was run.

All eight exchange tests passed again on the integrated Linux tree, plus an existing relay WebSocket setup/AEAD control. The new positive case exchanged one payload each over real loopback TCP/WebSocket using two real setup owners, with independently supplied fixture observations. It uses a standalone test WebSocket endpoint, not the production relay adapter. Negative cases covered missing write or peer evidence, invalid size/encoding/version/signature, wrong round, duplicates, replay into a fresh handshake with the same round and grant, timeout, trust drift and attempts to restart. That fixture does not prove STUN provenance, the production relay's candidate negotiation or forwarding, multi-host discovery, or DATA path selection.

## Evidence and rollback

`artifacts/3dv0-main-development/quic-candidate-exchange-v1/`: `run-v1/` records the initial seven tests, `run-v2/` the final source gates, and `integrated/` the eight-plus-one recheck. Original raw logs and exit files remain separate.

- Dirty baseline manifest SHA-256: `2ccc5d10e48877406add2fed34a8337c3ce511ce1bfd390b0e8244513dac4dd4`.
- Exact patch SHA-256: `e7d66566bde6e6d7344f5be7bf6b9b719630edd1be640e36e6ad976d215ace15`. Three modified and two new files match the candidate byte for byte. Reverse dry-run passed.
- Archive of the three pre-existing files, SHA-256 `b8e20cb82a4d729e05a52c56324ddfa77eb7f52337b16dec10d217c0ed5e672e`, was verified on both hosts and read back from managed copy `backup-3fcd4746-e811-444a-aabd-c35c9553ea1a`.

Remaining: connect the exchange to the existing authenticated agent/relay session before relay ticket presentation; bind observations to the actual DATA socket; then verify two-host single pre-DATA handoff without renewing the deadline. These remain #84/#85. No commit, deployment, or change to #90 evidence or databases.
