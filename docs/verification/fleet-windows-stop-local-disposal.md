# Native Windows target cooperative stop and separate local disposal — #80

**Verified bounded fresh no-clobber workflow:** 3dv0 native Linux source/relay → CAP00 native Windows target over an isolated SSH loopback forward, followed by independently approved target-local disposal of a test-created received stage. This adds live acceptance to the existing241-input code; no Rust/Cargo change, commit, push, tag or production service replacement.

## Artifacts and operating conditions

Source optimized stock ELF: `b7b8cba5353365b0c7e46fa88aaacf182545706cc5688ab35883961cc3892ae2`. Target optimized CLI PE: `586abfd5f31fa3b6137582214ace3e87946c5304a7e79dc0ab717ff8be5c9036`. Both map to241 Rust/Cargo inputs, manifest `6e8b489f9ea331a6ad80d6c2f5fcd4f9cbb77c5d87ebef319af69ec5fc6bbf22`. The Windows PE was built with Linux Rust1.100 xwin for explicit x86_64-pc-windows-msvc, then executed natively on CAP00 (Windows10.0.28000, NTFS E:). This is not a native Windows compiler or full new Windows regression claim.

Windows target uses CurrentUser DPAPI identity, explicit peer pin and endpoint, and one-current-user FullControl DACL. Both role configurations independently approve the same job/session/grant; source enables local MCP and each side chooses its local cooperativeCancel setting. SourceTaskDb stays outside the target inventory domain. Actual Windows process HANDLE captures bind PID, FILETIME creation generation, loaded PE path and hash; Linux processes bind /proc executable, startTicks and ELF hash.

A test-only TCP forwarder temporarily holds the first masked target coverage ACK(kind4), preserving raw WebSocket bytes and hash. Actual TCP control first verified the hold/release and following STATUS ordering, and thread drain. The controller requests MCPcancel, then releases the original frame; the target process remains running. No undocumented process suspension or product wire/ciphertext change. The stage's original object is read with native CreateFile/GetFileInformationByHandle/ReadFile after actual target exit, independently binding VolumeSerial+FileIndex to SQLallocation.file_id.

## Three successful scenarios

| Scenario | Observed behavior |
| --- | --- |
|1MiB normal control (`complete-control-v1`) |Source authenticated receipt, target event, MCP and SQL receipt all match; target bytes/SHA match source; zero debt |
|32MiB cooperative stop and local disposal (`stop-dispose-v2`) |Target received262144B; source Interrupted plus retained peerStop; target CancelRequested and33554432B+1slot debt, no target/receipt. Separate local approval then disposes the original262144B stage and reaches schema14/Cancelled/zero debt |
|32MiB target defaultfalse (`target-default-v3`) |Source Interrupted with no peerStop. Actual stage262144B, SQLreceived0, targetTransferring and full32MiB+slot debt; no target/receipt or disposal |

SQLreceived0 in the default case is expected grouped progress behavior: persistent progress updates every4MiB for large files and is not a coverage proof. The explicit cooperative stop atomically records current in-memory coverage, so its262144B matches stage length. Neither count is used as permission to delete.

## Separate local disposal approval

The controller stops its actual target agent and independently reads the same original stage HANDLE, its full contentSHA/length, owner, revision and jobdigest. These reviewed values become an explicit **target-local test-data abandonment approval**, never derived from the source bearer token or remote Cancel.

1. `--discard-received-stage` with a wrongSHA is refused specifically with `discard content SHA-256 differs from explicit approval`. Complete SQL rows and original FileID/length/SHA remain unchanged; full debt remains.
2. Correct current length/SHA with exact original FileID, stopped owner/revision and jobdigest succeeds through the existing schema14 durable disposal intent. The same original allocation/content binding remains in history; received262144 remains historical, the live stage is removed, phaseCancelled, byte/slot debt0, no receipt.
3. Replaying that approval is refused with `no live disposal stage`; final SQL remains unchanged.

