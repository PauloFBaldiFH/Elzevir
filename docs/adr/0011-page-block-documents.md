# ADR 0011: Pages built from typed block documents

- **Status:** accepted by Paulo on 2026-12-06, with the seven decisions of the
  page builder study. No code exists yet.
- **Specification:** [page builder](../specs/interface/page-builder.md), task
  9.13 of [doc 03](../architecture/03-reconstruction-strategy.md).

## Context

Task 9.1 gave libraries news, pages and site area entries written in Markdown
([news and pages](../specs/interface/news-and-pages.md),
[appearance](../specs/interface/appearance.md)). They are stored in one
`contents` table, one Markdown `body` per row, and drawn by the server with rules
that let no markup, style or script through. The page security policy is
`default-src 'self'`, which also refuses inline `style` attributes.

Libraries now need structured pages: a banner with buttons, rows of service
links, information cards, columns with an image, and a strip of covers. Koha
answers this with a WYSIWYG or raw HTML editor (TinyMCE, CodeMirror), which
Elzevir refuses for security and for the weight it adds. The structure must be
editable by mouse, touch and keyboard, previewed faithfully, and saved without
losing the 9.1 contents.

Three ways to store the structure were weighed:

1. **Markdown with directives** (`:::hero` fences and attributes). One column,
   but a fragile syntax for librarians, a parser of Elzevir's own for every
   property, and properties that a form cannot edit without parsing text back.
2. **One row per block** in a new table, ordered by a position. Partial updates
   are possible, but a move writes many rows, a page's version no longer covers
   its blocks, and history or duplication must copy a set of rows.
3. **One typed document per content**: the whole ordered list of blocks as
   versioned JSON in `body`, read into Rust types.

## Decision

1. `contents` gains `format`, `markdown` or `blocks`. Markdown stays the format
   of every 9.1 content and of every news item. With `blocks`, `body` holds
   `{"v": 1, "blocks": [...]}`; the database checks `json_valid(body)` for that
   format.
2. The document is always read into an `enum` with data per block type, with
   unknown fields and unknown types refused (`serde`, `deny_unknown_fields`), and
   checked against the limits of the specification before it is stored. Choices
   that change the look (tone, focus, ratio, style, icon) are enumerated values,
   never free text. Addresses are a typed destination, validated when saved and
   again when drawn.
3. A save replaces the whole document with the `row_version` it read, in one
   command through the writer thread, so reordering is one write and the version
   covers the whole page.
4. Blocks are drawn only by the server, from one template per block type shared
   by the OPAC, the staff pages and the preview. Variations become classes of
   `elzevir.css`; no block writes a `style` attribute or a `script` element, and
   the page security policy is unchanged. A hero's background is an image element
   behind the text, not an inline `background-image`.
5. Images in a document stay written as `/media/{id}` strings, so the hourly
   cleanup of unused images keeps working unchanged.
6. The document carries its version number. A new version comes with a
   migration that rewrites every stored document, so the code reads one shape.
7. Pages are searched in a Tantivy index of their own beside the catalog index,
   so that a page never changes the catalog's counts, facets or sort, and the
   catalog's schema check does not rebuild the catalog when pages change.

## Consequences

- Every 9.1 content is drawn as before. "Convert to blocks" wraps a Markdown
  text into one Text block without loss; there is no conversion back.
- Adding a block type is a new `enum` variant, its limits, its template, its
  styles and its Fluent labels, in one PR. Removing or reshaping one needs a
  document version and a migration.
- The editor works without scripts, through form operations applied by the
  server; with scripts, moves and the preview happen in the page, and both send
  the same document.
- The JSON is never sent to a reader. A hand-made request cannot store more than
  the form can, since the server validates the same types and limits.
- SQLite cannot query inside a block cheaply, which is not needed: contents are
  few (at most 5,000), read whole, and drawn whole.
