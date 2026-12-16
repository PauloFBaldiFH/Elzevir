# Handoff: live catalog examples on the landing page

Branch: `claude/project-thread-4w1r66` (restarted from `main` after pull request #1011 merged).

## Goal

Paulo asked to replace the two static screenshots on the landing page (the
cataloging canvas in the hero and the catalog listing in the migration
section) with live examples built with HTML and a little JavaScript, using
records that have covers.

Done means:

- `index.html` and `pt-br/index.html` show a live cataloging canvas in the
  hero and a live catalog listing in the migration section, in the language of
  each page;
- the cords are drawn by a copy of the product's own script;
- the texts that named the old example record, the JSON-LD and the unused
  screenshot files are updated or removed;
- every check in "How to check" passes;
- the pull request stays a draft until Paulo releases it.

## Done

- `0988659`: the live examples. Cover thumbnails and their note under
  `assets/site/covers/`, `assets/site/cords.js` (a copy of the product's
  module), the canvas and listing styles in `assets/site/site.css` scoped to
  `.catalog-demo`, the hero canvas and the three-row listing in both pages,
  the updated texts of the `#bibframe` section and captions, the JSON-LD
  without `screenshot`, and the five screenshot files removed.
- `cargo xtask ci` and `cargo fmt --all --check` pass on that commit. A
  structural check of both pages passes too: balanced tags, every icon has its
  symbol, every `data-parent` names a block of the same canvas, the label
  count matches the parent count, and both pages have the same structure.

## Next

1. Paulo looks at the pages (a private preview exists) and releases the pull
   request. Nobody has seen the examples rendered yet: see "Dead ends".
2. Fix what he or the checks find.
3. Delete this file in the last commit.

## Decisions

- **The product's own class names and markup contract** (`.family-grid`,
  `.card`, `.item-pill`, `data-node`, `data-parent`, `data-cord-label`) are
  used inside a `.catalog-demo` wrapper, so the product's cord script runs
  unchanged. The site has no other rule for those class names.
- **The script is a copy, not a link to the crate's file.** GitHub Pages serves
  the whole repository, so the page could load
  `crates/elzevir-web/assets/elzevir-cords.js` directly, but then any change to
  the product's markup contract would silently break the landing page.
- **Colors use the site's tokens**, which already hold the product's dark
  theme values, so the print styles keep working.
- **Only catalog data** from the page Paulo saved is used (titles, names,
  subjects, imprints, ISBN, call numbers and cover thumbnails). Barcodes,
  branch and location codes, record ids, forms and session data are left out.
- **Interface labels follow each page's language**, and catalog values stay
  as cataloged, marked with `lang`.
- Hero record: "The elite" / "A elite" (a Hub, three authorities, one
  edition, four items). Listing: "Sun zi bing fa", "The darkest hour" and
  "A influenza espanhola e a cidade planejada" (the last one has no Hub).
- **The hero canvas is wider than the text column** (up to 88rem), because
  the product's canvas takes the whole window and the blocks need the room.
- **The markup of both pages comes from one generator** kept outside the
  repository, so the two languages cannot drift. Edit both pages together.
- **Cords start at 68rem**, not at the product's 60rem, because the page's
  column is narrower than the product's window.

## Dead ends

- There is no way to render local files in this environment (no browser may
  be installed or launched from a shell). The pages were checked by a
  structural validator and by reading the code, not by looking at them.

## How to check

```sh
cargo xtask ci
cargo fmt --all --check
python3 -I tools/pr-integration.py overlaps index.html pt-br/ assets/site/ llms.txt
```

Open `index.html` and `pt-br/index.html` in a browser at a wide and a narrow
width: the hero shows the canvas with cords at 68rem and wider, and stacked
blocks below that; each row of the listing opens its canvas.
