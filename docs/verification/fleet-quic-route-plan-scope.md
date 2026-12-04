# Local QUIC address approval scope (#84/#85)

This increment is integrated in the uncommitted 3dv0 worktree. It changes only the native local address-approval boundary. Stock agent sessions still use the relay.

## Behavior

`RoutePlan::approve_direct_addresses` binds the approved local/peer pair to an opaque, process-local plan identifier. The route state machine, QUIC listener, and QUIC dialer check that identifier and the original absolute probe cutoff. Approval is unavailable at or after that cutoff. Matching addresses and route parameters do not make two separately constructed plans equivalent. An invalid approval neither consumes the switch attempt nor opens a socket. A new plan can make its own explicit local approval. This identifier is not signed, persisted, or sent to the peer; it does not replace peer pins, grant checks, or session authentication.

## Evidence

Three original Linux red invocations ran one member each and exited 101. The old code advanced a different plan's state, bound a real UDP listener, and sent a 1,200-byte datagram to a loopback UDP sink, respectively. The corrected tree denied all three. The state-machine case then accepted a valid approval without losing a direct attempt. The listener case bound successfully with a same-plan approval. The dial sink had no readable datagram after the explicit cross-plan refusal. The precise cutoff test checked one millisecond before, exactly at, and one millisecond past the probe cutoff.

The isolated `green/` run passed 26 distinct Linux cases: strategy 7, route switch 9, native QUIC DATA 8, and frame controls 2. Existing actual DATA, grant/pin, timeout, and interruption controls passed. Strict Clippy for `fleet-core` and `fleet-quic`, default test compilation, and format checks passed. Explicit `x86_64-pc-windows-msvc` cross-compilation passed; no Windows-native execution was run. Integration matched the candidate byte for byte, and all three original regression members passed again on the integrated Linux tree. No full library or two-host gate was executed for this increment.

## Provenance

Evidence root: `artifacts/3dv0-main-development/quic-route-plan-scope-v1/`.

- Frozen dirty baseline manifest SHA-256: `6aec23df008050e7df3c7565c1febd9cafb51e8ab13d97adebab47de7675290c`.
- Exact five-file patch SHA-256: `acfc5d0ae2a9f753159f406c1e791bfd766a4db8916ed3bccc52af06ef49823c`. Reverse dry-run passed.
- Original five-file archive SHA-256: `d13e11689c1e30b0bf17496ec2c949914dfd5566edbc4bfdc3071f96636085ab`. Controller managed copy `backup-fe68f27b-f9c6-439e-bc6f-ddb37f15636a` was read back with the same file SHA-256.

The native approval can be checked before stock integration, but #84 still needs authenticated candidate exchange bound to the live setup session. #85 still needs coordinated single fallback before DATA, with no deadline restart. No wire change, deployment, or #90 data or evidence change.
