# Target-local unsigned next recovery proposal

Verified development increment2026-11-19. The operation extends the existing
`fleet-inventory` after its exact local retained-prefix readback. It constructs
one shared next-job candidate for operator review; it does not grant recovery
permission or complete dynamic bilateral approval.

## Explicit operator preparation

```text
ferroc --allow-dir <absolute-root> --no-transfers fleet-inventory --db <absolute-existing-host.db> --root <absolute-root> --recovery-draft <64hex-old-job-digest> --expected-owner <uuid> --expected-revision <revision> --max-prefix-bytes 134217728 --propose-next --lineage-id <explicit-uuid> --generation <positive-n> --next-issued-at-ms <operator-selected-epoch> --next-duration-ms 300000 --next-chunk-bytes 65536
```

The prior draft selector remains mandatory. The new flags must occur together;
invalid/missing lineage, generation, time, duration, overflow and chunk choices
are rejected before database open. Duration is1..=300000ms, default chunk65536
with the existing256KiB protocol cap; prefix read budget remains at most1GiB.
The builder reads no wall/peer clock and never guesses the source-history head.
The caller selects the local time window; actual setup still requires its own
approved time authority.

Only an actual typed `RecoveryDraftObservation` enters
`recovery_proposal::propose_next`. That observation cannot be deserialized from
cached JSON. `ProposedRecovery` also has no deserialization path; a compile-fail
contract enforces it. The CLI first reopens the original named stage under the
same native fence and rechecks the exact row/owner/revision/parent/object/prefix.
The resulting observation remains historical, not immutable bytes.

The pure builder copies immutable content intent and uses existing
`issuance::propose` and `ResumeProposal::build`. Transfer/file/idempotency IDs,
both sessions, authorization and epoch are fresh. By default the new job
deadline and grant expiry equal the explicit issue time plus selected duration.
With `--retain-job-deadline`, the new job instead keeps the original cutoff;
see [retained-deadline recovery](fleet-source-recovery-retained-deadline.md). The old job and
its fixed deadline are unchanged: this is an explicitly proposed new job, not
renewal or automatic retry of the old authorization. Existing auth-v2/suite2
and resume canonical domains are unchanged.

Output `nextRecoveryProposal` contains one `proposedGrant`, condition digest
and `sourceRound`/`targetRound`/`relayRound` descriptions of exactly that grant.
Only targetRound carries the target-local owner/revision selectors. Source and
relay descriptors cannot import those selectors. Markers are explicit:
`authority=false`, `localRoleApproved=false`, `signaturesPresent=false`,
`sourceLineageChecked=false`, `processStoppedAuthority=false` and
`requiresFreshLocalApproval/requiresBothProofs=true`.

It performs no SQL/owner/revision/phase/checkpoint/schema/debt/stage change,
signing, generation consumption, ticket/lease/receiver reconstruction or
network call. Local identity/peer pin/endpoint/path/profile/time checks and
independent source/target setup approval remain necessary. The actual source
journal checks the chosen generation before task registration and again after
the BOTH-proof owner arrives. Wrong lineage/fork/stale choices are not approved
by a target-side candidate. Final receiver admission repeats original-object
and checkpoint verification.

## Native and real-stock evidence

Evidence root:`artifacts/3dv0-main-development/next-recovery-proposal-v1/`.
Exact pre-report363-input/203-Rust-Cargo archive:
`5c3397659c6222db39d7bb762f8bfab0d98d5633ea5961c49943368cf64fc0f8`.
Six Rust paths differ from the preceding201-source baseline; old #98/#99
qualification is not inherited by matching file counts.

- Directed Linux retained27/0, inventory8/0 and receiver42/0 all actually run;
  strict all-target clippy exits0. Six new candidate cases use real private
  named-stage/fence readbacks and the production RoundFile parser, including
  zero/partial/full prefixes, shared-grant reconstruction, target-selector
  rejection, intent mutation, different checkpoint-condition digest, fresh
  candidates without source-generation spending and actual CLI output. Two
  extra CLI tests cover complete flags and pre-open refusal. Existing tests and
  write-disabled guards remain intact.
- Explicit MSVC test build/all-target check exit0. PE
  `165c5678c7724c5ec8ef6060359bf397a9b55492d536fc51a7ffdf34197b81f5`
  really executes on cap00: retained25/0/1ignored, inventory8/0, receiver42/0,
  total75 passed/1ignored,1052 whole-image members enumerated. Actual PID/
  MainModule path+SHA is also observed on the new CLI case; that extra run is
  already within75 and is not added. This is directed, not full Windows.
- New GNU2.17 ELF
  `a025a2b833872a1e2f477a5adff27f5d309bd26d413ffa1e8d693420380eb382`
  passes canonical ABI inspection and fixed-digest rootless Podman actual
  glibc2.17 initialize/tools25/write/read. Docker missing socket and the actual
  Zig deprecated linker optimization1 warning remain preserved. This is not a
  warning-free release, Docker CI or an old-kernel qualification.
- Real stock128MiB/three recovery generations/two further interruptions uses
  product CLI next proposals throughout: the fixture's three legacy
  `next_job()` calls are removed, and the actual source/target/relay config
  rounds equal the saved product outputs. The test operator explicitly installs
  each local approval; the product does not autoapprove. Prefixes4/8/12MiB,
  final121,634,816 payload bytes encoded (not network bytes),15 principal
  process images match. Complete SQL/schema/row/stage originals show no change
  during each preparation, including nine wrong owner/revision/root calls.
  Final source/target/MCP/SQL receipts, job digests and file SHA agree;
  schema13/four rows/three historical origins/one Completed,0bytes/0slots and
  all children stopped are observed.
- Independent Node reconstructs actual new job/grant/condition canonical bytes
  for all three CLI candidates (nine messages). Separate P0/control/setup/resume
  Node/OpenSSL oracles pass; setup/resume PUBLIC test exports each execute one
  exact Rust case. The candidate itself has no signatures, and those synthetic
  oracle signatures do not become operational approval evidence.

## Final-gate status

The new203-source full serial all-features/all-targets gate exits0: main
library914/0/25 (939 enumerated,512.96s),17 actual test images976/0/26, no full-run
filters. Doctests6+96, default gate1/0 and CI13/13 are separately counted.
Directed27/8/42 and extra PUBLIC exports are subsets, not additional unique
cases. Exact Cargo mapping, image enumeration/execution, source manifests,
Windows raw streams and actual CLI/config/SQL/stage/Node originals are
independently reconstructed by `audit-v1.py`. Its positive result and1 positive/
28 negative controls pass, with unchanged original proof hashes. The negatives
also reject candidate authority/approval/signature/source-history claims,
installing a different source/relay round, forged canonical output and a
zero-test export. Counterfactuals are read-only auditor tests, separate from the
nine live invalid-selector CLI calls. Final ledger is
`final-v1/acceptance.json`; its activity-stream-excluding manifest is accepted
only after post-close SHA readback0. No test assertions or deadlines were
relaxed. The only rejected construction attempts were read-only missing-path
search and ambiguous auditor edit anchors; their classifications are retained.

## Remaining boundaries

Source-history selection and fresh bilateral operator approval are still
explicit, not automatic. MCP still selects locally preapproved rounds; this
command does not authorize arbitrary device/path requests. Automatic reconnect/
retry, authenticated remote target-history/final-ACK reconciliation, two-host/
TLS/GUI recovery, complete current-source Windows regression, tag/signature
and production qualification remain open. No new service, MCP/wire permission,
tag, commit, push or active-agent replacement is made.
