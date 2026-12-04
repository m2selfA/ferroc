# Fleet directory catalog confirmation (#82)

## Integrated native capability

`DirectoryCatalog::confirm_source` and `confirm_target` consume the reconstructed catalog. A trusted local caller must explicitly confirm the catalog ID, fleet, and clock uncertainty and supply its own device, overwrite, file-count and byte approval. Each role rescans its own root using the reviewed limits and rules; a stale manifest or changed root is rejected by the existing Runtime policy and object checks. Review remains descriptive; confirmation does not approve the other endpoint or the relay.

The confirmed source advances its existing task table by one catalog member. The confirmed target can arm only the next fixed member. Neither selection call takes a replacement job, grant, clock sample, or timeout. Each role captures its own clock anchor once, checks the fixed window before and after local observation and checks each selection against the original projection and previous selection. The same anchor is reused for the per-file lease; there is no periodic clock polling or new lease after expiry. Clock failure blocks further selection. Existing per-file local trust, setup dual signatures, route tickets, root/pre-image checks and settlement are unchanged. The target caller still has to observe predecessor drain before arming the next file.

## Evidence

Exact 262 Rust/Cargo inputs in 3dv0, manifest SHA-256 `7cd51f1eb26b4fa43b65d6f684a43280ae5cbb724c04be15a975cee6010bf188`. Six-file patch `48211c8d40c55f8030c492a0a3fdbb9435bf0939c4ad4e5e2774a212e7139a95`; forward and reverse checks, full input readback, formatting and diff check pass. Managed recovery `backup-b74cd8e9-18c1-4005-b3dc-fccea890b46f` contains the verified prior 261-input archive (SHA-256 `46e410c1efef9979309ca0a8f06d8a87548fa60b4b084212806b361d6e33cf06`).

Each platform: 15 endpoint, 29 lease and 5 catalog tests passed, zero failed; one existing CLI test was not executed in this round. Linux fmt, strict Clippy, default build, fleet-only build and explicit MSVC cross-check exited zero. Windows native runs were bound to the original process HANDLE before resume. On both platforms the 2/9/17/65-file same-process test groups use separately confirmed copies of the fixed catalog, an actual relay/session/DATA path, equal receipts, target SQL assertions, content checks and zero live debt. Negative controls exercise wrong catalog/fleet/device/clock/budget, future/expired confirmation windows, stale target, inter-member rollback, exact expiry, and divergent clocks. This is not a new independent production database export, full regression, stock CLI apply, two-host apply, or release qualification. The initial nested Git patch was skipped without writing changes and the first test patch failed a context check; both preceded this frozen input.

Receipts: `artifacts/3dv0-main-development/directory-local-confirm82-v1/integration-262.json`, `linux-v1/`, `windows-build-v1/`, `summary.json`, `recovery.json`. Windows original execution records are under the controller's `ferroc-directory-local-confirm82-20261129/native-v1/`.

## Next acceptance boundary

Keep #82 open. The stock session must hold one explicit local confirmation bound to its own connection generation. A target offer may select only the exact pending member of that already-approved catalog. It cannot supply paths, clocks or permission. Arming and handing off the first matching offer must be ordered; waiting for a command on the very same session loop would deadlock. Gate the successor on the actual target worker/host drain, and use the existing relay approval and Pair-drain history. The source still needs an operator-visible start/status/cancel path and independent stock process acceptance. No production service or release was changed.
