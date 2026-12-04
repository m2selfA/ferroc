# #149: HistorySession on the existing tecs TLS relay — reviewed change plan

**Execution update, 2026-11-29:** operator authorization was received; the existing relay now runs published preview.8 with explicit History support, and #132 public two-host query acceptance passed. See [actual execution and retained failures](../verification/history-public-tls132.md). The plan below and its original ledger preserve the pre-change review contract; statements about unapproved/inactive state describe that earlier snapshot.

## Selected route and exact change

Reuse `https://brc.tecs.ltd:8441` → existing Caddy → `127.0.0.1:3211`. Preserve the same `ferroc-relay.service` user unit, SQLite database, environment credentials and paired devices. Do not add a daemon, listener, Caddy site, firewall rule, DNS record or CA.8443/8444 and their other services remain untouched.

Use the already published `v0.1.0-preview.8` (commit9bf654ccc85f), not the uncommitted242-input development tree. Linux GNU2.17 ELF SHA256:

`9ba5df3500a9e990d73d7b949b2b4cfe1fb5c8ea77d77042b249396e102ef161`

Asset SHA256 `4e03641632df8da8545771e56f35ec2ed159a1cfeeab9be94af1fa72092d91af`; Rust1.98, cargo-zigbuild0.24.1, Zig0.14.1. Exact release asset was recovered from the sealed published-download evidence. The inactive executable and package licenses are already staged at `/home/shark/.local/lib/ferroc/v0.1.0-preview.8/`; no process loads that staged path yet. The old `/home/shark/.local/bin/ferroc` remains unchanged (`c7f0acba…443f9`).

Proposed new file `/home/shark/.config/systemd/user/ferroc-relay.service.d/149-history.conf`:

```ini
[Service]
ExecStart=
ExecStart=%h/.local/lib/ferroc/v0.1.0-preview.8/ferroc relay --bind 127.0.0.1:3211 --public-url https://brc.tecs.ltd:8441 --db %h/.local/share/ferroc/relay.sqlite --fleet-history
KillSignal=SIGINT
```

Prepared file SHA256 `513a34cff3148f2df9cbab41ef24e1286ec3d071f449359aa5410e31fc6baf47`. The original unit is not overwritten. `SIGINT` matches the published relay's graceful `ctrl_c` handler and passed the isolated old/new relay exits; the current90-second systemd stop budget remains unchanged. Existing `Restart=on-failure`, EnvironmentFile, NoNewPrivileges and PrivateTmp are inherited.

`--fleet-history` mounts only the existing bounded history forwarding capability on `/ws`. It does not mount setup/DATA routes, issue peer approval, sign a query, read endpoint journals or enable transfer tools by itself. Both query endpoints still need their independent local HistorySession configuration/identity/pin/database approval.

## Current evidence

Observed2026-11-29:

- Real host `VM-0-12-rockylinux`, glibc2.39. Live relay PID3492291/startTicks313247809 and SHA `c7f0acba…443f9`, public8441/loopback3211, **two connected devices**. Existing DB `/home/shark/.local/share/ferroc/relay.sqlite` is WAL with unchanged `kv`, `audit`, `kv_expiry` schema and quick_check=ok. Only schema/metadata were read; production DB contents were neither exported nor used in the synthetic probe.
- Caddy PID1803800, file SHA `938c81ddf13034c0c45bc20092150cf33e4365c0e3fc6864b2653a944bdede98`; live admin readback confirms the same8441 upstream. This plan needs no Caddy reload.
- 3dv0 and delta each reached134.175.154.64:8441 with default CA and SNI `brc.tecs.ltd`, TLS1.3, health200 and same certificate SHA `3686f5f5c2ae8132ff4b4a21bbf381a5cb714a8109e978434c4b0d2095252509`. DNS SAN is only `brc.tecs.ltd`, expires2027-02-07. Wrong SNI was rejected; this is not an isolated hostname-mismatch verification code. Use the unchanged DNS URL for clients; directIP probes retained hostname validation through SNI. No bare-IP certificate claim or disabled validation.
- Isolated syntheticDB loopback old→new→old rehearsal: default new relay refuses History; explicit new relay negotiates legacy/noHistory, Historyv1 andv2 without setup/DATA; version3 and invalidtoken refuse; an actual old `c7f0…` agent connects; rollback old relay opens the same synthetic database, unchanged schema and sentinel row. Five actual image/PID/start-generation records, all five exits0,8 behavioral checks. This proves bounded compatibility, not production load or an end-to-end encrypted historical query.
- Effective unit passes `systemd-analyze --user verify`. Old/new relay synthetic processes and test port cleaned; live relay/Caddy/unit/environment SHA and two-device health remained identical before/after.

Direct `systemctl --user` transport failed against the user-manager private socket. The documented machine-user path **`systemctl --user --machine=shark@.host`** works read-only and reports the correct live unit/PID. Use it for every approved stop/start/reload; do not restart the user manager or touch system systemd state to repair an unrelated socket.

