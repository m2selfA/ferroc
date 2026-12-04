# Directory database partition boundary (#90)

## Disjoint stock scopes

On 3dv0 XFS, the unchanged 272-input stock CLI (`d353c52f...8de57`) ran twice over loopback using the same fixture peer identities. Each run used its own catalog, local confirmations, explicitly scoped target root, and private database in a separate directory. Partition A published 3 bytes, and partition B published 131073 bytes. Each database contains only its own completed job; both authenticated source receipts match the target events, SQLite receipts, and SHA-256 of the published bytes. A's complete database file and all SQL columns were unchanged after B settled. This tests independently scoped operation at two files, not automatic assignment or capacity at scale.

## Overlapping scope, no transfer attempted

The two controls created real local reservations, without DATA, in private fixture databases. With a visible named stage, the original database reported a complete inventory but still refused resume because it retained a 3-byte and one-slot obligation. Another database observing the same destination scope found `UnknownStage`, so its inventory was incomplete and it also refused resume. The original named file and the debt remained intact.

For an anonymous reservation, the original database reported `anonymousStageUnobservable` and refused resume with the same full obligation. The alternate database's inventory was complete and reported zero debt because it had no original row and there was no named object to find. No resume, admission, or publication was attempted on that overlapping anonymous scope. The original database's rows and obligation were unchanged in both controls. This verifies an inventory visibility gap, not a network write or a cross-database transfer outcome.

`FleetHost::inventory` supplies the active policy roots to the fenced inventory read. The journal supplies rows from that one database (`src/fleet/journal.rs:788`); anonymous obligations are accounted for from those rows (`src/fleet/inventory.rs:279`). A complete inventory in a different database therefore cannot establish that a previously assigned scope is debt-free. Do not substitute a fresh database for an established scope on the strength of that result. Before automating partition assignment, require explicit persistent local association between approved target scope and original database identity; reject overlap, scope or database substitutions, and unproven historical ownership. Retain normal per-database debt gates.

## Evidence

The isolated test harness changed no product Rust/Cargo input. The original run exited 101 after its two independent stock transfers: the fixture retained a closed `FleetHost` and correctly hit the Runtime's single live attachment rule. The corrected fixture explicitly dropped that owner, ran both stock cases again and passed 1/0 with both local observations. The independent auditor checked both catalogs, both canonical job digests, both source and target receipts, nine SQLite snapshots and original file bytes, and rejected four counterfactuals. The 147 sealed files passed SHA-256 readback. Twelve child processes across both runs exited, loopback ports rebound, and the existing agent remained present.

Acceptance: `artifacts/3dv0-main-development/directory-shard90-v1/acceptance-v1.json`, SHA-256 `73fde3826f16f48b1c9df55f1da390667292b60d14ba14c06eb93d5ee4794987`. Same-database 128/129 acceptance remains separate in `fleet-directory-stock-capacity.md`. No cross-host run, aggregate admission service, 100000-file execution, production data, deployment, or new product behavior is claimed.
