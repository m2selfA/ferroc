# Original UDP socket handoff from STUN to QUIC (#84)

Integrated into the uncommitted 3dv0 development worktree, gated by `fleet-quic`. The native API moves the original bound UDP socket into Quinn 0.11.12. The stock agent still uses relay DATA; its configured candidate observations are not produced by this API.

## Socket ownership and limits

`ObservedDirectSocket::observe` makes one IPv4 STUN observation on an exclusively owned socket. Binding, sending and receiving share the original `RoutePlan` probe cutoff, capped at ten seconds for the observation. The caller supplies the STUN server; the result is the mapping that server reported for this socket. It is not peer authentication and does not establish that the mapping is usable at another destination.

`DirectListener::bind_observed` and `dial_direct_observed` consume the owner. They require the issuing plan, a current approval for the exact local IP and port, and time remaining at the original probe cutoff. They move the socket through `UdpSocket::into_std` into `quinn::Endpoint::new`. There is no close/rebind or automatic retry on a new port. Both observed-socket paths reuse the existing QUIC TLS, certificate pin, address and grant checks; the stock control session and file-pump lease checks are unchanged.

## Evidence

The isolated `run-v1/` passed 25 distinct Linux tests: 10 native QUIC DATA, two frame, one TLS probe, five STUN and seven route strategy. Strict Clippy passed for `fleet-core` and `fleet-quic`, as did default test compilation, format, and `cargo xwin check --locked --features fleet-quic --tests --target x86_64-pc-windows-msvc`. This is a Windows compile check only.

The integrated Linux tree passed both new tests again. A loopback STUN responder recorded each sender's actual UDP source IP and port, independently of the QUIC implementation. For 0 B, 131,073 B and 8 MiB transfers, the QUIC clients and listeners reported those same peer tuples; the published bytes and SHA-256 matched, the two end receipts equalled the target SQLite receipt, and recorded byte and slot debt were zero. The normal bind-and-dial ladder was also retained as an isolated control. The rejection test refused a foreign plan, a different approved local port, and handoff at probe expiry even though the total deadline still had time. The wrong-port dial produced no readable datagram at the test peer.

The positive and negative tests used local loopback sockets, fixture certificates and test authorization. No full regression, Windows native execution, NAT traversal or two-host verification was run for this increment.

## Provenance and rollback

Evidence root: `artifacts/3dv0-main-development/quic-observed-socket-v1/`. `run-v1/` and `integrated/` retain the raw Cargo logs and independent exit files.

- Dirty baseline manifest SHA-256: `ba2e801c467fa8eca53fa033963c5e2e81e5bc8c4359c78e86f144130fce04f3`.
- Five-file patch SHA-256: `5fc3fd110ffadba2a5e7075979def7ab7b7b99d82b24a41442f59f004385d0cd`. Integrated bytes match the candidate; reverse dry-run, format and diff checks passed.
- Original archive SHA-256: `9dc50c9adb81d69a07f29cae0feadff6e3c1dcd31934d60d2c476b35985cafe6`. The managed copy `backup-2e0245a6-e94f-4e95-8ac1-e49da88abdfb` was read back with the same SHA-256.

#84 remains open for using the observed socket in the stock session, binding its observations to the live candidate exchange, selecting a carrier and cross-host qualification. #85 remains open for coordinated single pre-DATA fallback without a new deadline. No commit, deployment, new service or change to #90 databases or evidence.
