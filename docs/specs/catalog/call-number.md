# Suggested call number

See the [call number roadmap](../../architecture/call-number-roadmap.md) for proposed extensions and contributor handoff.

> Status: legacy suggestion and configurable profiles, task 2.16. Basis: [items](items.md), [complete BIBFRAME](complete-bibframe.md), item 10 (Cutter is the item part of the call number, outside the ontology classes), and doc 04 (Palotina: DDC and PHA table). Task criterion: **the field suggests the author's Cutter from the configured table. The cataloger confirms or changes it**.

## 1. Legacy behavior (no profiles)

### The table

1. The author table (Heloísa de Almeida Prado's PHA table or a Cutter-Sanborn table) is copyrighted and **does not ship with Elzevir**. Each library provides its own copy as a text file and references it in the data directory's `elzevir.toml`:

   ```toml
   [call_number]
   author_table = "tabelas/pha.txt"   # relativo ao diretório de dados
   ```

   Without the key, there is no suggestion. An unknown key, a missing file, or a table with no entries prevents `serve` from starting and produces the error message.
2. Each line follows one printed line: `entrada número` (`Assi 848`), `número entrada` (`  848     Assi`, as printed by Cutter-Sanborn), or the PHA line `entrada número entrada` (`Lent 589 Leo`). A tab or `;` can separate parts. Accept a comma only when adjacent to the number (`Sampaio M.,184`). Ignore blank lines and lines starting with `#`. Accept a BOM and Windows line endings. Limits: 8 MiB, 100 000 lines, 512 bytes per line.
3. At startup, the server reports the entry count and lists lines it could not parse, out-of-order numbers (numbering is decimal: `1, 11, 111, 112, 12` compare as text), and duplicate entries (first wins), so they can be checked against the book.

### Author notation

4. Follow the explanation in the PHA table, the same rule as the Koha Nexus Cutter Calculator: use the entry **immediately preceding** the name alphabetically (a name before all entries for its letter takes the first), the capitalized surname initial, the number, and the title initial.
5. Compare names in lowercase, without accents, using only letters, digits, and single spaces. Read `M'` and `Mc` as `Mac`. Join prefixes `van der`, `van den`, `van de`, `de la`, `de las`, `de los`, `von der`, `von`, and `la`, `le`, `les`, `du`, `des`, `van`, `ten`, `ter`, `del`, `della`, `delle`, `di`, `da`, `de`, `dos`, `das`, `do`, `lo`, `el`, `al` to the next word (`La Fontaine` → `lafontaine`). Remove the apostrophe (`O'Donnel` → `odonnel`). Any accent goes, and a Latin letter that is not an accented one files as `ø` → `o`, `ł` → `l`, `æ` → `ae`, `ß` → `ss`. A name that starts in another alphabet has no entry, even when letters from A to Z come after: Elzevir never takes a later letter for the initial.
6. The main entry determines the lookup: person or family (`Sobrenome, Prenome`) by name, organization, event, or jurisdiction by the first word. Without a main entry, use the first word of the title after the article and omit the title initial.
7. Derive the title initial from the Instance's title proper (before ` : ` and ` / `) after removing the initial article (`o`, `a`, `os`, `as`, `um`, `uma`, `uns`, `umas`, `the`, `an`, `el`, `la`, `los`, `las`, `lo`, `le`, `les`, `un`, `une`, `il`, `gli`, `der`, `die`, `das`, `ein`, `eine`, and `l'`). A title initial `l` becomes uppercase `L` to distinguish it from digit 1.

### The suggestion

8. The suggested call number is the Work's primary classification (DDC in Palotina), author notation, and from the 2nd edition onward `N. ed.` (read from the start of the edition statement). `Assis, Machado de` + *Dom Casmurro*, 2. ed., in 869.3 → `869.3 A848d 2. ed.`.
9. The item grid shows the suggestion above the rows with the table entry that supplied the notation. A new row with an otherwise empty call number begins with the suggestion in italics until saved or changed. A new row after a filled row still copies the call number from above ([items](items.md), item 19).
10. Without a table, an entry for the name's letter, or a leading letter in the name, show no suggestion and leave the grid as before.

## 2. Source in Koha

- In the pinned Koha release, `cataloguing/value_builder/callnumber.pl` increments numbers with an optional prefix. Notation comes from the Koha Nexus Cutter Calculator (`KohaEasy::Cataloguing::Rules::notation`), which follows the PHA table explanation.

## 3. Parity

`livre`: interface and configuration. Profiles support omitting the title letter and adding copy information. A fixed main entry and reading a table from PDF are deferred.

Tests: `crates/elzevir-domain/src/call_number.rs` (table and notation), `crates/elzevir-app/src/call_number/mod.rs` (suggestion), `crates/elzevir/src/config/mod.rs` (`elzevir.toml`), and `crates/elzevir-web/tests/staff_catalog.rs` (grid).

## 4. Named profiles

An administrator uses the catalog settings page to preview and save a named layout.
Profiles share the settings version and writer audit trail with barcode settings.
A stale edit cannot replace another edit. Remove the last profile to restore section 1.
The table remains an installation input. Profiles can also work without any table.
An installation can keep several tables in one file. No third-party data is bundled.

Each profile chooses the main Work classification or a scheme (including local
sources), a notation, the significant title mark length, edition and copy rules,
and an ordered layout. Each semicolon-delimited part contains one token and optional
literal text around it. Missing optional parts lose their literals. Unknown, repeated
or malformed parts are refused. Preserve signs and leading zeroes. If multiple
distinct numbers match, require a choice. Never silently substitute another scheme.
A local table uses its exact or preceding entry. Language-specific articles apply
to the title. Title entry gets no second mark. A year is not an edition.

The grid offers profiles in name order. Generate previews the current row or
up to 500 empty cells using the saved description and current grid values.
A selected profile disables automatic inheritance of entire call numbers.
No preview writes data. Only explicit application may replace the selected
value. Saving uses the existing atomic Item command, search and export paths.
No change to the classification, historical Items, or Koha mapping.
This slice does not allocate shelf positions, read PDF tables, or renumber existing
collections. The Cutters of the Library of Congress are in section 33.

### Setting up a library

Under Catalog settings, open Call number profiles. Give each profile a distinct
name (up to 64 characters, 32 profiles per institution). The scheme is `primary`,
`ddc`, `udc`, `lcc`, or a local source code as recorded on the Work. Classification
selection never assigns a subject or derives a missing class. Using `lcc` selects
that classification only: the Cutter depends on the notation chosen (section 33), and an
imported item portion counts only with that notation (section 35). Check the result
before accepting it.

The two table modes select a section of the file in section 1. For a table-free installation
use the first three letters or no notation. A title entry omits its work mark.
A mark uses zero to three letters. The first recorded language governs article
removal for Portuguese, English, Spanish, French and German. If unknown, keep
the first word. Check language and heading order in the catalog before generating.

| Example layout | Use |
| --- | --- |
| `{class};{notation};{edition}. ed.;v. {volume};ex. {copy}` | A classification and book number with optional edition, volume and copy |
| `REF {class};{notation};{year}` | A reference collection with publication year |
| `F {notation};{copy}` | Fiction arranged by entry |
| `{class};{notation};{year}` | A Library of Congress call number, with its own Cutter and no title mark (section 33) |
| `R {inventory}` | Local accession sequence, including leading zeroes |

Each token can occur once. Use a space, a slash with spaces or another separator
(up to eight characters). Edition takes a leading positive number of up to three
digits. Year requires four decimal digits. The volume comes from each
Item or is typed for the preview (section 31), and never changes the bibliographic description. Copy and inventory come from
each draft row. A layout is limited to 256 characters and its result to 255.
The administrator can test the layout against two fictional examples without
saving. These demonstrate the layout only, not a particular table.

In the item grid, select a profile, then use Generate or `Alt+G` on the active row.
Review the before and after values. The batch action affects only empty cells.
Choose a classification if prompted and generate again. Apply to draft, edit any
exceptions, then save the grid normally. Canceling a preview preserves the draft.

## 5. Multiple author tables

Keep the original rows first. They remain the default table for old profiles and
legacy suggestions. To add an independent table, append a line starting with
`@table ` and a unique, case-sensitive identifier (1 to 48 ASCII letters, digits,
hyphens or underscores), followed by its rows. Repeat for up to 32 additional tables.
The following numbers are invented for testing.

```text
Ab 101
Am 140
@table local-children
Ab 210
Am 260
@table reference
Ab 310
Am 380
```

Keep the same path in the institution directory for backup and restore. Restart
after editing the file. Select the table in each profile. The layout sample is
fictional. Verify an actual lookup in the item grid. A missing named table
blocks table-based generation until reinstated or explicitly replaced. Never
rename an identifier to reuse it for a different table. The file-wide size and
line limits still apply. Each section needs entries. All use the same lookup
rules. A section does not install a new filing algorithm.

## 6. Automatic selection per Item

In Catalog settings, an administrator can assign one automatic destination to
each profile. Leave it manual (the default), make it the library fallback, or
choose a home branch or a collection within that branch. Match registry IDs,
never display names. Only one profile may own a given destination. To transfer
a destination, first set its old profile to manual. Any profile remains available
for explicit selection. Existing profile data needs no migration.

When assignments exist the grid starts in Automatic. For each draft row, prefer
the collection in its home branch, then the home branch, then the library
fallback. A temporary holding branch never changes the result. Blank home fields
can only match the library fallback. A batch can use several profiles, each
prepared once. Show the chosen profile beside each result. Refuse the full
preview when any row has no matching profile. Where a classification needs a
choice in automatic mode, ask for explicit profile selection to avoid sharing
the choice across schemes. A change to home branch or collection invalidates
an outstanding preview. Applying suggestions and saving remain separate actions.

## 7. Review shared call numbers

Each profile chooses the comparison area: home branch (default), same collection
in that branch, whole library, or off. An unassigned collection compares with
other unassigned items in that branch. A missing home branch makes a local check
incomplete. Always state when a check was disabled or could not run.

Check generated values against saved, non-withdrawn Items during preview. A copy
of the same Instance may share its call number. This includes other rows of the
same draft. Report distinct other Instances and distinguish these cases:

- Same Work, different Instance. Check edition, year and volume.
- Different Works sharing a primary agent record. Check the title mark.
- Other Works. Check classification and the authorized entry, including possible
  homonyms. Shared headings do not establish personal identity.

Show a count and one example for each category with the Instance identifier,
title and edition. Compare case-insensitively for ASCII and ignore surrounding
spaces. Preserve internal punctuation, spaces and leading zeroes. Use an indexed
lookup and reuse identical requests in a batch. These warnings describe a read
snapshot. They do not reserve a number, impose uniqueness, manufacture suffixes
or change existing Items. Manual edits after preview are outside the check.

## 8. Filing the entry

The library chooses two independent rules per profile. Older profiles keep their
current behavior. For people and families, use the recorded heading (default),
the first structured name element, or the part of that element before the first
comma. Preserve compound surnames and particles in their cataloged order. Never
infer a surname from the last word. For organizations and meetings choose the
existing first-word table lookup, the first structured element, or the full
heading including subordinate units. The form of a new profile starts with the
first structured element, which files a unit by its institution, a government body
by its jurisdiction and an event by its name ([open cases](call-number-open-cases.md),
cases 7 to 9). A profile saved without the rule keeps the first word.
Structured boundaries count characters.
For unstructured text the first element is the full heading. Table normalization
still handles particles, accents, apostrophes and Mc. The three-letter method
keeps its original behavior when no new rule is selected.

In the grid, allow a temporary choice of title, a saved contributor, or a local
filing string. Reject a missing or ambiguous selected heading, never silently use
a different person. The local string supplies a lookup entry, never an authority
edit or a raw Cutter number. Show the filing text separately from the matched
table row. Offer a temporary title mark of zero to three letters to distinguish
Works. A title entry never gets a second title mark. Preserve the profile's
notation method (table, letters or none). Run the usual shelf checks again for
every new preview. The explicit choices apply to all selected draft rows.

Two identical headings do not prove identity. Do not invent a suffix from dates,
assign authority identifiers, or claim that an alternative is unique.

### Why the entry was chosen (CN-08 part 1)

1. Each preview says, in words beside the result, where the entry came from:
   the Work's main entry, the title because the Work has none, the title by the
   profile's rule, or a title, contributor or local heading chosen for that
   preview.
2. For a heading it also says how much was filed: the whole heading, the first
   structured element, the part before the first comma, or the first word. When
   a rule stops at the first element and the heading has no structured
   elements, it says that the whole heading was used and why.
3. When the title supplied the entry or the title mark, it says which initial
   article was left out. The language recorded first in the Work decides, by
   the same list as before. When the record has no language with an article
   rule and the first word is an article in one of the ruled languages
   (Portuguese, English, French, Spanish, German), the word is still counted
   and the preview says so, so the cataloger can check the Work's language.
4. In a batch, rows that share their reasons say them once.
5. The reasons are read-only facts of one preview. They are not saved, and no
   number, article list or profile rule changes. A layout without an author
   portion has none.

### Refused entries (CN-08 part 2)

When a heading or title gives no safe entry, the preview proposes nothing and
says the reason, the text it is about, and what to do next:

| Reason | Next step |
| --- | --- |
| The chosen contributor is no longer in the saved record | Reopen the grid and choose again |
| More than one contributor fits | Keep one main entry, or enter a local heading |
| The local heading is empty or longer than 256 characters | Type the filing text |
| The recorded name elements leave nothing to file | Correct the heading, or enter a local one |
| The filing text does not start with a letter from A to Z | Enter a local heading, such as the number written out or the transliterated name |
| The uniform title of the Work could not be read | Preview again, or choose the Instance title |
| The author table has no entry for the initial | Check the table, or type the number |
| The title gives no letter for the title mark | Type the title as it is read, or preview without a title mark |
| The typed title is empty or longer than 256 characters | Type the title as it is read |

Elzevir never transliterates, writes a number out or picks a contributor by
itself. A refusal leaves the draft as it was.

### The title that files (CN-08 part 3)

A title enters the author portion twice: as the entry of a Work without a main
entry, and as the title mark after an author. Each profile chooses which title:

1. **Instance title** (default, and every profile saved before this rule): the
   title of the publication in hand. A translation is marked by its translated
   title. "Default" means a profile saved without the rule: the form of a new profile
   starts with the preferred title (section 25).
2. **Preferred title of the Work**: the uniform title of the Work's Hub (MARC
   `130`/`240` at the edge) or, when the Work has no Hub, the Work's own title.
   The translations of one uniform title get the same mark.

The grid can choose the other title for one preview, under "Adjust entry and
title mark". The choice is not saved and applies to the entry and the mark.

3. When a title other than the Instance's took part, the preview names it and
   says whether it is the uniform title or the Work's.
4. The language of a translation says nothing about the language of its uniform
   title. Elzevir therefore leaves out no initial article of a uniform title:
   it counts the word and, when the word is an article in a ruled language, asks
   the cataloger to check the uniform title. The Work's own title follows the
   Work's language, as the Instance title does.
5. When the Hub's title cannot be read, the preview is refused with the reason.
   It never uses another title in silence.
6. Volumes catalogued with the series title in `240` share one Hub
   ([MARC21 mapping](marc21-mapping.md), section 1.2). Under the preferred title
   they share one mark, so turn such a Hub into a series ([series](series.md))
   or keep the Instance title.

A profile with the default is stored without the rule, exactly as before. No
saved call number changes.

### A title typed as it is read (CN-08 part 4)

A title such as "1984" gives no letter, and Elzevir does not write the number out:
the words depend on the language and on how the title is read. In "Adjust entry and
title mark" the cataloger may type the title as it is read, for one preview.

1. The typed title takes the place of every recorded title, in the entry by title
   and in the title mark. The preview names it. It is not saved in the record.
2. It is used as typed: its first word is never taken for an article ("Um dois
   três").
3. An empty title, one longer than 256 characters or one with control characters is
   refused. The preview never falls back to the recorded title in silence.

The rules of the entry and the title that no cataloger has reviewed yet, the sources
behind each one and how sure it is, are in [open cases](call-number-open-cases.md).

### PHA digits per profile

After resolving a row in the selected local table, keep its printed digits by default
(`original`, including existing profiles). For PHA, choose the printed number
(`pha_three`, up to three digits) or the library's abbreviated form (`pha_two`).
Only the latter drops the final digit of a three-digit number. Keep one- and
two-digit rows and leading zeros. Reject longer rows in either PHA mode.
This local convention applies equally to title entries. It never changes the
filing order, title mark, class, edition, copy, source file or saved Items.
Use the resulting shelf mark for collision checks. No table is bundled.

## 9. Inspect installed tables (CN-01)

In Catalog settings an administrator can inspect the loaded snapshot, with
the number of accepted entries per section, dependent profiles and the first
30 line references per diagnostic type per section. Look up a filing string
in one section without applying profile rules or a title mark. Display the
normalized key, exact or preceding row or first-row fallback, source line
and full notation. Distinguish no file, missing section and missing initial.
Open the page containing the match and browse in groups of 15. A GET cannot
save a profile, edit the file or change an Item. Fatal startup errors retain
their existing behavior. The layout examples remain fictional.

For a numeric field that also appears within a heading, split at the field
boundary. For example, the invented row `B29 29` preserves the heading `B29`.

## 10. Preview a table file (CN-02a)

Under Catalog settings, administrators can check one proposed section without
installing it. Read a local TXT in printed row format or CSV/TSV with explicit
delimiter, encoding, optional header, heading and number columns and optional
second heading. Use one-based column numbers. Keep leading zeroes. Ignore blank
lines and TXT comments. Reject section headers in a single-section preview.
Use the same normalized keys as lookup. Keep the first number for comparison
and distinguish repeats from conflicting numbers. Show changes relative to the
chosen installed section, or check a new table without a baseline. No writes,
automatic activation, table contents in URLs or preview history. Clear results
when inputs change. Offer a downloadable JSON report. XLSX is a separate slice.

Limit each request to 8 MiB, 100,000 physical lines and 64 delimited columns.
Use the existing import reader for quoted fields, UTF-8 with optional BOM and
explicit Latin-1. Report syntax errors by logical record and entry problems by
physical source line. A paired row can contribute two entries. A malformed
mapping or quote stops comparison. Compare first occurrences only, including
when reporting keys absent from a partial file. Return at most ten sample
entries and 1,000 issue references, with 20 shown on screen. Two concurrent
checks can run, with a ten-second processing budget checked between rows.

## 11. Spreadsheet preview (CN-02b)

Accept XLSX by one-based sheet position in workbook order. Report the selected
name and sheet count. Use the same mapping and comparison as CSV. Skip the
first populated row for a header and preserve worksheet row numbers across
gaps. Preserve text digits exactly. Warn on numeric notation cells because
display formatting can hide lost leading zeroes. Refuse cell formulas anywhere
in the workbook, even with cached values. Never follow links. Apply the import
archive and XML checks with a 32 MiB expanded limit and the preview limits on
the selected sheet. This stricter policy leaves migration imports unchanged.

## 12. Reproducible version candidates (CN-03a)

The preview report includes an optional candidate with format and SHA-256
or an explicit reason for withholding it. Only one complete section can
become a candidate. Reject empty input, invalid entries, conflicting keys,
numeric spreadsheet notation that needs review, decreasing decimal numbers,
lossy conversion and oversized output. Equal normalized keys with identical
numbers keep the first spelling as in preview. Counts and comparisons remain
available when a candidate is withheld.

Format 1 sorts by the lookup key, then writes each number as text, a tab,
the trimmed heading and LF in UTF-8 without BOM. Apply the same 8 MiB and
100,000 line ceilings after expanding paired headings. Require exact agreement
with the production reader on every heading, key and number. The lowercase
SHA-256 covers these bytes alone. On reload check format, digest, limits and
canonical encoding. Source lines remain in the preview report. Version line
numbers refer to the canonical order. No installation or retained upload.
See [ADR 0025](../../adr/0025-author-table-versions.md).

## 13. Section storage (CN-03b)

In-process administrator commands only. The default section has the empty ID.
Named IDs follow the installed file syntax. Store immutable verified content,
source and edition per section and creation revision. The latest committed
event selects its version. Each event references the writer audit row for
actor and UTC time. Keep content out of audit JSON. A missing or disabled
account cannot change a section.

First publication expects revision zero. A reviewed file baseline supplied
by the caller is captured at version zero in the same savepoint. A new
section has no such version. Further publications and rollbacks must match
the current revision. Rollback selects a verified older version in the same
section, records a fresh revision and never copies or deletes the payload.
Refuse missing targets, the already selected version and corrupt content.
An absent section and failed verification are distinct read outcomes.

Only the storage contract is available here. File resolution and Item
generation remain unchanged until the takeover, profile impact, stale
preview and recovery checks in CN-03 and CN-04 are integrated.

## 14. Review of affected profiles (CN-03c)

When comparing an upload with an installed section, list the saved profiles
that look up that exact section for the notation part, including title entry.
Distinguish an empty list from a standalone check without a comparison.
Include the sorted names and a fingerprint of the section and matching
profile definitions in the report. Do not include the definitions themselves.

The internal writer repeats this comparison inside the transaction for
publication and rollback. A changed match, including edits under the same
name, requires a fresh review. Unrelated profiles do not invalidate it.
This check does not authorize activation. The preview remains read only.

## 15. Confirm a reviewed publication (CN-03d)

A review in the application layer binds the exact upload bytes, parsed
mapping, section, declared source and edition, validated candidate, current
section content, expected revision and affected profiles. Confirmation
reparses the submitted bytes and rebuilds the comparison. Only an identical
review can produce the internal publication command. A review is ephemeral,
contains no table rows and grants no permission.

First takeover captures the selected startup section for rollback. Refuse
skipped lines, duplicate keys, decreasing numbers and sections that cannot
round trip. Only an explicitly new section may lack a baseline. For a managed
section use the verified selection and its revision, ignoring any shadowed
file. The writer still checks permission, revision and profile impact in its
transaction. No activation route is available before recovery verification.

## 16. Snapshot integrity (CN-04a)

Before accepting a snapshot, verify every stored author section with the
production version reader, including unselected versions and file baselines.
Require contiguous selection history, a corresponding publication for each
version and a valid target within the same section for every event. Verify
the selection against its audit record. A damaged history must not silently
resolve from the file. Reject invalid images without repairing the source.
Older snapshots from before migration 227 remain valid without these tables.

## 17. Generation reads one view (CN-04b)

Every generation path reads the author table through one view per request:
the legacy suggestion in the Items grid, the profile preview and the check
that a saved profile names an existing section. The view takes the startup
file and the latest selection of every managed section from one committed
SQLite snapshot. A managed section shadows the file section with the same ID,
including the default section, and takes effect without a restart. A section
that exists only under management can be selected in a profile. The settings
inspection still shows the startup file. Showing managed content there is a
separate slice.

If the selected content of a managed section fails verification, a profile
that consults that section refuses with its own message and nothing falls
back to the file. Other sections and profiles that consult no table keep
working. The legacy suggestion is then omitted. Verified content is kept in
memory by format and digest. Content is immutable, so a cached parse is the
same content. Damage to stored bytes after the first read in a process is
found by the snapshot and restore checks of section 16, not by generation.

Each preview returns a pin: a digest of the definitions of the profiles it
used and, for each section they consult, the managed revision, version and
digest, or a digest of the file section's rows, or its absence. Before Apply
to draft fills any cell, the grid sends the pin back. The server recomputes it
from the current profiles and view. A different pin, a removed profile or a
section switch refuses the apply with a message that nothing was applied and
a fresh preview is needed. Changes to other profiles or sections do not
invalidate it. Apply still requires the draft to be unchanged since the
preview. Saving remains a separate action. A switch never changes the call
number of a saved Item, a draft cell or a pending preview. Generation and
apply checks are read only. No route activates or rolls back a section.

## 18. Inspect the sections generation uses (CN-04c)

The inspection of section 9 and the upload comparison of section 10 read
the same view as generation (section 17). The section list includes managed
sections that exist only in SQLite. Counts and rows come from the selected
saved version where one exists, otherwise from the startup file. The
inspection states the source. For a managed section it gives the saved
version, the revision, and the declared source and edition. It also says
when that version replaces a startup file section with the same ID, which
generation no longer reads. Line numbers then refer to the canonical order
of the saved version, not to the uploaded file.

An upload compared with a managed section compares with its selected
version. If that version fails verification, the inspection shows the
refusal of section 17 with no rows, and the upload comparison refuses with
the code `unverified`. The section stays listed with no entries. These
pages remain read only.

## 19. Publish and roll back from a held review (CN-04d)

Publication and rollback are server routes for an account with the catalog
policy permission in the signed-in session. Each request carries the session's CSRF token in the
`X-CSRF-Token` header. Without the header the answer is 403. Without the
permission the answer is the refusal of the staff interface.
The writer checks the account, the section revision and the profile impact
again inside its transaction (section 15), so a check in the web layer never
stands alone.

1. `POST /equipe/admin/catalogo/tabela/revisao` takes the file bytes, the
   mapping of section 10 with a required `section`, and `source` and
   `edition`. The server chooses the baseline from the view generation reads
   (section 17): the selected managed version, the startup file section at
   first takeover, or none for a new section. Nothing is written. The answer
   holds the comparison report and a one-use token.
2. The session keeps the review fingerprint of section 15, the mapping, the
   source and the edition, for 15 minutes. A new comparison replaces the one
   held. Sign-out, the end of the session or the loss of the permission
   drops it. Another session, even of the same account, cannot reach it.
3. `POST /equipe/admin/catalogo/tabela/publicar?token=…` takes the file
   bytes again. A token that does not name the held comparison changes
   nothing and does not use it up. A matching token uses it up before the
   body is read, whatever the outcome, so a request can publish it once.
   The server rebuilds the submission from the resent bytes, the held mapping
   and provenance, and a fresh view and fresh profiles. A difference from
   what was reviewed refuses with `stale`.
4. `POST /equipe/admin/catalogo/tabela/reverter` names `section`, the
   `expected` revision, the `version` to select and the `impact`
   fingerprint of the profiles the administrator saw. A different impact
   or revision refuses with `stale`. The version must exist in that section
   and differ from the selected one (`target`). A version that fails
   verification cannot be selected (`corrupt`).
5. When the selected managed version fails verification, a comparison of that
   section refuses with `unverified`. Rollback to a verified version is the
   way out, and publication works again after it.
6. Refusals answer JSON with a `refusal` code (`stale`, `expired`,
   `invalid`, `target`, `unverified` or `corrupt`) and a message in the
   interface language. The message says nothing was written, the fact, the
   rule, and the next step. A comparison with row problems answers the report
   of section 10 instead.
7. Each publication and rollback is recorded once in the History of the
   catalog settings, as "Author table section published" or "Author table
   section rolled back to an earlier version".
8. Publication and rollback change only the section selection. Saved Items
   keep their call numbers. Previews made before the change are refused on
   apply (section 17).

### The screen (CN-04d part 2)

9. The upload panel of the catalog settings offers the default section,
   each existing section and a new named section. A new name uses letters,
   digits, hyphen or underscore, up to 48 characters. When a section is
   chosen, the panel asks for the source and edition and offers "Review for
   publication" next to the plain check.
10. A review shows the same counts, sample, issues and profile impact as the
    check. Then a confirmation names the section and says what publication
    does: generation reads the file at once, earlier previews are refused on
    apply, and saved Items keep their call numbers. Focus moves to "Publish
    this version". Any change to the file or the choices drops the review. A
    file with row problems answers its report, with no publication offered.
11. After publication or rollback the page opens the inspection of that
    section with the notice "The author table section changed" and its
    updated version list.
12. The inspection of a managed section lists its saved versions, newest
    first: version, source, edition, the start of the fingerprint, and which
    version generation reads. Version 0 is marked as the startup file before
    takeover. The list appears even when the selected version failed
    verification, because rollback is the way out.
13. "Select this version again" asks once, with the consequences, and focus
    moves to the confirmation. Cancel returns focus to the version. The
    request names the section, the revision and the profile impact the page
    showed. A refusal from either step appears in the panel's status line
    with focus on it.

## 20. The declared notation system (CN-05 part 1)

1. A saved version can carry the notation system the library declares for its
   copy: `pha` (Heloísa de Almeida Prado) or `cutter_sanborn` (any edition,
   named by the edition label). The declaration is optional. A table without
   one stays generic and works as before.
2. The declaration is the library's statement about its own copy. Elzevir
   does not check the numbers against a printed edition, and the screen says
   so. The original Cutter tables and Málaga are not offered until CN-06.
3. The review of section 15 binds the declaration with the source and
   edition, so changing it after the review refuses with `stale`. An
   identifier the server does not know refuses with `invalid`.
4. Declaring the system of a saved version means publishing its file again.
   Versions are immutable: each keeps what was declared for it, and rollback
   restores that declaration with the content.
5. The inspection of a managed section states the declared system or its
   absence, and the version list shows it per version. The startup file
   cannot declare a system, so version 0 has none.
6. Migration 341 adds the column. Versions saved earlier have no declaration.
   Snapshot verification (section 16) compares it with the audit record.
   Images from before the migration stay valid.
7. The declaration changes no lookup, number, profile or saved Item. Section 21
   gives the advice about a digit rule that does not fit it.

## 21. Advice about the number rule (CN-05 part 2)

1. The two PHA number options ("PHA digits per profile") were made for
   PHA. A profile *misfits* when it reads a section whose selected version is
   declared as another system and uses either option. "As printed in the
   table" fits every system. A version without a declaration, the startup
   file, and a layout that reads no table have nothing to compare.
2. This is advice. It never blocks saving, publishing or rolling back, never
   changes a profile, and generation keeps using the saved rule until a person
   changes it.
3. It appears where the choice is made: beside the number option of the saved
   profile, with a mark on the profile's closed heading. The inspection of the
   section, the question before publishing and the question before a rollback
   name the affected profiles.
4. The advice states the declared system, the option at issue, and what to
   check. Assistive technology reads it with the button that confirms.
5. The item grid does not repeat it: the cataloger cannot change the profile
   there, and the preview already shows the resulting number.

## 22. The neighbors on the shelf (CN-12)

The preview of **one** call number shows where it would stand: the saved Item right before
it, the number itself, and the saved Item right after it, with their titles.

1. The area is the comparison area of the profile (section 7): home branch, same collection
   in the branch, or whole library. With the comparison off, or with no home branch filled
   in, the preview shows no place, and the notice of section 7 says why.
2. The order is the contract of [shelf order](shelf-order.md), by the scheme of the profile.
   "Primary classification" takes the scheme recorded in the Work.
3. Withdrawn Items, Items without a call number and the saved Item being edited are left
   out. Rows of the draft are not on the shelf yet, so they are left out too. For the same
   reason a batch of two or more rows shows no place.
4. Items that share the call number stand right before it, the one with the highest
   identifier nearest.
5. When there is nothing on one side, the preview says the number would be the first or the
   last one of the area.
6. A saved call number that does not read by the scheme has no certain place. It is not
   shown as a neighbor, and the preview says how many Items were left out for it.
7. When the previewed number itself does not read by the scheme, or the scheme has no known
   order, the preview says Elzevir cannot tell the place and asks the person to check the
   shelf. When the shelf cannot be read, it says so.
8. The place is advice from one read snapshot. It reserves nothing, refuses nothing, and
   writes nothing. Manual edits after the preview are outside it, as in section 7.

**No index is stored.** The roadmap expected an indexed, versioned order with backfill and
invalidation. Reading the call numbers of the area and ordering them in memory gives the
same answer with nothing to go stale: no migration, no key to rebuild when the contract
changes, no Item touched. Measured on 2026-12-22 with 100,000 saved Items, release build:
median 115 ms
for Dewey and 121 ms for UDC over the whole library, 94 ms for a branch with 80,000 of
them (95th percentile up to 125 ms, 40 readings each). Revisit this if a library is so
large that the preview feels slow, or when a screen needs to page through a whole shelf in order.

**Koha:** Koha browses the neighbors in the OPAC (preferences `OPACShelfBrowser` and
`ShelfBrowserUses…`), which is item `W4-11` of the evolution roadmap and may reuse this
search. This section was not compared with it. Parity: `livre`.

Evidence (N2): the search agrees with a whole shelf put in order, as a property
(`call_number::shelf` in `elzevir-app`); area, withdrawn and edited Items in the store; both
languages in `elzevir-web`; the running server, and saved Items unchanged, in
`crates/elzevir/tests/catalog_settings_page/neighbors.rs`; Chromium and Firefox in
`e2e/call-number-apply.mjs`.

## 23. Ways out of a shared call number (CN-13 part 1)

When the preview of **one** call number finds other books with it (section 7), it offers
call numbers that no other book of the area has, each with its reason. The shared number
stays chosen until the person picks another, and may be kept.

1. The closest relation among the books that share the number decides what is offered:

   | Shares with | Offered, in this order | Why |
   | --- | --- | --- |
   | Another edition of the same Work | The year of publication, when the layout does not show it | The book number keeps the editions together |
   | Another Work of the same main author | For a translation, the translator's initial (section 26). More letters of the title | The author number keeps the author together |
   | Another author, for a biography or criticism under its subject | More letters of the writer's name, then as below | It is most often another book about the same person, whose books a new digit would part (sections 27 and 28) |
   | Another author | The whole number of the table, when the profile abbreviates it (PHA with two digits). One more digit in the author number. More letters of the title | One more digit is instruction 3 of the Cutter-Sanborn table ([open cases](call-number-open-cases.md), case 1) |

   The same author means the same agent record. Two records with the same heading count as
   two authors, as in section 7.
2. The digits are tried in the order 5, 3, 7, 2, 4, 6, 8, 9. The sources of case 1 say to
   avoid 0 and 1 and that 5 leaves room on both sides. The order of the others is ours.
3. Each way offers at most one number: the first that no other book of the area has. The
   check is the one of section 7. If it cannot run, nothing is offered as free.
4. The number of a title entry may grow like an author's. A title entry has no title mark,
   so longer marks are not offered for it. A number made of letters has no digit to add.
5. The year goes after the class, the author portion and the edition, before the volume
   and the copy. A record without a four-digit year does not offer it.
6. Each option shows its own place on the shelf (section 22). The list does not judge
   alphabetical order: when the new author files before the one already there, the extra
   digit still files after, and the neighbors make that visible.
7. When there is nothing to offer, the preview says so and asks to check the edition, the
   year and the volume, or to keep the number and edit it in the grid. Elzevir never makes
   up a suffix.
8. Nothing is reserved. Two people previewing at the same time may be offered the same
   number. A batch of two or more rows offers nothing, only the notices of section 7.
9. "Apply to draft" writes the option chosen. As before, only a save changes an Item.

Reuse of a number already on the shelf and the check on apply are section 24.

Parity: `livre`. Evidence (N2): the rule for each relation, the digit order, abbreviated
numbers and title entries in `call_number::alternatives` (`elzevir-app`); the running
server in `crates/elzevir/tests/catalog_settings_page/neighbors.rs`; choosing and applying
an option in `e2e/call-number-apply.mjs`, Chromium and Firefox.

## 24. The number an author already has, and the check on apply (CN-13 part 2)

Once a book was told apart by one more digit, the next book of the same author must follow
it. Otherwise the author's books part on the shelf.

1. The preview of one call number reads the call numbers the main author's Works already
   have in the comparison area: every Item that is not withdrawn, of every Instance of
   those Works, this one included. The same author means the same agent record.
2. A number counts when it is of the same class, starts with the same letter, and its
   digits are the ones the table prints, whole or followed by more. Any other number is
   left alone: it may come from another table, and Elzevir does not guess.
3. When the author's books use a number other than the generated one, that number is the
   first option of section 23, even if no other book shares the generated one. The most
   used number wins, then the shortest. The generated number stays chosen until the person
   picks another.
4. An author who also has the generated number is not asked again, unless a book of
   another author shares it.
5. When the author's number is offered, no new digit is: a second number would part the
   author's books. Longer title marks are still offered.
6. If another book has the author's number whole, the option goes on with the year when
   that book is another edition of the same Work, or with more letters of the title when it
   is another Work.
7. This applies when the main entry of the Work gives the notation. A title entry, a local
   entry or another person chosen for the preview has no number to follow.
8. **On apply**, the server compares again each number that is about to enter the draft,
   batches included. If more books have it than the preview said, nothing is applied, and
   the message names the number and asks for a new preview. A number the preview could not
   compare, or whose comparison is off, is not compared here either.

This narrows the time in which two people can take the same number, and does not close it:
a number is not reserved, two people may still save it, and the next preview of either book
shows it as shared. A number typed or edited by hand in the grid is not compared.

Parity: `livre`. Evidence (N2): the choice of the number and its follow-ups in
`call_number::alternatives` (`elzevir-app`); the author's numbers by area in the store; the
running server, with an author told apart before and a number taken after the preview, in
`crates/elzevir/tests/catalog_settings_page/neighbors.rs`; a number taken while the preview
is open in `e2e/call-number-apply.mjs`, Chromium and Firefox.

## 25. The language letter of a translation (CN-09 part 1)

A translation stands beside its original when both have the author number and the title mark
of the original, and a letter for the language tells them apart: `S544s` for *The sands of
time* and `S544s.P` for its Portuguese translation. It is instruction 10 of the
Cutter-Sanborn table ([open cases](call-number-open-cases.md), case 15).

1. Each profile chooses what stands before the letter, or no letter: **no letter** (default,
   and every profile saved before this rule), against the title mark (`S544sP`, as in
   Cutter's examples), after a point (`S544s.P`) or after a colon (`S544s:P`). The letters
   follow the whole author portion, so a profile without a title mark or a title entry has
   them too. A layout without `{notation}`, or a profile without an author notation, has
   none.
2. The letters come from a list the profile keeps, such as `por P; eng I`: a three-letter
   language code, a space and one to four letters from A to Z, separated by semicolons. The
   form starts with a list in the language of the interface, because the letter is the
   initial of the language's name in the library's own language. Once saved, the list
   belongs to the profile: changing the interface language changes no call number. A list
   with a mistake or a repeated language is refused. `fra` and `fre`, and the other languages
   with two codes, are one language.
3. **Only the record says that a book is a translation**: the Work has the language of the
   original (`bf:language` with the part `original`, MARC `041 $h`) and a language that is
   not it, or a "translation of" relation to another Work. Elzevir never infers it from a
   title. A Work in the language of the original gets no letter.
4. When the Work has a uniform title that differs from its own and the record does not say
   whether it is a translation, the number gets no letter and the preview says so.
5. A bilingual edition gets the letters of its one language that is not the original's. The
   preview is refused, with the reason and the next step, when the translation has no
   language, has more than one, or has one the profile's list lacks.
6. In "Adjust entry and title mark" a person may leave the letters out or type them, for one
   preview. Typed letters go where the profile puts them, or after a point when the profile
   has no rule. Nothing is saved in the record.
7. The form of a new profile starts with the preferred title of the Work and the letter
   after a point, the practice UFES reports for most Brazilian libraries. Saved profiles
   keep their rules, and no saved call number changes. The caution of section 8 on volumes
   that share a series title applies.
8. On the shelf, letters written with a capital against a book number, after a point or a
   colon, belong to that book number ([shelf order](shelf-order.md)): `S544s.E 2. ed.` is an
   English translation in its second edition, not copy 2.

Out of this part: the initial of the translator, which is section 26; treating books in the
national language as originals; and the translation numbers of the Library of Congress, which
belong to CN-07.

Parity: `livre`. Evidence (N2): the rule, the record's cases, the refusals and the list in
`call_number::translation` (`elzevir-app`); the order in `shelf_order` (`elzevir-domain`);
both languages in `elzevir-web`; imported translations on the running server in
`crates/elzevir/tests/catalog_settings_page/translation.rs`; the typed letters in
`e2e/call-number-apply.mjs`, Chromium and Firefox.

## 26. The translator's initial (CN-09 part 2)

Two translations of one work into the same language have the same author number, title mark
and language letter. Instruction 11 of the Cutter-Sanborn table tells them apart by the
initial of the translator's name after the language: `G599fEd`. UFES writes it in every
translation, `S544s.Pl` for the one by A. B. Pinheiro de Lemos ([open
cases](call-number-open-cases.md), case 15).

1. Each profile chooses: **only when offered for a shared number** (default, and every
   profile saved before this rule) or **in every translation**. The form of a new profile
   starts with the second. Without the language letter there is no translator's initial, and
   the choice is not saved.
2. The translator is the first contributor recorded with the role of translator: the relator
   code `trl` or the term in Portuguese, English or Spanish. The letter is the first of the
   recorded heading, in lower case, so that it does not read as part of the language.
3. The preview names the translator. When the profile asks for the initial and the record
   has no translator with a name in letters from A to Z, the number goes without it and the
   preview says so. It is not refused: the language letter already does its part.
4. When a translation shares its number with another Work of the same author, the first way
   out of section 23 is the translator's initial, then two and three letters of the name.
   More letters of the title come after. A profile that already writes the initial goes on
   from two letters. A record without a translator is offered only the title.
5. Letters left out for one preview take the translator's out too. Letters typed for one
   preview keep the profile's rule for the translator.

Nothing is saved in the record, and no saved call number changes.

Parity: `livre`. Evidence (N2): the roles, the letters and the ways out in
`call_number::translation` and `call_number::alternatives` (`elzevir-app`); both languages in
`elzevir-web`; imported translations on the running server in
`crates/elzevir/tests/catalog_settings_page/translation.rs`.

## 27. Biographies under the person they are about (CN-09 part 3)

The biographies of one person stand together when the author number is that person's and the
mark is the initial of the writer: `E358b` for Brown's book on Einstein and `E358r` for
Rohden's. UFES, FURG and the National Library of Medicine do so ([open
cases](call-number-open-cases.md), case 17).

1. Each profile chooses: under **the main entry**, as any other book (default, and every
   profile saved before this rule), or under **the person the book is about**. Two branches
   may choose differently. The form of a new profile starts with the person. A profile that
   always enters by title has no such rule.
2. **Only the record says that a book is a biography:** the form and genre "Biographies" or
   "Biography", "Biografia" (LCGFT or the library's own term, `008/34` and `655` in MARC), or
   that term as a subdivision of the person (`600 $v`). A person as subject is not enough,
   and biographical fiction is not a biography.
3. The person is the one recorded as subject. If several are, the one with the subdivision;
   if that does not settle it, the main entry is used, and the preview names the people and
   says how to choose. A biography with no person as subject also uses the main entry, and
   the preview asks for the subject. An uncontrolled term is not a name to file by.
4. The mark is the initial of the main entry, with as many letters as the profile's title
   mark. A book with no main entry has the title's mark. The rule of the profile for people's
   names applies to the person too.
5. An **autobiography** (the same terms: "Autobiographies", "Autobiografia") stays under its
   writer and has no mark, so it stands before the biographies. A second one shares the
   number, and section 23 offers letters of its title. Elzevir does not compare the names of
   the writer and the subject: the term says it.
6. In "Adjust entry and title mark" a person may choose any of the people the book is about,
   whatever the profile or the form says, or the main entry, for one preview.

No saved call number changes.

Parity: `livre`. Evidence (N2): the terms, the people, the choices and the ways out in
`call_number::biography` and `call_number::alternatives` (`elzevir-app`); both languages in
`elzevir-web`; two branches with opposite rules on the running server in
`crates/elzevir/tests/catalog_settings_page/biography.rs`.

## 28. Criticism under the author it is about (CN-09 part 4)

Studies of an author's work stand right after the author's own books when they take the
author's number and a capital `Z` in place of the mark: `A481Z` for a study of Jorge Amado,
after `A481c` and `A481d`. It is the first of the two forms UFES teaches ([open
cases](call-number-open-cases.md), case 19).

1. Each profile chooses: under **the main entry**, as any other book (default, and every
   profile saved before this rule), or under **the author it is about**. Two branches may
   choose differently. The form of a new profile starts with the author.
2. **Only the record says that a book is criticism:** the subdivision "Criticism and
   interpretation" or "Crítica e interpretação" of a person as subject, or the form and
   genre "Literary criticism" or "Crítica literária". A person as subject is not enough.
3. The author is chosen as the person of a biography is (section 27, item 3): with several
   people, or none, the main entry is used and the preview says why.
4. The number is the author's and a `Z`. The critic's letters come after it only when a
   person asks for a mark in the preview, or to tell two studies apart: `A481Zs` for the one
   by Sousa.
5. A book that the record calls a biography too follows the rule of biographies, when the
   profile has one.
6. In "Adjust entry and title mark" a person may choose the author, or the main entry, for
   one preview.
7. On the shelf a capital `Z` right after the digits of an author number comes after every
   other mark, also after a title that starts with `z` ([shelf order](shelf-order.md),
   item 9).

**Not covered.** Criticism of one work gets no mark for that work: Illinois adds a `Y` after
the title's letter. A Work recorded as subject, with no person, uses the main entry. UFES's
second form, with the critic's own number after the `Z` (`A481Z S725`), is typed by hand.

No saved call number changes.

Parity: `livre`. Evidence (N2): the terms, the people, the choices and the ways out in
`call_number::criticism` and `call_number::alternatives` (`elzevir-app`); the place on the
shelf in `shelf_order` (`elzevir-domain`); both languages in `elzevir-web`; two branches with
opposite rules on the running server in
`crates/elzevir/tests/catalog_settings_page/biography.rs`.

## 29. Collections under their title (CN-09 part 5)

The catalog rules give no main entry to a collection of works by several people that
somebody only organized, so its author number comes from the title. UFES, FURG and the
others read say the same ([open cases](call-number-open-cases.md), case 11). Many records
still name the organizer as the main entry, and the number then comes from that name.

1. Each profile chooses, for these records: under **the main entry**, as any other book
   (default, and every profile saved before this rule), or under **the title**. The form of a
   new profile starts with the title. The record does not change.
2. **Only the role says so:** every role recorded for the main entry is organizer, editor,
   compiler or coordinator, by relator code or by its term in Portuguese, English or Spanish.
   Someone recorded as an author too, or with no role, keeps the entry.
3. A title entry has no title mark, and the preview says why the title was used.
4. In "Adjust entry and title mark" a person may choose the organizer for one preview.
5. When two title entries share a number, the ways out of section 23 are one more digit, also
   when both books have the same main entry: there is no mark to lengthen.

**Other collection rules of CN-09, which need no new choice:**

| Case | How a library does it |
| --- | --- |
| Adaptation | The catalog names the adapter as the main entry, and the number follows it (open cases, case 20) |
| Collected works of one author | The author's number and the title mark, `A848o` for *Obras completas* (open cases, case 21) |
| Children's, reference and other local collections | A profile for the branch and collection (section 6), with the prefix written in the layout, such as `R {class}` |

No saved call number changes.

Parity: `livre`. Evidence (N2): the roles and the choice for one preview in
`call_number::compiled`, and the ways out in `call_number::alternatives` (`elzevir-app`); both
languages in `elzevir-web`; two branches with opposite rules on the running server in
`crates/elzevir/tests/catalog_settings_page/biography.rs`.

## 30. The year of an event (CN-10 part 1)

The papers of every edition of a congress have the same main entry name, so they share the
author number, and the title mark is the same `a` of *Anais* too. The Library of Congress,
Illinois, INPE and UFES tell them apart by the year of the event, and Illinois and UFES
leave the title mark out ([open cases](call-number-open-cases.md), case 9).

1. Each profile chooses, for a book whose entry is an event: **nothing of its own** (default,
   and every profile saved before this rule), or **the year of the event** in place of the
   title mark: `C749 2013`. The form of a new profile starts with the year.
2. **Only the name of the event gives the year:** its recorded date, or, in a name typed
   whole, what stands between colons in the parentheses at the end, as in `Congresso (25. :
   2013 : Recife)`. The year of publication is never used in its place.
3. When the name has no year, or more than one (`2013-2014`), nothing is added, the title
   mark stays and the preview says what to record.
4. The year goes where the layout has `{year}`, in place of the year of publication. In a
   layout without it, the year goes after the class, the author portion and the edition,
   before the volume and the copy.
5. A title mark chosen in "Adjust entry and title mark" is added to the year.
6. When two books of one edition of the event share the number, the ways out of section 23
   add letters of the title: `C749p 2013`.
7. The rule applies when the event gives the entry, as the main entry or as the contributor
   chosen for the preview. A title entry or typed text has no event.

The name itself follows the profile's rule for organizations and events (section 8). No
saved call number changes.

Parity: `livre`. Evidence (N2): the year, names without one, the layouts and the mark in
`call_number::event`, and the ways out in `call_number::alternatives` (`elzevir-app`); both
languages in `elzevir-web`; two branches with opposite rules on the running server in
`crates/elzevir/tests/catalog_settings_page/biography.rs`.

## 31. The volume of each Item (CN-10 part 2)

Every volume of a set has the same class and author portion, so the volume is what tells
the Items apart. Before this rule the typed volume went to every row of a batch, and a set
had to be numbered one row at a time.

1. **Where it comes from.** With nothing typed under "Volume", each row takes the volume
   saved with its Item: the enumeration, or else the designation as written (Koha
   `952$h`), as imported or received with a serial issue. A new row, or an Item without
   either, has none, and the part leaves no prefix behind. The preview says when the volume
   is the saved one.
2. **Typed.** A typed volume takes the place of the saved ones in every row of the preview.
   It is not saved anywhere but in the call number.
3. **One volume per row.** With this option the typed volume is the first and the next rows
   count from it, in the order of the grid: `1`, `2`, `3`, or `I`, `II`, `III`. A number
   keeps its leading zeroes. `C`, `D`, `L` and `M` alone are taken for lettered parts and
   not for Roman numerals.
4. A range (`1-3`), a letter or a text is not counted: nothing is generated, and the message
   says what to type. Without the option they are used as they are, as for two volumes bound
   together.
5. **No doubled word.** A volume that already says what it numbers, such as `v. 2`,
   `vol 2` or `n. 5 (jan. 2020)`, goes in as written, without the text the layout has around
   `{volume}`. `2`, `1-3`, `II` and `A` take that text.
6. A typed volume in a profile whose layout has no `{volume}` is left out, and the preview
   says so.

The grid does not edit the saved volume yet. No saved call number changes.

Parity: `livre`. Evidence (N2): the numbers and the texts in `call_number::volume`
(`elzevir-app`); saved, typed and counted volumes on the running server in
`crates/elzevir/tests/catalog_settings_page/volumes.rs`; a set numbered and applied in
`e2e/call-number-apply.mjs`, Chromium and Firefox.

## 32. The date of an issue (CN-10 part 3)

A bound volume of a serial is often marked with its volume and its year: `v. 12 1998`. The
year of publication of the record is the year the serial began, so it does not serve.

1. The layout has a part for it, `{chronology}`, as in
   `{class};{notation};v. {volume};{chronology}`. No starting layout has it, and no saved
   profile changes.
2. The date comes only from the Item: the chronology saved with it, as recorded (`1998`,
   `jan. 2020`, `1998-2000`). It is never made from the year of the record. An Item without
   one leaves nothing behind.
3. When the designation used as the volume already has the same date, as `n. 5 (jan. 2020)`,
   the date is not repeated.
4. A typed volume does not replace the date.
5. A supplement or an index has its own word in the volume, as `Suplemento 1`, and goes in
   as written (section 31, item 5).

**What each part of a layout means, and where it comes from:**

| Part | From | Saved |
| --- | --- | --- |
| `{class}`, `{notation}` | The Work and the profile | In the record |
| `{edition}` | The first number of the edition statement, up to three digits | In the record |
| `{year}` | The year of publication, or of the event (section 30) | In the record |
| `{volume}` | The Item, or typed for the preview (section 31) | With the Item; a typed one only in the call number |
| `{chronology}` | The Item | With the Item |
| `{copy}`, `{inventory}` | The row of the grid | With the Item |

Parity: `livre`. Evidence (N2): the date and the designation in `call_number::volume`
(`elzevir-app`); an Item with a date, without one and with a typed volume on the running
server in `crates/elzevir/tests/catalog_settings_page/volumes.rs`.

## 33. The Cutter of the Library of Congress (CN-07 part 1)

A library that uses the Library of Congress classification forms the book number by the
table of the *Classification and Shelflisting Manual*, sheet
[G 63](https://www.loc.gov/aba/publications/FreeCSM/G063.pdf) (July 2013), not by
Cutter-Sanborn or PHA. The table has a few lines and is a work of the United States
government, so it comes with Elzevir and needs no file of the library.

1. **A notation of its own in the profile**, "Library of Congress Cutter". It uses the entry
   the other rules of the profile choose. No saved profile changes. It serves any
   classification, but only `lcc` takes the point of item 4.
2. **The figures.** The second letter gives the first figure and the next letter the second
   one: `Campbell`, `C36`. `Sch` and `Qu` count as one. Two figures at most, as in the
   examples of the manual. Words run on, accents and signs do not count, and `Mc` stays as
   written: `O'Brien` is `O27`. No Cutter ends in 0 or 1.
3. **What the table does not settle, the preview says.**
   - A letter the table leaves out, as the `l` of `Clark`, goes near the end of the span of
     the letter before it: `C58`. The figure 8 is our choice. The manual gives `C58` and
     `C48` for `Clark` and `Chertok`, and `S29` where this rule gives `S28`. After an initial
     S, `ch` is one of the letters of the table: `Sca` to `Scg` come before it (`S28`), and
     `Sci` to `Sdz` after it and before `Se` (`S38`).
   - A text that starts with a numeral takes `A15`, the middle of the span `A12` to `A19`.
   - A text in another alphabet is refused, with the reason (section 8).
4. **The point.** Only the first Cutter has one: `QA76.73 .C66`. A class that ends in a
   Cutter keeps it as part of the class, and the book number follows without a point:
   `TX749.5.B43 C66`.
5. **What was recorded is respected.** A classification with two Cutters is a whole call
   number: nothing is generated after it, and the message says what to do. A book number
   imported apart from the class (`050 $b`) is section 35.
6. **Every Cutter is a starting point.** The Library of Congress adjusts it to the books
   already on the shelf. The preview says so and shows the books on each side (section 22).
   When another author has the same Cutter, the ways out of sections 23 and 24 add one
   figure or keep the author's own. The order of the authors is section 34.

Out of this part: the translation numbers of G 150, and the schedules that have a table of their own, whose Cutters are typed by hand.

Parity: `livre`. Evidence (N2): the examples of the manual and the order of the letters in
`lc_cutter` (`elzevir-domain`); the point, a whole call number, the first word and the ways
out in `call_number::lc` (`elzevir-app`); both languages in `elzevir-web`; imported records
without an author table on the running server in
`crates/elzevir/tests/catalog_settings_page/lc.rs`.

## 34. A Cutter that fits on the shelf (CN-07 part 2)

The books of a class of the Library of Congress stand in the alphabetical order of their
entries, and G 63 asks for a Cutter that keeps it. The table alone does not: `Cobb` and
`Cobblestone` both get `C63`.

1. The preview of **one** call number with this notation reads the Items of the comparison
   area (section 22) that have the same class and the same initial, of other Works, not
   withdrawn. A class that goes on, `QA76.76` or `QA76.73.J38` for `QA76.73`, is another
   class.
2. Each one files by its main entry, or by its title without the initial article when it
   has none, word by word, as written. The nearest name before the book and the nearest one
   after give the span. The same name is left out: section 24 takes care of an author who
   already has a number.
3. When the Cutter of the table is inside the span, nothing is said. When it is not, the
   preview offers the shortest Cutter inside it, the one nearest the middle, so that there
   is room on both sides: between `C63` and `C66`, `C64`. It never ends in 0 or 1.
4. The generated number stays chosen until the person picks the other one. This Cutter takes
   the place of "one more digit" in the ways out of section 23, and is not offered when the
   book shares the number with another of the same author, nor when the author already has a
   number.
5. **When it is not clear, a person decides.** If the two nearest names are out of order
   themselves, nothing is suggested, and the preview says so and what to do.

A profile that files an organization by its first word compares that word with the whole
names of the others. An imported or typed Cutter that follows another table counts as it is.
Nothing is renumbered.

Parity: `livre`. Evidence (N2): what is read from a call number and the span in `lc_cutter`
(`elzevir-domain`); the names, the order and what gives way in `call_number::lc`
(`elzevir-app`); the area, the entry and the language in `shelf` (`elzevir-store`); a shelf
in order and out of order on the running server in
`crates/elzevir/tests/catalog_settings_page/lc.rs`.

## 35. The book number that came with the record (CN-07 part 3)

An imported record often brings the book number another library gave: `.C66 1998` in
[`050 $b`](https://www.loc.gov/marc/bibliographic/bd050.html), which the core keeps as
`bf:itemPortion`. The usual practice in copy cataloging is to accept it, unless the shelf of
the library says otherwise: another book has the number, the author would be out of
alphabetical order, or the Work already has another Cutter there
([Tulane](https://www2.tulane.edu/~techserv/shelflist.html),
[Yale](https://web.library.yale.edu/cataloging/local-modification-lc-call-numbers)).

1. With the notation of section 33 and a class of the Library of Congress, the Cutter
   recorded with that class takes the place of the one of the table. The preview says so.
2. Only the Cutter is used. Its date belongs to the edition of the other library, so the
   layout decides the date. A small letter after the figures stays (`.C66x`), and then the
   marks of the profile are left out.
3. **Its letter must be the initial of the entry.** A number with another letter was made
   from something else, so the table's Cutter stays and the recorded one is offered, for a
   person to choose. When the entry is in another alphabet, the table has nothing to give and
   the recorded number is used.
4. A text that is not one Cutter, with or without a date, is not used, and the preview shows
   it: `1998`, or `.B43 C66`, where only a person can tell which Cutter is the book's.
5. An entry chosen for the preview (section 8) asks for the Cutter of that entry, so the
   recorded one does not count.
6. The recorded Cutter is compared with the shelf as any other one: sections 22 to 24 and
   34 apply. With this notation, any Cutter the author already has in the class counts as
   the author's number, because the Library of Congress adjusts Cutters to the shelf.
7. The record is not changed, and nothing is renumbered.

Parity: `livre`. Evidence (N2): what is read from a book number in `lc_cutter`
(`elzevir-domain`); the letter, the marks, the chosen entry, another classification and the
ways out in `call_number::lc` (`elzevir-app`); both languages in `elzevir-web`; imported
records on the running server in `crates/elzevir/tests/catalog_settings_page/lc.rs`.

## 36. Building a layout from its parts (CN-14 part 1)

A layout such as `{class};{notation};{edition}. ed.;ex. {copy}` asks a librarian to learn a
code. Under Catalog settings, each profile now also shows its layout as a list of parts.

1. Each part has a mark to use it, the text before it and the text after it. A part without a
   value is left out with its texts, as before.
2. The parts in use stand first, in shelf order. Two buttons move a part, by mouse or by
   keyboard, and the focus follows it. A part just marked goes where shelves usually have it:
   classification, notation, edition, year, volume, date of the issue, copy, inventory number.
3. **The written layout stays, and it is the only value sent.** A change in the parts writes
   it, and a change in the text shows in the parts. Opening a profile writes nothing, so
   saving it unchanged keeps the layout to the letter.
4. A text with braces or a semicolon is refused at its field, with the reason, and the layout
   stays as it was. A written layout that cannot be read as parts is said above the list, and
   the parts stay as they were.
5. After each change the two fictional examples of section 4 are drawn again. Nothing is saved
   before the person saves the profile, and the server checks the layout as before.
6. Without JavaScript, only the written layout shows, as before.

Parity: `livre`. Evidence (N2): opening without a change, moving by keyboard, the usual place,
a refused text and a layout written by hand, in Chromium and Firefox, in
`e2e/call-number-apply.mjs`.

## 37. Ready profiles by kind of library (CN-14 part 2)

A new profile has some twenty choices. The form of a new profile now offers six kinds of
library to start from, each with a fictional example of what it gives.

| Kind | Starts with | Example |
| --- | --- | --- |
| School or small library | The first three letters of the author, volume and copy | `005.1 SAM v. 3 ex. 2` |
| Public library | Author table, title mark, edition, volume and copy | `005.1 S123p 2. ed. v. 3 ex. 2` |
| University library | The same and the year | `005.1 S123p 2. ed. v. 3 2026 ex. 2` |
| Specialized library | The same as a university, with the UDC | `004.4 S123p 2. ed. v. 3 2026 ex. 2` |
| Library of Congress Classification | Its Cutter (section 33), year, volume and copy | `QA76.73 .S26 2026 v. 3 c. 2` |
| Personal collection | The first three letters of the author | `005.1 SAM` |

1. A kind only fills the form. Every field can be changed, and nothing is saved before the
   person names the profile and saves it. No saved profile changes.
2. The kinds with an author table use the table installed. Without one, the page already says
   so, and those kinds give no call number until there is one.
3. The kinds are addresses of the same page (`?modelo=school`), so they work without
   JavaScript. Another name shows the usual form.
4. The order edition, volume and copy, and where the year goes, are cases 22 and 23 of the
   [open cases](call-number-open-cases.md). No cataloger has reviewed the kinds.

Parity: `livre`. Evidence (N2): each kind and its two examples in `call_number::starters`
(`elzevir-app`); the chosen kind, another name and nothing saved on the running server in
`crates/elzevir/tests/catalog_settings_page/starters.rs`; the parts of a ready profile in
Chromium and Firefox in `e2e/call-number-apply.mjs`.

## 38. Trying a profile with a book of the library (CN-14 part 3)

The two examples of section 4 are fictional. Each profile form now also takes the barcode of
a book of the library and shows the number the profile in the form would give it.

1. The answer has the title, the proposed number, the number on the book today, and why the
   entry was chosen, with the same text as the grid's preview. It uses the author table
   installed, the volume, the date of the issue, the copy and the inventory number of that Item.
2. **A part of the layout that does not show is explained.** Either the record or the book does
   not have it, such as a year nobody recorded, or a rule of the profile leaves it out, such as
   the first edition.
3. A record with several classification numbers uses the first, and the answer says so. The
   grid still asks (section 4).
4. A refusal is the same as in the grid: no number of the chosen classification, no author
   table, no safe entry. An unknown barcode is quoted.
5. **Nothing is saved:** not the profile, not the Item, not the barcode typed. The form asks for
   the permission of the catalog settings, as the rest of it.
6. The field works with a barcode reader. The Enter it sends never saves the profile, the field
   is empty and ready after each book, and the last book stays: a change of the profile
   shows its new number.
7. Without JavaScript the field does not show, as with the fictional examples.

It does not compare the number with the shelf: that depends on where a new book will go, and
the grid does it before the number is applied.

Parity: `livre`. Evidence (N2): why a part does not show in `call_number` (`elzevir-app`); the
answers, the refusals, the permission and nothing written on the running server in
`crates/elzevir/tests/catalog_settings_page/trial.rs`; a reader's Enter, the field and a change
of the profile in Chromium and Firefox in `e2e/call-number-apply.mjs`.

## 39. The spine label in the trial (CN-15 part 2)

A number that reads well on the screen may not fit the spine. The trial of section 38 now also
shows the label.

1. Under the answer comes a drawing of one label, with the proposed number in place of the one
   on the book today. The rest of the label is of that Item.
2. It is the label the library prints: its default design on its default labels sheet, from
   the same plan as the PDF ([labels.md](labels.md), item 81).
3. **Text that does not fit is told**, below the bottom or past the sides (labels.md, item 82).
   The person can take parts out of the number or choose smaller letters in the design. The
   number is not refused.
4. The lines of the label are also the name of the drawing, for who does not see it.
5. There is no drawing when there is no number, when the library has no default design or
   sheet, when that design does not print the call number, or when spine labels come from the
   library's own Typst template. When the drawing fails, the answer says so and the number
   stays.
6. Nothing is saved or printed.

Parity: `livre`. Evidence (N2): the label alone and the line wider than the label in
`elzevir-domain`; the proposed number, the warning and no label without a number on the running
server in `crates/elzevir/tests/catalog_settings_page/trial.rs`; the drawing, its name and its
change with the profile in Chromium and Firefox in `e2e/call-number-apply.mjs`.

## 40. The spine label in the item grid (CN-15 part 3)

The preview of section 4 also shows the label before a number is applied, by the rules of
section 39.

1. **One row** has the drawing, with its name and the sentence about text that does not fit.
   When the preview offers other numbers (section 23), the drawing follows the one chosen.
2. **Several rows** have no drawing. Each row whose number does not fit the label says so
   under its number, and it can still be applied.
3. The copy and inventory numbers are the ones in the grid. A saved Item brings the rest of
   its label. A row not saved yet has the parts of its Instance and Work: a design that prints
   the branch, the type or the barcode shows them only after the row is saved.
4. When the label cannot be drawn, the preview says so and the numbers stay.

The number applied is the number of the Item everywhere: the grid, the public catalog and the
label read the same field, and a test follows one number through the three.

Parity: `livre`. Evidence (N2): the parts of a row not saved yet in
`crates/elzevir-store/tests/label_reading.rs`; one row, several rows and the same number on the
three screens on the running server in `crates/elzevir/tests/catalog_settings_page/spine.rs`;
the drawing that follows the chosen number in Chromium and Firefox in
`e2e/call-number-apply.mjs`.

## 41. Checking the numbers of the collection (CN-16 part 1)

A library that starts to use profiles already has thousands of numbers. "Check call numbers"
compares them with the numbers the profiles would give. **It never changes one.**

1. **Which Items.** The list of the [Item batches](item-batches.md): barcodes, Item numbers, a
   file, or a search of the Items opened as a batch, with its filters of branch, collection and
   record quality. At most 1,000 at a time (item 4 there). It needs the cataloging permission.
2. **Which profile.** The one each Item takes by its branch and collection (section 6), or one
   chosen for all of them. The proposed number is the one of the grid's preview, with the
   volume, the date of the issue, the copy and the inventory number of the Item.
3. **Each Item has one result:**
   1. *No call number.*
   2. *No classification to read:* the number has no digit.
   3. *Another classification:* the class of the record is not in the number. `869.3` is not in
      `869.35 A848d`; it is in `R 869.3 A848d`.
   4. *Same classification, another ending.*
   5. *The number of the profile with more after it*, as one told apart by hand has.
   6. *Same number, written differently:* only spaces, punctuation or letter case differ.
   7. *Not compared:* the profile gives no number, with the reason, or no profile covers it.
   8. *Same number.*
4. A record with several classification numbers is compared by the one the saved number has.
5. **A number that another book has too** is told beside the result, in the area the profile
   compares (section 7). A profile that lets books share numbers says nothing.
6. **A difference is not an error.** The library may have chosen it, and nothing records who
   did or why. So the page never says that a number is wrong, and every difference is for a
   person to review. A mark that protects a number chosen by hand comes with CN-17, which is the
   first step that could change it.
7. The counts of each result are buttons that show only its Items. The Items shown can be
   downloaded as a CSV file, with the profile and the reason of each.
8. The page ends with a mark of the profiles compared with (the one chosen, or all of them)
   and of their author tables, the start of the one of section 17. Two readings with the same mark used the same rules.

A longer collection, and the scheme as a filter, are in section 42.

Parity: `livre`; Koha has no such comparison. Evidence (N2): each result in `call_number::audit`
(`elzevir-app`); the results, the file, the refusals, the permission and nothing written on the
running server in `crates/elzevir/tests/catalog_settings_page/audit.rs`.

## 42. Checking a whole collection (CN-16 part 2)

The comparison of section 41, for any number of Items. **It never changes one.**

1. **Where.** "Check call numbers" beside "The whole list" of the
   [Items as a list](items-as-a-list.md), at `/equipe/acervo/exemplares/conferencia` with the
   same search in the address: its words and its filters of branch, collection, location, status,
   date and record quality ("To fill in"). It needs the cataloging permission.
2. **The scheme.** "Classification of the record" keeps the Items whose record has a number of
   Dewey, UDC or LCC, of another scheme (or of none named), or no number at all. A record with
   numbers of two schemes is in both.
3. **In parts.** One request reads up to 1,000 Items, in the order of their numbers, each part
   after the last Item of the one before. An Item added or deleted meanwhile makes no other be
   skipped or read twice.
4. **The rest.** "Read all the rest" reads the parts one after another, adds up the counts and
   shows how many are left. "Stop" keeps what was read, and the same button goes on from there,
   as it does when a part does not answer. Without scripts, "Read the next part" shows one part
   at a time and says that its counts are of that part only.
5. **One set of rules.** Each part has the mark of the profiles and author tables (section 41,
   item 8). When it changes on the way, the reading ends and says so: the counts would mix two
   rules.
6. **What is shown.** The counts choose the result, as in section 41. The page shows the first
   1,000 Items of it and says so when there are more. The file has all of them, and is read as it
   is downloaded: canceling the download stops the reading.
7. Nothing is kept: the numbers are of the moment of the reading.

Parity: `livre`; Koha has no such comparison. Evidence (N2): the parts in
`crates/elzevir-store/tests/items_found.rs`; the choice by scheme in `call_number::audit`; two
parts, the file, a search, a scheme, a profile, the permission and nothing written on the running
server in `crates/elzevir/tests/catalog_settings_page/audit_whole.rs`; stopping, going on, the
counts and the file over 2,360 Items in both browsers in `e2e/items-as-a-list.mjs`.

## 43. Applying the numbers and undoing it (CN-17 part 1)

What writes the reviewed numbers in many Items, and gives the old ones back. The page that
reviews and confirms is of section 45, and the mark that protects a number chosen by hand is of
section 44.

1. **A numbered batch** of the common register, `operation_batches` with the domain `items`
   (ADR 0026, decision 10), with who asked, when, for how many Items, how many changed, and the
   mark of the profiles and author tables that were reviewed (section 41, item 8). At most
   20,000 Items.
2. **Slices.** One command opens the batch, and the numbers go in commands of at most 50 Items,
   each one a transaction, so that the desk waits for one slice and not for the batch.
3. **The numbers are the ones reviewed.** The writer composes none. Each comes with the version
   of the Item and of its record at the time it was proposed.
4. **An Item is left as it is**, with the reason kept, when:
   1. it was deleted (*gone*);
   2. the Item or its record is at another version (*changed meanwhile*): somebody edited one of
      them, and the number reviewed may no longer be right;
   3. the library keeps the number it has (*kept*, section 44);
   4. another book has the number, in the area its profile compares (*taken*, section 7). The
      Items the batch already wrote count, so two books of one batch do not get one number.
5. An Item that already has the number is counted as already right, and nothing is written.
6. **The rules.** A slice whose mark is not the one of the batch is refused: a profile or an
   author table changed after the review.
7. **Interruption.** The slices that ended stay. A slice sent again, because its answer was lost,
   does not write its Items twice. The batch can go on or be undone.
8. **What follows.** The version of the Item goes up, and that of its record once for each slice,
   with the search index. The audit log has a line for each command, and the History
   of the record says "Changed in batch 12", and that of the Item "Call number changed in batch
   12".
9. **Undoing** gives back the number each Item had, or none, in slices of 50, also of a batch that
   stopped midway. An Item whose number is no longer the one of the batch was changed by somebody
   since: it keeps its number and is counted. A batch that began to be undone takes no more
   numbers, and one undone is not undone again. The History says "Undid batch 12".
10. A number given back may be one that another book took meanwhile. It is given back all the
    same, because it is what is written on the book, and the check of section 41 shows it.
11. What the batches keep of an Item goes when the Item leaves the bin for good.
12. It needs the cataloging permission.

Limits: a number has at most 200 characters and no control character.

Parity: `livre`; Koha has no such batch. Evidence (N2): `crates/elzevir-store/tests/call_batches.rs`:
the versions, the audit and the register; what changed after the review, was deleted or is taken;
a restart between two slices and a slice sent twice; undoing after a manual edit, a deletion and
a restart; the refusals; the History.

## 44. Numbers the library keeps (CN-17 part 2)

A library has numbers that no profile gives and that are right all the same: a local tradition, a
gift kept apart, a set numbered before the profiles. A person says so, and what changes many
Items leaves them alone.

1. **Where.** On the check of a list (section 41), each Item has a box. "Keep these numbers"
   marks the ones picked, and "Stop keeping them" takes the marks away. The reading of a whole
   collection (section 42) opens the Items picked as such a list, at most 1,000.
2. **The mark is of the number**, not of the Item: it holds while the Item has that very number.
   Whoever gives the Item another number does not have to know about it, and the old number
   written again, or an Item back from the bin, still has its mark.
3. The number kept is the one the person saw. An Item whose number changed since the page was
   opened, or that was deleted, is left alone and counted, as is one without a number.
4. A kept number has the result "Kept by the library" in the check, whatever the profile gives.
   The number of the profile is still beside it.
5. **What it stops:** a batch leaves the Item (section 43, item 4), also when the mark came after
   the review, and undoing a batch does not take away a number kept since. **What it does not
   stop:** a person who edits the Item, the change of a list of Items, or an import.
6. Nothing is marked by itself. A number typed by hand is not a choice to keep: before the
   profiles, every number of a library was typed by hand.
7. The mark changes neither the Item nor its record, so their versions stay. The History of both
   says who marked and who took the mark away.
8. It goes when the Item leaves the bin for good. It needs the cataloging permission.

Parity: `livre`; Koha has no such mark. Evidence (N2): `crates/elzevir-store/tests/call_batches.rs`,
`crates/elzevir/tests/catalog_settings_page/audit.rs`, `e2e/items-as-a-list.mjs`.

## 45. Reviewing, confirming and undoing (CN-17 part 3)

The screen of section 43. A person picks Items in the check of a list (section 41), sees what
each would get, and confirms. Nothing is renumbered in any other way.

1. **Asking.** "Use the numbers of the profile…" on the check of a list sends the Items picked,
   at most 1,000, with the profile chosen there or the one each Item takes. The reading of a
   whole collection (section 42) opens the Items picked as such a list first.
2. **The review** shows, for each Item, the number it has and the one it would get. It writes
   nothing. The Items that stay as they are come in a second table, with the reason:
   1. the library keeps the number (section 44);
   2. the profile gives none, and why;
   3. it already has the number;
   4. the number is too long to be written (section 43, limits);
   5. another book has the number, in the area its profile compares (section 7);
   6. another book of the same list would get the same number. **Neither** is changed: nothing
      here tells which of the two should have it.
3. **Confirming.** The button says how many numbers it changes, and sends the mark of the
   review: the profiles and author tables, and each Item with both numbers. The server reads
   everything again. If the mark is another one, nothing is written, and the page says so and
   shows the new review.
4. **Writing** is the batch of section 43. The versions are read before the numbers are proposed,
   so an edit made between the reading and the writing leaves the Item as it is. What the batch
   itself does to a record with Items in two slices is not taken for an edit.
5. **The page of the batch** opens afterwards: who, when, how many of how many, and each Item
   with the number before, the one reviewed and what became of it: changed, changed and then
   given another number, kept or deleted since, given back, or left, with the reason. The Items
   left come first. Pages of 50.
6. **A change that stops midway** opens the same page, which says that it did not finish. What was
   written stays. To go on, the person checks the list again: the Items done are right already.
7. **Undoing** is behind "Undo this batch…", which says how many Items get their number back,
   and the page says how many do not and why. It is what the undoing does (section 43, item 9),
   also for a batch that stopped midway, and it can be asked again if it stops itself.
8. **The list of the batches**, "Changes to call numbers", is a screen of the Catalog, with the
   latest first, a total and pages of 50.
9. All of it needs the cataloging permission.
10. The labels are not printed again by themselves. The page says that they have to be, and
    leads to the ones to replace (section 47).

Parity: `livre`; Koha has no such screen. Evidence (N2, awaiting N4):
`crates/elzevir/tests/catalog_settings_page/review.rs`, `crates/elzevir-store/tests/call_batches.rs`,
`e2e/items-as-a-list.mjs`.

## 46. The labels to replace (CN-18 part 1)

A batch changes the number of the record, and the label stays on the book until somebody goes to
the shelf. Elzevir keeps which labels those are.

1. **What enters.** Each Item whose number a batch wrote (section 43), or gave back when it was
   undone, with the number on the label the book has. Nothing else enters: an Item the batch left
   alone has the right label, and whoever changes one Item by hand has the book at hand. The Items
   of the batches applied before the queue existed enter when the library is updated.
2. **The label the book has** is what the queue remembers. Changes made before the label is
   replaced do not alter it, so two batches in a row need one new label. The number to print is
   always the one the Item has now, whoever wrote it.
3. **Where a label stands:**
   1. it waits;
   2. a person left it for later;
   3. it was replaced: a person said that the new one is on the book;
   4. the number came back before that, so the label on the book is right and none is printed.
4. **Printing proves nothing.** A sheet may jam, or come out crooked. Only a person who says that
   the label is on the book takes it from the queue, so a print that failed is asked again, and
   the number of the Item is not written a second time.
5. What a person says is of the number they saw. An Item with another number by then, deleted, or
   that no batch changed, is left as it was and counted.
6. A label said to be replaced goes back to the queue when a person says that it was not, or when
   another batch, or the undoing of one, changes the number again. One left for later also waits
   again when its number changes.
7. An Item that was left without a number has a label to take off, and is told the same way.
8. Neither the Item nor its record changes, so their versions stay. The History of both says what
   was told of the label and by whom. A list has at most 1,000 Items, each once.
9. The queue is by the Item's own number: an Item in the bin is not in it, comes back with its
   label, and leaves for good with it. It needs the cataloging permission.

Parity: `livre`; Koha keeps no such list. Evidence (N2):
`crates/elzevir-store/tests/call_batches/labels.rs`.

## 47. The screen of the labels to replace (CN-18 part 2)

"Labels to replace" is a tab of Labels and cards, and a screen of the Catalog. The page of a
batch says how many labels it left and opens them.

1. **What it shows**, 100 to a page: the barcode, the title, the home branch, the number on the
   label the book has, the one to print, and the batch. The Items come by branch and then in the
   order of the old number, which is where the books still stand.
2. **The four ways a label stands** (section 46, item 3) are links with how many there are. The
   ones left for later and the ones replaced say when and by whom, the latest replaced first.
3. A library with more than one branch in the queue chooses one. The batch may be chosen too.
4. **Printing.** "Print the labels…" opens the print form of [labels](labels.md), item 61, with
   the Items picked, and that form leads back here. "Add to label batch" gathers more than a
   page. Both leave out an Item without a number, whose row says to take the label off. Neither
   writes anything here, so a sheet that failed is printed again by the same button.
5. **Telling.** "The new label is on the book", "Leave for later" and "Put back among the ones to
   replace" are for the Items picked. The page then says how many, and how many were left as
   they were because the number was another one by then.
6. **After a batch and after its undoing**, the record, the public search, the print form, the
   label batches and the inventory of the shelves have the same number. All read the Item, and
   the search index is written again with the record. A label batch made before the change prints
   the number the Item has when it is printed.
7. It needs the cataloging permission, as the label batches do.

Parity: `livre`; Koha has no such screen. Evidence (N2, awaiting N4):
`crates/elzevir/tests/catalog_settings_page/labels.rs`, `e2e/items-as-a-list.mjs`.

## 48. Instructions (CN-19 part 3)

1. The [staff guide](../../call-numbers.md) tells the administrator how to make a profile and
   install a table, and the cataloger how to give, check, change and undo numbers and replace
   labels. It says what nobody tried yet.
2. The help of the screens ([contextual help](../interface/contextual-help.md)) has a procedure,
   in both languages, for the profiles, the author tables, the tools of the item grid, the check,
   the changes of many numbers, and the labels to replace. The assistant reads the same texts.
3. Each asks for the permission of its screen: the settings of the catalog for the first two, and
   cataloging for the others. It answers "not found" where the function is not in use.
4. The help is chosen by the page and by where the focus is, and reads no field. `Alt+I` works
   inside the item grid too, which used to keep the key to itself.

Parity: `livre`. Evidence (N2, awaiting N4): `crates/elzevir-app/src/contextual_help.rs`,
`crates/elzevir/tests/catalog_settings_page/help.rs`, `e2e/items-as-a-list.mjs`.
