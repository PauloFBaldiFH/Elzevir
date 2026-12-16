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

Nothing is committed yet besides this file.

## Next

1. Add the cover thumbnails under `assets/site/covers/`.
2. Add `assets/site/cords.js`, a copy of
   `crates/elzevir-web/assets/elzevir-cords.js`.
3. Port the canvas and listing styles into `assets/site/site.css`, scoped to
   `.catalog-demo`.
4. Replace the hero figure and the listing figure in both pages.
5. Update the texts, the JSON-LD and the print styles, and remove the unused
   screenshots.
6. Run the checks, then delete this file in the last commit.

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
