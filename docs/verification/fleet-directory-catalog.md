# Fleet directory handoff catalog (#82)

## Current capability

On Windows/Linux `fleet-core` builds, generate an **unsigned** fixed catalog from two complete scan exports:

```text
ferroc fleet-dir draft --source-observation source.ndjson --target-observation target.ndjson --constraints constraints.json --options options.json
ferroc fleet-dir review --catalog handoff.json
```

`draft` writes the catalog to stdout. Use `draft` output as `handoff.json` for `review`. `options.json` binds `fleetId`, `issuedAtMs`, `deadlineMs`, `idempotencyPrefix`, `chunkBytes`, `clockUncertaintyMs` and `taskTimeoutMs`. Use an independently selected, fresh idempotency prefix for a different operation; do not clear old idempotency history. `review` rebuilds both observations and the checksum plan, then checks ordered member IDs, full JobSpec digests, fixed grant digests and the outer catalog checksum. These are integrity checks, not signatures or current filesystem observations. Both endpoints still need their own local approval and the relay needs separate local routing approval. The catalog contains path metadata; handle it as local operator input. The current catalog rejects quick/conflicted plans and missing target parents. Nothing in `draft` or `review` starts a transfer, permits a write or deletes target-only content.

## Verification and integration

The exact 261 Rust/Cargo inputs (`73ac6a2e763e3e2965c7f6ad136cb37708178afc65be3ddd4610c0a5131f9cc9`) were integrated into the 3dv0 working tree in a 31-file patch. Prior 255/257/259 capacity candidates retain their original result scopes. The verified 253 input backup is `backup-abe07f02-9f70-4404-8a30-9e262fb2d34c`; its archive bytes and SHA-256 were read back. Reverse apply, formatting and diff checks passed. No commit, tag or deployment was made.

Linux: 26 native directed tests and six separate CLI integration tests. Windows: 26 distinct native directed executions, including the explicitly run CLI case; no selected case left ignored. The original Windows runner rejection preceded native evidence collection for its fast selected test group; the corrected round records each test image by its process HANDLE before execution. Product source and assertions were not changed to qualify the observer.

On each platform, four same-process Runtime/session/relay scenarios completed 2, 9, 17 and 65 files. The target SQLite is checked read-only; 93 members per platform match independently recomputed JobSpec/grant digests, bilateral receipts and target SHA-256. Five Windows evidence counterexamples were rejected. The controller read back 206 Linux originals without hash differences. Linux planId replay used the candidate CLI, not an independent plan encoder. Earlier observer and audit failures remain separate; the final auditors distinguish logical file UUIDs from OS file IDs, canonical hash domains, SQL ordering from plan ordering, and a separately executed ignored test from an unexecuted one.

Evidence: `artifacts/3dv0-main-development/directory-catalog82-v1/`, particularly `integration-261.json`, `linux-v3/audit-catalog-v7/audit.json`, `windows-audit-v5.json` and `windows-original-sql-v2.json`. This is directed native plus CLI draft/review evidence, not a full regression, independent stock apply, dual-host directory apply, public TLS or production qualification.

## Next acceptance boundary

Keep #82 open. Add explicit endpoint-local catalog confirmation and lazy activation of the exact already-approved target member on the original session. The target needs a real previous-worker/host drain check and offer handling that cannot race arming; sleep is not a readiness proof. Provide source start/status/cancel that only selects a locally approved run. Preserve original replay history and capacity gates. Then verify the stock process path (including zero-transfer repeat, changed preimage, cancellation, stale plan and rejection of remote permission injection) before advancing #83.
