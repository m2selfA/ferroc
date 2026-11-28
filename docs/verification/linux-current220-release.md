# Current220 Linux optimized candidate — #130

Updated: 2026-11-25.

## Inputs and build

This is an isolated optimized CLI candidate from the same 220 Rust/Cargo inputs as #129/#127, manifest `1c4014d2892a8af08969d441829b16bf8da91121b62f660bcf9c2dd2d42b6ae1`. The six additional frozen inputs are the tag workflow, canonical Linux compatibility verifier and its tests, LICENSE, NOTICE and SECURITY. Source and auxiliary byte sets were checked before and after the build and again after runtime/package verification. No Rust file, lockfile or global tool configuration changed.

Actual command uses locked release compilation, `--features fleet-core`, explicit `x86_64-unknown-linux-gnu.2.17`, and a separate `target/linux-release-current220-v1`. Cargo artifact metadata reports opt-level 3 and exact default+fleet-core features. The 15,583,040-byte ELF has SHA-256 `c901defc0b22c02ec60d38e4261c53ae849ccebfe80c9aa37b5014964b3085f1`. Original readelf headers, dynamic tags and version-needs show the expected x86-64 interpreter/shared libraries, no DT_RELR requirement, and maximum required GLIBC 2.17.

Local tools were measured: cargo/rustc 1.100.0, cargo-zigbuild 0.23.4-1 and Zig 0.16.0-1. The workflow pins cargo-zigbuild 0.24.1 and ziglang 0.14.1. This is not represented as an exact pinned CI replay. The unsupported interactive `cargo zigbuild --version` query was preserved as a probe-only diagnostic; package-manager output supplied the actual installed version. The retained build stderr contained no warning/deprecation lines; all original diagnostics remain available.

## Actual glibc runtime

The canonical Docker verifier ran again and returned raw 1 because the local `unix:///var/run/docker.sock` did not exist. Its false report and original exception remain archived. No canonical Docker/CI pass is claimed.

The already installed rootless Podman substitute used the fixed manylinux2014 image digest `62eeff30ef134a85ec0f97109e008a319b0315ca5e8a6d754ee771556c02622a`. The actual container PID1 was `/verify/ferroc`; `/proc/1/exe` hash matched the candidate and `/proc/1/maps` contained libc 2.17. Requested and inspected limits were network none, 512 MiB memory, 128 PIDs and a read-only candidate bind mount. Real MCP initialize/list/write/read returned IDs 1–4, exactly 25 default tools, no automatic four fleet tools, and the original sentinel bytes. The original process exited 0 and the exact nonce-labelled container was confirmed absent.

Three separate host version/help/tools probes exited 0 and confirmed the same default tool boundary. They are bounded startup checks, not an optimized full suite or throughput benchmark.

## Package and independent audit

The eight-file preview package contains the ELF, LICENSE, NOTICE, SECURITY.md, SOURCE-MANIFEST.json, BUILD-INFO.json, linux-compat.json and SHA256SUMS. BUILD-INFO records the actual commit as provenance with uncommitted source, explicit source/archive hashes, tool versions and `tagBuild=false`, `artifactSigningPerformed=false`, `exactPinnedCIBuild=false`, `optimizedFullSuitePassed=false`.

The 6,630,004-byte package has SHA-256 `5b9dae5a6ba938d5c814d5e8f6facb276d554212587567e4f8425890712bbb06`. The 93-original evidence archive has SHA-256 `909e14b60355a4127ba74c7578d533573e619f9e9bb98270f3af39be6cc8b295`. Producer package audit passed one positive and ten scope/binding refusals. Controller separately read back every payload and original hash, all 220 source bytes and six auxiliary originals, Cargo artifact/profile, raw ABI needs, actual PID1/libc mapping, resource inspection, MCP replies and cleanup. Its one positive and sixteen counterfactual refusals passed. The returned controller record is `controller-return-audit-v1.json` under the evidence root.

Evidence root: `artifacts/3dv0-main-development/linux-release-current220-v1`. The #129 Linux debug source full and #127 Windows native full remain separate evidence; neither becomes an optimized full run by association. This closes the bounded Linux candidate child #130 under #86. Formal tag CI, signatures, optimized Windows candidate, extra DATA/legacy-kernel matrices and production deployment remain separate gates. No commit, push, tag or current-service replacement occurred.
