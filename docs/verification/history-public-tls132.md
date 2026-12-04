# #132 — public TLS HistorySession and authorized relay upgrade

**Verified and complete for the scoped two-host history-query contract.** On2026-11-29 the operator authorized the reviewed #149 maintenance plan. The existing tecs relay was upgraded to published `v0.1.0-preview.8` with explicit `--fleet-history`;3dv0 native Linux source and delta WSL2 Linux target then completed a real stock-CLI HistorySession v2 query through the existing publicTLS endpoint. This is not a new DATA-transfer or full production-load qualification.

## Existing-service upgrade

The same `https://brc.tecs.ltd:8441 → Caddy → 127.0.0.1:3211` route remains. Active userunit is still `ferroc-relay.service`. The only new override is `/home/shark/.config/systemd/user/ferroc-relay.service.d/149-history.conf`, SHA `513a34cff3148f2df9cbab41ef24e1286ec3d071f449359aa5410e31fc6baf47`, selecting versioned publishedELF and SIGINT. Originalunit, EnvironmentFile, oldbinary, DBpath, Caddyfile, certificate, firewall and systemCA are unchanged. No newdaemon or permanentlistener was created.

Active service: PID123129, startTicks443423503, executable `/home/shark/.local/lib/ferroc/v0.1.0-preview.8/ferroc`, SHA `9ba5df3500a9e990d73d7b949b2b4cfe1fb5c8ea77d77042b249396e102ef161`. Same image runs at both query endpoints. It is the released Rust1.98 GNU2.17 binary from tag9bf654ccc85f, not the uncommitted242-input development build.

Actual stopped database was captured after old-process exit with any existing WAL/SHM companions, independently checked for integrity/schema/device-namespace digests, registered and byte-read back **before new start**. Graceful old shutdown left only the main DB in the two successful captures. Final pinned managed backup ID is `backup-ed8ef665-fc61-4811-bb54-1a7759b12538`; archive SHA `88d04e1ebb4c3dacdd4bb6a8d2d4ad7b6e7ffe8a76faaffae2e3184dd1a38a21`, mainDBSHA `c8de0e528a25e19abe75e1bad2a66064f17ab50c07ce90ac5215118595e44413`. Earlier rejected activation backup `backup-65b2c683-ca48-49f9-8f02-b44b60efd7bc` is retained separately. Secret DB snapshots are excluded from public evidence; their actual returned backup-file DACLs were narrowed to the current Windows user and content SHA verified unchanged. No production database snapshot was restored over current state.

Maintenance had a180s rollback guard; final successful interval from stopped-state observation through external confirmation was32.933s, an upper bound including backup/validation/tool overhead, not measured service unavailability or throughput. Both preexisting agents reconnected. Actual loadedPID/start/image plus health and defaultCA/SNI from3dv0/delta passed before the guard committed and exited.

## Real two-host query

Two random test devices were enrolled via existing authenticated HTTP pairing, not by writing production SQLite rows. A test-only exporter based on exact preview.8 source changed only three test files to use those IDs. It generated a **real local target receiver→publication→settlement receipt** on delta for `abc` (3B), deliberately never delivering the original DATA CommitAck. Exporter's PUBLIC wrapping keys and synthetic local settlement clock remain fixture boundaries. This is not evidence of a3B DATA transfer across the public network. Product source bytes were unchanged, and the exporterELF (`f6e77a33…b1a23`) is distinct from the stock clientELF.

Source identity/history were provisioned on3dv0; target identity/SQL/publishedfile remained ondelta. Each query endpoint independently loaded its local pin/endpoint/history-only configuration and the same originalJobSpec. Both ran published `ferroc --no-transfers ... agent --no-proxy --once --fleet-setup ...` without additionalCA configuration. Actual `/proc/PID/exe`, creation ticks and bootIDs were captured, plus ESTABLISHED sockets from each ownPID directly to134.175.154.64:8441. NoSSH tunnel or testrelay carried query traffic;SSH was controller orchestration/file transport only.

Accepted round:

- configured requestId `fb902abc-3887-4c19-81b3-24bc44e601a7`; distinct wireRequestId `c7eb35bd-5c33-43af-9391-b472a7105b01`;
- sourcePID1216320/startTicks129995132 on3dv0; targetPID1966410/startTicks542283912 ondelta;
- independent JobSpec digest `b2b80730121e70df7e6c0da444fb872fae1e7e0ffc8fdf82bddecf3d778f7aaf` matches target rawSQL, source report columns/body and queried local job;
- receiptId `2d4749c6-8a37-433d-a824-7d4c3f45fe0b`, size3, SHA `ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad`, parentDurabilityUnsupported;
- source reports `authenticatedTargetHistoryAtQuery`, persists the full receipt; target runtime reports verified source-signed acceptance of **this query result**;
- target mainDB SHA `00c716b41ff7347e1a7fcefad25780de1945752397ff7b66a0538ee7e6fcfa3c` and targetfile bytes/SHA remain unchanged. Source reportbodySHA and UUID/job/revision columns are independently recomputed;
- original DATA ACK remainsUnknown. A result signature does not prove delivery of an earlier DATA ACK.

