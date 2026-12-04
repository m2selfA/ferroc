# Source-local read-only next recovery generation

Development increment2026-11-19. `fleet-source-history` observes the existing
SOURCE recovery journal under the same native fence. For one explicitly chosen
lineage and a descriptive oldJob/checkpoint input, it validates the bounded
history and proposes `nextGeneration`. The default path does not discover a
lineage or bootstrap one. For an explicit first-generation proposal review, see
[source bootstrap](fleet-source-recovery-bootstrap.md). Neither path approves a job.

## Operator contract

```text
ferroc --allow-dir <source-state-root> --no-transfers fleet-source-history --db <absolute-existing-source-task.db> --lineage-id <uuid> --selection <absolute-selection.json> --max-generations 64
```

The input JSON has exactly `version:1`, `oldJob` and `checkpoint`. It is
**untrusted descriptive data**, even if copied from target output. Its path is
bounded to32KiB and must be a plain single-link object inside local policy;
paths contained in the JobSpec are never opened. Version, canonical job digest,
binding, prefix length and empty-prefix hash are checked. This does not verify
the target file, checkpoint signature, source bytes or process cessation.

The source database must already be private and schema2. A dedicated internal
`OwnerFence::open_observation_connection` uses SQLite READ_ONLY/query_only and
busy_timeout0, without the normal writer's WAL/FULL/schema initialization.
Unknown/empty/legacy schemas fail without upgrade. A read transaction observes
one coherent history; fence/SQLite sidecar bookkeeping may occur, not a
promise of zero filesystem effects. SQL rows, phase, revision, schema and
journal mode are not changed. The normal writer path is unchanged.

The selected lineage must exist and be contiguous from generation1 through its
head. Default observation budget64, hard cap1024; this is a bounded reader
budget, not a new transfer-engine generation limit. SQL bounds blob lengths
before Rust allocation; checksums, row keys/revisions, job identities, adjacent
old/new links, prefix monotonicity and same-offset SHA are checked. Earlier
rows must be Interrupted; a Started head is reported as historical Started,
never silently handed off. PeerReportedCompleted refuses another generation.
The head's complete new job identity must equal the supplied old job. Missing
history, a gap, corruption, fork, stale job or budget overflow returns no
partial selection. Repeated readback does not spend a generation.

Output is `authority:false`, `observationScope:localSourceRecoveryHistory`,
`sourceJournalReadOnly:true`. `schemaMigrationPerformed`,
`sourceGenerationConsumed`, `targetCheckpointVerified`, `sourceFileObserved`
and `processStoppedAuthority` are false; `remoteAckDelivery` is unknown. `selection` contains the historical head,
nextGeneration and ordered history digest. The digest is an integrity summary,
not a signature or bearer capability. Output copied elsewhere does not keep a
fence or authorize a later start.

First generation uses explicit operator input, with an optional source review.
For later generations the selected integer may be used in the target `--propose-next`
preparation. That target still performs original-object readback. Source and
target separately approve the new exact configuration; MCP preflight and the
actual BOTH-proof owner path recheck current source history before beginning.
This command does not change those gates or provide automatic reconnect.

## Actual implementation and test evidence

Evidence root:`artifacts/3dv0-main-development/source-recovery-selection-v1/`.
Exact366-build-input/205-Rust-Cargo archive:
`e6fe29f4b30841733d51281e43c9285bdfca2071b654b0b82bfc615ef994b2d4`.
The prior #100203-source/914/Windows75 qualification remains its own archive.

- Effective directed-v2 Linux source14/0, CLI4/0, receiver42/0 and strictclippy0.
  Tests cover RO write denial, busy0/query_only, repeated Started readback with
  unchanged row and database bytes, contiguous head and budget, wrong identities
  and prefix regression/hash, Completed, corrupted/oversized/checksum/revision
  bodies, missing ancestors/illegal phases, empty or other schemas, active
  fence refusal, and preservation of DELETE journal mode. CLI tests keep
  transfer-disabled observation, reject malformed/untrusted/oversized/outside/
  relative/link inputs, and verify descriptor paths are not opened.
