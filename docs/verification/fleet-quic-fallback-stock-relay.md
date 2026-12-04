# Stock relay fallback approval (#85)

The isolated V3 candidate extends the existing `ferroc relay --fleet-setup --fleet-data-config FILE` entry point. A version-1 approval can explicitly set `fallbackUntilMs` (absolute Unix milliseconds) for a fresh `DirectPreferred` grant. The field is not accepted in a build without `fleet-quic`; omitting it keeps the existing approval mode. A recovery digest or a non-`DirectPreferred` route cannot be combined with this field.

At load time the local wall-clock observation must be inside the grant's live window and the approved cutoff must be positive, at most 300 seconds away, and within both grant and job deadlines. The loader reads a monotonic sample first and converts the cutoff using the full wall-clock `Duration`; there is no millisecond rounding. No input from a socket re-anchors the cutoff. The already verified ticket gate still intersects the local bound with the live broker deadline and requires the same two current connection generations with a matching decision. An ordinary presentation cannot consume a fallback-only approval. Reload, anchor refresh, persistent replay state, and new listeners are not provided.

## Verification

- 22 unique `fleet-quic` route-control tests passed. The 3 focused cases were also executed separately and were not counted again. They cover explicit/legacy mode, expiry, grant/time/mode mismatches, recovery exclusion and half-millisecond issuance and cutoff boundaries.
- 1 no-QUIC `fleet-core` rejection control and 1 independent stock CLI test passed. The latter observed expired config exit code 1 before database creation/listening, and valid config startup on an isolated loopback port, HTTP 200 on `/health`, observed executable path and natural SIGINT exit 0. V3 recorded 14,059 ms to listener readiness; there were no DATA or pairing operations in this subprocess test.
- Format, strict `fleet-quic` Clippy, default build, and explicit Windows MSVC cross-compilation passed. No Windows runtime or full regression was run.
- V1 failed the fixture's 10-second readiness wait. The same V1 debug image, without a fallback config, reached readiness after 14,349 ms and exited 0 after health/SIGINT. The existing relay hashes its password before binding. V2 passed with a distinct and diagnostic 30-second readiness observation; its output is preserved, not inherited by V3. V3 avoids V2's ceil-to-millisecond handling, which could accept a grant less than 1 ms before issuance.

## Evidence

`artifacts/3dv0-main-development/quic-fallback-stock-v1/` contains `candidate-v3`, `members-v3.txt`, `startup-control-v1/`, and separate raw runs. V3 binary SHA-256 `3a8a1db5ee9e7c14a3d43114cb40dad3eed356647ceb04035dce21b7c8bc020a`; 74-item evidence manifest SHA-256 `cd580bbba5703bc41831036bafea6a4ae89385ca6a4e4b9f3a7cc834dfdb237c`. The CLI image is separately pinned in the run directory and not included in the evidence readback archive.

This increment is not merged. Stock agents do not yet dispatch the new retirement/acceptance messages. The remaining work is the one-shot endpoint branch using the same observed socket and lease, followed by independent-process direct, fallback, and rejection transfers. Active services and the previously frozen evidence are unchanged.
