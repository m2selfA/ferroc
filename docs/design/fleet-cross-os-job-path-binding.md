# Cross OS JobSpec path binding

## Problem

`JobSpec.source_path` and `JobSpec.destination_path` are currently both:

1. encoded into the canonical request/job/grant digest; and
2. used directly as local filesystem paths by `SourceFile`, `HostReceiver`, policy checks, inventory, settlement and recovery.

That contract works when both endpoints use the same path spelling. It cannot represent a native Linux source and native Windows target with different physical absolute path spellings while preserving one shared digest.

The rejected cross-host fixture made this boundary visible:

- a Windows disk path is structurally rooted on Windows but is not a usable Linux filesystem path;
- a Unix absolute path is structurally rooted on Linux but is not a usable Windows filesystem path;
- UNC/device namespaces are explicitly rejected by the current `JobSpec` path contract;
- building separate grants from each host's physical path creates different canonical digests.

These fixture failures are preserved separately from the successful cross-host carrier-only evidence.

## Required design

Introduce an explicit local path binding owned by the already approved round/SetupLease. The shared canonical job must contain stable logical path names. Each endpoint's local binding must contain only its own physical path and be checked locally.

The binding must be:

- supplied by the local operator/configuration, never imported from relay frames or peer JSON;
- tied to the exact round ID, full JobSpec digest, role, device identity and local SetupLease;
- checked under the existing registry → `fs_gate` order and local Policy;
- re-observed before opening SourceFile or target stage/DB;
- retained by the non-cloneable source/target owner through the pump;
- excluded from the shared grant canonical bytes;
- included in local approval/audit material so the operator can see which physical object is selected;
- refused for recovery unless the recovery condition explicitly carries an independently approved local binding for the new generation.

A path binding is a local IO selection. It is not a new grant, peer permission, remote path authorization, snapshot, or proof that the peer selected the same bytes.

## Minimal implementation increment

First add a typed, local-only `JobPathBinding` to `TransferPlan`:

- `sourcePhysicalPath` is accepted only for a source role;
- `targetPhysicalPath` is accepted only for a target role;
- the configured logical source/destination path pair must match the selected JobSpec exactly;
- the physical path must be absolute, policy-allowed, non-symlink/reparse where the existing SourceFile/HostReceiver contract requires it;
- both endpoints still independently approve their own binding;
- the wire protocol and `FileGrant` bytes remain unchanged.

The stock session must pass this binding into the existing Runtime open-source/target admission entry points. Those entries must compare the binding's JobSpec digest and role before substituting the local physical path. Existing ordinary rounds without a binding retain the current `JobSpec` path behavior.

## Acceptance sequence

1. Component negative/positive tests: digest substitution, role mismatch, logical path mismatch, peer supplied path, symlink/reparse, policy escape, and binding reuse across rounds.
2. Same-machine independent stock processes: logical JobSpec identical, source/target physical roots different, 0/131073/8 MiB receipt/SHA/debt ladder.
3. Native Windows source → Linux target and Linux source → Windows target cross-host ladders with target-initiated and source-initiated carrier modes.
4. Recovery and disposal remain separate gates; no binding is inferred from a retained stage, checkpoint, history row or target path.

The current #84 carrier-only v5 closes the transport direction prerequisite. It does not close this path-binding increment or file-transfer acceptance.