- Explicit MSVC build/check exit0; native cap00 PE
  `d58ffdc3d65df3c7061ed856714cb6e55d9c53a2b289d6a17e54da1cd169aa70`
  actually runs source14/0+CLI4/0+receiver42/0=60 passed,1064 whole-image members
  enumerated. An extra exact new CLI case supplies actual PID/MainModule+SHA,
  already within60. This is directed, not a current Windows full regression.
- GNU2.17 ELF
  `fabb719800694bc02ba9c754125b9dd6541470b4b8dccccfea156c28d19401e8`
  passes canonical ABI and fixed-digest rootless Podman actual glibc2.17 MCP
  initialize/list25/write/read. Docker missing socket and the actual Zig
  deprecated linker-optimization1 warning remain retained; not Docker CI,
  old-kernel or warning-free release qualification.
- Same-host stock128MiB/three OAuth MCP recovery generations completes with
 4/8/12MiB prefixes. First generation is explicitly bootstrapped; the second
  and third integers genuinely come from source CLI output and are used by
  target product-proposal configs. One observed source head is Interrupted/rev2,
  the next Started/rev1; complete source meta/tasks/recoveries/schema originals
  remain identical across each query. Ten source refusals include unknown
  lineage, stale job, regressed prefix, same-offset SHA, budget and Completed;
  the target's original nine invalid-selector controls are separate. Actual
  target readback, independent approvals and BOTH proofs still run.
- Final authenticated source/target/MCP/SQL receipt/jobDigest/fileSHA equality,
  schema13/four target rows/three historical origins/one Completed, zero live
  debt and15 principal process images/all stopped are observed. Last-generation
  payload bytes encoded121,634,816 is a logical counter, not network traffic.
  Actual candidate Node canonical9 messages and P0/control/setup/resume
  PUBLIC crypto oracles pass. Export cases each really execute one test.

## Current-source full and audit gate

Current205-source full serial all-features/all-targets exits0: main926/0/25
(951 enumerated,504.68s),17 actual images988/0/26 with no full-run filter.
Doctests6+96, default gate1/0 (including new command absence), CI13/13 and
fmt/diff/strictclippy0 are separately counted. Source14/CLI4/receiver42 and
extra exact exports are subsets, not added again. Independent audit-v3
reconstructs Cargo mappings, actual names/counts/PE bytes, source row/body/
ordered-history digests, unchanged full source states, target-applied selected
integers and final receipts/SHA/debt from original files. Windows aggregation
is derived from validated groups:60/0/0, not the earlier stale ignored value.
Corrected audit-v3 and posterior-v2 complete1 positive+37 reason-matched
negative controls. They reject source authority/generation-spending/target-file/
source-file/remoteACK claims, changed complete source state, fake nextGeneration,
checksum damage and completed-dump modification, alongside prior image/filter/
receipt/candidate controls. The final ledger `final-v1/acceptance.json` and its
post-close SHA receipt record this gate; no sealing stream is sampled while
still being written.

## Preserved failures and limits

Directed-v1 source14/0 and CLI3/1 are preserved with the actual failed ELF.
The CLI omitted `source_file::object_id` after its opener: the opener rejected
symlink/special objects but hardlink validation lived in the next method.
One new-call-site line closes that gap; no shared opener, permission or test
assertion is weakened. v2 is a separate successful run. Packaging-v1's copied
scope label incorrectly named the preceding next-proposal feature; v1 bytes
remain and v2 corrects the label with identical PE bytes before distribution.
Auditor transformation rejected an incorrect standalone package filename
anchor before writing; the actual path was then used. Initial audit-v1 also
looked for old Windows retained/inventory raw-exit names instead of source/cli;
its failure log remains. Audit-v2 validated the correct raw groups but returned
stale1ignored in its aggregate; that report and its posterior-v1 are superseded,
not final qualification. Audit-v3 derives aggregates from actual groups, and
posterior-v2 locks60/0/0 plus988/205 in its positive before testing rejection
controls. These are not hidden or reclassified as passing product rounds.

This is local historical generation selection for a chosen existing lineage.
It is not automatic lineage discovery/bootstrap, fresh role approval, source
file or target authentication, remote ACK reconciliation, a live task or
permission to consume recovery history. Parent R2/R3/dynamic approval,
two-host/TLS/GUI recovery, full current Windows, release/tag/signature and
production remain open. No new service/wire/MCP surface, commit/push/tag or
active-agent replacement.
