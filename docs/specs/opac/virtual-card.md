# The patron's card on a telephone

Evolution roadmap item `W4-18`, group "Portal and patron account". Koha: `opac-virtual-card.pl`, `OPACVirtualCard`, `OPACVirtualCardBarcode`.

## 1. Rules

1. **The choice.** `opac.account.virtual_card` (Koha: `OPACVirtualCard`, no; [policy choices](../operations/policy-choices.md), item 98): while it is on, the account links to "My library card" (`GET /conta/cartao`). While it is off the address answers as one the OPAC does not have.
2. **What it shows** to the patron signed in, and to nobody else: the code of the card number, the number in digits, the name, the branch, and the last day of the enrolment. The answer is never stored. Without a session it leads to the sign-in and back.
3. **An enrolment that ended** is said on the card. The code still shows: the desk decides, by its own rules, what such a card may do.
4. **The kind of code.** `opac.account.virtual_card_code` (Koha: `OPACVirtualCardBarcode`, Code 39) has the twelve kinds of Koha: Code 39, Code 128, EAN-13, UPC-A, UPC-E, EAN-8, ITF-14, QR code, Matrix 2 of 5, Industrial 2 of 5, IATA 2 of 5, and COOP 2 of 5. The bars are those `bwip-js` draws in Koha, except that Code 128 packs pairs of digits, which reads the same in fewer bars.
5. **A number the kind cannot carry**, as letters in EAN-13 or a wrong check digit, shows without a code, with a line that says to show the number at the desk. The kinds with a check digit take the number with it or add it, as Koha does.
6. **The drawing** is made on the server, black on white in any theme, with its quiet zone, and fills the width of the telephone. It has the number as its text for screen readers. Nothing is asked from another site.
7. **Before saving**, turning the card on or changing the kind says how many card numbers the kind cannot carry.

## 2. Differences from Koha

- Koha lets a notice template (`VIRTUALCARD`) replace the whole card. Here the card keeps one layout: the code is what the desk needs, and the library writes its own texts in its pages and news ([news and pages](../interface/news-and-pages.md)).
- Koha shows the patron's photograph where the OPAC shows it (`OPACpatronimages`). The photograph on cards waits for its own decision (roadmap item 9.14).
- Koha says "Unable to generate barcode" when the number does not fit; here the patron is told what to do.

## 3. Acceptance criteria

- Each kind has the widths `bwip-js` gives, for numbers with and without the check digit; a number that does not fit is not drawn (`crates/elzevir-domain/src/symbology/virtual_card.rs`).
- On the real server: with the choice off the address does not exist; with it on the account links to the card, which has its code; without a session it leads to the sign-in; a kind that cannot carry the number shows the number alone (`crates/elzevir/tests/closed_catalog`).
