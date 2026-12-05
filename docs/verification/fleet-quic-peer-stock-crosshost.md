# Target-initiated cross-host QUIC file transfer (#84)

## Qualified scope

The file source is **3dv0 native Linux** and

## Failure controls on the peerRole cross-host carrier (2026-12-04, later round)

Two data-path negatives now have their own round on the same isolated tree and the same topology as the passing ladder (3dv0 Linux source listener, cap00 Windows target dialer, `carrierInitiator=peerRole`, 131073 B, equal grant digest on both ends).

| case | injected | source | target |
|---|---|---|---|
| `half-data` | source sends the length prefix and 32884 bytes of the first encoded DATA record, then FIN | no receipt, `connection lost: timed out`, `halfFrameBytes=32884` | `truncated QUIC DATA record`, `received=0`, `published=false`, no receipt, debt `[131073,1]` |
| `after-data` | target writes the first 65536-byte chunk; the target fixture closes the QUIC connection before releasing the ACK gate | no receipt, `connection lost: closed by peer: test disconnect after DATA (code 0)` | `fleet QUIC send failed; effects may exist`, `received=65536`, stage holds 65536 B, `published=false`, no receipt, debt `[131073,1]` |

The truncated frame is rejected rather than counted as a 32884-byte prefix, and a written chunk raises `received` without moving the obligation: debt stays the full 131073 bytes and one slot in both rounds. No target file, intent or receipt exists in either round, and the 65536-byte stage in `after-data` stays behind as retained debt rather than being published or deleted.

Gates: frozen input archive `inputs.tar` SHA256 `4aebff3d1b8c725727854dd0bd9ab73308f6a7310cd7828e4783f04360d9e622`, fixture patch `2aa9a805e7a113667ca7ef0554e5edb4aa8194abb852fa031e71386c2c8dee59`, clippy and both platform test builds exit 0. Linux test binary `51570546…f2713a5`, Windows `5ad8d087…f46d8d78`, both copied from that build's Cargo artefacts. Originals: `peer-fault84-v1/linux-originals.json` SHA256 `28e0f230…10edd04b` (Linux) and `peer-fault84-v1/windows-originals.json` SHA256 `9a153efb…70ec3bb4` (Windows). Acceptance: `peer-fault84-v1/acceptance.json` SHA256 `c383c4c3eb29ca2827f668b26ceda63ce1896d26a8696b08f020b743a8fc12c7`, identical on both hosts (the earlier `72204253…` revision covered only the two data-path cases).

The interruption is test-only code in a frozen copy (`QuicFrameReader` helper plus a `FERROC_Q2H_TEST_FAULT` switch confined to the ignored environment-driven test); the production carrier, frame format and deadlines are unchanged. Both rounds are one debug run per case; no optimized ladder, receipt clearing, resume or retransmission is claimed.

### Initiator mismatch at the native carrier

With granting identical on both ends (grant digest `4d2f3d822c239e87061ea5ad1dfed228b3d215f81e0f518656444fd130c88251`) and both sides configured as listeners, the carrier never forms: the Linux side reports `source accept: QUIC DATA accept deadline: no incoming observed before cutoff` and the Windows side reports `target accept: QUIC DATA accept deadline: no incoming observed before cutoff`. Neither side produced a receipt, and the target only created its own `host.db` and owner lock — no stage allocation, no published file, no debt.

### Isolated hardening candidate: retirement vote v2

The candidate signs the endpoint's file role and the locally selected carrier initiator together. Endpoint verification reconstructs the peer vote using the same local setting; the relay requires the two declarations to agree before fallback admission, without taking over signature verification. This is a new retirement signature domain/version with the existing message size. It does not accept development v1 votes. The published `v0.1.0-preview.8` tree has no retirement vote module. No direct carrier, DATA, job deadline or ordinary relay behavior was changed by this candidate.

