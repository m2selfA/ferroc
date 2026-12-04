# Shared native verification runner (#147)

The local and tag-CI Check and test paths now call the same `scripts/verify.py`. `scripts/verify.ps1` is a thin Windows wrapper. The existing tag-only trigger, deleted-tag guard, budgets, pinned tools/actions, packaging, resource/feature probes, Linux glibc/container gate and publish conditions remain unchanged. The workflow diff against the backed-up pre-edit working tree changes only its two Check and test run blocks. No tag or publication was executed.

## Use and evidence contract

```sh
python3 -B scripts/verify.py --target x86_64-unknown-linux-gnu --output artifacts/verify-new-round
python3 -B scripts/verify.py --target x86_64-unknown-linux-gnu --release --output artifacts/verify-new-release-round
python3 -B scripts/verify.py --target x86_64-unknown-linux-gnu --plan
```

Windows: `./scripts/verify.ps1 -Release -OutputDirectory artifacts/verify-new-round`. The explicit target must match `rustc -vV` host. Cross-built PE packaging remains a separate workflow; an ELF or host-only xwin check cannot claim Windows native execution. Python3.11+ is required. Output directories are create-only; default names have a timestamp and random suffix.

The runner records source/build-script/Cargo/test-fixture/verification-script inputs before and after, real command argv/cwd, toolchain, direct stdout/stderr files, stage process PID, elapsed time, budgets, original numeric exit and log hashes. Default build budget1200s and per-image test budget2700s are explicit options; both are bounded. Timeout kills the owned process group/tree, records the actual killed exit separately from `timedOut`, and fails. Interrupted/exceptional commands cannot produce PASS. This is not a general crash-resilient scheduler, remote execution service or process-module attestation system.

Cargo builds once with explicit native target/features/profile and `--message-format=json`. The selected actual artifacts must come from this repository manifest and target root, have expected feature set/profile/type, and cover all declared test targets. For `--all-features`, the expected names come from the unique Cargo metadata package matching this manifest; `--no-default-features` still requires an empty set. All-feature and no-default CLI/test outputs are physically separate. `FERROC_TEST_BINARY` names the selected CLI; `FERROC_TEST_FIXTURE_ROOT` names the real tests/fixtures directory. The previous mutable `target/debug/ferroc` attribution gap is not used.

Each test image is enumerated normally and with `--ignored`; it then runs serially with `--test --test-threads=1 --logfile`. The parent libtest file must contain each expected member exactly once, with the enumerated ignored status, no unknown/failed/missing/duplicate entries and process exit0. Empty target images are recorded as empty; an entire zero-pass batch is refused. Nested child stdout remains in raw stdout for diagnostics, but is never a count source. Existing fixtures that already write child-specific logs retain them; this runner does not intercept grandchildren or claim to create separate streams for arbitrary test-spawned children.

`--logfile` is supported by the tested stable native toolchains, but upstream labels it deprecated. The contract fails closed if it is unavailable or the format changes. It does not fall back to parsing interleaved stdout. Full stdout remains preserved, including child summaries and errors. The runner also checks strict clippy, Python verifier tests, actual default feature-gate, doc tests, and final input/image hashes.

The receipt explicitly excludes OS-loaded module identity, GUI input, ABI/package/resource/signing and release authorization. Those are separate #86/package or platform probes. Local `verify.ps1 -Release` means native release-profile checks; dedicated `verify-windows-resources.ps1` and `verify-linux-compat.py` remain the package gates. CI still runs them separately. CI job cancellation or outer timeout can cut off a receipt; absence of terminal JSON is incomplete evidence, never a pass.

## Verification performed

- Linux and native Windows each passed31 Python tests:18 new runner tests plus13 existing Linux-compat verifier tests. Existing13 were not weakened.
- Parser/control tests reject missing/duplicate members, child-summary text, failed/nonzero runs, ignored-as-pass, zero enumeration mismatch, feature/profile/target/image mistakes, existing output reuse and timeout. Wiring tests verify both CI targets call the shared script, tag-only trigger remains and dedicated gates remain.
- A real dependency-free Cargo fixture exercised the complete runner on both platforms in release mode: three all-feature test images (library3 passed/1 ignored, two empty images), a separate default CLI/gate1 passed, real doc test1 passed, strict clippy and fmt. Six actual Cargo artifacts per platform were SHA-checked after run.
- One child deliberately prints a forged `test result: ...777 passed` summary. It does not alter the parent's3-pass count. The child/helper execution is not counted again.
- A real failing Rust assertion on Linux returned libtest101; the runner returned1 and wrote status FAIL. Original stdout/stderr, parent logfile and stage receipt remain. This is a deliberate negative control, not a product regression failure.
- The final Windows run used the actual PowerShell wrapper. Same final verify.py SHA `256ca28c9bec6f7ce2c052a372c247d001d8a37c9ac201f7dd133c42693ef1ad` executed on both hosts. Controller304 originals were rehashed on3dv0; both platforms' memberships, raw phase receipts, artifact hashes and input stability were independently recalculated.

Evidence root: `artifacts/3dv0-main-development/verify-runner147-v1/`. Acceptance SHA `63b9fc0b62d31df76189b87bd03c0b08b2b724270dba92b465669a0d62143e36`. Pre-edit CI/local wrapper/releasing originals are pinned at backup ID `backup-ced5dcfd-8e20-47b8-8988-80fc11e1ccd0`. Initial debug smoke, later release smoke, and expected-failure controls retain distinct directories. Tool/schema/read errors are recorded in `tool-errors.json`; they did not mutate product Rust/Cargo files.


## Feature metadata follow-up

After the QUIC fallback native matrix froze, the two-file verifier correction was integrated separately. The earlier runner rejected a successfully built `fleet-quic` image because its expected feature list predated QUIC. The fixture now reproduces that rejection on Linux and native Windows, while the corrected runner completes all-feature 3/0/1, separate default 1/0/0 and one doctest on each host. The active checkout passed 35 Python verifier tests. Replaying the original Ferroc Cargo records matched all 20 artifacts per platform by target and SHA-256, and rejected 10 wrong-feature controls per platform. Replaying artifact selection does not re-execute the frozen product tests.

Evidence: `artifacts/3dv0-main-development/quic-verifier-integration-v1/acceptance.json` (SHA-256 `80f889682670080d20fd78023744fdb7866de0e453f03f66ba7aa62e3e9f794b`). The managed two-file preimage `backup-55c846f8-1f5d-4311-ad62-483574f49ca1` was read back. The checked-in workflow, packaging features, product inputs and staged changes were unchanged. This follow-up does not certify the Windows debug time budget or a formal tag CI run.
All226 product inputs remain unchanged. These are verification-tool acceptance results, not a new ferroc full run or successful tag CI. The first current-source use of the new runner at full scale belongs to #86. The later #89 native Windows capacity and original-contract review close that predecessor at its bounded scope; physical-device/power-loss risks remain documented for the release risk review.
