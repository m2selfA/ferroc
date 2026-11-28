# HistorySession TLS route reachability recheck

Read-only infrastructure check for #132, performed 2026-11-27 from native 3dv0 and delta WSL2 to `134.175.154.64` with SNI `brc.tecs.ltd`, system CA validation, and TLS handshake only. No credentials, websocket upgrade, history request, configuration change, service restart, firewall change, or test listener was used.

| Port | From 3dv0 | From delta | Current observed route |
|---:|---|---|---|
| 443 | TCP refused | TCP refused | none |
| 8441 | TLS 1.3; expected DNS SAN and certificate SHA verified | same certificate accepted | existing Caddy route to local Ferroc relay `3211`; relay image remains the older `c7f0…` and does not mount HistoryRouter |
| 8443 | TLS 1.3; same certificate accepted | same certificate accepted | Caddy listener routes to a different existing upstream; it is not a Ferroc HistorySession route |
| 8444 | TCP connects; TLS fails `WRONG_VERSION_NUMBER` | same | existing `panpipe-relay` plaintext listener |
| 9443, 9444 | TCP refused | TCP refused | no listener |

Read-only `GET /health` returned HTTP 200 JSON on 8441 and 8443, but the 8443 route is not Ferroc. The tecs Caddyfile SHA-256 remained `938c81ddf13034c0c45bc20092150cf33e4365c0e3fc6864b2653a944bdede98`. Relay PID `3492291`, start ticks `313247809`, and image SHA-256 `c7f0acba6608af571e827be2b1c925d845d88cbef15ba50770c11be2a55443f9` were read back unchanged. The 8444 listener PID/image was also read-only checked. Caddy executable image hashing was not available to the current SSH user; its PID/start time and configuration hash were observed. No changes were made.

**Conclusion:** external TLS reachability exists on 8441/8443 from both hosts, but neither is a safe existing route for this HistorySession candidate: 8441 belongs to the old live relay, and 8443 belongs to another upstream. 8444 is plaintext. Reusing 8441 would require replacing or changing the live relay; routing 8443 would require altering an existing route. Neither was attempted. The TLS acceptance remains blocked pending an operator-approved routing change or an already-approved endpoint. This check is network reachability only—not a HistorySession positive/negative test, remote history reconciliation, production qualification, or DATA transfer.

Machine-readable receipt: `artifacts/3dv0-main-development/history-tls-reachability-v1/acceptance-v1.json` (SHA-256 `068302a15df4bc47c8724018f702e264a9436bb72e72bf769b45fcf174a4d1b2`).
