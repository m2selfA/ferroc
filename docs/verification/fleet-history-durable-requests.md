# Source-local durable history request admission (#139, #145)

Verified and integrated on 2026-11-25. Canonical Rust/Cargo inputs: **225**, manifest SHA-256 `95e0c41c8622deb196faaa2c97b29ebd8fb311f425bfd557ebb8a9c147e37393`. This source was verified in isolated build roots, then applied as an exact eleven-file patch. The binaries retain their actual isolated build provenance; integration is not a release or deployment.

## Behavior

A stock source history query now commits its configured request ID to its existing fenced source task database before starting a query worker or opening a connection. If a query fails without producing a report, cancellation or a process crash does not free that ID. A later process must use a new ID and a new local approval. The original defect was reproduced with real stock CLI processes: after a lost result, the same ID increased source WebSocket admissions from one to two. The fixed path rejects locally with the count still one; an independently approved new ID completes and persists the matching target receipt.

Coverage is explicit:

- The single stock CLI source path reserves before backend creation.
- `HistoryRetryApproval::Source` carries a source journal; every admitted retry reserves its own ID before worker/session startup.
- The explicitly configured GUI local HTTP MCP `transfer_reconcile` operation uses that retry path. `get` and `transfer_get` remain local read-only observations.
- A caller composing the lower-level native `HistoryQueryBackend` directly must explicitly call `HistoryQueryApproval::reserve_source_request` if it requires durable source-local idempotency. The backend does not select a database or silently add this side effect.

Target history queries remain read-only. No service, listener, relay message, DATA permission or lease is added. The source's stored target-history report remains a historical authenticated peer observation. **Original DATA ACK delivery remains Unknown**, even when v2 separately verifies source-signed acceptance of the query result.

## Persistent and lifecycle boundary

`source_request_journal.rs` adds `ferroc_source_history_requests_v1`. The first durable admission transaction creates this table and promotes source metadata from schema2 to schema3. New readers accept valid2/3 and reject mismatched schema/table combinations. Ordinary opens and read-only history/recovery selection do not perform this promotion. A real archived schema2 CLI rejects schema3 without changing the database or opening a query connection.

The table holds at most **4096 IDs**, with bodies limited to **2048 bytes**. Full or corrupt history refuses admission; entries are not evicted. Each record binds the configured request ID, local scope, source task and revision, full job identity/digest/size, local and peer identity keys, and endpoint digest. Configured request IDs and wire approval-slot IDs remain distinct. One live approval can reserve only one request.

Admission checks the original database and parent objects under the same native fence. An IMMEDIATE SQLite transaction revalidates the exact approved source task. SQLite busy timeout is zero during the operation and is restored afterward. Runtime registry/fs_gate locks are not held over SQL; an operation owner keeps shutdown draining through the commit and final trust/lifetime check. A committed request remains spent if a later trust, budget, stop or worker-admission check fails.

A genuine negative control exposed an insert-confirmation defect: `RAISE(IGNORE)` allowed an INSERT statement to return successfully without retaining a row. The fix requires one affected row, schema3, and exact request body/hash readback inside the same transaction before commit. Both ignored inserts and inserts removed by a trigger are rejected. Schema3 report persistence must match the admitted configured request/scope/job; existing exact report idempotency remains unchanged.

This is protection within the configured source database and fence domain. It is not a target-wide/global replay ledger, database rollback defense, trusted-native-caller sandbox, or automatic approval. Deleting/replacing the database does not preserve its historical idempotency guarantee.

## Final source verification

| Evidence | Actual result |
| --- | --- |
| Linux, 17 native targets | **1180 passed / 0 failed / 30 ignored** |
| Linux main library | **1118 / 0 / 29** |
| Linux doctests | **7 + 99 passed** |
| Independent Linux default-feature gate | **1 passed** |
| CI validator and crypto oracles | **13 tests; six oracle groups passed** |
| Windows, 17 native images | **1281 / 0 / 44** |
| Windows main library | **1218 / 0 / 42**, 2326.28 seconds, natural exit0 |
| Independent Windows default-feature gate | **1 / 0 / 0**; combined total **1282 / 0 / 44** |

Linux original outer and every required stage exited0. Actual ELF paths, SHA-256, pre-execution enumeration and process identities are bound to the source manifest. The independent archive includes **169 originals and20 actual ELFs**; remote and controller replay each verified the same originals and **1 positive +25 refusal controls**.

Windows enumerated17 images before execution. Each process was created suspended for original-HANDLE image/creation-time verification, then resumed; these controls are not ordinary startup latency measurements. The main library retained its original45-minute budget; other target budgets and product assertions were unchanged. Thirty-five disjoint native preflight cases plus two ignored helpers are recorded separately and are not added to the full counts.

