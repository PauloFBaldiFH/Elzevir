Goal: Return from a filtered Studio library to page one with its display settings.
Done: Inspected the submitted filters and order allowlist on 2beb42fa6.
Next: Reproduce empty results, test keyboard recovery, implement, verify.
Decisions: Use the existing localized clear link and a server-rendered GET.
Dead ends: A form reset would restore the submitted filters.
How to check: Run e2e/report-studio.mjs and cargo xtask ci, cargo nextest run --workspace, cargo deny check and clippy.
7d864f76f started handoff. Portuguese Chromium without JavaScript reproduced zero recovery links. Next add the link.
e99cf547f added navigation coverage. Reuse facet-clear and the validated display settings. Next run browser and workspace checks.
