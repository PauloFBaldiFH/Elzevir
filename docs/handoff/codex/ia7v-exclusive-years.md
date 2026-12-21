# IA7v open publication intervals

Goal: accept two strict year bounds as one period, preserving all filters.
Done: reviewed 5c462c618, #1472 merged. No overlapping paths.
Next: failing tests, parser, validation.
Decisions: convert to the existing inclusive public bounds once.
Dead ends: none.
How to check: run guided_discovery tests, staff-login and the workspace gates.
After 77d5450e7: strict interval test failed on the missing plan. Search, browser and fuzz cases added.
Implemented after 6f8d3aeed. Reused bound validation. Running guided tests and CI.