Linux evidence: 25 directed cases (`1` canonical-vector test, `19` retirement/adoption/fallback tests, `5` relay tests), independent Python reconstruction of four signed inputs, fmt, strict Clippy and `fleet-core` without QUIC compilation. The first selector matched zero cases and was excluded. The corrected 19-case run outlived the SSH observer, finished in 144.72 s and produced native exit 0. Only three files differ from the 645-member freeze. See `artifacts/3dv0-main-development/peer-initiator84-v1/audit-v2.stdout` (`31e91834…10d7`) and `candidate.patch` (`1aebcc38…57bd`). This candidate is **not merged** and has no Windows native or stock cross-host acceptance. The previous stock mismatch runs remain unverified.

### Baseline finding: retirement v1 did not bind the carrier initiator (static)

The verified mismatch above is the *both-listen* shape, which fails closed simply because no connection is ever attempted. The opposite shape — both ends configured as dialers — is not equivalent, and static reading says it may **not** fail closed:

- `retirement_vote::Vote::body` (`src/fleet/retirement_vote.rs:42`) covers version, role, round, grant and transcript. The carrier initiator is absent.
- The dialer/reason pairing is checked only against the *local* configuration (`(dialer, record.reason())` in `preferred_attempt`, `retirement_vote.rs:189` onward). Each side therefore validates its own reason and then accepts the peer's vote on the shared binding.
- With both ends dialing, both record `SourceConnectivityFailure`, both signatures verify against the same round/grant/transcript, and the bilateral adoption digest can complete — which is the state that authorises a fallback ticket-request rather than a stop.

Reproducing that requires the stock `DirectPreferred` path with a relay, which is exactly the fixture that produced no result, so it was initially recorded as a **risk, not an observed defect**. The fix is to bind the carrier initiator (or the retirement reason) into the signed vote body under a new domain version and reject a peer vote whose initiator disagrees with the local one; that changes a signed canonical format, so it needs its own versioning and dual-end vectors.

That risk was later reproduced with the same stock fixture (2026-12-05 round below): the baseline tree completed through fallback. The v2 candidate is the corresponding fix.

Key-file allowlists bind to the peer certificate (`libc`-level trust, `quic_probe`), and the address pair is bound to the approving `RoutePlan`; neither of those covers the initiator direction.

This is a native-carrier result only at that point in time. The stock configuration case was subsequently reproduced and fixed; see the red/green round below.

### Stock configuration conflict (2026-12-05)

Two independent stock agent processes, one loopback relay and a 131073-byte file. The source is configured `fileRole` and the target `peerRole`, so both dial and neither listens. Both trees are the same 645-member freeze plus one fixture file; they differ only in the three retirement-v2 product files.

| tree | child exits | completion events | ticket verified | initiator named |
| --- | --- | --- | --- | --- |
| baseline (retirement v1) | 0 / 0 | 2, receipts and job digests equal | yes, both ends | no |
| candidate (retirement v2) | 1 / 1 | 0 | no | 1 |

On the baseline, a round whose ends disagreed about the carrier initiator completed through the relay fallback and left a target receipt. On the candidate, the first endpoint to read the peer vote rejected the signed initiator; the relay refused the second declaration, so the other endpoint stopped at its control deadline. Neither DATA nor a ticket, target file, receipt or recorded usage followed. Positive controls on the candidate still pass: target-initiated direct 131073 B, plus DirectPreferred direct 131073 B, fallback 131073 B, bad-pin rejection and three negative configs.

Gates: fixture patch `0ed070fe...834f`, fixture file `71404966...b8e5`, two-tree digest `40574dd6...cb37`, audit `f8e926b2...6d23`, Windows cross-check exit 0. Acceptance `peer-initiator84-v2/acceptance.json` `9648d191...1d45`.

Boundaries: single Linux host with a loopback relay and two stock agent processes, not two machines. Windows native execution, the cross-host v2 ladder (0 B / 131073 B / 8 MiB) and merge are not done. The zero-state and absence of a relay pairing are asserted by the fixture through product APIs; they are not re-derived from a preserved database copy.

### Cross-host v2 attempt (2026-12-05, partial)

Images built from the v2 tree: Linux ELF `6be04a81...10ed`, Windows PE `56f47964...2c9`. 3dv0 Linux source, cap00 Windows target, relay on 3dv0 through an SSH tunnel.

