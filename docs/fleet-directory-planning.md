# Remote read-only directory planning (#81)

The opt-in `directory_scan` tool uses the existing agent connection and OAuth MCP routing. Each endpoint's operator selects roots in a local configuration file; remote requests can name only an approved alias. `fleet-dir plan` validates complete exported pages and generates a review-only planId. It neither contacts peers nor executes the plan. Directory apply and fresh per-file approval remain #82.

## Operator workflow

Pair each agent normally, then create its own local JSON config (the actual paired deviceId must match):

```json
{
  "version": 1,
  "deviceId": "ACTUAL_PAIRED_DEVICE_ID",
  "roots": [{
    "alias": "dataset",
    "root": "/approved/absolute/root",
    "exclusions": ["cache"],
    "limits": {
      "maxEntries": 100000,
      "maxPathBytes": 16777216,
      "maxDepth": 128,
      "maxHashedBytes": 67108864,
      "pageEntries": 256,
      "pageBytes": 131072
    }
  }]
}
```

Start the same agent with `--allow-dir /approved/absolute/root agent --home ... --fleet-directory-config /local/scan.json`. Windows roots use absolute Windows paths and normal JSON escaping. Current local-only config is mutually exclusive with `--fleet-setup`; it does not reread changes after startup or pair automatically. Native `Runtime::open_fleet_directory` supplies the same attachment. The underlying existing scanner requires transfer policy enabled; `--no-transfers` rejects scan attachment. Shell remains off by default.

Default agents expose no new tool. Configured agents add exactly `directory_scan`. Call through the existing authenticated relay:

```json
{"name":"directory_scan","arguments":{"deviceId":"SOURCE_ID","action":"start","alias":"dataset"}}
```

The successful ToolResult contains a `directoryScanPage` JSON object. Save that object as one NDJSON line, not the enclosing ToolResult/RPC envelope. If `page.nextCursor` is non-null, call the same device using `{"action":"page","scanId":"RETURNED_SCAN_ID","cursor":"RETURNED_NEXT_CURSOR"}` and append that returned object. Repeat until the null cursor on the final page. Do the same for the target. Errors, incomplete captures and empty streams are never empty directories. Explicitly selecting deviceId avoids ambiguous endpoint routing.

One synchronous scan may run at a time per Runtime. One completed bounded manifest is valid for paging for300s, without renewal from paging. Expired memory is released on the next page/start/stop; there is no background eviction timer. Starting another valid approved scan discards the prior cache, including when the new scan fails. Old/malformed/foreign cursors and stopped Runtime calls fail. The scanner retains its existing registry→filesystem gate lifecycle; shutdown waits for entered filesystem reads. A timeout or dropped request observer is not a hard syscall interruption guarantee. Only one bounded result is retained, not an unbounded history or a global process-memory guarantee.

Supply an explicit local constraints file:

```json
{
  "version": 1,
  "source": {"deviceId":"SOURCE_ID","alias":"dataset","root":"/source/root"},
  "target": {"deviceId":"TARGET_ID","alias":"dataset","root":"/target/root"},
  "maxSelectedFiles": 1000,
  "maxSelectedBytes": 1073741824
}
```

Run `ferroc fleet-dir plan --source-observation source.ndjson --target-observation target.ndjson --constraints limits.json`. The output contains `planId` and complete `details`, including changes, target-only entries to retain, source/target preconditions, both scan identities, manifests, exclusion rules, scan budgets and selected-file budgets. Each precondition describes the observed source and target (null target means observed missing). No directory/file is created by either scan or planning.

Default comparison is checksum. Optional `quick:true` uses size+mtime heuristics, explicitly may miss changes, and does not avoid the scanner's SHA reads. `allowReplace:true` permits an existing-file difference in the descriptive plan; it is not overwrite approval. Type conflicts and blocked descendants set `blocked:true`; without allowReplace, existing-file changes also block the plan. Exceeding selected byte/file budgets refuses the complete output. Target-only entries are retained; deletion is unsupported. The plan may be reviewed even when blocked. The standalone JSON/CLI/MCP workflow has no apply operation. A separately verified [native two-Runtime execution core](verification/fleet-directory-native-apply.md) now consumes fresh local approvals and real per-file IO owners; it does not make imported planId a write credential or complete the stock #82 workflow. The subsequent [native endpoint approval and source-only coordinator](verification/fleet-directory-endpoints.md) connects each endpoint to the existing setup/MCP task chain; explicit parent capacity and stock operator entry are still pending.

