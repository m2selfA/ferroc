# Native GUI operator review and fresh-job approval

This is an operator-only entry into the existing native local-round registry. It reuses the running GUI Runtime, relay/setup scope and `LocalRoundRegistry`; it adds no daemon, listener, MCP tool or wire approval message.

## Start with a simple request

`ferroc fleet-operator-draft --request <absolute-local-path>` accepts a version-1 request without round/session/authorization/epoch identifiers. Use exactly one of `--request` and the original `--description` mode.

```json
{
  "version": 1,
  "fleetId": "11111111-1111-4111-8111-111111111111",
  "sourceDeviceId": "SOURCE_PAIRED_DEVICE_ID",
  "targetDeviceId": "TARGET_PAIRED_DEVICE_ID",
  "sourcePath": "C:/data/example.bin",
  "destinationPath": "/srv/receive/example.bin",
  "bytesTotal": 3,
  "sha256": "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
  "idempotencyKey": "example-transfer-1",
  "timeoutMs": 300000,
  "clockUncertaintyMs": 100
}
```

Replace the fleet/device IDs, paths, size and SHA with your actual paired fleet and measured source data. The example digest is for three bytes `abc`. `bytesTotal` and the 64-hex `sha256` are caller observations: this command never opens the payload, and the output explicitly says `sourceContentVerified:false`. Actual source and target admission retains all existing checks. `overwrite` defaults to false; replacement requires both `overwrite:true` and the existing target's independently observed 64-hex `preImageSha256`. No target content is inferred from its path.

`timeoutMs` must be 1..300000 and sets a fixed job deadline starting at generation time, including review/setup time. The local issue interval begins by the explicitly supplied clock uncertainty (1..2000ms) before that generation time so immediate review can use the approved uncertainty interval; expiry is never extended beyond the fixed deadline. This is not clock synchronization or imported peer time. Both operators independently confirm their local clock policy. If the cards expire, explicitly create and review a new proposal; there is no automatic refresh.

Generate the bundle ONCE and distribute the exact selected objects:

```sh
ferroc fleet-operator-draft --request /absolute/request.json > bundle.json
jq '.sourceCard' bundle.json > source-card.json
jq '.targetCard' bundle.json > target-card.json
jq '.relayConfig' bundle.json > relay-routes.json
jq '.sendFile' bundle.json > send-file-call.json
```

On PowerShell, deserialize `bundle.json` with `ConvertFrom-Json`, select each property and serialize with `ConvertTo-Json -Depth 30`; write UTF-8 without a BOM. No private key, credential or peer trust record is generated. The bundle contains full paths and should remain local operational data.

- `sourceCard` and `targetCard` enter the existing local GUI Review/Approve flow below. Only their local roles differ.
- `relayConfig` is an uninstalled candidate for the existing `relay --fleet-setup --fleet-data-config <file>` option. Explicitly selecting that file is the relay operator's routing decision; writing the file or generating the bundle does not install approval. There is no hot reload or production relay replacement in this command. Both authenticated roles must still present before tickets are issued.
- `sendFile` is a `tools/call` params object (`name` and `arguments`). Submit it to the source's existing MCP endpoint after both local approvals are active and relay routing is approved. Its explicit device/path/idempotency fields select the same job. Poll the returned task ID with `transfer_get`; do not equate queued with completed.

Both agents/GUI instances still need their existing paired credentials, protected identities, peer pins/endpoints, local policy and explicit fleet setup/transfer provisioning. This increment does not provision or discover those prerequisites. For a running relay's native approval handle, a trusted local host may separately install the same exact candidate; no remote caller is given that handle.

Re-running `--request` generates new internal IDs even with the same idempotency key. It is a proposal operation, not an idempotent transfer retry. Never generate separately at the two endpoints or mix cards/configs from different bundles. The old `--description` path preserves the supplied exact grant and deadline. Both paths emit `authority:false`, `requiresIndependentLocalApproval:true`, and `requiresSeparateRelayApproval:true`.

