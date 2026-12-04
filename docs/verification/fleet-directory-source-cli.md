# Fleet directory source CLI (#82)

## Operation

Use one catalog produced by `fleet-dir draft` and verified with `fleet-dir review`. Separately confirm the catalog at the relay and on each endpoint. Start the approved relay and target first; wait for the target connection, and then start one local source run:

```text
ferroc --allow-dir <source-root> agent --home <source-paired-home> --fleet-setup <source-setup.json> --fleet-directory-source <source-confirmation.json>
```

The source setup is version 2 with the expected device and pinned peer, `rounds: []`, `dataRoutes: true`, `singleOwner`, explicit local clock authority, and a `transfer` block with `mcp: true` and `windowChunks: 1..=8`. Do not configure a host DB, source task DB, target parent creation, checkpointing, recovery, history, Linux target stage mode, or cooperative remote cancellation in this source mode. The internal task table uses the existing MCP worker; the session advertises no remote tools. Ordinary MCP setup still requires static source rounds.

The strict version 1 confirmation uses `catalog` (absolute local path), `catalogId`, `fleetId`, `clockUncertaintyMs`, `allowReplace`, `maxFiles`, and `maxBytes`. The source verifies the exact fixed catalog and reobserves its own tree before connecting. Each selected file is rechecked under the existing endpoint rules. This is a one-shot session: no reconnect, resubmission, or new grant. Existing target parents are required; no deletion or empty-directory/mtime application is implied. An empty run completes without networking.

The source writes version 1 `fleetDirectorySourceStatus` NDJSON to stdout. `settled` and `settledBytes` count authenticated source-observed receipts, not in-progress traffic or target durability. On Ctrl+C the source stops admitting later files, cancels its local task, waits for local session drain, emits `cancelled`, and exits nonzero. Cancellation does not roll back published files or attest remote cleanup; `remoteCleanupConfirmed` is always false. It is not a new remote command. The target's local drain event is distinct from the last source ACK.

## Verified scope

The frozen source set has 267 Rust/Cargo files (SHA-256 `43ddafede5962e0177f8539aa2604969dd891a06a633dfe3d41e986e13c3d470`). A reversible ten-file patch integrated the exact verified bytes. The managed 265-source recovery archive is `backup-d86aac46-a355-4465-b76c-3da20b9be550`. Source input readback, reverse apply, formatting, diff checks, strict Clippy and explicit Windows target checks passed.

Linux ran independent stock source, target, and relay processes on a single loopback host. The initial 65-file sync, repeat with zero transfers, one-file replacement, source drift before approval, target size/pre-image drift after target confirmation, and source SIGINT before DATA passed as separate scenarios. Positive transfer and replacement each had three independent processes with exit 0. The original SQLite/target-file/log audit independently matched 66 receipts and 132 completion events, re-encoded JobSpec/grant digests, and rejected four evidence substitutions. The pre-image and cancellation scenarios did not add target rows; previous receipts and observed target content were retained. Target-only retention was checked by a separate planning test, not a stock transfer scenario. Linux directed gates: 45 library executions (including both explicitly run CLI fixtures), six CLI integration cases, and one separate retained-target planning test.

Windows native testing covered 71 library cases, one existing process helper not directly run, and three stock source CLI preflight probes. Windows independent stock processes were not used for DATA or console cancellation. The sealed Linux originals number 380 (336 from the six stock scenarios); Windows originals number 68. The first rejected three-process attempt stopped before file transfer because the old MCP task attachment required a static source round. The new directory-only attachment keeps the normal MCP guard unchanged. The rejected round and the earlier passing v3 without the v4 originals remain separate.

Reports: `artifacts/3dv0-main-development/directory-source-cli82-v1/integration-267.json`, `linux-v4/stock-independent-audit.json`, `linux-originals.sha256`, `windows-native-v1-summary.json`.

This closes #82 for bounded, explicit catalog apply over the Linux loopback stock topology. No Windows stock end-to-end, dual-host/public-TLS directory sync, in-flight DATA cancellation, full regression, release, or production change is claimed. #83 tracks empty directories and mtime; #90 tracks the larger-scale acceptance.
