# Human GUI lifecycle and target approval acceptance — 2026-11-28

**#24 completed within the bounded scope below.** The user performed the native clicks and tray actions; the assistant prepared isolated fixtures and made read-only observations. No CUA/shell/controller input bypass was used. Earlier CUA session-generation refusals remain rejected tool evidence and were not repaired or reclassified.

## Candidate and scope

- Actual GUI SHA: `04c3bc3e176a52517cf45bc692b1bfcfadb4e54093ff3496a54fdc041a677f74`.
- CLI companion SHA: `af5e1031f105ac415612b2226b043595759a36bd400ff29f8fac9ec6e7eef8c3`.
- Build mapping: `artifacts/3dv0-main-development/operator-target-ui78-v1/`, explicit `x86_64-pc-windows-msvc`, optimized `gui,fleet-core`, original build/runner exit0. Its226 Rust/Cargo input hashes still match the current product. Product code was not modified in this acceptance.
- Cap00 interactive Windows session, one host. Two separate GUI processes were used: an unconfigured lifecycle instance and a fresh target-approval instance. Private homes, paired credentials and DPAPI identity stores were excluded as whole trees from exported evidence.

This is human UI acceptance plus one independent-process local transfer. It is not two-host manual workflow, manual source-GUI approval, authenticated HTTP-RPC rejection during pause, an in-flight shutdown/drain probe, power-loss durability or a new complete release regression.

## Human lifecycle actions

The original process was PID668716 / creation FILETIME `134403283792788994`, with isolated HTTP port55974. User confirmations, screenshots, read-only process/listener checks and an independent EnumWindows observer agree:

| Operator action | Observed result |
|---|---|
| Pause HTTP | UI states paused new requests; Resume HTTP button; original process and listener retained |
| Resume HTTP | UI returns listening; Pause HTTP button; same process/listener |
| Title-bar close | Main window disappears from native enumeration; resident process/listener persist; user sees tray icon |
| Tray Show Main Window | A new HWND is created in the same original process; same HTTP address/listener |
| Stop Agent | GUI remains visible; HTTP listener absent; UI says not started |
| Start Agent | Same original process binds55974 again; UI says listening |
| Tray Exit | User confirms tray exit; original retained HANDLE observes natural exit0; process/window/listener absent |

These seven are manually performed idle lifecycle steps, not seven unit tests. The pause step verifies actual displayed state and retained listener; it does not claim an authenticated RPC rejection probe that was not performed. No clipboard/password retrieval was needed.

## Human target confirmation and actual file transfer

A fresh isolated relay and DPAPI identities were provisioned using existing interfaces. `fleet-operator-draft --request` generated the two review cards, local relay approval and exact job description. The target GUI loaded an unrelated bootstrap round; that unmatched placeholder later failed locally, with its log retained. It was not the transfer authority. The source round and relay route were explicitly configured by the fixture.

The operator pasted the generated target-card path, reviewed its target role,131073-byte no-clobber paths and hash, then clicked Approve Local Role within the normal review interval. The actual target session logged exactly one native activation for round `bf407a46-c9ba-4895-9610-4e17ab8bda59`. At activation the destination was absent and the source process had not been started. Only then did the controller start the preapproved stock source.

- Actual target GUI PID63556 / FILETIME `134403295475951216`; source PID409916 / FILETIME `134403297609131261`; relay PID68012. Actual loaded image paths/SHA were read from native process HANDLEs.
- Source authenticated event and GUI target local event contain the same complete receipt: `5d33244e-24e0-463a-8622-6797da9ad097`, size131073, SHA `dd84db969f4ff2abb79c8c2fbc06e8d8e02c46d6481c958e057f7ad7a24c58a7`, parent durability Unsupported.
- Independent JobSpec re-encoding yields digest `b795e05785bf91351f81964d353ae45aad4ac446fb8a6afa3bf7cec8b97ada31`, matching both events and the actual SQLite row.
- Target SQL schema9/Completed, no live stage, full receipt equality. The real post-exit inventory reports complete/no findings,0 bytes and0 slots.
- Actual source/target bytes and saved byte copies match. The target's read-only HANDLE identity `win-52c99ad5-1efd000000314812` matches both SQL target observation and settlement-origin identity; one link,131073 bytes.
- The operator clicked the target window's Exit. The original process HANDLE reports natural exit0. Target GUI port52600 and relay port52577 were absent afterward, as was earlier port55974.

The approval card is a local approval/TargetArmed observation. Its displayed text is not a live transfer-completion indicator; completion above is established by actual events, SQL and bytes. The source and relay remained running after successful transfer and were deliberately stopped by the fixture through their original handles (exit1). Those cleanup exits are not normal service-shutdown qualification and do not alter the independently verified source receipt or target GUI exit0.

## Evidence and audit

Root: `artifacts/3dv0-main-development/gui-manual24-v1/` (controller copy `E:/inter/Desktop/WIP/2026/10/25/ferroc-manual24-20261128`). Acceptance SHA:

`eb71218c0f4ac3b6d41e9e22762b3adbb179f9bdbf48929b78242dc5e676a667`

The closed-log manifest rehashed **80 original files** without differences; manifest SHA `ee36689a571e82bca8b619a1df7337b97c975e4ee602e37dbee4c33ca21ed82c`. The seal and manifest themselves are additional files, not included in that80 count. The audit passed on cap00 and replayed identically on3dv0, including eight counterfactual evidence rejections: forced lifecycle exit, wrong GUI PID, source started before activation, non-completed SQL row, different source receipt, live debt, forced target GUI stop and wrong job digest. These are audit controls, not extra native interaction cases.

Screenshots were inspected during the session; the script verifies their preserved bytes and supporting state records, not independent OCR. A logical complete SQLite snapshot is labeled as such, and raw DB/WAL/SHM were also retained. Old rejected tool rounds and failed fixture attempts stay in their own roots. No production service, permissions, driver/plugin trust, tag, commit or push changed.

## Remaining work

#78 retains the practical independent two-host approval/handoff workflow; this local source was preapproved by the fixture. #86 retains current-source complete release qualification. #89 retains its separately documented storage/device failure scopes. None of these are implicitly closed by #24, and the CUA automation transport issue remains unresolved even though legitimate manual operation completed this task.
