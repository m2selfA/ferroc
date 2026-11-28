# Certificate-validating public TLS MCP restart recovery

Verified2026-11-19, `tls-mcp-recovery-v1`, a verification-only continuation on
exact205 Rust/Cargo hashes and GNU217 CLI
`fabb719800694bc02ba9c754125b9dd6541470b4b8dccccfea156c28d19401e8`.
No product code, protocol, default feature, trust store, clock, deadline,
production service or release/tag configuration was changed.

## Actual three-host data route

- Source:3dv0 native Linux7.2.9-1-MANJARO, own identity/setup/source journal.
- Target:delta Linux6.18.33.1 under WSL2, own identity/setup/host database.
- Relay:tecs VM-0-12-rockylinux, isolated stock relay on127.0.0.1:3212.
- Public front:`https://brc.tecs.ltd:8444`, peer IP134.175.154.64. Both peers use
  direct certificate-validating HTTPS/WSS and the real fleet DATA route. SSH is
  control/evidence collection only; no-L/-R/-N data forwarders are created.

TLS terminates on the tecs Caddy front. Fleet AEAD between peers remains a
separate end-to-end record property; this is not direct peer-to-peer TLS or QUIC.
Windows runs the fixture controller and is not a native Windows transfer peer.

Actual default-CA/SNI probes on all three hosts select the existing Let's Encrypt
YE1 certificate forbrc.tecs.ltd, DER SHA
`3686f5f5c2ae8132ff4b4a21bbf381a5cb714a8109e978434c4b0d2095252509`,
valid2026-11-09 through2027-02-07. Wrong hostname and empty CA-store tests reject
on each host (six live trust controls), plus12 fixture-boundary controls pass.
Each size repeats its own host probes. Actual stock pairing/endpoint CLI args
use the public HTTPS URL, `--no-proxy` and no extra CA/insecure option.

The32MiB final generation additionally maps candidate PID/start ticks/executable
SHA to its own/proc socket inodes: source and target each hold two ESTABLISHED
TCP sockets directly to134.175.154.64:8444. This is process-level network
observation, not a claim of hardware attestation or per-packet accounting.

## Production Caddy was not reloaded

Official Caddy reverse_proxy documentation says configuration reload normally
closes WebSockets. The original fetched text/URL/time is retained under
`sources/`; unavailable rendered-citation support is not evidence. The test
therefore reuses installed Caddy2.11.7 and the existing local certificate/key
paths in a **separate bounded foreground test process**, not a new service.
Private key bytes are never copied, exported, printed or read by the agent;
only Caddy itself loads the local files.

Test config has admin disabled, persistence disabled, automatic HTTPS/ACME
disabled, h1/h2 only, only port8444, and isolated XDG config/data directories.
Installed `caddy adapt/validate` verifies these exact settings before live use.
An owner-guarded watchdog waits900s, then sends TERM with10s exit grace before
KILL if needed; startup image verification has its own5s bound. The raw field
`hardLifetimeSeconds=900` is preserved as a producer-label erratum, not treated
as an exact hard-real-time lifetime guarantee. The accepted instancePID1104752
is explicitly stopped early after the ladder and exits0. The preliminary
H3-default instance is stopped before any pairing and remains a separate record.

Before/after checks preserve production CaddyPID1803800/start ticks/image,
CaddyfileSHA`938c81ddf13034c0c45bc20092150cf33e4365c0e3fc6864b2653a944bdede98`,
and live admin-config SHA
`e4a025de88ee61748dc2c771b0830f0e7f7e298a4a0a2a04ebe4e3d90609e9fc`.
Production8441/health stays200; its relayPID3492291 remains the originalc7f0
image. Test8444 and3212 are both free afterwards. No production-config restore
write is needed because the production files/runtime configuration never change.

## Actual size ladder and persistent facts

| Payload | Actual recovery prefixes | Last source payload encoded | Result |
| --- | --- | --- | --- |
|16MiB|4/8/12MiB|4MiB|Three recovery generations complete|
|32MiB|4/8/12MiB|20MiB|Three recovery generations complete|

Each size has fresh isolated roots/identities and15 actual stock CLI process
images:five source,five target,five relay. Initial target is SIGSTOP/SIGKILLed,
then two further interruptions occur. Every old target is confirmed stopped,
all generations use the same original target dev/inode, and new jobs/sessions/
authorizations/epochs are distinct. First generation is explicit bootstrap;
generations2/3 actually use source-local history selection and target-local
original-object proposal CLI output. Source/target independently installed
local test-operator configs and actual BOTH proofs are still required.

