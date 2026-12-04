# Fleet QUIC Landing 3

Status: integrated into the uncommitted 3dv0 development tree. No production service, release, or #90 database was changed.

## What is connected

With `fleet-quic`, a locally approved QUIC DATA carrier feeds the same `FleetLink`, source and target file pumps as WebSocket. The direct handshake uses mutual TLS and pins, the approved address pair, and the exact grant; the pumps additionally compare the carrier grant with the active lease before READY. Direct DATA does not itself authorize a file, generate a lease, or provide a fallback. `DirectOnly` is now representable and rejected by the relay path. `DirectPreferred` may be carried by either native transport, but its name does not make the stock agent choose QUIC. The stock CLI/GUI/MCP session still acquires its DATA carrier from the existing relay.

## Native two-host verification

Delta WSL2 Linux dialed 3dv0 Linux directly, with no relay in the DATA path. Both ran ELF `0ff8d7530623c359c3c6d1e78b76818ab9af64f3cc30f646b5b23973ede7edc5`. The target approved the observed NAT IP `10.100.9.114` with a dynamic port. The source bound its local WSL interface. These are test-only processes with generated certificates, synthetic grant clocks and explicit peer addresses, not stock selection or NAT traversal acceptance.

| Size | Evidence round | Receipt ID | Source / target test duration |
| --- | --- | --- | --- |
| 0 B | `r5-0` | `c1886e3d-9049-429a-bb0e-cb9355d2f54f` | 1.08 s / 0.57 s |
| 131,073 B | `r4-131073` | `fe562d2d-bd88-4f47-b60b-d83aabe3eb82` | 1.26 s / 1.33 s |
| 8 MiB | `r5-8388608` | `c81d5e2d-b7f4-4eea-9621-c29cabf908c9` | 9.70 s / 9.66 s |

All six test processes exited 0. The audit independently read the original SQLite database (integrity check `ok`, schema 11, one Completed row), compared the four receipt fields across both endpoints and the stored receipt, and hashed both files. All three cases had no live stage, zero recorded byte and slot debt, and `parentDurability: unsupported`. Test UDP listeners were released. Durations are per-process measurements, not throughput estimates.

On the same pre-correction ELF, a separate loopback control disconnected after the target wrote 65,536 bytes. No publication, intent, or receipt was produced; 131,073 bytes and one slot of debt remained. The half-frame cancellation control also passed. These are local controls, not cross-host interruption tests.

## Rejected rounds and later source corrections

- Attachment through the active SSH tool caused an initial false host match; explicit SSH alias, hostname, local route and ELF SHA checks established the actual two-host topology. No early result from the misrouted commands counts toward the matrix.
- `r2-0` and `r3-0` reached a verified listener but both ends were stopped by the outer harness timeout. The database remained valid with zero job rows. The second round already accepted a dynamic NAT port. A separate 1,200-byte UDP round trip succeeded on the same endpoint and port. The later matrix also changed the test port and used the ordinary source role, so it does not resolve the earlier signed-claim dial timeout or prove signed-candidate interoperability on this tree.
- The integrated pre-correction serial Linux library gate passed 1,323/0/49; an earlier default-concurrency run remains rejected at 1,321/2/49, with a missing test wrapping-key environment variable followed by a poisoned fixture lock. Neither number is a final-source all-target or Windows result.
- Later build checks found unguarded QUIC test modules in `fleet-core`, a single-variant match lint and default-build unused proxy helpers. The corrections gate the modules and helpers and preserve the WebSocket receive logic. On the corrected tree, fmt, `git diff --check` and strict Clippy for default, `fleet-core` and `fleet-quic` passed. The corrected tree passed 6 QUIC DATA tests, 1 cancellation-safe frame test and 3 route-policy tests. No new full or two-host matrix was run after these corrections.

## Evidence

`artifacts/3dv0-main-development/quic-landing3-dec02/` holds 52 target-side originals and 23 source-side originals. The archives were read back on 3dv0 and the three published files and receipt pairs were compared from those archives. No TLS private keys were archived.

- `3dv0-originals.tar.gz`: `4495963fb80c8ce10dbb123c744b14da201fae9bf7c5c8514be149957c46563d`
- `delta-originals.tar.gz`: `a88e9abb61b1e59c59fc7a65e362bda8f607229f6f87c339e86cb0f29065b490`
- `post-gates/`: retained compile/lint rejection; `post-gates-v2/`: corrected directed checks and exit files. The archived initial patch is not a reverse patch for these later corrections.

## Still open

Stock relay/agent selection, authenticated production candidate exchange, and coordinating a single pre-DATA handoff through existing sessions are separate work. Keep post-DATA transport changes disallowed. Two-host broken-link verification, Windows native QUIC on this tree, proxy/NAT matrix and deployment qualification are not covered by this report.
