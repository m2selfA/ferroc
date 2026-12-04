# Source recovery job reuse within one journal (#77)

The previous source journal indexed only `(lineageId, generation)`. Changing the lineage could reuse a recorded old or new job. Even within a lineage, a new generation could reuse an older ancestor if it did not match the immediate predecessor. Four directed failures expose the old behavior, including a source DB reopen and the generation-one read-only preview.

The source now rejects a candidate successor matching either endpoint of any recorded recovery edge. A candidate predecessor cannot match either endpoint in another lineage. A match is the same full JobSpec digest or the same complete `(transferId, fileId)` pair. Sharing one component or an idempotency string alone is not a match. The existing tail check still requires continuity with the exact current head and retains its phase and checkpoint rules.

The same bounded check runs in `--bootstrap`, in source task preflight, and under the native fence in the actual `begin_recovery` write transaction. The existing schema 2/3 row bodies are verified one at a time. The attempt fails closed on a corrupt row or at 4,096 recovery rows; the final slot can be used, and existing generations can still finish. It never evicts history or treats an incomplete scan as a miss.

Scope: one source database and this code's admission path. There is no schema migration or new wire message. Old binaries and other databases do not share this gate. This does not discover other lineages, deduplicate a new Session/grant with no retained shared job identity, authorize either role, or reconnect DATA. Both current recovery proofs and local approvals still apply. No existing release or production deployment was changed.

## Verification

The original Linux ELF ran the four red cases: 0 passed, 4 failed. Same-source Linux and native cap00 Windows each ran 67 passed, 0 failed, 1 existing helper ignored, with matching named members: source journal 25, proposal 9, source-history CLI handler 4, and MCP 29. Two additional cases cover the exact capacity boundary and corrupt or oversized rows. Linux strict fleet-core Clippy, formatting, and default build check passed.

The first Windows wrapper stopped observing MCP at 95 seconds; the underlying test log completed at 98.40 seconds but that round lacked an original numeric exit. Its 41 originals are separate. A fresh full directed round used the same PE with original process handles retained. All four actual exits were zero; 58 originals were independently rehashed on 3dv0, and the MCP group took 75.94 seconds. Product/test deadlines were not changed. This is directed native evidence, not unfiltered regression or live cross-process recovery.

Evidence root: `artifacts/3dv0-main-development/recovery-identity77-v1/`. Exact 306-file Rust/Cargo manifest `73872a4d8334cf0aa6bdd3d6289eb6bd389be58aaf39bd7a8469bea5984c1de7`; two-file patch `40e3227ba7b2a904330da4aae54011b8bbfe4c6f2e121cee931a3a07b96f4437`. Managed preimage `backup-f4f73ae1-a54e-450c-a906-c14fbfa4815c` was read back against archive SHA-256 `eb458303a9ec17e214ef6991e74e9697d3e993ac30df79afbe56b94edbac6e24`.
