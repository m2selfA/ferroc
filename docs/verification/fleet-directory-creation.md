# Planned directory creation (#83, native component)

`ApprovedDirectory::create_planned_directories` consumes an existing local target approval for the exact checksum review. It requires a separate caller-supplied directory limit (hard cap 4096). The approval itself is still read-only. Execution selects only `EnsureDirectory` entries from the reviewed observations, checks target exclusions, paths, current absence and known parents, then creates in ancestor-first order under the Runtime registry and filesystem gate. No file bytes, grant, route, journal, or slot accounting are changed.

The Windows path reuses private DACL creation and retained directory handles. The Linux path reuses private `mkdirat` and checked parent FDs. Exact-leaf mode checks the immediate parent's object identity, refuses to create missing unplanned ancestors, and never treats an existing leaf as a successful creation. A newly created object's identity is observed after creation; the observation is not atomic with OS name creation and does not defend against arbitrary same-user external writers. Linux directory FDs do not deny rename. Cancellation/failure creates no rollback entitlement and can leave already created directories. No parent-directory durability or whole-tree atomicity is asserted.

## Evidence

- Linux: 14 distinct native cases (3 new creation, 10 existing parent operations, 1 existing endpoint rejection). The nested empty tree, exact exclusion, existing target-only content, zero DB writes, wrong role/plan, count, cancel and collision cases passed. An earlier v1 test compile failed on module paths; no tests ran in v1.
- Windows: 11 distinct native cases (3 new creation, 7 prior parent cases, 1 endpoint rejection), loaded-PE identity captured before execution. Strict Clippy, default all-target check, explicit MSVC target check, format and reverse patch checks passed.
- Integrated 269 Rust/Cargo inputs, manifest SHA-256 `c38aefea77e6e8c7f9101bc6e248149bf7f8aa38a398a3107d464cd2590b8f95`; reversible five-file patch. Managed pre-integration 267-input recovery point `backup-a3ff00aa-5b2b-4d4c-8954-77ffc0e14c88` was re-read. Evidence: `artifacts/3dv0-main-development/directory-metadata83-v1/integration-269.json`, `linux-originals.sha256`, `windows-originals.sha256`.

## Historical scope

This report covers the local library increment only. At this input freeze the catalog and stock endpoint still rejected missing directories. The subsequent explicit stock path is covered by [the stock creation report](fleet-directory-stock-creation.md). File and directory mtime are not applied. The next mtime increment must qualify set/readback on the original file object, explicitly choose exact versus bounded round-trip precision, and preserve the existing SHA and pre-image gates. No full regression, release or deployment was run.
