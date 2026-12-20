# Find comparisons by field

- Goal. Restrict the palette to comparisons on an explicit source field without editing the draft until applied.
- Done. Read the catalog and keyboard path. Based on #1318 at 02e0a7d60 for shared script versioning.
- Done. 738b20dcf specifies the interaction. Chromium failed the focus assertion on undo with the selected operator hidden.
- Done. ade0c414f covers the regression. Field chooser and keyboard recovery implemented with script v23.
- Next. Check the Portuguese UI, run the complete workspace checks and confirm #1318 integration.
- Decisions. Use the current dictionary and eligible operators. Keep the chooser outside revisions.
- Dead ends. None.
- How to check. Run e2e/report-studio.mjs with a disposable English institution and inspect Portuguese labels.
