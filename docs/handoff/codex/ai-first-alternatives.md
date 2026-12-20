# IA7l · Alternative values in the first search field

Goal. Let staff try more than one remembered value of a field while applying the remaining filters to all alternatives.
Done. Rechecked adeed3633, including #1325 which fixed the two missing History screens. check-entries passes. No overlapping paths with #1326, #1324, #1323, #1320 or #241.
Next. Specify the grammar, test the rejected request and its manual OPAC equivalent, implement and validate.
Decisions. Only a bare or between quoted values of the initial field. Reuse the existing mode and public rows. Keep shared OPAC and report work separate.
Dead ends. None.
How to check. cargo nextest run --workspace --all-targets --locked, cargo xtask ci, browser checks and the guided_discovery fuzz target.
03ab6861c opened #1327. Specified first-field alternatives and refusal of later OR.
ead4c7f33 specified the grammar. Chromium returned 422 and the first unit test failed with no plan. Added regression, index and browser tests.
94f325a10 added tests. Implemented the initial group with existing public rows and extended the fuzz checks. Next run the full gates, inspect the browser and close the handoff.
