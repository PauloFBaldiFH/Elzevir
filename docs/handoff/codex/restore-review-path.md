# Personal restore review path

Goal: reproduce the Windows mismatch and use the panel's path preparation in the author sections test.
Done: checked main 2beb42fa6, open PRs, panel review and locked restore. No overlap.
Decision: keep production checks intact. Exercise a noncanonical path on every platform.
Dead ends: none.
Next: reproduce the refusal, align the fixture, check all four combinations.
Check: cargo test --locked -p elzevir --bin elzevir cli_and_personal_restore_preserve_managed_and_file_sections and CLAUDE.md gates.
a86cc3715 opened the draft. Using a dot parent reproduced restore_before_swap at line 93 on Linux. Applied the panel normalization. Next check restore tests and CI.
