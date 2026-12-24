# ADR 0045: EDIFACT at the boundary of Acquisitions

- **Status:** proposed (draft of 2026-12-24, stage 1 of Paulo's request to bring
  in the Koha modules left out of the roadmap). It decides nothing until he
  answers "Aprovo". The merge of the pull request that adds it is not the
  approval.
- **Study:** [Koha modules left out of the roadmap](../architecture/koha-modules-study.md),
  section 8.
- **Cards:** `W7-07`, `W7-08`. Roadmap work `T-ADR-17`.

## Context

Koha exchanges quotes, orders, responses, and invoices with vendors in EDIFACT. An invoice
receives its lines with nobody looking and outside one transaction. A repeated message is
known only by the name of its file.

Elzevir has baskets, order lines, receiving, invoices, and the order by e-mail.

## Decision

1. **EDIFACT is a boundary, like MARC.** One module turns text into messages and back.
   Another turns a message into the commands Acquisitions already has. No segment reaches
   a table of orders.
2. **A message is reviewed, then applied whole or not at all**, in one transaction.
   Applying without review is a choice by vendor and kind, and only for a message without
   warnings.
3. **A repeated message is known by its content**: sender, interchange, message number, and
   kind, under a unique key.
4. **An order goes out by the queue of effects**, always the same text when tried again.
   Closing a basket never sends by itself.
5. **What varies by vendor is data of the connection**, never code.
6. **A quoted title enters the catalog by the matching and minimal record of the order
   file import.**
7. **Prices are whole numbers**, in the millionths of the order lines.
8. **Secrets of the transport** live in the server's secret file.
9. **A folder first**, SFTP after, FTP with a warning.

## Alternatives considered

**A. Receive automatically**, as Koha's default. Fast, and an error of the vendor becomes
stock and money. It is available by choice. **B. An outside program that converts EDIFACT
to spreadsheets.** It fits the few who need it, and leaves without an owner the part that
goes wrong. **C. The boundary above (recommended).** **D. Do nothing until a library has a
vendor.** The study's own preference if Paulo had not decided. The order of the cards says
so: it is last.

## Consequences

- A new dependency for SFTP, to be justified in its pull request.
- A fuzzing target for the reader, with limits of size, segments, and depth.
- The real proof is a vendor in test mode, which the project does not have. Until then the
  module closes at N3 for reading and N2 for the rest, "awaiting a vendor".

## Proof required

Koha's sample files give the same lines, prices, funds, and quantities in both. The same
invoice twice, and under another file name, receives once. A failure in the last line
leaves nothing received. The text of an order is compared with Koha's, and nothing is sent.
