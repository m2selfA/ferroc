# Current 225-input optimized candidates

Local candidates were built on 3dv0 from the integrated 225 Rust/Cargo inputs, manifest `cbb74c30652c1e60953c0c8251a0b4d6fbe34b37e781899824d7b658c296ddbf`. Seven auxiliary inputs, including the release workflow, icon, verifier and notices, were also bound before and after building. Rust 1.100.0, cargo-zigbuild 0.23.4 and Zig 0.16.0 were used locally; they are not the pinned CI toolchain. The same-source full debug matrices are separate evidence, not optimized-runtime qualification.

## Linux

- Archive: `linux/ferroc-linux-x86_64-glibc2.17-preview.tar.gz`, SHA-256 `39a8c6a024ff0306bb404d81d1ebb7f539e95849ead5e27815299b39cecba9a9`. The optimized `fleet-core` ELF SHA-256 is `d8eaead9c04d82abc239518bd07d365669518906e97562f37cea9b5fec0e10fa`. Static checks read actual ABI requirements, interpreter and dependencies; maximum required glibc is 2.17.
- The canonical Docker verifier exited 1 because `/var/run/docker.sock` did not exist. The same digest-pinned manylinux2014 image ran in existing rootless Podman, with network disabled and a read-only binary mount. The actual PID 1 executable matched the ELF SHA, `/proc/1/maps` showed `libc-2.17.so`, and stdio MCP initialized, listed 25 default tools and wrote/read back the exact sentinel. The test container was removed. This does not qualify Docker CI or an old kernel.
- The optimized host CLI also generated paired review cards with `--no-transfers`; both cards independently encoded to the same grant digest, and inspection found no job source or destination created. A lease-change control changed the computed digest. The nine-member archive and the 95 Linux originals were read back; the independent archive/runtime auditor rejected 16 counterfactuals.

## Windows

- Archive: `windows/candidate-v1.zip`, SHA-256 `f69f0aced0a9ed0728cbcc63f1708f416176ae3a67c8adbb681eacdd293d5ed6`. Optimized MSVC `gui,fleet-core` CLI SHA-256 `62dbb5f77ccaea60d96cc8cd6b44c4fb1c858e24ea8fca77c88040b2413f5698`; GUI SHA-256 `fbdc2460506b50570b380260dea1ddf1ff7331ccc05b5a4a7bff62b4af4d1092`. Separate GUI-only compilation passed.
- Each PE contains seven icon payloads, one group icon and one version resource. The icon and group bytes match the source ICO. Both images reported `NotSigned` on cap00. All six controlled startup commands exited 0, including actual draft generation, the CLI tool catalog (25 default tools), and GUI help. The original process HANDLE tied each command to its actual image and creation time. No candidate process remained. This is not live GUI window or tray interaction.
- All 12 package members were checked, including the license referenced by NOTICE. The 79 Windows originals and the native audit (17 evidence refusals and 4 altered-resource controls) were replayed on 3dv0.

Evidence root: `artifacts/3dv0-main-development/release-current225-v1/`. The acceptance ledger is `final-v1/acceptance.json`. The previous #140 result remains scoped to its distinct 224-input packages. Neither package-build round performed formal tag CI, signing, a full optimized suite, installation, or a production service replacement. This record covers local candidate builds, not downstream distribution.

The same 225 inputs later passed a separate [native release-profile runtime matrix](release-current225-full-opt.md). Test images from that round are distinct from the binaries in these packages.
