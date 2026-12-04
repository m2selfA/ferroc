# Native cooperative peer stop — #80 verified increment

**Integrated, uncommitted and unreleased.** Explicit native source/target stop APIs are verified; existing CLI/MCP `transfer_cancel` remains local. Task integration, independent stock processes/two hosts and target-approved cleanup are not completed by this increment.

## Contract and implementation

`run_source_with_stop` and `run_target_with_stop` reuse authenticated Cancel/Status under the current LeasedRecords. No new wire fields, schema, grants, services or cleanup authority. Default pumps retain their behavior, and the default target still rejects Cancel.

Source consumes its window/File/encoder into non-cloneable AwaitingStop, closing source File/parent and releasing pending ciphertext before handing Cancel to transport. No DATA/FINISH/renew entry remains. An already admitted DATA send is polled to completion or original failure without restarting the future. Stop waiting uses min(original link deadline,now+5s); no retries or deadline extensions. FINISH, once selected, continues on the original receipt path.

Target consumes a healthy unsealed receiver after authenticating a fresh Cancel. Real gate/no-wait DB checks bind current File/parent/row, then atomically record received coverage and CancelRequested. Stage, full byte/slot debt and checkpoint remain. Post-commit object/row checks precede sealing Status(CancelRequested,Retained,received,committed0,noReceipt,noError). The File closes before Operation drain, and the whole receiver is dropped before cached frame bytes are exposed. Failure returns no stop frame, even if SQL cancellation already committed.

Source accepts the exact retained-stop shape once, in its stop owner. Received count cannot regress below previously authenticated ACK coverage or exceed the source logical encoded prefix; late ACKs raise the lower bound. READY/ACK do not count as stop proof. Authentication damage does not poison a healthy session, but authenticated semantic faults do. The resulting observation is **a peer statement**, not remote attestation or a causal proof: an authorized malicious peer can assert false state. Cleanup stays Retained and original DATA ACK delivery is not upgraded.

Lost status leaves source unknown/error while target may have stopped. Target local write success does not prove source consumption. Cancellation after settlement preserves the target file/receipt/zero debt: a delivered final ACK can still complete source, while a lost final ACK leaves source uncertain.

## Verification

| Evidence | Result |
| --- | --- |
| Linux directed |120 unique passed:11 stop,7 WS,76 source,8 flow,18 journal |
| Linux full native Rust1.100 |17 targets **1236/0/33**; library **1172/0/32**; independent default **1/0**; docs **7+101** |
| Windows native runtime |**125 unique passed**:11 stop,7 WS,81 source,8 flow,18 journal; Linux Rust1.100 xwin-built PE |
| Independent originals |Linux506 + Windows34 = **540**;20 actualELFs,64 raw exit receipts,273 verifier inputs including238 Rust/Cargo |
| Counterfactual audits |5 Linux parent-log and5 Windows outcome forgeries rejected |

Strict Clippy, default all-target compilation and explicit MSVC checks passed. Windows is directed native execution, not native compiler/full Windows/release qualification. Child summaries and ignores are not added to passing counts. Platform-specific source tests explain120 versus125 directed cases.

Component tests cover zero/partial counts and slot debt, checkpoint preservation, File/Operation closure, SQL writer/ABORT, wrong ciphertext/kind/session, false cleanup and overstated/regressed coverage, source expiry and target clock discontinuity. Existing post-expiry control observation remains allowed without granting DATA writes.

Seven real TCP/WS members exercise8 scenarios: preDATA stop at0/131073B; partial65536B stage with131073B full debt; lost stop status; default target opt-out; normal completion; cancellation after target settlement with final ACK delivered; and the same with final ACK lost. They assert original source bytes, target stage/file, SQL row/debt/receipt, both outcomes and host drain. These are one-process/two-Runtime public-test-key fixtures with real sockets and locally approved synthetic clock, not operational registration or independent-process/two-host evidence. Target trees were transient fixtures; SQL/file invariants were asserted during execution, not exported as independently auditable target-state archives.

