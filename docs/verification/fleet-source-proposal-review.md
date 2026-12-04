# Source-side review of a next recovery proposal (#77)

On 2026-12-01 the four-file source-review increment was integrated into the
3dv0 development worktree. The earlier explicitly approved MCP recovery entry
is unchanged.

## Operator use

With the existing source task DB and explicit lineage, pass the unsigned
`nextRecoveryProposal` object produced by the target's `fleet-inventory
--propose-next` as `fleet-source-history --db <absolute-source-db>
--lineage-id <uuid> --proposal <absolute-json>`. This input is exclusive with the
existing `--selection` input. The new input has a 256 KiB limit; the existing
selection limit stays at 32 KiB. Both paths are read-only and native-fenced.

The command reconstructs the source round's job, grant and recovery condition.
It requires the exact current source history head and the next generation.
A passing `checkedSourceProposal` describes only the reviewed source round.
It does not approve any role, validate the target's local file, consume a
generation, start DATA, or reconnect. The target and relay review their own
inputs. A missing source lineage still requires explicit first-generation
bootstrap. Historical ACK status remains unknown.

## Evidence

- Linux: 7 proposal and 4 source-history tests on the same ELF; strict Clippy,
  formatting, and actual fleet CLI construction passed. The first Cargo
  filter selected zero tests and remains a rejected verification invocation.
- Windows: the explicitly targeted MSVC PE ran the same 7+4 cases natively on
  cap00. SHA-256: `530ef5fe36f17b19259ad559e23f9c8c1dfb0ee39ac2cb9f58ca979ee927443c`.
- The real test creates a target proposal from native stage readback, checks it
  against a real source SQLite history, rejects stale generation, wrong
  lineage, role/digest substitutions and fake authority, and compares both
  states without mutation.
- After integration all 287 archived input files matched the candidate. The
  forward/reverse four-file patch and format checks passed. The managed prior
  source archive is `backup-53ffa644-3e48-41eb-809b-59e4c1706ef3`.

Raw outputs are at
`artifacts/3dv0-main-development/recovery-proposal-source-check-v1/`.
This is not full native regression, automatic role reapproval, bounded DATA
reconnect, release qualification, or deployment evidence.
