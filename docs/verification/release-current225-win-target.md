# Current optimized Linux source to Windows target (#94)

This probe used the exact already-sealed `cbb74c30652c1e60953c0c8251a0b4d6fbe34b37e781899824d7b658c296ddbf` source manifest. The Linux source and Relay used ELF `d8eaead9c04d82abc239518bd07d365669518906e97562f37cea9b5fec0e10fa`. The Windows target used AMD64 PE `62dbb5f77ccaea60d96cc8cd6b44c4fb1c858e24ea8fca77c88040b2413f5698`. Both came from [the current optimized candidate gate](release-current225-candidates.md), without rebuilding or installing them. The [Linux-to-WSL2 transfer gate](release-current225-data-twohost.md) remains separate evidence.

3dv0 hosted the Linux source and the temporary loopback Relay. The native cap00 target reached that Relay through one explicitly bound OpenSSH local forward. The target used DPAPI CurrentUser protection and a private NTFS root. Each round used fresh pairings, independent source and target setup descriptions, explicit relay approval, and an OAuth MCP request with the exact source device, target device, paths and idempotency key. App authorization and route caps remained 300 s. An unapproved idempotency key was refused and the destination was absent before starting the accepted request.

| Fresh no-clobber payload | MCP start to source completion observation | Windows target |
|---|---:|---|
| 131,073 bytes | 9.952 s | Schema 9 `completed`; exact receipt and bytes; zero live debt |
| 8 MiB | 3.435 s | Schema 9 `completed`; exact receipt and bytes; zero live debt |

The independent replay compared the canonical job digest, source authenticated completion, target settlement, current Runtime MCP result and original target SQLite database. Full source and target bytes and SHA-256 matched. The native HANDLE readback of the published file's volume serial and FileIndex also matched the allocation ID in the SQLite settlement history. Each round verified four private DACLs: target directory, database, identity directory and published file. The observed times include MCP polling and are not throughput benchmarks; parent directory durability remains `unsupported`.

The original Linux processes used SIGTERM after settlement; the original Windows image and creation FILETIME were checked before controlled `TerminateProcess(1)`. None of those stops is claimed as exit 0. The temporary SSH forward stopped, the original 3dv0 service generation and image were unchanged, and cap00 showed no Ferroc process before or after. This does not exercise an installed Windows service.

The first cross-chunk attempt was rejected after the intentional wrong-key refusal but before a positive call: the Windows harness lacked its `exists` read-only operation. The initial rejection and successful cleanup were retained. The clean-root retry added only that helper operation; no product logic or binary was changed.

Evidence: `artifacts/3dv0-main-development/release-current225-win-target-v1/acceptance-v1.json` (SHA-256 `7ecedac017ae0eb6233f1d9480ae0a4156c3c91d86d585632405517d15e72759`). Replay checked 260 controller originals including four host archives and rejected 12 counterfactuals per round. The scope is optimized fresh Fleet DATA to Windows via SSH forwarding, not public TLS, recovery, GUI, the full optimized matrix, signed/tagged release or production deployment.
