# Selected stock filesystem synchronization failures (#89)

Five Linux stock cases passed against the unchanged226-input product CLI `7a73df18844b990edb1c701e6868758d8d2c45d97024efbcdd983e1531f47b41`. Each case uses independent relay/source/target CLI processes, fresh pairing/identities/grant, a1MiB deterministic source and private named stage. Only the target stage/target filesystem is a temporary FUSE mount; hostDB is on the ordinary filesystem. No product code, deadline or assertion was relaxed.

## Injection mechanism and positive qualification

The installed libfuse3.18.3 headers and exact version's official `example/passthrough.c`/`passthrough_helpers.h` were inspected. Initial direct/raw-source reads failed; the same tagged source was obtained through the user-permitted ghfast mirror and preserved verbatim with URL and SHA. The base example is insufficient as a durability oracle: its fsync callback is a success stub and its rename callback refuses flags.

The derived test-only executable confines path mapping to one private backing directory, maps both rename operands, uses actual `renameat2` flags, and calls real backing `fdatasync`/`fsync` for control operations. It rejects symlink creation. Its single-threaded callback logs the retained backing FD's device/inode/size, data-versus-full sync, selected injection, elapsed monotonic time and actual returned errno. Injection is restricted to named stage sync after the backing file reaches1MiB; zero-length allocation/checkpoint syncs remain real and successful. FUSE propagates the negative errno through the kernel to the actual unmodified stock target syscall. This is **user-space filesystem fault injection, not a physical disk failure, kernel block-device injection or NTFS equivalent**. It is not a general FUSE filesystem qualification.

Five separate fixture-only controls first proved real backing bytes, successful backing sync calls, EIO returned by fdatasync versus fsync as selected,500ms delay, and RENAME_NOREPLACE occupied-target rejection plus successful no-clobber rename. Every mount was unmounted and daemon exited0 before product cases.

## Actual stock outcomes

The Linux fresh named-stage entry explicitly selects retainedCheckpointBytes=1GiB and linuxAnonymousStage=false. This enables schema12 without confusing the anonymous O_TMPFILE path with FUSE support. Initial persisted zero-prefix checkpoint is historical; this round is not restart/resume acceptance.

| Case | Observed synchronization | SQL and file outcome |
|---|---|---|
| Ordinary control | Actual backing data/full syncs succeed | schema12 Completed; source/target/SQL receipt parity; target bytes/SHA;0 bytes/0 slots |
| Data-sync EIO | First full1MiB fdatasync callback returns errno5 | DATA seal present; Transferring; no intent; no target/receipt; full1MiB+1slot and complete stage bytes |
| Full-sync EIO | Data-sync succeeds; full1MiB fsync before publication marker returns errno5 | Committing with intent; no target/receipt; full1MiB+1slot and complete stage bytes |
| Delayed EIO | Full1MiB fdatasync waits500ms then errno5 | Same pre-intent sealed Transferring state; no target/receipt; full1MiB+1slot |
| Matching delay success | Full1MiB fdatasync waits500ms then actually calls backing sync successfully | Completed, complete dual receipt/SQL/SHA equality and zero debt |

The recorded delayed error callback took500101704ns; matching delayed successful callback534251257ns. These are callback observations, not throughput measurements or a bound on cancellation latency. No existing5s transport or300s job budget was changed. Target stderr records actual `Input/output error (os error 5)` in the three negative cases. No source or target completion event exists in those cases. Both successful cases report their own complete receipts; they are distinct jobs, not a replayed receipt.

Agents/relay were deliberately stopped after observing each outcome to release fences. Those are controlled fixture cleanup exits, not graceful stock shutdown qualification. Actual read-only fleet-inventory then confirmed full debt or zero debt as appropriate. The stage bytes, mounted-device/inode observations and actual SQL allocation binding agree. A complete logical SQLite snapshot plus raw main/WAL/SHM (when present) was preserved; integrity_check and before/after logical rows match. No database was filled or SQL failure injected in this matrix.

## Evidence audit

Root: `artifacts/3dv0-main-development/fleet-fsync89-v1/`. Acceptance SHA:

`2d77120d466931ec65f2d383ef8e88a9d0384bbb846ee75e9474d2edd90b0225`

The independent audit re-encodes JobSpec digests, reads actual SQLite snapshots, checks original enter/exit sync pairs and injected errno/delay, process-image mappings, receipts or their absence, source/target/stage byte hashes, debt and cleanup. It rejects27 counterfactual evidence controls. **267 closed originals** were SHA-verified and replayed identically on the Windows controller; the five fixture syscall controls and five product cases are separate counts. Product source remains226 exact inputs. FUSE daemons exit0, unmount commands exit0, and final native mountinfo contains no owned mounts; all recorded stock/FUSE processes are gone.

The original upstream fsync stub was not executed as product-positive evidence. Prior network/credential/proxy read failures and optional-path read errors remain records; no driver, login, proxy default, service or production mount was changed.

## Remaining scope

This FUSE report qualifies only selected data/full synchronization failure propagation and500ms delayed synchronization through the real Linux stock path. The later [native Windows NTFS capacity acceptance](windows-fleet-capacity.md) supplies independent Windows DATA-full evidence; it is not inherited from FUSE. #147 is separately complete. #89 now closes against its preserved original bounded restricted-storage/local-failure contract. Physical-device damage, power loss, uncontrolled late-writeback and untested schedules remain explicitly unverified deployment risks for #86 review, not successful tests or an added requirement to damage hardware.
