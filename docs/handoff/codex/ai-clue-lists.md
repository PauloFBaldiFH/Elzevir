# IA7n · Lists of remembered words

Goal. Accept comma-separated clues with the same public evidence, limits and refusal rules as space-separated words.
Done. #1355 passed all seven Main checks. Rechecked #1366, #1365, #1364, #1361 and #241. No overlapping paths.
Next. Specify the grammar, reproduce the refusal, add unit and HTTP tests, implement and verify.
Decisions. Only literal words. No order change, ignored conditions, provider or stored query.
Dead ends. None.
How to check. cargo nextest run --workspace --all-targets --locked, cargo xtask ci and bilingual browser checks.
aff498e2e opened #1367. Specified comma lists, correction and limits.
8f7789c2c specified the grammar. Chromium returned 422 and the new unit test returned NonLetters. Added HTTP and browser tests.
72443030c added regressions. Implemented comma tokens and pending separator checks. Next verify Chromium and all gates before closing.
ae69f351b added support. Both browser languages and 44 focused tests passed. Split out the HTTP comparison after the Clippy line limit, adding a no-match case.
