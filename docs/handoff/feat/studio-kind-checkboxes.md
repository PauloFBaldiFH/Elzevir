# Choose several Work link kinds by name

## Goal
Select several outgoing relationship kinds in the Work, Instance and Item editors without entering numeric codes. Keep the paired Work filter single-valued.

## Done
8ce701186 supplies the UI. 9b80f26e2 merged the updated staff header from #1174. Both browser suites passed twice. The basket group test counts the header radio too. Scope it to basket IDs and verify the workspace again.
d1fa9bf9c supplied the specification and regression via #1175. That draft merged before the implementation was pushed. This follow-up ships the native checkboxes. Portuguese Chromium checks passed, including mobile width and exports.
43fa94777 opened #1175. The old browser suite with the proposed keyboard flow failed on the list still showing a single select. The specification now describes the list behavior.
Checked #1162 and the catalog, named operand control, membership limits and English browser suite. Only unrelated locale keys overlap #1165 and #1172.

## Next
Specify the keyboard interaction, add a failing browser check, implement, verify both languages and run the repository gates.

## Decisions
Build native controls from the existing typed options. Keep the manual list and the same serialized definition, SQL and export contracts.

## Dead ends
None.

## How to check
Run e2e/report-studio.mjs on a fresh English Studio account. Check focus, undo and redo, precision, limits, translation, counts and export with disposable data. Run the workspace gates in CLAUDE.md.
