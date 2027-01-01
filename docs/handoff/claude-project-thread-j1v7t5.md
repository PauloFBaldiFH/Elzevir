# Handoff: code quality audit, batch 5

**Goal.** Three subjects, one commit each: what the switch from Koha says of the rows it leaves out (B26, B28, B29, B31); names with accents in order and compared in one way (B20, K3); the notice that a file was already imported (B17). Done when the checks pass and Paulo approved the batch. **No pull request opens before Paulo's approval.**

**Done.** Nothing yet.

**Next.** The switch from Koha, the names, the file already imported, then the whole suite and the explanation for Paulo.

**Decisions.**

- No migration in this batch: the order of names is taught to the connection when it opens, and the file already imported is found with what the batches keep today. If that is not enough, stop and ask Paulo.
- A register that already has two names alike keeps both; only the next one is refused.

**Dead ends.** None.

**How to check.** `cargo nextest run -p elzevir-app --test koha_migration`, then the list in `CLAUDE.md`.
