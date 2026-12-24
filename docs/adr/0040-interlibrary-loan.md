# ADR 0040: Interlibrary loan is a transaction with a partner

- **Status:** proposed (draft of 2026-12-24, stage 1 of Paulo's request to bring
  in the Koha modules left out of the roadmap). It decides nothing until he
  answers "Aprovo". The merge of the pull request that adds it is not the
  approval.
- **Study:** [Koha modules left out of the roadmap](../architecture/koha-modules-study.md),
  section 3.
- **Cards:** `W6-03`, and `W7-11` over it. Roadmap work `T-ADR-10`.

## Context

Koha keeps the partner as a patron, the cost as text, and the states of a request
in a graph that ends when the patron returns the book, not when the book goes back
to who lent it. What talks to outside services is Perl code of third parties. It
answers ISO 18626 as supplier and leaves the requesting side to be done.

## Decision

1. **Partner and request are entities of their own**, outside BIBFRAME. A partner is
   not a patron, a branch, or a vendor.
2. **One request for both directions and for both kinds**, loan and copy. A copy made
   from our own shelves is a request whose supplier is us (`W7-11`).
3. **The book that arrives is an ordinary Item** on a minimal record hidden from the
   public by the function that already hides (`W3-16`). The desk lends it by the
   ordinary checkout. No protocol, export, or list serves it.
4. **The partner's due date caps** the loan and every renewal.
5. **The request ends when the book is sent back**, and then the temporary Item goes
   to the bin with its record.
6. **It shares nothing with transfers** between branches of the network.
7. **The library's own statuses are labels** of a real state, never states.
8. **E-mail first, ISO 18626 after**, behind one port and in one module of the
   boundary, the requesting side first. The standard is due for revision, so no
   table has its codes.
9. **A finished request loses its patron** by the retention of loans.

## Alternatives considered

**A. A type of hold.** The queue is a parity area, and a request has a supplier, a
cost, and a return that a hold does not. **B. A type of transfer.** The book is not
ours. **C. An entity of its own (recommended).** **D. ISO 18626 from the start.** It
would tie the journey to a standard in revision and serve nobody who asks by e-mail,
which includes most partners of a Brazilian library, in our reading.

## Consequences

- One migration in the first slice, one more for the messages.
- A test walks OPAC, SRU, Z39.50, OAI-PMH, exports, and reports for a temporary Item
  and fails when it shows.
- Outside connections are off until a partner has an address for them.

## Proof required

On the oracle: the forced due date, which request a check-in changes when the record
has two, and what the limits count. In the store: the whole journey in both
directions, and the due date of the partner against a renewal by the patron, by SIP2,
and automatic.
