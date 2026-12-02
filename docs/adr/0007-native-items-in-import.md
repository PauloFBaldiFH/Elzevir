# ADR 0007 — Native items in import

- **Status:** approved for the I8 implementation.
- **References:** [Universal import](0008-universal-import.md),
  [Complete BIBFRAME](0003-complete-bibframe.md), and
  [item grid](../specs/catalog/items.md).

## Context

`NewRecord.items` is a list of `ItemData` with codes from the MARC source.
The grid uses `ItemFields` with identifiers for branch, location,
collection, and policy. `AddRecord` resolves codes for all items.
`ImportRecord` resolves the same codes for adding and replacing by barcode,
within the writer's decision.

## Proposal

1. Represent `NewRecord.items` with a typed union of the current MARC list
   and the native list. Each native item carries `ItemFields` and the item's
   BIBFRAME description. The preparer resolves names against the institution's
   registries and sends the resulting identifiers. The spreadsheet record
   uses `source: None`.
2. Keep `RecordSink::submit(NewRecord, Option<Matching>)` and the commands
   `AddRecord` and `ImportRecord`. The writer applies the existing matching
   rule and revalidates registry entries, the branch association, description,
   and barcode in the same write. The Instance description and its items
   follow the transaction boundaries of their respective commands, including
   the per-item result during matching.
3. Preserve the legacy JSON representation of the MARC list, even when empty,
   to read historical commands and reproduce the I1 digest. The native
   representation has its own marker. Verification covers the contents of
   `audit_log.command` as well as the exported records.

## Review scope

The implementation adapts the type of `NewRecord.items` and its constructors,
including in tests that construct records directly.
In `matching.rs`, the proposed change is limited to routing item persistence
by input variant. Key lookups, matching actions, ordering, and refusal policy
follow the current behavior as their contract. In creation and MARC mapping,
the adaptation is limited to the `items` constructor. Creation, editing, and
mapping rules follow the current contract, as do the MARC reader, schema,
migrations, and existing assertions.

Evidence for accepting the implementation includes the I1 digest
`bf89658626085174` and byte-for-byte export, reading the legacy command
format, a registry failure between preview and confirmation, ISBN reimport
without duplication, and MARC export of native records.
Revalidation reports the exact item and barcode that were refused.
Preparation and confirmation block duplicate barcodes among items selected
in the tabular batch before submitting records. The writer also blocks
duplicate barcodes within an individual record's command.
