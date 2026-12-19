# Handoff: claude/project-thread-zwjxqq

Roadmap item: `T-DOC-02` · The evolution roadmap enters doc 03.
Card: Pass 4 report of the v7.5 audit, kept outside the repository
(`../elzevir-relatorios/passe-4/40-trabalhos-transversais.md`, section `T-DOC-02`).
Analysed revision of the audit: `4c70676093de`. `main` when this branch started: `0d105fd2381d`.

## Goal

Record in `docs/architecture/03-reconstruction-strategy.md` the evolution roadmap
that Paulo approved on 2026-12-19 (decisions G-01 to G-09 of Pass 4):

- the evolution waves in the order 1, 2, 3, R, 4, U, 6, with their own numbering;
- the conformance track in place of the former wave 5;
- Phase 12 (Reports) detailed as the items `W1-9`, `W2-19` and `W4-01` to `W4-04`;
- the points of contact with the universal import v4 track;
- the product maturity milestones (alpha, beta, release candidate, stable);
- Paulo's standing product directives of the same date.

Done when: Paulo approves the pull request and it is on `main`. Documentation only:
no code, specification, ADR, decision document or Koha reference changes here.

## Before code (all on main?)

- [x] Paulo's approval of the roadmap and of G-01 to G-09 (2026-12-19, 17:20 -03:00).
- [x] Overlaps checked: `python3 -I tools/pr-integration.py overlaps docs/architecture/03-reconstruction-strategy.md`
      answered "No open pull request changes these paths."

## Done

- `f147c2d`: handoff file created.
- `2e90891`: merge of `origin/main` (`ccd97be`), which did not touch doc 03.
- `f4bd9ea`: the section "Evolution roadmap (v7.5 audit)" added to doc 03, between
  the universal import v4 track and "Order and critical path", with a pointer under
  the table of Phases 7 through 12. It holds the standing directives, the rules of
  the roadmap, the order, the 169 cards (wave 1 with a "done when" per card), Phase 12
  as interleaved items, the points of contact with the import track, and the maturity
  milestones (severity, A1, A2, Beta B1 to B12, cutover C1 to C7, release candidate,
  Stable S1 to S12, performance budgets, offer by segment).
- Checks run on that text: `cargo xtask ci` passes (layers, file size, codegen,
  deviations, preferences, links, Fluent and English). The Rust checks (`fmt`, `clippy`,
  `nextest`, `deny`) were not run locally: no code changed, and CI runs them.
- Identifiers, groups, dependencies, "before code" and exit classes of the 169 cards
  were generated from `evidencias/tabelas/itens.tsv` of the Pass 4 report, with the
  counts per prefix asserted (28, 37, 24, 4, 20, 5, 1, 3, 4, 3, and 40 cross-cutting).
  The milestone criteria were compared with `20-marcos-de-maturidade.md`.

## Next

1. Wait for Paulo's review of the pull request. It stays a draft until then, so the
   integration workflow does not merge it.
2. When he approves: delete this file in the last commit and mark the pull request ready.
3. After it is on `main`: `T-DOC-01` (extended Definition of Done in `CLAUDE.md`) and
   `T-DOC-10` (documentary coherence), each in its own pull request. No implementation
   item starts before Paulo says so.

## Decisions

- Paulo, 2026-12-19: the roadmap is approved in full with every recommendation of
  G-01 to G-09; execution starts with the documents of section 11 of the roadmap,
  `T-DOC-02` first; change only the planned documentation at this stage; present
  the pull request and wait for his approval before any implementation.
- Paulo, 2026-12-19: about 95% of Koha's functional richness is a guiding ambition;
  judge each feature case by case; every relevant functional reduction needs a
  concrete technical or library-science reason; SQLite stays the official engine,
  without coupling that would hinder a possible later move to Turso, and without
  starting that move.
- Session choice: the roadmap goes into doc 03 itself (as the card says), not into a
  sibling document, so the order of sources of truth in `CLAUDE.md` covers it.
- Session choice: the evolution waves are named "evolution wave" with `W<n>-` item
  identifiers, because doc 03 and the interaction specification already use
  "Wave 1" and "Wave 2" for the catalog interface.
- Session choice: wave 1 is listed item by item with its "done when"; later waves
  are listed by item and dependency, and each is detailed here before it starts,
  as the existing rule for phases says.
- Session choice: the earlier target recorded with Phase 6 (70% to 80%) is left as
  the record of that approval; the new section states the ambition of 2026-12-19.

## Dead ends

- None.

## How to check

```sh
cargo xtask ci
```

## Reversal

Revert the commits of this branch. Nothing else depends on the text until the first
wave item starts.
