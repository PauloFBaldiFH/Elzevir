# ADR 0041: Offline operations have an identity by line

- **Status:** proposed (draft of 2026-12-24, stage 1 of Paulo's request to bring
  in the Koha modules left out of the roadmap). It decides nothing until he
  answers "Aprovo". The merge of the pull request that adds it is not the
  approval.
- **Study:** [Koha modules left out of the roadmap](../architecture/koha-modules-study.md),
  section 5.
- **Cards:** `W6-02`, `H-03`. Roadmap work `T-ADR-12`.

## Context

When the server or the network stops, people still leave with books. Koha takes a file
written by a desk tool (`.koc`) or a queue of operations. Sending the same file twice
renews loans and repeats payments; a contradiction is passed over in silence; the queue
drops an operation even when it failed.

Paulo's conditions: sending the same file again must not duplicate a loan, and every
conflict appears to the staff.

## Decision

1. **The unit is the line, not the file.** Its identity is branch, time, act, barcode,
   card, amount, and its order among lines equal in all of that. A unique key in the
   database holds it. The hash of the file only serves to say "you sent this one on
   Tuesday".
2. **Each line is one transaction** that writes the operation and its mark together, so
   a stop halfway leaves nothing half done, and sending again goes on from there.
3. **Lines apply in order of time**, by the commands of the desk, with the line's time
   as "now".
4. **A fact beats a rule.** What the desk would refuse by policy is recorded, with the
   rule written on it as an exception.
5. **A contradiction waits for a person** (unknown card or barcode, a newer loan to
   somebody else, a book set aside for another, a future time). Nothing is dropped:
   applied, already applied, or discarded with who and why.
6. **Two files in:** `.koc` 1.0 and a spreadsheet of four columns.
7. **No list of patrons goes out.** At most, by choice, the card numbers that are
   blocked, without names.
8. **The desktop journal** (`H-03`) is encrypted, uses the same road, and is deleted when
   the server confirms. The browser keeps nothing (`W1-17`).

## Alternatives considered

**A. Refuse a file already sent**, by its hash. It fails with a file that grew, was
joined to another, or stopped halfway. **B. Store in the browser.** Patron data outside
the server, and storage a browser may erase. **C. Accept offline transactions by SIP2.**
Item 29 of the SIP2 specification refuses them, for the same lack of identity.
**D. Identity by line (recommended).**

## Consequences

- Two real loans of the same book to the same person in the same second are one line
  when they come in different files. It does not happen at a desk.
- A line corrected by hand is a new line. The rules of the desk then find the loan
  already there, and it waits.
- `.koc` does not state its time zone: it is the library's, and the preview shows the
  first and the last time for a person to notice a wrong clock.
- One migration.

## Proof required

A property test: any file, sent any number of times, cut anywhere, joined with any
other, gives the same loans and the same accounts. On the oracle: the due date from a
past time, and the four cases of a checkout.
