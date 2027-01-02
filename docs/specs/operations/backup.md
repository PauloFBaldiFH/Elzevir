# Backup, verification, and restore — A5/P8

The backup is a consistent SQLite image obtained by the online API from an
existing read connection. The writable destination connection belongs only to
the new temporary artifact. No second writer opens the live database. The
image is of the moment the copy started, and what is recorded meanwhile does
not make it start again: a backup ends in the same time with the desk in use.
The copy includes the SHA-256 manifest and schema version, operational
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

The key of the AI provider (`ai-key.json`) and the keys of each person
(`ai-keys/`) never enter a package, not even one with secrets or one whose
configuration calls one of them the author table. After a restore an
administrator, and each person who had one, types it again
([assistant.md](../interface/assistant.md), items 2.3 and 2.11). The same holds
for the passwords of the servers records are copied from (`server-passwords/`):
after a restore the list says which servers need theirs
([copy cataloging](../catalog/copy-cataloging.md), item 10c), and for the
secrets of the [institution's login](institutional-login.md) (`sign-in-secrets/`,
item 6) and of the [servers of vendors](../acquisitions/edifact.md) (`edi-secrets/`,
item 92). The key that closes those of the [second factor](second-factor.md)
(`second-factor.key`, item 19) does not go either: after a restore without it
each person enters with a recovery code and turns it on again.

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
the history screen is truncated. `elzevir backup now` registers its copy in
it also when the server is stopped, so the panel lists that copy and the
retention counts it. Unregistered files are left alone. Before the retention
removes anything, it reads the oldest copy that would stay, and when that one
does not open, one more copy stays. Only one backup runs at a time: a second
request says that another copy is running. Cloud
plans and their remote ownership catalog travel inside the backup.
After restore, cloud schedules remain disabled until explicitly reviewed.

During an elevated restore, the administrator must control the data
directory's parent. Staging and originals stay in a private sibling folder
outside the service-writable tree. External configuration keeps its original
in its own directory to support different volumes. Recovery checks a private
copy of the journal before accepting the marker in the data.
`backup recover-restore` on an institution with no interrupted restore
changes nothing and says so ("no interrupted restore to recover"), instead
of reporting a missing file.

## The previous copy

Every restore moves the database, index and settings it replaces into a
private folder beside the institution, `.elzevir-restore-<scope>-<id>`,
together with an independent image of the replaced database. That folder
is the **previous copy** (pt-BR `cópia anterior`). It is the way back if
the restored copy turns out to be the wrong one, and it holds patron data,
so it must not stay without notice or without end (decision D8 of the v7.5
audit, finding J3-02).

1. **The restore says where it is.** The CLI's answer to `backup restore`
   names the copy (`previous_copy`: identity, folder, creation time, the
   end of its retention, size) and says whether the replaced database was
   written after the backup was made
   (`replaced_database_written_after_the_backup`): if so, what changed
   since may remain only in the previous copy. A checkpoint also writes the
   file, so the answer says "may", never "did". The panel's Restore page
   shows the newest previous copy's folder and the date its retention ends.
2. **Retention.** `previous_copy_days` in `operations.toml` (1 to 365,
   default 30) is how long a copy is kept. `elzevir operations policy
   --previous-copy-days N` sets it on a running institution; the panel's
   backup policy form leaves it as it is. A full restore brings the
   backup's own `operations.toml`, so the restored value applies from then.
3. **Applying the retention.** The service account cannot reach the
   copies, which sit in the administrator-controlled parent, so the
   operator's tools apply the retention: each completed restore (CLI,
   panel, managed service) removes the copies past retention, except the
   one it has just made, and `elzevir backup remove-previous-copy
   --expired --confirm-removal` does the same on request. A restore is
   complete whether or not its retention succeeds; the CLI reports a
   failure beside the result (`retention_error`), and the panel keeps
   listing the copies.
