# Guided public catalog search (IA7a)

> Status (Paulo, 2026-12-21, [ADR 0028](../../adr/0028-one-assistant-with-typed-tools.md)):
> this grammar is closed to new phrase families. It stays as the local
> path of the [assistant](../interface/assistant.md) when no provider is
> configured.

From [staff help](../interface/contextual-help.md) in search or advanced
search, an operator can type a short request, inspect every proposed
condition, then choose to open a fresh [OPAC advanced search](advanced-search.md)
in another tab. The existing listing, sort, scope and unsaved edits stay
untouched. No text is copied from the page. Opening help alone sends no request
for interpretation. This local assistant has no Koha counterpart.

## Supported requests

For example, `Find works by "Silva" about "botany" between 1990 and 2005`.
An optional introduction precedes one to eight rows in any order, with
optional conjunctions or explicit exclusions between fields. A publication period can come last.

| Meaning | English | Brazilian Portuguese |
| --- | --- | --- |
| Introduction | find, works, find works | buscar, obras, buscar obras |
| Title | titled | com título, com titulo |
| Contributor | by | de, por |
| Subject | about | sobre |
| Person or family | `person`, `person or family` | `pessoa`, `pessoa ou família`, `pessoa ou familia` |
| Organization | `organization` | `instituição`, `instituicao`, `organização`, `organizacao` |
| Event | `event`, `meeting` | `evento` |
| Publisher | `publisher`, `published by` | `editora`, `da editora`, `publicadas por`, `publicadas pela` |
| Place of publication | `published in`, `place of publication` | `publicadas em`, `local de publicação`, `local de publicacao` |
| Series | `series`, `in the series` | `série`, `serie`, `na série`, `na serie` |
| Host title | `host title`, `host item`, `in the host` | `obra principal`, `na obra principal`, `título da obra principal`, `titulo da obra principal` |
| Summary and notes | `in notes`, `in summary or notes` | `nas notas`, `no resumo ou nas notas` |
| ISBN lookup | `isbn`, `with isbn` | `isbn`, `com isbn` |
| ISSN lookup | `issn`, `with issn` | `issn`, `com issn` |
| Classification | `classification`, `with classification` | `classificação`, `classificacao`, `com classificação`, `com classificacao` |
| Conjunction | and | e |
| Inclusive years | in YYYY, between YYYY and YYYY | em YYYY, entre YYYY e YYYY |

Use straight double quotes or paired curved double quotes to delimit each
value. Use all words unless the operator explicitly asks for a supported mode. Preserve every
condition and every stated date bound. Use the same year limits as the catalog.
Reject unknown clauses, repeated field names, control characters, empty values,
unmatched quotes, invalid or reversed periods and overlong input without
dropping any condition. Offer ordinary search separately. General conversation
and follow-ups belong to the [assistant](../interface/assistant.md).
Ranking ambiguous descriptions is outside this first slice.

## Alternative values in the first field (IA7l)

Try `about "Rivers" or "Lakes" by "Mira" since 2000` or
`sobre “Rios” ou “Lagos” de “Mira” desde 2000`. Both subjects require
the same contributor and publication period. The operator can also
exclude a later field from all alternatives.

Immediately after the first value, accept one or more additional quoted
values joined by a bare `or` or `ou`. Each inherits the first field
and its mode, including approximate, exact, phrase or starts with. Each consumes one
of the eight public rows. In the preview and the OPAC, show every
alternative in order with its own localized OR label. Use the ordinary
[advanced search](advanced-search.md) order of operations. Apply all
later conditions to the entire group. Inside quotes these words are
literal, and `person or family` still names one field.

Reject an identical trimmed value in the group, a repeated field name,
a change of field or mode after OR, an empty or missing operand and
any alternative after another condition. For example, in
`by "Mira" about "Rivers" or "Lakes"` the public form would allow
"Lakes" without "Mira". Refuse the whole request with 422 and no link.
Put the alternatives first instead. The remembered-words mode is unchanged.

## Whole Item call numbers (IA7u)

