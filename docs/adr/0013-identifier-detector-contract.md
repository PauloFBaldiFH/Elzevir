# ADR 0013: Identifier detector contract with weighted evidence

- **Status:** proposed on 2026-12-16 for roadmap step 4i, awaiting Paulo's
  review. No code changes until it is accepted.
- **Specification:** [structural inventory](../specs/catalog/structural-inventory.md),
  section "Identifier detector contract (version 4, proposed)".
- **Basis:** [audit part B](../evidence/import-v4/audit/part-b-findings.md)
  (B-02 and B-12) and part C, sections 3, 4 and 7 (PR #1020). The roadmap
  in part D (PR #1021) names this step 4i.

## Context

Phase 4h inspects every column for ISBN, ISSN and DOI values
(`crates/elzevir-app/src/import/evidence/identifiers.rs`). It has three
weaknesses that later steps would inherit:

1. **One hypothesis per value, chosen by length.**
   `Scheme::recognize` tries DOI when a value starts with `10.`, ISSN for 8
   or 9 characters and ISBN from 10 characters up. A value never counts as
   evidence for two schemes, and nothing counts against a scheme. A 979-0
   ISMN is read as an ISBN (B-02, inference side).
2. **Hard rules in place of weights.** `Column::corroborated` lets a header
   that names the destination corroborate on its own, so one row with a
   chance checksum is "likely" (B-12: 82 of 1,000 random one-row columns
   with an `isbn` header). The thresholds are scattered constants, so a
   reviewer cannot see why a column was proposed.
3. **No version for the detectors.** The evidence `VERSION` covers the
   whole inventory, not the rules of each detector, so a recipe (step 4k)
   could not name the rules its review was based on.

Part C compared Fellegi–Sunter weights (Splink), the OpenRefine
reconciliation candidate shape and column type detectors (Sherlock, Sato,
Doduo). Trained models need weights and, for Doduo, a transformer; they stay
out of the inference core.

## Decision

1. **Every value is tested against every scheme.** A detector reads the
   whole trimmed cell and returns, for each scheme, the features it
   observed. A value can support one scheme and refute another. No scheme
   is chosen by length alone.
2. **Features are named and weighted.** Each feature has an m probability
   (how often it is seen when the column really holds that scheme) and a u
   probability (how often it is seen by chance). Its weight is
   log2(m / u), kept as an integer number of centibits so results are the
   same on every platform. Weights add up. A feature with u = 0 for a
   scheme refutes it: the scheme cannot be proposed for that column while
   any value carries it (for example the 979-0 prefix against ISBN, or the
   all-zero ISSN).
3. **Distinct values, not cells, carry value evidence.** A repeated
   spelling adds coverage but no further weight, so three copies of one
   value cannot look like three independent examples. The distinct set is
   bounded (part of the definition) and saturates without error.
4. **The score is a sum with a prior.** For each column and scheme:
   score = prior + header weight + the weights of the distinct values'
   features. The prior is log2(λ / (1 − λ)) for a fixed λ, the share of
   identifier columns expected among all columns. A header label is one
   feature among others; it never corroborates on its own.
5. **Acceptance is a separate policy.** `Assessment::Likely` needs the score
   to reach the threshold *and* the existing vetoes to pass (half the rows
   filled, every filled cell supported, one destination, no competing
   position, no record probe). The score never writes anything and no
   assessment authorizes a write, as today.
6. **The definition is versioned data reviewed like code.** One Rust
   constant per scheme lists its features with m, u and their weight, plus
   the prior, the threshold, the distinct cap and a definition version (for
   example `identifiers-1`). It is not configurable in `elzevir.toml`:
   results must not change between libraries. Any change to a value bumps
   the definition version. The values are frozen before the holdout of step
   4p.
7. **The output is a list of hypotheses.** Each column reports, for each
   scheme with at least one supporting or named feature, a hypothesis with
   the destination, the score, the features with their counts and weights,
   whether a refuting feature was seen, and the policy decision. Like today
   it holds counts only: no values, labels, examples or digests. Staff shows
   the features as a list of signed contributions ("waterfall"), so a
   reviewer sees why a column was proposed.
8. **Versions are bound.** The evidence `VERSION` goes from 3 to 4, and the
   inventory names the detector definition version. A field plan reviewed
   under version 3 needs a fresh review, as 4h already requires for version
   changes. The phase 4h counters stay in version 4 so Staff keeps working
   while the review moves to hypotheses; removing them is a later version.
9. **Scope.** Only ISBN, ISSN and DOI move to the contract in step 4i. New
   detectors (ISMN, LCCN, OCLC number, local accession numbers) come in step
   4o. The domain rule that accepts 979-0 as an ISBN (B-02) is a separate
   decision; this ADR changes only what inference proposes.

### Illustration

The numbers below show the shape of the arithmetic, not the frozen values.
The PR that moves ISBN to the contract sets them and lists every test whose
expectation changes.

| Feature (ISBN) | m | u | Weight (bits) |
|---|---|---|---|
| Prior, λ = 0.05 | | | −4.25 |
| Header names ISBN | 0.9 | 0.02 | +5.49 |
| Distinct value, valid ISBN-10 check digit | 0.99 | 1/11 | +3.45 |
| Distinct value, invalid check digit | 0.01 | 10/11 | −6.51 |
| Value starts with 979-0 | — | 0 for ISBN | refutes |

With a threshold of 10 bits, a header and one chance checksum give
−4.25 + 5.49 + 3.45 = 4.69 and stay "ambiguous", which closes B-12. A
header and three distinct valid values give 11.59 and can be "likely". An
unlabelled column needs more distinct values than today before it is
proposed; the ISBN PR measures how many.

## Consequences

- B-12 is closed by the arithmetic instead of another special case, and
  the inference side of B-02 by a refuting feature.
- Reviewers see the reasons for each proposal, and the recipe of step 4k can
  name the detector version it was reviewed under.
- Some 4h expectations change, mostly small unlabelled tables. Each change
  is listed in the PR that causes it.
- The weights are hand-set estimates, not calibrated probabilities. The
  measurement PR of step 4i records the false-positive rate on synthetic
  numeric columns (telephone numbers, enrolment numbers, 8 and 10 digit
  accession numbers) in the evidence README. Step 4p tests them on a
  holdout that the weights never saw.
- The independence assumption of Fellegi–Sunter does not hold exactly (an
  ISBN-13 prefix and its check digit are related). Summing distinct values
  rather than cells, and a high threshold, limit the overconfidence.

## Alternatives considered

1. **Patch B-12 only.** Require three checksum-valid examples even with a
   header, as part B proposed. Smallest change, but it adds one more hard
   rule, does not fix one-hypothesis-per-value and leaves no detector
   version for recipes.
2. **Trained column classifiers.** Sherlock-style features with learned
   weights, or a transformer. Rejected for the core: they need training
   data and weights the project does not have, results would be harder to
   explain, and models stay off the local machine. A model can still be an
   external draft source behind the AI port.
3. **Floating-point scores.** Simpler to write, but serialized scores could
   differ between platforms and compilers. Integer centibits avoid that.
