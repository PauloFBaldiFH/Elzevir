# Lane 26: the block editor of reports (RS3-01 to RS3-06)

- **Goal.** Phase R3 of [ADR 0027](../adr/0027-compiled-report-queries.md): cards `RS3-01` to `RS3-06` of doc 03, one pull request at a time on this branch. This file covers the pull request being written.
- **Now: `RS3-01`.** Blockly 13.5.1 served by Elzevir, its rules as a style sheet file, the renderer that adds no style, and the browser test that fails on any policy violation. No page loads it. Done when every check of `CLAUDE.md` passes and this file is deleted in the last commit.
- **Decisions.** The library's file is kept as published (hash in `assets/README.md`). The style sheet is written by `e2e/blockly-style.mjs --write` from the library, and the browser test compares it again. The library needs its messages to start; they come from Fluent in `RS3-03`, so the test fills them with their own names.
- **How to check.** `cd e2e && npm run report-blocks -- ../target/debug/elzevir chromium firefox`, then the checks of `CLAUDE.md`.
- **Next.** `RS3-02` waits for `RS1-08` on `main`.
