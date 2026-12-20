# IA7m · Explicit approximate spelling in guided search

Goal. Find titles, contributors and subjects despite typing mistakes using the manual public search mode. Preserve filters and operator spelling.
Done. Rechecked bb53dc749, #1327 merged. Three later Main runs passed. No paths shared with #1342, #1341, #1338 or #241. Leave shared translations, registry, reporting and catalog preview with their owners.
Next. Specify the grammar and limits, reproduce the failure, add tests, implement and verify.
Decisions. Use the public approximate mode only on explicit request. Keep ordinary queries, remembered words and exact comparisons unchanged.
Dead ends. None.
How to check. cargo nextest run --workspace --all-targets --locked, cargo xtask ci, browser checks and the guided_discovery fuzz target.
bd975fbd3 opened #1344. Specified three fields and guarded against words dropped by the public analyzer.
c9675d575 documented the syntax. The previous browser returned 422. The new parser test failed with no plan. Added manual search and keyboard regression tests.
4a8dd23c4 added failing regressions. Implemented explicit modes and the analyzer guard. Updated fuzz checks and guide. Next verify browser and workspace before review.
