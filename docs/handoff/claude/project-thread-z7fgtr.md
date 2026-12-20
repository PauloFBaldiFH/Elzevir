# Handoff: W1-2, PR 2 (dead entries and false "coming soon" markers)

## Goal

Evolution roadmap item W1-2, second of three pull requests (PR 1 is #1302, merged). No staff
entry leads to an address nothing answers, and nothing that has a screen is marked "coming
soon". Findings E-01 (`/equipe/admin` is 404), E-04 ("New subscription" is a placeholder though
its screen exists), E-05 (the "Lists" button is disabled though `/equipe/listas` exists).
Done when the inverted Pass 1 probe (`p1_entry`) passes and every check in CLAUDE.md passes.
Exit class N2. PR 3 (the "already done" message of a repeated confirmation) follows.

## Next

1. Spec: interaction spec §22 items 6, 11, 13 and a new item 17.
2. Failing test `crates/elzevir/tests/entries/mod.rs` (module of `patrons.rs`, now at 3,000 lines).
3. `staff_bar.rs`: "New subscription" entry, `lists` flag, the Administration page and its test.
4. Checks, pull request text, delete this file.

## Decisions

- `/equipe/admin` becomes a small page that lists the registry's screens under `/equipe/admin/`
  the operator may use; the module appears for whoever may use at least one. The grouped hubs
  are W1-5a and W1-5b and are not anticipated here.
- The modules Authorities, Serials and acquisitions, and Tools stay placeholders: their hubs are
  W1-5a (E-06) and W1-5b (E-07). The test lists every remaining placeholder with the address
  that must still answer 404, so a marker cannot outlive its screen.

## How to check

```sh
cargo nextest run -p elzevir --test patrons entries
cargo xtask ci
```
