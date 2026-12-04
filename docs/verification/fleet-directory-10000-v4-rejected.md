# 10,000-file run: v4 rejected, durable partial settlement (#90)

The unchanged stock ELF `a95930aa4e2590840c3741f3e3865c0179eda2aa4bb05effca79d88dba1425cb` ran in four isolated SSH-forwarded lanes, from 3dv0 native Linux to delta WSL2. The v4 launcher exited 1. Its completion files covered 4,544 jobs in 71 catalogs. The automatic receipt and native post-run gates did not run the full audit; an unavailable process `ExitCode` property and a missing expected receipt are observer outputs, not the transfer failure. Earlier v3 remains rejected by its original observer even though 512 two-sided settlements were recovered from its original SQL and process records.

| State of the fixed workload | Files |
| --- | ---: |
| Completed catalogs across v3 and v4 | 5,056 |
| Completed prefix of the failed catalog `count10k-036`, wave 2 | 63 |
| Unstarted files in 39 unchanged, empty bound databases | 4,880 |
| Unsettled file with anonymous-stage debt | 1 |

An independent replay joined 5,119 unique two-sided receipts to target SQL and published file SHA-256. All 81 new journals were read from raw SQLite originals; 5,120 rows comprise 5,119 completed and one transferring. The 17 old journals and bindings remained byte-identical with 2,123 historical rows. The source and target processes for the rejected catalog both exited 1, not via their harness timeout. The isolated relay was stopped later by its 330-second watchdog; this is not evidence of the initiation of the earlier failure. Candidate processes and forwards are gone, production agents were unchanged, and no full zero-transfer case was run.

## Failure and retry boundary

`count10k-036/wave-2/bucket-07/file-127.bin` is absent. The original row records 8,193 received and reserved bytes, one slot, an anonymous allocation, `verified=false`, no intent and no receipt. Therefore this is not a completed file whose DATA ACK was lost. Stock `fleet-inventory --disposal-plan` with transfers disabled identified `AnonymousUnobservable` / `anonymousDebtCannotBeReleasedByAbsence`. Main DB and binding hashes did not change. No recovery, migration, deletion or admission was attempted on that partition.

The source finished 246.619 ms after the catalog's fixed wall deadline on the same host. In the 71 successful v4 catalogs, source exit margin was at least 9.588 s; 19 had less than 30 s, six less than 15 s. These measures make limited deadline headroom a supported risk, not proof of the first failing operation. The directory target drain in `src/transport.rs` precedes the detailed error logger and propagates a generic error from `src/directory_target_session.rs`. The MCP source observer also reports a generic failure. The original reason is undetermined.

The new read-only stock review covers the 39 clean partitions in 16+16+7 groups and emits 153 sequential batches of at most 32 files. 3dv0 rehashed all 4,880 original source files. No product deadline was changed and no retry was started. This review grants neither authorization nor reservation. A subsequent clean-scope execution must use fresh observations and separate approvals, and must not touch `036`; it cannot close the original 10,000-file goal while that job remains blocked. The 100,000-file run has not started.

## Provenance

`artifacts/3dv0-main-development/directory-capacity-10000-90-v1/v4-rejected-originals-v1.tar.gz` contains 627 sealed inputs and their hash manifest. 3dv0 verified every member and independently replayed the partial audit. The first readback fixture incorrectly expected JSON `verified` to be null; the separate corrected version used the actual boolean and re-read the original SQL. The first cross-host replay gate required raw equality of a regenerated text file; reconstruction proved that the plans differed only by CRLF/LF. Both raw plan digests and all original verdicts remain separate. No product source, active service, or published release changed.