| round | product evidence | exit evidence |
| --- | --- | --- |
| direct 131073 B | source receipt `bdf5c953...` (131073 B, SHA `dd84db96...58a7`); target DB `completed`, received 131073, same receipt id; published file SHA equals source | source exit 0; Windows wrapper gave up at 60 s while the agent was still alive |
| direct 0 B | source receipt size 0; target settled 0-byte file | source exit 0; Windows wrapper gave up at 16 s |
| fallback 131073 B | both ends verified `preferred relay ticket verified locally` under v2 | then `fallback connect deadline expired` / `fleet receive deadline`; no file, no receipt |

So the v2 direct path demonstrably settles a 131073-byte cross-host transfer, and the v2 retirement/adoption/ticket flow works across hosts. A dual-process 0/0 exit is **not** claimed in that interim round, the fallback data phase did not complete, and 8 MiB was not run with the v2 pair. The failed rounds are preserved in `peer-initiator84-v2/xhost-runs-v2.tar.gz`: candidate deadline (fixture window), relay credential rejection, and an armed observation timeout. Evidence summary `xhost-observations.json`.

### Final v2 cross-host ladder (2026-12-05)

The same image pair and topology were rerun after the fixture observation limit was raised to 60 s. All three direct sizes then completed with both processes exiting 0.

| size | child exits | receipts | target row | published file |
| --- | --- | --- | --- | --- |
| 0 B | 0 / 0 | equal | `completed`, received 0 | empty SHA `e3b0c442...b855` |
| 131073 B | 0 / 0 | equal | `completed`, received 131073 | equals source SHA |
| 8 MiB | 0 / 0 | equal | `completed`, received 8388608 | equals source SHA |

Two negatives on the same v2 pair: an initiator conflict (`fileRole` source, `peerRole` target, so both dial) exited 1/1; Linux reported `retirement vote version, carrier initiator, role, or binding mismatch`, Windows stopped at `candidate or fallback control deadline expired`, and neither a file nor a job row appeared. A wrong leaf pin exited 1/1 with `stock preferred QUIC probe failed` and no file or row.

The v2 fallback round again verified `preferred relay ticket verified locally` on both hosts and then failed at the DATA deadlines with no file or receipt; that remains a #85 data-plane gap, not a #84 direct-carrier claim.

Gates: images `6be04a81...10ed` / `56f47964...2c9`; fixture scripts `stock-peer-opt-v2.mjs`, `mixed-fallback-v3.mjs`, `win-owner.ps1`; evidence tar `c1a2de41...4495`; summary `5fd1613c...f8a8`; acceptance `acd48d86...3524`. Boundaries: one relay topology over an SSH tunnel, Windows native cargo matrix and public TLS not run, fallback data not passed, no merge.

### Current-tree regression gate

After the CI package-feature fix, the active worktree ran the shared native verifier `scripts/verify.py --target x86_64-unknown-linux-gnu` with the unchanged per-target 2700 s budget: exit 0. Seventeen all-feature targets reported **1450 passed / 0 failed / 89 ignored**; the default gate 1/0/0; docs and verifier self-tests pass; fmt and `-D warnings` clippy pass. Evidence root `artifacts/3dv0-main-development/peer-fault84-v1/regress-v1/`.

This is a Linux debug-tree gate only. It does not cover Windows native execution, the `fleet-quic` package images, glibc 2.17 runtime, tag CI, or publication.

### Retained failures in this increment

1. `initiator-mismatch` stock rounds v1, v2, v3 never reached the direct carrier: the Windows agent failed outbound relay connectivity, then certificate generation timed out, then the relay rejected its credentials. The stock configuration-conflict case therefore has **no result** and is still open; no control-plane change was made to force one.
2. `half-data` run 1: the source's 150 s accept window elapsed because the operator spent it diagnosing UDP reachability. Fixture scheduling error, not a product rejection.
3. `half-data` run 2: the operator deleted `source-root`, so the fixture's `save()` panicked with `NotFound` at `quic_twohost_tests.rs:107`. Fixture error.

