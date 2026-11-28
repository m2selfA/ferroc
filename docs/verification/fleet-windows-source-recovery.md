# Native Windows source: explicit MCP retained recovery over TLS

Verified2026-11-19, `windows-source-mcp-recovery-v1`. This is a bounded native
**Windows SOURCE** result, not Windows receiver, GUI, full Windows regression,
automatic reconnect, dynamic authorization, remote ACK reconciliation or release.
No Rust product/protocol/default/deadline code was changed.

## Exact heterogeneous binaries and build

All205 Rust/Cargo hashes equal the preceding db5c/fff4 source archive. A new
isolated `cargo xwin build --locked --target x86_64-pc-windows-msvc --release
--features gui,fleet-core --bin ferroc --bin ferroc-gui` exits0. Cargo JSON maps
the actual optimized non-test PE executables; the build takes about2m09s.

- Native source CLI:`43ba5ded1ef81b4066171da28a00653feffcc55fbdabdee606254be6d0b4bbd7`,
  16271360bytes,PE32+AMD64,console subsystem3.
- GUI companion:`2a4450551847e33b7d8828d56b654231a2acc5296db20edc159414c1d1e360bc`,
  15125504bytes,PE32+AMD64,GUI subsystem2. This is build/static evidence only;
  the GUI companion is never launched or used as a transfer peer here.
- Linux target and relay retain the exact205-source GNU217 CLI
  `fabb719800694bc02ba9c754125b9dd6541470b4b8dccccfea156c28d19401e8`.

Each PE has exactly9 resources:seven ICONs whose bytes equal source ICO payloads,
one GROUP_ICON matching the source directory structure, and504-byte VERSIONINFO.
The static resource audit and PE header checks are independent of the live result.
WindowsPE and LinuxELF hashes are explicitly separate per role; a uniform single
binary hash is invalid for this matrix.

## Actual hosts, native identity and approvals

Source iscap00 native Windows kernel10.0.28000. Target isdelta WSL2 Linux;
isolated relay istecs Rocky Linux. Windows boot observation is explicitly
`Win32_OperatingSystem.LastBootUpTime`, not a fabricated Linux boot GUID.
Windows process creation is actual GetProcessTimes FILETIME100ns. The fixture
queries each source PID through QueryFullProcessImageNameW, validates its actual
loaded PE path/SHA and creation generation, then uses the same held process
HANDLE for an owned TerminateProcess request. It never calls this SIGKILL.
The source worker has a finite450s wait budget and emits original exit receipts.

Native smoke really executes the new PE:25 default tools, no automatically
mounted four fleet tools; DPAPI-default identity init and a new CLI process
reopen return the same public key. A deliberately wrong creation generation
cannot terminate the owned test process; that process remains live until a
correct handle/path/SHA/generation stop. Five fixture-negative controls pass.
This own temporary smoke relay is separate from the15-image live-run counts.

The new Windows test root and two accepted source journals are independently
checked to have one current-SID access ACE with inherited private permissions.
Children use ordinary inheritance; no `mkdir(mode=0700)` Windows special case.
Source local config explicitly selects `windowsCurrentUser` and source identity
CLI has no supplied-wrapping-key override. Linux peers generate their own local
wrapping keys. DPAPI identities/ephemerals remain local; no plaintext key,
identity directory, credentials file or private environment file is exported.

Each role's exact local test-operator config, real setup ephemeral, identity/pin/
endpoint/role-path/time checks, BOTH recovery proofs, route ticket and lease are
still required. This does not turn proposal/history metadata into authorization.

## Successful native-source ladder

| Payload | Actual selected prefixes | Final source payload encoded | Result |
| --- | --- | --- | --- |
|16MiB,newv2 roots|4/8/12MiB|4MiB|Three recovery generations complete|
|32MiB,new roots|4/8/12MiB|20MiB|Three recovery generations complete|

Each accepted case has15 actual CLI images:five native Windows source,five
Linux target,five Linux relay. Initial and two subsequent Linux target stops
use observed SIGSTOP/SIGKILL and preserve the same original targetdev/inode.
Old native source owners also exit with native worker receipts before new
source processes start. Every new job/session/authorization/epoch is distinct.
First recovery generation is explicit bootstrap; source-local Windows CLI
actually chooses generations2/3 and target-local Linux CLI generates each
unsigned proposal. Whole source/target SQL/schema remain unchanged during
selection/draft queries; six wrong-owner/revision reads per size are refused.

Current MCP, native source authenticated peer completion, target local event,
raw target SQLite receipt/jobDigest and actual published fileSHA agree field by
field. Target schema13 has four rows,three migration origins,one Completed,
0600 final file and0byte/0slot live debt. Source native fenced schema2 recovery
history ends Interrupted/Interrupted/PeerReportedCompleted; old queued task
history is not reconstructed as a current worker or remote target observation.

