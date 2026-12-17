# Universal import audit, part C: focused research

Date 2026-12-16. Read: the primary sources listed under "Sources opened" (papers, specifications and official documentation, fetched on this date), checked against `crates/elzevir-app/src/import/identifiers.rs`, `crates/elzevir-app/src/import/evidence/` (including `keys/`), `crates/elzevir-app/src/import/sheet.rs`, `crates/elzevir-app/data/import-header-aliases.tsv` and audit findings B-02, B-06, B-07, B-09 and B-12 in part B (PR #1019). No code in the repository was changed. Where a statement is my own inference rather than a claim of the source, it says "(inference)".

| Family | Primary source | License | Offline in Rust | Decision it changes |
|---|---|---|---|---|
| 1. Metanome: HyUCC, HyFD, BINDER, SINDY | BINDER, PVLDB 8(7) 2015; HyFD, SIGMOD 2016; HyUCC and SINDY papers (HPI PDFs) | Metanome tool: Apache 2.0 (README). Algorithm repository: not checked | Yes. Pure algorithms over in-memory or disk-spilled columns | Replace pairwise key lookups and fixed per-member caps (B-07) with a single value-grouping pass, bucket spilling and a declared "incomplete" result; widen composite keys beyond two columns; record null semantics |
| 2. Schema matching: Cupid, COMA, Similarity Flooding | Cupid, VLDB 2001; COMA, VLDB 2002; COMA evolution 2011; Similarity Flooding, ICDE 2002 | Papers only. COMA 3.0 CE: not stated on its SourceForge page | Yes. Name and structure matchers are pure string and graph code; thesauri are data files | One versioned header thesaurus (B-09); per-matcher scores combined by average and selected by delta; approved field decisions stored and reused as feedback |
| 3. Fellegi–Sunter in Splink | Splink topic guides (Fellegi–Sunter, term frequency) | MIT (ecosyste.ms metadata; LICENSE file not opened) | Yes with hand-set m and u; EM training also needs no labels | Identifier and key evidence as summed log2 weights with a prior and per-value counter-evidence (B-12); rare-value weighting instead of the blanket `numeric_only` rule |
| 4. Reconciliation Service API | W3C Entity Reconciliation CG, v0.2 final report and 1.0 draft | W3C Community Final Specification Agreement (v0.2) | Yes as a data shape; the protocol itself is a network service Elzevir would not call | Evidence per value and column becomes a list of candidates with features, a score and a separate `match` decision |
| 5. CSVW and Frictionless | W3C Metadata Vocabulary for Tabular Data (REC 2015); Frictionless Table Schema v1 | CSVW: W3C document use rules (no named license on page). Table Schema: not stated on page | Yes. Declarative JSON, no network needed if members are named by digest | Shape of the missing executable recipe: a source description (columns, titles, nulls, separator, keys, foreign keys) kept apart from the target mapping |
| 6. PROV-O | W3C Recommendation, 30 April 2013 | W3C document use rules (no named license in the part read) | Yes. Vocabulary only | Permanent home for "preserve" cells (B-06) and for detector, reader and recipe versions as provenance |
| 7. Sherlock, Sato, Doduo | arXiv 1905.10688, 1911.06311, 2104.01785 | Sherlock: MIT (ecosyste.ms metadata). Sato, Doduo: unknown | Features: yes, cheap column statistics. Models: need trained weights (Doduo needs a pretrained transformer) | Add a small column profile (length, character-class and entropy statistics) as counter-evidence; keep Elzevir's own BIBFRAME target list; models stay out of the core |

## 1. Metanome: HyUCC, HyFD, BINDER, SINDY

**Core idea.** Metanome is HPI's profiling framework; the README says the tool is "supplied under Apache License" and points to a separate algorithm repository that I did not open. BINDER finds inclusion dependencies (INDs), R[X] ⊆ S[Y], by hash-partitioning every column's values into buckets ("hashing ... puts the values that are equal in the same bucket"), spilling the largest attribute's buckets to disk "if less than 10% of the memory is free", then validating one partition at a time with a value-to-attributes inverted index and pruning attributes that leave every candidate. N-ary INDs are generated level-wise from valid smaller ones and re-bucketed. It ignores nulls because they "do not contribute to INDs". SINDY reaches all unary INDs in one pass: emit (value, column) cells, group by value, union the column sets, then for each column A intersect the sets that contain A; it "efficiently checks all pairs in a single pass" instead of testing candidates one by one. The paper targets a cluster and does not describe a single machine version. HyFD (functional dependencies) and HyUCC (minimal unique column combinations) alternate between sampling record pairs inside PLI clusters to find non-dependencies and validating induced candidates with position list indexes (stripped partitions that omit single-row clusters), switching when a phase's efficiency drops. Both support null = null and null ≠ null explicitly, and both have an optional Memory Guardian that gives up the largest combinations; results are then incomplete but the reported ones stay correct and minimal.

**Offline in Rust.** Yes. All four are deterministic algorithms over column values; spilling needs only files in the batch's staging directory.

**Decision it changes.**
- `evidence/keys/mod.rs` compares each child against every other table and refuses when a member exceeds 400,000 distinct entries or `MAX_LOOKUPS` (B-07, refused at 100k rows by 5 columns). A SINDY-style pass (value to column set, then intersection) produces every unary IND candidate at once, and BINDER's bucketing bounds memory by partition instead of by member. (Inference: per-bucket work with disk spill replaces the fixed caps, so the limit becomes disk and time, not a refusal.)
- When a budget is hit, report an incomplete result with what was dropped, as the Memory Guardian does, instead of a value-free refusal.
- `keys/composite.rs` models a composite key as at most two columns (`second: Option<usize>`). HyUCC's PLIs give a compact way to test uniqueness of larger combinations without materializing string tuples.
- Record the null semantics (blank equals blank or not) in the inventory `version`, since the papers show the choice changes which dependencies hold.
- (Inference) HyFD-style FDs on a single flat sheet would separate columns that are constant per ISBN or title (Instance or Work level) from columns that vary per row (Item level), which is the entity role question for denormalized spreadsheets.

## 2. Schema matching: Cupid, COMA, Similarity Flooding

**Core idea.** Cupid normalizes element names by tokenization, expansion of abbreviations and acronyms through a thesaurus, and elimination of non-content words, then computes linguistic similarity from synonyms, hypernyms and substrings. Structural similarity of leaves starts from a data type compatibility table, and the combined score is wsim = wstruct × ssim + (1 − wstruct) × lsim with acceptance thresholds. It is "schema-based and not instance-based", and the authors list learning synonyms and tuning thresholds as future work. COMA keeps a library of independent matchers (affix, n-gram, edit distance, synonym, data type, name path), stores each matcher's results as a similarity cube, aggregates them (Average "could best compensate shortcomings of individual matchers") and selects candidates; Threshold alone performed worst and delta-based selection best. Its UserFeedback matcher makes "approved matches (and mismatches) ... the maximal (and minimal) similarity", and reuse of earlier match results gave the best quality, with the caveat that composing mappings assumes transitivity and can produce wrong candidates. The 2011 evolution paper adds instance-based matchers. Similarity Flooding turns models into labeled graphs, starts from a string matcher and iterates until a fixpoint where "elements ... are similar when their adjacent elements are similar". It measures accuracy as labor saved, Recall × (2 − 1/Precision), which is negative when precision is below 0.5.

**Offline in Rust.** Yes. String matchers, aggregation and a graph fixpoint are pure code; the thesaurus is a data file.

**Decision it changes.**
- B-09: aliases live in `data/import-header-aliases.tsv` (used by `sheet.rs`) and in an inline `match` in `evidence/mod.rs::header_target` with different normalization. Adopt Cupid's split: one versioned thesaurus file (synonyms, abbreviations, languages) and one normalization function used by both paths.
- Keep each signal (header name, value pattern, data type) as a separate matcher score and combine them explicitly, selecting by distance from the best candidate rather than a single cutoff.
- Store staff decisions from the 4g field review as feedback (approved and rejected pairs) keyed by source system, and offer them as reuse candidates for the next source of that system; never accept a reused mapping without review, because of the transitivity caveat.
- (Inference) Do not use flooding for identifier or key decisions: its fixpoint feeds scores back into their own neighbours, which is the circular reinforcement the audit warns about. Adopt its labor-savings accuracy as the evaluation metric for the sample corpus.

## 3. Record linkage: Fellegi–Sunter in Splink

**Core idea.** Each comparison has an m probability (observation given a match, "largely a measure of data quality") and a u probability (observation given a non-match, "a measure of coincidence"). The Bayes factor is m/u, the match weight is its log2, and weights are additive: the total is the prior weight log2(λ/(1−λ)) plus each feature's partial weight, converted to a probability at the end. The model assumes the comparisons are independent. A waterfall chart shows each feature's contribution. Term frequency adjustment replaces the generic u with a value-specific frequency, so agreement on a rare value weighs more than on a common one; `tf_minimum_u_value` floors very rare values. Splink fits m by expectation maximisation with "no training data", and estimates u by random sampling. License: MIT according to ecosyste.ms metadata; I did not open the LICENSE file.

**Offline in Rust.** Yes. The arithmetic is trivial; m and u can be fixed by hand per identifier scheme, which keeps results deterministic.

**Decision it changes.**
- B-12: `identifiers.rs::Column::corroborated` lets a header alone corroborate, so one chance checksum gives "likely" (82/1000 at one row). (Inference, my arithmetic) With u ≈ 1/11 for a passing mod-11 check on random digits (the audit's figure) and m near 1, each valid value adds about log2(11) ≈ 3.5 bits; each invalid value adds a negative weight; the header adds its own weight. A column becomes "likely" only when the sum passes a threshold, so one row cannot get there from a label and one checksum, and the reason is shown as a waterfall in the review.
- Replace the blanket `numeric_only` → Ambiguous rule in `keys/mod.rs::assess` with term frequency: overlap on values like "1", "2", "3" carries little weight, overlap on long rare identifiers carries more.
- Each scheme's m and u, and the threshold, belong to a versioned detector definition, not to code.

## 4. OpenRefine reconciliation (Reconciliation Service API)

**Core idea.** A client sends batches of queries (a name string and/or property values, optional type and limit) and receives, per query, ranked candidates with `id`, `name`, `type`, `score`, optional `features` and a required boolean `match`, defined as "whether the service considers this candidate good enough to be chosen as a correct match". Features are numeric or boolean values "which can be used to determine how likely" a candidate is right, so clients can compute their own scoring. Score has no scale in v0.2; the 1.0 draft makes it optional and adds `standardizedScore` (0 to 100). Optional preview, suggest and data extension services complete the API. The v0.2 report is published under the W3C Community Final Specification Agreement and states it is not a W3C Standard.

**Offline in Rust.** The protocol is a web service; Elzevir need not call one. The candidate shape is plain data.

**Decision it changes.**
- `identifiers.rs::Scheme::recognize` returns one hypothesis per value, decided by length. Adopt the candidate shape inside the evidence: per value and per column, a list of hypotheses (ISBN, ISMN, ISSN, local number) each with named features (checksum, prefix, length, header, hyphen pattern) and a score, plus a `match` flag that is a policy decision kept separate from the score. A 979-0 value (B-02) then yields an ISMN hypothesis and a feature that refutes ISBN, instead of passing as ISBN.
- The same shape fits the 4g field review and later authority matching, so staff see why each candidate was proposed.

## 5. CSV on the Web and Frictionless Table Schema

**Core idea.** CSVW metadata describes a table group, its tables, a schema of columns (`name`, language-tagged `titles`, `datatype` with `base` and `format`, `null` strings, `required`, `separator` for lists in a cell, `virtual` columns), a `primaryKey`, `foreignKeys` with a `columnReference` and a `reference` to another table's columns, `rowTitles`, URI templates (`aboutUrl`, `propertyUrl`, `valueUrl`) and a parsing `dialect`. It is a W3C Recommendation of 17 December 2015. I did not reach the part of section 5.11 that defines string format patterns and invalid values. Frictionless Table Schema v1 is a simpler JSON form: `fields` with `name`, `title`, `type`, `format`, `constraints` (`required`, `unique`, `pattern`, `enum`, ranges), a table-level `missingValues` (default `[""]`), `primaryKey`, and `foreignKeys` with `fields` and `reference.resource`/`reference.fields`.

**Offline in Rust.** Yes. Both are declarative JSON. (Inference) CSVW resolves tables by URL; Elzevir would name members by digest.

**Decision it changes.**
- The central gap is an executable, versioned, declarative recipe. Phases 4a to 4h already infer exactly what these schemas declare: keys, composite keys, junctions (foreign keys), nulls and repeated values. Shape the recipe in two parts: a source description modelled on these vocabularies, and a separate mapping from columns to BIBFRAME targets (the role CSVW gives to `propertyUrl`). Optionally export the source description as CSVW JSON for staff and other tools.
- `titles` as several language-tagged names per column is a natural home for header aliases (B-09).
- Missing-value tokens and `separator` become explicit recipe fields instead of reader conventions; `constraints` become checks run at native preview.

## 6. PROV-O

**Core idea.** Three classes: Entity, Activity ("something that occurs over a period of time and acts upon or with entities") and Agent. Core relations: `wasGeneratedBy`, `used`, `wasDerivedFrom`, `wasAttributedTo`, `wasAssociatedWith`, `actedOnBehalfOf`, `startedAtTime`, `endedAtTime`. Expanded terms include Plan ("a set of actions or steps intended by one or more agents"), `qualifiedAssociation` with `hadPlan` and `hadRole`, `wasRevisionOf`, `hadPrimarySource`, `value` for a literal representation, and Bundle ("a named set of provenance descriptions") for provenance of provenance. W3C Recommendation, 30 April 2013.

**Offline in Rust.** Yes. It is a vocabulary for data Elzevir already holds.

**Decision it changes.**
- B-06: "preserve" cells live only in a batch original that is removed on cancel. Give them a durable record: the source member (by digest) as Entity, the confirmed import as Activity with start and end, the confirming staff member and the software (with reader, detector and recipe versions) as Agents, the recipe as Plan via `hadPlan`, each Instance or Item `wasDerivedFrom` its source row, and the preserved verbatim cell as `value`. RDF export maps this to PROV-O.
- The evidence and detector versions (for example `evidence::VERSION`) become attributes of the software agent in that record, so a later re-run can say which detector produced a proposal; a re-import is `wasRevisionOf`.
- (Not researched) how this aligns with BIBFRAME administrative metadata; that needs its own check against the LC ontology before changing the model.

## 7. Semantic column type detection: Sherlock, Sato, Doduo

**Core idea.** Sherlock classifies a column into 78 types taken from DBpedia properties in the T2Dv2 gold standard, using 1,588 features: 27 global statistics (number of values, column entropy, fraction of unique values, fractions with numeric or alphabetic characters, mean and deviation of numeric, alphabetic and special characters and of words, null counts, length statistics), 960 character-distribution features (96 printable characters × 10 aggregates such as any, all, mean, variance), and word and paragraph embeddings. The list includes ISBN, Publisher, Year, Language and Creator, but not ISSN, Author or Title. Sato keeps the same 78 types and adds table context: an LDA topic vector for the table and a linear-chain CRF over adjacent columns, so neighbours resolve cases such as city versus birth place. Doduo serializes the whole table into a pretrained BERT model and predicts column types and relations (255 types on WikiTable, 78 on VizNet).

**Offline in Rust.** The statistical features are pure functions over a column. The classifiers need trained weights; Doduo needs a pretrained transformer.

**Decision it changes.**
- Keep Elzevir's own target list (BIBFRAME properties, per the complete-BIBFRAME directive); these generic lists lack core catalog types such as ISSN and Title.
- Add a small column profile to `evidence/mod.rs` next to `filled`, `distinct` and `numeric_only`: length distribution, character classes, hyphen and X positions, entropy. These are the counter-evidence features that Fellegi–Sunter weights (section 3) need, for example a column of strictly sequential integers.
- (Inference) Use neighbour context only as a tie-breaker between candidates, never to promote a lone hypothesis, to avoid circular reinforcement.
- Model-based annotators would at most be an external draft source behind the existing AI port, consistent with the rule that models stay off the local machine; they do not enter the inference core.

## Sources opened

- https://github.com/HPI-Information-Systems/Metanome : Metanome repository README (license: Apache).
- https://hpi.de/naumann/projects/metanome-data-profiling.html : HPI Metanome project page with publication list.
- https://hpi.de/oldsite/fileadmin/user_upload/fachgebiete/naumann/publications/PDFs/2015_papenbrock_divide.pdf : BINDER, PVLDB 8(7), 2015.
- https://hpi.de/oldsite/fileadmin/user_upload/fachgebiete/naumann/publications/PDFs/2015_kruse_scaling.pdf : SINDY, "Scaling out the discovery of inclusion dependencies" (venue not stated in the text read).
- https://hpi.de/oldsite/fileadmin/user_upload/fachgebiete/naumann/publications/PDFs/2016_papenbrock_a.pdf : HyFD, SIGMOD 2016.
- https://hpi.de/oldsite/fileadmin/user_upload/fachgebiete/naumann/publications/PDFs/2017_papenbrock_a.pdf : HyUCC (LNI series; conference not named in the PDF).
- https://old.dbs.uni-leipzig.de/file/vldb01.pdf : Cupid, VLDB 2001.
- https://old.dbs.uni-leipzig.de/file/COMA.pdf : COMA, VLDB 2002.
- https://old.dbs.uni-leipzig.de/file/massmann2011evolution_of_the_coma_match_system.pdf : "Evolution of the COMA Match System", 2011.
- https://sourceforge.net/projects/coma-ce/ : COMA 3.0 Community Edition project page (no license stated).
- https://old.dbs.uni-leipzig.de/file/icde2002-sf.pdf : Similarity Flooding, ICDE 2002.
- https://moj-analytical-services.github.io/splink/topic_guides/topic_guides_index.html : Splink topic guide index.
- https://moj-analytical-services.github.io/splink/topic_guides/theory/fellegi_sunter.html : Splink, Fellegi–Sunter model.
- https://moj-analytical-services.github.io/splink/topic_guides/comparisons/term-frequency.html : Splink, term frequency adjustments.
- https://raw.githubusercontent.com/moj-analytical-services/splink/master/README.md : Splink README (no license section).
- https://awesome.ecosyste.ms/projects/github.com%2Fmoj-analytical-services%2Fsplink : secondary metadata, license MIT.
- https://w3c.github.io/cg-reports/reconciliation/CG-FINAL-specs-0.2-20230410/ : Reconciliation Service API v0.2, CG final report (first 100,000 of 104,310 characters).
- https://reconciliation-api.github.io/specs/1.0-draft : Reconciliation Service API 1.0 draft.
- https://www.github.com/reconciliation-api/specs : specification repository (no license file visible).
- https://www.w3.org/TR/tabular-metadata/ : CSVW Metadata Vocabulary for Tabular Data, W3C Recommendation 2015 (three reads; section 5.11.2 only partly reached).
- https://specs.frictionlessdata.io/table-schema/ : Frictionless Table Schema v1.
- https://w3.org/TR/prov-o/ : PROV-O, W3C Recommendation 2013 (first 100,000 of 120,000 characters).
- https://arxiv.org/pdf/1905.10688.pdf : Sherlock, KDD 2019 (read twice: type list and features).
- https://arxiv.org/pdf/1911.06311 : Sato.
- https://arxiv.org/pdf/2104.01785 : Doduo.
- https://repos.ecosyste.ms/hosts/GitHub/repositories/mitmedialab%2Fsherlock-project : secondary metadata, Sherlock license MIT.

## Not opened

- No fetch failed. Partial reads: the CSVW section on string format patterns and invalid values (5.11.2 onward) and the tabular data model "Parsing Cells" section were not reached, so this draft makes no claim about them. The last parts of PROV-O and of the Reconciliation v0.2 report were not read.
- Not opened: the Metanome algorithm repository (license of HyFD, HyUCC and BINDER code unknown), the Splink and Sherlock LICENSE files themselves (licenses above are from ecosyste.ms metadata), the Sato and Doduo code repositories (licenses unknown), and any paper on approximate inclusion dependencies (search results only).

## Summary of decisions

1. Rebuild unary key and reference discovery in `evidence/keys/` as one value-grouping pass with hash buckets spilled to the batch directory, replacing the per-member distinct cap and `MAX_LOOKUPS` refusal of B-07; when a budget is reached, return a result marked incomplete with what was dropped (section 1).
2. Generalize composite keys beyond two columns using position list indexes, and record the null semantics in the inventory version (section 1).
3. Study FD discovery on flat sheets as the evidence for splitting Work, Instance and Item columns (section 1, inference).
4. Merge the two alias sources into one versioned thesaurus and one normalization (B-09), and model header aliases as several language-tagged titles per target (sections 2 and 5).
5. Keep name, value and type signals as separate matchers combined explicitly; store approved and rejected field review decisions per source system and offer them as reusable candidates, never auto-accepted (section 2).
6. Do not use similarity flooding or neighbour context to promote hypotheses; use the labor-savings accuracy metric to evaluate inference on the sample corpus (sections 2 and 7).
7. Replace the identifier "corroborated" rule with summed log2 weights: per-value checksum passes and failures, header weight and prior, with m, u and threshold in a versioned detector definition, shown to staff as a waterfall (section 3; fixes B-12).
8. Weight key overlaps by value frequency instead of the blanket `numeric_only` rule (section 3).
9. Return multiple hypotheses per value and column, each with named features, a score and a separate `match` policy flag, so 979-0 yields ISMN with a refuting feature for ISBN (section 4; B-02).
10. Define the executable recipe as a CSVW or Table Schema style source description (columns, nulls, separators, keys, foreign keys, constraints) plus a separate BIBFRAME target mapping (section 5).
11. Store "preserve" cells and import lineage durably with PROV-O semantics: source digest, import activity, staff and software agents with detector, reader and recipe versions, recipe as plan, derivation per record (section 6; B-06).
12. Add a cheap column profile (length, character classes, entropy) as counter-evidence, keep Elzevir's own BIBFRAME target list, and keep trained column-type models out of the inference core (section 7).
