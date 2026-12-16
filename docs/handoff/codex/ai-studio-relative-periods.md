# IA6d relative reporting periods

Goal: resolve local periods in English and Brazilian Portuguese into
ordinary editable circulation comparison dates, including a count filter.

Done: IA6c (#1010, f470ec7a) passed Main. Started at 06ade848 (#1011,
site only, Main running). #1009 touches identifier evidence and editing.
Leave bibliographic quality work separate while that surface changes.
No overlapping Studio paths with #1009 or #241.

Next: specify periods and write failing tests, implement the bounded
grammar and localized help, validate editor and preview, run gates,
remove this handoff before review.

Decisions: retain the explicit-date API. Inject the library date at the web
boundary. Resolve once at submission, preserve ordinary Studio controls and
limits. No change to saved definitions, grants, SQL, storage or providers.
Dead ends: none.

Check: cargo fmt --all --check, cargo clippy --workspace --all-targets
--locked -- -D warnings, cargo xtask ci, cargo deny check, cargo nextest run
--workspace --all-targets --locked --no-fail-fast, guided_report fuzzing,
Chromium in both locales.

42aa81a3 opened #1012. Specified inclusive date semantics. Installed-server
test reproduced HTTP 422 for a 30-day request before implementation. It
checks the date span without relying on the host date. Next add the pure
date resolver, parser tests, localized guidance and fuzz coverage.

b9c503d4 added the red test and specification. Implemented date resolution,
fuzz equivalence, fixed-date tests, web integration, accessible guidance
and roadmap notes. Next verify fuzzing, Chromium and the workspace gates,
then remove this file before review.

ee696eb7 passed 50,000 fuzz runs, formatting, dependency checks, BIBFRAME
extraction and 62 Python tests. Clippy flagged the expanded server test
at 101 lines. Extracted the rolling draft assertions and reran the gates.
Next verify browser behavior in two library zones and the full suites.

3315cbbf fixed Clippy. The English prose check flagged the translated
month phrase in the Markdown table. Pointed the spec to both Fluent
packs for the localized phrase list. Clippy, xtask CI and the eight
translation tests passed. Waiting on doctests, nextest and browser checks.
