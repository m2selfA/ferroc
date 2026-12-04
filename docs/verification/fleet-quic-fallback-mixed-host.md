# Mixed-host stock DirectPreferred transfer and real-block fallback (#85)

This run verifies same-source stock `fleet-quic` binaries across **cap00 (native Windows, `10.100.11.69`)** and **3dv0 (native Linux, `10.100.11.1`)** on the current 306-file 3dv0 development tree (`27fb80fa1fdf2e90d3f142120dbfb9f67beef1001464ee4e32475ee3cf1e4843`):

- Windows MSVC PE SHA-256: `a768e6d3d8089c7b027db1452c3e396d94609af8d576969a6734134081151813`
- Linux ELF SHA-256: `fcd72a60af527462933ffbddba09b283b50baed2b3d5b78d74105e3a1364e2a9`

Control traffic ran through an isolated stock relay on 3dv0 over an SSH loopback forward; direct UDP ran on the LAN between `10.100.11.69` and `10.100.11.1`. No firewall rules, proxy settings, product source, deadlines, or active services were modified. Unlike the silent-sink fixture, this run used a real Windows listener with no injected packet loss. The reverse direct path did not establish; the local ticket and settlement records show fallback. The earlier #84 UDP control established direction-dependent delivery, not the interception point in this run.

| Case | Direction | Exits (Win / Linux) | Carrier & outcome |
| --- | --- | --- | --- |
| `forward-direct-v2` | cap00 Win → 3dv0 Linux | 0 / 0 | Direct QUIC only (`preferred QUIC carrier selected locally`), 131,073 B settled, schema 11, receipt `4c2efe42-08fb-4b42-bf31-f291dda7b53f`, live debt `0/0` |
| `reverse-fallback-v2` | 3dv0 Linux → cap00 Win | 0 / 0 | Direct path did not establish; both peers retired and adopted the same decision (`preferred relay ticket verified locally`), settled 131,073 B via relay, schema 9, receipt `fe3fbc4d-ee16-4b62-8ade-edf6f8499a2d`, NTFS file object ID matched `settlement_origin.allocation.file_id`, private single-user DACL, 1 link, live debt `0/0` |
| `reverse-no-approval-v2` | 3dv0 Linux → cap00 Win | 1 / 1 | Reverse path without relay `fallbackUntilMs`; relay closed both control connections (`relay closed connection`), target DB 0 B, no published file or completion event |
| `forward-bad-pin-v2` | cap00 Win → 3dv0 Linux | 1 / 1 | Wrong leaf certificate pin on direct path; both peers failed TLS (`ApplicationVerificationFailure`), no fallback ticket, target DB 0 B, no published file or completion event |

## Preserved Fixture Failure (v1)

In the initial run (`v1`), `forward-direct-v1` succeeded over QUIC, and `reverse-fallback-v1` completed the full retirement vote, decision adoption, and relay ticket verification (`preferred relay ticket verified locally` on both peers). Windows target admission then rejected `host.db` with `private identity DACL must contain only one user ACE` because the fixture placed `host.db` directly under the inherited-ACL run directory instead of a private single-user subdirectory. `v1` originals and exit code 1 are preserved unmodified; `v2` moved only the fixture's Windows DB into a private `db/` subdirectory.

## Independent Audit and Boundaries

The 16 cap00 archive members (`296f60c7981323387d957e8f46dfe559dca07b81bb56f27273155c3a3888c4f2`) were re-read on 3dv0. The follow-up independently re-encoded JobSpec and request digests, checked the saved image records and bytes, bound three STUN transactions per case to observed tuples, and verified immutable SQLite integrity, both endpoint receipts, published bytes and Windows `settlement_origin.allocation.file_id`. The old audit's ten claimed controls did not exercise altered inputs and are excluded. Five actual mixed-host mutations were rejected by the same validation functions used for the originals: wrong file object, wrong published byte, wrong peer receipt, wrong bound tuple and publication in the refusal case. See `artifacts/3dv0-main-development/post77-85-evidence-replay-v1/replay-v2.stdout` (SHA-256 `c94cb626194676d3f4c1aa6b1f391b01887be4d882d18ead842933c0c3049c5f`). No runs or process observations were repeated.

This closes the mixed-host (Windows ↔ Linux) stock fallback evidence gap previously left open in #85. It does **not** resolve #84's unattributed Windows inbound UDP drop (reverse direct QUIC remains unverified), does not replace formal tag CI or the separate Windows debug budget check, and makes no release or deployment claim.

Evidence root: `artifacts/3dv0-main-development/quic-fallback-mixed-host85-v1/` (3dv0) and `E:/inter/Documents/Repos/ferroc/artifacts/quic-fallback-mixed-host85-v1/` (cap00).

The initial audit script (`audit-v1`, exit 1) read `settlement_origin.file_id` instead of `settlement_origin.allocation.file_id`; preserved unmodified. `audit-v2` (exit 0) produced the unchanged historical `acceptance.json`; use the follow-up replay for the actual negative-control results.

## Current host ingress control for #84 (2026-12-03)

A read-only current-environment control sent four 1,200-byte UDP datagrams from 3dv0 `10.100.11.1` to a temporary cap00 listener at `10.100.11.69:45591`. The source send process exited 0. The listener received no datagram during its five-second window and recorded `TimedOut`. The cap00 firewall snapshot contained the enabled persistent inbound rule `codex_sandbox_offline_block_inbound`, with action `Block`, profile `Any`, protocol `Any`, local port `Any`, remote port `Any`, and all non-loopback address ranges. No product process, firewall rule or service was changed.

This establishes a current host-policy block before the temporary listener. Three follow-up cap00 loopback controls also recorded `TimedOut`, including one after an explicit listener `READY` file. Those loopback runs are retained as harness-level failures because the listener implementation did not produce a successful local control. They are not used to attribute the remote block or to qualify product networking. Windows firewall blocked/allowed logging was disabled, so no packet-level firewall event was available. The remote result remains consistent with the current all-non-loopback inbound block, but it does not attribute the historical reverse-QUIC drop from #84. No historical firewall snapshot or packet capture exists, so #84 remains open. The raw remote control is `artifacts/3dv0-main-development/quic-inbound-control84-v1/acceptance.json` (SHA-256 `aa52b6e0c5c4e6464319e29b98d204b012078b3a80a93b7902085493db4989fd`), and the expanded control is `acceptance-v2.json` (SHA-256 `6788e0ae8bbdc31301362d2c57ba174c54c8e874f26d113a8b727167f19a57b9`); the listener receipt SHA-256 is `c46969e4030587b63b261880847afba8c16b06e17a621920f6921a1e9aff96a8`.