A host-level UDP probe confirmed the direction works (cap00 → 10.100.11.1 datagram received and echoed); the half-data failure was not a network fault.
 the file target is **cap00 native Windows**. The Windows target is the QUIC dialer; the Linux source is the QUIC listener. The file roles, signed JobSpec, identity pins, stage publication, receipt checks and debt rules remain unchanged. The control connection uses an isolated relay through SSH loopback forwarding; DATA uses physical LAN UDP/QUIC, not the SSH tunnel.

This completes the revised #84 positive file ladder within the explicit single-fresh-job configuration. #84 remains open until the complementary-initiator conflict and partial-frame/post-DATA cross-host refusal controls are separately verified. The prior Windows-source/Linux-target direct evidence and DATA-before fallback evidence remain independent reports. The old Linux-initiated cap00 ingress failure is **not repaired or attributed** by this result. Initiator selection remains explicit, not automatic negotiation, NAT discovery or unrestricted UDP reachability.

## Stock CLI acceptance

Both CLI images were built from the same **291-item Rust/Cargo/build.rs manifest**, byte-identical to the native test snapshot. `--all-features` includes `fleet-core`, `fleet-quic`, `gui` and the empty default feature. These are isolated optimized CLI candidates, not published packages or a new full-regression claim.

- Linux ELF: `df13e06ff8539e11c78923f7722c215a6c6501821eb51e014ec134ec694aceb4`.
- Windows MSVC PE (cross-built, executed natively): `719b6bc17005481b19a5753986f7c3617000228390bb1094e540fe963f59ba3e`.
- Development base HEAD: `438ac792dd4f32859b3b7464d12930c8b5d26198`; carrier changes are uncommitted worktree changes. The manifest, not HEAD alone, identifies these images.

Every round uses independent stock relay and two agent processes, fresh persistent identities and approvals, actual setup, locally approved leaf fingerprints, real STUN on the held socket and `carrierInitiator: peerRole`. Windows identity protection is CurrentUser DPAPI; Linux uses the existing explicit external wrapping-key mechanism. The fixture's source/target certificates permit both TLS roles.

| Optimized round | File bytes | Source exit | Target exit | Result |
|---|---:|---:|---:|---|
| `optzero-v1` | 0 | 0 | 0 | Complete receipt parity, schema9 Completed, zero live debt |
| `opt131-v1` | 131073 | 0 | 0 | Complete receipt parity, actual file SHA and native object agree |
| `opt8m-v1` | 8388608 | 0 | 0 | Complete receipt parity, actual file SHA and native object agree |
| `optbadpin-v1` | 131073 approved | 1 | 1 | Authentication refusal, target DB stays 0 bytes; no target, job or receipt |

Both endpoints select the direct QUIC carrier in the raw logs. No endpoint reports a verified relay fallback ticket. The wrong-pin case has a configured fallback approval, but authentication rejection cannot select fallback.

The stock RoutePlan total remains **10 seconds**, its Auto direct probe at most **5 seconds**, and the per-job grant retains its originally approved deadline. No test relaxes these values. SSH observer and controller observation limits are separate fixture limits.

The audit independently re-encodes the source/target JobSpec and grant, reconciles both completion events with the raw target SQLite row, checks source bytes against actual published bytes, and compares the published HANDLE-derived NTFS VolumeSerial/FileIndex with stage/observation/settlement IDs. It checks DPAPI/config direction, single-user published ACL, STUN requests against the approved local port, original process identity and exit records. SQLite is inspected with `mode=ro&immutable=1`; any nonempty omitted WAL is rejected and the audit verifies it did not create sidecars or modify the original database.

## Native test layer

The separate independent-process native harness also passed 0 B / 131073 B / 8 MiB from Linux source to Windows target. Wrong leaf pin and different grant digest rejected before DATA, leaving no target job, receipt or file. The harness uses PUBLIC cfg(test) identity keys and synthetic authorization time; it does not substitute for the stock evidence above.

Linux test ELF `9d55a2f9...18e83a`; Windows test PE `92ef121a...11e63d`. The same eleven actual QUIC DATA test members passed natively on each platform (Linux23.22s, Windows53.19s). They include active lease mismatch before READY, foreign RoutePlan/socket rejection, expired cutoff, first-DATA disconnect with full debt retained, direct/relay policy separation, reverse carrier, original file ladder, and authentication/timeout classification. These are 11 unique members/platform, not a new whole-library matrix.

