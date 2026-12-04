# Two-host fixed-manifest directory apply: 768 settlements (#90)

The unchanged 281-input stock CLI (`a95930aa4e2590840c3741f3e3865c0179eda2aa4bb05effca79d88dba1425cb`) transferred a fixed synthetic manifest from the native Linux source on 3dv0 to the WSL2 target on delta via isolated SSH-forwarded loopback. Each of the 19 nonempty catalogs had its own endpoint confirmations and local relay approval. Each wave re-observed both trees and reviewed the original 17 database bindings in 9+8 groups. The capacity index was advisory, not an execution credential.

| Phase | New files | SQLite rows | Nonempty catalogs |
| --- | ---: | ---: | ---: |
| Sealed starting baseline | 0 | 1,355 | 0 |
| A | 368 | 1,723 | 9 |
| B | 240 | 1,963 | 5 |
| C | 160 | 2,123 | 5 |
| Rescan | 0 | 2,123 | 0 |

All 768 receipt pairs matched the original SQLite rows, independently recomputed job digests, source and published target bytes, and the manifest SHA-256 values. The manifest covered 32,296,512 logical bytes; the largest file was 131,073 bytes. This was an add-only run, with 81 new directories. All 1,355 original rows and each wave's completed rows were retained column for column. Five empty databases advanced through 48, 96 and 128 rows on their original bound objects; four other databases advanced from 96 to 128, and eight nonselected partitions remained unchanged.

All 17 partitions selected zero files on the rescan. Nine zero-file stock catalogs exited successfully without starting DATA. Main database bytes, bound object identities and target trees matched before and after the zero round. The final snapshots held 2,123 completed rows with no live stage. Four already-full databases plus the nine filled in this round leave 53 unoccupied job slots across the 17 databases; this arithmetic is not a new live reservation.

The original controller and launcher both exited 0. The file-backed supervisor recorded 358 ordered phase records and no display errors. The audit matched 57 process-image records to natural exits for the nonempty runs and matched cleanup to the original production agent generations. Both temporary forwarding endpoints were released. The 512-job predecessor remains separately rejected for its original orchestration failure. Two rejected 768 fixture versions stopped at AST preflight; neither started DATA.

The controller observed 2,515.991 s from start through work completion, against a 2,700 s checkpoint. The direct child exited after 2,551.217 s including cleanup and archive export. The sum of the 19 catalog execution windows was 1,650.360 s, including startup, controller observations and drain; it is not pure transfer time or a throughput benchmark. Per-process `wait4` maxima were 36,916 KiB (source), 38,752 KiB (target) and 161,108 KiB (relay), not upper bounds. The 30-second task timeout and 120-second route TTL were unchanged.

All 3,066 sealed originals were re-read on 3dv0. The audit report replay matched the controller's result. Acceptance: `artifacts/3dv0-main-development/directory-capacity-76890-v1/acceptance-v1.json`.

No product source or production services changed. This is synthetic two-host SSH transfer evidence, not public TLS, Windows endpoint, release, 100,000-file network or real-data qualification. Larger runs need fresh, disjoint registered partitions and a validated group schedule; do not create capacity by resetting existing histories.
