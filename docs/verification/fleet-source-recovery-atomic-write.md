# Source recovery generation write verification (#77)

The source recovery journal could report `Started` when SQLite ignored or removed the new generation insert. During a handoff, a predecessor could become `Interrupted` without its successor. A terminal update could also report success after a trigger changed its stored content. The original code returned success in all four fault-injection tests on a private fixture DB.

`begin_recovery` now checks the latest row inside the write transaction, confirms exactly one new row was inserted, and checks the new row and any updated predecessor by lineage, generation, revision, body, and stored SHA-256 before committing. `finish_recovery` likewise reads the original row and confirms the updated terminal row within the same write transaction. A failed check rolls back all writes in that transaction. The native fence and existing per-lineage generation and checkpoint rules remain. No schema, protocol, signature, target-side rule, CLI, or deadline changed.

This detects the tested write outcomes; it does not attest arbitrary storage modification outside the observation. Persistence does not grant recovery authority. The existing caller must still hold the authenticated owner and both recovery proofs. The read-only bootstrap remains separate. Cross-lineage deduplication, a durable approval identity across sessions, and deadline-preserving DATA reconnect remain open.

## Verification

- Original Linux ELF: 0 passed and 4 failed under the same fault assertions. The ELF and original logs are preserved in `red-v1/`.
- Linux and cap00 Windows: 61 passed, 0 failed, 1 existing helper ignored each, with identical named members (19 source journal, 9 proposal, 4 source history, 29 MCP). The four fault tests verify that the rejected transactions retain the old state and do not admit a missing successor.
- The 43 Windows originals, test-image SHA-256, enumeration, and parent member results were rechecked on 3dv0. Linux format, strict fleet-core Clippy all-targets, and no-default check passed. All four fault cases passed again on the integrated development tree. No unfiltered full regression was run.

Evidence: `artifacts/3dv0-main-development/recovery-atomic77-v1/`. The candidate manifest covers 306 Rust/Cargo files, SHA-256 `3b71a76e83cef7de6ed640bcc34681846678109ee12e43752f73b5e25974498f`. The two-file patch is `2f45cdc54631e6ddb91ab9df7eabc4f64f9d701a3f1b3cace26f5a8c336d5df1`; its reverse applies. Managed preimage `backup-bc7fe3a1-6239-4200-a0f4-74a9efeed973` was read back, archive SHA-256 `b753affa01a0d575fa357b08fbf4c1ebfda22c1d54fc3dfd0917817efe6a617e`. No commit, push, or deployment.

A later [same-journal identity guard](fleet-source-recovery-identity.md) covers cross-lineage job reuse within one source DB. Durable approval identity and DATA reconnect remain separate.
