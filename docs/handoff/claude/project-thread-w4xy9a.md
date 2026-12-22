# Handoff: E3 of the staff assistant, PR 1 (secrets, settings, limits, migration)

- **Goal.** First of three pull requests of stage E3 ([roadmap](../../architecture/ai-assistant-roadmap.md)).
  No screen yet. The server keeps the key in a file of its own, the settings of the
  AI Center in the database, applies both without a restart, and counts what left
  for the provider by function and by person. Done when the specification,
  code and tests are on `main`.
- **Done.** See the commits of the branch.
- **Next.** 1. at its turn in the migration queue (number 249), merge main and give
  the migration its final number; 2. store migration tests, clippy and `cargo xtask ci`;
  3. delete this file and open the pull request. PRs 2 and 3 of E3 and PR 1 of E4 are
  written on top of this one (bundle in the project's files, `elzevir-raias/ia/`).
- **Decisions.** One screen connection with a model per use. A table `[ai]` in
  `elzevir.toml` takes the whole decision from the screen, also with
  `enabled = false`, so there is no second lock setting. Consumption is read from
  `audit_log`, which already has who, when, function and tokens; no second table.
  The day of a limit is the library's day, not the UTC day. The key file is not in backups.
- **Dead ends.** None yet.
- **How to check.** `cargo test -p elzevir-ai -p elzevir-app -p elzevir-store`,
  `cargo test -p elzevir --lib --test ai_capture --test ai_config`, then `cargo xtask ci`.
- **Migration number.** Provisional. The lane coordination thread gives the final
  one when the whole suite passes.
