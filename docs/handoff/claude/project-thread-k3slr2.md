# Handoff: W2-20 PR 2 (`opacitemholds`)

## Goal

Evolution item W2-20, PR 2 of 3: the circulation rule `opacitemholds` decides on the OPAC
and the API (N: no Item choice; Y or no rule: choice; F on any Item the patron could hold:
record hold not offered), class N3 with the oracle recording of six cases. Lane prompt:
`/mnt/project-files/elzevir-raias/raia-15-reservas.md`.

## Done

- Domain `hold.rs`: `OpacItemHolds`, `HoldChoices`, `hold_choices`, refusals
  `ItemChoiceNotAllowed`, `ItemChoiceRequired`; `HoldRequestFacts.placer`.
- `rule_effect(Opacitemholds)` is `Decides` (39 decide, 5 stored).
- Store `holds::hold_choices` and `LoanDesk::hold_choices`.
- OPAC form (radios), API optional `item`, refusal keys, Fluent en and pt-BR.
- Oracle script `tools/koha-parity/opac_item_holds.pl`, recording
  `crates/elzevir-store/tests/data/koha-opac-item-holds-oracle.tsv`; test binary
  `crates/elzevir-store/tests/hold_rules/` (PR 1's `holds_on_shelf.rs` moved into it).
- Web test `crates/elzevir/tests/opac_item_holds/mod.rs` (module of `patrons.rs`).

## Next

1. Run the web tests, then specs (holds.md 4.9, rules.md, patron-account.md 21, api.md 16),
   the full checks, delete this file, open the PR ready.

## How to check

`cargo test -p elzevir-store --test hold_rules`; `cargo test -p elzevir --test patrons opac_item_holds`.