Both results were observed before controller sent role/request-bound SIGINT. CLI processes drained and exited0; this is controlled SIGINT shutdown after success, not autonomous process exit at query completion. Source/target elapsed0.641s/1.227s include observation/drain and are not transfer performance claims.

## Certificate controls and audit

Both actual stock clients used direct networking/default CA. Separate OpenSSL probes against the **same public endpoint** on each host checked:(1)correct systemCA+hostname accepted,(2)wrong verification hostname with correctSNI rejected as hostname mismatch,(3)unrelated one-shot root rejected as issuer-chain failure. Two positive/four negative validator cases, no global trust changes. These are OpenSSL negative controls, not a claim that stock CLI supports replacing its trust store with that root or that the encrypted application query itself was tampered in flight.

Live wire ciphertext/signatures were not exported. The auditor re-encodes JobSpec and verifies rawSQL/reportbody hashes; encrypted resultDigest is checked for log/report continuity only. Target acceptance is native runtime evidence, not an additional independent cryptographic oracle over this run's frames. Existing protocol-oracle evidence retains its own historical scope.

Independent audit rejects15 forgeries: receiptID/size/SHA swaps, job swaps, DATAACK-delivered, reflected scopes, conflated requestIDs, stale request, targetDB mutation, process timeout, invented stage debt, wrong productionPID, Caddy change, lost original device and missing test-device revocation. Controller208 original files include84 source/target and53 maintenance originals; those counts are archive members, not new unit tests. The same audit was replayed on3dv0 from a fresh extraction and all208 originals rehashed unchanged.

## Cleanup and retained failures

Only the two new test deviceIDs were revoked through `/admin/device`. Production `device` and `device_token` row-count+full-row digests returned exactly to pre-test values (two each); two original agents remain online. No fixture executable remains running at either endpoint. Authorized upgradedrelay remains active; Caddy unchanged. Private identity/credential roots and productionDB archives are not exported in public artifacts.

Failures remain separate:

- OldPi live maintenance lock prevented backup; no production stop then. Normal session restart released it. A later create observation timed out without registration; subsequent actual registration/readback succeeded. No lock was deleted or backup skipped.
- activation-v1: plain bind rejected after actual old-process exit; rollback restored oldimage/two clients. An isolatedTCP control reproduced TIME_WAIT bind rejection without SO_REUSEADDR. Original pre-rollback ss was absent, so its cause is not overstated. v2 required noLISTEN+reusablebind.
- activation-v2: real backup and candidate startup passed, then tuple(SQLite) vs list(JSON) schema comparison falsely rejected. Raw identity digests/canonical schema matched; full rollback retained currentDB. v3 corrected representation, preserved actual candidate observation before comparison, and succeeded.
- An SSH read wrapper appended a temporary-directory footer to a prepared script. Syntax gate rejected before that version ran; invalid source retained. Initial ACL command timeout left empty directory unprotected; actual privateDACL was established before DB transfer.
- Pairing fixture expected303 instead of actual200/Decision saved; it stopped before devicepoll. Display helper guessedreceipt.id instead of receiptId after export; prepared data remained valid and no query had run.
- public-positive-v1 completed both query semantics and persisted source report intoWAL, but fixture incorrectly expected `--once` to exit after a query.45s expiry killed both withSIGTERM; whole round remains rejected. v2 used a newrequest/round and explicit shutdown after both results. Source history contains both reports; a mainDB-only SHA cannot establish absence of committed WAL state.
- audit-v1 exited0 but its cleanup conditional skipped intended checks. It was rejected during code review; audit-v2 uses explicit predicates plus4 new cleanup forgeries. No product query was rerun for audit repair.

## Operational boundary

#132 is complete for a real two-host publicTLS history query with the stated fixture and certificate-control layers. It does not establish publicDATA throughput, live production-job reconciliation, remote physical attestation, Windows GUI/platform parity, lost-result/tampered-frame network acceptance in this topology, or a new release. Do not inherit prior loopback negative tests as fresh public network evidence.

The development tree remains242 inputs and uncommitted; no new commit/tag/package publication was performed. The operator-authorized productionrelay upgrade is the deliberate exception to previous no-deployment history. Current rollback remains: stop via working usermanager, verify and withdraw only own149drop-in, daemon-reload/start preservedoldbinary against **current DB**. A DB restore needs separate explicit choice; never silently overwrite current state.

Final joint ledger `acceptance.json` SHA-256: `51fbe6d5b45f541cd45e48da547954ef5c79ddeeb8d8fc27a43eae9b709ab5b4`.

Evidence root: `artifacts/3dv0-main-development/history-public132-v1/`. Reviewed pre-change plan remains under `history-tls-plan149-v1/`; old plan ledgers are immutable, and their then-unapproved status is historical.
