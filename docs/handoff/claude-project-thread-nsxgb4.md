# Handoff: W4-14, part 1, exporting baskets as spreadsheets

- **Goal:** `docs/specs/acquisitions/order-sheets.md`, items 1 to 9: a basket or a closed group exported with column models. Done when the checks pass and the pull request is open and ready.
- **Next:** app module, migration, store, web, tests.
- **Decisions:** models are a `LineCommand`, like the reasons for cancelling. No Koha profile migration.
- **How to check:** `cargo test -p elzevir-app order_sheets`, `-p elzevir-store --test order_sheets`, `-p elzevir --test order_sheets_page`.
