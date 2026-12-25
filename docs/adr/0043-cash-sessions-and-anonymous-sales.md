# ADR 0043: Cash sessions and sales to nobody

- **Status:** accepted (Paulo, 2026-12-24).
- **Study:** [Koha modules left out of the roadmap](../architecture/koha-modules-study.md),
  section 7.
- **Cards:** `W7-02`, `W7-03`. Roadmap work `T-ADR-15`. It would reverse decision F-12 of the v7.5 audit.

## Context

F-12 decided on 2026-12-19 that Elzevir records the payment type and has no cash
register. Paulo asked for the register and the point of sale on 2026-12-24, over the
account lines and the payment type that exist, in cents.

Koha's register sums the money since the last cash-up by the clock. It never asks how
much is in the drawer. Its sale to nobody writes account lines without a patron, keeps
the quantity in a note, and multiplies prices in floating point.

## Decision

1. **A session has a beginning and an end.** One register has at most one open. It opens
   with a float and closes with a count.
2. **An account line that moves money is tied to its session.** The link is a row of its
   own beside the line, `cash_session_lines`, written in the same transaction, and the line
   does not change (amended with the first pull request of `W7-02`, 2026-12-25: this text
   first put the number in a column of the line). The expected amount is a sum of whole
   cents over the lines of that session, never over an interval of time.
3. **Methods say whether they are cash.** Only those are expected in the drawer.
4. **The difference shows after the count**, and needs a reason. Beyond a limit of the
   library's, a second person closes.
5. **Money in and out** is a movement of the session, with a reason, and no account line.
6. **A closed session does not change.** A later void or refund belongs to the session of
   its own day.
7. **A sale to a known patron is a charge and a payment.** A sale to nobody is a sale with
   account lines without a patron: `account_lines.patron_id` becomes optional, with a
   check that a line without a patron has a sale (`W7-03`).
8. **It is not a fiscal document**, and the receipt says so.

## Alternatives considered

For item 7. **A. A fictional patron** for the sales. It would show in lists, counts, and
statistics of patrons, and gather the purchases of strangers. **B. A table of sales with
payments of its own**, leaving `patron_id` required. Safer to build, and a second place
where money comes in, with a second refund and a second sum by method. **C. The optional
patron (recommended)**, in a card of its own, because the migration rebuilds the table
and every reading that joins patrons is looked at in the same pull request.

## Consequences

- [Account](../specs/circulation/account.md), item 53, and Block B in doc 03 change with
  the approval.
- A SIP2 terminal that takes money has a register, whose session follows the day.
- Two migrations, one for each card.

## Proof required

On the oracle: the sum of a cash-up with payments, refunds, payouts, and voids. A property
test: float plus lines plus movements equals the expected amount for any order of events.
Two payments at the instant of closing fall each in one session. After the migration, the
digest of the accounts of every patron is the same.
