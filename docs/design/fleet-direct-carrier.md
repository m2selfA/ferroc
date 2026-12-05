# Fleet direct carrier

## Scope

The file roles remain `SourceToTarget` and `TargetToSource`. A direct carrier may choose its initiator independently. This separates network reachability from file authority.

The first next increment is an explicit Windows-target-initiated carrier probe:

```text
Windows target: QUIC dialer
Linux source:   QUIC listener
File source:    Linux source
File target:    Windows target
```

The probe and the later DATA carrier must use the same locally approved `RoutePlan`, observed UDP socket, peer address, grant digest, peer leaf pin, setup transcript and absolute cutoff.

## Configuration contract

Add a local-only `carrierInitiator` field to the explicit `directQuic` configuration. The default remains `fileRole`, which preserves the current source-dialer/target-listener behavior.

The only new value in this increment is `peerRole`. It means the local role that normally listens becomes the dialer, while the local role that normally dials becomes the listener. The value does not change the file role, grant permission, source path, target path, or receipt direction.

Reject the mode when:

- the two endpoint configs do not select complementary initiators;
- the round is not a fresh SingleOwner direct-capable round;
- the observed local socket or approved peer address is missing;
- the plan, grant digest, peer pin, setup transcript or deadline differs between endpoints;
- the mode is combined with MCP, recovery, directory execution, or an unapproved relay fallback.

Relay-only and existing `fileRole` direct behavior remain unchanged.

## Handshake contract

The existing TLS pin, grant digest and exporter markers remain mandatory. Add a carrier-role marker to the application handshake so both peers prove the selected initiator without changing the canonical grant bytes.

The listener must verify:

1. the authenticated peer is the selected initiator;
2. the peer address matches the approved pair;
3. the exporter binds the current grant digest and carrier-role transcript;
4. the original absolute deadline remains active.

The dialer must verify the reciprocal listener marker before returning the carrier. A successful probe returns only a carrier owner. It does not publish, settle, reduce debt or create a receipt.

## Probe gate

Run the probe before opening a source file or target stage writer. Use a bounded real-socket probe with the existing observed socket. Record:

- local and peer address/port;
- initiator role;
- plan identity and cutoff;
- TLS leaf pins;
- both exit states;
- whether the relay ticket was requested.

The first acceptance ladder is `0 B`, `131073 B`, and `8 MiB`. Each positive case requires source/target receipt parity, SQLite receipt, target SHA and zero live debt.

Negative controls are:

- wrong peer leaf pin;
- complementary initiator mismatch;
- foreign plan identity;
- expired cutoff;
- one side missing the carrier-role marker;
- break after the first DATA record;
- no fallback approval;
- approved `DirectPreferred` fallback before DATA.

## Fallback boundary

`DirectPreferred` may enter the existing retirement/adoption relay fallback only when the direct carrier fails before DATA for a classified connectivity failure. Authentication rejection, protocol failure, cancellation, deadline exhaustion and any failure after DATA remain terminal under the existing rules.

The fallback does not become a new service. It uses the current relay and existing ticket/adoption path.

## Evidence boundaries

The current cap00 reverse ingress investigation remains useful environment evidence. It is not the only #84 completion gate after this change. A failed Linux-initiated path does not block qualification of the complementary Windows-initiated path.

A successful complementary direct transfer proves that carrier direction works in that topology. It does not prove that the cap00 Linux-to-Windows path is repaired. The two claims require separate evidence.

A tailcat/DERP/TURN/rathole carrier remains an architecture option. It must enter through the same carrier boundary and cannot replace grant, stage, receipt, settlement or debt semantics.

## Completion criteria

#84 closes its direct-carrier increment when the complementary initiator probe, positive file ladder, and negative controls pass on independent processes with the same carrier-role transcript. The environment-specific cap00 ingress issue remains a separately labeled diagnostic item unless a synchronized network trace identifies its component.