4. **Listing.** `elzevir backup previous-copies --data-dir DIR` lists every
   previous copy of the institution, oldest first, with its folder,
   creation time, end of retention, whether it has expired, and size. The
   panel's Restore page shows how many copies are past retention, with
   "Delete old copies". It asks first, says that the library and its
   backups stay, and then does what `remove-previous-copy --expired
   --confirm-removal` does, with the same refusals and the same record.
   Without administrator rights where they are needed, nothing is deleted
   and the panel says to reopen it as administrator. A folder without a restore journal, such as an update's
   cold backup, is not a previous copy and is neither listed nor removed.
5. **Removal is explicit and recorded.** `elzevir backup
   remove-previous-copy --data-dir DIR --id ID --confirm-removal` removes one
   copy, with the original server configuration saved beside that
   configuration. Without `--confirm-removal` it refuses and says the
   removal cannot be undone. It refuses while a restore is pending, since
   recovering it reads those files, and refuses an unknown identity. Each
   removal, explicit or by retention, is written to the institution's audit
   log as `operations.previous_copy_removed`, with the copy's identity,
   creation time, size and cause (`confirmed`, or `retention` with its
   days), and no patron data. While the institution is stopped the
   operator's tool writes through the database's writer; while it runs,
   the server records it through the administration channel. Where the
   removal will be recorded is settled before any file goes, so an
   institution that is starting or stopping refuses with nothing removed.
6. **Putting a copy back.** `elzevir backup restore-previous-copy
   --data-dir DIR --id ID --confirm-restore` puts the copy's database,
   its sidecars, index and server configuration back in place of a stopped
   institution, so the way back needs no hand-moved files. In order:
   - It refuses without `--confirm-restore`; `--dry-run` instead checks the
     copy and lists what would be put back and where the current state
     would be saved, changing nothing.
   - The copy's independent database image (`database.sqlite`) must pass
     its integrity check, and the copy must still hold the replaced
     database; otherwise it refuses with nothing changed.
   - A full backup of the current state, which may hold work done since the
     restore, is written into the copy's folder
     (`replaced-state-<id>.elzevir.zst`), private to the operator and kept
     and removed with the copy.
   - The swap uses the copy's own restore journal and the same marker as an
     interrupted restore, under the institution lock, so an interruption is
     finished by `recover-restore`. The files put back keep their own
     owner and permissions.
   - The copy then notes that it was put back (`put_back` in
     `previous-copies`); asking again answers `already_put_back` and
     changes nothing.
   - The return is written to the audit log of the database put back as
     `operations.previous_copy_put_back`, with the copy's identity, its
     creation time and the path of the saved current state. If that record
     fails, the answer says so (`record_error`); the files are back either
     way.
7. **Leftovers of an interrupted restore.** A restore stages the archive's
   files in a private folder and makes its previous copy's folder before it
   writes its journal. A restore killed in between, or before it deletes its
   staging folder, leaves them behind, and they may hold a copy of the
   database. `previous-copies` lists them under `leftovers`, and `elzevir
   backup remove-leftovers --data-dir DIR (--dry-run | --confirm-removal)`
   removes them:
   - A leftover is one of: a staging folder named
     `.elzevir-stage-<institution>-…`, beside the institution or beside its
     server configuration (`--config`, default `server.toml` in the data
     folder); a previous copy's folder without a journal, whose restore
     stopped before moving anything; or a `.tmp…` folder holding only names
     a restore stages, which versions before the prefix left.
   - `--dry-run` lists what would be removed and what would be kept, with
     the reason, removing nothing. Without either flag the command refuses.
   - A folder holding `original-*` files is kept unless
     `--including-originals` is given. A `.tmp…` folder is not tied to the
     institution by its name, so it is removed only when named with
     `--also NAME`.
   - The institution must be stopped: its lock is what tells a killed
     restore's staging folder from a running one's. It refuses while a
     restore is pending. The institution's own directory, the previous
     copies that have their journal and any other folder are never touched.
   - The removal is written to the audit log as
     `operations.restore_leftovers_removed`, with the folder names and
     their size and no patron data. The database is opened before the
     first folder goes, so an institution that cannot record refuses with
     nothing removed.

## A backup cut short

