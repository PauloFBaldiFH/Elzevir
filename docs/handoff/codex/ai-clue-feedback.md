# IA13g · Recovering from refused remembered words

Goal: explain the first failed clue rule in staff help, keep the input editable and return no request text.
Done: IA7i (#1280) merged with all seven Main checks passing. Starting at 8b21a40ab. #1279 merged. Checked #1284 (private pages), #1285 (scenarios) and #241 (panel). No overlapping paths. Leave the web router and privacy policy with #1284.
8d3540b34 opened #1286. Chromium showed one generic message for seven different refusals in both locales. Specified fixed localized guidance and no echo.
cc61d9570 specified feedback. Added grammar, real endpoint and keyboard regression tests.
a785ddd54 added regression tests. Implemented typed reasons, static Fluent messages, the authorized JSON refusal and keyboard recovery. Covered delayed response bodies.
8272d8f70 passed the 34 focused tests. Chromium distinguished all seven cases in each language. Merged #1285 and #1284 in c433a6adf, preserving the private response layer. Linux CI exposed the changed shared help hint in the import page snapshots. The official snapshot test regenerated only data-invalid on line 74 of both pages.
Next: check the merged workspace and ordinary snapshot comparison. Remove the handoff before review.
Decisions: keep the grammar and search limits. The web help handler is the only production matcher of ClueError. No new endpoint, provider, storage or search.
Dead ends: none.
How to check: run the focused discovery tests, the Chromium staff journey and the workspace gates.
