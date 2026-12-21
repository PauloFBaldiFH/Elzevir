# IA7u guided Item call numbers

Goal: Preview a whole Item call number in English or Portuguese using the public row.
Done: checked ebf3c95e2, the only caller and concurrent paths. No overlap.
Next: prove refusal and matching, implement markers, verify preview and workspace.
Decisions: keep punctuation and spaces. Only classification supports prefix search.
Dead ends: none.
How to check: run `cargo nextest run -E 'test(guided_discovery)'` and the staff guidance browser scenario.
