# Report Studio fixed flag conditions

- Goal. Combine a yes or no condition with an independent run parameter and convert the Withdrawn items template to editable blocks.
- Done. Reviewed main 42dcadda0, #1288, the report specification, ADR 0009, the expansion plan, the catalog, the block compiler and the editor. #1286 touches unrelated search translations. #1290 concerns patron lookup. Specified flag conditions in ede609d92. In Chromium, the Withdrawn items template requests a parameter at column 100. Two app tests fail on unknown predicate variants and the store test fails with Parameter. Added keyboard and SQL round trips. Reviewed #1291 (counts) and #1296 (grouping), which change projected columns while leaving filter semantics intact. Tests in 4573e8aa0 still failed after merging #1291 in 182abccc0. Implemented typed flags, the converter and keyboard editor. Checked counts with a fixed condition. All 22 app and 56 store report tests pass. Implementation in eb48dee75, followed by #1306 in 77e737990. Fixed the template comparisons after the first build. Cargo deny passed.
- Next. Check the browser journeys, verify the full results and run workspace checks.
- Decisions. Only published binary fields accept fixed equality to 0 or 1. Keep the run parameter, saved definitions, scoped operational sources and privileges unchanged.
- Dead ends. Askama iterates borrowed tuples. Compare the dereferenced input and field kind.
- How to check. Run the conversion and store report tests and the English Chromium Studio journey with a disposable institution.
