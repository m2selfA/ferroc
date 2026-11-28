# Native fresh expected-round admission and activation (#111)

An already configured, connected Runtime can now admit a new fresh job from an
explicit native local call. Source request selection, session activation and
`PreparedSetup` consumption use the same immutable expected-round entry. This
replaces three independently loaded copies: the provision's round vector,
MCP `RoundInfo` map and session `mcp_approvals` map.

`Runtime::approve_fleet_fresh_round(id, role, proposal, clock)` accepts an exact
locally validated grant, an independently selected local role and the NEW job's
explicit initial `ApprovedLocalClock`. The caller receives a
`LocalRoundAdmission`; its `wait()` resolves only after the current session
makes a source selectable or actually calls `SetupBackend::arm_target`.
`SourceSelectable` and `TargetArmed` are historical local activation results.
They are not setup completion, a completed socket write, peer consent, a live
lease, IO admission or a transfer receipt.

## Authority and lifetime

- The registry holds at most64 lifetime entries and a four-command activation
  queue. Round IDs, job/grant digests and authorization/epoch binding pairs stay
  spent after failure, observer drop, stop or disconnect. There is no replacement,
  eviction or automatic retry.
- Only fresh SingleOwner/RelayOnly jobs may enter this API. Source admission
  requires this Runtime's existing MCP task attachment and active receiver;
  target admission requires its locally approved target DB/stage mode. Native
  dynamic jobs are single-round `send_file` operations; batch substitution and
  mixing dynamic fresh jobs into recovery provisioning are rejected.
- Identity store, expected peer fingerprint, endpoint slot, transfer options and
  policy come from the existing local provision. Approval verifies the exact
  local role, path and current connection origin. The session checks current
  trust again before activation and before its acknowledgement, under the same
  Runtime registry→real filesystem-gate ordering. A queued endpoint change or
  peer revocation fails the activation and keeps its entry spent.
- Source and target must each call their own local admission for the same grant.
  A source request cannot arm the target. Relay route admission is a third,
  separate local decision using the existing relay. The original three-phase
  signatures, Runtime lease checks, two-presenter ticket issuance and original
  SourceWindow/receiver/publisher remain necessary.
- Each NEW job's clock is approved once by the trusted native caller. The
  earlier load-time sample cannot approve a newly issued grant, so the API
  takes an explicit initial clock for that new entry. Existing jobs cannot be
  reanchored or extended, and static/recovery jobs keep their original anchors.
  Peer time is never imported.
- Dynamic entries are bound to their original Runtime/current connection and
  become spent on disconnect. A retired one-shot MCP source queue does not
  reopen on reconnect. A static-only provision retains its old ability to be
  reused by a different fresh Runtime. Shutdown closes native admission under
  the existing stop cut before worker drain; it does not delete files, release
  debt or reverse a historical settlement.

There is no new wire field, HTTP/MCP approval tool, CLI control socket, listener,
daemon, grant-signing service or TOFU path. The existing stock setup config
still loads1..=4 explicit bootstrap rounds. This native library API does not yet
provide an operator interface for proposing a previously unknown device/path
request and obtaining both hosts' decisions. Parent #78 remains open.

## Verification for the final source

The final manifest SHA-256 is
`b5e92ef4693d8bc906628d797e608acc22e94c3f48336e42ee5a278a72b43eb1`.
It contains207 Rust/Cargo inputs: eight existing files differ from #110 and two
new files implement the registry and its tests. Existing unrelated dirty work
was preserved at HEAD`235724a51546966000d5dac656929f36935472ca`.
The #110 Windows full-native ledger remains an immutable predecessor; its test
counts are not inherited by these new bytes.