Use `call number "004.2 M57"` or `com número de chamada "004.2 M57"`
for a complete shelf mark. Accept the same markers with or without
`with` or `com` and with unaccented `numero`. Preserve internal spaces,
case and punctuation in the preview. The public catalog compares the
whole value case-insensitively against any Item call number and returns
visible Instances. A match says nothing about availability.

Keep alternatives, exclusions and publication bounds. Reject the entire
request if a call number contains `*` or `?`, including in an alternative.
Only a Work classification accepts a final star. Never infer a barcode,
inventory number or classification from a shelf mark.

## Classification numbers and prefixes (IA7t)

Try `classification "869.3" by "Mira"` for the whole number or
`com classificação "869.3*" de "Mira"` for that number and its
extensions. Use the existing public advanced classification row.
Preserve leading zeros, letters, spaces and punctuation in the value.
A single final star selects a prefix, independently for each alternative.
Never add a star automatically. The preview keeps it visible.

Require at least one letter or digit. Refuse a repeated or embedded
star, a question mark or a malformed alternative even in an exclusion.
Keep the normal row limit and reject repeated classification fields.
A quoted title remains literal. This field searches the main Work
classification, without guessing a scheme or searching Item call
numbers, barcodes or inventory numbers.

## Looking up a supplied ISSN (IA7s)

Try `with ISSN "0378-5955" since 1990` or
`com ISSN "2434-561x" ou "0378 5955" desde 1990`. Check each
number with the catalog ISSN review rule, including its 64-byte limit.
Allow ASCII digits, spaces, hyphens and a final X or x. Reject
empty values, the all-zero placeholder, incorrect check digits and
non-ASCII separators. Never substitute a suggested correction.

Keep the supplied spelling in the public identifier row. Its matches
do not establish the identifier type, assignment or subscription status.
Bare alternatives inherit the original ISBN or ISSN marker. Reject
mixed types, repeated identifier fields and invalid exclusions in full.
Keep quoted titles literal and manual searches unchanged.

## Looking up a supplied ISBN (IA7r)

Try `with ISBN "0-8044-2957-X" by "Mira"` or
`com ISBN "978 0 8044 2957 3" desde 1990`. Require a complete
ISBN-10 or ISBN-13 with a valid check digit. Allow ASCII digits,
spaces, hyphens and the final X or x of an ISBN-10. Validate every
alternative and exclusion. Refuse the entire request if one fails.
A number in a title stays literal.

Keep the spelling in the preview and open the existing public identifier
field. That field matches complete normalized identifiers regardless of
type. A match does not certify an ISBN assignment. The number is kept as
it was supplied, and the field finds a record that has it in either
form, ten digits or thirteen ([search](search.md), item 5), so an
exclusion leaves out both. Asking for the two forms, as in
`isbn "080442957X" or "9780804429573"`, finds the same.
Never interpret a barcode, staff number or arbitrary identifier as an
ISBN without an explicit marker. Ordinary manual search is unchanged.

## Remembered details in notes (IA7q)

Try `in notes "lighthouse" by "Mira"` or `nas notas "farol" de "Mira"`.
Use the public Notes row, which searches both summary and bibliographic
notes. A title or subject alone cannot satisfy it. The longer field
name contains a literal conjunction and still occupies one row.
Only an alternative after a quoted value adds another row.

Support the ordinary all-words mode, exclusions, alternatives in the
first field and an optional publication period. Refuse a summary-only
request, exact or approximate notes and a repeated field under another
name. Show the entered words and field label in the preview. Never
retrieve or display note contents there.

## Finding parts by host title (IA7j)

For a chapter or article, try `titled "Torre" in the host "Boletim"`
or `com título “Torre” na obra principal “Boletim”`. Show the existing
public **Host item** row (`in=host-item`) and keep the part's own title
separate. Search all words of the quoted host title. Dates and other
rows still constrain the part. A later host row can be excluded.

