# QUIC pre-DATA failure classification (#85)

Integrated into the uncommitted 3dv0 development tree as a prerequisite for stock route coordination. No session or relay behavior was switched on.

## Contract

- A QUIC protocol error or an unscoped timeout cannot authorize relay handoff. Error text cannot label an error as a probe timeout.
- Only the dial path marks a scoped timeout as `ProbeTimedOut`, and only if local peer-certificate verification had not started. This records local evidence, not absence of UDP responses or permission to open a relay route. `RoutePlan` still requires Auto policy and time remaining on the original job budget.
- Certificate alerts, address or pin mismatch, and exact-grant confirmation mismatch fail closed. The dial and grant-confirmation phases share the same absolute probe cutoff. An authenticated peer missing the grant confirmation remains `ProtocolRejected` even with time left for the relay.
- This does not implement coordinated stock fallback, candidate exchange, deadline restart, or any route change after DATA admission.

## Verification

Two original single-member red tests exited 101: a Quinn `PROTOCOL_VIOLATION` was classified `Unreachable`; a real mTLS peer received the correct grant marker, withheld its reply, and was classified `ProbeTimedOut`. Both now classify `ProtocolRejected` and the Auto decision is `Stop`. Additional assertions deny fallback from a bare timeout and diagnostic text. The silent UDP, wrong pin, grant mismatch, successful transfer and first-chunk interruption controls remain in the native group.

The final `green-v3` logs contain 22 distinct passing Linux cases: route strategy 6, route state machine 8, authenticated frame controls 2, QUIC DATA group 6. Each group has its own raw exit file. Strict Clippy passed for `fleet-core` and `fleet-quic`; default test compilation, format and diff checks passed. `cargo xwin check --locked --features fleet-quic --tests --target x86_64-pc-windows-msvc` passed after the DirectPreferred test selected the existing Windows receiver on Windows. This is a compile check, not native Windows execution. On the integrated tree, both original red cases were rerun separately and passed (one real member per invocation; see `integrated/`). No full suite or two-host ladder was rerun for this increment.

Original rejections remain under `red/` (zero tests, wrong Git root), `red-v2/` (two reproduced behavior defects), `green/` (legacy error-string assertion), and `windows/` (Linux-only helper used unconditionally). No product acceptance is inherited from those runs.

## Provenance and rollback

`artifacts/3dv0-main-development/quic-route-classifier-v1/` holds the source baseline, logs and exact patch. Base HEAD `56d96582c05e86a803db9a103a0ca83d86663125` does not contain the dirty baseline or this increment.

- Baseline manifest SHA-256: `7d82469de47299e1c805ee471fa14aa067de02b88d47e5a7df554bddb49a7fc6`.
- Forward patch SHA-256: `f76ec0eb1ceb4cc08620888a22aceff7bc326314920f2fa7b1b935814e0e77b2`. Five integrated files match the tested candidate byte for byte. Reverse dry-run passes.
- Original five-file archive SHA-256: `9f85c5b027229529f9f0004535a8c183b33922d43c64ace52e2d2a8941a79bbf`. The managed copy `backup-a71ae23f-9ff1-4b4c-8270-d561b2703aea` was read back with the same file SHA-256.
