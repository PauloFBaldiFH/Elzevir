# Studio Hub holdings
## Goal
Offer exact holdings by Hub without changing hubs_v1.
## Done
Reviewed Guided.pm and Guided.t, ADR 0009 and existing inventory projection, keyset paging and quantity paths. #1452 updates preference feedback elsewhere. Other locale changes concern circulation and catalog settings.
eee1d3a02 reproduced the missing projection. Added Hub holdings and the four typed measures. All 18 population tests passed.
## Next
Verify Chromium and workspace checks.
## Decisions
Version 15 uses the Hub key. Count Works and Instances before Item fanout. No new store or dependency.
## Dead ends
None.
## How to check
Run population_tests, the Studio Chromium workflow and workspace checks.
