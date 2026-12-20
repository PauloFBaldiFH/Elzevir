# Report Studio fixed flag conditions

- Goal. Combine a yes or no condition with an independent run parameter and convert the Withdrawn items template to editable blocks.
- Done. Reviewed main 42dcadda0, #1288, the report specification, ADR 0009, the expansion plan, the catalog, the block compiler and the editor. #1286 touches unrelated search translations. #1290 concerns patron lookup.
- Next. Reproduce the refusal, add failing tests, extend the typed catalog and editor, and run the project checks.
- Decisions. Only published binary fields accept fixed equality to 0 or 1. Keep the run parameter, saved definitions, scoped operational sources and privileges unchanged.
- Dead ends. None.
- How to check. Run the conversion and store report tests and the English Chromium Studio journey with a disposable institution.