## Activation procedure — after separate approval

This is a maintenance operation: the two agents lose their current WebSocket generations and must reconnect. In-flight MCP requests can fail or remain uncertain; already executed remote effects are not rolled back. Device count alone cannot prove the absence of active requests. Confirm a quiet maintenance window before proceeding.90sstop plus30sstartup are operating ceilings, not measured downtime or modified product deadlines.

1. Re-run the supplied readonly `preflight.py` ontecs. It binds originalPID/startTicks/image/unit/EnvironmentFile, unchanged live Caddy configuration, absent drop-in and exact staged candidate/proposal hashes. Any drift requires fresh review, not resetting expected hashes. No new secret is needed.
2. Have the approved recovery evidence destination and working backup tooling ready **before stopping**. The existing operator environment has previously had managed-backup timeouts; lack of a registered/re-readable backup is a stop condition, never a successful-backup claim.
3. Install only the reviewed new drop-in; keep original unit and old executable byte-identical. Use the working user-manager command to `daemon-reload`, then `stop ferroc-relay.service`. The loaded SIGINT setting lets the old relay exit through its existing shutdown handler. Verify the original process generation ended,3211 is unbound and service inactive. Do not start the new process yet.
4. With that writer stopped, capture the complete relay DB plus any WAL/SHM together. Download into a private controller evidence directory and register it with the managed backup tool; retain exact recoveryID and independently verify the stopped snapshot (`integrity_check`, schema, file hashes). Preserve unit/drop-in/environment metadata and old executable hash. Do not print EnvironmentFile or database credential bodies. If capture/registration/validation fails, withdraw only our drop-in and start the preserved old service; do not proceed with the new relay.
5. Start the same `ferroc-relay.service`. Bind actualPID/startTicks/`/proc/PID/exe` SHA to the publishedELF; require exactly one3211 listener. Check localhealth and external defaultCA/SNI health from3dv0/delta, both agents' expected reconnect status, unchanged Caddy/unit/EnvironmentFile and no setup/DATA mount. Failed startup/health/client compatibility triggers rollback.
6. Keep a separate event record of service stop/start and all health/image evidence. Only after this switch succeeds should #132 run its new, independently approved two-host HistorySession query/lost-result/tamper controls on the existing endpoint. This plan does not preapprove endpoint query records or claim those tests already passed.

Command family (not executed in this task):

```bash
systemctl --user --machine=shark@.host daemon-reload
systemctl --user --machine=shark@.host stop ferroc-relay.service
# Verify actual old generation exit and create/validate/register stopped backup here.
systemctl --user --machine=shark@.host start ferroc-relay.service
```

The prepared effective-unit diff is `effective-service.diff`; only the new drop-in should be installed, never the entire effective-unit file.

## Rollback

1. Stop the new relay through the same user-manager path and verify its actual generation exited and3211 released.
2. Require the installed drop-in's SHA to match this proposal. If it differs, stop for review. Move this one owned drop-in into the change-evidence directory (retain bytes; do not delete unrelated overrides). Original unit and old binary have never been changed.
3. `daemon-reload`, then start the same unit. Verify loaded old image SHA `c7f0acba…443f9`, local3211/external8441 health, expected devices and unchanged Caddy. The old/new synthetic database roundtrip supports this binary rollback.
4. Default rollback uses the **current database**. Never automatically overwrite newer state with the earlier snapshot: doing so could discard legitimate pairing/revocation/audit changes. If current database integrity is bad, keep service stopped, preserve the damaged DB+WAL/SHM, and obtain explicit approval to restore the exact registered snapshot to a new destination before selecting it. No guess from file size or path presence.

No firewall/Caddy/certificate rollback is needed because none changes. The inactive published package may remain available for review or be moved to trash after a separate decision; it is not a second running service.

## Readiness and retained issues

#149 completes when these artifacts and checks are reviewable. Production activation remains unapproved; #132 remains pending that authorized switch and its own real query acceptance. SFTP post-upload verification failure was contradicted by direct remote size/SHA; no reupload occurred. Download SFTP reported source-not-found while remote stat/SHA confirmed it; samealias OpenSSH retrieved the same archive and hash. Those tool failures and rejected TypeScript command-shape calls are retained as tooling records, not product failures.

Joint plan-preparation ledger SHA256 `bebd61a8e4f9d1bbc73cd3cffa47b17d186ccaaea3eac5cbfbaaada7c1ece45d`:66 sealed originals independently replayed on controller,8 synthetic compatibility checks,5 actual exited test processes,7 readonly preflight checks and10 rejection controls. This closes #149 preparation only.

Evidence: `artifacts/3dv0-main-development/history-tls-plan149-v1/`; tecs35-original archive SHA `69eb45bd5a8d601af89261e48346c69146a2659962bf153c5d4948bf50b8134f`. No production restart, Caddy reload, firewall/CA change, credential rotation, product code change, commit/push/tag or publicHistorySession acceptance occurred.
