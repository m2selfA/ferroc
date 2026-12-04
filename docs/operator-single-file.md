# Explicit single-file operator handoff

This procedure uses existing pairing, protected identities, local approval and the relay. It creates no new service and grants no authority to a bundle or MCP bearer credential. Supported surfaces and evidence are separated in [the two-host report](verification/fleet-operator-twohost78.md) and [human GUI acceptance](verification/gui-manual-acceptance-20261128.md).

## Prepare before generating a job

1. Choose the existing approved relay URL and pair each device using the existing relay pairing flow. Keep each device's home/device credentials local. Use actual paired device IDs, not a label guessed from a hostname. Both approved endpoint slots must describe the same relay origin. Except for loopback development/SSH forwarding, ferroc requires HTTPS.
2. Initialize each local fleet identity with `ferroc fleet ... init`, using the same fleet UUID and its own device ID. Windows uses CurrentUser DPAPI by default. Linux explicitly selects `--wrapping-key-env NAME`; supply a locally protected32-byte hex key through that variable. Exchange only public keys/fingerprints, then explicitly enroll each peer and its endpoint. There is no TOFU or key migration from the other host.
3. Choose exact existing source and target parent paths. Source size/SHA are operator observations; replace additionally needs the target's independently observed pre-image SHA. Target private parent permissions and existing private host DB must satisfy native checks. A Linux target must explicitly select `linuxAnonymousStage:true` for the ordinary fresh CLI path. Identity and host DB paths are different resources.
4. Prepare local policy, role-specific setup templates and relay routing approval mechanism. Config version2 keeps each endpoint's own `identityStore`, `fleet`, `device`, `protection`, `peer`, `leaseAuthority` and `transfer`. The source owns its source policy/path; the target owns its host DB and destination policy. Never copy a peer's full setup file, device token or encrypted identity store to make a role match.

Existing configured GUI sessions can use runtime review/confirm. For stock CLI, selecting an exact local setup file with `--fleet-setup` is explicit operator approval; it does not invoke GUI controls. The two modes are separate, and both keep independent endpoint approvals.

## Generate and hand off one bundle

Measure the source first. Create the simple request documented in [the approval design](design/fleet-gui-operator-approval.md), including both device IDs, exact paths, size, SHA, unique idempotency key and a fixed budget (maximum300000ms). Then execute once:

```sh
ferroc fleet-operator-draft --request /absolute/request.json > bundle.json
```

Copy the exact `sourceCard` to the source, `targetCard` to the target, `relayConfig` to the relay operator and `sendFile` to the source operator. Check grantDigest/round ID and local role before use. The output explicitly has `authority:false`; it has no signature, route ticket, lease or verified source content. Regenerating independently on both hosts produces different IDs and is incorrect. Keep full-path-containing bundles in local operational storage.

For stock CLI, set each locally approved setup template's `rounds` to exactly `[bundle.sourceCard.round]` or `[bundle.targetCard.round]`. Do not regenerate session/authorization/epoch fields. Preserve the template's local identity/peer/protection/policy fields. Set `dataRoutes:true` and the already-approved SingleOwner local clock authority. For the tested automatic source entry, explicitly choose `transfer.mcp:false`; for an MCP-controlled source use `mcp:true` and initiate through the existing source MCP path. Target `transfer.hostDb` stays local; Linux fresh target explicitly selects anonymous staging. The generated relayConfig is loaded only through the existing approved route configuration/native approval mechanism; generating it does not hot-reload any relay or authorize changing production.

Do pairing/trust/config preparation before this step: fixed job expiry starts at generation. The selected clock uncertainty does not synchronize hosts or extend expiry. Both local clocks must independently fit the grant interval. If one is outside it, fix the operational clock/config issue or create and independently approve a new proposal; do not import peer time or revive the old job.

## Approve and start promptly

For the GUI/runtime path, source review/confirmation can be prepared first without starting DATA. Review and confirm the target only when both peers and routing are ready, then immediately submit the generated `sendFile` to the source. A review token lasts at most60s; an armed setup round lasts30s. TargetArmed is not an indefinite reservation. The real two-host negative control verified target-only approval cannot register a source task.

For the stock local-file path, start the target and source promptly from their respective local homes and setup files:

```sh
ferroc --allow-dir /local/allowed/root agent --home /local/paired/home --relay APPROVED_URL --fleet-setup /local/approved-setup.json --no-proxy --once
```

The displayed command uses direct networking deliberately; select the existing proxy configuration when the deployment requires it. `--once` suppresses reconnect after the session ends; it is not a promise that the agent exits immediately upon file completion. Do not wait for interactive preparation between target arm and source start.

## Verify and stop

For MCP, a returned task ID is only registration. Poll `transfer_get` and require the matching job and authenticated peer receipt; cancellation never confirms remote cleanup. For stock automation, retain both `fleetTransferCompletion` events. Compare complete receipt ID/size/SHA/parentDurability, target historical SQLite receipt, and actual target size/SHA. The native two-host case also independently checked MCP job digest and the target's file object identity. A target-local completion can exist even when the source lacks the final ACK; preserve that asymmetry.

For residual stage/debt and capacity-full cases, follow the [local storage recovery procedure](operator-storage-recovery.md).

Stop only the controlled test/client processes after observing their real state. Release the host fence before an external inventory command. `fleet-inventory` is read-only and may confirm Completed/zero live debt; it cannot manufacture remote completion or release unobserved allocations. GUI Quit uses the normal native drain path. Deliberately terminated stock agents are not normal-exit evidence.

If the job expired, setup round retired, local trust changed or a role was not approved, do not retry the old owner or silently regenerate one side. Retain logs/rows and prepare a new, explicitly approved proposal. Existing target files require an independently approved replace path; there is no fallback overwrite. This bounded manual workflow does not include unattended provisioning, remote approval endpoints, automatic recovery or directory apply.
