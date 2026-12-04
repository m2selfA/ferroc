# DirectPreferred fallback integration (#85)

The exact 32-file patch (23 modifications and 9 additions) was applied to the 3dv0 development worktree based on `56d9658`. The post-apply tree matches the frozen 337-file manifest, `c494f2907129ab8c88c96ef4fc358e240c1f2d11d3c3481c4dd9c64cd4962828`. Of those files, 335 are build/fixture inputs; the other two are unchanged historical `.orig`/`.rej` files. The original index was not changed. No commit, release or deployment was performed.

Post-integration smoke in the active worktree: the exact `fallback_gate_candidate_completion_without_acceptance_refuses_presentation` member passed (1/0/0). Final formatting, manifest, reverse patch and index checks passed.

The implementation is opt-in and fail-closed. Use `fleet-quic`, the same fresh `DirectPreferred` job, `candidateExchange.allowRelayFallback`, `directQuic`, a concrete `localBind` on both stock agents, and a relay approval with `fallbackUntilMs`. A completed direct handshake uses the original QUIC carrier. Fallback requires both roles' signed qualifying retirement and acceptance, the same original connection generations, and an exact matching ticket. It uses the existing relay, retains the original cutoff, and does not permit a new route after DATA. No authentication or protocol failure becomes a fallback. Release packaging features and defaults were not changed.

## Same-source native regression

| Host and profile | All-feature targets | Passed / failed / ignored | Separate default feature gate |
| --- | ---: | ---: | ---: |
| 3dv0 Linux, debug | 17 | 1421 / 0 / 86 | 1 / 0 / 0 |
| cap00 Windows, release-profile tests | 17 | 1554 / 0 / 93 | 1 / 0 / 0 |

Linux also passed strict all-feature/all-target Clippy, format, verifier self-tests and 114 doctests. The same Linux images passed 19 additional ignored QUIC tests selected explicitly (one stock process test and 18 retirement/fallback tests); they are not added to the all-target count. The Windows matrix used same-source MSVC PEs with runtime identity independently observed from the original loaded library process. The parent Python process exited 0 from a handle retained at launch. Windows doctests are not claimed. The separate stock CLI tests cover [same-host Linux](fleet-quic-fallback-three-stock.md), [WSL2 to native Linux](fleet-quic-fallback-twohost.md), and [cap00 Windows loopback](fleet-quic-fallback-windows-stock.md); none qualifies Linux-initiated UDP ingress on Windows (#84), arbitrary NATs, or mixed-host fallback.

Windows debug stopped at the original 2700 s library budget (1445 complete passed, 89 ignored, 46 pending, no completed failing member). The same debug PE passed its first uncompleted test in 54.7 s separately; a same-source optimized PE took 33.4 s. Neither directed run completes or retroactively approves the debug matrix. An initial optimized Windows matrix completed the native members, but its detached collector lacked a defensible outer runner exit code. That rejection is preserved; a separate unfiltered optimized matrix using a retained original process handle passed and supplies the counts above. The original production deadlines, assertions and the 2700 s test image budget were unchanged.

## Recovery and evidence

Evidence root: `artifacts/3dv0-main-development/quic-fallback-integration-v1/`. Patch SHA-256 `0d6760f8843843fe3b9e54713eb4d1ffa9b8cde7a41f122f9ccb4b32b144f400`. Its forward/reverse cycle was verified on an isolated copy of the 328-file main-tree preimage. Managed recovery point `backup-f0c0b5e9-b129-475d-a6f9-a36172a66102` was read back with archive SHA-256 `a7aa731cb4312a79d52832d18133ea46fd5685c1aa6ef3082aabbf0b1dab3046`. The live patch was applied only after baseline and joint audit checks; the reverse patch still checks on the active tree.

Joint native audit: `audit-matrix-v1/result.json`, SHA-256 `c697b3775705f48d8eda8c025933d023bc27a4c2032c634d047f734f76f2a029`. It independently reads enumerations, parent logs, member status and exit records on both hosts; the 363 Linux and 321 Windows receipts are independently hash-checked. The shared verifier feature fix was integrated separately after this native matrix froze. See [the runner follow-up](shared-verification-runner.md#feature-metadata-follow-up). This report does not qualify tag CI or release packaging.
