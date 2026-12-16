# Guided public catalog search (IA7a)

From [staff help](../interface/contextual-help.md) in search or advanced
search, an operator can type a short request, inspect every proposed
condition, then choose to open a fresh [OPAC advanced search](advanced-search.md)
in another tab. The existing listing, sort, scope and unsaved edits stay
untouched. No text is copied from the page. Opening help alone sends no request
for interpretation. This local assistant has no Koha counterpart.

## Supported requests

For example, `Find works by "Silva" about "botany" between 1990 and 2005`.
An optional introduction precedes one to three fields in any order, with
optional conjunctions between fields. A publication period can come last.

| Meaning | English | Brazilian Portuguese |
| --- | --- | --- |
| Introduction | find, works, find works | buscar, obras, buscar obras |
| Title | titled | com título, com titulo |
| Contributor | by | de, por |
| Subject | about | sobre |
| Conjunction | and | e |
| Inclusive years | in YYYY, between YYYY and YYYY | em YYYY, entre YYYY e YYYY |

Use straight double quotes or paired curved double quotes to delimit each
value. The ordinary all-words mode applies within each field. Require every
field and both date bounds. Use the same year limits as the catalog.
Reject unknown clauses, repeated fields, control characters, empty values,
unmatched quotes, invalid or reversed periods and overlong input without
dropping any condition. Offer ordinary search separately. General conversation,
follow-ups and ranking ambiguous descriptions are outside this first slice.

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
