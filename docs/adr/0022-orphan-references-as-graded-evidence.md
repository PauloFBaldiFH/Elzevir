# ADR 0022: Orphan references as graded evidence, always for human review

- **Status:** accepted, option C (Paulo, 2026-12-20, item `T-ADR-02` of
  the [evolution roadmap](../architecture/03-reconstruction-strategy.md#evolution-roadmap-v75-audit)).
  Proposed by the study `W1-10-E` of evolution wave 1 (decision D6 of the
  v7.5 audit). The thresholds and the blind protocol below are the ones
  fixed before the decision and stay as written.
- **Implementation:** an item of the import track, before step 4p: the
  contract of
  [universal-import-v4.md](../specs/catalog/universal-import-v4.md) and of
  the [structural inventory](../specs/catalog/structural-inventory.md)
  first, then the key engine, the recipe review and the per-band scoring
  of `keys.py`, in pull requests of their own. Until that merges, the
  engine keeps today's rule.
- **Implemented** (2026-12-20) as definition `orphans-1` of key discovery
  version 3: the contract in the structural inventory, the
  `candidate_with_orphans` assessment, the composite prerequisite, the
  proposal list and the per-band score. Two readings of this record are
  stated in the specification: the 20% band reads the row share ("one row
  in five"), so a pair whose distinct share alone is high stays
  `ambiguous` rather than `incompatible`; and a band 5% pair competes only
  with clean covers and with band 5% pairs whose parent key is complete
  and unique.
- **Writer step** (Paulo, 2026-12-20): a recipe foreign key may carry
  `"orphans": "leave_out"`, the person's confirmation. Within the review
  band (at most 5% of the rows and at most 5% of the distinct values
  unresolved) the recipe is offerable: an orphan link row (contribution,
  subject, place) is left out and its title written without that link,
  and an orphan Item row (no title) is never written. Both are counted
  and listed in the write review (spec
  [import-recipe.md](../specs/catalog/import-recipe.md), "References with
  orphans"). Beyond the band, or without the confirmation, the recipe
  stays not offerable. The key engine and its thresholds are unchanged.
- **Basis:** findings F1-03 and F1-04 of the v7.5 audit (Pass 1 delta,
  section 1.6), the [holdout protocol](../evidence/import-v4/holdout.md)
  and [ADR 0014](0014-key-discovery-in-one-pass.md).

## Context

Key discovery (`crates/elzevir-app/src/import/evidence/keys/`) measures,
for every child column and every candidate parent, how many child rows
have exactly one parent (`matched`), several (`multiple`) or none
(`orphans`). The structural inventory then rules that "an orphan,
duplicate or blank parent key makes the relationship incompatible"
(`Pair::assess`). The rule was written to keep false relations out, and on
the development samples it did: no wrong proposal in the baseline.

Legacy library data is not that clean. A loan points at a deleted copy, a
copy at a title removed by hand, an author link at a merged record. The
holdout protocol itself asks for a family with 1% to 3% orphan references,
because real systems have them. Under the current rule every such
relation is `incompatible` whatever the rest of its evidence says, so the
recall of the blind step 4p on that family is zero by construction.

The Pass 1 delta measured this on the Tramavelho Q7 family
(`tools/schema-discovery/tramavelho-q7`). Its 8 true relations have from
588 to 2,352 matched rows and exactly 2% orphans each. The engine proposed
none of them: 1,068 pairs, 1,042 `unmapped`, 26 `incompatible`, 0
`candidate`. A hypothesis written after looking at that data ("single and
complete parent, orphans up to 5%") selected the 8 true pairs and no false
one. That result is **not blind**: the Q7 answer key has been public since
`b2d47f5` (F1-04), and the hypothesis was shaped on the same data. It is a
reason to study the rule, not evidence that a rule works.

Three things must hold whatever is decided:

1. **No silent acceptance.** Inspection never writes, never chooses a
   mapping and never links identities. A relation with orphans is at most a
   proposal for a person, who sees the orphans.
2. **Orphans are shown, never dropped.** The count, the share and the
   first orphan row stay in the report, as today.
3. **The other vetoes stay.** A duplicate or blank parent key, integer
   coincidences, competing parents, one-to-one patterns and fewer than
   three distinct references keep their current effect. This record is
   about orphans only.

## Options

### A. Keep the rule: any orphan is incompatible

- Precision stays what it is; nothing changes in code or contract.
- Recall on any family with orphans is zero by construction, so step 4p
  measures the rule, not the engine. The labour the import track promises
  to save (relations a person would no longer declare) is not saved on
  the data libraries actually bring.
- It is the most conservative choice, and an honest one if documented as
  "Elzevir does not propose relations over dirty references".

### B. A fixed ceiling: orphans up to a share are tolerated as if absent

- Simple: replace `orphans != 0` with `orphan share > ceiling`.
- Hides the difference between a clean relation and a dirty one: both
  become the same `candidate`, and the person reviewing does not see that
  rows will be left without a parent.
- One threshold for every size of table: 5% of 40 rows is two rows, which
  is noise; 5% of 100,000 rows is 5,000 broken references.

### C. Graded evidence: orphans become their own band, always reviewed (recommended)

Orphans stop being a veto and become a measured dimension with three
bands. Each band is fixed here, before any new family is seen.

| Orphan share | Additional condition | Result |
|---|---|---|
| 0 | none | as today |
| above 0, at most 5% of the child's nonblank rows **and** at most 5% of its distinct nonblank values | at least 50 matched rows, and every other condition that makes a `candidate` today | a new assessment, `candidate_with_orphans`, never merged into `candidate` |
| above 0, at most 5%, but fewer than 50 matched rows | none | `ambiguous`, with the orphan evidence |
| above 5% and below 20% | none | `ambiguous`, with the orphan evidence |
| 20% or more | none | `incompatible`, as today |

- **Both shares.** The row share alone can be met by one frequent valid
  value hiding many distinct broken ones; the distinct share alone can be
  met by one broken value repeated on thousands of rows. Requiring both
  keeps either pattern from slipping in.
- **The 50-row floor.** Below it a 5% share is two or three rows, which
  cannot be told from chance. The floor is about evidence, not about table
  size: a small clean relation (no orphans) is unaffected.
- **Why 5% and 20%.** 5% is the ceiling of the dirty-data band the holdout
  protocol already names (1% to 3%), with margin. 20% is where one row in
  five has no parent: at that point the column is more plausibly a
  different code space that overlaps by chance than a broken reference.
  Both are conservative review thresholds, not calibrated probabilities,
  like the existing thresholds of the inventory.
- **The parent side does not relax.** A duplicate or blank parent key is
  still `incompatible`: orphans are tolerated on the child side only.
- **Competition.** A column with orphans "covers" the child only up to its
  orphans. When two parents both reach `candidate_with_orphans` for the
  same child, the pair is `ambiguous` (competing), as for clean columns;
  the one with fewer orphans does not win by that alone.
- **Composite keys.** The same bands apply to whole tuples (a tuple is an
  orphan when no parent tuple equals it). The prerequisite that a shorter
  tuple "has no orphans" before a longer one is compared becomes "is in the
  0 or 5% band", so a two-column key with 2% orphans can still lead to its
  three-column extension. A composite relation with orphans is
  `candidate_with_orphans` only if every shorter tuple inside it is in the
  0 or 5% band too; otherwise it is `ambiguous`.
- **In a proposed recipe.** A `candidate_with_orphans` relation is never
  preselected. The review screen and the CLI show the orphan rows' count,
  share and first row, and say what writing will do with them (they are
  written without the link and listed in the import report). The person
  confirms the relation explicitly, or leaves it out.

### D. A statistical test of association

- A likelihood ratio between "reference" and "overlapping code space"
  could grade the evidence continuously.
- It needs a model of value distributions that the engine does not have,
  it is hard to explain to the person reviewing, and it overlaps the
  existing coincidence rules. Not proposed for now.

## Recommendation

Option C. It keeps the guarantees of the current rule where they matter
(nothing is written or chosen without a person, the parent side stays
strict, other vetoes stay) and turns orphans from a silent zero into
evidence a person can judge. Option A remains acceptable if Paulo prefers
to state that limit openly; option B is not recommended because it hides
the orphans in the result.

## What happens at each orphan share

For a relation that meets every other condition of a `candidate` (unique
and complete parent, many-to-one, at least three distinct references, no
competing parent, not an integer coincidence) and has at least 50 matched
rows:

| Orphan share (rows and distinct values) | Today | Option C |
|---|---|---|
| 0% | `candidate` | `candidate` (unchanged) |
| 1% | `incompatible` | `candidate_with_orphans`, for review |
| 3% | `incompatible` | `candidate_with_orphans`, for review |
| 20% | `incompatible` | `incompatible` |
| 2% on a two-column key whose components have no orphans | `incompatible` | `candidate_with_orphans`, for review |
| 2% on a three-column key whose two-column prefix has 8% | not compared | `ambiguous` |

The relations of a family that use integer surrogate keys numbered from 1
in every table stay `ambiguous` under C, as they are today, because of the
competing-parent and integer-coincidence rules (see the baseline in
`holdout.md`). Option C does not promise recall there; that is a separate
question and would need its own record.

## Blind evaluation protocol

The decision is tested on data that no agent working on Elzevir has seen,
against an answer key that stays with Paulo until the predictions are
recorded. This adds to the step 4p protocol in `holdout.md` and does not
replace it.

1. **The thresholds above are fixed in this record before the family
   exists.** Changing any of them after the family arrives voids the run;
   a later change may be measured on the same data only as a second,
   non-blind run, and is reported as such.
2. **The family is made outside the repository**, by Paulo or by a model
   or person with no access to Elzevir, following the holdout protocol (a
   `mysqldump` file, 8 to 15 tables, 3,000 to 8,000 rows, fictional patrons
   only, no declared keys or indexes, dirty data) and, for this study:
   - at least 8 true relations, spread over orphan shares of 0%, 1%, 3%
     and 20%, with at least two relations in each share;
   - at least one composite key of two columns with orphans, and one
     without;
   - at least one text key and one integer key, and a numeric decoy column;
   - at least one relation with fewer than 50 matched rows.
   The answer key lists each relation with its true orphan share. The
   generator and the answer key stay with Paulo; neither enters the
   repository or any agent's workspace before step 5.
3. **Only the dump is handed over.** It is converted with the holdout
   tooling (`mysql_to_csv.py`, which reads `mysqldump` files since W1-10)
   and inventoried by the engine built from the approved code, with every
   profile disabled.
4. **The predictions are committed first**: the full predictions file,
   the conversion counts and the SHA-256 of the dump, under
   `docs/evidence/import-v4/holdout/`, in a pull request that merges before
   the answer key is asked for.
5. **Then the answer key is committed beside them** and scored with
   `keys.py score`, extended to report each orphan band separately.
6. **Measures reported**, all of them, whatever they say: relation
   precision and recall overall and per orphan band; every wrong
   proposal, by kind; for `candidate_with_orphans`, how many true and how
   many false; and the labour saved, counted as relations a person would
   no longer declare.
7. **Acceptance, fixed now.** Option C passes when, on the relations that
   no other veto blocks: in the 1% and 3% bands, recall is at least 75%
   and every proposal is a true relation or is marked
   `candidate_with_orphans` with its orphans shown; in the 20% band, no
   relation is proposed; and in the 0% band nothing that today's engine
   proposes is lost. A failure is reported as a failure, and the decision
   goes back to Paulo.

## Consequences

- With the approval: a pull request of the import track changes
  `structural-inventory.md` and `universal-import-v4.md`, then the engine
  (a new assessment and its report, the composite prerequisite, the recipe
  review), with tests for each row of the table above. The engine freeze of
  `holdout.md` moves to that merge, before any holdout data arrives.
- The baseline of the development samples is measured again and recorded
  as non-blind.
- Until the implementation merges, nothing changes in the engine, and the
  Q7 measure of 0 of 8 stays the recorded baseline.
