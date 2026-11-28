# Current optimized Windows source to Linux target (#94)

This probe used the current sealed `cbb74c30652c1e60953c0c8251a0b4d6fbe34b37e781899824d7b658c296ddbf` optimized candidates. The cap00 Windows source used PE `62dbb5f77ccaea60d96cc8cd6b44c4fb1c858e24ea8fca77c88040b2413f5698`; the 3dv0 Linux target and temporary loopback Relay used ELF `d8eaead9c04d82abc239518bd07d365669518906e97562f37cea9b5fec0e10fa`. Neither was rebuilt or installed. See [optimized candidate verification](release-current225-candidates.md) and [the opposite direction](release-current225-win-target.md).

Cap00 reached the isolated Relay through an OpenSSH local forward. Each case used fresh identities, separate local approvals, explicit relay approval and an OAuth MCP request with the exact device IDs, paths and idempotency key. Each wrong-key request was refused and the target remained absent before the accepted request. Authorization and route caps remained 300 s.

| Fresh no-clobber payload | MCP start to source completion observation | Linux target |
|---|---:|---|
| 131,073 bytes | 0.384 s | Schema 11 `completed`; exact receipt and bytes; zero live debt |
| 8 MiB | 0.821 s | Schema 11 `completed`; exact receipt and bytes; zero live debt |

The source used DPAPI CurrentUser and passed three private DACL checks per case (source directory, identity directory, and source file). Native HANDLE readback before and after observed the same source volume serial, FileIndex, size and SHA-256. Independent replay rebuilt each job digest, compared the source authenticated observation, target settlement, current MCP result and actual target SQLite receipt, and checked both complete payload copies. Linux publication left no live byte or slot debt. Parent directory durability remains `unsupported`. Elapsed observations include MCP polling and are not throughput benchmarks.

The native Windows process generation and loaded PE were checked before controlled `TerminateProcess(1)`; the Linux target and Relay were stopped after settlement with SIGTERM. The temporary forward stopped and no candidate remained. The original 3dv0 service generation and image stayed unchanged. Cap00 showed no Ferroc process before or after the tests; no installed Windows service was exercised.

Evidence: `artifacts/3dv0-main-development/release-current225-win-source-v1/acceptance-v1.json` (SHA-256 `48c968d1b8778812e03d2fb4d9ef8c4fd6ccbc6788b71e99c89930025b283fde`). Replay checked 259 controller originals, including four original host archives, and rejected 12 counterfactuals per case. This is bounded fresh optimized DATA over SSH forwarding, not public TLS, restart recovery, GUI, full optimized regression, signing, tag CI or deployment.
