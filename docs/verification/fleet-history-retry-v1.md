# Explicit bounded history retry

This is a native caller-owned API in `src/history_retry.rs` and `transport::run_history_v2_with_retry`. The CLI, GUI and MCP paths do not invoke it automatically.

The caller supplies two or three fresh request IDs, a total budget no greater than 90 seconds, and an approval factory. The factory creates a new Runtime-bound `HistoryQueryScope`, a new local `HistoryQueryApproval` and a new v2 backend for each attempt. A source also supplies its fenced `SourceTaskJournal`; a target supplies its own target approval.

The relay does not issue approvals. The runner never infers target approval from source data. Each attempt checks the role, full job digest, local and peer identity keys, and approved endpoint. The old backend drains before the next Runtime is used. A request ID cannot repeat.

Only an EOF, connection reset, aborted connection or broken pipe after the welcome may select the next explicit attempt. TLS, protocol, authentication, approval, query deadline, result verification, database and report errors terminate the run. A timeout does not start a successor. The runner does not recreate an old owner, replay an old report or claim the original DATA ACK.

## Verification

The retry plan has negative tests for one attempt, four attempts, duplicate IDs, nil IDs, zero budget and budgets above 90 seconds. Transport classification tests accept EOF and reset, and reject timeout and protocol errors. Existing history query tests pass: 89 directed cases, strict Clippy and all-feature compilation.

This implementation is a native candidate API only. A stock CLI retry and public two-host TLS round remain separate acceptance tasks.
