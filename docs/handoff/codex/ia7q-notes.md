# IA7q

Goal: let staff search for plot details through the public Notes row.
Done: confirmed #1412 merged, checked current branches and paths on 33ee4193b.
Decision: keep the public summary and notes scope. Never suggest summary alone.
Dead ends: none.
Next: specify, reproduce, implement and check the existing bilingual preview.
Check: cargo nextest run -E 'test(guided_discovery)', CLAUDE.md gates, browser smoke test.
25cec9bc8 opened the draft. New interpreter test failed with no plan. Added real public index, browser and fuzz coverage. Next map the explicit markers.
a0c08bd2b specifies the behavior. Mapped the four field names to RowField::Note. Next check CI, focused tests, and fuzz.