The command uses `--no-transfers` and the existing local maintenance path. Its `remoteCleanupConfirmed` staysfalse and `physicalBytesReclaimed` staysnull. Source's earlier authenticated stop/history remains independent; no new remote cleanup ACK or persisted live peerStop is manufactured. WrongFile, wrongSHA, falsecleanup, wrongdigest, receivedrollback, falsereceipt, remainingdebt, missingintent, remote/physicalcleanup claims, persistedliveproof and DATAACK-delivered forgeries are all rejected by the evidence checker (12 controls).

## Original evidence and cleanup

796 sealed controller originals include10 separate host archives for3 successful cases and2 retained rejected fixture rounds. Original stopped DBs/WALs, before/after consistent SQLite snapshots, stage bytes, nativeHANDLE metadata, DACL observations, realCLI invocation/output, dual session events and process exit records are included. Independent canonical JobSpec encoding binds SQLdigest, sourcehistory and authenticated peer observations. Source files remain unchanged. Controller audit passed and3dv0 repeated the entire audit/counterexamples against fresh extraction with identical results; hashes were re-read after logs closed.

Private Windows role roots, identity keys, device credentials and private environment files are excluded from exports. Only the explicitly approved `stop-dispose-v2` stage was deleted. Rejected/default stage files and their full debt remain. Every test native process, helper worker, proxy thread and SSH forward exited; ten controller proxy/backend ports and five source relay ports became reusable. CAP00 had no Ferroc process before or after; 3dv0's existingPID7948, startTicks122248, imagepath and SHA stayed unchanged. Test target exit uses native TerminateProcess(1); Linux source/relay use fixtureSIGTERM(-15), not natural-exit evidence.

Evidence root: `artifacts/3dv0-main-development/windows-cancel80-v1/`. Final controller archive `3b7c59c769b2a6f9ae68d3b1c12dd7253c772f55695577d7d954e71c4d8cad4a`; manifest `6093386eb73e79f2599979cfd4fe487023372b8807cab056a658344445155436`; original acceptance `c3968bf67acd15c9fb37219717490cfd146a152e8cd5956bb67b3b872bbac114`.

## Retained rejected evidence

- `stop-dispose-v1`: transfer stopped correctly, but helper compared `\\?\E:\...` with `E:\...` directly and falsely rejected containment before any disposal command. Readonly diagnostic confirmed same SQL/object; v2 normalizes only extended local-drive spelling after samefile verification. The v1 residual is preserved.
- `target-default-v2`: helper incorrectly required physical stage length equal grouped SQLreceived. Corrected default negative requires0≤recorded≤actual<jobsize while keeping full-debt/no-receipt/no-peerstop assertions; cooperative positive still requires exact current count. No product progress logic changed.
- The v2 runner executed controller-v2.py but its metadata hashed controller.py. Original receipt remains unchanged, with an explicit erratum linking actual argv and preserved v2 script hash `6d2aaadabf6c99066d672407ae38810f5c5ee130049db2ac67d469f6fc719dac`. The erroneous field is not used as source proof. Later runner hashes actual argv script.
- Sealv1 treated target-originals.tar.gz filename as a private directory and omitted five archives; refused before creating a package. Sealv2 included its still-open stdout; post-close comparison detected that one changed file. Both rejected recipes/records remain. Sealv3 excludes its active output and seals after prior logs close; all10 host archives are required. Product tests were not rerun for sealing corrections.

Final joint ledger `acceptance.json` SHA-256: `66658660890469c077ac6b63a06096888f3d7b99f2bc56fe8ecd956f2edbac58`.

This does not qualify native Windows source, publicTLS/GUI, recovery/checkpoint cancellation, migrated/sealed/committed stage disposal, crash/power-loss/physical space reclamation, remote cleanup acknowledgement or a release. Those remain distinct; defaultfalse and all original authority boundaries stay intact.
