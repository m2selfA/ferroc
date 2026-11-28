# Tag preview.2 failure and preview.3 candidate fixes

`v0.1.0-preview.1` (3145c665) failed its Windows Check/test step; Linux including actual Docker glibc2.17 passed and publish was skipped. Missing uploaded child logs prevented assigning its failure to a particular member. `v0.1.0-preview.2` (b3544439) added bounded failure output and always-uploaded verification originals only; it retained all product tests, deadlines and stack defaults.

Preview.2 run46148430681 again passed Linux, while Windows exited3221225725 (`0xC00000FD`) in `fleet::relay_channel::tests::sync_exec_tests::run_plan_drives_two_files_in_order_to_complete`. It was not an outer timeout: raw test duration820.89s was below2700s. Before the abort, parent libtest recorded three separate failures: two creator copied/replaced-DB cases and the attached legacy inventory crash case. Stack abort prevented final captured panic summaries; those absent details are not reconstructed from speculation.731 original CI evidence entries are retained in the preview2-debug evidence root. Neither failed tag is moved or rewritten.

## Same-version reproduction

The exact b354 source was built on cap00 with native Rust1.98.0 MSVC **debug**, the CI version/profile, with no RUST_MIN_STACK override. Baseline PE SHA `b582991f1d35601c9efa684ff64d5b658c7d3fd6f1acba420bdecab026cd811c`.

- Original sequential two-file executor case independently reproduced0xC00000FD under the default stack.
- The other three cases passed as the ordinary user; the identical baseline image under operator-approved UAC reproduced3/3 failure exits101. Both SQLite-generated DB paths rejected `wrong identity file owner or invalid ACL`; inventory rejected `r.complete()`. Elevated default object ownership differs from the explicitly current-user private-owner contract. This is a fixture setup mismatch, not permission to weaken owner/DACL admission.

## Three-file correction

`sync_exec::execute_file` separately heap-pins the existing source and target pump futures before joining them. This reduces nested inline state on the default debug thread stack. Both pumps still run concurrently; cancellation drops the same owners; receipt equality, debts, lease/policy checks and deadlines are unchanged. The original exact test and whole six-case sync execution group pass after the change. This is a real executor stack-depth fix; the prior optimized-only local matrix did not expose the debug failure.

Two fixture-only changes preserve the tested semantics: Windows VACUUM INTO destinations are pre-created as empty files using `new_private`, then SQLite still performs the real copy. SQLite officially accepts an existing empty destination. The legacy inventory crash helper creates a real private named stage, writes/syncs/reads back SHA, attaches the same legacy reference, then exits without normal cleanup. Parent checks for unchanged owner/revision/state, preserved bytes/full debt and no receive permission remain unchanged. Product `identity_windows` and all permission checks are untouched. Unix VACUUM permission handling remains unchanged.

## Verification and remaining gate

Corrected PE SHA `559e94e0b8ab248952084187460dd085bd924db4566e202c67181ee78fba4385`, same Rust1.98 debug/default stack:52 unique normal-user passes (sync6, creator15, inventory24, sync-state7),1 inventory helper ignored; the exact original stack case is a repeated execution, not added to the unique total. Elevated original-failure controls4/0 (three owner cases plus sequential transfer) pass on that candidate. Linux affected creator15/0 and inventory19/0/1 pass, plus fmt/strict clippy on both platforms. No assertion, timeout, stack setting, product owner gate or publication rule was relaxed.

Source diff audit permits exactly `sync_exec.rs`, `creator_tests.rs`, `inventory_tests.rs`.122 closed fix originals include red/green native images, actual exits, logs and source changes; they were rehashed on3dv0. A CRLF-formatted patch was rejected by git apply and retained; the LF patch and precise edits matched the tested bytes. Cross audit initially rewrote its acceptance copy's line endings; that generated copy is kept separately and original bytes were restored from immutable archive, then all122 hashes checked again.

Evidence: `artifacts/3dv0-main-development/preview2-debug-v1/`; original fix archive SHA `bb7392d7a211adce4bbeaa08a026df7e9a6248712554a8862f5abbf4404e86dd`, acceptance SHA `da5c73f2b5282c7f2efedbe727d976975b11e37965327440e3131bbc53989015`. This is directed red/green verification, **not** a new complete tag-CI pass or release. Preview.3 must earn its own actual Windows/Linux full gates and asset verification. Preview.1/.2 and earlier local freeze remain historical evidence for their exact inputs.

Reference: [SQLite VACUUM INTO destination contract](https://sqlite.org/lang_vacuum.html).
