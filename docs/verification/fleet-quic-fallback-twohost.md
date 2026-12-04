# Cross-host stock DirectPreferred transfer and fallback (#85)

The source ran on delta (WSL2/Linux at `192.168.60.173`), and target and isolated stock relay ran on 3dv0 (native Linux at `10.100.11.1`). Control traffic used an SSH loopback forward. The direct carrier used UDP between the hosts, and the fallback DATA carrier used the existing relay route through the forward. Every case used new identities, local approvals, ports and a separate target database. All product processes ran the same frozen ELF, SHA-256 `79f3f94d1e379ff88d446b4cbd1111d5ed033aaae8d3378de21297644447a91e`. No product code, system time, network policy or active service was changed.

| Case | Source / target exits | Result |
| --- | --- | --- |
| Direct UDP | 0 / 0 | QUIC only, 131,073 bytes, receipt `69dd93a2-f58e-4264-94fa-a22c2e1e4674` |
| Silent UDP with explicit fallback approval | 0 / 0 | The sink observed six 1,200-byte datagrams from `10.100.9.114:60921`; both agents verified a relay ticket and settled 131,073 bytes, receipt `15011efd-095d-4999-9311-db5cae663cab` |
| Wrong certificate pin | 1 / 1 | Both sides rejected the QUIC probe; no carrier, ticket verification, target job or file |
| Silent UDP with no `fallbackUntilMs` | 1 / 1 | Sink observed the probe from the mapped endpoint; relay closed the control sockets, no carrier, ticket verification, target job or file |

Each case bound the controller preflight and the two stock STUN requests to three distinct transactions. The two observations of the delta endpoint used the same mapped tuple as the preflight. The silent sink was deliberately supplied by the test responder, not reported as a naturally occurring NAT failure. The fixture generated certificates on the slower host, sampled the 114.115 to 114.118 second clock difference, and chose a shared wall-time window before starting each relay. The product's five-second probe and ten-second local route budgets were unchanged.

The independent audit recalculated both `JobSpec` digests, read the original target SQLite bytes with an immutable query after checking for nonempty WAL, and matched both completion events, SQLite receipts and published files. Both successful targets were schema 11 Completed with no live stage/debt; both files had SHA-256 `dd84db969f4ff2abb79c8c2fbc06e8d8e02c46d6481c958e057f7ad7a24c58a7`. The negative cases left the precreated database files at zero bytes without a publication. The missing-approval log exposes only `relay closed connection`; attribution comes from the locally loaded approval, matched setup and matched probe, not an inferred internal relay error. Eleven audit counterexamples were rejected. The bad-pin round contains one observer warning from polling `target.stderr` before creation; retained as-is, with distinct target and source natural exits and later matched image/log evidence.

## Evidence

Evidence root `artifacts/3dv0-main-development/quic-fallback-twohost-v1/`. Returned delta archive SHA-256 `5ff748da3f14beb68ec9209cef63de6bd8d5519d523d0f0726ee9d0015d598b8`; the target originals inside it match byte-for-byte the post-exit files on 3dv0. `audit-v1/result.json` SHA-256 `f11893dd5c54982f10cf2d3603c8c71201c865ed0d71372073872d169350a26e`. The 170-member seal `seal-v1/manifest.sha256` is `33c49ed97793875544ca88432cb4ebd2ed226fc0b8e99516ce603a61cdb8e03d`. Tokens, private keys and relay DBs were excluded. Cleanup receipts record all 16 test process PIDs absent, all four SSH forward exits, and successful exact TCP and UDP port rebinds on both hosts.

This qualifies the explicit same-task, pre-DATA fallback for this WSL2-to-Linux stock deployment fixture. It is not Windows-native, general NAT traversal, public TLS, released product, or post-DATA migration evidence. The candidate remains isolated. Native Windows stock fallback is the next independent gate.
