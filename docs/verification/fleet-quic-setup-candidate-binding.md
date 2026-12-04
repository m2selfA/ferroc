# QUIC candidate observations bound to live setup (#84)

This increment is integrated in the uncommitted 3dv0 development worktree. It provides native `fleet-quic` signing and verification on the original `SetupLease`. It does not send frames, start discovery, authorize an address pair, or select a carrier. Stock CLI, GUI and MCP still use the relay.

## Ownership and time

`SetupLease` derives a common candidate-session digest from the source-role canonical auth-v2 transcript. The transcript binds both ephemeral public keys, both identities and the exact grant. A new handshake with the same grant cannot verify a signature from the first handshake. The authentication and candidate canonical formats are unchanged.

Signing uses the live local identity and the local role. Verification selects the peer role and pinned key from the same owner and requires exact agreement with a separate trusted local caller observation of the server and mapping. Neither method imports peer time. The original trusted clock's entire projected interval must lie within the claimed window and the window must lie within the approved grant and job deadline. Sign/verify use the existing Runtime registry and filesystem gate, with trust and window rechecked before returning success. The operations require unused SingleOwner records and a direct-capable grant, before relay route presentation. They leave route tickets and record sequence state untouched. They accept observations from an explicitly trusted local caller; these tests do not establish STUN provenance, shared-socket reachability, or replay handling in a network adapter.

## Verification

The final isolated `v3/` run passed 58 distinct Linux tests: setup agent 23 (including 5 new live candidate cases), candidate signatures 6, and lease 29. The new cases cover both live roles, reflection, signature tampering, changed local observation, same-grant fresh handshake, time and address rejection, expired or used records, route presentation, RelayOnly, and local endpoint drift. The observation inputs and trusted clock are fixtures; identities and both setup owners are real. Strict Clippy passed for `fleet-core` and `fleet-quic`, and default test compilation and format checks passed. Explicit `x86_64-pc-windows-msvc` cross-check passed, not native Windows execution.

On the integrated Linux tree the 5 new tests passed again, plus one existing real WebSocket setup and leased AEAD round trip. That control does not carry candidate messages. The original `runs/` compilation rejection (missing `Empty`) and the `v2/` 22/1 result (fixture sent a source-only status request from the target) remain separate. No full suite or cross-host matrix was rerun.

## Provenance

Evidence: `artifacts/3dv0-main-development/quic-setup-candidate-binding-v1/`.

- Dirty baseline manifest SHA-256: `6166149f039f338682622eb52f3943c682c8e9bdb4d44190273c0cdcb66d48df`.
- Exact six-file patch SHA-256: `1888555ea885d71835442bbcd5aaf03f7c6f77e4c565c7750ad714de1f70a0ab`. Integrated files match tested bytes and the reverse dry-run passed.
- Original archive SHA-256: `9993ae8be52e158e9864d0f14086fcf9a74127c0edd5a0ee9f3fcbc205b68eb3`. Managed copy `backup-a35a2cc7-613b-4fbe-a5a8-cbf4f408f621` was read back with identical SHA-256.

#84 still needs authenticated, bounded candidate exchange before `request_data_route`, connected to local observations and the original route plan. #85 still needs coordinated single pre-DATA fallback using the original deadline. No new service, release, deployment, or change to #90 evidence.
