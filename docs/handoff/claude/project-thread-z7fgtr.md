# Handoff: W1-2, PR 3 (the "already done" answer to a repeated confirmation)

## Goal

Evolution roadmap item W1-2, third and last pull request (#1302 and #1307 are merged). A
receipt confirmation sent twice (double click, resend, back and submit) already wrote once
only; the second answer blamed "someone" and told the person to open the line again (finding
P2-FLX-01). It must say that the receipt is already recorded. The same holds for a repeated
undo of a receipt. Done when the Pass 2 probe `p2_repeated_partial_receipt_confirmation_writes_once`
is in the suite with the neutral answer asserted, and every check in CLAUDE.md passes. Exit
class N2.

## Decisions

- The store tells a repetition from another person's change by the audit log: the same command
  (which carries the versions read), by the same account, already written for that order line
  (`audit_entities`). No migration, no new command.
- New refusals `InvoiceChangeRefusal::AlreadyReceived` and `AlreadyUndone`; the web answers
  them with a redirect to the receiving page and a neutral notice, not the form with an error.
- Payments (a submission identifier) stay in W2-07; the single conflict pattern (S-INT-10) is
  its own item.

## How to check

```sh
cargo nextest run -p elzevir-store --test order_receipts
cargo nextest run -p elzevir --test invoices_page
cargo xtask ci
```