The native carrier RoutePlan is **150 seconds**. Earlier progress calling it a 300-second carrier was incorrect: `FERROC_FLEET_TEST_*` only sets the harness grant window. The accepted 8 MiB controlled launch prepares both descriptors and certificates before starting, waits for the source listener-address record, then starts the Windows process from the same controller. It does not reset the RoutePlan or add retries.

## Preserved failures and limitations

1. Old native 8 MiB v2/v3 failures remain unchanged. Missing descriptor, delayed starts and unsynchronized launch attempts preceded those errors. They show source no-incoming and target precertificate timeout; the earlier assertion that file generation caused the race was not proven. The controlled launch and small carrier-only controls do not retroactively establish every old round's cause.
2. Stock `zero-v1` transferred successfully, but its controller exited1 after relay/STUN SSH-wrapper cleanup observations timed out. Native remote exit files were later0 and original PIDs absent. This original controller failure is preserved; `zero-v2` is a new round.
3. Stock **debug `8m-v2`** is `TARGET_SETTLED_SOURCE_DEADLINE`: target exited0 with Completed/schema9 receipt, correct8MiB SHA and zero debt; source exited1 with `fleet QUIC receive deadline` and no authenticated completion event. Its source log spans about10.027s, consistent with the fixed10s stock carrier deadline. Optimized success does not reclassify this failed dual-end round. Existing file and receipt are not rolled back or retransmitted in place.
4. OpenSSL was absent from the initial Windows PATH. The already-installed Git OpenSSL was discovered and added only to the native test child PATH. No package or persistent environment setting was changed.
5. No current-source full regression, glibc2.17/old-kernel qualification, GUI-carrier operation, signed release, tag CI, public UDP or general NAT traversal is claimed. Historical packet-capture and firewall restoration evidence stays separate. This increment made no firewall or service changes.

## Independent audit and preservation

Native seal: `artifacts/3dv0-main-development/peer-native84-v1/native-seal.tar.gz`, SHA256 `f24b1fced4ff775e30881971fb5eb7e2ebd5016643597e37252200f578759174`; **168 original members** reverse-read on 3dv0. Three positive and two expected rejection cases matched, and ten actual mutated-input controls were rejected.

Stock seal: `artifacts/3dv0-main-development/peer-stock-crosshost84-v1/stock-seal.tar.gz`, SHA256 `40049b2e1ef9276bec1430bf5ec2e4542b14af94d02cb0150192d6faf2105453`; **404 original members** reverse-read on 3dv0. The independent stock auditor replayed eight cases, preserved the debug asymmetry, and rejected ten actual mutated-input controls. The replay output equals the controller audit JSON exactly. Neither audit imports Rust implementation code.

Acceptance: `peer-stock-crosshost84-v1/seal-replay/peer-stock-crosshost84-v1/acceptance.json`, SHA256 `8ce076114a6168b80ee48ffc35698d7d34affccd3be2c88ed20218745c9ef512`. The ledger is immutable; `replay.json` separately records the remote seal verification.

All nine stock rounds' original Linux relay/agent/STUN PIDs and Windows agent PIDs were checked absent. Their fixture TCP/UDP ports were rebound successfully. The debug8MiB STUN helper's original timed exit2 is retained, independently of process absence. No real debt database, previous 100k namespace, production service, existing tag or published release was modified.

## #85 package follow-up

Static audit found `.github/workflows/ci.yml` tests all features but its package commands still build only `gui,fleet-core` on Windows and `fleet-core` on Linux. That would omit QUIC from a successor package. An isolated candidate at `artifacts/3dv0-main-development/release-quic-features85-v1/` adds `fleet-quic` to both package builds and matching BUILD-INFO fields. The candidate was subsequently applied to the development tree. See [the release regression report](fleet-post77-85-full-regression.md) for the current package gates; this stock-transfer report is not formal tag CI or glibc qualification.
