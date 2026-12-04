# QUIC candidates on the existing relay WebSocket (#84)

Integrated into the uncommitted 3dv0 development worktree. No new listener, service, MCP tool, or DATA ticket authority. Stock agent CLI/GUI/MCP sessions do not advertise this capability and still use the existing relay carrier.

## Protocol boundary

On the existing native setup WebSocket, `fleet-quic` enables explicit `fleetCandidateProtocol: 1` negotiation only with native setup already enabled. Both socket generations must have opted in when the original setup round starts. Only a regular, non-directory setup with a structurally valid direct-capable SingleOwner grant retains a candidate-forwarding slot. The relay is not a grant or signature verifier. Non-opted-in clients retain the original three-stage setup behavior, and no new DATA capability is implied by the hello or welcome fields.

The `fleetSetup` candidate stage forwards one 146-byte Base64URL payload from each role. Shape, version, and matching round are checked; the sender is taken from the authenticated socket. Peer-supplied identity is not accepted. Forwarding uses the existing bounded setup queue and original 30-second setup window. The confirmation must have been written before a candidate can be delivered. Both credentials and generations are rechecked before write. A failed delivery terminates the round, retaining spent history. A pair of relay writes does not prove candidate acceptance or authorize a socket. Endpoint verification remains on each original `SetupLease`.

## Verification

The final isolated `run-v2` candidate passed 31 distinct Linux tests (32 executions; one repeat). Strict Clippy for `fleet-core` and `fleet-quic`, default test compilation, format, and explicit `x86_64-pc-windows-msvc` cross-check passed; no Windows-native execution. The live test used the existing relay's TCP/WebSocket setup path, two independently pinned Runtime owners, real signed setup, and real candidate signatures. Both peers verified the forwarded observation with their original leases. The local AEAD readback afterward stayed in the test process; it was not a DATA transfer. The observations and lease clocks are fixtures, not STUN or LAN measurements.

Negative controls include one-sided opt-in, off/unsupported negotiation, wrong phase, round, generation, retries, cutoff, and non-eligible grant profiles. The pre-write test exercises the production delivery-check function with actual connected generations. It rejects the queued candidate after recipient pause, sender token revocation, or recipient connection replacement; the test observes the check, not in-flight socket cancellation. Existing relay setup, directory history and standalone candidate-exchange controls passed. `run-v1` is separate: 30 cases on the same product diff before the last trust-check test was added.

The integrated Linux tree passed all eight reruns: six candidate-relay controls, the live signed exchange over the existing `/ws`, and the original signed setup plus local AEAD control. The `integrated/` runner and each test invocation exited 0.

## Provenance

`artifacts/3dv0-main-development/quic-candidate-relay-v1/` preserves the frozen inputs and run results. The dirty baseline manifest is `1f1e3f3e0c85d79d3901e375a4efaec01ccecc3d1bed8d71a17a97ff75056302`. The integrated `integration-v2.patch` is `5815f9fcf4beec075af715f2a83b93a3ab5f0e1155c1490c11f9e4e02c696275` (five modified files and one new test file). All six integrated files match the candidate byte for byte; reverse dry-run passed. The original five-file archive SHA-256 is `397197e4895bf989b23af09a7a4098e297ce6cfb36dd4ff53e97d2f6e7483b64`, verified on 3dv0, the controller, and managed backup `backup-ff3c3b7b-4df2-4698-b660-34463787d94d`. The initial backup timeout did not authorize integration; integration followed successful registration and read-back.

Remaining for #84: stock agent negotiation and candidate exchange before `request_data_route`, trusted observations from the actual DATA socket, and cross-host qualification. #85 still requires a coordinated single pre-DATA fallback on a connection failure, with the original deadline and no fallback on authentication failure. No commit, deployment, or #90 change.
