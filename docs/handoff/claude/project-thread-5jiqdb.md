# Handoff: a loan rule for a new library

- **Goal:** `elzevir init` and the setup screens write one starting circulation rule; nothing changes in existing libraries or in the meaning of "no rule"; the switch from Koha leaves none of it. One pull request, opened ready when complete.
- **Done:** specification (`docs/specs/circulation/rules.md`, items 20 to 24), command `circ.set_starting_rules`, `init`, setup review line, removal in `patrons.migrate_koha_rules`, tests.
- **Next:** full checks, browser check, open the pull request.
- **Decisions:** values and what stays without a rule are justified in the specification; no migration, no policy choice.
- **How to check:** `cargo nextest run -p elzevir --test init --test koha_switch_page`, `-p elzevir-store --test circulation_rules`, `-p elzevir-panel`.
