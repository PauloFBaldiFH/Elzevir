# WebDAV recovery folder picker

- Goal. Let operators select an existing local recovery folder without silently reusing an earlier draft or promising to create it.
- Done. Reviewed main 9f3547cb7, merged #902, #1282, #1285 and concurrent #241, #1284 and #1286. Only #241 touches the runtime and translations, for unrelated administrator work. Reviewed the worker refusal and the shared export picker. Specified the recovery contract in bd8a1cf82. Local HTTPS and PTY checks in both languages reproduced acceptance of missing paths and stale multiline input. Four regressions in 440d886f0 fail on the original picker. Implemented the recovery-specific listing check, path validation, local guidance and cancel behavior. Two more tests cover child navigation and late replies. The child test exposed premature selection, fixed by treating only archive and key pickers as file selectors. All 120 panel tests, panel Clippy and cargo deny pass at 9152cbb40. Local HTTPS passed in both locales with verified downloads. The single and multipart restart and restore scenarios passed. Merged unrelated web privacy changes from #1284 in e5addd28c.
- Next. Revalidate the merged tree and run workspace gates. Remove this file before review.
- Decisions. Preserve the existing worker checks and separate export behavior. No external providers.
- Dead ends. None.
- How to check. Run cargo test --locked -p elzevir-panel. Try missing, multiline and quoted destinations from F2, then check the queue and verified download.
