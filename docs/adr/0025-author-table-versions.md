# ADR 0025: Version author tables by section

Status: proposed. The content contract, SQLite writer, reviewed takeover,
archive verification, resolution at generation time with pinned previews,
and activation with rollback from the catalog settings are implemented
(CN-03 and CN-04). CN-05 adds the notation system a library declares for a
version.

## Context

[Configuration](../../crates/elzevir/src/config/mod.rs) reads one file at
startup. Profiles already select the default section or a named section.
[Archive creation](../../crates/elzevir/src/backup_archive.rs) includes the
configured file. [Restore](../../crates/elzevir/src/backup_cli.rs) checks
for it and rewrites the path to `author-table.txt`. Replacing this file
in place cannot commit together with profile links and audit history.

## Ownership and transition

Use SQLite for managed content, through the existing writer. Within a library,
use the exact existing section ID as the stable key, including the empty
default ID. Keep labels, source and edition separate from identity. Renaming
a label preserves references. A missing named section never selects the default.

A section without managed history resolves from the startup file. Taking
ownership requires an explicit administrator action. Compare the reviewed
file snapshot and profile impact again, capture its validated baseline for
rollback and switch ownership in one transaction. A new section has no prior
baseline. Refuse takeover of an ambiguous baseline until reviewed. An owned
section always resolves from SQLite, even after an external file edit.
Report a shadowed section. Keep the configured file for all other sections
and legacy archives. Never rewrite it during takeover or rollback.

## Transaction and recovery

- Store immutable versions keyed by section and version ID, with format,
  canonical content, SHA-256, declared source, edition, actor and creation
  time. Equal content can have distinct provenance. Retain all versions.
  A content digest alone grants no authority and cannot detect a stale revision.
- Preview is ephemeral. Reparse submitted bytes with the reviewed mapping,
  recheck the digest and affected profiles, require administration and CSRF,
  and compare the expected section revision inside the writer transaction.
  Commit content, active pointer, incremented revision and audit event together.
  Rollback selects a verified older version in the same section and records
  a new revision, actor and activation time. Never edit an old event.
- Pin one committed revision per batch. Refuse stale apply requests. Existing
  Item call numbers stay unchanged. Never fall back silently on a corrupt
  managed version. Surface the problem and offer verified rollback.
- Include managed records in SQLite backup and integrity checks. Verify every
  version and active reference before publishing a restored library. Test
  clean CLI and operations-panel restores, legacy file-only archives, mixed
  ownership, two writers with one expected revision, interrupted commits,
  a concurrent reader and restart. Keep activation unavailable until these
  checks pass. See the [roadmap](../architecture/call-number-roadmap.md).

## Consequences

SQL storage adds backup volume. One bounded payload per version avoids a
second row-level editing model and preserves the existing lookup behavior.
Keeping only uploaded workbooks would require old spreadsheet readers and
retain unrelated worksheets. Bundling third-party tables would assume
redistribution rights. Keep only validated section content and provenance.
