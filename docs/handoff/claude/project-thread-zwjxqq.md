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

- Handoff file created (this commit).

## Next

1. Add the section "Evolution roadmap (v7.5 audit)" to doc 03, after the universal
   import v4 track, and a pointer from the Phase 12 row.
2. Run `cargo xtask check-english`, `cargo xtask check-links` and `cargo xtask check-file-size`.
3. Compare every item identifier, dependency and count against the approved
   roadmap tables (`evidencias/tabelas/itens.tsv` of the Pass 4 report).
4. Wait for Paulo's review. When he approves: delete this file in the last commit
   and mark the pull request ready.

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

- None so far.

## How to check

```sh
cargo xtask check-english
cargo xtask check-links
cargo xtask check-file-size
```

## Reversal

Revert the commits of this branch. Nothing else depends on the text until the first
wave item starts.
