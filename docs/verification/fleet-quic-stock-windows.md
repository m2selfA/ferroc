# Native Windows stock QUIC and session stack fix (#84)

## Startup defect and fix

On cap00 (NTFS), the original same-source `fleet-quic` MSVC debug CLI (`362132cb71c400c8ad0393da0aa361f0b3e7ef528dd74d6b0a885ced03823a71`) overflowed its main-thread stack before the target agent reached setup welcome. The source agent was not started. The outer harness exited 101; the target child's numeric exit was not retained in this round. `native-v1` retains the original child's HANDLE-derived image identity and stderr separately from the outer failure. The PID was absent at the later process check.

The only product change is `src/transport.rs`: the existing session entry returns a boxed future, so the full session state is not embedded in its callers' futures. The session body, cancellation, trust checks, wire messages and deadlines are unchanged. The old PE and matching PDB identify a 323,912-byte unwind allocation for the session's main loop and 189,416 bytes for the outer `main` future frame. The revised image retains the same session-loop allocation but the matching outer frame is 53,000 bytes. This is static unwind evidence, not a stack trace of the last overflowing instruction. Both PEs retain 1,048,576 bytes of stack reserve and 4,096 bytes of initial commit.

## Native acceptance

The same native harness PE (`ed53bb879fceb273ef5cba0cf6628c787ace1f22525dd13558a03c6dc9acb328`) ran the corrected stock CLI (`b615d335a5c21868fa8ea64025f0263a73b6c080ed930b5d302dd14eed9db212`). The stock CLI builds used the same frozen source except for the one product file. The test harness has separate fixture-only source changes, including CurrentUser DPAPI and original process HANDLE observations. Both agents are independent Windows CLI processes; the control relay in the harness and UDP DATA path are loopback.

| Case | Source/target exit | Target outcome |
| --- | --- | --- |
| 131,073 bytes, correct leaf pin | 0 / 0 | Schema 9 Completed, source/target/SQL receipts equal, no live stage or debt |
| Wrong server leaf pin | 1 / 1 | Both agents reach leased setup; TLS refuses, zero-byte target DB, no file or completion event |

The published file's NTFS volume and FileIndex (`win-52c99ad5-000200000039588f`, one link, private DACL) match the historical stage allocation in SQLite. Receipt `75d859a8-aa94-4975-af9b-85d4e55a6604`, SHA-256 `dd84db969f4ff2abb79c8c2fbc06e8d8e02c46d6481c958e057f7ad7a24c58a7`. Four distinct original child HANDLE observations record image paths and creation FILETIMEs. The loopback STUN responder saw four expected requests and no relay DATA pair was created. Child PIDs were absent afterwards; both UDP endpoints could be rebound. Windows cross-host, GUI, general NAT/proxy and #85 fallback are separate and are not qualified here.

## Regression and provenance

Linux same-source directed verification: 2 native relay, 6 transport, 60 setup/history/relay (4 ignored), 10 native QUIC and 2 stock directory cases, all zero failures. The original empty directory filter and the subsequent ignored-only invocation are retained and excluded from the count. Strict Clippy with `fleet-core` and `fleet-quic`, default test compilation and rustfmt passed. On the integrated tree, default compilation, six transport tests and one real WebSocket candidate exchange passed again. The no-match listing was not a test run and is excluded. This is not a full-suite or release qualification. The earlier Linux two-host evidence is for the preceding frozen image, not a new cross-host run of this change.

Evidence root: `artifacts/3dv0-main-development/quic-stock-cli-v1/`. `windows-native-originals-v1/` retains both cap00 runs. `windows-native-audit-v1/result.json` independently verifies canonical JobSpec/request digests, receipts, immutable SQLite, file bytes and NTFS ID, and rejects eight counterexamples. All 42 members of `windows-native-seal-v1/manifest.sha256` were re-read on cap00 (manifest SHA-256 `1331b905ba0baf4b3f13b82bb7692293044492fdd84d580fcbdb6c1e407d4a47`). `windows-stack-v1/` and `windows-stack-v2/` retain the unwind/PDB mappings. Linux raw runs are under `windows-fix-linux-gates-v1/` and `windows-fix-directory-v3/`.

Integrated patch SHA-256 `f06c6f6c0e08368a2cf9f0234f965690db00987cad0cba091eb02ac46eebefa4`; source bytes match the isolated candidate, and reverse dry-run passed. Backup `backup-3e16ebff-2a83-486a-b232-302f7f9d643e` was read back with archive SHA-256 `d6cad1e61e141cf1a2fa401232a95d455f8375716ccf66f5b05274f91d6449b9`. No deployment, release or change to #90 evidence.
