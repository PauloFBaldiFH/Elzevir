# Handoff: `W7-01`, pull request 2

- **Goal:** the commands, exports, and filters of a module that is off are refused or absent ([modules.md](../../specs/operations/modules.md), items 14 to 20).
- **Done:** registry field `commands`, `WriteRefusal::ModuleOff`, shared switches in `StoreConfig`, exports, filters, tests, specification.
- **Next:** the checks, then the pull request; then pull request 3 (stored choice, screen, History, items 21 and 22).
- **Decisions:** a filter of an absent module finds nothing instead of being dropped, so a batch is never wider than its search.
- **How to check:** `cargo test -p elzevir --test modules`, `cargo xtask ci`.
