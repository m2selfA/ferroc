# Local pre-takeover recovery draft observation

Verified on 2026-11-19. This is the target-local fact-preparation sub-block of R2,
not automatic recovery selection, a new grant, remote reconciliation or release
qualification. It extends the existing `fleet-inventory`; no new service, wire
frame, MCP tool, schema, permission or deadline is added.

## Operator contract

After independently stopping the old processes, inspect the existing private
host database and select its exact recorded job digest, owner and row revision:

```text
ferroc --allow-dir <absolute-root> --no-transfers fleet-inventory --db <absolute-existing-host.db> --root <absolute-root> --recovery-draft <64-ASCII-hex-job-digest> --expected-owner <uuid> --expected-revision <positive-revision> --max-prefix-bytes 67108864
```

`--recovery-draft`, `--expected-owner` and `--expected-revision` are required
together; `--max-prefix-bytes` is optional only with that selection. Its default
is64MiB and hard cap1GiB. A zero budget can observe only a persisted zero prefix.
Without these flags the original inventory output shape remains unchanged.

The operation takes the same existing native database fence, then reads the
selected retained named-stage prefix from the original filesystem object. It
rechecks the row revision/owner/phase/job, allocation, original parent and object
identity before each64KiB block and after the final read; only the recorded
checkpoint prefix is hashed. Unverified tail length is reported separately.
Both Runtime allowed directories and this command's declared `--root` scope
must contain the selected destination and stage.

The new pre-takeover reader accepts only exact `Transferring`/`Interrupted`
retained precommit rows. Anonymous stages, missing checkpoints, migrated
historical origins, seal/intent/receipt history, current-fence owner, stale
selectors, bad objects/parents and mismatching bytes are refused. The older
post-takeover `inspect_retained_checkpoint` retains its `Interrupted` and current
recovered-owner restrictions. The write/publish `allocation::parent` and
`published_parent` still refuse when transfers are disabled; a separate narrow
pure path observation is used only by the new local reader.

`recoveryDraft.authority=false`, `observationScope=localRetainedReadSequence`,
`snapshot=false`, `processStoppedAuthority=false`, `newGrantIssued=false` and
`sourceLineageChecked=false` are explicit. The observation includes `oldJob`,
`checkpoint`, `observedOwner`, `observedRevision` and `retainedLength`. Owner UUID
and fence possession are selectors/exclusivity, not evidence that an OS process
exited. DTO serialization is descriptive; deserialization is deliberately absent
and a compile-fail test enforces that boundary.

The draft does not write metadata ownership, revision, phase, checkpoint,
schema or allocation debt; it cannot restore a File/lease/ticket/receiver.
New source/target JobSpec/grant/pins/endpoints/profile/time approvals and BOTH
fresh recovery proofs remain independent requirements. Original-object and
checkpoint checks repeat at the actual recovery admission. It does not choose
a source lineage/generation or remove the fixed300s route/link boundary.
Observation remains a read sequence, not immutable bytes or a power-loss claim.

## Current-source evidence

Evidence root: `artifacts/3dv0-main-development/local-recovery-draft-v1/`.
Exact build-input archive `4fc17755880bbbbc369f31bffa86e097e742fa996d823690be419e6b1096efb6`
contains359 inputs/201 Rust-Cargo inputs. Six Rust files differ from the preceding
qualified baseline. Equal file counts do not mean equal source bytes. Later
report-only documentation edits are recorded separately in the final ledger.

- Linux serial all-features/all-targets:17 actual Cargo test images,968 passed,
  0 failed,26 ignored; main library906/0/25. No filters in this full run. Exact
  per-image enumeration/executed-name checks are independently reconstructed.
- Linux directed retained21/0, inventory6/0 and receiver42/0 are subsets of the
  full run, not additional unique tests. Doctests6+95, default gate1/0 and CI13/13
  are listed separately. Fmt/diff/strict all-target clippy passed.
- Explicit `x86_64-pc-windows-msvc` test build and all-target check exit0. New PE
  SHA`49de96a2dc5ae64e9c43ad618c2bce79aa0088c20c6a11e3b77def4e168f06d5`
  really ran on cap00: retained19/0/1ignored, inventory6/0, receiver42/0,
  total67 passed/1ignored. Whole-image enumeration is1044; this is directed,
  not full Windows. An additional exact case supplied actual PID/MainModule
  path+SHA readback; it is already within67 and is not added again.
- GNU2.17 stock ELF
  `d0b66dbf6d9a575287f6c6a6a76504d9b4aa2dba69cf6cda66f2c13f5913a4f8`
  passed canonical ABI inspection and fixed-digest rootless Podman actual
  glibc2.17 MCP initialize/list25/write/read. The original Docker missing-socket
  refusal and actual Zig deprecated-linker-optimization1 warning are retained;
  this is not Docker CI, an old-kernel test or a warning-free/tag build.
- `stock-v2/run-128m-v2`:128MiB, same host/DB/loopback relay, three explicit OAuth
  MCP recovery generations with4/8/12MiB prefixes. Each round independently
  confirms old process exit, invokes three wrong-owner/revision/root refusals
  and one valid local draft, then uses that CLI output in the existing locally
  approved setup. Three before-SQL files,12 after-SQL files and three before/
  after stage byte-pairs allow independent whole-row/schema/prefix/tail/debt
  reconstruction. Every draft preserves one full128MiB allocation/slot. Final
  dual source/target receipt+SQL+fileSHA equality, schema13/four rows/three
  historical origins/one Completed, zero live debt and15 matching process
  images/all children stopped are verified.
- Independent audit v3 plus1 positive/20 separately classified negative controls
  pass; every negative checks its expected rejection reason, not just failure.
  Original evidence hashes are unchanged. Real `/proc/*/exe` enumeration checks
  the stock image is absent; process cleanup is not an empty-set assertion.

## Retained failures and boundaries

`directed-v1` preserved20/1 and6/1, the same CLI case selected in both groups,
with original failed ELF. The new reader initially reused transfer-gated parent
validation and rejected `--no-transfers`; v2 separates only the read observation
and explicitly tests both existing write guards still reject. Precise module
filters remove duplicate counting.

Stock-v1 succeeded in live assertions but lacked independently stored per-call
SQL before/after originals; it remains assertion-level evidence, not retroactive
raw proof. V2 uses the same product ELF, new identities/root and saved originals.
The first independent auditor omitted Cargo's standard `unittests` label and
was rejected, not silently counted. A pre-run doctest forecast7+94 was corrected
to actual6+95 with its old bytes saved. Posterior-v1 failed its relocated positive
because the GNU manifest was omitted; it never qualified a negative-control
result. V2 corrects that fixture and targets an actual Rust manifest line.
Tool parameter/anchor/TypeScript rejections are separately classified and do
not become product runs or overwrite any rejected round. The first sealing
ledger sampled its own still-open `seal-v1.log`; final SHA readback correctly
rejected that manifest. Its ledger/logs remain unchanged as rejected sealing
evidence. The accepted `final-v2/acceptance.json` excludes active sealing streams
and is checked only after those streams close; product/audit results remain
separately bound to unchanged raw bytes.

Parent R2/R3 remains open: producing and independently reapproving a fresh next
JobSpec/grant, source-lineage selection, bounded automatic reconnect/retry,
remote authenticated target-history/final-ACK reconciliation, GUI/two-host/TLS
recovery and production qualification are not supplied by this local draft.
Earlier Windows full/native and optimized-release reports qualify only their
own archived pre-draft source, not this changed source. No tag, commit, push,
signature, new service or active-agent replacement occurred.
