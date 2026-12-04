# Fleet directory creation in stock apply (#83)

## Approval and execution

The `fleet-dir draft` options file can explicitly set `createMissingDirectories: true`. The catalog binds the setting and both observations; `fleet-dir review` lists `plannedDirectories`. With the field omitted or false, the old existing-parent restriction remains; omitting the serialized default preserves the original catalog digest. The target confirmation file must independently set `maxDirectories` to a sufficient count (hard limit 4096). The source cannot grant this permission. No new network message, writable route, grant type, or SQLite schema is added.

Start the target with its existing `--fleet-directory-target` and `--fleet-setup` flags. The target checks its reobserved tree, its setup identity/peer/profile, relay origin, and the confirmed time window before local creation. It uses the exact approved list, parents first, with the native private directory constructors. Activation rechecks the newly created parent objects before handing a nested file to the normal DATA, SHA-256, pre-image, and receipt path. A collision or changed object is rejected; directories already created can remain after an error. No rollback, deletion, ACL mirroring, or directory durability is promised.

The target writes `fleet directory target prepared locally: N directories` before networking. A directory-only run needs no relay connection and produces no file receipts or target journal rows. The source NDJSON reports `plannedDirectories` and `targetDirectoryPreparationObserved: false`; its `settled` count covers files only. A source `complete` report cannot attest target directory creation.

## Evidence

- Linux: 28 distinct tests passed, including the two explicitly run CLI fixtures. Two other CLI fixtures remained unrun. Real stock target/source with a passive observer completed two nested empty directories without a relay connection or change to target database bytes. A separate source/target/relay stock run created two parents and transferred a 131,073-byte nested file, with both completion events, the target SQLite receipt, matching file bytes, and zero live bytes or slots. Missing and insufficient limits caused no creation. A native counterexample substituted a prepared parent and the file was rejected before setup or DB writes.
- The new and archived old CLI accepted the same real 65-file catalog with the same ID and original fields; the new summary only added an empty `plannedDirectories` list. Compatibility tests also reject a directory-bearing artifact with its opt-in removed, even when the catalog digest is recalculated.
- Windows: 26 native passes and one external-CLI fixture not run, observed on the same-input PE. This is not a Windows stock end-to-end probe. Linux strict Clippy, default build, explicit MSVC check and formatting passed. The first passing Linux candidate is kept separate from the final candidate, which added the substitution check and clearer source status.

Integrated 13 files, exact 269 Rust/Cargo input manifest `3446c2d51e21ccc6f40fc9dccedf65c2aace9e573fa4bd67a348fee43a3cf5ec`. Reverse patch and source readback passed. The prior 269-input recovery point is `backup-f3c36a63-5f47-448a-a3ab-9e4a9d46890f`. Evidence root: `artifacts/3dv0-main-development/directory-stock-metadata83-v1/` (`integration-stockdirs.json`, `linux-originals.sha256`, `windows-originals.sha256`).

#83 remains open for file mtime set/readback and explicit precision negotiation. No full regression, Windows stock transfer, public TLS, release, or deployment is claimed.