| Surface | Final source result |
|---|---|
| Linux library | 948 passed / 0 failed / 25 ignored |
| Linux complete17-target run | 1010 / 0 / 26; unfiltered, serial |
| Linux doctests | Two actual harnesses:7 and97 passed |
| Separate no-default feature gate | 1 passed |
| CI validator | 13 passed |
| PUBLIC Node/OpenSSL oracles | P0, control, setup and resume passed; each required export actually ran1 exact test |
| Native local-round tests | 16 passed, including real TCP/WS data flow |
| Windows explicit MSVC build/check | Target`x86_64-pc-windows-msvc`, exits0 |
| Windows native directed | 75 / 0 / 1: local16, MCP23/1ignored, config17, setup-agent19 |
| Evidence auditor controls | 1 positive +25 causal negative cases; not extra native/live test counts |

All17 Linux target member sets were compared with their actual `--list`
enumeration and original summaries/exits. Windows used the same-source PE
`3fed73acba8d408c5b6160b8bf7d808e955b36cd5c11c858b7675b245a6f0cc6`;
each directed group was enumerated and its real primary-image path, SHA and
creation FILETIME observed using the same process HANDLE. Four-group totals
were derived from raw member/ignored sets. The Windows agent/config platform
asymmetry is retained; no full current-source Windows matrix is claimed.

The real TCP/WS case runs the existing transport on two Runtimes and the same
Relay inside ONE process. After both sessions are connected, a native operator
admits two new grants independently on source/target/relay. Actual3B and131073B
payloads pass through setup signatures, leases, route presentations, tickets,
MCP live-owner handoff and DATA. For each file, source-authenticated and local
target completion events have the same job digest and complete receipt;
target SQL receipt, file bytes/SHA and zero byte/slot debt also match. The
fixture waits for actual target Host release before another job or shutdown.
This is same-process real-socket evidence, not independent stock processes,
public TLS, GUI, two-host dynamic approval or production qualification.

Additional controls cover pending-but-not-selectable records, actual target
arming without file creation, endpoint drift, peer revocation, an unapproved
target, dead MCP admission, wrong Runtime/role/path/clock, bounded queue/history,
spent-job replay, observer drop, explicit stop, role/batch substitution and a
duplicate-approval/shutdown race with zero untracked tasks.

## Retained failures and limitations

The first compilation failures used `shutdown()->()` as a Result and referenced
two removed test-only map indices. Those failures remain. Two Runtime-boundary
reproductions failed before their fixes: wrong Runtime activation was accepted,
and static-only provision reuse was incorrectly blocked. The real-socket first
round used a0755 temp directory as the policy root rather than the private0700
work directory, causing `ScopeUnavailable` before stage admission; that PUBLIC
fixture remains at its recorded path. A later test returned0 with source+SQL
receipts but stopped before the target pump returned. Its dual-pump closure
claim was rejected and the fixture was corrected to wait for Host drain.

Final review independently reproduced two stale-activation bugs: queued
endpoint change and peer revocation both failed their intended assertions
(0 passed/2 failed, Cargo101). The gate-bound activation trust checks fixed
these without removing any old grant, path, lease or signature checks. The
first full Linux1005/0/26 and earlier11-case results are retained as earlier
source evidence, not the final source result above.

The initial Windows runner's join/boolean expression rejected a genuinely
passing16-case group. Its raw0, outer1, image proof and original logs remain;
a new result directory reran all four groups from the SAME PE after fixing the
runner expression. No partial totals were stitched together. Early source-map
and audit-anchor script errors are preserved as verification-tool failures.

Evidence root:
`artifacts/3dv0-main-development/fresh-native-rounds-v1/`.
`final-gates-v2/` owns the final source207 manifest and raw Linux gates;
`windows-directed-v2/` and `windows-controller/` bind native Windows evidence;
`independent-audit-v2.json` and `posterior-v2/` contain the combined original
replay and its controls. Final closed-file evidence is under`final-v1/`.
The120 Windows controller originals were re-read after transfer. No production
service, global credentials, clock, signing domain or dependency version
changed, and no commit/push/tag was made.

Still open: an operator-facing bilateral request/approval coordinator,
unconfigured bootstrap/discovery, dynamic recovery, native dynamic operation
across independent stock processes/two hosts/TLS/GUI, bounded reconnect,
authenticated remote ACK reconciliation, full Windows regression for this new
source, formal tag artifacts/signing and production qualification.
