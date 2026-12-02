# ADR 0006: Operational worker and file recovery

- Status: adopted in the continuation of the roadmap authorized by Paulo.
- Specs: backup, scheduler, operations panel, and distribution in `docs/specs/operations`.

The binary composes operations in private modules and testable adapters. The
panel receives typed projections and intents and has no dependency on the store,
database, service manager, or process executors. This preserves the existing
boundaries without adding a layer to the BIBFRAME core.

There is one worker per institution for operations while the server is running.
IPC accepts artifact identifiers only, so the service account receives no arbitrary
destination. The history is bounded and persisted
before the work is accepted. SQLite copies use the backup API from a read-only
connection. The new write connection belongs exclusively to the destination file.

The backup format is compressed tar (Zstandard for new copies and gzip for old
ones), authenticated and encrypted with age/X25519 using the existing implementation.
Configuration and secrets are inside the encrypted payload. The recovery key is
kept outside and exported only to a new private file. Extraction validates
the manifest, names, sizes, hashes, and SQLite integrity.

Restoration preserves the lock inode and keeps a journal with a fixed set of
destinations. After interruption, startup refuses to open the database until
the journal is recovered. Originals remain in a private directory. Ordinary
errors automatically roll back the replacement, and interrupted recovery can
be retried. The rebuilt index is excluded from the backup. Elevated restores
preserve the institution's permissions and owner.

Operations that stop the server itself run in an external client with operator
privileges and explicit confirmation. Integrations never execute shell commands
with user values. CI uses fake adapters for system actions and fictional
directories and databases for file operations.
