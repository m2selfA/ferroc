# Native bounded history retry v2

The caller-owned retry API has a real two-role loopback integration test. Source and target use separate Runtime policies and two explicit request IDs. Each attempt creates a fresh `HistoryQueryScope`, local approval and v2 backend.

The test relay uses a test-only socket EOF branch. It closes both authenticated WebSocket connections after the first v2 result reaches the relay result-delivery boundary. It does not send the normal 4401 credential/revocation Close. Both retry runners classify the EOF as transport loss, drain their first backends, and call their approval factories for the second request.

The second attempt completes with `TargetVerifiedSourceAcceptance`. The source report matches the target's local receipt and keeps `remoteAckDelivery=Unknown`. The source and target scope lists each contain two distinct UUIDs. Target database and file bytes remain unchanged. The old request has no source report.

Verification:

- Integration: 1/0, one real source/target retry pair.
- Retry unit tests: 3/0, including plan bounds and transport error classification.
- Strict Clippy: 0.
- Formatting and diff check: 0.
- Existing history tests remain separately qualified.
- Default all-target and explicit Windows target checks were qualified for the candidate API. CLI, GUI and MCP do not invoke retry automatically.

The test-only EOF injection is not a production relay feature. Public two-host TLS, stock CLI automatic retry and MCP reconciliation remain open.