The4/20MiB encoded counters exclude the checkpoint and are not wire traffic.
About131s/185s whole-controller runtimes include pairing, OAuth, config install,
three restarts and audit control queries, not steady-state bandwidth.
Source/target wall-clock spread is about89.5s; explicit unchanged300000ms new-job
windows leave about205s at the faster peer. No time shim, clock adjustment,
peer-time trust import or deadline extension occurs. Relay clock/route TTL and
new-job lifetime remain distinct; no old authorization is renewed or resurrected.

## Public TLS and production isolation

All product control/DATA uses certificate-validating publicHTTPS/WSS through
`brc.tecs.ltd:8444`/134.175.154.64; SSH is control/evidence collection only.
Default CA/SNI probes on Windows and two Linux hosts pass; wrong host and empty
CA-store refuse on each (six live trust controls, separate from eight Linux
helper guards and five native helper guards). No insecure or extra-CA option is
installed. Source/target actual startup reports direct mode/zero extra CAs.

In the32MiB last generation, Windows Get-NetTCPConnection raw output plus
native PID/FILETIME/image maps two ESTABLISHED source sockets to public8444;
Linux target/proc inode mapping independently sees its control/DATA sockets.
These are process-level observations, not per-packet or hardware attestation.
Node independently reconstructs six actual proposal job/grant/condition contracts
(eighteen canonical messages), including the real Windows source path strings.
Unsigned-candidate re-encoding is not itself a signature or local approval.

Installed Caddy2.11.7 and its existing local certificate/key are reused only in
an isolated foreground test process. Admin/persistence/automaticHTTPS are off,
protocols areh1/h2, only8444 is listened, and XDG directories are private test
paths. A900s watchdog wait plus10s TERM grace (separate startup check) is a
finite fixture safeguard, not an exact hard-real-time900s lifetime guarantee.
Accepted testPID1119879 is stopped early and exits0. No persistent service,
production reload, certificate-key copy/export or trust-store change is made.

Production CaddyPID1803800,relayPID3492291c7f0,Caddyfile SHA938c81dd...bdede98,
and live API SHAe4a025de...609e9fc remain unchanged;8441/health remains200.
After stop8444/3212 are free. Global native Windows candidate/worker count is0;
all Linux own candidate/helper/TLS counts are0. Original3dv0/delta/tecs agent
images/PIDs7948/596607/3492291 remainc7f0. Only the new Windows root DACL is set;
no registry, system DACL, clock, service or production binary is changed.

## Original failures and independent final audit

The original16MiB v1 physically completes, but its old uniform
`binarySha256=fabb` summary cannot describe a Windows43ba source plus Linuxfabb
peers. Its original logs/SQL/images/status remain unchanged, and its aggregate
qualification is rejected. A fresh16MiB v2 run with explicit per-role hashes is
executed and accepted. The old live round is not retrospectively relabeled as a
product failure or accepted by changing its saved summary.

The first audit also retains the same obsolete single-hash output despite
correct per-image checks. Its original exit0/46 negative controls are preserved
as a superseded summary version. Final core/auditv2 explicitly requires Windows
source/Linux target/relay SHA mapping and forbids a single aggregate hash;
original audit and all46 reason-matched counterfactuals are rerun. Only finalv2
counts qualify, not92 controls by adding the superseded run.

A reused post-cleanup helper contains a historical103 root-proc-read-denied
annotation. That text is retained but is not claimed as a new104 observation.
Fresh `production-after-current.json` explicitly records the actual current
public systemctl/API/health checks and already-authorized root watcher results.
No permission rejection is bypassed. No product/source assertion, time budget
or protocol is relaxed to accommodate these fixture/auditor corrections.

Final `audit-native-v2.py` rebuilds the result from separate raw archives,
actual loaded images/creation times/DPAPI configs/ACLs/stop receipts,original
stage copies,raw SQLite,MCP/TLS/socket/Node and Cargo/resource proofs. A relocated
positive plus46 reason-matched counterfactual negatives pass; they are not46
live fault injections. Audit is replayed separately on Windows and Linux before
sealing. Secret scans cover controller and host logs. Local Windows actor roots
are explicitly excluded from export; only whitelisted logs/config descriptions/
job receipts/source journal archives and static build evidence are packaged.

Evidence:`artifacts/3dv0-main-development/windows-source-mcp-recovery-v1/`.
Final-v1 ledger requires post-close SHA readback. Prior fff4 TLS/db5c205-source
qualification remains an immutable separate archive; earlier full Windows or
Linux test counts are not relabeled as this optimized PE's full qualification.
No commit/push/tag/signing/deployment is performed. Windows TARGET and GUI
restart-resume, larger/failure matrices,dynamic approval,automatic reconnect
and authenticated remote target-history/final-ACK reconciliation remain open.
