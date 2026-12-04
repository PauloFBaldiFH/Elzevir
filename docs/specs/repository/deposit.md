# Digital deposit — Stage 1 contract

Each Instance has at most one deposit with a stable page. Collection membership
is many-to-many and supports navigation. Cataloging staff manage the files.
An administrative file always requires staff access.

Publication requires an Instance visible in the OPAC and an intact, current
version of the public primary file. For public access, a hidden Instance or
draft returns 404, a withdrawn deposit page returns 410, and its files return
404. Only staff can retrieve a previous version. Withdrawing the current
primary version of a published deposit requires withdrawing the deposit as
well. Withdrawal never promotes an older version. Republishing requires
checking the publication conditions again.

The object store installs immutable bytes, verifies SHA-256, and holds the
reservation until the writer decides. The writer checks the operation key
before the expected revision and commits metadata, audit, and the reindexing
effect in one transaction. The in-memory simulation distinguishes interruption
before installation, interruption before commit, and loss of the response
after commit.

Active reads, uploads, and backups block maintenance. Abandoned temporary
files become eligible after 24 h. Unreferenced permanent objects become
eligible seven days after first observation, followed by another check under
mutual exclusion. Withdrawn and older versions retain their references. The
module tests use a thesis with a PDF, a spreadsheet, and an administrative
form. The deduplication case shows that access depends on the file association
even when the bytes are identical.

## Offline pilot (Stage 2)

The `elzevir repository --data-dir DIRETORIO` CLI operates under the
institution's exclusive `elzevir.lock`. The server and offline backup
already hold this lock. Online backup runs inside the server. The audit
identifies the local operator as reserved actor 0. The database must exist.
`elzevir repository --help` lists commands and parameters. Public IDs
are 128-bit hexadecimal numbers. To retry an upload, keep the operation key,
file, and expected revision.

Migration 62 stores metadata only. Objects are kept in the private directory
`repository/objects/sha256/ab/cd/HASH`. Temporary storage is on the same
volume. Defaults are 1 GiB per file, a 2 GiB free-space reserve, and 256 KiB
buffers. Maintenance starts in dry-run mode. Use `maintain --apply` to
record first observations and remove eligible files. The backup format at this
stage covers SQLite metadata. Preserving the bytes also requires copying the
object directory under mutual exclusion.

Before publishing a backup, the binary records the hashes referenced by its
SQLite image in the private `repository/maintenance/backup-pins.sqlite`
index. Collection consults the index even after restoring an earlier catalog.
As long as the local backup file exists, it protects its objects. After the
last local backup expires, the next observation starts the seven-day grace
period. Copies exported to another machine must include the objects.

## Portable full backup (Stage 3)

A full backup includes the objects referenced by any version in the SQLite
image, including older, withdrawn, and restricted versions. With objects,
the manifest uses format 3. Each `object-<sha256>` entry gives its size
in bytes and its lowercase hexadecimal SHA-256. Two files with identical
bytes occupy one entry. Permissions for each association remain in the
SQLite image. The copy includes restricted documents and uses the
institutional backup's age encryption.

`elzevir backup now` uses the online writer's consistent image or the
offline lock. Before publishing the file, the system authenticates the copy,
checks the size and hash of each entry, and compares the inventory against
the SQLite image. A missing or corrupt object prevents publication. The pilot
limit is 8,192 distinct objects per full backup, a manifest of up to 2 MiB,
and up to 512 GiB across the uncompressed entries.

To move the collection to another installation, use `backup export` to
obtain the archive and `backup key` to export the recovery key through
a separate channel. `backup verify --input ARQUIVO --recovery-key CHAVE`
authenticates and verifies the copy. Run `backup restore --input ARQUIVO --recovery-key CHAVE
--data-dir DESTINO --confirm-restore` with the destination institution
initialized and stopped. On success it prints `{"state":"completed","next":...}`
on standard output, like the other backup actions that print JSON.
Restore checks and installs objects before replacing
the catalog. It reuses intact objects and rejects collisions with different
content. Object installation uses hard links on the destination's private
volume and preserves 2 GiB of free space. A failure before the swap leaves the
active catalog in place. Installed objects without references follow the usual
collection grace period.

Older backups (formats 1 and 2) and database-only backups remain readable.
For those copies, verification covers the SQLite image and the other declared
entries. To recover digital documents, the operator must separately restore
the source object directory.

## Public OPAC access (Stage 4a)

The OPAC bibliographic record links to the published deposit. The stable page
`/repository/{deposit}` links back to the record and lists intact, current
public files. Each download link uses
`/repository/{deposit}/files/{file}/versions/{seq}`. IDs use 32 lowercase
hexadecimal digits. GET and HEAD apply the same authorization. A withdrawn page
returns 410. Hidden Instances, drafts, restricted associations, and older
versions return 404 to visitors. An authorized download with an unavailable
object returns 503.

Delivery uses an attachment, checks size and SHA-256 before sending headers,
and streams the entire file in chunks of up to 256 KiB. A request with
`Range` also goes through authorization and receives the whole file
(200). The server allows up to two concurrent deposit page or download
requests per institution and returns 503 when both slots are occupied.
Responses ask clients and intermediaries to revalidate with the origin on
each access. The CLI still handles deposits and publication.

## Tantivy discovery (Stage 4b)

The OPAC provides an entry at `/repository`. Without search terms, it lists
published deposits for visible Instances. The `q` parameter searches
bibliographic metadata and digital collection names. The `collection`
filter selects an exact ID, even when two collections have the same name. Each
result links to the deposit and its collections. Pages use the OPAC limits
(20 results, 256 query characters, and up to 500 pages).

The index keeps one document per Instance. The existing
`ReindexInstance` consumer updates deposit presence and collection
names and IDs. File labels, object contents, versions, and administrative data
are outside this projection. An index schema change uses the existing rebuild
from the outbox. A new result may be absent between the SQLite commit and the
Tantivy update. Before display, the query checks publication, visibility, and
collection membership in SQLite. Withdrawing a deposit may temporarily
shorten a result page.

## Staff operations (Stage 4c)

At `/equipe/repositorio`, the cataloger opens the deposit by Instance
number or creates a draft for it. The record allows staff to create and
associate collections, register logical files, upload or replace versions,
publish, withdraw, and retrieve an exact version. Withdrawing the current
primary file of a published deposit requires confirming the withdrawal of
both. Older versions remain available for staff review.

All routes require a staff session with cataloging permission. Mutation forms
require a CSRF token. The audit records the session actor. Writes use the
server's single queue and the same transaction as the CLI. An upload reserves
an institution slot and can commit the version only after the end of the form
arrives. The upload uses the 1 GiB limit, the store's free-space reserve, and
the expected revision displayed in the form. A retry retains the operation key.
While the slot is taken, the upload answers 503 after reading at most 64 KiB of
the form (for up to 2 seconds), so that a short request receives the refusal
instead of a reset connection.
