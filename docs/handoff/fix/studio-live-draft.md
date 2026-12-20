# Preserve the live Studio draft

- Goal. Protect edits when following a continuation and identify old results.
- Done. Inspected the separate cursor form, catalog, #1338 and the inventory contracts.
- Done. 4f892ad27 specified the behavior. A Chromium run on 1,206 Items returned an empty title after Next page.
- Next. Protect continuation and check all result scopes.
- Decisions. Keep the cursor with the server result. No extra requests or persistence.
- Dead ends. None.
- How to check. Run the Studio browser journey and browse an inventory of over 1,000 Items.
