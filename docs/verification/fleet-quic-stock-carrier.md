# Explicit stock QUIC DATA carrier (#84)

Integrated in the uncommitted 3dv0 development tree. With `fleet-quic`, `candidateExchange.directQuic` opts into one static, fresh, non-MCP `DirectOnly` job. Both endpoints sign the same job. `dataRoutes` must be off; `localBind` and a local `transfer` plan are required. Cooperative cancellation, retained checkpoints, and implicit target-parent creation are outside this mode. The existing relay forwards setup and candidates but cannot issue a DATA ticket for this grant. Existing relay transfers and the `DirectPreferred` candidate mode retain their prior behavior.

`directQuic` requires local absolute `localCertDer`, `localKeyPkcs8Der`, and `peerCaDer` paths, `peerLeafSha256` (64 hexadecimal characters), and `serverName` (for the dialer). The private key file must pass the existing private-file checks and must match the certificate. These TLS files are separate from fleet signing keys. The peer address remains a local operator input.

After the candidates verify on the original `SetupLease`, the role-specific Quinn endpoint consumes the STUN socket retained by the same `RoutePlan`. There is no rebind or deadline reset: the five-second probe cutoff and ten-second route deadline start at welcome. The carrier verifies mTLS, the leaf pin, the address policy and the grant; the lease then rechecks role, full grant digest, deadline and current trust before file/DB access. DirectOnly has no fallback or automatic reconnect.

## Verification

Linux isolated v4 passed 85 distinct directed tests: two stock members, 27 config, 38 route, 8 exchange and 10 native QUIC. Strict Clippy passed for `fleet-core` and `fleet-quic`; default test compilation, MSVC target cross-check, and formatting passed. The integrated ten files match the candidate bytes, and both exact stock members passed again. This is not a full regression or Windows-native run.

The loopback fixture ran two full stock agent sessions in one test subprocess against the existing relay. DirectOnly was rejected by relay DATA admission. The wrong leaf pin produced no target file, job row, receipt, byte debt or slot debt. The positive case transferred 131,073 B across a chunk boundary with zero relay DATA routes. Across both cases the STUN responder saw four requests from the approved socket tuples. On the integrated run, the two completion events and reopened SQLite receipt matched field-for-field, the published file matched the fixed payload, and recorded debt was `(0, 0)`. Receipt: `e54f7ddb-4779-499a-b556-903d82160a9a`. Independent payload SHA-256: `dd84db969f4ff2abb79c8c2fbc06e8d8e02c46d6481c958e057f7ad7a24c58a7`. Both UDP ports were reusable within 88 ms after rejection and 77 ms after success in this run. These observations do not change the product deadlines.

## Evidence and rollback

Originals are under `artifacts/3dv0-main-development/quic-stock-carrier-v1/`. `compile-v1` retains the mutable-owner build failure, `run-v1` the immediate rebind failure, `run-v2` the eventual rebind followed by the non-private fixture inventory error, and `run-v3` the earlier successful transfer with the Clippy layout rejection. `run-v4` and `integrated` hold the passing raw results and exit files. No trust checks or product time limits were relaxed.

Baseline manifest SHA-256: `16ac6870b8152fb27ff6d8dc4271761be9d99b61dca36151c0871c34b8441f07`. Integrated patch SHA-256: `7b1257b9a1f6804b46b52b1947af6a421de5147b88cd2e7d6bd0654bf1bc20af`; reverse dry-run passed. Recovery archive SHA-256: `7d52b7abec2a8fe358a4be5fc19456787ee4a0dadcf6bee2d7cfe911f4e4fad6`, re-read from `backup-4613bbbe-2d3e-4ea6-bc09-5a04bc1978dd`.

#84 remains open for independent stock CLI processes, two-host and Windows-native validation. The earlier native two-host fixture does not qualify this entry point. #85 remains open for dual-end `DirectPreferred` coordination: one end timing out does not prove the other has not admitted DATA. No default route change, new service, release, deployment, or #90 evidence change.
