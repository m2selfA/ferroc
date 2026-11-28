# Native local per-job DATA route-approval admission (#109)

This records the original #109 implementation and directed-verification scope.
The later [#110 Windows full-native run](windows-local-route-full.md) independently
qualifies the same new source bytes with1095/0/40 plus separate default1; it does
not change this API into bilateral grant or file authority. The original #109
seal remains immutable, including its corrected reporting-path ledger22c082.

## Scope

This is one bounded piece of #78: a native local caller may admit a fresh exact
route approval after an explicitly configured relay has mounted its existing
setup/DATA routes. It does not dynamically issue signed jobs, obtain target
consent, install either peer's `LeasedRecords`, open source/target files, start
an MCP task or attest file data. The source and target must still be independently
configured for the same exact expected grant and approved setup. No HTTP/MCP
command, new wire frame, daemon, process, listener or database is added.

## Implementation and boundary

`Relay::router_with_local_route_approvals(ApprovedDataRoutes::empty())`
explicitly composes the original setup and DATA routes on the same Relay,
listener and Store. It returns a weak `LocalRouteApprovals` handle for that
`RouteControl` scope. The handle cannot keep the router alive and is neither a
wire DTO nor serde-serializable. `router_with_approved_routes(file)` remains
source-compatible by delegating to the new explicit router and dropping its
optional local handle. Default/unconfigured routers remain closed.

`approve_fresh(id, source, target, grant, ttl)` is a local operator decision
about route admission for one `ValidatedGrant`. It validates a non-nil unique
round ID, `SingleOwner`, `RelayOnly`, the exact source/target device digests,
and an integral TTL in 1..=300000 ms. Each scope retains up to16 lifetime
approval IDs/job digests/grant digests without eviction. Duplicate or failed
entries do not reopen. Fresh admission carries no resume condition.

The current `/ws` connection path continues to authenticate the current device
tokenHash, device status, protocol and generation before presentation or ticket
delivery. Each currently authenticated role must independently present the
same exact grant digest. One role receives no ticket. Only after both roles
present does the unchanged relay transition mint two distinct, one-use,
device-bound tickets. This routing decision is not a cryptographic peer
signature, a local endpoint's expected grant, a live lease, file authorization
or proof of data receipt.

Admission, presentation and `stop()` share one short state lock. Stop marks the
scope closed, closes its current grant routes and makes both future approvals
and ticket deliveries fail; repeated stop is idempotent. It does not quiesce
sockets, retract already accepted writes, roll back a transfer, clear target
stage/debt or undo a receiver that already settled. Callers needing complete
worker shutdown still use the existing connection/worker drain lifecycle.

## Evidence bound to the changed source

The change contains exactly four Rust files while the source set remains 205
Rust/Cargo files. The current manifest is
`3b609afb2ecae86f5017f708575b8af456460e828e44c1decf93d9f719c9734d`;
these four hashes differ from the completed #108 source ledger
`327b678b2e2fa242dcb662e74daad2929a37e8aabc35aa0a402aba3255846c20`. The
other 201 source files remain byte-identical. **Do not inherit #108's Windows
full-native result for these new bytes.**

- Linux all-features/all-targets serial: **994 passed / 0 failed / 26
  ignored** across 17 actual Cargo test images; the library is932/0/25.
  Every target invocation maps to Cargo metadata; each terminal member and
  ignored set matches post-run `--list`; filtered/measured/failure counts are
  zero. Two empty harnesses contribute no passed cases.
- Separate docs tests:97 passed; no-default runtime feature gate:1 passed.
- `cargo fmt --all -- --check`, `git diff --check`, strict all-features/all-targets
  Clippy, CI Python validator13 cases and four PUBLIC Node/OpenSSL oracle groups
  all exited0. Setup/resume Rust exports each ran their exact enumerated member.
- Explicit `x86_64-pc-windows-msvc` test image build and all-target check exited0.
  WindUI/Windows dependencies appear in the Windows-target check.
- Native cap00 Windows **directed** execution on PE
  `4b637d33b1763a886181f4d840c82c9e3f39563f71a585028cc89992fff363ee`:
  14 route-control tests plus1 real TCP/WS test, all raw exits0. The WS test
  first observes rejection before local approval, adds a local decision after
  both authenticated sockets connect, confirms one presenter cannot get a
  ticket, then confirms both presenters receive distinct usable tickets. It
  adds an unused second ticket pair and verifies stop rejects it. Same-process
  HANDLE primary-image paths, SHA and creation times match the PE; no owned
  candidates remain. This is not a full Windows test freeze.
- A separate Linux replay verified the Windows package manifest, PE bytes,
  pre-enumeration, actual members, original outputs/raw exits and process-image
  evidence from the transferred 44-file controller proof archive. The native
  grant fixture is explicitly PUBLIC and has invalid E2E signatures; these
  tests prove relay routing behavior only, not remote consent, lease install,
  source/target file IO or transfer settlement.
- Static source audit confirms the original two-role/digest/resume/ticket state
  transition after exact-row lookup is unchanged. Setup agent/configuration,
  source MCP selector/pump and authenticated route relay adapter are unchanged.
  A static posterior suite passed1 positive +25 source-contract counterfactuals;
  these are auditor controls, not runtime tests or live faults.

## Retained rejected verification attempts

- First cap00 wrapper completed both groups, then `Measure-Object passed -Sum`
  failed aggregating PowerShell objects. Original image logs are preserved.
  Independent raw verification alone would recover evidence, but a fresh V3
  same-PE run also executed both groups anew; no V1/V3 result composition.
- Windows observer V1/V2, Linux full-run aggregation and target-name auditor
  scripts, the rustdoc count assumption, and static-posterior V1-V8 had
  verifier/helper errors. Their original logs or scripts and precise rejection
  reasons remain in the evidence root. The final Linux audit V10 replayed
  current Linux/Windows raw evidence; the accepted native Windows groups are
  independently represented in the V3 raw archive and readback.
- V2 Windows native runner and subsequent Windows raw-readback tool versions
  are retained as tool failures. The accepted cap00 V3 output did not inherit
  their partial counters or claim a full Windows pass.

## Remaining #78 work

`send_file_request` still selects exactly one existing local preapproved source
round. An unmatched request is not converted into a newly issued grant. The
new relay handle supplies only local routing admission; both endpoints still
need separate local expected-grant, identity/pin, endpoint, profile, time and
setup-proof approval. Bounded coordination across these existing components
is not implemented. No automatic retries/reconnect, remote ACK query,
source-history capability restoration or file-history access was added.

The changed source needs its own full Windows-native matrix under #110 before
release-delivery qualification. This report does not qualify optimized release
binaries or production. No commit/push/tag was made and no production process
was changed.

Evidence root: `artifacts/3dv0-main-development/local-route-approval-v1/`.
