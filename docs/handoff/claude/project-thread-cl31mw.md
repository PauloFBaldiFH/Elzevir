# W3-16, part 1: the public visibility rules

**Goal:** rules that hide copies from the public, decided in the database, with the inverted probe over every public path. Specification: `docs/specs/catalog/opac-visibility.md`, section 1a. Done when the checks of CLAUDE.md pass and the pull request is open and ready.

**Done:** the specification.

**Next**

1. Migration (provisional 241, `opac_rules.sql`): tables `opac_item_rules` and `opac_settings`, views `opac_hidden_items` and `opac_hidden_instances`, triggers.
2. `elzevir_app::opac_rules` (types, command) and the store's `opac_rules.rs`.
3. The readers: `InstanceView::hidden_by_rule`, `ItemView::opac_hidden`, every public query reads the views.
4. The index: two documents for an Instance with some Items hidden (`opac_hidden` = 0 everyone, 1 staff only, 2 public only).
5. Tests, checks, migration number from the shared queue, delete this file, open the pull request.

**Decisions**

- The manual flag stays apart from the rules: the staff form and MARC export read only the flag.
- A pending effect that hid an Item carries `hid_copy`, so that a loan never takes a record out of the results.
- A record with online access or a published deposit is not hidden because of its copies.
- The exempt patron categories and the Koha switch are part 3; the screen with its preview is part 2.

**Dead ends:** none yet.

**How to check:** `cargo nextest run --workspace -E 'test(opac)'`, then the full list of CLAUDE.md.
