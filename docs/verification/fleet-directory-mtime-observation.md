# Directory mtime observation (#83)

## Available now

The read-only `fleet-dir scan` path accepts `--include-directory-mtime`. For paginated `directory_scan`, the operator can set `limits.includeDirectoryMtime: true` on an approved alias; the request cannot enable it. Non-root directories are sampled from the original directory handle during traversal and emitted as `directoryWithMtime` with a signed Unix nanosecond `mtimeNs`. The observed directory must still pass the ordinary identity, names and stability checks. Excluded subtrees are not opened for timestamps. The scan remains a read sequence, not a snapshot or write approval.

Default observations are byte-compatible at the entry level: `directory` still has no timestamp, and false is omitted in the scan descriptor. An importer requires the descriptor and every directory entry to agree and rehashes entries including the optional time. Both directory variants have the same kind for parent checks and checksum planning; directory time does not trigger a copy. File timestamps retain their original field and semantics.

## Evidence

- Linux: 70 distinct library tests (71 executions, one fixture ignored) and six CLI integration tests. Native alias observations matched the actual mtime and rejected request-side profile injection, descriptor/profile mismatch in both directions, and a changed time with the original digest. The previous and new CLI emitted identical default manifest entries on a real tree; explicitly enabling mtime exported two directory observations and left the excluded subtree out. Three terminal stream hashes were independently recalculated.
- Windows NTFS: 40 native passes, two existing fixtures ignored. The native PE and Windows groups were checked against raw exit and member records. Strict Clippy, default build, explicit MSVC check with warnings denied, formatting, and reverse apply passed. The v1 MSVC unused-import warning and two incorrect CLI audit attempts were kept separate from the passing results; the latter were checked again from the same original streams.
- Exact 272 Rust/Cargo input manifest: `f26b093be63c9b1c191fa510db4fcaa875918b134857d380ea21b6b01f0b21eb`; reversible nine-file patch. Managed baseline `backup-d522b067-9241-476c-a330-f87318f8bda4`, archive SHA-256 `bc83de9344b614c1e79ffec9507c9461a52de926ffef07d13d400d1232be9861`, read back before applying. Ledger: `artifacts/3dv0-main-development/directory-mtime-observation83-v1/integration-272.json`.

## Separate writer feasibility probes

These are fixture-only experiments; the stock product does not set directory times. On XFS, a directory FD could set and read back the selected time after its final child creation. The early timestamp was overwritten by creating a child. A Linux directory FD remained attached to the moved original while the replacement path had a different object ID; a final writer must still revalidate the path and scope before and after IO.

On NTFS, `ReOpenFile` on the directory fixture failed with OS error 5. In the separately instrumented probe, the original no-delete-share anchor stayed live, and an attribute-only handle opened against the guarded name matched its volume serial and file index. Exact set/readback passed with that handle and persisted after closing it; an attempted rename while the anchor lived failed with OS error 32. This does not qualify product ACLs, arbitrary filesystems, remote durability, or resistance to same-user external modification. The native compiler observation timeout produced no executable or run receipt; the actual controls used separately hashed MSVC cross-built PEs. Initial failure and instrumented control originals remain separate.

#83 remains open for catalog policy, target-local post-child application and stock verification. The target outcome must report directory metadata separately from file receipts. No full regression, commit, release, or production deployment was run.