The original Windows runner exited1 **after the library itself naturally exited0**. Two child summary streams interleaved status/count fragments. The archive's original parser, original output and error remain unchanged. A separately hashed parser supplement reconstructs only the observed lossless two-summary shape, taking both statuses, all counts and times from original fragments. It passed two positive and15 refusal controls; the1218 parent passes match all1260 enumerated members, with21 child summaries excluded. Only the16 previously unexecuted targets and default gate were continued on the same package, image identities and budgets. The library was not rerun. Independent auditing retains original runner1 and continuation0 and passed **1 positive +37 refusal controls**. **579 Windows originals** were replayed on3dv0 with identical results and hashes. Both drive-mapping cleanup cycles and actual candidate-process cleanup passed.

## Preserved failures and fixture corrections

The original stock-ID reuse and SQLite ignored-insert red rounds retain their original source/image/logs and101 exits. Cancellation assertions were corrected to require unchanged pre-existing history tables, exactly the admitted ID set, no successor/report where prohibited, and unchanged target database/file; they no longer incorrectly require the entire source database to remain byte-identical after intended durable admission.

Earlier #139 Windows full **1207/8/42** and #142 related-group **46/1/3** remain rejected. The #142 group naturally stopped at the 12-second old-schema-reader wait; its first observer covered the current CLI but missed that short-lived child. Two later, independent exact-case runs pinned the archived old reader image (`ddfc4901…4246bc3`) and captured it through the original Child HANDLE: PID **314856**, creation FILETIME `134401010107978575`, **27 ms**, exit 1; and PID **661568**, creation FILETIME `134401015273131578`, **34 ms**, exit 1. Both logs show schema-3 refusal, unchanged source DB and no new WS connection. The 27 ms case is in the 22-original archive SHA `c978f6bf…0301b9e`; the separate 34 ms case is in the 88-original archive SHA `c636986f…aa84c0e`. The separate 12 ms sample is the test-helper HANDLE control, not the old reader. These observations close the bounded child-identity/exit capture gap; they do not explain the earlier live PID 203584 stall or the six original stock-CLI timeouts, and do not reclassify either rejected run. No product root cause or fix is claimed.

143 subsequently passed its main library1218/0/42 but failed `core`17/1: a pagination fixture blindly waited2seconds and read four empty pages. The remaining12 targets38/0/1 plus default1 passed separately; they do not turn that original run into a pass. A real stock MCP control held the producer on stdin, observed four empty pages after2100ms, then released it and read the exact1–12 sequence in four three-line pages with zero dropped bytes. The test-only fix holds output until start returns, uses a non-consuming negative-offset observation with a10-second bounded readiness wait, then retains the exact four-page assertions. Linux and Windows `core` each passed18/0;71 sealed files retain the first sealer's invalid tautological assertion as a rejected tool version. Product pagination code was unchanged.

145's first package reused a shared Cargo target cache: nineteen PE files matched143, including a library embedding the old compile directory, while the package claimed the new directory. That package was rejected before Windows execution. Its Linux run was explicitly stopped for invalid provenance (`-15` outer,98 wrapper); the original erroneous `naturalExit:true` flag has a separate erratum. The final145v2 builds used initially absent, independent target directories. The first Cargo library artifacts had `fresh:false` (compiled this run), and PE/ELF embedded compile roots were verified against the current candidate before acceptance. All original cache and preparation-script failures remain archived.

## Integration and evidence

All223 baseline hashes and the exact file set were checked before mutation. Old138's **806 sealed files** and its complete recovery source archive were revalidated. The patch SHA-256 is `51bd1f16b2dc3844f707c2394b66200c333581c8d425898b9c5abb744895a3d9`; after application, the canonical225 files exactly matched the verified manifest. Reverse patch check and `git diff --check` passed.

Evidence root: `artifacts/3dv0-main-development/process-readiness144-v1/`, especially `full145-v2`, `windows-full145-v2`, `integration-before-v1.json`, `integration-after-v1.json`, and `final145-v1/acceptance.json`.

- Linux archive SHA-256: `e856ea790db10fb05bf346cad9e3fcfb78da511a9923c1f16a073fd4f001e51b`.
- Windows archive SHA-256: `59075fdb6e4f2da8eaa49159b21620bfc87fec81727020974b9d3e72d62e6d8a`.
- Windows package SHA-256: `9d36fc90b9def0535bad1ffd23ff5b437101b42083820460808eaf0513cb9efc`.
- Parser supplement SHA-256: `7b47217147a1564630fb9483c636a32a26b1cd7a7c7363a8c6e00c4712a08a54`.

Public two-host HistorySession TLS, global replay protection, tagged CI, signing, optimized full-runtime qualification and production deployment are not closed by this increment. Existing140 optimized artifacts retain their older224-input build provenance. No commit, push, tag or active-service replacement accompanies this integration.
