# Native Windows bounded NTFS storage exhaustion (#89)

Three stock CLI cases passed on cap00 with the unchanged226-product-input candidate. This completes the Windows DATA allocation-exhaustion portion of #89; it is not physical-media damage, host-volume exhaustion, power-loss or every possible late-writeback failure qualification.

## Isolated volume and privileges

Actual stock PE SHA `af5e1031f105ac415612b2226b043595759a36bd400ff29f8fac9ec6e7eef8c3`; original build mapping `operator-target-ui78-v1`,226-input manifest SHA `4cd0e071def5929c6006182433be4c61f05ff0029837b5c775c5c25d6ce775f5`. The current canonical Rust/Cargo files match that manifest. No product source was changed or rebuilt during these cases.

The operator explicitly authorized launching UAC and approved it. Administrator scope was restricted to one new fixed128MiB VHD (134218240-byte host image including footer), NTFS initialization, attachment and detachment. The original script requires the same user, fresh RAW/non-system/non-boot disk, exact image association and capacity, no disk number from the pre-test baseline, and a stable unique ID. It never selects an existing physical disk by a hard-coded number. Follow-ups only reattach the exact hashed original test image and check its disk/volume identity; no reformatting occurs.

All actual relay/source/target processes run under the ordinary non-elevated user and CurrentUser DPAPI. Source files, identity stores and hostDB are outside the small volume. Test targets inherit the private sink directory's single-user DACL. The volume is `\\?\Volume{0af06589-0000-0000-0000-010000000000}\`, label FERROC89_7B2A, NTFS usable capacity133099520 bytes. Native GetVolumeInformation/GetVolumeNameForVolumeMountPoint/GetDiskFreeSpaceEx revalidate identity and capacity before every filler chunk. No sparse/compressed filler is accepted.

The ample-space case uses1MiB. Each negative case writes a new16MiB job after the fixture has left about8MiB available on the private test filesystem. That is actual target-volume allocation exhaustion, not a quota refusal or mocked error. At failure free space is12288 bytes and target stderr reports `There is not enough space on the disk. (os error 112)`.

## Observed cases

| Case | Actual file result | Historical target state after stopping agents |
|---|---|---|
| Ample1MiB create | Source/target complete events, SQL receipt and actual target bytes/SHA agree | schema9 Completed, no live stage,0 bytes/0 slots |
|16MiB create, about8MiB free|Actual Windows error112 after8MiB stage; no target file and no source/target completion event|schema4 Transferring, no receipt,16777216 bytes +1slot debt|
|16MiB replace, about8MiB free|Same error112 and8MiB stage; existing1MiB target's bytes/SHA/FileIndex unchanged|schema4 Transferring, no receipt,16777216 bytes +1slot debt|

Control receipt `b0789bcc-aec6-414a-a67c-80f580406e81`; payload SHA `631b84027d6b9e52b539c4e8373622d23032dfadc64d60af87339c9037e4f769`. Source identity/SHA are checked before and after each case. Original process HANDLEs bind image path/SHA, PID and creation FILETIME. Actual target/stage VolumeSerial+FileIndex match SQL target/settlement or live allocation objects. The replacement grant carries the independently observed old-target SHA; no fallback create or overwrite is authorized.

Workers and relay are deliberately terminated after observations to release fences; their cleanup exit codes are not natural-shutdown acceptance. Actual `fleet-inventory --no-transfers` then confirms full or zero live debt. Each raw mainDB plus WAL/SHM, when present, is retained. Read-only replay of copies of the complete original DB view on both Windows and Linux agrees row-for-row with the logical SQLite snapshot and passes integrity_check. No immutable-read shortcut discards WAL.

Only the fixture-owned filler is truncated after original-object and volume identity checks. Stage files, old targets and Journal debt are untouched. Finally the administrator detaches by the exact VHD image path, and the ordinary observer independently confirms Attached=false, no visible test volume, no recorded test processes or relay listeners, and unchanged pre-existing disk identities/sizes/partition styles. The image and private role roots remain in pinned managed local storage; they are not exported or automatically deleted.

## Retained rejected rounds

1. Original DiskPart log and actual134218240-byte image showed successful creation, but PowerShell Start-Process returned ExitCode=null. The script rejected before attaching/formatting. The original missing exit is never backfilled. Later retained-HANDLE controls independently verified0/7/23 native and managed exit codes. Attempt2 reused only the exact hashed unattached image.
2. Attempt2 created the NTFS volume, but Python's local `http` function shadowed `http.cookiejar` before pairing. Only relay started; no source/target DATA ran. The fixture was fixed with an explicit CookieJar import and scope/opener control. All processes were cleaned and the VHD detached.
3. Attempt3 completed target1MiB, but the live observer parsed an incomplete source JSON line. Closed logs later have equal receipts; the original round still remains rejected. Attempt4 consumes only newline-terminated records.195 partial-prefix controls wait; complete LF/CRLF records succeed, while malformed complete JSON still rejects.

All original failures and their cleanup receipts remain separate. Attempt4 is the counted successful matrix; prior partial/control executions do not inflate its three cases.

## Evidence and scope closeout

Root: `artifacts/3dv0-main-development/windows-capacity89-v1/`; controller copy `E:/inter/Desktop/WIP/2026/10/25/ferroc-windows-capacity89-20261128`. Acceptance SHA `18f3f9ebf8f637d86b617f40f5ad1820de7d872d3fba8898ac6c3b1fa75936ae` (`controller/attempt-4/acceptance.json`). **229 closed originals** were rehashed, and the full audit plus17 counterfactual evidence rejections replayed identically on3dv0. Guards and parser/exit controls are separate from the three product cases. Private homes, credentials, DPAPI identities and VHD are excluded as whole trees.

The original #89 completion standard was preserved in the2026-11-28 TODO reorganization plan and is copied verbatim to `original-todo89.json`. It requires real restricted-storage exhaustion and correct state/debt/receipt behavior for existing DATA/sync/intent/publication/receipt-SQL and local cancel/disconnect paths. It does not require physically damaging disks, power-loss proof or every conceivable fault ordering.

Original-contract review now binds five distinct evidence blocks: Linux DATA ENOSPC168 files, selected SQL-full461, stock cancellation279, FUSE selected sync-fault277, and this Windows229. All **1414 stored file entries** rehashed unchanged, with each block's distinct topology/fixture/native boundaries retained (`original-contract-closeout.json`). This count is an original-file ledger, not unique test count or new combined full-regression qualification. #89 closes within that original bounded preview contract. Physical-device damage, power loss and uncontrolled late-writeback remain explicitly unverified deployment risks, not silently passed results or newly added prerequisites. New remote cancel acknowledgement/cleanup remains #80; current-source full verification and package risk review remain #86.

Microsoft sources inspected: [Mount-DiskImage administrator requirement](https://learn.microsoft.com/en-us/powershell/module/storage/mount-diskimage?view=windowsserver2025-ps), [MSFT_DiskImage properties](https://learn.microsoft.com/en-us/windows-hardware/drivers/storage/msft-diskimage), [Initialize-Disk](https://learn.microsoft.com/en-us/powershell/module/storage/initialize-disk?view=windowsserver2025-ps), and [attach vdisk](https://learn.microsoft.com/en-us/windows-server/administration/windows-commands/attach-vdisk). Script guards, actual volume observations and authoritative receipts determine success; command availability alone never established privilege or acceptance.
