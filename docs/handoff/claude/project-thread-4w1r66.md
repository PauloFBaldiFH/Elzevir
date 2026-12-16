# Handoff: landing page review (`claude/project-thread-4w1r66`)

## Goal

Rework the public landing page served at `https://elzevir.app/` (GitHub Pages from the
repository root). Paulo approved this set on 2026-12-16:

- One dark theme in the product's own navy and teal. No theme switch, no cream sections.
- Open with the real relations canvas screen in place of the engraved book, use the mascot
  as the brand mark, and replace the outdated social image.
- An English page at `/` and a Brazilian Portuguese page at `/pt-br/`, linked with `hreflang`.
- Images served as files, not embedded in the HTML.
- Title, description and structured data always say "library system".
- An `llms.txt`, a FAQ, a comparison with Koha, and fuller JSON-LD.
- A features section by area that marks what is available, in development, and planned.

Left out on purpose: hosting offer, pricing and contact. Those are Paulo's decisions.

Done means: both pages, the assets, `llms.txt`, `robots.txt` and `sitemap.xml` are on this
branch, the checks below pass, and the pull request is open as a **draft** for Paulo to review.
Paulo marks it ready. Do not mark it ready or merge it.

## Done

- Handoff file created (`e3f14c4`).
- Product screens, the mascot and both social images are files under `assets/` (next commit).
  The engraved book and the two light-theme screens of the old page are not carried over.

## Next

1. Write `assets/site/site.css` and the English `index.html`.
2. Write `pt-br/index.html` with the same structure.
3. Add `llms.txt`, update `sitemap.xml` and `robots.txt`.
4. Validate (see "How to check"), update the pull request description, delete this file.

## Decisions

- **No build step and no JavaScript.** The page stays plain HTML and one CSS file so GitHub
  Pages serves it as is.
- **System fonts only.** Headings use a Palatino stack (an old-style serif, the genre the
  Elzevir name stands for) and body text uses the product's own `system-ui` stack. No font
  files and no third-party requests.
- **Colors come from the product** (`crates/elzevir-web/assets/elzevir.css`, dark theme):
  background `#0b1120`, text `#e6e9ef`, primary `#5eead4`, plus the entity colors of the
  cataloging canvas.
- **Relative asset paths** (`assets/site/...` and `../assets/site/...`) so the pages also open
  from a local checkout.
- **Feature status follows the repository**: "available" is what `CLAUDE.md` lists under
  "What is available in each area"; "in development" is work with code or an approved phase in
  doc 03 (serials, acquisitions, reports, AI assistant, digital repository); "planned" is the
  scope Paulo set for the second roadmap, which is not in the repository yet.
- **The pt-BR page reuses the English product screens.** Capturing the interface in Portuguese
  needs a running instance and a browser, which this session does not have.
- **One pull request**, although it passes the ~500 line guideline: the two pages are the same
  page in two languages and link to each other, so they are not independently mergeable.

## Dead ends

- ImageMagick here has no SVG delegate, so the mascot in the social images was rasterized
  from its path data with Pillow (the file only uses straight `M`/`L`/`Z` segments).

## How to check

```sh
python3 -I - <<'EOF'
import json, re, pathlib
for page in ("index.html", "pt-br/index.html"):
    text = pathlib.Path(page).read_text(encoding="utf-8")
    for block in re.findall(r'<script type="application/ld\+json">(.*?)</script>', text, re.S):
        json.loads(block)
    print(page, "JSON-LD parses")
EOF
cargo xtask ci
```

Open `index.html` and `pt-br/index.html` in a browser at 380 px and 1280 px wide and check
that every image loads and every in-page link lands on its section.