A power cut or a killed server in the middle of a backup leaves behind the
files it was working with, which may be as large as the database and hold a
copy of it. They are made in the data folder with the name `.elzevir-backup-…`.
When the server starts, holding the lock of the library, no backup can be
running, so whatever has that name is left over and is removed. So are:

- a folder `.tmp…` of an older version, only when it holds `database.sqlite`
  and nothing that a backup does not put there;
- an unfinished archive in `backups/`, by the same name;
- a folder `.tmp…` in `cloud-downloads/` that holds only `elzevir-…` files.

A link is never followed, and a finished backup is never touched. The log says
how many went and their size (`backup.leftovers_removed`), or that some could
not be removed (`backup.leftovers_kept`).

## Run by the administrator

On Linux the service runs with an account of its own. An administrator who runs
`serve` or `backup now` on that library (`sudo elzevir …`) used to leave files
that the service could not open afterwards, and it did not start. When the data
folder and its database belong to one account and the command runs as root:

- `serve` goes on as the owner of the library, and keeps only what it needs to
  use a port below 1024 and to read its configuration;
- `backup now` does the same when the server is stopped. With the server on,
  the server itself makes the backup, as before;
- what an earlier command left as root's, among the names Elzevir writes in
  that folder, is given back to the owner. A link, a file with a second name
  and a name Elzevir does not write stay as they are.

Nothing changes for whoever runs Elzevir with one account only, and on Windows.

## Opening a backup from the file manager

`elzevir open <FILE>` opens the panel with the file already in the restore
form. It does not check the file, restore it, or start or stop the server: the
operator still asks for the check, reads the review and confirms. On a computer
without a library, the same form leads to the restore on a new installation. It
uses the default library of the account, like `elzevir start`.

The ending is `.elzevir.zst`, and `.zst` alone belongs to other programs, so
Elzevir never becomes the program of `.zst`.

- **Linux:** `elzevir desktop install` declares the file type
  `application/x-elzevir-backup` for the whole ending, with its own icon, and a
  hidden launcher that opens it. A double click opens the backup in Elzevir.
  Other `.zst` files keep their type, icon and program.
  The desktop learns of the launcher from `update-desktop-database` (package
  `desktop-file-utils`, present on common desktops); without it the type and the
  icon appear, and the operator chooses the program.
- **Windows:** the system knows a file only by its last extension, so an icon
  or a double click for `.elzevir.zst` alone is not possible without taking
  `.zst` from other programs. `elzevir desktop install`, which `install.ps1`
  runs, adds the command "Open in Elzevir" to the right-click menu, for this
  account only, under `SystemFileAssociations\.zst`. The condition
  `System.FileName:~>".elzevir.zst"` in `AppliesTo` hides it on every other
  file. On Windows 11 the command is under "Show more options".

`elzevir desktop remove` deletes only what the installation added. The command
points to the executable that registered it, so an Elzevir moved to another
folder needs `elzevir desktop install` again.

## Choosing the backup in the panel

**Choose backup** opens the list of folders at once. When the operator picks a
`.elzevir.zst` file there, Elzevir checks it without another question, because
the check only reads. A `.age` file of an earlier version still asks for its
key. Leaving the list without a file closes the form. A file that arrives by
another way (the file manager, a finished download) waits in the form for the
button Check backup.

The review names what the person can recognize: the library in the backup, when
the backup was made and the file. The name comes from the settings inside the
archive, so a backup of the data alone has none. It speaks of cloud
schedules only when the archive holds cloud connections or schedules. The review also says whether
the file is in this library's list of backups, what goes back to that day, and
that the library is offline meanwhile. A damaged file and an altered file are
refused in plain words, with the advice to try another.

The restore of a personal library needs the server stopped. When it runs, the
review offers **Stop the server** and stays on the same page: the stop keeps its
own confirmation, the same backup is checked again by itself, and the review
returns with the choice between Back and Restore. Nothing is restored by the
stop. When the restore ends, the page offers **Start the server**. A stop that
is canceled or that fails, or one asked in Service, checks nothing.

## When the library's database is damaged or missing

A good backup is worth most when the current database cannot be read. The
restore needs nothing from it.

