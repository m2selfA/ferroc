# Preview.7 history-pause test and preview.8 target-readiness correction

Actual tag `v0.1.0-preview.7`, commit `78b972ff1dd10cde8230540cf8029533afc4e371`, [run46178311906](https://github.com/m2selfA/ferroc/actions/runs/46178311906), finished with Linux success, Windows failure and publication skipped. Linux17 targets:1189/0/30. Windows17 targets:1289/1/44; library1224/1/42, natural exit101 in2066.375s, without reaching its2700s or enclosing90-minute job limit.

The only failed member was `relay::setup_control::tests::history_result_rejected_after_target_pause_does_not_claim_peer_consumption`. Original phase diagnostics showed source welcome/exit at42791/66740 microseconds-plus-one, target welcome/exit at49358/0, then no result-delivery gate within5s. The source had already exited. The original relay forwarding error was not saved; these timestamps do not establish the exact historical reason it closed.722 closed CI originals were independently rehashed on3dv0 (archive `1a5198bcbaef72851ee3e508fa2cf70b406424182e85cbaa78433fe2362a0198`). The prior network observer interruption is separate from this actual failure.

## Static chain and controlled result

The fixture queued a source offer before connecting either peer, then spawned source and target sessions concurrently. After its own negotiated welcome, the source may send the queued offer. `history_relay::recipient` requires the target to be in the authenticated live registry with history negotiated; an absent recipient causes forwarding failure and source connection close. Relay registration precedes target welcome. The neighboring `real_agent_sessions_drive_history_backend_over_authenticated_ws` positive fixture already waits for target `AgentEvent::Connected` before connecting the source; this negative fixture omitted that prerequisite.

An isolated old-condition test delays target connection2000ms while leaving source-first launch and the original5s result gate. Both platforms reproduce source connection failure before target welcome and then the expected result-gate assertion. The new failure cleanup preserves the actual source session return (`relay closed connection`) and joins the owned tasks. For example, Linux source welcome/exit18770/23927 precedes target welcome2018923 microseconds-plus-one. This demonstrates the startup race in the controlled fixture; it does not fill in the missing original CI relay error.

## Minimal fixture correction

Only this function in `src/fleet/setup_relay_tests.rs` changes:

- Start target first and use the existing observed `AgentEvent::Connected` callback to signal its actual negotiated welcome. `Notify::notify_one` retains the permit if notification precedes the wait.
- Wait at most5s for that fixture prerequisite, then start the source connection. The original source backend and queued offer still exist before either connection; this does not convert the test to post-connection backend creation.
- Keep the original **5s result gate**, both **8s outcome waits**, result-delay injection, target-pause/disconnect actions, `TargetReplyWritten` requirement and rejection of source historical observation unchanged.
- On setup/result-gate failure, stop and join owned tasks and shut down fixture runtimes before panicking, preserving real session errors without adding a product callback or protocol message.

The test-only target-start delay defaults0 and rejects values above3000ms. No product implementation, relay offline refusal, authorization, signature, ACK interpretation, buffer or runtime deadline changes. `TargetReplyWritten` remains local writer completion rather than proof that the source consumed a result; original DATA ACK semantics are unchanged.

## Validation and provenance

Each platform ran one expected old-condition red, the corrected2000ms delayed case, the ordinary corrected case, three adjacent real-session/protocol cases and25 backend cases. Corrected results are **29 unique cases,0 failures**, plus one repeated delayed execution of the same pause case. Strict all-features/all-targets Clippy and format checks passed. Green diagnostics prove target welcome before source welcome and both sessions still live at the result gate.

Windows uses native Rust1.98 debug and the default stack. Red PE SHA `5406cc6d29a713963c3819ca8f7c8cc8924cabd9ce36a469404ab9575bce992a`; candidate PE `25cc932d10b9507f7b5290be280aeaedf296f25425ebe728e060508e03241e09`. Linux red ELF `6d291a6dfca78b52706226c19fe47a055b9906055e8fa4c4201d86d51a2a3db3`; candidate ELF `fbdaeae36bb1534843e78cc702100ae7208e5c3d21d70e970c1b93d809b1d6d9`. Each role uses an independent target directory; root compiler artifacts must be `fresh=false`, point to the exact isolated source and hash-match the executed image.

Both platforms' test file matches SHA `bdbe2cc1dcecdeb125ef696902b365b4dff9c2abf80493b682dcdc10ab41f95d`. Archive comparison confirms all other files unchanged, and a function-boundary comparison confirms every other test in that file unchanged. The first whole-file read was truncated before the target function; an explicit bounds check rejected it before writing. The subsequent targeted read and precise edit preserve the rest of the file.

Evidence root `artifacts/3dv0-main-development/preview7-history-ready-v1/`: Windows74 originals were replayed on3dv0; Linux73 originals were replayed on the Windows controller. Windows archive SHA `ac3637837290c7abc790098b0d4dc7b137bf3efad8c823c54f27a460001e4979`, acceptance `a5ece0579d2c1aeb1f0cb39da91ab8c7b61685e70c34fe02376173a4d37fc6ac`; Linux archive `8d55cad367d0bf0eb3ec471a10ba13374819bcf7f183983b88e139e7fdb2f2d2`, acceptance `9f094446f051badbc9302909761cc7695d193e0b93390ff582174c74e9b21bdc`.

This closes the bounded fixture-startup prerequisite. Preview.7 stays rejected. Actual successor full tagCI and final-package qualification remain required; no production service is changed and no old tag is moved.
