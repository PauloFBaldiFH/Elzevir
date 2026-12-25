# W7-01, pull request 3: the page that switches the modules

- **Goal:** items 21 to 30 of `docs/specs/operations/modules.md`; done when the checks pass and the pull request is open.
- **Done:** store, page, History, texts, tests, browser script, specification.
- **Next:** merge the heads that hold the migration numbers before ours, renumber (`schema.rs` comment, both rewind files), checks, delete this file, open the pull request ready.
- **Decisions:** one row by module in a table of its own, so a new module needs no migration; the refusal for open obligations enters with `W6-02` or `W7-02`.
- **How to check:** `elzevir --test modules`, `elzevir-store --test opac_rules --test backup --lib`, `node e2e/modules.mjs target/debug/elzevir chromium`.
