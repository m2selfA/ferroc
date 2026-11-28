# Current 225-input optimized Fleet DATA across two hosts (#94)

The exact optimized ELF already verified by the [local candidate gate](release-current225-candidates.md) and [target stdio gate](release-current225-targets.md) was used without rebuilding. Its SHA-256 is `d8eaead9c04d82abc239518bd07d365669518906e97562f37cea9b5fec0e10fa` and source manifest is `cbb74c30652c1e60953c0c8251a0b4d6fbe34b37e781899824d7b658c296ddbf`.

The source and isolated loopback Relay ran on 3dv0 native Linux, with the target on delta WSL2. Two bounded OpenSSH loopback forwards carried the test traffic through cap00. Each round used fresh paired identities, private roots, separate stock source/target setup descriptions, one explicit local relay approval and an OAuth MCP `send_file` request naming the exact devices, paths and idempotency key. A request with a different, unapproved idempotency key was refused before the valid start; the destination was still absent. The product's 300 s authorization and route caps were not changed. The common authorization window was derived from both local clocks, not imported as trusted peer time.

| Fresh no-clobber payload | MCP start to source completed observation | Target outcome |
|---|---:|---|
| 131,073 bytes | 1.535 s | SQLite schema 11 `completed`, exact receipt and bytes, zero live stage usage |
| 8 MiB | 2.003 s | SQLite schema 11 `completed`, exact receipt and bytes, zero live stage usage |

For each round, an independent replay re-encoded the job digest and compared source authenticated completion, target settlement, current Runtime MCP, the real target SQLite row and the actual source/target file bytes. All receipts matched field by field and target file SHA-256 matched. The elapsed observations include the MCP poll and are not steady-state throughput measurements. Parent directory durability remains `unsupported` in these receipts.

Original same-generation process records bind the ELF to all roles. The two agents and the test Relay were deliberately stopped with SIGTERM **after** settlement, not reported as natural exit 0. Both OpenSSH forwards stopped, no test candidate remained, and both existing service PIDs, generation and image SHA-256 remained unchanged.

The 226 sealed controller members include four original host archives. The independent replay rejected ten counterfactuals per round. Two auditor rejections are preserved: a Windows controller copy used CRLF while host originals used LF; the next version confused the MCP start `taskId` with the snapshot `id` and omitted the SQLite serialization of `preImageSha256: null`. The replay uses original host bytes for evidence and only normalizes line endings when comparing duplicate logs. Neither rejection modified the original transfer result or product code.

Evidence: `artifacts/3dv0-main-development/release-current225-data-v1/acceptance-v1.json` (SHA-256 `6e4e7f7d56200305f4f4f1bfdec678a3cb65b48e66880732f803d503c777d09e`). This is a bounded optimized cross-host stock DATA result over SSH forwarding, not public TLS, restart recovery, GUI, complete optimized regression, a signed release or deployment of the candidate into an existing service.
