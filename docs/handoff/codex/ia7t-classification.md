# IA7t

Goal: open public classification searches from guided discovery.
Done: reviewed b7bdce060 after #1440, checked open work and the advanced rows.
Decision: preserve the typed number. A trailing star explicitly selects a prefix.
Dead ends: none.
Next: specify, reproduce, implement and verify.
Check: cargo nextest run -E 'test(guided_discovery)', CLAUDE.md gates and browser smoke test.
