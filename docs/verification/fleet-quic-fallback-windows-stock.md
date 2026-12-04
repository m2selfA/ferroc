# Windows stock DirectPreferred transfer and fallback (#85)

One stock relay and two stock agents per round ran as independent native cap00 processes, using Windows CurrentUser DPAPI and private NTFS paths. The relay loaded an explicit local route file. Both stock agents opted in to `allowRelayFallback`. This is loopback native verification, not a new cross-host result.

All nine V2 product processes were identified through their original process handles: path, PID, creation FILETIME, and the frozen AMD64 PE32+ image SHA-256 `8d16cf9d0b5a93d0098c3163783ce5d60d872d87b5f7d669afb4afbb5a1a4917`. The build used the explicit `x86_64-pc-windows-msvc` target with `--locked --features fleet-quic`, on the exact `quic-fallback-endpoint-v1/candidate-v3` inputs (`sources.sha256` SHA-256 `c494f2907129ab8c88c96ef4fc358e240c1f2d11d3c3481c4dd9c64cd4962828`). No stack reserve, product source, protocol deadline, firewall or active service changed.

| Case | Stock source / target exits | Outcome |
| --- | --- | --- |
| UDP reachable | 0 / 0 | QUIC only, 131,073 bytes, receipt `ab9bc2ef-18fd-43bb-8b0b-a037a18f8046` |
| Silent UDP with explicit local fallback approval | 0 / 0 | Six datagrams observed on the silent sink from the measured source socket, both agents verify a relay ticket, then settle 131,073 bytes, receipt `a8bb203a-9b0b-4456-9173-f5196d16e59c` |
| Wrong leaf pin | 1 / 1 | Both agents reject the handshake; no carrier, target row, receipt or publication |
| Silent UDP without `fallbackUntilMs` | 1 / 1 | Probe observed, relay closes controls; no carrier, target row, receipt or publication |

The independent audit recalculated canonical request and job digests, read original target SQLite bytes with no nonempty WAL, and matched the two authenticated source/target events, schema 9 Completed receipts, published bytes, and the original published NTFS handle identity against `settlement_origin`. Both success cases had no live stage or debt and file SHA-256 `dd84db969f4ff2abb79c8c2fbc06e8d8e02c46d6481c958e057f7ad7a24c58a7`; both rejection databases remained zero bytes. For each published object the current-user-only ACL and single link were observed. The successful relay received Ctrl+C on its isolated console and exited 0; the test verified all V1/V2 PIDs were gone and the recorded TCP and UDP ports could be rebound.

V1 completed its direct transfer, then the relay observer's 55-second lifetime limit fired after a roughly 26-second debug startup, 21-second authentication/pairing interval, and first round. V1 remains rejected; V2 changes only the fixture observer's relay lifetime budget and exception reporting. Audit V1 mutated the nonexistent Linux inode field when checking a Windows process receipt and was rejected. Audit V2 changes that negative control to mutate the observed Windows image path, reads the same primary data and rejects all 14 counterexamples. Neither failure round is overwritten or reclassified as product failure.

## Evidence

`artifacts/3dv0-main-development/quic-fallback-windows-stock-v1/` contains the PE, build evidence, the 184-member cap00 seal (`202d8d08443ccd926bcafe06b88da2b046bf5e2a985fe14581c7d60115f0e98c`), and verified archive (`d91a5f0b5415f957296694496355dfe86e57a5b27278a8dac4ba41b699117994`). Every entry was re-hashed on 3dv0 and the independent audit was re-executed from the archive with matching conclusions. Private identity stores, tokens, relay databases and keys are excluded.

This completes the stock Windows loopback gate for this isolated candidate. Linux cross-host fallback remains separately evidenced by `fleet-quic-fallback-twohost.md`. This does not resolve #84 Linux-initiated Windows UDP ingress, qualify mixed-host Windows fallback, merge or release the candidate, or modify online services.
