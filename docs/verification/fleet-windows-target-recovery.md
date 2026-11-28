# Native Windows TARGET: explicit MCP retained recovery over public TLS

Verified2026-11-19, `windows-target-mcp-recovery-v1`, same205 Rust/Cargo bytes
as c9a8/db5c. No product code/protocol/default/clock/trust/300s budget change.
This adds the native Windows TARGET direction; GUI, full Windows regression,
automatic reconnect, dynamic approval and remote ACK reconciliation remain open.

## Actual roles and reuse boundary

- Source3dv0 native Linux uses qualified GNU217fabb7198...9401e8 and its own
  encrypted local identity/source journal.
- Targetcap00 native Windows kernel10.0.28000/NTFS uses exact MSVC CLI
  `43ba5ded1ef81b4066171da28a00653feffcc55fbdabdee606254be6d0b4bbd7`,
  CurrentUserDPAPI/nativeOwnerFence/privatehostDB/namedstage/publication.
- Isolated relaytecs uses the same Linuxfabb ELF. Public CA/SNI HTTPS/WSS/DATA
  goes throughbrc.tecs.ltd:8444/public134.175.154.64. SSH is control/evidence only.

The PE is reused, not rebuilt: c9a8's explicitMSVC/releasegui,fleet-core build,
PE32+AMD64/console3 and9-resource/sourceICO byte checks keep their original
static provenance. Actual new target process PID/creationFILETIME/loadedPE SHA
are recorded separately. GUI companion2a445055...1e360bc is static evidence only,
never launched here. No whole-binary or single-hash PE/ELF ambiguity is allowed.

## Native interruption contract — no suspend emulation

The fixture does not use SIGSTOP, NtSuspendProcess, DebugActiveProcess or a claim
that all Windows threads were atomically suspended. It polls a committed
Transferring row/checkpoint only as a lower-bound trigger. It then:

1. Opens the original namedstage as GENERIC_READ/share7/OPEN_EXISTING with
   no-reparse checks; GetFileType and GetFileInformationByHandle require a
   regular single-link disk file and retain its actual HANDLE.
2. Rechecks target process creation FILETIME/loadedPE path/SHA on an owned
   process HANDLE, calls TerminateProcess(1) and WaitForSingleObject. The native
   worker's original exit receipt confirms the actual old process ended.
3. Only after exit, re-reads the current same-DB row/checkpoint. It must still be
   Transferring, have no receipt/target, and meet the trigger/minimum prefix.
   If publication won, the fixture rejects; it never calls Completed interrupted.
4. Reads actual full stage/prefix through the same original READHANDLE, checks
   prefix SHA against the current post-stop checkpoint, records VolumeSerial
   and64-bitFileIndex, and saves original full stage bytes plus exact row.

The stage can contain an unverified tail beyond the checkpoint. Fullstage length
is never treated as coverage, and the pre-stop row is not substituted for the
post-stop observation. There is no new product raw-File API or authority from
metadata. The native ID is encoded independently and must equal the Journal
allocation's exact `win-<volume>-<fileIndex>` original file_id. Final published
file ID must remain that same object. These bounded reads do not claim global
immutability against outside writers, mmap, ID reuse after deletion or power loss.

Before live use, actual NTFS handle/path-substitution/empty-file/ReadFile prefix
and full-copy/readonly SQLite tests pass. After renaming the open test file and
creating a same-path substitute, the original HANDLE still returns the original
bytes/ID. Six post-stop predicate refusals coverCompleted,receipt,rollback,
missing checkpoint,wrongjob and duplicate rows. These are fixture units, not
product receiver tests. Native PE/DPAPI init-reopen/25defaulttools/creation-
generation refusal+correctownedstop and five helper guards also pass.

## Actual successful ladder

| Payload | Accepted post-stop recovery prefixes | Last source payload encoded |
| --- | --- | --- |
|16MiB,v1 fresh roots|4/8/12MiB|4MiB|
|32MiB,v2 fresh roots|4/8/12MiB|20MiB|

Both accepted cases use SendFileNoClobber; replacement recovery/directory apply
is not exercised. They use independent identities/roots and15 principal stock CLI
images each (five per role). Original target owners are force-terminated using
the exact native contract above; old Linux source exits are separately labeled
SIGKILL. Every generation has a new job/session/authorization/epoch/owner while
retaining the same original Windows stage object. First recovery is explicit
bootstrap, source-only Linux CLI actually chooses generations2/3, and Windows
local CLI produces each unsigned next proposal. Each role's exact local config,
real setup ephemeral/BOTH proofs/pin/path/time checks and route ticket remain
required; history/proposal is not approval.