1. **What the restore accepts.** A database that is damaged, empty, missing,
   or of a newer version than the program. It keeps the independent image of
   "The previous copy" only when this program can read the database. When it
   cannot, the replaced files go to the previous copy as they are
   (`original-elzevir.db` and its `-wal` and `-shm`), and the restore goes on.
   The CLI's answer then has `replaced_database_readable: false`.
2. **What it still refuses.** A database that this program can read and whose
   image could not be written, for example on a full disk: nothing is
   replaced. A link in the place of the database. A running server.
3. **The previous copy of an unreadable database** is listed, kept and removed
   like the others, but `restore-previous-copy` refuses it, says why, and
   names its folder.
4. **The key.** A backup of the older encrypted format (`.age`) uses the
   `backup.key` of the library's folder when `--recovery-key` is not given.
5. **In the panel.** A personal installation whose database is missing, empty
   or cannot be read opens the installation page, which says so and offers
   **I have a backup** and the Backup section, with the same steps as "Restore
   on a new installation". It restores over the library in its own folder and
   keeps the replaced files, as above.
6. **After a power cut** the changes already confirmed can still be in the
   database's own journal (`-wal`). That is not damage: the panel starts the
   server as usual, and the start applies them.

Step by step, for whoever looks after the computer:
[operations manual](../../operations.md#when-the-database-is-damaged-or-missing).

## Restore on a new installation

A computer without a library can start from a backup. The panel offers it on
the first screen and in the Backup tab, for a personal destination that is
absent or empty. A library that exists and lost its database is the section
above. The command line keeps its own path: `elzevir init` and then
`elzevir backup restore`.

1. The operator chooses the file. The picker shows the computer's folders. It
   does not offer the library's backup folder or the cloud, which do not exist
   yet. For a backup in the cloud, the screen says to create a library and
   connect the remote folder first
   ([cloud.md](cloud.md#backups-of-another-computer)).
2. Elzevir checks the whole archive, as every restore does, and shows the
   library in it, its date, the file and its scope. Choosing a file never starts a restore: the answer
   starts on Back, and the operator has to choose Restore and confirm.
3. After the confirmation the archive is checked again. A file that changed
   since the review is refused.
4. The library is prepared in a private staging folder beside the
   destination. The destination receives its name in one step at the end, and
   only an absent or empty folder is replaced. A refusal, a full disk or an
   interruption leaves no half library, and the operator can try again.
5. The panel says that the library was restored and offers to start the service.
   People sign in with the accounts and passwords of the backup.

What the new library uses:

| | Full backup | Database only |
| --- | --- | --- |
| Data and accounts | From the backup | From the backup |
| Name and settings | From the backup | Name "Restored library" and the default settings |
| Data folder | The one of this computer | The one of this computer |
| Address | From the backup. When it belongs to another computer, the default address of this one with the same port | The default |

While the restore runs, Q, Esc and the other commands wait. Ctrl+C still leaves.
A staging folder that an interruption leaves behind holds a copy of the
library's data. Elzevir does not delete it by itself: once the library exists,
`elzevir backup remove-leftovers` lists it and removes it on request.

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

The change of owner needs administrator rights, and without them it fails
only after the DACL has closed the new folder to whoever made it. So on
Windows `backup restore`, `recover-restore`, `restore-previous-copy`,
`remove-previous-copy` and `remove-leftovers`, and Restore in the panel,
first decide who keeps the private folders, before the archive is read or any
folder is made:

- **With administrator rights**, Administrators, as above.
- **Without them, in a personal installation**, the account that runs the
  command (Paulo, 2026-12-21). The folders remove inheritance and grant full
  control to SYSTEM, Administrators and the folder's owner (OWNER RIGHTS,
  `S-1-3-4`), and the owner does not change. Other ordinary accounts of the
  computer cannot read them. What runs under the same account can, and that
  account already reads the institution's database. The replaced server
  configuration takes the permissions of its folder.
- **Without them, in an institution that runs as a Windows service**, the
  command refuses. An institution counts as run by a service when this
  executable has an installation binding, or when the data folder grants a
  service account (`S-1-5-80-…`, SERVICE, LOCAL SERVICE or NETWORK SERVICE).
  When the grants cannot be read, it refuses too.

A folder that an elevated restore made stays closed to ordinary accounts. So
the commands that read or remove what earlier restores left also refuse
without administrator rights when Windows denies them such a folder of this
institution: `restore-previous-copy` and `remove-previous-copy` look at the
copy they were given, and the others at every copy and staging folder.

The refusal says that nothing was changed, why the rights are needed and how
to open an elevated PowerShell; the panel says to reopen Elzevir as
administrator. On Linux an ordinary account restores the institution it owns.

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

Windows keeps a moved file's own DACL, so a restored file staged in an
operator folder would stay closed to the service account once moved into
place. After each move, restore gives the file the access it must have
there: the server configuration, which lives outside the institution
folder with its own read grant, receives the grants of the file it replaces
(`icacls /save` before the swap, `/restore` after); every other file and
the rebuilt index take what the institution folder hands down
(`icacls /reset`). On Linux, a restored file takes the owner and mode of
the file it replaces, and a file that replaces nothing, such as the rebuilt
search index, takes the owner of the institution's database, never the
owner of the folder: an administrator may own the folder while the service
account owns what is in it.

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
respectively. [Measured](../../performance/backup-compression.md) sizes, times
and memory support these three levels and a single thread. Database-only includes the manifest and SQLite image.
The service verifies the copy before publication. History
identifies the file and execution phase. The work estimate uses observed
database and WAL sizes. Actual usage also depends on the size of digital
objects and auxiliary files, and the volume chosen for temporary data.
Manifest limits and object recovery are in the
[repository specification](../repository/deposit.md#portable-full-backup-stage-3).

Create and Export open the explorer described in
[operations-panel.md](operations-panel.md), "Choosing a folder or a file". The
service writes to the managed folder. Export to the chosen destination uses the
operator's identity and never overwrites an existing file.

### A password on the copy that leaves the library

The backups the library keeps have no password, so that nobody loses them with
it (decided by Paulo). A copy that leaves the computer is another matter: whoever
finds the pen drive reads the names, documents, contacts and loans of every
patron. So:

1. After the folder is chosen, the panel says that the file holds the data of
   every patron and offers a password, typed twice. Both left empty make a
   copy without one, as before. Nothing is chosen for the person.
2. The password has 8 characters or more. A short one, or two different ones,
   writes nothing.
3. The copy is an [age](https://age-encryption.org/v1) file, closed by the
   password with scrypt at a fixed work of 2^17, and its name ends in
   `.elzevir.zst.age`. The backup of the library is not changed.
4. To restore, the panel recognizes the copy by its content, also with another
   name, and asks for the password. A wrong one restores nothing. Everything
   that is checked in a plain backup is checked in it.
5. Without the password nobody opens the copy, and the panel says so before the
   person confirms. The other backups of the library still open.
6. The password goes to the task that writes or reads the copy in a file that
   only the operator reads and that the task deletes when it starts. It enters
   neither the arguments, the logs nor the history of tasks.
7. On the command line, `elzevir backup export --password` asks for it, and
   `--password-stdin` reads it. `backup verify` and `backup restore` ask when
   the file has one.
8. A copy that asks for more than 2^20 of work is refused, so that a forged file
   does not exhaust the computer. A backup of the older `.age` format is already
   closed by the key of the library and takes no password.

A copy sent to a cloud folder has no password: the daily backup runs with nobody
there to type one. The computer itself is best protected with the encryption of
its disk (BitLocker on Windows, FileVault on macOS, LUKS on Linux).

### Taking the copy to your computer

In Backups, Transfer starts with the most recent managed copy that the
catalog identifies as verified at creation. Enter the SSH user and address
or alias you use on your computer. The panel shows the SCP command for
OpenSSH 9 or later and requests a clipboard copy only after an explicit
action. The destination is the current folder on your computer, which must
be empty. On a local desktop, Open folder uses the file manager. For a historical .age archive, keep the recovery key separately.
