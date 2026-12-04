# Exact-content Windows pre-DATA stage disposal — #148 bounded increment

**Integrated in the uncommitted worktree, not released.** `--discard-stage` permits a nonempty Windows v3 named stage only after explicit approval of its actual current length and full SHA-256, in addition to exact row digest/stoppedowner/reviewed revision/recorded FileID. The prior `--discard-empty-stage` flag remains zero-length-only. This does not authorize ordinary crashed v4 receiving-stage cleanup. Preview.8 is unchanged.

## Semantics

Content length must be1..=1GiB and no greater than the original allocation. Missing/mixed flags, malformed SHA and over-budget input refuse before DB initialization or owner recovery. Linux refuses the destructive mode before opening the host. An operator must independently review current stage bytes; the command must not import the desired final-file digest from JobSpec as approval for partial content.

The candidate reuses original-handle DELETE/shareREAD, real Runtime gate, native same-DB fence, IMMEDIATE/CAS before effects, temporary busy_timeout0/restoration, private parent/ACL/singlelink/path checks and the bounded default-stream-only gate. After exclusive reopening, the entire approved stream is hashed in64KiB blocks through that same File; identity/length are checked per block, followed by exact digest, path, stream set and current row observation checks before disposition. The plaintext buffer is zeroized. No pathname deletion, permission repair, retry, fallback, new service or schema is introduced.

The original v3 absence predicate is unchanged. Receive admission writes v4 BEFORE DATA, so v3 nonempty bytes can come from external/pre-receive writes; they are not recorded verified DATA. Even exact approval of a recovered v4 stage's bytes cannot convert that row into never-received v3. New v4 disposal needs a distinct durable operator-cancellation history, old-reader gate and crash-finalization path. It cannot erase progress/checkpoint provenance to reuse this contract.

On success `discardedStage` describes `observedBytes`, `observedSha256`, `observationScope:localReadSequence`, `dataReceipt:false`, and `physicalBytesReclaimed:null`; the allocation settles Cancelled. The persistent AbsenceRelease still records original allocation cancellation/absence, not the deleted bytes' durable hash or peer ACK. Owner takeover may commit before later refusal. If deletion succeeds but SQL fails, the allocation remains fully charged until a separate fresh explicit absence release. Mmap/privileged interference is outside the cooperative read-sequence guarantee; no stable content snapshot or power-loss guarantee is claimed.

## Actual verification

| Group | Windows passed/failed/ignored | Linux passed/failed/ignored |
| --- | --- | --- |
| Content and existing empty-discard tests | 27/0/2 | Windows-only |
| Read-only disposal plan | 13/0/1 | 15/0/1 |
| Inventory CLI | 8/0/0 | not repeated in this increment |
| Release CLI | 5/0/0 | 6/0/0 |
| Reconciliation | 24/0/2 | 23/0/2 |
| Actual content CLI | 1/0/0 | unsupported-platform checks above |
| Actual empty CLI | 1/0/0 | prior path regression above |
| Unique passed | **79** | **44** |

Ignored stock cases are explicitly executed later and counted once; helper/archived-reader ignores are not passes. The Windows suite runs natively under Rust1.98 debug/default stack; both strict all-features/all-targets Clippy, Linux default compile, explicit Windows-target compile and formatting pass. There is no full-regression or current release qualification claim.

New native tests use actual3B,131073B and8MiB objects and verify cancellation plus zero logical debt, while received stays0 and no receipt is created. WrongSHA/length, oldemptyapproval, same-size content rewrite, alternate stream, active writer, excessive length and matching-content v4 receiving state refuse and preserve objects/debt. A SQL ABORT after approved object deletion preserves the entire original row; a subsequent separate fresh absence release succeeds.

The actualCLI test uses two independent131073B fixtures: wrongSHA rejects while preserving the object and stage allocation; the correct command with transfers disabled returns the independently recomputed SHA `2a5d55acf4e36c1c64176ec9a2ad8872457aeb0bfac8b2396cb6f3c2335f0dd9`, Cancelled and0/0 debt, and a repeat request refuses. The old empty CLI also succeeds separately. File paths/objects are isolated self-created fixtures, not real user leftovers. Cargo root mappings and retained PE hashes bind execution; no independent per-child OS module-load observation is claimed.

## Negative evidence and provenance

A controlled red test binary removes only the new SHA comparison. It returns an Ok Cancelled Snapshot for an explicitly wrong content digest, causing the exact wrong-SHA test to fail with101. The normal candidate restores the comparison and passes the same test; this is a negative control, not a failed released version. Red source/image/logs remain alongside green evidence. The first Windows launcher failed parsing an unmatched parenthesis before creating test output or running any product; corrected script was versioned and AST-checked. A nonunique SSH edit anchor was rejected before writing and then resubmitted with exact field context. Prior empty-stage ADS, pending-HANDLE and Clippy error records remain separate and unchanged.

Root: `artifacts/3dv0-main-development/discard-content148-v1/`. Baseline main56d96582 plus verified uncommitted empty/plan input; baseline archive `5075b6d8ac990b9533f6a17a1829afd00967e242749138f2752f6530e3eed69a`. Final230 Rust/Cargo manifest SHA `d5434d196e007b0927dda1f8aca53128da05c783b82f63327ce3b76db3948e63`; source archive `f4b5f14cf1cc4f5d6ff1ea2b9f088f9e15c177999a7fe276733df6eda990e211`. Exact integrated bytes match; the journal change is comment-only and old host/fence/reconciliation/receive/identityWindows implementations are unchanged. Later report edits are documentation-only.

Native Windows test PE `2d9578a7efc9a9b6da0cae6a23444bd0df659f466c7c3f628001a199e4f6036c`; CLI `f76e576e5561e9e40b2295bd129d4c11babd31439c3df4dc329aa5a2b176ebf4`.73 Windows originals cross-replayed on3dv0; archive `f2b708f145c7b029711f5a7ba8bb66a96c02e4c8a0c484f14ad2fcf2802c87e3`, acceptance `e7bd46eb25d1df07138d87035d691f96996456b33c03d7c19f6ab7b89f6c966f`. Linux test ELF `88f71be18040c8d1ad0848832107fe4f3448a6f31786b7c4784faf36bab72acf`;31 originals cross-replayed on controller; archive `abd515c8f3393fc580e91e0f12d8750fecf49f9d8d7df1e4dd103314814c6e39`, acceptance `9e14cd31cddbba56883065796b42dd5da7342d799e6d88fac99f6dc620cd904a`. All104 originals matched. The final joint ledger `acceptance.json` SHA is `c93d865887911baff02cc09f98cbabbc2b0cddcc8d75142625b0406f50f091f8`; final summary manifest `3494a2460a7b6f51fb9a45dd8cf2b3e4847d5a06bd41874f8239f743c268999a`. All owned native fixture/CLI processes had exited at closeout. Five forged content-report fields (size/hash/receipt/reclaimed-space/scope) were rejected.

See [operator procedure](../operator-storage-recovery.md). #148 remains in progress for received-state disposal and Linux existing-object handling. No spent-history reset or remote cleanup assertion is added; #80 remains separate. No commit, push, tag or production replacement accompanies this increment.
