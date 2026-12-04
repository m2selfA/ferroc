# Independent stock CLI processes over direct QUIC (#84)

Verified on 3dv0 Linux, in real UDP loopback, using separate unmodified `ferroc agent --fleet-setup` processes and an isolated, same-host test relay. The relay forwarded setup/candidates only for these rounds. The production tree was not changed; the subprocess harness is isolated and was not used to build the CLI.

| Round | Source/target natural exit | Target outcome |
| --- | --- | --- |
| Approved pin, 131,073 bytes | 0 / 0 | One schema 11 Completed row; source, target, and SQLite receipts equal; no live stage/debt |
| Wrong server leaf pin | 1 / 1 | Authenticated setup reached both original leases, QUIC certificate check refused; zero-byte uninitialized DB, no published file and no completion events |

The fixture observed the target's own armed marker and current relay session before starting the source. Each of four children has an original `/proc` image path/device/inode/size, PID and start ticks, plus separate stdout/stderr and actual exit code. Original UDP ports were reusable after exit, and the fixture observed zero relay DATA pairs for both rounds. The four measured STUN requests matched the explicitly approved socket tuples. The positive receipt ID was `c8330715-b30b-4424-bf0f-e866ac53a954`; independent SHA-256 of the published bytes was `dd84db969f4ff2abb79c8c2fbc06e8d8e02c46d6481c958e057f7ad7a24c58a7`.

## Provenance and replay

Evidence root: `artifacts/3dv0-main-development/quic-stock-cli-v1/`. The `source/` input manifest is `cea9304714f4da9922e8fe0b4ffa936a87ca3e088e48743201f642ba51317b75` (SHA-256); Cargo's executable artifact and retained ELF match `28a10eb34f54ca6589bc18d9e22e6ea16c2558f06983380fb666314b39fa5dca`. The separate `harness/` has two fixture-only changes to launch stock binaries and retain original results. `run-v1` ran one nonempty Cargo test with exit 0. `audit-v2` independently encoded the canonical JobSpec request and job digests, read back the target's exact job/receipt and file, verified process bindings, and rejected seven modified records. All 28 process originals matched `seal-v1/process-originals.sha256` (manifest SHA-256 `0c64132d289c5e7bad0d999220de55de8a4ab9e118e55523a963c8b5043ee70c`).

The first independent audit rejected because an earlier ordinary SQLite read-only open created an empty WAL and SHM in the copied evidence directory. These are separately retained observer sidecars, not stock output. `audit-v2` explicitly verifies zero WAL bytes, uses immutable readback, and hashes the main database and both sidecars before and after. The original failure remains in `audit-v1/`. No journal or receipt was re-created to pass the audit.

## Cross-host preflight only

On the real delta WSL2 to 3dv0 path, an independent UDP probe sent four 1200-byte packets to two different live 3dv0 UDP destination ports. The delta socket was closed and re-bound to the same fixed local port between two pairs. The source tuple reported by 3dv0 was the same for all four, and every reply reached delta. Both probes exited 0 and relinquished their sockets. This is one observed NAT mapping, not a guarantee of future mapping or a stock QUIC acceptance. The first UDP observation timed out without proof of a live listener at send time; an intermediate controller attempt stopped at PowerShell argument binding before launch. The ready-bound corrected observation is `nat-preflight-v3/`, with delta's original client at `/tmp/ferroc-quic-nat-v3.NkucXoyd` and a separate four-file seal.

Delta could run a byte-identical copy of the tested ELF (`--version`, exit 0) from `/tmp/ferroc-quic-stock-cli.7rng1ysh`, without installing it. Delta is approximately 112 seconds behind 3dv0; cross-host fixtures must verify both clocks and issue test certificates within both validity windows, without relaxing the product clock checks. Both roles still need independent stock setup and a fresh observation for the actual cross-host run. **Open:** stock QUIC cross-host transfer, Windows-native coverage, and #85's coordinated single pre-DATA fallback. No production service, release or #90 database was touched.
