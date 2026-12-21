# CN-03c profile impact
Goal: show affected saved profiles in section comparisons and reject stale reviews.
Done: checked #1413 merged at 33ee4193b, ADR 0024 proposed. Shared locale and
staff script work in #1429, #1430 and #1431.
Next: test the preview and the writer. No activation or generation changes.
Decision: fingerprint the sorted profiles that use this section, including their settings.
Dead ends: none.
Verify: catalog_settings and catalog_settings_page tests.

9103de734: red test reproduced missing names in the HTTP response. Writer test
failed to compile until the reviewed impact existed. Implemented shared
selection, digest comparison in the transaction and bilingual preview.
Chromium component check with simulated responses passed in both locales.
Next: check cargo tests and lint, then update the roadmap. No write route.
