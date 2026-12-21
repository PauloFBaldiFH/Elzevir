# CN-03c profile impact
Goal: show affected saved profiles in section comparisons and reject stale reviews.
Done: checked #1413 merged at 33ee4193b, ADR 0024 proposed. Shared locale and
staff script work in #1429, #1430 and #1431.
Next: test the preview and the writer. No activation or generation changes.
Decision: fingerprint the sorted profiles that use this section, including their settings.
Dead ends: none.
Verify: catalog_settings and catalog_settings_page tests.
