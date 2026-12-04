# 100,000-file stock workload — continuous verification (#90)

This report records the transition from manually advanced windows to an explicitly bounded supervisor. The fixed synthetic workload remains 100,000 files over the same native Linux 3dv0 source and delta WSL2 target. The stock product image, four lanes, per-file authorization, native scope bindings, 32-file catalogs, routing TTL and target limits are unchanged. Old 10k results remain 9,999 settled plus one unresolved anonymous debt in count10k-036; no new workflow clears or moves it.

## Current verified checkpoint

Windows 001, 002 and 003 have completed native verification and independent cross-host artifact replay, covering **3,072 files**. Window 003 completed 32 catalogs with 96 real stock processes, eight original target databases and 32 raw SQLite snapshots. All its source/target receipts matched the SQL and published-file SHA-256. Historical rows remained unchanged through four batches per library. Both endpoint scans matched the fixed window and stock capacity review selected zero files in all eight full databases. Minimum source startup headroom was 202,136 ms. This is one window's timing observation, not a future guarantee.

The exact window-003 seal contains 1,659 originals. Archive SHA-256: `c21a844d6b7062b737fa0f2d831e211bc86b4f89e6e5db3bfd23f2fa89ef4a46`; manifest SHA-256: `3a9ef3d60fc149f61180962cd7c2872ec322e8814a43a88035db8c649fcedc65`. Automatic 3dv0 replay returned the same native verdict. Local acceptance: `window-003-auto-seal-v1/acceptance.json`, SHA-256 `a63d969ef0618dcf9d182b65df1141a804f2ac810b8ebeede7ff280347ce2075`. Remote originals and replay are in `artifacts/3dv0-main-development/directory-capacity-100000-90-v1/auto-window-003-v1/`.

Window 004 was automatically started by the existing 003–006 queue; it is not covered by the sealed count above. The original queue task is `9c46d704-6277-4067-b340-372503660b34`. Its exact original exit and all four window checks must pass before the successor starts.

## Conditional continuation

Task `0b424394-d9b1-433e-a25b-cf5a58fd058a` waits for that original queue. On success, the test supervisor seals/replays windows 003–006, then invokes the unchanged per-window runner and native verifier for windows 007–098. Every successor requires a completed cross-host replay of the preceding window. It checks original script hashes, disk headroom and frozen input membership before dispatch. Failures stop dispatch; no automatic retry, cleanup of debt, replacement DB, or partial run promotion is allowed. All windows still use fresh local approvals and sequential original target owners.

The supervisor is finite (72-hour execution budget, separate bounded initial wait) and session-owned, not a new service or restart-durable deployment. `STOP-CONTINUOUS-100K` in the controller evidence root stops at the next window boundary. The final supervisor terminal deliberately leaves whole-run acceptance false: the complete 100k union and final acceptance still need their own audit.

The automation was tested with six sealing tests and four successor tests, including complete raw exit requirements, malformed/unsafe archives, changed input hashes, missing prior acceptance and non-overwriting failed receipts. The first seal-test attempt expected the wrong rejection gate on historical window 002; its original failure remains retained. The corrected test first verifies missing-marker rejection, then injects a test-only in-memory marker to reach the independent incomplete-cleanup rejection. No historical artifact was changed. The new sealer was then exercised against real completed window 003 and replayed on 3dv0 successfully.

No product source, release, production relay or active agents were modified. Completion of 100,000 transfers and real production-data qualification remain open.
