# Call number generation and shelf management

**Resume here.** This is a proposed execution plan for the catalog tool, subordinate to
[the evolution roadmap](03-reconstruction-strategy.md), [decisions](04-decisions.md)
and [implementation decisions](05-implementation-decisions.md). It changes no
product behavior. [The working specification](../specs/catalog/call-number.md)
describes what ships. Keep proposed behavior here until its slice lands.

**CN-05 and CN-06 are open. CN-01 to CN-04 and CN-07 to CN-19 are on `main`.**
CN-04 is complete: generation reads one view, and an administrator publishes
and rolls back sections from the catalog settings (spec sections 17 to 19).
CN-05 part 1 records the notation system the library declares for a version
(spec section 20). Part 2 advises when a profile's number option does not fit
the declared system, without changing the profile (spec section 21). CN-05 closes only with
examples checked independently against the library's own PHA and
Cutter-Sanborn copies. Before a library relies on publication, a person
checks the journey on a copy with its own table (N4).
Do not wait for a scan, implement all phases at once or rebuild existing profiles.
The IDs below are units of acceptance. Split them into reviewable PRs where needed.
A slash between IDs in a dependency list means both are required.

## Baseline and boundaries

Verified against main at `3a40cd9bb79b4e9313fa50e12d1e08853b73b479`, including
[#1358](https://github.com/PauloFBaldiFH/Elzevir/pull/1358).
Tasks without a progress entry remain **planned**. Reconcile with newer merges before coding.

| Area | Already working | Where to start |
| --- | --- | --- |
| Table lookup | Local text, default and named sections, diagnostics, preceding normalized entry and first-row fallback within a letter | [AuthorTable](../../crates/elzevir-domain/src/call_number.rs) |
| Profiles | Up to 32, manual or automatic by home branch and collection with library fallback. Read primary, DDC, UDC, LCC or local classification from the Work. Edition, year, volume, copy, inventory and separators | [Profile](../../crates/elzevir-app/src/call_number/profile.rs), [scope](../../crates/elzevir-app/src/call_number/scope.rs), [settings persistence](../../crates/elzevir-store/src/catalog_settings.rs) |
| Entry | People, families, organizations, events, title, explicit contributor and local overrides. Work mark of zero to three letters. PHA printed or locally abbreviated | [Filing](../../crates/elzevir-app/src/call_number/filing.rs), [composition](../../crates/elzevir-app/src/call_number/mod.rs) |
| Interaction | Administrator layout examples use fictional data. Actual lookup in Instance item grid, Alt+G, preview, cancel, apply to draft, fill empty draft rows, separate save | [Settings](../../crates/elzevir-web/src/catalog_settings.rs), [form](../../crates/elzevir-web-templates/templates/staff_catalog_settings.html), [Items](../../crates/elzevir-web/src/items.rs), [grid](../../crates/elzevir-web/assets/elzevir-catalog.js) |
| Shelf | Indexed equality warning by scope, distinguishing other editions, shared agents and other Works. Copies may share a mark. No ordered neighbors or reservation of numbers | [Shelf query](../../crates/elzevir-store/src/shelf.rs) |
| Operations | Single configured local file, read on startup, shared in [web config](../../crates/elzevir-web/src/lib.rs). Existing [archive](../../crates/elzevir/src/backup_archive.rs) and [restore](../../crates/elzevir/src/backup_cli.rs) paths | Exercise a round trip before changing ownership or storage |

Keep classification, author notation, shelf order and label layout separate.
The cataloger chooses a recorded class. Do not infer one from a subject heading.
Preserve imported and manually edited Item values. Generating a suggestion must
never rewrite a Work, authority, Instance or saved Item. Preserve legacy behavior
without profiles. Keep MARC21 and UNIMARC mapping at the boundary.
A user may accept a shared number. A warning is evidence for review.

## Source inventory for a fresh session

The following private inputs were available to the original contributor.
They are **not repository dependencies**. Use synthetic fixtures in CI. Use
library-supplied copies locally for edition checks. Keep source and redistribution
terms with each table. Do not assume that an upload permits public distribution.

| Input | Evidence and remaining work |
| --- | --- |
| cutter.csv | 12,330 rows, 26 initials. The Rust parser reported no skipped, repeated or out-of-order rows. Exact input lookups reproduced the numbers. This verifies round trips only. Samples agree with Cutter-Sanborn, Swanson-Swift revision (1969), supplied as tabela-1969-copia-1.pdf. Verify edition and intermediate names independently. |
| Heloísa de Almeida Prado, PHA scan | A small transcription was exercised in Chromium. No complete verified transcription. Prefer CSV or XLSX. Otherwise extract offline, retain page references, review both sides of shared-number rows and every uncertain reading before activation. |
| C. A. Cutter original | ICO-05 three-figure PDF exceeded the previous upload limit. Obtain smaller parts or structured data. Obtain two-figure source separately. Neither is established by the Sanborn sample. |
| G063.pdf | Library of Congress Classification and Shelflisting Manual G 63, July 2013. Check current guidance, schedule-specific instructions and local shelf evidence. |
| Luis F. Málaga, Fénix 5 (1947) | Article and tables supplied in 301-Texto del artículo-364-1-10-20201010.pdf. OCR needs review. Verify alphabet, cases and filing independently. |

Original CSV SHA-256 for identifying the same private sample:
`c8519cd8423a90fa8787a5ee76a042ea8a27222712cd51bb90745a356cdc13c0`.
If a source is missing, mark only that edition unverified. Never fabricate
rows, silently substitute another edition or claim full coverage from a sample.

## 1. Make table administration usable without a shell

**CN-01 · Read-only inspection.** Start in the existing Catalog settings screen,
under its administrator permission. Show active table IDs, counts and diagnostics
by source line, linked profiles and a search box. Retain bounded parse diagnostics
at load time if currently discarded. Offer a real lookup with normalized key,
matched row, fallback reason and resulting notation. Keep fictional layout examples
clearly separate. No upload, writes, new schema or restart mechanism in this slice.

Acceptance fixture, invented for automated tests:

```text
Ab 101
Ad 109
@table junior
Ab 202
Ad 209
```

- Exact Ad, intermediate Ac and before-first Aa produce A109, A101 and A101
  in the default table with no mark. Ac in junior gives A202. Z has no match.
- Show a missing section separately from a missing initial. Exercise no file,
  duplicate normalized key, malformed row and decreasing decimal number.
  Compare against current startup behavior before changing error handling.
- Exercise keyboard navigation and direct unauthorized access. Visiting, looking
  up and canceling leave profile revisions, file contents and Item values intact.
  Cover both locales. Keep large tables paginated and out of the HTML payload.

**CN-02 · Import preview, after CN-01.** Support TXT, CSV and TSV, then XLSX
in a separately testable increment. Reuse existing bounded readers where suitable.
Select sheet, header, encoding, delimiter, heading and number columns, including
paired headings. Preserve raw line numbers, quoted commas and leading zeroes.
Flag numeric cells that lost formatting. Bound bytes, expanded workbook size,
rows, columns and processing time. Never evaluate formulas or follow external links.
Show accepted, rejected, repeated and ambiguous rows and an exportable report.
Prove cancel leaves the active version unchanged. Compare parsed rows to
independently decoded input, including malformed quotes and duplicate conflicts.

**CN-03 · Version and activate, after CN-02.** First document the storage decision
and compatibility with existing file-backed installations. Define a single source of
truth per table, stable ID, immutable versions, source, edition, digest, actor and
activation time. Show a diff and impacted profiles. Require administrator permission,
CSRF and expected revision. Reject unresolved conflicting keys and empty sections.
Stage and validate completely before activation. Keep the last valid version on
failure. Prevent removal of referenced versions. Support explicit rollback.

**CN-04 · Live use and recovery, after CN-03.** Resolve one version snapshot for
the whole batch across legacy, settings and grid paths. Detect stale previews on
apply. Switch atomically without server restart. No automatic renumbering. Test
two administrators racing, a reader during activation, interrupted activation,
restart and rollback. Restore into a clean library through CLI and operations
panel where supported. Compare digests, active versions, profile links and
example outputs. Include a legacy archive. Ship activation only with a working
recovery path. Keep incomplete admin actions inaccessible.

## 2. Distinguish notation systems

**CN-05 · Verified table profiles, after CN-01.** Bind explicit system and edition
metadata to local tables. Keep generic tables available. Test Sanborn and PHA
separately against independently checked examples at boundaries and between rows.
Keep the local PHA option A848d → A84d, A72d → A72d, A7 → A7, 007 → 00.
Apply it after lookup only. Never shorten a Cutter to imitate another scheme.
Warn on incompatible choices without silently changing old profiles.

**CN-06 · Original Cutter and Málaga, after CN-05.** Separate acceptance sets
for original two-figure, original three-figure and Málaga. Record printed
instructions, exceptions, edition, page and expected result for each. Test names
with initials, accents and exceptional prefixes. Use a distinct filing strategy
when the generic predecessor rule fails. Enable each verified method independently.

**CN-07 · LC Cutter, after CN-05 and CN-12 for shelf-aware expansion.** Selecting
LCC alone only reads a class. Implement G 63 provisional suggestions separately.
Test initial groups, numerals, expansion, existing Cutters and instructions that
override the general table. Distinguish a class Cutter from the book number.
Respect imported values and punctuation. Compare neighboring entries and defer
to human review when the schedule or available interval is ambiguous.

## 3. Cataloging policy and exceptions

**CN-08 · Entry and title decisions, after CN-01.** Make the reason for each
choice visible, including language, nonfiling characters where available, article
removal and fallback. Cover multiple creators, homonyms, pseudonyms, compound
surnames, particles, families, subordinate bodies, conferences, anonymous works,
preferred titles and titles beginning with digits. Respect recorded scripts and
explicit transliteration. Ask for a filing form when none is reliable.
Test the same name in different roles and ensure a title entry gets no second mark.

**CN-09 · Collection rules, after CN-08.** Add optional policies for biographies
(subject versus creator), translations, adaptations, collected works, anthologies,
children's collections, reference and local subdivisions. Model each rule with
its source, conditions, priority and explanation. Keep defaults stable. Test two
branches with opposing policies, an unavailable subject agent and overlapping
rules. Never infer an identity from a shared label.

**CN-10 · Physical parts, after CN-08.** Distinguish edition, publication year,
part, volume, serial issue, chronology, supplement, copy and accession number.
Define which values are persisted or entered for one preview. Support Roman
numerals, ranges and literal designations without guessing. Verify first-copy
suppression, a multivolume set and a bound serial. Missing parts leave no dangling
prefixes. Keep historical layout strings readable.

## 4. Make the shelf useful during decisions

**CN-11 · Order contract, after CN-01.** Collect librarian-approved ordering
examples per scheme. Define typed sort components separately from display text,
retaining punctuation, zeroes and a stable tie-breaker. Include DDC decimals,
UDC compound signs, LC class integers and decimal Cutters, local prefixes,
volumes 2 and 10, copies and unparseable legacy marks. Document which schemes
support ordering. Keep equality warnings available for unsupported orders.
Prove comparator transitivity and stable ordering across rebuilds.

**CN-12 · Neighbors, after CN-11.** Build an indexed, versioned ordering path
with bounded backfill and invalidation on edits, transfers and withdrawals.
Show the preceding and following Items in the selected shelf scope with the
candidate highlighted. Exclude the Item being edited. Check branch isolation,
first and last positions, ties, empty shelves and index rebuilds. Compare
query plans and measured latency with a full reference ordering on test data.

**CN-13 · Resolve collisions, after CN-08 / CN-12.** Offer explained alternatives
using another edition's established notation, a longer title mark, year, volume
or an allowed expansion. Show affected neighbors and rerun the check after
manual adjustment and before commit when stale. Test simultaneous catalogers,
legitimate shared copies and homonyms. Preserve the ability to confirm a shared
mark. Do not invent a suffix or guarantee exclusive allocation.

## 5. Profiles and labels

**CN-14 · Visual builder, after CN-01.** Round-trip existing layouts through
ordered components, literal prefixes, conditional display and separators.
Provide keyboard move controls, an advanced text mode and editable starter
profiles for school, public, academic, special and personal collections.
Preview a selected record with its actual table and distinguish missing data
from omitted parts. Verify opening and saving unchanged preserves output.
Expose additional CN-09 and CN-10 components when available.

**CN-15 · Spine preview, after CN-14.** Reuse the [label design and printing
path](../specs/catalog/labels.md). Let a label arrange components across lines
independently of the stored shelf mark. Check long classes, narrow stock, accents,
missing parts, clipping and PDF output. Confirm the same Item in the grid,
catalog, public display and printed label. Test a physical label with a librarian.

## 6. Maintain an existing collection safely

**CN-16 · Read-only audit, after CN-04 / CN-13.** Reuse [Item batch selection](../specs/catalog/item-batches.md).
Filter by branch, collection, scheme and data quality. Compare saved and proposed
values with the exact profile and table version. Identify missing, shared,
uninterpretable and manually protected numbers. Treat unknown provenance as
requiring review. Support empty-only and explicit selection, export and cancel.
Verify counts, restricted branches and a mixed collection with legitimate exceptions.

**CN-17 · Apply and recover, after CN-16.** Require a separate authorized
confirmation tied to the reviewed selection, expected Item revisions and policy
snapshot. Use bounded, resumable, idempotent batches with audit history.
Skip or stop on stale data with an explicit report. Reversal restores only
values still owned by the run. Prove recovery after interruption and a later
manual edit. No blind overwrite or silent partial success.

**CN-18 · Reprint and reconcile, after CN-15 / CN-17.** Queue only changed Items
for label review. Track printed, deferred and reversed changes. Reconcile catalog,
search, inventory order and print selections after apply and reversal. Exercise
a failed print and retry without changing any number twice.

## 7. Release evidence and handoff

**CN-19 · Validation throughout, final review after CN-01 through CN-18.**
Maintain a matrix per supported system, edition and locale. Record fixture,
source page or local policy, expected and actual result, commit and reviewer.
Separate parser checks, independent bibliographic examples, browser journeys
and human validation. Use Koha only for comparable behavior, such as the
relevant builders and label paths. Record the command and missing evidence
if an oracle is offline. Keep unsupported methods out of readiness claims.

Run small and large synthetic catalogs under concurrent preview, update and
circulation. Record dataset, hardware, cold and warm runs, p50/p95, memory,
write waits and query plans. Agree on release thresholds using measurements.
Rehearse setup, cataloging, exception handling, label printing, batch reversal
and restore with catalogers. Publish administrator and operator instructions
in the project's documentation conventions and localized in-product help.

### Delivery sequence

1. **First usable increment** — CN-01, CN-02, CN-03 and CN-04. CN-05 and
   CN-11 can start after CN-01. Coordinate shared files before parallel work.
2. **Catalog pilot** — CN-05, CN-08 to CN-15. Run CN-06 by available edition
   and CN-07 alongside shelf work. Record pending sources explicitly.
3. **Collection maintenance** — CN-16 to CN-18. Close CN-19 only with evidence
   for all claimed methods. Review each deferred method separately with the owner.

### Session restart

Read [agent instructions](../../AGENTS.md), [architecture](../ARCHITECTURE_VISION.md)
and [catalog interaction](../UI_BIBFRAME_INTERACTION_SPEC.md). Inspect the
latest main and open PRs before selecting the first unresolved dependency.
Respect approved decisions and meaningful parallel work. Keep the cataloging
cards, connecting lines, staff bar and reader card intact.

```sh
git fetch origin main
git rev-parse origin/main
git log -10 --oneline origin/main -- docs/specs/catalog/call-number.md crates/elzevir-app/src/call_number
gh pr list --state open --limit 100
python3 -I tools/pr-integration.py overlaps crates/elzevir-domain/src/call_number.rs crates/elzevir-web/src/catalog_settings.rs docs/specs/catalog/call-number.md
```

Update the relevant specification with the slice. Include permissions, branch
scope, audit, failure behavior, accessibility, pt-BR and English whenever applicable.
Run at least the relevant checks below plus affected store, browser, backup,
migration and printing tests. These commands are a starting point, not evidence
that later tasks pass.

```sh
cargo test -p elzevir-domain --lib call_number
cargo test -p elzevir-app --lib call_number
cargo test -p elzevir --test catalog_settings_page
cargo fmt --all -- --check
cargo xtask ci
```

Carry a short progress entry in each implementation PR and update this plan's
status for accepted tasks. Keep temporary branch handoffs separate. A draft PR
is work in review. Confirm the merge and evidence before claiming completion.

| ID and state | Base and branch | PR and paths | Checks actually run | Missing proof or decision | Next exact action |
| --- | --- | --- | --- | --- | --- |
| CN-01 merged | f250c9e6c, codex/cn01-table-inspection | [#1364](https://github.com/PauloFBaldiFH/Elzevir/pull/1364), domain lookup and Catalog settings | Private CSV round trip, Chromium in both locales, see PR for checks | Human edition review remains separate | CN-02, compare a proposed upload with the loaded snapshot without activation |
| CN-02a merged | 6250a2ec0, codex/cn02-table-preview | [#1372](https://github.com/PauloFBaldiFH/Elzevir/pull/1372), call_number preview and Catalog settings | See PR for bounded text, mapping and permission checks | No installation or workbook reader in this slice | CN-02b, use the existing spreadsheet reader with expansion limits, sheet choice, formula refusal and numeric formatting warnings |
| CN-02b merged | 1805244a4, codex/cn02b-xlsx | [#1379](https://github.com/PauloFBaldiFH/Elzevir/pull/1379), Catalog settings | XLSX sheet choice, sparse rows, text digits, numeric warnings and formula refusal | Read only, human review pending | CN-03, version storage and rollback design with CN-04 |
| CN-03a merged | bdc5c4772, codex/cn03-author-versions | [#1402](https://github.com/PauloFBaldiFH/Elzevir/pull/1402), section content and recovery contract | Canonical bytes, SHA-256, exact reader round trip and refusal tests | Proposed ADR, no persistence or activation | CN-03b, schema and writer with immutable versions, baseline capture and rollback tests |
| CN-03b merged | 99b267128, codex/cn03b-version-store | [#1413](https://github.com/PauloFBaldiFH/Elzevir/pull/1413), internal SQLite history | Restart, stale writes, baseline rollback, failed writes and corrupt payloads | Proposed ADR, no user activation or live resolution | CN-03c, reviewed takeover and profile impact, then CN-04 restore checks |
| CN-03c merged | e39cb2014, codex/cn03c-profile-impact | [#1434](https://github.com/PauloFBaldiFH/Elzevir/pull/1434), section comparison | Saved profile names, matching definitions checked again by the writer | Read-only preview, no activation request | CN-03d, bind reviewed file, mapping, digest, section revision and profile impact, then CN-04 |
| CN-03d merged | bc4eb48d4, codex/cn03d-reviewed-import | [#1436](https://github.com/PauloFBaldiFH/Elzevir/pull/1436), internal confirmation | Reparse, validated baseline, checked revision, takeover and rollback | No activation endpoint or session binding | CN-04 recovery and resolution before exposing CN-03 activation |
| CN-04a merged | 1ab6d8f75, codex/cn04a-snapshot-check | [#1442](https://github.com/PauloFBaldiFH/Elzevir/pull/1442), snapshot integrity | Historical content, audit linkage, file-only and mixed recovery via CLI and offline panel backend | No interactive panel validation or activation | CN-04b, managed resolution and revision pinning |
| CN-04b merged | b7bdce0, claude/project-thread-qrjg3p | [#1451](https://github.com/PauloFBaldiFH/Elzevir/pull/1451), resolved view, preview pin and apply check | Live switch, concurrent reader, damaged selection, server restart and rollback with saved Items unchanged, Chromium apply probe | Firefox probe runs in CI only. Settings inspection still reads the file | CN-04c, managed inspection, then activation with session binding, CSRF and fresh review |
| CN-04c merged | c1dc08c, claude/project-thread-qrjg3p | [#1462](https://github.com/PauloFBaldiFH/Elzevir/pull/1462), inspection and upload comparison read the generation view | Managed, shadowing and new sections, provenance in both languages, damaged section in inspection and upload comparison through the server | No browser journey for the inspection change, which reuses the CN-01 page | CN-04d, activation and rollback routes bound to an authenticated administrator session, CSRF and a fresh CN-03d review |
| CN-04d part 1 merged | 2933e14, claude/project-thread-qrjg3p | [#1482](https://github.com/PauloFBaldiFH/Elzevir/pull/1482), held review, publication and rollback routes | Session-bound one-use comparison, swapped session and CSRF, replay, two administrators racing, rollback with stale revision or impact, damaged selection, History lines, saved Items unchanged, through the server | No screen. Expiry after 15 minutes is not exercised by a test | CN-04d part 2 |
| CN-04d part 2 merged | bf9ed4f, claude/project-thread-qrjg3p | [#1490](https://github.com/PauloFBaldiFH/Elzevir/pull/1490), upload panel publication, version list and rollback confirmation | Version list for managed and damaged sections, notice after a change, report for unreadable rows, through the server; Chromium and Firefox probe `e2e/call-number-publish.mjs` (new section, second version, cancelled and confirmed rollback, stale review refused with focus on the reason) | N4: a person's check on a copy with the library's own table | CN-05, verified table profiles |
| CN-11 merged | 715f94a, claude/call-shelf-order | [#1579](https://github.com/PauloFBaldiFH/Elzevir/pull/1579), order contract in `elzevir-domain::shelf_order` ([shelf order](../specs/catalog/shelf-order.md)): Dewey, UDC, Library of Congress and NLM by rule, any other scheme and unreadable numbers as written | Published filing tables and shelves as unit tests, properties for a total order and for a shelf that does not depend on input order; 185 of the 186 call numbers of the sample catalog read, in the order of Koha's Dewey key | No screen or index uses it before CN-12. The examples come from published sources, not from a librarian. Where a prefix such as `B869.3` files needs a review | CN-12, indexed order with neighbors, and whether inventory and search adopt it |
| CN-12 merged | f4475ad, claude/call-neighbors | [#1599](https://github.com/PauloFBaldiFH/Elzevir/pull/1599), the saved Items on each side of one previewed call number, in the area of the profile (spec section 22). No stored index: the area is read and ordered in memory, about 0.12 s with 100,000 Items | A property against a whole shelf in order, area, withdrawn and edited Items in the store, both languages in web tests, the running server with saved Items unchanged, Chromium and Firefox probe `e2e/call-number-apply.mjs` | Inventory and search keep Koha's Dewey key. N4: a person comparing the place with a real shelf | CN-13, alternatives for a shared number, with the neighbors of each |
| CN-13 part 1 merged | f4e76a1, claude/call-alternatives | [#1610](https://github.com/PauloFBaldiFH/Elzevir/pull/1610), free call numbers offered for a shared one, by the relation with the other book: year, title mark, the table's whole number or one more digit (spec section 23) | Each relation, digit order, abbreviated numbers and title entries in app tests, the running server, Chromium and Firefox probe `e2e/call-number-apply.mjs` | The order of the digits after 5 is ours | CN-13 part 2, reuse of a number already established on the shelf and the check on apply |
| CN-13 part 2 merged | 20b34da, claude/call-alternatives | [#1620](https://github.com/PauloFBaldiFH/Elzevir/pull/1620), the author number already on the shelf offered first, and each number compared again on apply (spec section 24) | The choice and its follow-ups in app tests, the author's numbers by area in the store, the running server, a number taken while the preview is open in Chromium and Firefox | A number typed by hand is not compared. Two people may still save the same number | CN-09, collection rules and the language letter of a translation |
| CN-09 part 1 merged | 389abe49, claude/call-translations | [#1631](https://github.com/PauloFBaldiFH/Elzevir/pull/1631), language letter of a translation, from a list each profile keeps; new profiles start with the preferred title and the letter after a point (spec section 25) | What makes a translation, the refusals and the list in app tests, the shelf order in the domain, both languages in web tests, imported translations on the running server, Chromium and Firefox probe `e2e/call-number-apply.mjs` | No cataloger has reviewed the starting letters. Two translations into one language are told apart only by the ways out of CN-13 | CN-09 part 2, the initial of the translator, then biographies and criticism under the person they are about |
| CN-09 part 2 merged | e685688d, claude/call-translations | [#1641](https://github.com/PauloFBaldiFH/Elzevir/pull/1641), the translator's initial after the language, by the profile or as the first way out when two translations share a number (spec section 26) | Roles, letters and ways out in app tests, both languages in web tests, imported translations on the running server | Only the first translator recorded counts | CN-09 part 3, biographies and criticism under the person they are about |
| CN-09 part 3 merged | 326bd367, claude/call-biographies | [#1650](https://github.com/PauloFBaldiFH/Elzevir/pull/1650), biographies under the person they are about, with the writer's initial, and autobiographies first (spec section 27) | Terms, people, choices and ways out in app tests, both languages in web tests, two branches with opposite rules on the running server | Terms in Portuguese and English only. Two people who share an author number are not told apart from two biographies of one person | CN-09 part 4, criticism of an author's work |
| CN-09 part 4 merged | 6b7d47f4, claude/call-criticism | [#1658](https://github.com/PauloFBaldiFH/Elzevir/pull/1658), criticism under the author it is about, with a `Z`, after all the author's books (spec section 28) | Terms, people, choices and ways out in app tests, the shelf order in the domain, both languages in web tests, two branches with opposite rules on the running server | Criticism of one work gets no mark for that work, and the critic's own number is typed by hand. The `Z` rests on one source | CN-09 part 5, adaptations, collected works and anthologies |
| CN-09 part 5 merged | 3773a7dd, claude/call-collections | [#1668](https://github.com/PauloFBaldiFH/Elzevir/pull/1668), collections whose main entry only organized them, under the title; adaptations, collected works and local collections documented with what already exists (spec section 29) | Roles, choices and ways out in app tests, both languages in web tests, two branches with opposite rules on the running server | Adaptations rest on one source and collected works on none | CN-10, physical parts and the year of an event |
| CN-10 part 1 merged | eb72ba15, claude/call-event-year | [#1674](https://github.com/PauloFBaldiFH/Elzevir/pull/1674), the year of an event, from its name in the record, in place of the title mark (spec section 30) | Dates, names without one year, layouts and ways out in app tests, both languages in web tests, two branches with opposite rules on the running server | An event of more than one year is left to the person | CN-10 part 2, physical parts |
| CN-10 part 2 merged | e26d849d, claude/call-volumes | [#1682](https://github.com/PauloFBaldiFH/Elzevir/pull/1682), the volume saved with each Item in its own row, one volume per row for a set, and no doubled `v.` (spec section 31) | Numbers, Roman numerals and texts in app tests, saved, typed and counted volumes on the running server, a set applied in the Chromium and Firefox probe `e2e/call-number-apply.mjs` | The grid does not edit the saved volume. The chronology of a serial issue has no part of its own in the layout | CN-10 part 3, chronology and supplements |
| CN-10 part 3 merged | a15d23ec, claude/call-chronology | [#1690](https://github.com/PauloFBaldiFH/Elzevir/pull/1690), the date saved with an Item as a part of the layout, and the source of every part (spec section 32) | The date and the designation in app tests, dated and undated Items on the running server | The grid does not edit the saved volume and date | CN-07, Library of Congress Cutters |
| CN-07 part 1 merged | af6e267d, claude/call-lc-cutter | [#1695](https://github.com/PauloFBaldiFH/Elzevir/pull/1695), the Library of Congress Cutter by the table of G 63, which ships with Elzevir, as a notation of the profile (spec section 33) | The manual's examples and the order of the letters in the domain, the point, whole call numbers and ways out in app tests, both languages in web tests, imported records on the running server | The order of the authors on each side is not compared, an imported book number is not used, and no library that uses this classification has reviewed it | CN-07 part 2, a Cutter that fits between the neighbors, and the imported book number |
| Lost initials merged | 2f7078f6, claude/call-initials | [#1701](https://github.com/PauloFBaldiFH/Elzevir/pull/1701), names such as `Škvorecký` keep their initial, and a name that starts in another alphabet is refused (spec section 1, item 5) | Each kind of letter and other alphabets against a table in the domain, the refusal in app tests | None known | CN-07 part 2 |
| CN-07 part 2 merged | dbdfd0d4, claude/call-lc-order | [#1705](https://github.com/PauloFBaldiFH/Elzevir/pull/1705), the Cutter that keeps the authors of a class in alphabetical order, from the nearest names on each side, or the reason why none is suggested (spec section 34) | The span and the class in the domain, names and precedence in app tests, the area in the store, a shelf in order and out of order on the running server | An imported book number is not used. No library that uses this classification has reviewed it | CN-07 part 3, the imported book number, then CN-14 |
| CN-07 part 3 merged | 6c382a2b, claude/call-lc-book | [#1711](https://github.com/PauloFBaldiFH/Elzevir/pull/1711), the book number that came with the record is used when its letter is the initial of the entry, and offered when it is not (spec section 35) | What is read in the domain, the letter, the marks and the ways out in app tests, both languages in web tests, imported records on the running server | No library that uses this classification has reviewed it. The translation numbers of G 150 are typed by hand | CN-14 |
| CN-14 part 1 merged | e09d5b3d, claude/call-builder | [#1749](https://github.com/PauloFBaldiFH/Elzevir/pull/1749), the layout of a profile as a list of parts to mark, move and complete, with the written layout as the only value sent (spec section 36) | Opening without a change, moving by keyboard, a refused text and a layout written by hand, in both browsers | No starter profiles, and the examples are fictional | CN-14 part 2, starter profiles |
| CN-14 part 2 merged | 053996a4, claude/call-starters | [#1760](https://github.com/PauloFBaldiFH/Elzevir/pull/1760), six ready profiles by kind of library that fill the form of a new one (spec section 37) | Each kind and its two examples in the app, the chosen kind and nothing saved on the running server, the parts of a ready profile in both browsers | No cataloger has reviewed the kinds, and the examples are fictional | CN-14 part 3, an example with a record of the library |
| CN-14 part 3 merged | 613c63a8, claude/call-trial | [#1768](https://github.com/PauloFBaldiFH/Elzevir/pull/1768), the profile in the form tried with a book of the library, found by its barcode, with why a part does not show (spec section 38) | Why a part does not show in the app, the answers, the refusals and nothing written on the running server, a barcode reader in both browsers | The number is not compared with the shelf. The trial takes one book at a time | CN-15, the spine preview |
| CN-15 part 1 merged | 7fae2ac6, claude/call-spine | [#1781](https://github.com/PauloFBaldiFH/Elzevir/pull/1781), a label design can keep an abbreviation and its number on one line, `v. 3` and `2. ed.`, for both split methods (labels spec, item 80) | The lines in the domain, the choice kept by a design on the running server | The factory design still gives each word a line, so a library chooses the method | CN-15 part 2, the spine seen before the number is applied |
| CN-15 part 2 merged | 98aa0b6a, claude/call-spine-preview | [#1790](https://github.com/PauloFBaldiFH/Elzevir/pull/1790), the label of the book with the number the profile proposes, drawn by the printing path, with a warning when the text does not fit (spec section 39; labels spec, items 81 and 82) | The label alone and the long line in the domain, the number, the warning and no label on the running server, the drawing in both browsers | The item grid does not show it. No physical label was tested with a librarian | CN-15 part 3, the label in the item grid and the same number on every screen |
| CN-15 part 3 merged | cb965af8, claude/call-spine-grid | [#1802](https://github.com/PauloFBaldiFH/Elzevir/pull/1802), the label in the preview of the item grid, following the number chosen, and the rows of a batch whose number does not fit (spec section 40) | The parts of a row not saved yet in the store; one row, several rows and one number read the same in the grid, the public catalog and the label on the running server; the chosen number in both browsers | A row not saved yet has no branch, type or barcode on its label. No physical label was tested with a librarian | CN-16, the read-only audit |
| CN-16 part 1 merged | 71a02bb4, claude/call-audit | [#1812](https://github.com/PauloFBaldiFH/Elzevir/pull/1812), a list of Items beside the numbers the profiles give them, by result, with the numbers other books have too, on the page and as a file (spec section 41) | Each result in the app; the results, the file, the refusals and nothing written on the running server | At most 1,000 Items at a time. No filter by classification scheme. No record of numbers chosen by hand | CN-16 part 2, a whole collection and the filter by scheme |
| CN-16 part 2 merged | a144ef50, claude/call-audit-whole | [#1833](https://github.com/PauloFBaldiFH/Elzevir/pull/1833), Every Item of a search beside the numbers of the profiles, in parts that can be stopped and gone on with, by the classification scheme of the record, and as one file (spec section 42) | The parts in the store, the choice by scheme in the app, two parts and the file on the running server, 2,360 Items in both browsers | No record of numbers chosen by hand, so every difference is for a person to review | CN-17, apply and recover |
| CN-17 part 1 merged | 55aa8242, claude/call-apply | [#1842](https://github.com/PauloFBaldiFH/Elzevir/pull/1842), The numbered batch that writes reviewed numbers in slices and gives the old ones back, without a screen (spec section 43) | Versions, stale and taken numbers, a restart between slices, undoing after a manual edit, in the store | Nothing in the interface runs it. No mark protects a number chosen by hand | CN-17 part 2, that mark; then the page that reviews, confirms and undoes |
| CN-17 part 2 merged | 348be394 (with #1862), claude/call-kept | [#1858](https://github.com/PauloFBaldiFH/Elzevir/pull/1858), The mark of a call number the library keeps, made on the check of a list, which batches leave alone (spec section 44) | The mark while the number lasts, a batch and its undoing in the store; the list, the History and a stale page on the running server; both browsers | An import and the change of a list do not read the mark | CN-17 part 3, the page that reviews, confirms and undoes |
| CN-17 part 3 merged | 7b8ef5b9, claude/call-review | [#1868](https://github.com/PauloFBaldiFH/Elzevir/pull/1868), The screen: the Items picked in the check beside the numbers they would get, the batch a person confirms, its page and its undoing, and the list of the batches (spec section 45) | A review that no longer holds, a number of another book, an edit after the change, the permission, on the running server; more than one slice in the store; both browsers by keyboard | The labels are not queued for printing. Nobody has used it in a library yet (N4) | CN-18, reprint and reconcile |
| CN-18 part 1 merged | 21e45ec5, claude/call-labels | [#1880](https://github.com/PauloFBaldiFH/Elzevir/pull/1880), The labels a batch, or its undoing, leaves to replace: which label each book has, what waits, is left for later, was replaced, or needs nothing because the number came back (spec section 46) | A label told with a number no longer there, two changes before one print, an undoing before and after the label, the batches applied before the queue, in the store | No screen yet | CN-18 part 2, the screen |
| CN-18 part 2 merged | f39fb10d, claude/call-labels-page | [#1884](https://github.com/PauloFBaldiFH/Elzevir/pull/1884), The screen "Labels to replace": printing the ones picked, telling what is on the book, what is left for later and what needs nothing (spec section 47) | A print asked twice with nothing written, telling, undoing, the public search after both, a number seen as another one and the permission, on the running server; both browsers by keyboard | A whole queue is told of by pages of 100. No label was printed and put on a real book yet (N4) | CN-19, validation |
| CN-19 part 1 merged | 27580621, claude/call-proofs | [#1895](https://github.com/PauloFBaldiFH/Elzevir/pull/1895), [What is proven](../specs/catalog/call-number-validation.md) of each classification system, author table and language, with the source and the kind of proof | Every system with every notation, and the articles of five languages, in the app | No cataloger reviewed a line; the numbers of the printed Cutter-Sanborn and PHA tables wait for the library's own books (CN-05) | CN-19 part 2, the measurements |
| CN-19 part 2 merged | 82b5c9e3, claude/call-measures | [#1900](https://github.com/PauloFBaldiFH/Elzevir/pull/1900), [Measurements](../performance/cn-19-call-numbers.md) with 200,000 Items and 12 desks lending, and a check that no longer stops at a number of thousands of books | The counts of a number 30 books have, on the running server; the measurement itself | Windows, a spinning disk and a slow computer not measured; the limits are a proposal; the rehearsal with catalogers and the instructions are left | CN-19 part 3, the instructions, and CN-05 |
| CN-19 part 3 merged | f538e4e5, claude/call-guide | [#1908](https://github.com/PauloFBaldiFH/Elzevir/pull/1908), The [staff guide](../call-numbers.md) and a procedure in the help of each screen, in both languages (spec section 48) | Permission, link and text of each procedure on the running server; the choice of the procedure by the screen and the focus, in both browsers | Nobody who works in a library followed the guide yet (N4) | The rehearsal with catalogers, and CN-05 |
| CN-08 part 1 merged | 04d978bf, claude/call-entry-reasons | [#1522](https://github.com/PauloFBaldiFH/Elzevir/pull/1522), reasons of the entry in the preview (spec section 8) | Every source, form and article case in app tests, both languages in web tests, the running server, Chromium and Firefox probe `e2e/call-number-apply.mjs` | Refusals still share one message. Homonyms, pseudonyms, conferences and scripts not covered yet | CN-08 part 2, refusals that say the reason and the next step |
| CN-08 part 2 merged | a92b6456, claude/call-entry-reasons | [#1530](https://github.com/PauloFBaldiFH/Elzevir/pull/1530), refusals of the entry with reason, text and next step (spec section 8) | Each reason in app tests, both languages in web tests, Chromium and Firefox probe `e2e/call-number-apply.mjs` | Homonyms, pseudonyms, families, subordinate bodies, conferences and preferred titles still need cases reviewed by a cataloger | CN-08 part 3, choice between the recorded title and the preferred title |
| CN-08 part 3 merged | 18cad36f, claude/call-entry-reasons | [#1542](https://github.com/PauloFBaldiFH/Elzevir/pull/1542), choice between the Instance title and the preferred title, per profile and per preview (spec section 8) | Default, Work, uniform title, article and refusal cases in app tests, both languages in web tests, the running server with an imported translation, Chromium and Firefox probe `e2e/call-number-apply.mjs` | The uniform title's language is not recorded, so its article is never left out. Homonyms, pseudonyms, families, subordinate bodies and conferences still need cases reviewed by a cataloger | CN-08 part 4, provisional rules for those cases |
| CN-08 part 4 merged | c543b2f, claude/call-entry-reasons | [#1584](https://github.com/PauloFBaldiFH/Elzevir/pull/1584), researched rule, sources and certainty of 16 cases ([open cases](../specs/catalog/call-number-open-cases.md)); new profiles file organizations and events by the first name element; a title typed as it is read, for one preview (spec section 8) | Typed title, refusal and title entry in app tests, both languages in web tests, the starting rule of a new profile and the unchanged rule of a saved one on the running server, Chromium and Firefox probe `e2e/call-number-apply.mjs` | No cataloger has reviewed the cases. Telling Bibles apart (by year) and the transliteration table (ALA-LC) are our choice, not a settled rule | CN-11, order contract. CN-09 adds the language letter of a translation, CN-10 the year of an event, CN-13 offers an extra digit first for two people with one number. A review of the open cases may reopen CN-08 |
| CN-05 part 1 merged | 0e962068, claude/project-thread-qrjg3p | [#1501](https://github.com/PauloFBaldiFH/Elzevir/pull/1501), declared notation system per version (migration 341) | Publication, rollback, stale review, unknown identifier, upgrade from the schema before it and altered declaration in store and server tests; Chromium and Firefox probe | No numbers checked against a printed PHA or Cutter-Sanborn edition. The startup file cannot declare a system | CN-05 part 2, warnings for incompatible digit rules |
| CN-05 part 2 ready | after CN-05 part 1, claude/project-thread-qrjg3p | [#NNNN](https://github.com/PauloFBaldiFH/Elzevir/pull/NNNN), Advice when a PHA number option reads a table declared otherwise (spec section 21) | Option and system combinations, form, inspection, publication and rollback advice through the server; Chromium and Firefox probe | Same open checks as part 1. The item grid does not repeat the advice | CN-05 closes with numbers a person checks in the printed editions |