Current MCP, authenticated source `peerReportedCompleted`, target
`targetSettledLocally`, raw target SQLite receipt/jobDigest and actual fileSHA
match field by field. Target schema13 has four rows/three migration origins/one
Completed; final live debt0bytes/0slots and final private file0600 are observed.
Source schema2 recovery history is Interrupted/Interrupted/PeerReportedCompleted.
Source query rows and target query rows remain unchanged during preparation;
six wrong target owner/revision controls per size refuse without mutation.

Each actual proposal's job/grant/condition is independently re-encoded by Node:
six proposals/eighteen canonical messages pass. This unsigned proposal check
is not a signature or operational approval. The encoded4/20MiB values are
logical payload counters, not wire traffic. About153s/185s whole-harness time
includes pairing, OAuth/config installation and three restarts; no steady-state
bandwidth or capacity claim is inferred.

The measured source/target wall-clock spread remains about150s. Explicit new
300000ms job windows leave about145s at the faster peer. No clock shim, NTP
accuracy claim, peer-time import or budget extension is used. Each peer installs
its own existing explicitly selected local clock authority. Every recovery is
an explicitly approved new job, not extension of the old fixed deadline.

## Independent original audit and failure hygiene

`audit-tls-v1.py` reconstructs results from separate source/target/relay archives,
raw SQLite files, original stage copies, actual process/exits/config/pair args,
MCP, public trust probes, socket observations and Node outputs. It also checks
owned Caddy configuration/lifetime/exit and production no-change/health receipts.
Its relocated positive and34 reason-matched counterfactual negatives pass;
these are not34 live fault injections. Public Caddy log entries are inspected
for sensitive header export, and all three host/controller logs are scanned
against generated wrapping/admin/device/OAuth secret values. Identity/home/
private-env and relay authentication databases are not exported.

Original rejected observations remain distinct, never reclassified:

- tecs has no root-scope ferroc-relay unit and its user bus is unavailable;
  this is not taken as proof the running3492291 relay was inactive.
- First Fabric bare fetch ref and web citation capability failed; official body
  fetches succeeded and are archived. Early unbound source markers were withdrawn.
- tecs SFTP metadata verification reported failure/not-found although actual
  remote stat/SHA proved exact bytes. No blind re-upload: standard SFTP using
  the same authenticated alias and byte checks retrieves the evidence. An
  unsupported local sftp-T option was rejected before any transfer, then fixed
  according to its actual usage.
- Preflight-v1 JSON failed on a tecs shell EXIT message. `exec python3` plus
  per-connection no-X11/no-agent-forwarding fixes the envelope without relaxing
  strict JSON or changing shell/SSH global configuration.
- Copying a terminal read as source polluted a baseline script with that EXIT
  line; SyntaxError and contaminated file are retained. The fixed script is
  copied from actual local tecs file bytes, not terminal output.
- An extra unprivileged read of root-owned/proc Caddyexe was denied after the
  test had stopped. The original authorized root watchdog already revalidated
  exact PIDs/config; public systemctl/API/health independently confirm the
  public state. No safety/permission block is bypassed.

No live DATA round failed in this ladder; preflight/tool rejections are still
preserved. Global/proc checks show no owned candidate, helper or TLS watchdog on
any host. Original agentPIDs7948/596607/3492291 retain theirc7f0 images. Production
Caddy remains active and unchanged; controller created no drive mapping or
SSH data tunnel. Temporary private test roots/evidence remain for provenance.

## Evidence and remaining limits

Evidence:`artifacts/3dv0-main-development/tls-mcp-recovery-v1/` with final-v1
acceptance and post-close original-file SHA readback. The preceding205-source
db5c and SSH-only687542 archives remain immutable; exact source hashes bind
this same binary, but those previous full test counts are not relabeled as a
new native full run or WSL2 qualification.

This closes the bounded public-TLS explicit MCP recovery subset. Parent#88
still needs native Windows peer/GUI and remaining failure/scale matrices;
R2/R3 still lack dynamic fresh bilateral approval, automatic reconnect/retry,
and authenticated remote target-history/final-ACK reconciliation. No commit,
push, tag, signing or production deployment is performed.
