# IA5c · Help at the digital deposit desk

Goal: explain publication, file access, versions and collection membership from the current desk focus with one verified staff listing link.
Done: #1271 and #1272 are on main with successful CI. Started on 44d7d1dac. No overlap with #241.
3af38aed4 established the handoff. Specified four topics, focus, privacy, grants and link.
adb27d986 specified the behavior. Chromium reproduced a request for generic help on a real deposit. Added browser and HTTP tests.
Next: add scoped help and run the browser and workspace checks.
Decisions: use the local help endpoint and staff session recheck. The desk and the catalog stay unchanged. No data from the deposit travels with a help request.
Dead ends: none.
How to check: contextual help tests, e2e/repository-view.mjs and workspace gates.
