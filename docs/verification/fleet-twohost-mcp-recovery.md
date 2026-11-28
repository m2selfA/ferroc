# Explicit MCP recovery across two OS hosts

Verified2026-11-19, `twohost-mcp-recovery-v1`. This is a verification-only
increment on the exact205 Rust/Cargo input hashes qualified by the preceding
`source-recovery-selection-v1` db5ce2a8...08220be7d archive. No Rust product,
protocol, default feature, deadline or service configuration changes were made.

## Actual topology and authority

Source and temporary stock relay run on3dv0, native Manjaro kernel7.2.9-1.
Target runs ondelta, Linux under WSL2 kernel6.18.33.1. Their different boot IDs,
actual SSH aliases, process PIDs/start ticks and executable hashes are recorded.
This proves two OS-host execution, not independent physical hardware or remote
attestation. Windows is the fixture controller, not a Windows PE transfer peer.

The controller's finite owned OpenSSH-L and-R forwarders join each host's
loopback endpoint. Product URLs stay `http://127.0.0.1:<test-port>`. This is a
controller-forwarded SSH topology, **not non-loopback TLS, direct QUIC or NAT
qualification**. Direct3dv0→delta name resolution failed before testing; the
original read-only probe255 is retained. No DNS, host-key policy, proxy default,
clock, production listener, firewall or persistent service was changed.

Each host generates its own private wrapping key locally and opens its own
identity store. Only public identity/pin/device descriptions cross the fixture.
Test-operator scripts explicitly install local source/target and relay configs;
this is not human real-time consent, dynamic grant approval or an additional
approval DTO. Actual stock setup rechecks identity/pin/endpoint/role path/profile/
local time and uses each peer's own ephemeral/signatures, BOTH recovery proofs
and the existing one-time route/lease/pump path.

Measured wall clocks differ by about149.8s. No shim or time adjustment is used.
The operator's explicit common300000ms new-job interval leaves about145s on
the faster host. Each side samples its own existing system-clock authority;
this is not measured NTP accuracy or imported peer time. Every recovery uses a
fresh job/session/authorization/epoch, not extension of the old deadline.

## Successful size ladder

| Actual payload | Recovery prefixes | Last source payload encoded | Result |
| --- | --- | --- | --- |
|32MiB|4/8/12MiB|20MiB|Three recovery generations, complete|
|128MiB|4/8/12MiB|116MiB|Three recovery generations, complete|

Each size uses fresh isolated roots and identities,15 actual principal CLI
images, one initial target SIGSTOP→SIGKILL and two further interruptions. Old
PID/image cessation and same original target dev/inode are checked. Generation1
is explicit bootstrap; generations2/3 really use source-only history CLI output.
Target-local original-object draft and unsigned next proposal run ondelta.
Source history/schema and target query rows remain unchanged during preparation;
six wrong target owner/revision queries per size are refused before handoff.

Both authenticated source and target completion events, current MCP task,
archived raw target SQLite receipt, complete job digest and actual target SHA
match field by field. Target metadata schema13 has four rows, three migration
origins and one Completed; live allocation debt is0bytes/0slots. The final
private target is0600 and retains the original stage inode. Source raw schema2
history ends Interrupted/Interrupted/PeerReportedCompleted. Historical states
are not reconstructed as current tasks or remote ACK query results.

The20/116MiB counters are encoded source payload, not wire traffic. The overall
fixture runtimes (about80s/137s) include pairing, local approval installation,
three restarts and control traffic; they are not steady-state throughput.
Independent Node reconstructs the actual six proposal job/grant/condition byte
contracts (18canonical messages). This unsigned-proposal check does not create
signatures. Separate source/target logs prove actual stock resume admissions.

## Live changed-prefix refusal

An additional fresh16MiB case captures4MiB, stops the original owner, generates
its new target proposal, then flips byte0 of that same stopped stage without
changing size/dev/inode. The real signed setup/route path is entered. Target
reports exactly `recovery prefix mismatch`; current MCP reports
`failed/workerFailed`, no peer observation and no remote cleanup confirmation.
Source recovery history separately records `interrupted`.

Owner/revision/phase takeover is already committed. It is not rolled back:
the same original row remains Interrupted with a different owner and higher
revision, no receipt and no published target. Full16MiB plus one slot is still
owed. The retained actual post-refusal stage equals the interference snapshot;
pre/post bytes differ only at byte0, and its4MiB hash no longer matches the
persisted checkpoint. Actual pre/post stage copies, raw SQL and inventory are
independently read back. This is a refusal result, not a completed transfer or
permission to release debt.

## Independent audit and rejected evidence

`audit-twohost-v1.py` reconstructs both positive runs from controller originals
and separately downloaded source/target archives: actual jobs/exits, boot IDs,
raw CLI/configs, frozen stage copies, raw SQLite, MCP, Node results and receipts.
Its relocated positive plus24 reason-matched counterfactual negatives pass.
`audit-prefix-v2.py` independently verifies the live refusal and its nine process
images; a second positive plus8 counterfactual negatives pass. These32
counterfactuals are auditor tests, not32 live fault injections.

All following original failures remain separate and are never relabeled passed:

- First32MiB v1: fixture read device credentials immediately after approval,
  before persistence; no DATA started. v2 adds the existing bounded25s wait.
-32MiB v2: generic SQL snapshot used ORDER BY1,2 on a one-column meta table;
  only fresh checkpoint was captured. Actual-column sorting fixes the fixture.
- SQL unit v3: assertions passed but Windows teardown failed because Python's
  SQLite context manager does not close its connection. Explicit closing in
  v4 passes the whole unit and actual rejected crash-DB readback before retry.
- Prefix v5: fixture incorrectly expected `--once` to exit after a transfer.
  Actual CLI means fail on first disconnect. The90s observation round stays
  rejected; positive cases already used explicit owned stops.
- Prefix v6: fixture confused task Failed/WorkerFailed with recovery history
  Interrupted, timing out its25s query. Literal Rust branches and persistent
  state establish the distinction. v7 asserts exact Failed/WorkerFailed, then
  uses the same explicit owned stops; product code/deadlines are unchanged.

SSH forwarder connection-refused diagnostics during listener cycling remain
in original logs; the candidate is not called warning-free. Private identity
stores, device credentials and wrapping-key files are excluded from exports;
both hosts and controller logs are scanned for generated secret values.
Rejected roots and intentional refusal debt remain preserved, not cleaned away
or forgiven. Only each successful case's own database has zero live debt.

## Provenance, cleanup and limits

Actual CLI on both hosts:
`fabb719800694bc02ba9c754125b9dd6541470b4b8dccccfea156c28d19401e8`.
Exact205-source checks bind to the unchanged db5c baseline; its Linux926/0/25
and17-image988/0/26 qualification stays that archive's evidence, not a new
full run or a WSL2 all-target qualification. Existing GNU2.17 container and
Windows native60-directed evidence also retain their original scopes.

Global/proc readback confirms every owned candidate and helper worker exited,
controller tunnel PIDs are gone, and original service PIDs7948/596607 still
map to SHA c7f0acba...55443f9. No production replacement, commit/push/tag or
new persistent service occurred. Final evidence is under
`artifacts/3dv0-main-development/twohost-mcp-recovery-v1/`; post-close file hashes
must verify before its final-v1 ledger is accepted.

Parent#88 remains open for non-loopback TLS, native Windows peers, GUI and the
remaining matrix. Parent R2/R3 retain automatic reconnect/retry, fresh approval
coordination and authenticated remote history/final-ACK reconciliation gaps.
This explicit two-host MCP exercise closes only the bounded V2a subset.
