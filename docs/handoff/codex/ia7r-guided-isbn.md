# IA7r

Goal: validate explicit ISBN requests in guided search and open ordinary public identifier filters.
Done: checked main 0569816b7 after #1432 and the open paths.
Decision: preserve the supplied number and reuse the domain validator. Never infer a second edition.
Dead ends: none.
Next: specify, reproduce, implement, verify.
Check: cargo nextest run -E 'test(guided_discovery)', CLAUDE.md gates and browser smoke test.
de99fd732 opened the draft. The new valid ISBN test failed with no plan. Added index, browser and fuzz assertions. Next validate each identifier row.
0fb0548e1 added the new tests. Validate through capture_isbn without converting the search term. Next run checks.
