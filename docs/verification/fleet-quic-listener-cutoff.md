# QUIC DATA listener cutoff diagnostics (#84/#85)

The listener still uses the original absolute probe cutoff in a single `timeout_at`. If that timer expires, the error chain retains `QUIC DATA accept deadline` and adds one local observation:

- `no incoming observed before cutoff`: Quinn's `Endpoint::accept()` did not yield an `Incoming` to this listener before the deadline. This is not evidence that no UDP datagram reached the host or NIC.
- `incoming observed but direct admission incomplete at cutoff`: Quinn yielded an `Incoming`, but admission did not complete. The label does not claim that TLS or grant confirmation succeeded.

Both labels classify as `ProtocolRejected` and `Stop`, even under `Auto` with time remaining in the original total budget. Existing authentication errors and the dialer's narrowly scoped connectivity classifier retain their behavior. No role is granted a relay ticket, a second attempt, permission to write a stage, or a new deadline. This is not bilateral carrier coordination.

## Verification

The two new ignored-by-default OpenSSL loopback cases were explicitly executed on the earlier implementation (0 passed / 2 failed, exit 101, both missing the phase evidence) and after the change. One leaves the listener idle; the other uses real mTLS and verifies receipt of the target's grant marker before deliberately withholding `CONFIRMED`. Both prove no DATA carrier, unchanged total deadline and `Stop`. The isolated candidate passed 52 distinct Linux directed cases: 4 frame, 10 QUIC DATA and 38 route tests. Strict `fleet-quic` Clippy, default and `fleet-core` test build checks, formatting and explicit Windows MSVC cross-check passed. The two new cases passed again on the integrated Linux tree. No Windows-native or new cross-host execution is claimed for this increment.

## Ingress observation boundary

Separately, cap00's non-elevated session returned Access is denied from PktMon status (exit 5) and could not read the Security log. The active firewall profiles reported blocked-packet logging disabled. On 3dv0 the route to cap00 was directly via `enp2s0` and the current shell lacked packet-capture privileges. No firewall, audit policy, or capture permissions were changed. The earlier same-tuple UDP contrast and `reverse-v2` failure remain as originally observed; the new labels cannot retroactively locate the drop. Authorized ingress capture or an approved reachable topology remains necessary for #84. #85 still needs a shared decision that prevents either side entering DATA if the other has retired direct and is requesting relay.

## Provenance and rollback

Evidence is in `artifacts/3dv0-main-development/quic-listener-cutoff-v1/` (`red-v1/`, `green-v1/`, `integrated/`). Baseline manifest SHA-256 `d63e1ceccd928eb92b3c502d04a101ed5e3e0695f7633e23a9be5c0be313c39c`; exact three-file patch SHA-256 `c7a6dd5012d60b9cc6cc755a10989e196a5ab9f6a8138d37f605214f06c55ee3`. The integrated files matched the candidate byte-for-byte, and reverse dry-run passed. Original archive SHA-256 `5eb777c951216f969a19ee3b5e2b633fcc76345866e30f236e136dcae51aa3d0`, re-read from managed backup `backup-793e0a34-9814-4e6d-9c83-5dfa305002df`.