Use [the catalog's host title search](parts-and-host.md), which covers
linked and described hosts. A title match cannot prove a link to one
specific record or restrict the type of material. The preview only
proposes filters. The operator opens the public search explicitly.

Reject a repeated host field, bare `host`, host record numbers as a
field, unsupported match modes and unquoted requests. A quoted value
such as `"1984"` under an explicit host title remains a title. Never
produce the staff-only `host` field or infer a host from publication
place, a series or an unqualified `in`.

## Explicit exclusions (IA7h)

Start with a required field. Prefix a later field with `except` or
`and not` in English, or `exceto`, `e não` or `e nao` in Portuguese.
For example, `about "Rivers" except by "Mira" published in "Porto" since 2000`
requires the subject, publication place and year while excluding matches
on the contributor. An exclusion affects only the next field. Multiple
exclusions each need their own marker. Words inside quotes stay literal.

Use the [advanced search](advanced-search.md) operator `not` on that row.
Keep the field's match mode and the normal inclusive publication bounds.
Show each exclusion in the localized preview before opening the public
catalog. A required row without an explicit conjunction still uses `and`.
Keep the eight-row limit and the rule against repeating a field name, even
with opposite operators. Reject a leading exclusion, a missing or doubled
marker operand, alternatives on exclusions, negated dates and incomplete clauses with
422. Offer no partial link. Remembered words retain their own grammar.

## Title matching (IA7f)

For example, `Find works by "Mira" whose title starts with "North Wind" since 2000`.
Use the existing public [advanced search modes](advanced-search.md), including
their indexed title values and normalization. Quotes alone only delimit a value.

| Meaning | English | Brazilian Portuguese | Mode |
| --- | --- | --- | --- |
| All words, in any order | `titled` | `com título` | `all` |
| A whole indexed title value | `titled exactly`, `with exact title` | `com título exato` | `exact` |
| Beginning of the Instance or Work title | `whose title starts with` | `com título que começa com`, `com título começando com` | `start` |
| Adjacent words in order | `whose title contains the phrase` | `com título que contém a frase`, `com título contendo a frase` | `phrase` |

Accept the Portuguese markers without accents as well. Show any explicit
mode alongside the localized title label, preserving the literal value.
Use the matching row's mode in the OPAC link, even after another condition.
Only the title row changes. Exact matching uses the catalog's comparison
without case, accents or punctuation. Its title values include series.
Refuse repeated titles across modes, incomplete markers, unsupported modes
and title modifiers on other fields. Never substitute an all-words search.

## Uncertain spelling (IA7m)

For example, `approximate title "Jardin" exact author "Vale, Ana"` can
find *Jardim de inverno* while keeping the contributor comparison exact.
Use the existing [advanced search](advanced-search.md) approximate mode
only for explicitly marked rows.

| Field | English | Brazilian Portuguese |
| --- | --- | --- |
| Title | `approximate title`, `with approximate title` | `título aproximado`, `com título aproximado` |
| Contributor | `approximate author`, `approximate contributor` | `autor aproximado`, `colaborador aproximado` |
| Subject | `approximate subject` | `assunto aproximado` |

Accept `titulo` without the accent too. Preserve the original spelling
in the preview and public form. Show the localized mode on each affected
row, including a first-field alternative or an explicit exclusion.
Other rows, year bounds and public visibility keep their ordinary rules.

The catalog compares indexed words. It allows no typing error up to
three characters, one from four to seven and two from eight. The
operator sees possible matches. A match cannot establish an identity
or correct a record. No automatic retry, rewriting or model call.

Reject a request if any approximate row contains an alphanumeric run
of 40 or more UTF-8 bytes. The public analyzer skips such tokens, which
could lose part of a condition. Check alternatives too. Refuse mixed
modes on one field, unsupported fields and incomplete markers with 422
and no partial link. Literal words inside quotes never select a mode.
Remembered words still require whole-word evidence.

## Exact names, subjects and publication values (IA7k)

For example, `exact author "Vale, Ana" exact subject "History" since 2000`.
Use the ordinary public **Exact field** mode for each explicitly named
field. The value matches one whole indexed heading, ignoring case,
accents and punctuation under the catalog's comparison. Word order
matters. Two separate names cannot supply halves of one exact match.

| Field | English | Brazilian Portuguese |
| --- | --- | --- |
| Contributor | `exact author`, `exact contributor` | `autor exato`, `colaborador exato` |
| Person or family | `exact person` | `pessoa exata` |
| Organization | `exact organization` | `organização exata`, `instituição exata` |
| Meeting | `exact event`, `exact meeting` | `evento exato` |
| Subject | `exact subject` | `assunto exato` |
| Series | `exact series` | `série exata` |
| Publisher | `exact publisher` | `editora exata` |
| Place | `exact place of publication` | `local de publicação exato` |

Accept these Portuguese markers without accents too. Retain each
field's existing coverage. For instance, a person can be a contributor
or a subject. Exact author searches indexed contributors, including
secondary contributors. It does not identify a particular authority.
Use indexed headings for exact comparison. Variant-only word hits
do not suffice.

Keep each row's operator, displayed value and mode, including a later
exclusion. Reject repeated fields across modes, incomplete markers,
unsupported fields such as an exact host title and a numeric-only place.
Never infer exact matching from quotation marks. An ordinary request
such as `about "History"` still searches for words.

## Names in the public catalog (IA7e)

For example, `person "Vale" organization "North Institute" event "River Forum" since 2000`.
Use the public [name rows](advanced-search.md#names-and-series-step-b1).
They match contributors and subjects by type. The person row includes
families. The complete label `person or family` names that single field.
Keep `by` for contributors only. An organization need not be the publisher.
An event is a named meeting in the catalog. Never look up readers, staff,
branches or calendar entries.

Keep the order and operator of every row. Reject duplicate aliases, alternatives
between clauses, requests for families alone and a ninth row.
The public search can retain eight rows, plus a separate publication period.
Never silently omit a condition from the preview or link.

## Publisher, place and series (IA7d)

For example, `by "Mira" published by "North Press" published in "Porto" in the series "Tides" since 2000`.
Use the existing public advanced rows in the order stated. Distinguish
the contributor from the publisher and the place of publication from a
library branch. Series searches use the catalog's series statements and
linked Works. They do not select an Item collection or repository collection.

A quoted place needs at least one letter. After a field, an unquoted
year in `published in 2001` or `publicadas em 2001` is a publication year.
Reject `published in "2001"` as ambiguous. Keep each filter and refuse
duplicate aliases, unsupported scope changes and incomplete clauses.
Never infer a publication filter from words inside a title.

## Publication decades (IA7o)

Try `about "Rivers" in the 1990s` or `sobre "Rios" nos anos 1990`.
The preview shows the inclusive publication years 1990 through 1999.
Opening the public form sets both `year_from` and `year_to`. Keep every
row and apply the period to the entire query, including alternatives
and exclusions. Undated records do not satisfy the range.

Accept a final `in the 1990s` or `published in the 1990s` in English.
In Portuguese accept `nos anos 1990`, `na década de 1990` and the same
forms after `publicadas`. Accept `decada` without an accent too.
Require four ASCII digits ending in zero and both endpoints within
1000 through 2999. The English suffix `s` is required. Never guess
the century, round a year or combine periods. Refuse an invalid request
in full with no link.

A decade needs at least one field. Quoted text stays literal.
`in 1990` and `em 1990` still select only that year.
Remembered words keep their separate grammar.

## Excluding both publication endpoints (IA7v)

After the last quoted field, treat `after 1990 and before 2000` or
`após 1990 e antes de 2000` as one publication period. Also accept
`apos` and `depois de`. Both stated years are excluded. Show and open
1991 through 1999 using the existing inclusive OPAC bounds. Keep every
alternative and exclusion. A single remaining year is valid.

Validate both supplied years against the catalog limits before adjusting
either. Refuse adjacent, equal or reversed endpoints, incomplete clauses,
mixed operators and extra conditions. Never guess a missing bound or
interpret words inside a quoted value as a period.

## One-sided publication years (IA7c)

After the last field, accept one explicit publication period. Use the
same inclusive bounds as the manual OPAC search. A missing endpoint
stays open. A year on its own is never a complete request.

| Meaning | English | Brazilian Portuguese | Example preview |
| --- | --- | --- | --- |
| Earliest year included | `since`, `from` | `desde`, `a partir de` | `since 1998` → `year_from=1998` |
| Latest year included | `through`, `up to` | `até`, `ate` | `até 1998` → `year_to=1998` |
| Later years only | `after` | `depois de`, `após`, `apos` | `after 1998` → `year_from=1999` |
| Earlier years only | `before` | `antes de` | `antes de 1998` → `year_to=1997` |

Validate the stated year before adjusting a strict bound. Both the input
and the resulting bound must lie in the catalog range (1000–2999).
Reject empty ranges, repeated or incomplete periods and unrecognized
tails in full. Show the effective inclusive bound before the operator
opens the OPAC. A year expression inside a quoted value remains literal.
The remembered-words mode still accepts no dates.

## Boundaries

POST `/equipe/ia/pesquisa` takes plain UTF-8 text (at most 512 characters
and 2048 bytes, with the ordinary per-field limit). Require the same session,
token and live staff grant as search help. Return an uncached list of labels
and literal values plus one server-built public search URL, or 422 without
echoing an unsupported request. Editing, closing or losing access invalidates
the preview. Only the explicit link opens a search. Its field values become
normal OPAC query parameters and can appear in history.

No external provider, persistence, query execution, record links, repository
filters or patron data lookup in the interpreter. The OPAC applies current
public visibility at execution. Render values as plain text.

## Finding candidates from remembered words (IA7b)

An explicit second mode in the same help dialog searches the public catalog
locally. Never fall back to it from a rejected filter request. Submit plain
text to POST `/equipe/ia/pistas` under the same authorization and no-store
rules. Check access again after the search. No provider, history or writes.

Accept one to six alphabetic words (up to 32 letters each, 256 characters
and 1024 bytes total), optionally after `a story about` or `uma história sobre`.
Ignore case and accents. Accept `and` or `e` between words. Reject unsupported
syntax, negation, alternatives and filter markers with 422. This mode matches
literal words, with no inference of dates, phrases or synonyms.

Search once through the public search port. Review at most the first twelve
hits in relevance order. Reread each Instance and check its identity, Work
and OPAC visibility. Require whole-word evidence for every clue in its current
title, first 16 contributors, first 16 subjects or summary. Skip individual
fields over 16 KiB. Limit displayed titles to 256 characters and names to 128. Never use indexed snippets, notes,
items or repository files as evidence. Return at most three distinct Works
with one public record link each and label the field supporting each clue.
The ordinary OPAC checks access again when opening a record.

Present possibilities, ask for another distinguishing word for multiple Works
and explicitly scope an empty result to the reviewed matches. An unavailable
index or catalog returns 503, never partial or empty success. Editing, switching
mode or closing the dialog discards the results and any outstanding response.

## Lists of remembered words (IA7n)

In remembered-words mode, a comma between words requires both clues.
For example, `serra,vidro` and `serra, vidro` mean `serra vidro`.
Allow a conjunction immediately after a comma, as in
`a story about rain, wind, and sea`. A comma never means OR or a
phrase. Keep every word in order, including duplicates. The original
character budget includes commas. Each clue counts toward the same
six-word limit, even when separated without spaces.

Reject leading, trailing or doubled commas, commas inside or immediately
after the introduction, and commas after a conjunction. Use the ordinary
punctuation refusal for a misplaced comma. Check each word from left to
right, including negations and alternatives beside a comma. Do not split
other punctuation or change the filter grammar.

The same catalog search, evidence and public links apply. Adding a
suggested word preserves the operator's commas and waits for submission.

## Refining ambiguous remembered words (IA7g)

When two or three verified Works match, offer at most one word per
displayed title. For example, with `serra`, the titles `Serra de vidro`
and `Serra azul` can offer `vidro` and `azul`. Compare whole words without
case or accents. Exclude the original clues and words in any other
displayed title. Use only words with 4 to 32 letters, preserving spelling.
Choose the longest eligible word, breaking ties in reading order. The
difference is local to these titles. A new search may find other Works.

If any displayed title reaches the 256-character clipping boundary, omit
all suggestions. Never take words from the index, summaries or hidden
records. Use title words unless two titles coincide as described below.
Require the original text plus a space and the new word
to parse as exactly the original clues followed by one more within all
existing limits. No suggestions at six clues, on empty or single results,
or when no displayed source qualifies.

The private staff response may include a `refinement` with a literal
`word` and localized `label` on each candidate. An absent or null value
leaves the normal result usable. A keyboard-accessible button appends
the word to the existing request, clears the previous choices and
returns focus to the input. Never submit, follow a link or store a query
on selection. Staff can edit or cancel. Explicit submission performs
a fresh authorized search without relying on prior record references.
Editing, switching modes and session loss remove suggestions with the
rest of the results.

## Checking suggested words against displayed labels (IA13h)

Keep the verified candidate, evidence and public record link even when
there is no suitable word to add. A catalog label is untrusted text.
For example, `Serra contato@example.invalid` must never offer
`contato`, `example` or `invalid` as a new clue.

Only use a title as a suggestion source if it contains plain text and
ordinary title punctuation. Skip the whole source for address or markup
delimiters, internal dots within a token, controls or unsupported symbols.
This conservative rule can omit some ordinary titles too. Other candidates
can still offer words. Apply the existing credit rules for tied titles.

Compare potential title words with all other displayed first credits
as well as titles, ignoring case and accents. A title word that matches
another candidate's credited name cannot distinguish those labels. Try
the next eligible word in the usual order. Do not inspect extra fields,
remove results or send another request.

## Distinguishing Works with the same title (IA7i)

If two distinct verified Works have the same displayed title after case
and accent folding, a title word cannot distinguish them. For those
Works only, consider the first credited name already displayed beside
each title. For example, two Works titled *Vento de inverno* credited to
Holanda and Campos can offer those names as additional literal clues.

Apply the same input grammar, limits, longest-word choice and tie order
as for titles. Never suggest an original clue or a word present in any
displayed title or another displayed credit. Compare across the full
set of up to three candidates. Do not use a second credit, infer a
surname or consult an authority record. Skip the fallback if any name
reaches its 128-character display boundary. A missing name supplies
no word. Do not extract fragments from addresses or markup.

This is a distinction among the displayed labels only. The button still
edits the request. A new submission requires a fresh authorized public
search and can find other matches. There is no implicit author filter,
automatic submission or retention of the prior matches.

## Recovery in the staff dialog (IA13b)

Apply the [session change rules](../interface/contextual-help.md#session-changes-in-an-open-dialog-ia13b)
to both filter previews and remembered words. A syntax error (422) or
temporary outage (503) clears results but keeps the operator's request
available for correction or manual retry. A filter preview can only link
to a root-relative `/search` query. Reject an unexpected destination
before displaying any proposed conditions. Never run a search on receipt.

Both modes follow the [waiting and cancellation rules](../interface/contextual-help.md#waiting-for-a-guided-search-ia13f).
A pending filter preview cannot open a search. Stopping a remembered-word
request leaves no candidate or refinement controls from previous results.

## Correcting remembered words (IA13g)

In staff help, explain the first failed rule of the remembered-words
grammar and give a next step. For example, an alternative needs separate
searches. A seventh word needs a shorter set of clues. A trailing
conjunction needs a word after it. Do not drop terms, reinterpret the
request as filters or start another search.

Check the total character limit and control characters first. Then check
words from left to right for misplaced conjunctions, nonletters, length,
count and reserved terms. Distinguish alternatives from unsupported
operators or filters. An empty set of words needs at least one clue.
Keep the existing case and accent folding, optional introductions and
limits. A valid request has the same meaning and evidence as before.

For this mode only, an authorized 422 response contains a JSON object
with one localized, fixed `message`. Never include any part of the request,
a link, a proposed query or diagnostics. Use the existing no-store policy
and check access before returning feedback. Reject bodies over 1024 bytes
at the existing transport limit. The dialog refuses more than 256 Unicode
characters locally without sending or truncating the request.

Announce the message as text in the existing status region. Keep the
request editable and return focus from the submit button to the input.
Editing, changing modes and closing remove the feedback. A delayed
message cannot replace newer results. Access loss still clears the form.

## Compact publication intervals (IA7p)

After the final quoted field, accept a single token such as `1992–1997`
or `1992-1997`, optionally preceded by `published` or `publicadas`.
Both endpoints are inclusive, just as in `between 1992 and 1997`.
Keep all other conditions. Inside quotes the same text is literal.

Require two four-digit catalog years in ascending order or equal.
Reject missing, shortened, reversed or repeated bounds, additional
conditions after the interval and separators other than a hyphen or
en dash. A range alone cannot start a search.
