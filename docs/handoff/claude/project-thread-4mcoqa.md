# Handoff: ADR 0022 implementation (import track, before step 4p)

## Goal

Implement option C of ADR 0022 (orphan references as graded evidence):
contract in `structural-inventory.md` and `universal-import-v4.md`, the
`candidate_with_orphans` assessment in `keys::pass`, the composite
prerequisite, the proposal listing, Staff label, `keys.py score` per band,
and the non-blind Q7 measure. Done when the Q7 family's 8 true relations
are no longer `incompatible` and each goes to human review with its
orphan evidence, with every check green.

Steps 4i, 4j and 4k were already merged before this lane started (ADRs
0013 to 0015, definition `identifiers-8`, `key-scale.md`,
`import-recipe.md`), so the lane does not redo them.

## Done

- (none committed yet)

## Next

1. Spec text (structural inventory section "Orphan references as graded
   evidence", universal import point 3, recipe "Proposing and editing").
2. Engine: `Pair::orphan_values`, `Assessment::CandidateWithOrphans`,
   bands, competition, composite prerequisite; tests per ADR table row.
3. Proposal `with_orphans` list; Staff label.
4. `keys.py score` per band; Q7 measure recorded in `holdout.md`.
5. Doc 03: mark 4i to 4o merged.
6. Writer behaviour for a confirmed reference with orphans: second PR.

## Decisions

- The key inventory stays version 3; the orphan bands are a named
  definition `orphans-1` reported beside `weights`.
- Competition: a clean pair competes only with clean covers (today's
  rule, so nothing in the 0% band is lost); a pair in the 5% band
  competes with every clean or 5%-band cover.
- Paths and junctions still need clean candidates.

## Dead ends

## How to check

```sh
cargo nextest run -p elzevir-app -E 'binary(/import_keys/)'
python3 -I docs/evidence/import-v4/holdout/keys.py score ...
```
