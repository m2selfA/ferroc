# Fleet directory target CLI (#82)

## Local target operation

In a Windows/Linux `fleet-core` build the target operator can opt in explicitly:

```text
ferroc --allow-dir <target-work-root> agent --home <paired-home> --fleet-setup <target-setup.json> --fleet-directory-target <target-confirmation.json>
```

The target setup uses existing version 2 identity, pinned peer, endpoint and local clock configuration. Require `rounds: []`, `dataRoutes: true`, SingleOwner and an explicit transfer plan with an existing private `hostDb`; on Linux use `linuxAnonymousStage: true`. History, source MCP, source task DB, retained checkpoints and parent creation cannot be used with this target entry. Ordinary `--fleet-setup` still requires 1..=4 static rounds. The target uses existing paired credentials or explicit manual credentials, and does not pair as a side effect of directory setup.

The strict version 1 local confirmation file has `catalog` (absolute local path), `catalogId`, `fleetId`, `clockUncertaintyMs`, `allowReplace`, `maxFiles` and `maxBytes`. The selected device is taken from credentials. It is not a remote request or an approval of the peer/relay. Confirmation reconstructs the catalog and rescans the target before opening the outbound connection. A no-op run with zero planned files returns without a connection. Nonempty runs do not reconnect automatically. The local drain message does not attest that the source saw the last ACK; it does not automatically close the connection. Ctrl+C requests orderly session shutdown.

## Verification

Frozen 264 Rust/Cargo inputs: `a001ea42ab1249daa57cce83ca84a594f2042c312e8b7154a13e14db30166c35`. The exact six-file patch passed post-apply byte readback, reverse apply check, formatting and diff checks. Pre-integration recovery: `backup-fb002dae-ca6b-4332-8618-7c3ff5d90a7c`. `artifacts/3dv0-main-development/directory-target-cli82-v1/integration-264.json` records the product and evidence hashes.

Linux: 43 library cases passed (including the stock CLI fixture explicitly executed after exclusion from the ordinary endpoint group), and six directory CLI integration cases passed. fmt, strict Clippy, default/fleet-only builds and explicit MSVC target checks exited zero. The real same-source Linux target CLI process accepted files of 3 and 131073 bytes via loopback TCP/WS with a native test-driver source and in-process relay. The fixture checked complete source/target receipts against target SQLite and file bytes, and zero live byte and slot debt. After both source ACK and target drain, SIGINT returned exit 0. Missing confirmation with zero static rounds, wrong catalog ID, a mixed static round, and disabled transfers each failed before any connection. The sealed Linux originals contain the Cargo assertions and two source completion events; this run did not export the target SQL or target logs for independent re-analysis.

Windows: 41 native library cases passed (16 endpoint, 25 setup config), and the actual CLI image passed three separate help/config-gate probes with expected exits 0/2/1 and no loopback connections. Each original executable load was bound to its process HANDLE before resume. Windows stock DATA transfer and console-stop operation were not run in this increment. Same-source native endpoint tests are not equivalent to those CLI behaviors.

## Still open

#82 remains open for stock source start/status/cancel, a relay-side local catalog handoff that preserves Pair drain and spent history, and independent stock-process end-to-end acceptance. No new full regression, two-host/public-TLS directory acceptance, commit, release, or production change.
