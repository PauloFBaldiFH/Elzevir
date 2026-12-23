# Handoff: W4-06 part 1 (the registry of tasks and their history)

**Goal.** Lane 34 (visible operations): `W4-06` in three pull requests, then `W4-05`, then `W4-07`. This branch is part 1: spec `docs/specs/operations/tasks.md`, migration of `task_runs`, `elzevir_app::tasks::Task`, and the existing runs recorded through it.

**Done.** See the commits of the branch.

**Next.** Store and tests; wrap the run modules; notice center reads the history; checks; take a migration number in the queue; open the pull request ready.

**Decisions.**
- `daily_runs` stays as the claim of the day (same transaction as the work); `task_runs` is the history. Spec, item 8.
- The history names no patron, so nothing goes to `personal-data.json`.
- The hourly hold reminder command still runs after the day's run, because it also drops reminders that are no longer true.
- "Run now", its permission and the History of a task are part 2; until then no staff account may send these commands.

**How to check.** `cargo test -p elzevir-store --test task_runs --test notices --test hold_reminders`, `cargo test -p elzevir --lib`, `cargo xtask ci`.
