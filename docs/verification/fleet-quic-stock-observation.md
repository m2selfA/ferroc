# Live STUN observation in the stock candidate exchange (#84)

Integrated in the uncommitted 3dv0 development tree. With `fleet-quic`, one explicit `candidateExchange` round may set `localBind` (a concrete IPv4 address, optionally port 0) in place of `observedLocal`. The two fields are mutually exclusive, and neither may be omitted without the other. Ordinary configurations and the explicit static-observation mode retain their existing behavior. `server` and `observedPeer` remain local operator inputs. This change does not infer the peer's mapping from the relay or from the incoming claim.

## Ownership and deadline

Once setup produces the original `SetupLease`, the `localBind` branch rechecks the active lease, binds one UDP socket, and observes that socket through the configured STUN server. All I/O is bounded by the original candidate probe cutoff from welcome; a stop during observation drops the pending operation. The measured local mapping is compared with the signed peer statement. There is no configured-local substitute on failure. The stock session owns the socket through candidate verification. On success it drops the socket before presenting the existing relay DATA route; on failure it closes the dedicated session without automatic reconnect. This path does not adopt the socket into Quinn, choose a QUIC carrier, or implement fallback.

## Verification

The final isolated Linux run passed 36 distinct directed test members (37 executions across feature sets). The stock member retains both earlier static controls and adds three real loopback UDP controls on the existing TCP/WebSocket relay. The independent STUN responder received two requests per control, checked their wire source tuples, and, when replying, encoded the actual datagram source. Agreement admitted exactly one relay DATA route; conflicting signed observations and a silent responder admitted zero. Both original bind tuples were rebindable after every case. No files were transferred. The tests use two stock session functions in one process, and do not qualify a stock CLI process, NAT mapping, or a two-host QUIC route.

Strict Clippy passed for `fleet-core` and `fleet-quic`, default test compilation and formatting passed, and `cargo xwin check --locked --features fleet-quic --tests --target x86_64-pc-windows-msvc` passed. This is a Windows compile check, not native execution. On the integrated Linux tree, both exact members (the stock matrix and config tests) executed and passed again. The existing `fleet-core` config control rejects the QUIC-only section.

## Provenance and rollback

Evidence: `artifacts/3dv0-main-development/quic-stock-observation-v1/`, with raw `run-v1/` and `integrated/` Cargo logs and exit files. Dirty baseline manifest SHA-256: `bf4956c95a9be0114330bf8a0c3ed210ec6fa051c1edf68e9c895dd8ae9016ee`. Exact five-file patch SHA-256: `21498aa7f19329c907aadd4a2da8c074e2c9703620d3aa98fdae11b442bca360`. The integrated source matches the tested candidate bytes, and the reverse dry-run passed. Original archive SHA-256: `957b3fbe96078f70d3d81d2ca059a186eba76d97ac26e782497f0d3e1c2089f6`, read back from managed backup `backup-43b18016-d324-4591-8949-8db2ac676fbd`.

#84 stays open for authenticated stock carrier selection, carrying the observed socket into that selection, and Windows-native/cross-host qualification. #85 stays open for coordinated single pre-DATA fallback without renewing the total deadline. No commit, deployment, or changes to #90 databases or evidence.
