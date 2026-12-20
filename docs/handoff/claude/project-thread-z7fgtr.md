# Handoff: W1-19, focus, an empty field and no shortcut without effect

## Goal

Card W1-19 of the evolution roadmap (doc 03): the focus always rests in a field that takes
the next reading; the field is empty after each answer, also after a refusal that asks for
confirmation; no announced shortcut is without effect; the staff home takes a reading without
a click. Minimal corrections of findings B1 to B4 and K2 of the v7.5 audit; the bar running
the operation in place is W2-01, not this item. One pull request, exit class "N2, awaiting N4".

## Done

- Specification: `docs/specs/catalog/barcode-scan.md` (items 12 to 19) and interaction spec
  §22 items 2, 6, 7 and 13.

## Next

1. Templates: `staff_checkin.html`, `staff_patron.html`, `staff_bar.html`, `staff_base.html`, `staff_home.html`.
2. Server: `circulation.rs` (`confirm:<barcode>`), `staff_bar.rs` (`foco`).
3. Script: `elzevir-staff.js` (focus after an in-place page change, readings held while an answer is on its way).
4. Tests and `e2e/operate-by-code.mjs`; CI step.
5. Checks, then delete this file.

## Decisions

- B1 minimal: the desk opened by the bar keeps the code in the field and puts the focus there,
  after the code. A second reading then joins the first and is refused in sight, instead of
  returning the first and losing the second in silence.
- The confirmation carries its code in the button (`op=confirm:<barcode>`), as renewing and
  returning from the record already do, so the field can be empty.

## Dead ends

None so far.

## How to check

`cargo nextest run -p elzevir-web`, and `npm run operate-by-code -- ../target/debug/elzevir chromium` in `e2e/`.
