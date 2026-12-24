# ADR 0042: Recall and booking beside the hold queue

- **Status:** proposed (draft of 2026-12-24, stage 1 of Paulo's request to bring
  in the Koha modules left out of the roadmap). It decides nothing until he
  answers "Aprovo". The merge of the pull request that adds it is not the
  approval.
- **Study:** [Koha modules left out of the roadmap](../architecture/koha-modules-study.md),
  section 6.
- **Cards:** `H-01`, in two parts: `H-01a` recall and `H-01b` booking. Roadmap work `T-ADR-14`.

## Context

The hold queue is a parity area, proven by recorded scenarios. In Koha a recall is a
second queue, looked at before the holds, so whoever recalls passes whoever was first.
A booking is a third thing, with dates, and a checkout confirmed over it cancels it.

Paulo's condition: the recall must not break the hold queue.

## Decision

**Recall**

1. A recall is **an act on a hold**: "ask for this loan to be returned sooner". It
   shortens the due date of one loan, only when the new one is earlier, tells the
   borrower without saying who asked, stops the renewal, and may raise the fine.
2. **The Item that comes back is answered by the queue**, unchanged. Setting aside,
   transit, pickup period, expiry, notices, and SIP2 are those of the hold.
3. **Who may recall:** the first of the queue, by default. By the choice "a recall goes
   first", Koha's effect: the hold that recalls is moved to the front by the command
   that already moves holds, with its History.

**Booking**

4. A booking is an entity: patron, Instance or Item, first and last moment, pickup
   branch, days of preparation, state. It has no place in the queue.
5. **They meet in one test.** An Item with a booking that would start before the loan
   ends does not serve that loan or that hold. The order of the queue does not change.
6. **A booking of any copy keeps one assigned and changes it** when that one is not
   going to be there.
7. **No booking is cancelled by somebody else's checkout.** The desk is offered a
   shorter date; with the desk exception the booking is reassigned, or listed as
   without a copy.
8. The bounds are moments, so hourly booking (`U-03`) needs no second table.

## Alternatives considered

**A. Two queues, as Koha.** Full parity of recalls, at the price of doubling set-aside,
transit, notices, and SIP2, and of a queue that passes the other one. **B. No recall,
only shorter loans when many wait** (`high-holds.md`). It acts on new loans, and the
book that is out for a term stays out. **C. Booking as a hold with a date.** The queue
would need to know about dates in every position. **D. The act and the entity above
(recommended).**

## Consequences

- A deviation to register with `H-01a`: by default the book goes to the first in the
  queue, and not to who recalled.
- Recalls open in a Koha come as holds that ask for the return, by their date, and the
  report says the place each one got.
- `H-01a` no longer waits for `U-03`.
- One migration for each part.

## Proof required

Every recorded scenario of holds, checkout, renewal, and check-in passes unchanged with
the modules off, and on with no recall or booking. New scenarios on the oracle: one Item
with a recall and a hold; the shortened date; the fine; the overlap of a booking at both
ends. In the store: two desks and one copy.
