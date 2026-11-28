# Linux CI NOTICE-reference package fix — task137

Applied on2026-11-25. This is a workflow packaging change only; Rust/Cargo e80/222 inputs are unchanged. No tag, workflow dispatch, push, signing or deployment was performed.

The previous Linux package step copied NOTICE but omitted its referenced `docs/licenses/windui-LICENSE-MIT`. Windows packaging already carried the file. The fix adds only two commands in the existing Linux package run block: create `docs/licenses` below the stage and copy the original WindUI license. All other workflow structure, tag-only trigger, jobs, feature flags, actions and permissions remain identical.

Exact workflow hashes: before `7c1438d0b29ec82781462a1510c1fb56d348efd5b3a3fc1d42a8e3cdea1405c2`; after `54e87d58a54309f3e1061d33d2fa402a7537d1d0a203b9286340cfdfb7144eb1`.

Executed the exact old/candidate package run blocks in isolated evidence trees with the same actual e80 Linux ELF (`59ca3edc...c41134`). Both commands exit0, but the old7-file archive has a broken NOTICE reference; the candidate8-file archive includes byte-identical license content. ELF bytes match in both. Metadata deliberately uses `LOCAL-FIXTURE-NOT-TAG`. Independent raw-script/exit/archive/member/checksum audit passed. YAML structural comparison and forward/reverse patch checks passed; actionlint is unavailable and is not claimed as passed. This is not a GitHub CI execution or a fresh binary build/runtime claim.

Task136 was sealed first: all265 originals were rechecked unchanged before and after applying the two-line edit. Its immutable auxiliary workflow remains the old7c14 bytes and is not relabeled as new54e8 qualification.

The managed backup tool refused because another live Node process held its store lock. No lock was deleted or process stopped. Rather than create a hand-made backup, the reversible targeted edit used the already-existing, complete, byte-identical136 sealed auxiliary original at `artifacts/3dv0-main-development/release-current222-136-v1/linux/aux-inputs/.github/workflows/ci.yml`, also present in independently returned controller originals. This replaced the initial self-imposed requirement for a new managed backup item; recovery bytes were proven before editing, and the reverse patch passes without overwriting unrelated current changes.

Evidence root: `artifacts/3dv0-main-development/linux-ci-license137-v1`. Original and candidate YAML, exact extracted scripts, old/candidate archives, actual exits, independent audit and reversible patch are retained. The current Windows debug full135 remains rejected1191/9/40 and is unaffected by this packaging-only change. Formal release qualification remains open.
