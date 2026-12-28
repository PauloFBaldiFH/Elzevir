# Validate circulation rules (audit plan, step 12)

- Goal: reject unusable staff entries and report oversized amounts at cutover. Use days when the loan unit is blank.
- Done: 1298806288 reproduced the failures and recorded DEV-0055. 5ab7425f42 added the checks, money conversion, day default and report. f6be6f84f0 corrected the applied list. 4566ada52b addressed the last test lint. 4d8cccb303 integrated main at 5b41ceac6e.
- Next: wait for Paulo's explicit approval. Remove this file before opening a ready PR. No draft. Wait for merge before starting step 21.
- Decisions: keep legacy rule text. Apply the day default to new operations, including imported rules. Leave duration policy limits for step 21. No schema changes.
- Checks: formatting, Clippy for the workspace and all targets with warnings denied, cargo deny and xtask ci passed. All 1,163 selected tests passed again after the merge.
- Limits: no live Koha available. The full unfiltered workspace test run exceeds local disk capacity. Local use of recordings and fictional dumps establishes Elzevir behavior only.
- How to check: `cargo nextest run --workspace --locked --no-fail-fast --lib --test checkout --test circulation_rules --test koha_switch_page -E 'binary(=elzevir_domain) | binary(=circulation_rules) | binary(=koha_switch_page) | test(circulation_rules) | test(koha_migration::) | test(koha_switch_report) | test(koha_switch::) | test(koha_verify::) | test(rental_fee) | test(starting_rules)'`.
