# Fleet directory target session (#82)

## Integrated scope

`transport::run_with_directory_target_until` consumes an unused, independently confirmed target for one existing outbound session. It validates the Runtime, configured device, fleet, peer, and explicit DATA configuration before connecting. This mode does not arm static rounds, advertise remote tools, or reconnect after disconnection. It is a native caller entry point, not a stock CLI option.

An offer must match the next fixed catalog member and configured sender. The existing setup signature/trust validation runs before the offer is queued, and the backend verifies it again when processing it. The local activation command must complete before the raw offer is handed to the backend. At most one successor is held while the prior target is busy; the successor retains its original receipt time. A joined `TargetSettled` outcome from the matching worker is necessary before arming it. The worker closes the original host before returning. Failure, stop, or a mismatched join cannot advance the plan. Relay Pair owner drain remains a separate gate.

`AgentEvent::DirectoryTargetDrained` reports only completion of the last local target worker. It does not prove the source consumed the last DATA ACK and does not close the socket. The acceptance fixture waits independently for the source receipt and the target drain event before stopping. No permissions come from wire path, clock, grant, or profile fields. No new listener, signing format, or journal schema was added.

## Verification

Final v5, exact 263 Rust/Cargo inputs: `97afa8373e1c395e7d02963f17c8969980705b2a1b78c239500b602b2ceee4f3`. Linux and Windows native: 136 distinct directed tests passed each, none failed or ignored. Linux executed the 65-file test once separately and once in its group (137 executions). Its fmt, strict Clippy, default, fleet-only, and explicit MSVC target checks all exited zero. Windows ran the same-source PE `6617e3ab02f52d14a133dc3103bcaae1bc23999ebe22fbc934f2d6f94b75ac5d`; original process HANDLE identity was observed before resume.

The real TCP/WebSocket same-process fixture transmitted 65 files without pre-arming target rounds. On Linux the raw export was checked against independently derived JobSpec and grant digests, 130 source/target completion events, original SQLite receipts, and target bytes; all 65 receipts matched and live debt was zero. The pure state tests separately check one deferred slot, correct predecessor settlement, and rejection after failure, stop, or a wrong join. Neither the state tests nor the same-process transfer claim independent stock process acceptance.

Originals are under `artifacts/3dv0-main-development/directory-target-session82-v1/`. The v1 failure revealed that observing the source ACK does not prove the relay Pair owners have drained. v3 kept 65 source events and 64 target events because the fixture sent stop before observing the final target worker. v4 matched all 130 events but was rejected by strict Clippy; v5 passed on distinct source and images. Old outcomes were not upgraded or combined. `linux-v5-originals.sha256` binds 111 Linux originals. `integration-263.json` records the reversible 12-file application and readback. Managed 262 recovery: `backup-f8d3faa5-fd04-433e-b10a-d4ac7495cd64`.

## Still open

#82 remains open. Wire the explicit local stock configuration and source start/status/cancel, bind relay catalog approval without widening replay history, and demonstrate independent stock processes. No full regression, public-TLS directory acceptance, commit, release, or production change is claimed.
