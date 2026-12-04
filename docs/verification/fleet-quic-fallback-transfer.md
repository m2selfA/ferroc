# Native QUIC-to-relay fallback transfer (#85)

This isolated Linux fixture joins the previously verified endpoint decision and relay ticket gate candidates. The same two Runtime-owned `SetupLease` instances proceed through signed setup and candidate exchange on the real relay control connections, one observed UDP attempt, authenticated retirement and decision acceptance, relay presentation and ticket consumption, and the existing DATA pumps. The retirement and acceptance frames travel over separate standalone loopback WebSockets in this fixture. The data carrier is the real relay `/fleet/ws`. This is not a stock CLI activation or a new relay command.

The live decision exchange consumes itself to produce an awaiting-ticket owner. This owner checks frame shape, round, grant, exact accepted decision digest, lease trust and the original absolute route deadline before storing the ticket. It cannot be reconstructed from the historical decision. The ready owner consumes the ticket into the original relay link with that absolute deadline (rather than a fresh duration), checks the live lease again, and then releases the lease and link to the existing driver. Ordinary relative-budget relay callers retain their existing API. No alternate carrier is selected by the driver.

## Verification

| Native v3 case | Result |
| --- | --- |
| Full fallback | 3 bytes (`abc`) traverse the relay DATA pumps. Source authenticated receipt, target receipt and `FleetHost::get` receipt agree. Published bytes match and live debt is `(0, 0)`. |
| Missing acceptance | The source cannot present. The target's lone presentation receives no ticket in the bounded observation; neither target DB nor file exists. |
| Wrong ticket decision | The fixture changes the target's actual received ticket digest. The owner rejects the delivery before joining DATA; neither target DB nor file exists. |
| Wrong TLS leaf pin | A real direct handshake rejects authentication. Neither role produces a retirement vote, target DB or file. |
| Replay after first DATA write | The fixture waits for the target's actual 3-byte write, then replays the same fallback presentation. The relay rejects without returning another ticket, both pumps fail, and the target retains its original 3 bytes plus one slot with no intent, receipt or publication. |

V3 ran five joint directed cases, with rustfmt, strict Clippy and explicit Windows MSVC cross-check passing. V2 separately ran three joint cases, four relay gate cases and five decision cases, with default and fleet-core compilation as well; its product files match v3 byte-for-byte, and the only v2-to-v3 source difference is the joint test file. These are not independent full regressions of each platform. V1 failed at fixture compile time because it wrapped the `Arc<Relay>` returned by `Relay::new` in a second `Arc` and did not execute any tests. Its original failure remains separate.

The v3 positive receipt is `a7b8029e-ebb5-47ff-bba2-a3a8069e8782`. Node independently parsed both original completion events and computed the fixture payload SHA-256 `ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad`. The SQL and published-file checks were performed by the native fixture through the actual host/file interfaces; the raw SQLite and file objects were not exported, so the independent event audit does not re-verify them.

## Provenance and Remaining Work

Evidence root: `artifacts/3dv0-main-development/quic-fallback-transfer-v1/`. Joint baseline manifest SHA-256 `c2dd074a6fbceb190658912ab5006b7fa2d03cd375720390f803a8807184ff91`, v3 original log `b2e99b75823baf98da24fe3e54435e8f36858580c756b67950ca85244fa79f54`, independent result `aeee7d4e493a73c9dc1f017d8f8a549640c6e6f844c81a7bf0ef4aa8d2d2facc`, 54-entry evidence manifest `011cb964b3e8db280d51d909f9451c5c930f59b43bbb38cd31cfcb7d15380f3e`. Cap00 re-read all 54 original entries from an archive with SHA-256 `b13347ea7d755ad4504f5282349e23491271cf4b84be22ad00b0dc787502ff9a`.

Stock activation remains open. The next increment must carry the bounded retirement and acceptance messages on the existing authenticated control connections, explicitly select the mode on both endpoints and relay, and keep the same one-shot owner through the selected transport. Before qualification, verify independent stock processes and both direct success and relay fallback, plus missing and conflicting decisions, authentication refusal and no alternative after DATA. No Windows-native run, cross-host qualification, product merge, service or network setting change. #84 and #90 are unchanged.