Current MCP,source authenticated peer completion,target local completion,
archived raw native SQLite receipt/jobDigest and actual fileSHA match field by
field. Full published target bytes16/32MiB are additionally copied through a
native HANDLE after process exit and independently rehashed from the archive.
Target metadata schema13 has four rows/three migration origins/one Completed,
0byte/0slot live debt. Source schema2 history ends Interrupted/Interrupted/
PeerReportedCompleted. Source/target query schema+rows remain unchanged; six
wrong-owner/revision local draft controls per size refuse before takeover.

Default CA/SNI probes on all three hosts pass; wronghostname/emptyCA refuse on
each (six actual trust controls), plus eight Linux helper guards.32MiB final
source/proc and target raw Get-NetTCPConnection each map two ESTABLISHED sockets
to public8444 and the exact owned PID/creation generation/image. Independent
Node reconstructs six actual job/grant/condition proposals (eighteen canonical
messages), including Windows destination strings. This is unsigned-contract
re-encoding, not new signatures or operational consent.

The4/20MiB counters are encoded payload, not network traffic. About115/182s
whole-case times include pairing/OAuth/config install/three restarts; they are
not steady-state bandwidth. Source/target clock spread remains about60s, with
roughly234s at the faster side of a new300000ms job window. No clock shim,
NTP claim, peer-time trust import or deadline relaxation is used. Data is bounded
synthetic payload, not production/EMPIAR-scale or full failure-matrix evidence.

## Isolated infrastructure and preserved rejected observations

Installed Caddy/localcertificate paths are reused only in a private foreground
test processPID1135806, admin/persist/autoHTTPS off,h1/h2only,separateXDG paths.
Its watchdog waits900s plus10s TERM grace/separate startup bound, not an exact
hard-real-time900s lifetime. It is stopped early with exit0; no daemon/service,
production reload or certificate-key copy/export occurs. ProductionCaddy1803800,
relay3492291c7f0,CaddyfileSHA938c...bdede98/liveAPIe4a...609e9fc stay unchanged;
8441health200 and free8444/3212 are verified. Global native/Linux own candidates,
helpers/TLS are0; original7948/596607/3492291 images remainc7f0.

The new Windows root/hostDB/final files pass seven exact single-current-SID ACL
checks. Ordinary child inheritance is used, not Windows mkdir0700's special
three-ACE behavior. Only new private-root DACLs are set; no systemDACL/registry/
trust store/clock/service change. DPAPI homes,device credentials andprivate env
are excluded as whole target-role roots from export; only explicit logs/config
descriptions/job receipts/source/target journals/stage/finalbyte archives enter
the evidence package. Caddy/controller/host secret-value/header checks apply.

Original records retained without overwriting or reclassification:

- First source-code search used obsolete paths; no-source output is not counted
  as test evidence. Actual definitions are then inspected before implementation.
-32MiB v1 fails before TLS pairing/DATA on tecs port-probe EADDRINUSE. At later
  inspection there is no listener and both binds succeed; original socket state
  was not captured, so its exact cause stays **unproven**.
- A separate controlled TCP experiment really observesTIME-WAIT, default bind
  refusal andSO_REUSEADDRsuccess, while both probes still refuse a real active
  LISTEN. Only the Linux fixture probe is changed; new32MiB v2 roots rerun the
  whole flow. This mechanism control is not retrospective proof of v1's cause.
- A source-document write mistakenly targets the active tecs host using a3dv0
  path and is denied. It is not retried with elevation; source is saved only
  after selecting the intended authorized3dv0 target.
- First16MiB auditor fails before reading originals because common extraction
  omittedloadbytes. The originalAttributeError/exit1 is retained; newcommonv2/
  corev2 and original-data audit rerun without weakening any condition.

## Independent audit and final scope

`audit-target-v1.py`/`audit-target-core-v2.py` reconstruct both accepted cases
from separately downloaded source/target/relay archives and native full-byte
backups. It checks post-stop order,originalFileIndex==Journalallocation ID,
currentcheckpointSHA,native process exits,DPAPI/ACLs,SQL/MCP/events,Node,public
sockets,production no-change and preserved rejected states. Independent Windows
and Linux replays and a relocated positive plus45 reason-matched counterfactual
negatives must pass before sealing. These are not45 live fault injections.

Evidence:`artifacts/3dv0-main-development/windows-target-mcp-recovery-v1/`;
final-v1 requires log-close/post-close original-file SHA readback. Original c9a8
1182-file source-direction qualification remains immutable and separate. Same
205 source reuse does not create a new full Windows/Linux regression result.

Together with104, native Windows source and target directions now each have
bounded16/32MiB explicit publicTLS/MCP multi-generation evidence. It does not
close GUI/manual tray,fullcurrentWindows,0/1-byte/scale/additional failure
matrices,dynamicapproval,automatic reconnect,reconciliation/remoteACK,tag or
production qualification. No commit/push/tag/deployment occurs.
