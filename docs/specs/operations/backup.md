# Backup, verification, and restore — A5/P8

The backup is a consistent SQLite image obtained by the online API from an
existing read connection. The writable destination connection belongs only to
the new temporary artifact. No second writer opens the live database. The
copy includes the SHA-256 manifest and schema version, operational
configuration, local library configuration and repository objects.
Restore rebuilds the index, which is excluded from the backup.

Command help must identify new Zstandard backups as unencrypted. Verification
checks hashes and database integrity. It cannot authenticate the origin of
an unencrypted archive.

Historical .age packages use the private recovery key in `backup.key`.
The key never appears in the package, arguments, or logs. The export command
writes only to a new private file. Legacy recovery requires this key, which the
panel can export on request.

Publication uses a temporary file and persists it without overwriting.
Directories, links, and existing files are rejected when a new destination
is required. The verifier checks the age envelope for legacy files, enforces entry and size
limits, rejects arbitrary names, links, and directory traversal in the tar
archive, compares hashes, and runs integrity_check on the extracted database.
Newer schemas are rejected.

Restore requires the institution's exclusive lock and a stopped server. It
preserves the existing lock while swapping the database and configuration,
keeps backups for rollback, and rebuilds the index before finishing. In a
managed installation, the client stops and starts the service, checks its
health, and reverts to the previous copy if startup fails. Tests use neither
the real service nor production institution data.

Server jobs run asynchronously, limited to one operation per institution.
IPC accepts identifiers and typed options, without arbitrary destination
paths. The CLI and panel track the same job. Closing the panel leaves an
ongoing backup running. Server shutdown interrupts jobs at safe points.
Retention removes only recognized, completed regular artifacts and keeps
at least the newest copy. Failures use static codes with no private content.

This follows A5/P8 of Paulo's panel assessment and leaves implementation
choices open. There is no Koha parity rule. New archive and encryption
dependencies must pass cargo-deny. Tests use temporary directories and a
fictional database.

The Cloudflare account management certificate (`cf-cert.pem`) belongs
to the elevated operator. The daemon cannot access it, and it is excluded
from institution backups. Full Zstandard backups omit remote credential files.
To manage the account or DNS after recovery, the operator signs in to
Cloudflare again. The manifest rejects the reserved filename, including
case variants.

File staging uses a private process temporary directory outside the
service-writable directory. Auxiliary files are opened using capabilities
relative to the institution. Links cannot escape that directory. Move an
external author table into the institution directory to include it in the
backup. Verification needs temporary space for the decompressed SQLite image
and auxiliary files. It computes digital object hashes while reading. For
restore, the temporary volume must also hold the decompressed objects. The
operator can select a larger private volume for restore through `TMPDIR`
(or `TEMP` on Windows).

The local artifact catalog is separate from the history of 64 jobs. This
allows retention of up to 365 copies to retain ownership of older files when
the history screen is truncated. Unregistered files are left alone. Cloud
plans and their remote ownership catalog travel inside the backup.
After restore, cloud schedules remain disabled until explicitly reviewed.

During an elevated restore, the administrator must control the data
directory's parent. Staging and originals stay in a private sibling folder
outside the service-writable tree. External configuration keeps its original
in its own directory to support different volumes. Recovery checks a private
copy of the journal before accepting the marker in the data.

## Restore through the managed service

The panel validates the file and any required legacy key before stopping the institution service
bound to the executable. It then restores, restarts, and requires a healthy
service. If restore or the health check fails, it stops the service, replaces
the originals from the private journal, and restarts the previous installation.
It rejects a binding to another institution. Failure to stop prevents any
data swap. The offline command still requires a stopped server and does not
control the service manager.

## Security ACLs on Windows

Operator staging and recovery directories remove inheritance and grant full
control only to SYSTEM and Administrators. Changing ownership to
Administrators uses a separate `icacls /setowner` call because the tool
cannot combine that form with DACL `/grant` changes. Each step must
succeed before moving any institution file. A failed step aborts the
operation without falling back to broad permissions. Windows tests verify
ownership, inheritance, and permissions for temporary files and directories,
plus restore and rollback of the fictional database.

Before comparing declared destinations, restore resolves the institution
directory and the target parent. Ordinary paths, canonical Windows paths
(with the verbatim prefix), and aliases resolving to the same directory
identify the same institution. Undeclared targets or targets of another
institution are rejected before files move. Restored configuration points
to the canonical destination directory path.

Windows protection first replaces explicit permissions with the parent's
default inheritance (`icacls /reset`), then removes inheritance and
applies the restricted list. Removing inheritance alone leaves explicit
grants from the creator or previous accounts. Ownership changes only after
the DACL is secured.

## Local backup with Zstandard

New archives use `elzevir-<id>.elzevir.zst`. The writer compresses the tar
with Zstandard. The legacy reader supports gzip and Zstandard inside age envelopes.
Software updates keep their internal cold rollback image in the legacy format to
preserve credentials and compatibility with the previous executable. Zstandard decompression has a maximum window of 8 MiB. The v2
manifest records scope. A full backup's v3 manifest includes one entry per
digital object referenced by the SQLite image. The reader interprets the v1
manifest in historical archives as a full institution backup. A full restore
requires full scope before the service stops.

In the panel, N opens scope and compression options. Full institution and
level 3 are the defaults. Levels 1 and 7 favor speed and compression,
respectively. Database-only includes the manifest and SQLite image.
The service verifies the copy before publication. History
identifies the file and execution phase. The work estimate uses observed
database and WAL sizes. Actual usage also depends on the size of digital
objects and auxiliary files, and the volume chosen for temporary data.
Manifest limits and object recovery are in the
[repository specification](../repository/deposit.md#portable-full-backup-stage-3).

In Create or Export, F2 opens the folder picker on the operator host.
F3 opens the personal folder and F4 opens the managed folder. Use Tab to
move between the list, path, and action. Confirming export creates the
specified folder when necessary. The service writes to the managed folder.
Export to the chosen destination uses the operator's identity and never
overwrites an existing file.

### Taking the copy to your computer

In Backups, Transfer starts with the most recent managed copy that the
catalog identifies as verified at creation. Enter the SSH user and address
or alias you use on your computer. The panel shows the SCP command for
OpenSSH 9 or later and requests a clipboard copy only after an explicit
action. The destination is the current folder on your computer, which must
be empty. On a local desktop, Open folder uses the file manager. For a historical .age archive, keep the recovery key separately.
