# Fleet directory relay CLI (#82)

## Local routing approval

A Windows/Linux `fleet-core` build can load one fixed directory catalog on the existing relay listener and store:

```text
ferroc relay --fleet-setup --fleet-directory-routes <relay-approval.json> ...
```

The local approval file uses version 1 with `catalog` (absolute local path), `catalogId` (the reviewed ID), and `ttlMs` (1..=300000). The catalog must be within its fixed window at load. This mode is mutually exclusive with `--fleet-data-config` and does not add routes from native callbacks or the network. Ordinary relay and single-file configuration behavior is unchanged when the directory option is absent. The catalog only approves relay routing; both endpoints still validate their own file authority, clocks, trust, and setup signatures.

The relay accepts only the next catalog round, with an exact structural match to the locally loaded grant and current authenticated devices. It permits at most five seconds of waiting for previous ticket delivery and release of the original DATA Pair owners; it checks current connection generations again during the wait. No successor is entered into the route history while waiting. The original setup broker, two DATA presentations, and one-shot tickets remain required. Observing a Pair release is not proof of peer receipt consumption or target settlement. No replay history is cleared, no automatic reconnect or retry is added, and no new listener, signing key or protocol is needed.

## Verification

Exact 265 Rust/Cargo inputs: `4890498375a0feca9beb0b4a1625bcd0bcf6197d019745c8345fd7df658966ca`. The eight-file patch passed byte-for-byte post-apply readback, reverse apply, format and diff checks. The prior 264-input archive was verified after managed backup registration `backup-83a243d6-4e49-4126-a1d9-a1b31636e2ef`.

Linux: 71 distinct library cases (72 executions), plus six CLI integration cases. The native same-process TCP/WS fixture completed 65 files without manual per-member relay approval. Independent audit bound 130 source/target events to 65 SQLite receipts, recomputed JobSpec/grant digests and target SHA-256. The existing stock target fixture also passed separately with its original relay configuration. Strict Clippy, default, fleet-only and explicit MSVC checks exited zero. A separate Linux stock relay CLI fixture verified three pre-start rejections, `/health`, actual process image, and natural SIGINT exit 0. The two fixtures are not an independent stock-process end-to-end directory run.

Windows: 44 distinct native cases and three real CLI argument probes, with original HANDLE-based image identity. The native suite includes the 65-file fixture; the CLI probes cover help, missing setup flag, and conflicting route configuration. Windows stock relay startup and independent stock-process DATA were not exercised in this increment.

The v1 library build failed on a missing `.await` in an existing test. The first Linux relay CLI smoke rejected an extra NDJSON record added by the fixture; the second logged a listener but timed out without a health or natural-exit receipt. These records remain separate from the passing rounds. The acceptance root is `artifacts/3dv0-main-development/directory-relay-cli82-v1/`: `integration-265.json`, `linux-originals.sha256`, `linux-v2/relay-catalog-original-audit.json`, and `windows-native-v1-summary.json`.

#82 remains open for stock source start/status/cancel and independent stock-process directory apply acceptance. No new full regression, two-host/public-TLS directory apply, commit, tag or production change is claimed.
