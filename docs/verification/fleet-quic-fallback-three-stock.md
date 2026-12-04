# Stock relay and two stock agents: DirectPreferred (#85)

On 3dv0, one independent stock `ferroc relay` loaded the local `--fleet-data-config` file and served four fresh rounds on one isolated loopback listener. The two independently paired worker roles ran stock `ferroc agent` in distinct processes in every round, with separate encrypted identity stores and credentials. Both roles explicitly requested `allowRelayFallback`. All nine processes were observed against the same frozen debug ELF, SHA-256 `79f3f94d1e379ff88d446b4cbd1111d5ed033aaae8d3378de21297644447a91e`. No product code, existing services or host permissions changed.

| Round | Agent exits (source/target) | Observed outcome |
| --- | --- | --- |
| Reachable UDP | 0 / 0 | QUIC only; 131,073 B, receipt `23156195-ebd4-45d0-8783-2244a795bc5e` |
| Silent UDP mapping with explicit fallback approval | 0 / 0 | Six datagrams from the original source socket reached the silent sink, including a QUIC Initial; both peers verified a relay ticket and settled 131,073 B, receipt `a85020dc-997b-48eb-84d3-a8a2d0bf5c34` |
| Wrong peer leaf pin | 1 / 1 | Both agents rejected TLS during the QUIC probe; no carrier, completion event, target row or file |
| Silent UDP mapping without `fallbackUntilMs` | 1 / 1 | The Initial reached the sink; the original relay closed both control sockets, with no carrier, ticket verification, target row or file |

For the two positive rounds, the independent auditor recalculated canonical request/job digests and checked source and target completion events, the original SQLite row and receipt, and the original published bytes. SQLite was opened immutable only after confirming no nonempty WAL, and its original SHA-256 was unchanged by inspection. Both rows are schema 11 Completed, with no live stage or debt. Both source and published files hash to `dd84db969f4ff2abb79c8c2fbc06e8d8e02c46d6481c958e057f7ad7a24c58a7`. For both negative rounds the precreated DB files remained 0 bytes and neither target pathname was created. The missing-approval agents reported `relay closed connection`, not the relay's internal reason; the classification binds the original config, two leased endpoints, received Initial, and untouched target state. It does not infer internal timing from the error text.

The relay exited 0 after SIGINT, the TCP port was rebound, and the final health observations showed zero connected devices before shutdown. The V1 controller failed because it did not recognize the exact close diagnostic in the last case. Its separate receipts include both positive settlements, the invalid-pin rejection, and the missing-approval agents' raw exit 1/1, STUN/sink observations and empty target. V2 changed only the relevant diagnostic assertion; it used a new root and fresh identities, jobs, ports and databases. The first run has not been relabeled.

## Evidence

`artifacts/3dv0-main-development/quic-fallback-three-stock-v1/`: V2 fixture SHA-256 `6c68fcfe4cd291989a7c284de9824b701ee08f1870af4f0b65f8ef629c5d4d38`; independent audit `audit-v1/result.json` SHA-256 `7084521717a853c0875c14e38f652db82f0e6c25995f5b685159f836dfabd3b5`; 11 deliberately altered audit controls rejected. The 165-member seal `seal-v1/manifest.sha256` is `b17c02d43ec661aed206480352b99946fd3ae5a159fcbd4e2f9194468d575d17`. Private identity stores, tokens, private keys and the isolated relay database are excluded. Original source/target transfer DBs and files are included. The same ELF remains separately pinned by the endpoint candidate.

This closes the Linux same-host independent three-process combination, not cross-host NAT fallback, native Windows runtime, production qualification, integration or deployment. The next gate is cross-host stock verification on the same candidate, with direct, fallback and rejection observations distinguished.