If source selection fails before both approvals, finish the missing local approval; if an error occurs after transfer starts, inspect the task/target history before deciding a new operation. Neither draft generation nor cancellation deletes stage files or releases debt.

## Prepare matching local review cards

With `fleet-core` enabled, run `ferroc fleet-operator-draft --description <absolute-local-path>` against one valid version-1 operator description (either role). The JSON printed to stdout wraps two distinct card objects, `sourceCard` and `targetCard`. Each card can be parsed by the existing review UI; the outer wrapper cannot. Only the role differs. The round, complete grant digest, job fields, and original expiry remain identical. Each operator reviews the card for their own role, then independently confirms it in the GUI.

The command is read-only, including with `--no-transfers`. It does not read the job's source/destination files, initialize a database, approve a role, issue a signature, distribute cards, or connect to a relay. A separate local route approval is still required; the output now includes `relayConfig` as its matching file candidate and `sendFile` as the exact MCP call parameters. The stdout document contains the job's full paths: handle it as local operational data, not as a public receipt. Default builds without `fleet-core` neither list nor accept the command. See [candidate and integration verification](../verification/fleet-operator-draft.md).

## Local workflow

1. Start the GUI with its existing local fleet setup and relay configuration. The review controls are shown only for that configured GUI instance.
2. Enter the path of a local JSON description and choose **Review job**. The parser accepts at most 64 KiB and requires version 1, an absolute bounded local path, a non-nil round id, a live `SingleOwner` fresh `RoundFile`, exact source/target device labels, and a local clock uncertainty in `1..=2000 ms`. Recovery descriptions and unknown authority fields are rejected.
3. Review the rendered local role, job id, both devices, source/destination paths, byte count, content SHA-256, replacement pre-image SHA-256 (or explicit no-clobber), grant digest, grant expiry, and clock uncertainty. The read-only view is copyable. Review expires after 60 seconds.
4. Choose **Approve this local role**. This consumes the in-memory typed grant from the reviewed file; it does not reopen the path. The current Runtime rechecks its local trust/policy/endpoint/clock gates. The original setup session must acknowledge activation before the UI reports `SourceSelectable` or `TargetArmed`.

An activation acknowledgement is neither counterpart approval nor transfer completion. The source must still use the existing approved MCP request to initiate a transfer, and the peer must independently approve/arm the matching grant. The window labels source selectable and target armed distinctly. Unconfirmed/cancelled activation is not retried automatically.

## Expiry, stop and changes

The review token is one-use and tied to the current setup scope. Changing/reconnecting the setup scope invalidates the review. A grant that expires, fails current local validation, or encounters trust drift is refused. Stop/quit clears the in-memory review, closes HTTP admission and stops the relay session before draining approval observers; it does not claim to roll back already accepted side effects. Restart requires a new review and confirmation.

The `clockUncertaintyMs` is part of the local description and visible during the separate native confirmation. It supplies the existing one-time local clock approval for this fresh job; it cannot change the grant deadline or revive an expired grant.

## Non-goals / security boundary

- The file is a local description, not a signed approval, grant issuer, route ticket, lease, transfer permit, or proof that the peer agreed.
- HTTP MCP bearer credentials, MCP calls, relay messages and remote request fields cannot invoke this approval path. The `/mcp` route and four existing transfer tools are unchanged.
- `--request` can construct an unsigned local proposal using the existing proposal generator. This is not approval, signing, distribution, peer discovery, a remote approval endpoint, batch approval or recovery-round entry.
- No approval persists across Runtime/session replacement. Historic task or completion observations do not become live authorization.

Implementation: `src/fleet/operator_approval.rs`, `src/gui_approval.rs`, `src/gui_service.rs`, and `src/gui_windows.rs`. Controller/parser tests do not substitute for manual/native button acceptance.
