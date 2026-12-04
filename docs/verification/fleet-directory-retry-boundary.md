# Directory batch retry boundary (#90)

## Scope

The active #90 acceptance scope no longer uses 100,000 files as a completion threshold. The current increment defines the decision boundary a caller must observe before attempting a new batch:

- a failure before target preparation or DATA admission is classified `FreshApproval`;
- a failure after preparation, binding, DATA, receipt handling, or task admission is classified `ReconcileBeforeResend`;
- the ledger remains terminal in both cases; no grant, route, task, stage, receipt, or retry is created by the classification;
- a caller must construct fresh approvals for a new attempt and must use supported local history/inventory when reconciliation is required.

The classification does not infer that a target is absent, that a peer did not settle, or that an old DATA ACK was delivered. A target-settled/source-unresolved result remains a history-query case. A retained anonymous stage remains an operator debt and cannot be cleared by changing the batch or database.

## Implementation

`src/fleet/sync_run.rs` adds `RetryDisposition` and `RunLedger::fail_with`. The existing `fail` method keeps the conservative `ReconcileBeforeResend` default. `retry_disposition()` exposes the caller-owned next-step classification while the ledger remains blocked and cannot be reopened.

`directory_apply.rs` marks preflight rejection as `FreshApproval`. Preparation, directory binding, transfer, and receipt failures require `ReconcileBeforeResend`.

`directory_source_run.rs` uses the same boundary. Cancellation or failure before local activation can be retried only through a fresh approval path; once `admit_next` begins, or a task is registered, the result requires reconciliation. The source coordinator still stops its ledger and does not automatically resubmit.

`select_retry_batch` is a pure caller-side selector. It accepts a complete ordered state observation for the original plan. `RetryableUnadmitted` entries become descriptive candidates carrying path, size, source SHA, and the original job digest; `Settled` entries are omitted; `Unknown` and `ReconcileRequired` reject the whole selection. The selector does not create replacement JobSpecs or preserve the old transfer/file/idempotency identities.

## Fault-injection verification

A fresh-approval fault injection now exercises the stock directory apply boundary. The old run observes target drift before preparation, records `FreshApproval`, retains zero settled files, and remains terminal. A fresh scan and fresh endpoint approvals then behave according to the new observation: add-only approval rejects the now-existing destination before an endpoint is created, while replacement approval builds a new plan from the new target pre-image. The old endpoint is never reopened or reused.

The focused fresh-approval test passed **1 / 0** after a first expectation failure was corrected. The first failure is retained in `directory-retry-boundary-v1-v12`; it exposed that an add-only fresh review becomes a blocked plan and must be refused by local approval. Corrected v14 passed with strict Clippy.

The existing independent history controls cover the second decision boundary. `independent_history_target_settles_but_source_loses_final_result` passed **1 / 0**: target-local history may exist while the source has no completion observation, and source/target/file state is preserved. `independent_history_v2_requery_after_disconnect_uses_new_approvals_and_scopes` passed **1 / 0**, and `native_history_retry_reprovisions_both_roles_after_transport_loss` passed **1 / 0**. These use new approvals/scopes/request IDs and preserve `remoteAckDelivery=Unknown`; they do not treat a target receipt as source ACK delivery.

Persistent debt blocking is covered by `fleet::directory_capacity::tests::debt_and_wrong_scope_do_not_produce_a_capacity_plan` and `fleet::allocation::tests::crashes_at_all_three_boundaries_retain_debt_and_never_resume_old_owner`; both passed **1 / 0**. A new capacity plan is rejected while unresolved inventory/debt exists, and crash-boundary records retain debt without reviving the old owner.

Receipts for this increment are under `artifacts/3dv0-main-development/directory-retry-boundary-v1-v11/` through `v1-v17-debt/`. The earlier rustfmt and expectation failures remain separate records.

- `fleet::sync_run::tests`: **16 passed / 0 failed**; this includes the three `select_retry_batch` tests;
- current-tree `cargo check --locked --offline --no-default-features`: exit `0`;
- current-tree `cargo check --locked --offline --features fleet-core`: exit `0`;
- `fleet::directory_apply::tests`: **7 passed / 0 failed**;
- `fleet::directory_apply::endpoint::tests`: **17 passed / 0 failed / 6 ignored**; ignored members require a stock CLI binary;
- `fleet::relay_channel::tests::directory_apply_network_tests`: **4 passed / 0 failed**;
- strict `cargo clippy --locked --offline --all-features --all-targets -- -D warnings`: exit `0`;
- `cargo fmt --all -- --check`: exit `0`;
- `git diff --check`: exit `0`.

The new `sync_run` tests cover both dispositions and prove that neither disposition reopens the ledger. Existing endpoint tests cover cancellation before activation, dropped activation, terminal task failure, owner release, stale round refusal, and no successor admission.

Receipts are under:

`artifacts/3dv0-main-development/directory-retry-boundary-v1/`

and the corrected source-run round is under:

`artifacts/3dv0-main-development/directory-retry-boundary-v1-v4/`

The directory endpoint `0 tests` selector in `v1-v4` is retained as an invalid evidence record. The real module path was enumerated with `--list` and rerun as `fleet::directory_apply::endpoint::tests` in `v1-v5`.

## Boundaries

This increment does not implement automatic retry, persistent directory-run state, remote ACK reconciliation, target cleanup, anonymous-stage recovery, database replacement, or a new service. It does not reopen the old 10k/100k queues and does not alter the original #90 failure or debt records. The original 16,346 settled result, the 38 residual items in `count100k-126`, and the 511-byte/one-slot anonymous debt remain unchanged.
