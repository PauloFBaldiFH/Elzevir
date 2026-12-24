# ADR 0037: Competing small codes by coverage, one-to-one references for review

- **Status:** proposed (2026-12-24), for Paulo's approval. Nothing in it is
  built before that approval.
- **Origin:** items 2 and 4 of the step 4p proposals, which Paulo chose on
  2026-12-24 ([holdout.md](../evidence/import-v4/holdout.md), "Proposals and
  Paulo's decisions"). Item 3 (keep ADR 0022's 5% distinct share) needs no
  record here; item 1 was a script fix.
- **Touches:** key discovery version 3 in the
  [structural inventory](../specs/catalog/structural-inventory.md) and the
  alternatives of [ADR 0036](0036-import-step-5-review-and-binary-sources.md)
  (5a).

## Context

Four of the six references the blind run left `ambiguous` share one cause:
the parent is a small code table (4 branches, 8 staff, 60 publishers), and
other key columns that number from 1 hold the same codes, so the child's
values sit in every one of them with almost the same weight. Values alone
still tell them apart in one way: the child uses every branch code (4 of
4), while it uses only 4 of 260 fine numbers. The rule that no label
establishes a match stays; this uses values only.

A fifth miss is a one-to-one reference (`fin_mlt.mov_ref` →
`mov_emp.mov_id`, each loan has at most one fine). A one-to-one pair stays
`ambiguous` by design, because it cannot be told from two tables that
number their rows the same way. Since 5a, every ambiguous child key is
already offered to the operator as alternatives; what is missing is a way
to see that this key has one parent and no rival.

## Decision

1. **Coverage tie-breaker (definition `keys-2`).** For a many-to-one child
   key (its nonblank values repeat) whose pairs compete for two parents or
   more, compute for each parent the share of the parent key's distinct
   values that the child uses. When one parent's share is at least 90% and
   every other competing parent's share is at most half of it, that pair
   no longer counts as competing and is assessed by the other rules as
   before: it can become `candidate`, or `candidate_with_orphans` within
   ADR 0022's bands, or stay `ambiguous` for another reason. The other
   pairs stay `ambiguous` and remain offered as alternatives. One-to-one
   child keys and keys with one parent are not touched. The report names
   the definition (`weights: "keys-2"`), as any change to these numbers
   must, and each resolved pair reports its share and the runner-up's.
2. **One-to-one references for review.** No change to key discovery. In
   the proposal's alternatives (ADR 0036, 5a), a child key with exactly one
   parent and no competing pair is marked `sole` and listed before the
   others, so the operator sees it as a single yes or no. Choosing it works
   as for any alternative, with `"chosen": "person"`.

## Estimate (development data, not blind)

[coverage_estimate.py](../evidence/import-v4/holdout/coverage_estimate.py)
applies rule 1 in Python to committed predictions and their CSVs, without
the engine's other rules:

| Data | Keys resolved | In the oracle | Not in the oracle |
| --- | ---: | ---: | ---: |
| Blind run 1 conversion (no longer blind) | 5 | 4 | 1 |
| OpenBiblio, SLiMS, synthetic SQLite | 0 | 0 | 0 |
| Tramavelho Q7 | 0 | 0 | 0 |

The four in the oracle are 4 of the 6 blind-run misses. The one not in the
oracle is `mov_emp.fil_ref` → `fil_unid.fil_cd`: each loan does name its
branch, but the answer key lists that column only inside the composite
reference to the copy, so the score counts it as wrong. With rule 2, six
keys of that run are `sole`: two are true references, the one-to-one miss
`fin_mlt.mov_ref` and the orphan-spread miss `lnk_obr_tema.tema_ref`, and
four are not (for example `rsv_fila.rsv_id` → `fin_mlt.mlt_id`, two
numberings of the same size). So `sole` puts a key first; it does not say
the key is right. The true gain can only be measured blind, on a new dump
made outside the repository, as step 4p was.

## Out of scope

- Column names as evidence, in any form.
- ADR 0022's bands and the distinct-orphan share (Paulo, 2026-12-24: keep).
- Composite child keys; the estimate found no case that needs them.

## Consequences

- A small code table no longer hides behind other key columns that number
  from 1, when the child uses nearly all of its codes and the others only a
  small part.
- A child that uses only a few codes of a small table stays `ambiguous`;
  the 90% share is chosen so that a sample of codes is not enough.
- The specification change that brings `keys-2` also says whether the
  key discovery version recorded in a recipe's engine moves with it, so
  that a recipe proposed under `keys-1` is re-proposed by the engine-change
  rule of the recipe spec.

## Question for Paulo

Approve rule 1 (`keys-2`, 90% share and the half margin) and rule 2 (`sole`
alternatives first), or one of them?