## Source and artifact identity

Root: `artifacts/3dv0-main-development/peer-stop80-v1/`. Final238 Rust/Cargo manifest `db2f7dc8071333a2b6bcfd24ce1110c4948d86de8658d0b717619912e7206b43`; source archive `e220ab1ec4ec92b82627e45bdaa1014f428e2cafc7a28c86668c65666bccb428`. Integrated bytes match exactly and targeted patches reverse to the previous dirty234-input baseline (base HEAD56d96582); fmt/diff pass.

Protected control/protocol/auth/lease, task table, MCP, transport driver, resume/disposal/publication source bytes remain unchanged. Journal only adds a narrow receiver-stop transition. Default source pump bytes remain unchanged; target stop handling is explicitly gated. The current changes therefore do not implement user-facing cooperative cancellation yet.

Windows testPE `da0742f5f90f72959d9fa0fceb09f3f00e6f881f8bd8f79ea73228a058716593`; CLI `841053f486a3e7ebd6ac0cfdd9dfabcfc54cbc43c59e9fe4a7a1cf6c42e16da0` (not a stock#80CLI acceptance).34 originals archive `6637f46c7aceee629dd67c6af279b9195f18c39dc65b9fcb6aa76ecf76a046ef`, acceptance `53eaba4c601877940ae3d3c3cbd0bf65b86db56f892d0bf4a87e68fd82c5c370`. Linux506-original archive `e6614124d74741de6ed08e4c807fd62831782533cf21f8d1dce530cb01cfc32f`; manifest `30ef77e4aa6ff379111aad2f9ea06c26b42fed2890f2976d2ba8627935558a1d`. Cargo paths/file hashes bind execution; independent OS-loaded-module capture is not claimed. Final joint ledger `acceptance-v6.json` SHA-256 is `4a793e344181c8191887b712ce553f18a393225799f23c4f8b54de3009f59a67`; summary manifest `20da85107dd1b75b2cdb95eccd6accf092a66f9c54ef3f832c8ae5e778e77a33`. Both platforms had zero owned test processes at closeout.

## Preserved failures and audit corrections

- E0502 in the new source-window match guard and E0433 in a nested test module path were compile-only failures; no tests executed in those rejected rounds.
- A post-gate launcher exited98 before any impact build because its PID lookup did not normalize candidate/../run-linux-v6.sh. After original complete0, a separate post-v6b runner continued. Product tests were not restarted.
- Auditor parameter precheck found stale234/269 error-label text; actual comparisons already used238/273. Versioned correction did not change thresholds.
- The first full audit used target00 to generate counterexamples, but that target was legitimately empty in this Cargo order. StopIteration occurred after original checks; v2 selects an actually nonempty target while still checking every empty and nonempty target. Original audit exit1 retained. Controller replay received the same correction before execution. The original full tests remained1236/0/33, not rerun.
- Fabric's long observation reached900000ms; its dependent integration guard stopped before writing canonical source. Remote full execution was unaffected. Actual exit/log/seal readback resumed the work, and a new versioned guard references the corrected audit receipt. Original observation failure remains.
- Nonunique edits and malformed tool payloads were rejected before their intended writes. No original assertion or timing limit was relaxed.

## Next #80 batch

The actual MCP worker owns the source pump, but outer TransferTasks currently drops it on user cancellation. Connecting only a token would not implement cooperative stop. Add explicit local opt-in and typed stopped/completed outcomes while separating user soft cancel from hard Runtime/session shutdown and preserving original task budget/drain. Runtime peer-stop observations must not become historical completion receipts or deserialized live capabilities. Remote Cancel never grants target-local permanent disposal permission. Independent process/two-host validation and supported-platform cleanup confirmation remain open.

No commit, push, tag, production change or new release qualification is included. Preview.8 remains unchanged.
