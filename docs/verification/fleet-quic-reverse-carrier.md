# Reverse direct carrier qualification

Current cross-host stock acceptance is recorded in [target-initiated stock acceptance](fleet-quic-peer-stock-crosshost.md): optimized CLI 0 B / 131073 B / 8 MiB and wrong-pin refusal. The loopback report below preserves its historical scope.

## Scope

This increment separates the file roles from the direct carrier initiator. The file source remains the source and the file target remains the target. The target role initiates the QUIC carrier; the source role listens.

```text
carrier: Windows/target role -> Linux/source role
file:    Linux/source role -> Windows/target role
```

## Loopback evidence

The ignored independent QUIC DATA test `fleet::relay_channel::tests::quic_data_tests::reverse_carrier_initiator_keeps_file_roles` passed on the current source.

The test uses two independent observed UDP sockets and the existing TLS fixture. It calls the role-aware QUIC dialer with `Direction::TargetToSource` and the listener with `Direction::SourceToTarget`. It then runs the existing source/target file pumps.

Observed assertions:

- target role dialer and source role listener complete the authenticated carrier handshake;
- the file source/target roles remain unchanged;
- source and target receipts are equal;
- the target SQLite row is `Completed` and carries the same receipt;
- published bytes equal the source bytes;
- live inventory debt is `(0, 0)`;
- the carrier-role exporter markers are accepted in the selected direction.

The test passed with exit code 0 in the current Linux library image. Strict Clippy passed in the same round.

## Implementation boundary

`directQuic.carrierInitiator` is local configuration. Its default is `fileRole`, preserving the previous source-dialer/target-listener behavior. `peerRole` changes only the carrier dialer/listener selection.

The QUIC exporter transcript now contains separate `DIALER` and `LISTENER` markers bound to the current grant digest. A peer cannot silently select a different initiator direction after TLS authentication.

DirectPreferred retirement/fallback uses the same carrier initiator selection. A dialer failure produces the connectivity retirement reason; a listener with no incoming produces the no-incoming cutoff reason. The file role remains the role signed by the SetupLease and used by the existing pumps.

## Historical loopback boundaries

This is loopback direct-carrier evidence. It does not qualify the cap00 physical/virtual ingress path, public UDP, NAT traversal, or a native Windows target initiated from cap00. It also does not close the old Linux-initiated cap00 diagnostic; that evidence remains in `quic-inbound-authorized-v1` and the v23 trace request.

The next independent qualification is a Windows target-initiated direct probe, followed by `0 B`, `131073 B`, and `8 MiB` file transfers with the existing receipt/SHA/debt controls. Relay fallback remains the DATA-before carrier fallback under #85.
