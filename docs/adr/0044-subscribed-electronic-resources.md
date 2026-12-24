# ADR 0044: Subscribed electronic resources

- **Status:** proposed (draft of 2026-12-24, stage 1 of Paulo's request to bring
  in the Koha modules left out of the roadmap). It decides nothing until he
  answers "Aprovo". The merge of the pull request that adds it is not the
  approval.
- **Study:** [Koha modules left out of the roadmap](../architecture/koha-modules-study.md),
  section 9.
- **Cards:** `W7-04`, `W7-05`, `W7-06`. Roadmap work `T-ADR-16`.

## Context

Koha's ERM keeps agreements, licenses, packages, titles, and usage. Its OPAC reads none
of it, and it has no tie to orders, invoices, or subscriptions. Its import can create a
catalog record holding only a title for each row.

Elzevir has the repository, for files the library owns or publishes, and the block
"Online access". Paulo's hypothesis: both hang on the same Instance, and the reader sees
one access.

## Decision

1. **The hypothesis is confirmed.** Repository: bytes. This module: time and right of use.
   They meet at the Instance and in one block.
2. **A list of titles for each package stands between the file and the catalog.** A row
   has identifiers, coverage, embargo, address, window of access, and the Instance it was
   tied to, or none.
3. **An import creates no Instance.** Rows are tied by the matching that exists. Doubtful
   ones wait. Rows without an Instance may show in the search as light results, by
   choice: they are not records, have no page, and are not exported or counted.
4. **The address of a subscribed title is not written into the Instance.** It is read from
   the package when shown. The end of a contract cleans nothing.
5. **Access is a window with dates**, read at the moment, and combines the contract, the
   coverage, the moving wall, and perpetual rights. The function also gives the
   repository its embargo by date.
6. **An audience** (categories, branches, inside the library) is checked on the server.
   Who is not entitled reads who is, and does not receive the address.
7. **The proxy is a prefix** that the platform asks for and the server applies.
8. **An agreement extends the vendor's contract**, with the date to give notice, which
   warns. Money is that of the funds, orders, and invoices.
9. **Usage is by title and month.** Loading a month again replaces it. A year is a sum. No
   click of a reader is recorded.
10. **Files before connections.** KBART and COUNTER come by file. Collecting by itself is
    off until a provider is registered.

## Alternatives considered

**A. The ERM of Koha, apart.** The reader sees nothing of it. **B. One Instance for each
row of a package.** One search with no special case, and thirty thousand records with a
title and an address, exported to the partners of the library. **C. Everything in the
repository**, with a file or an address. Its rules about versions, hash, and withdrawal
have no meaning for what is not here. **D. The list between the two (recommended).**

## Consequences

- The search has a second kind of result, drawn so that nobody takes it for a record.
- Imports go in slices of 50, since one writer serves the desk too.
- One migration for each card. Attachments of agreements use those of `W4-14`.
- A live service such as EBSCO's stays out until a library has the contract.

## Proof required

A package of 30,000 fictional rows loads without moving the p95 of the checkout beyond its
budget. The next month's file with additions, changes, and withdrawals. The same title in
the repository and in two packages gives one page. The day after the end, no link and no
"Available now". An account of another category does not receive the address in any answer,
HTML or JSON.
