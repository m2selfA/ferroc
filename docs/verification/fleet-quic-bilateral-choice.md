# Bilateral pre-DATA carrier choice model (#85)

This increment is an isolated Rust candidate, not a stock transport change. `BilateralChoice` is a descriptive in-memory reducer for an explicitly prepared `DirectPreferred` `SingleOwner` round with an Auto plan that permits a direct probe. It checks exact equality of the round ID, complete grant digest, and supplied setup transcript digest on every observation. This does not authenticate those inputs or prove any remote action. The reducer borrows the original `RoutePlan`; no deadline is reset or derived from a peer clock.

| Source observation | Target observation | Model result |
| --- | --- | --- |
| Direct ready | Direct ready | Direct candidate, only before probe cutoff |
| Retired after a connectivity failure | Retired after the cutoff with no Quinn Incoming observed | Relay candidate, only before the original total deadline |
| Exactly one valid non-Stop vote | Other role has not voted | Waiting |
| Indicated Stop, conflicting choices, duplicate pending vote, foreign binding, or phase/expiry error | Any | Stop or error; no second choice |

Each role can supply one vote and cannot revise it. A terminal result is historical; another message cannot change it or acquire a carrier. `stop()` closes an undecided reducer. This is not a distributed agreement protocol: there is no verified message, lease, permission, authentic retirement event, or independently accepted peer decision. A listener timeout alone still never authorizes relay. No stock agent, relay, or current route entry point calls the reducer. No sockets, files, stage, tickets, or DATA are touched by this model.

## Tests and provenance

Evidence root: `artifacts/3dv0-main-development/quic-bilateral-choice-v1/`. The candidate adds `src/fleet/route_choice.rs` and registers it in its own `src/fleet/mod.rs`. Linux `fleet-core`: 8 model tests passed. `fleet-quic`: 46 directed cases passed, including those same 8, for 46 distinct tests and 54 executions across the two feature sets. One model test checks the complete 3-by-3 vote matrix in both delivery orders (18 modeled scenarios, not 18 separate tests); other cases cover cutoff equality, duplicate and mismatched job/transcript input, stop, and proxy/route/profile rejection. Strict `fleet-quic` Clippy, default test compilation, rustfmt, and `cargo xwin check` for `x86_64-pc-windows-msvc` all passed. No Windows-native run, full regression, or live transport was attempted in this increment.

Baseline manifest SHA-256 `bebbc14adca6cd1e0eb915564c461a3e20959e72a7e5975e2e894a81c7f76022`; model source `5311bfc5e07f2ebf1fcebd44e7f51eb736b079124b075b87b164b3434afb0f77`; evidence manifest `b01ac9ed93a3d01781e04f857a3ac2dc41a7f90912baf207a674b6e94b31d85a`. Active product source still matches the baseline exactly. No merge or deployment.

## Before transport integration

Wire observations must come from the current authenticated setup under the same binding and must be backed by exclusive direct owners. In particular, a source connectivity label is not proof that the target stood down. A retired role must have irrevocably abandoned its direct attempt without creating a DATA owner before it can propose relay. Bind both endpoints to one immutable carrier decision before either can acquire file owners or request relay tickets. Missing delivery, role or scope drift, authentication failure, and confirmation-timeout paths must remain non-fallback. Verify asymmetric and lost-decision cases on real sockets before connecting this model to stock operation. This has no dependency on collecting new #84 packets; #84 reverse ingress qualification remains open separately.
