# IA7o · Publication decades in guided search

Goal. Expand an explicit four-digit publication decade into the ordinary inclusive public year range.
Done. #1367 passed seven Main checks. Rechecked 1d1dbb3a7 and open #1384, #1383, #1382, #1381, #1380, #1379 and #241. No shared paths.
Next. Specify the accepted syntax, reproduce the refusal, add tests and implement.
Decisions. No inferred century, new provider, field or search API.
Dead ends. None.
How to check. Run guided discovery tests, browser, fuzz target, cargo xtask ci and full workspace checks.
4f513a53e opened #1385. Specified decades and refusal boundaries.
3f2aeb363 specified the syntax. The old browser returned 422 and the parser test found no plan. Added year, public index and keyboard regressions.
e512b7ebe added tests. Reused bound for the first and last year. Added fuzz checks and operator guidance. Verify all gates before closing.
