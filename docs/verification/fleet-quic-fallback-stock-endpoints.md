# Stock endpoint DirectPreferred carrier selection (#85)

Isolated candidate: `artifacts/3dv0-main-development/quic-fallback-endpoint-v1/candidate-v3`.

Both stock agents explicitly enable `candidateExchange.allowRelayFallback` with `directQuic`, real `localBind` STUN observation, `dataRoutes: true`, and the same fresh `DirectPreferred` grant. The existing restrictions to a single non-MCP round and ordinary fresh transfer remain. The one-shot probe owns the same observed socket, `RoutePlan`, and `SetupLease`. A complete direct grant confirmation adopts the same authenticated carrier; a qualifying local retirement can instead start the pre-DATA signed retirement and acceptance exchange. A bad pin, protocol failure, wrong round, missing vote, or expired original deadline does not grant fallback. No late route switching, automatic reconnect, or deadline extension was added.

`src/stock_fallback_session.rs` holds one connection-local state machine. It polls the probe alongside the existing control socket and can retain at most one early retirement message until local retirement is proven. Writes are bounded by the original deadline and reported only after socket send; only a verified decision can present for a fallback ticket. `src/fleet/transport_driver.rs` enters the existing DATA pumps only after the original direct carrier or a validated fallback ticket has been consumed. The existing DirectOnly path retains its distinct admission policy.

## Linux loopback evidence

The fixture runs the real relay router in the fixture process and two independent, unmodified `ferroc agent` processes per round. The relay uses its native local approval API here, not its separately tested stock file loader. Both agents' `/proc/PID/exe` links were checked against the same pinned ELF. The six agent processes exited naturally and the owned route table drained. No production services or configurations were modified.

| Case | Observed result |
| --- | --- |
| Bad certificate pin | Both agents exit 1, no carrier selected, no relay ticket, no new row, no published file or completion event |
| Reachable UDP | Both agents exit 0, direct QUIC only, 131,073 bytes, receipt `ae76ec37-0431-4084-a454-bdf0588c4a22` |
| Silent UDP mapping | Test sink receives a QUIC Initial from the original source socket but sends no response; both agents use the existing relay ticket/DATA path, exit 0, 131,073 bytes, receipt `455f7137-37f2-4cd7-8b9c-3cf8cd9e9a5e` |

The fixture checks both completion events against the target journal receipt, published bytes, and zero live debt. The independent event auditor recalculates payload SHA-256 `dd84db969f4ff2abb79c8c2fbc06e8d8e02c46d6481c958e057f7ad7a24c58a7` from the generator and checks receipt, exit, and carrier evidence in the log; five altered-log controls were rejected. It does not replay a separately archived raw SQLite DB. Three invalid endpoint configurations also exited 1 before any device session was registered.

30 distinct tests passed: one multi-round stock subprocess test, 27 setup configuration tests and two old DirectOnly/candidate-exchange controls. The stock subprocess wrapper and its internal libtest invocation are not counted twice. Format, strict Linux Clippy, no-default and fleet-core compilation, and explicit MSVC all-test compilation passed. There was no Windows native execution or full regression. The pre-run compile rejection records three fixture accesses to the old PendingDirect field; V1 preserves the failed four-versus-six count assertion, despite its child outcomes; V2 passed the runtime tests but had a Windows-only unused helper warning. V3 re-ran the checks, made that test helper Linux-only, and re-verified both live executable paths.

## Evidence and boundaries

95-member manifest `572c42ecb4bfe73c77296354e73644b55e743a944d372212e254672e33b3dbbf`, ELF SHA-256 `79f3f94d1e379ff88d446b4cbd1111d5ed033aaae8d3378de21297644447a91e`, separate prior round logs and `event-audit-v3.json`. The ELF is pinned separately, not embedded in the readback archive. This is a same-host, two-stock-agent result on the real relay implementation. The three-process stock relay file-loader plus agents combination, cross-host and Windows native fallback, integration and release are not claimed. The next increment runs the three stock processes and failure controls together without replacing the current live relay.
