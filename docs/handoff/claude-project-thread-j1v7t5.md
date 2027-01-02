# Handoff: code audit, batch 7

## Goal

Two fixes, one commit each, in one pull request that opens only after Paulo's approval:

1. **B11:** a disk that fills in the middle of a batch of writes fails only the command that did
   not fit. The others were written and answered as failed.
2. **The staff listing opens with a loan whose due date cannot be read** (found in batch 6,
   approved by Paulo on 2027-01-01 to enter batch 7).

## Done

Both, with specs and tests (`git log origin/main..`).

## Next

Clippy, `xtask ci`, the whole suite; the explanation for Paulo; his approval; delete this file;
the pull request.

## Decisions

- When SQLite undid the transaction by itself (`is_autocommit`), each command left goes alone.
  They had no answer yet, so nothing is repeated.
- `LoanedUntil::Unread` says "on loan" with no day. No day is guessed.

## Dead ends

The patron record, the return, the renewal and eight more screens read the same due date through
other types and still stop. Showing them is not enough: somebody has to be able to correct the
date. Proposed to Paulo, not done here.

## How to check

`cargo test -p elzevir-store --test writer disk` and
`cargo test -p elzevir --test tasks_page the_catalog_opens`.