## Integrity and authority

Complete imports are bounded to64MiB each,256KiB per NDJSON line,100000 entries and the stricter endpoint limits. The parser checks exact record versions, non-authoritative mode, contiguous ordered pages, stable owner/header/total, terminal page, declared page bytes, cumulative paths/depth, exclusions, required SHAs, full manifest digest and measured file/byte totals. A read failure cannot substitute an empty manifest. Rules are exact UTF8 subtrees, not glob/gitignore.

The domain-separated planId hashes the exact serialized details (`ferroc/directory-review-plan/v1` followed by NUL). It binds source and target streams, roots, device/alias labels, all constraints and preconditions. It is a content identifier, not a secret bearer token, signature, stored approval or persisted execution job. Imported device labels and hashes are caller-supplied metadata at the CLI boundary: an attacker able to replace the whole input and recompute its digests can construct a different valid plan. Endpoint authentication is provided by the caller's actual MCP transport, not inferred from JSON. #82 must revalidate filesystem state and both local authorities rather than trust this import as authority.

Results remain `ReadSequence` and `ExactUtf8Unqualified`: external writes, mmap or Linux ancestor moves are not excluded, and cross-platform names are not qualified for publication. Inspection may update OS-managed atime. Zero-write claims refer to product-created/mutated directory entries and file contents, not storage metadata read side effects. The agent's existing general-purpose tool policy is unchanged; exposing directory_scan does not turn the whole agent into a readonly sandbox.

No new service, wire authentication domain, grant/signature, journal, stage, deletion, DATA transfer or production deployment is added. The ordinary scanner, exact-subtree filter, HMAC pagination and diff logic are reused.

## Verification

Frozen247 Rust/Cargo inputs; source-manifest SHA `cb4ffd21fa483ce941c93cb7116ca85e22a958933ae933b8616f036eef8d41e6`. Linux68 native related cases plus6 existing realCLI cases passed; Windows74 native cases passed with1 platform helper ignored. fmt, strict all-feature clippy, default/fleet-only all-target checks and explicit Windows MSVC check passed. These are directed gates, not a fresh full product regression or release qualification.

Real two-host stock candidate `9a9267748965d90260c858ff330292f4a3ed20c21ed23e8aed4be24d3a7a85b2` ran on3dv0 nativeLinux anddeltaWSL2 over isolated relay/OAuth with controller SSH forwarding. First round (3source pages/2target pages) produced blocked conflict plan `plan-203fb3dbe6db423bd6264447983e8925d0ecc9207519a88e98ae8d14159cc4a9`. Second round explicitly excluded the conflict subtree and enabled descriptive replacement;2+2pages produced unblocked plan `plan-07539b53d30fc766efe636df41709f3ce3eb78c26447da9c6347a31ce8570518`. Both selected two files/6bytes and retained target-only.txt. Each round exercised9 remote/CLI refusal controls. Actual file contents/names/mtime/mode/inode stayed identical; self-owned processes exited, original agents retained same generation. This does not qualify publicTLS directory operations, Windows remote CLI,100k actual network planning or apply.

Original compile failures (JSON macro syntax; negative-test Debug bound), input-enumerator absolute-path filter error, SSH observation timeout, and auditor default-value/field-order assumptions are retained separately. Linux final test image bytes were read through `/proc/PID/exe`; its late imagePath lookup for a short-lived process fell back to the proc path, so that path field is explicitly unqualified rather than rewritten. NativeWindows proof uses original process HANDLE and creation time.

Evidence: `artifacts/3dv0-main-development/directory-plan81-v1/`; controller copy `ferroc-directory81-20261129`. Pre-integration exact242 archive was registered as pinned `backup-436a5c53-ef3b-424e-a545-5f7f1b119dcc` and actual archive SHA `3fb3a1b231e796186f12a6c44b53c10c0ab94ad64f9f1709be383bf6f44477f4` independently re-read. Production preview.8 services remain unchanged by this feature batch.
