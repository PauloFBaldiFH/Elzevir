# ADR 0024: Undoing a checkout made by mistake

- **Status:** accepted (Paulo, 2026-12-20, roadmap card `T-ADR-04`), with
  option A on both choices below: within the same service, by the account
  that lent or one with the desk exception. Card `W2-34` follows this ADR
  and adds its deviation to `docs/known-deviations.md`.
- **Roadmap:** [doc 03](../architecture/03-reconstruction-strategy.md),
  "Evolution roadmap (v7.5 audit)", evolution wave 2, group 2.4 (`W2-34`).
- **Basis:** proposal S-CIR-02 of Pass 3 of the v7.5 audit (document 70,
  section 2), approved with the roadmap on 2026-12-19; the service in
  progress of `W2-05` ([interaction spec](../UI_BIBFRAME_INTERACTION_SPEC.md),
  §24.4, once card `T-DOC-06` is on `main`).
- **Specifications it governs:** [checkout](../specs/circulation/checkout.md),
  [holds](../specs/circulation/holds.md) (items 16 and 17),
  [reports](../specs/operations/reports.md) and
  [patrons](../specs/circulation/patrons.md) (the patron record), each
  updated by the `W2-34` slice that touches it.

## Context

At the desk, a wrong Item gets lent: the patron changed their mind before
leaving, the operator read the barcode of the book beside it, or the
checkout went to the patron opened a moment before. Today the only way back
is to check the Item in. That has three effects that are not true:

1. **Statistics.** The circulation report counts one checkout and one
   check-in that never happened ([reports](../specs/operations/reports.md)).
2. **Reading history.** When the patron keeps a reading history, a closed
   loan of a book they did not take stays in it.
3. **Holds.** A checkout fills the borrower's hold on the Instance and
   renumbers the queue ([holds](../specs/circulation/holds.md), item 17).
   Checking in does not give that hold back: the patron loses it, and their
   place in the queue with it. When the operator confirmed a checkout over
   another patron's waiting hold (item 16), that hold stays as it was, but
   the Item has been checked out and in, and check-in sends it on through
   the transfer rules.

Koha has no undo. Its checkout table separates "today" from "previous"
checkouts; the mistake is corrected by a check-in, with the same three
effects. This is a parity area (checkout, holds), so undoing is an
**intentional deviation**: an improvement over Koha that needs its record.

## Decision

1. **A new command, "undo checkout".** It cancels a loan as if it had not
   been made, and is not a check-in. It writes, in one transaction:
   - the loan is removed from the open loans and does not go to the closed
     loans, so neither the reading history nor the circulation report sees
     it;
   - the Item goes back to the state it had before the checkout: its
     branch, its lost status (checkout clears it, `checkout.md` item 16), and
     the hold it was waiting for, if any;
   - the borrower's hold that the checkout filled goes back to what it was
     (waiting with its pickup date, or its position in the queue), and the
     queue is renumbered as it was;
   - a fee charged by the checkout (`W2-33`), if any, is cancelled
     (`CANCELLATION`), not left as a debt;
   - `audit_log` keeps both: the checkout (as it was written) and the undo,
     with the account, the reason chosen and the instant. The History of
     the patron, of the Item and of the hold shows "lent" and "undone".
2. **When it is offered (option 1A, chosen by Paulo).** Only within the
   **service in progress** in which the Item was lent (`W2-05`), from the list "What went out in this service" on the patron
   card, and only while **nothing else happened** to that loan or that
   Item (no renewal, check-in, transfer, hold placed on it, or due notice
   sent). After that, the way back is a check-in, as today.
3. **Who may undo (option 2A, chosen by Paulo).** The account that made
   the checkout, or an account with the desk exception permission (`W1-8c`), always with a reason from a list the library keeps
   (the reasons of desk exceptions).
4. **Not every channel.** Undo exists only at the desk, on the patron card.
   SIP2, the OPAC, the API and the automatic runs never undo: a
   self-check machine corrects with a check-in, as in Koha.
5. **Recorded deviation.** `W2-34` adds the entry below to
   `docs/known-deviations.md`, with Paulo as `decided_by` and its store
   test under `scenarios` (the entry names a test file, which exists only
   with that card).

   > **Undoing a checkout made by mistake.** Koha has no undo; a mistaken
   > checkout is corrected by a check-in, which counts a checkout and a
   > check-in in the statistics, keeps the loan in the reading history, and
   > does not give back the hold the checkout filled. The Elzevir undoes a
   > checkout within the same service when nothing else happened to it:
   > the Item, the hold and the statistics are as before, and `audit_log`
   > keeps both operations. Koha: `C4::Circulation::AddIssue`,
   > `C4::Reserves::MoveReserve`.

## Options

Two choices were Paulo's; he chose option A on both on 2026-12-20. The
rest follows from S-CIR-02.

**1. How long may a checkout be undone?**

| | **A. Within the same service** (chosen) | **B. A fixed time** (for example 10 minutes) | **C. The same day** |
|---|---|---|---|
| What limits it | The service in progress of `W2-05`, closed by "End service", sign-out, or inactivity | A clock | The calendar day |
| Patron already left | Undo is gone once the service ends | Still possible | Still possible |
| Risk | Low: the patron is still at the desk | Medium: another patron may be served meanwhile | High: undo becomes a way to erase a day's checkouts |
| Depends on | `W2-05` | Nothing | Nothing |

**2. Who may undo?**

| | **A. Who lent, or the desk exception** (chosen) | **B. Anyone with circulation** | **C. Only the desk exception** |
|---|---|---|---|
| Ordinary mistake | Undone by the operator who made it | Undone by anyone | Needs a supervisor |
| Abuse (erasing a checkout of a colleague) | Needs the exception, with a reason | Possible without trace beyond the audit | Needs the exception |

Option C of S-CIR-02 (deleting the loan without a trace) was refused in
Pass 3 and is not offered.

## Consequences

- `W2-34` adds the command, its store write, the list "What went out in
  this service" (zone 2 of the card, `W2-03`), the History lines, and the
  deviation. Its exit class is N2, with the recorded deviation; there is no
  Koha scenario to compare, because Koha has no such operation.
- The circulation report, the reading history and the hold queue need no
  special case: the undone loan never reaches them.
- A store test proves that, after undoing, the Item, the hold queue and the
  report are equal to the state before the checkout, and that the History
  shows both lines.

## Reversal

Before `W2-34` merges, rejecting this ADR changes nothing. After it merges,
removing the command leaves the loans already undone as they are (they are
in `audit_log` only), and the desk goes back to correcting by check-in.
