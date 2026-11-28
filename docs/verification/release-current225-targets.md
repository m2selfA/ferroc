# Current 225-input Linux candidate on deployment targets (#94)

The exact sealed Linux archive from [the local optimized candidate gate](release-current225-candidates.md) was copied to a separate `0700` directory on `delta` and `tecs`; it was not rebuilt or installed. The archive SHA-256 is `39a8c6a024ff0306bb404d81d1ebb7f539e95849ead5e27815299b39cecba9a9`, with ELF SHA-256 `d8eaead9c04d82abc239518bd07d365669518906e97562f37cea9b5fec0e10fa` and source manifest `cbb74c30652c1e60953c0c8251a0b4d6fbe34b37e781899824d7b658c296ddbf`. Both copies matched all nine package members and the checksum list before execution.

| Target | Observed native environment | Candidate result | Existing process |
|---|---|---|---|
| `delta` | x86-64 WSL2, glibc 2.44 | PID 1693739; stdio initialize, 25 tools, exact write/read and disk match; exit 0 | PID 596607; start ticks, original image path/object and SHA unchanged |
| `tecs` (`vm-0-12-rockylinux`) | x86-64 Linux, glibc 2.39 | PID 3324637; same checks; exit 0 | PID 3492291; start ticks, original image path/object and SHA unchanged |

The probe bound each live `/proc/<pid>/exe` and its glibc mapping to the original child before sending MCP requests. It used a private file root and `--no-transfers`; no automatic fleet tools appeared. Both probe children exited and neither touched the existing deployment. The native host observations above do not replace the separate glibc 2.17 container receipt, the prior cap00 optimized PE checks, or a live cross-host Fleet DATA test.

The `tecs` transfer tool's upload verification warnings and archive download `source not found` result are recorded separately. The remote file size and SHA were verified directly; the archive was then recovered using the same SSH alias via batch-mode OpenSSH SFTP and matched the remote SHA. No replacement upload was attempted.

3dv0 replay independently validated the 12 original members per host, the two distinct boot IDs, all MCP replies and file bytes, the exact loaded images, and the unchanged pre/post Ferroc process baselines. Ten counterfactuals per host were rejected. All files sealed by the previous local optimized gate and the current Rust/Cargo inputs were rechecked unchanged.

Archive and replay evidence: `artifacts/3dv0-main-development/release-current225-targets-v1/acceptance-v1.json` (SHA-256 `da511de255b989a29ccb5ead5adeff42dbab6d4b8442455377cb208c80803c13`). The isolated candidate directories remain available for an authorized later probe; no service installation, production configuration change, signing, tag CI, push or deployment occurred.
