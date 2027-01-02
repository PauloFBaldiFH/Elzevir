# Cloud connections and plans — P9/P10

Connections belong to an institution, have random IDs, and each get a private
rclone file. They neither import nor overwrite the user's global configuration.
The provider list and forms come from the verified executable's
`config providers` and `config update --all --non-interactive`
state machine. Sensitive fields are masked. Full state and tokens stay in
private files. Dynamic help is omitted because authorization commands may
contain secrets. Optional questions accept the default.

Replies use the subprocess's private environment
(`RCLONE_STATE`/`RCLONE_RESULT`). The server clears inherited rclone
variables and sets NOTICE to allow the authorization address without enabling
debug. It never uses arguments or a shell for replies. Passwords for
`IsPassword` options are obscured through stdin before replying, as in
the native configurator. Obscure still requires private permissions and
backup age encryption. OAuth uses rclone's local callback. The panel shows
only the local `/auth` link on port 53682. Received tokens stay out of
history. Interrupted flows keep the state needed to retry a reply.

Crypt is a separate managed connection using the `crypt` provider and
a reference to a ready connection. Secrets use the same form. A test sends a
fictional file with a random name to a specific subdirectory and removes
only its own test file after verifying the upload. It never uses sync or purge.

Plans specify an ID, a ready connection, a relative subdirectory without
traversal, retention from 1 to 365, a daily time, and an IANA time zone.
Disabled schedules do not run. The worker creates an encrypted snapshot,
sends it with copyto, and verifies it with check (streaming the download if
needed). Only then does it record the remote artifact as complete and apply
retention to IDs belonging to the plan. Remote failure keeps the local copy
and records no success in history. Unrecognized remote files are ineligible
for retention. A plan runs at most once per calendar date, even after a
clock or time zone change or restart.

Configuration and transfers run only under the restricted server account.
The elevated client installs the executable and sends requests over IPC.
It never runs rclone against daemon-writable configuration. IPC allows
frames up to 32 KiB and responses up to 64 KiB. Private replies stay in a
0600 file until the job starts, are consumed before execution, and never
enter history. An interruption discards pending inputs and asks for a new reply.
## Inherited environment on Windows

Inherited rclone variable cleanup treats the RCLONE_ prefix as case-insensitive
because Windows environment names are case-insensitive. Mixed-case debug or
configuration flags therefore cannot bypass cleanup.

Discovery accepts compound technical names such as `google cloud storage`
when listed by the rclone binary. A name is at most 64 bytes and each word
contains only lowercase ASCII letters, numbers, and underscores. One space
separates each word. Configuration sends the name as a single executable
argument. Option names still use stricter validation.

When a manual WebDAV upload loses its acknowledgement, the worker can still
confirm delivery by reading the object from the same destination and matching
its SHA-256. During that check it sends no second upload. A missing, unreadable
or mismatched object leaves the copy unconfirmed.

Before a manual WebDAV send or retry, show the selected filename and folder.
For a Zstandard archive, warn that anyone with access to the folder could
read the unencrypted backup. Keep the destination verification guidance
visible at 80×24. Do not label historical age files as unencrypted. If a
panel refresh changes the selected format, require a fresh review.

For the initial setup in Backup, Cloud, the limited worker checks the folder
over HTTPS before publishing the account and private credential. It refuses to
replace existing settings. A successful read check enables manual use only.
Daily copies require separate confirmation and uploads require digest verification.

## Remote folder: Google Drive, an S3 bucket or WebDAV

An institution has one remote folder for its copies. It is a folder in a
person's Google Drive ([below](#google-drive)), a WebDAV folder or a bucket of an S3-compatible service, such as Cloudflare R2, Backblaze B2,
Amazon S3 or a MinIO or Garage server of its own. The first setup asks for the
service and then only for its fields. Everything after that is the same for
all: manual and daily sends, the objects below, verification, receipts,
recovery and history. No provider is required and none is a default.

An S3 folder needs the HTTPS address, the bucket and the two parts of an
access key. `bucket/folder` keeps the copies in a folder of the bucket. The
address is accepted with the bucket at its end, as R2 shows it. The region is
optional: R2 signs with `auto`, an address like `s3.<region>.<service>` names
it, and otherwise it is `us-east-1`. The key is stored like the WebDAV
password, never in the settings, and Elzevir reads no key from the
environment, from files of other programs or from a cloud machine.

Setup lists the folder once and writes nothing. A bucket that does not exist
and a refused key are told apart. The key needs permission to list, read and
write objects in that bucket, and nothing else; Elzevir never deletes there.
A permission to read without one to write is found only at the first copy.

An object is created with `If-None-Match: *`, so a copy never replaces an
object that another writer created. A service that does not know the condition
gets the same object without it, after a second look shows that the name is
still free. The name is the digest of the content, and the copy is read back
before it is confirmed.

The daily authorization, the receipts and the recovery belong to one account,
bucket and folder. Changing the region does not change the folder.

`elzevir storage configure --bucket <BUCKET[/FOLDER]> [--region <REGION>]` does
the same from the command line, with the access key ID in `--username` and the
secret asked privately. The command line and the panel try the folder before they
save, so a wrong key, folder or address is refused there and nothing is saved.
The refusal of access also names the date and time of the computer, because S3
refuses a request signed with a wrong clock. `e2e/s3-garage.py` checks the command line and the
panel against a real S3 server on the same computer. No external service was
used: check a provider with fictional data before relying on it.

The rules below that name WebDAV hold for every service, unless they mention
PROPFIND.

### The Cloud page

Backup, Cloud is the one place for the copy outside this computer. It starts
with what is built in and needs no other program.

- **Nothing connected.** The page says in one sentence why a copy elsewhere
  matters and offers Google Drive, Nextcloud or WebDAV, and an S3 service, each
  with what it asks for. A choice opens the form of that service. With the
  server stopped the choices are disabled and the page says to start it.
- **Connected.** The page shows the folder, whether every automatic backup goes
  there, the last send with its date and outcome, and how many copies have a
  receipt. The commands send the latest backup, turn automatic sending on or
  off, look for backups in the folder and change the folder. When sending is
  on but no backup schedule exists, the page says that nothing is sent by
  itself and offers the schedule.
- **Other services.** OneDrive, Dropbox and the rest go through `rclone`, an
  optional program. They have their own page behind one button, which says how
  many plans exist there. `Esc` returns from it to Cloud.

Schedules keeps the command that pauses or resumes the daily copy of a folder
already connected. Without a folder it leads to Cloud.

### Google Drive

A person opens a link, allows Elzevir in their own Google account, and the
backups go to a folder named `Elzevir` in that account's Drive. Files go
straight from the library's computer to Google, by OpenDAL, inside the
executable: nothing else is installed. No account of the project or of its
author takes part ([ADR 0031](../../adr/0031-google-drive-by-link.md)).

Google asks every program for a code of its own. The person generates it once,
in their account, in what Google calls the
[personal mode](https://support.google.com/cloud/answer/15544987): one page, no
review by Google, and only that account can use it.

1. The form has one question besides the service: whether the daily backups
   also go there. "Also send to Drive" comes marked, because the link asks for
   exactly that. The choice becomes valid only when the authorization ends well.
   Without a daily schedule, the result says that the schedule is still missing.
2. A window shows the page that generates the code and asks for its two parts,
   the client ID and the secret. The content of the file that Google offers
   fills both. The secret is masked. When the folder in use is already a Google
   Drive, both can stay blank and the saved code is used.
3. The worker opens an address on `127.0.0.1`, on a port that the system
   chooses, and publishes the link that authorizes. The panel shows the whole
   link in a window, with a button to copy it and, where there is a desktop, one
   to open it. The window opens again if the operator leaves Backup and returns.
4. With the browser on the same computer, the answer arrives by itself and the
   browser says so in the person's language. With the browser on another
   computer, the last page does not open there. The person copies its address
   and pastes it in the window. Line breaks inside the address are ignored.
5. The page of step 2 asks Google to turn on the services of the account for that
   code. If Google Drive is still off after the authorization, a window shows
   the page that turns it on. Elzevir looks again every five seconds and goes on
   by itself.

All of steps 3 to 5 has ten minutes, and the link accepts one answer. `Esc` or
Cancel ends the wait. A refusal, an expired link, a code that Google does not
recognize and a permission that the person left unmarked each keep nothing and
change nothing.

Only an answer with the secret of that link is taken, so another program or
page that finds the address cannot deliver an account of its own. The exchange
uses PKCE. The code, the tokens and the pasted address never go to a log, to a
command line or to the panel's history. The code and the lasting permission are
stored like the WebDAV password: a private file, outside the backups. The
settings hold only the ID, which is not secret.

The permission asked for is `drive.file`: Elzevir sees only what it created
and cannot see the person's other files. Elzevir never deletes copies there. The
free 15 GB of an account can fill up, so a full account has its own message and
automatic attempts stop until the next backup. A permission withdrawn in the
Google account appears as a refused access.

"Change remote folder", in Backup, Cloud, takes the place of the folder in use
with any of the three services, and is also how to authorize Google again. The
folder in use stays until the new one is accepted. Copies already sent stay
where they are, with their receipts, and are only recovered while their folder
is the one in use. Google shows to a code only the files that the same code
created, so a new code is another folder, even in the same account.

Drive has no condition that creates a file only when its name is free. Objects
are named by the digest of their content, so two writers can at worst leave two
equal files.

`elzevir storage google --key-file <FILE> [--copy-daily-backups]` does the same
from the command line, with the file that Google offers. Without the file, the
saved code authorizes again. `e2e/google-drive.py` checks the command line and
the panel with a server that stands for Google. The real Google was not used.

### Backups of another computer

The names of the objects are digests, which say nothing to a computer that did
not send them. So each send of a backup also writes a small label beside it:

`elzevir-copy-v1.<UTC time>.<backup ID>.<zst or age>.<sha256>.txt`

The name holds everything that a recovery needs. Listing the folder is enough,
and Elzevir opens no file to learn what it is. The text inside tells a person
which files belong to that backup, and holds neither the library's name nor any
of its data. The label is written after the backup is verified and has its
receipt. A label that fails does not undo the send: the next send writes it,
together with those of the copies that an earlier version sent from this
computer.

"Look in the remote folder", in Backup, Restore, lists the folder in use and
keeps a receipt of each backup that this computer did not know, up to the 100
newest. The same look happens once when a folder is authorized. Then recovery
works as for a copy sent from here, the check of the digest included. A receipt
already here is never replaced, and a name that does not fit the form above is
ignored. The look downloads and changes nothing in the folder. Copies that an
earlier version sent, and that no computer labelled since, cannot be
identified: the panel says that it found no backup.

On a new computer: create a library, authorize the same account and folder,
recover the backup to a folder of the computer, stop the service and restore
it. Google Drive needs the same client ID, because Google shows to a code only
the files that it created. The person finds the ID in the same page of their
account, where [a new secret can be added to it](https://support.google.com/cloud/answer/15549257):
Google shows each secret only once. When a look in a Google Drive finds nothing,
the panel says so. A restore leaves the remote
folder without its password or permission, so authorize it again afterwards;
until then a send or a recovery says that the access was refused.

`elzevir storage find` does the same from the command line and lists the date
and the ID of each backup, for `elzevir storage recover`.

OpenDAL copies up to 8 MiB retain their original SHA-256 object name.
Larger files up to 8 GiB use ordered 8 MiB objects named
`<sha256>.v1.<zero-based index>`. After reading the parts back in order and
matching the full SHA-256, the sender publishes and checks `<sha256>.parts-v1`
containing the decimal byte count. A retry of the same file reads existing
parts and sends only missing ones. A partial transfer can leave parts on the
server. Recovery checks the count and the complete digest before publishing
the local file. Existing daily authorizations keep their 8 MiB limit until the
operator pauses and enables WebDAV again. Remote cleanup remains manual.

**Time.** Each request has one minute, and one more second for each 16 KiB that
it sends: an 8 MiB part has almost ten minutes, enough for a line of 0.15
megabit a second. A download ends after one minute without a byte. What takes
longer is "the connection is too slow or stopped": nothing is sent a second time
then, and the next send goes on from the parts that are there.

**What a failure says.** An account or a server without space (WebDAV 507, S3
`QuotaExceeded`, Google Drive) says that it is full. A part that is not there
right after it was sent says that the copy could not be confirmed, never that
the folder is missing. An object that is there with other contents, such as a
part that a fallen line left cut, stops the send and names the object: the
person deletes it in the remote folder and sends again. The panel has the name
until the server restarts; a new send finds it again. Nothing deletes or
writes over it by itself.

When the recovered path does not fit on one line, the panel prioritizes the
result and the archive filename, including its extension.
The recovery form stays on the selected receipt across refreshes. A change
of account or folder, a missing receipt or an unavailable or busy worker
prevents submission. Only the selected copy can offer a retry or open its
recovered file for validation. A missing file, directory or link cannot
stand in for that file. Validation rejects a different archive ID at the
recovered path before offering a restore review. Compact validation forms
keep the end of long archive names visible. Local path and write failures
direct the operator to the destination folder, independently of remote
access failures. A recovery outcome takes precedence over submission feedback.
Upload preparation uses an anonymous temporary file so termination during
a transfer does not strand an extra archive in the institution directory.

The worker records manual and scheduled WebDAV sends by archive ID and
destination fingerprint. The panel shows the last accepted attempt for that
archive and account/folder, independently of local verification and folder
exports. A completed send needs a matching receipt to show confirmation.
An older receipt never clears a newer interruption or failure. History opens
the retained archive for review. A retry is a new explicit manual send and
must recheck the archive, current destination and worker availability. It
never changes daily authorization or sends to a replacement destination.

WebDAV download history retains the archive ID and destination fingerprint.
The local output folder stays in the private request and is discarded on
interruption. Restart never repeats a download. History opens the matching
receipt for review, even without a managed local copy. The most recently
accepted attempt determines the guidance. A new panel asks for a folder
before retrying and never infers a local file from a completed job.
For each download with a matching receipt, distinguish insufficient space,
an unavailable folder, a write failure and an existing file in the history
row. Use that job's own outcome, even after a newer attempt for the same
archive. Without a matching observation keep the generic job state.
An earlier account, a missing receipt or a generic legacy cloud job grants
no recovery action.

The WebDAV recovery uses the panel's explorer (F2) to select an existing
directory on the panel host, starting from the current draft if present. The
operator can create a folder there by naming it. The recovery itself creates
none. The rules for reading, pasting and leaving are in
[operations-panel.md](operations-panel.md), "Choosing a folder or a file".

Choosing a folder returns to review without starting a transfer or creating
a directory. The worker still checks the receipt, destination and output
file when the operator confirms. A successful listing does not guarantee
write access. The separate export flow can still create a missing folder.

On Linux where the filesystem and process support publishing an unnamed
file, a killed worker leaves no partial download. On Windows, receive into
an exclusive delete-on-close file in the chosen directory. Terminating the
worker closes its handle. After verifying the transfer, copy locally in
bounded blocks and check the digest again before publication. Allow space
for two copies during this step. Termination during local publication or
during a portable fallback on other systems can leave a unique
`.elzevir-download-*.partial` file. A power loss or disconnected volume
has no cleanup guarantee. Never sweep a directory, reuse a partial or
replace an existing entry. Only a verified, synchronized file may appear
under the requested name.

A full local volume or exhausted quota during recovery has a distinct
`destination_full` result. The panel offers a different folder or freeing
space, including when reopening the receipt after a restart. Do not store
the local path, byte count or system error in history. Permission failures
keep the existing `destination_unwritable` result.

For multipart recovery, validate the length marker before using it to
check the free space available to the worker in the destination folder.
If known space cannot hold one archive (two on Windows), report
`destination_full` before requesting the first part. Before each subsequent part, recheck
the destination and space for the remaining bytes plus the full Windows
publication copy. If the selected directory changes on Unix or resolves
elsewhere on Windows, stop with `destination_unavailable` before the next
request. Keep the publication checks after the final part. A failed space query
alone must not block recovery. Show the space requirement in the folder
form in both languages, including at 80×24.

Before creating the Windows publication copy, compare the verified file
length with the remaining available space again. During this local copy,
recheck the resolved folder and space for the unwritten bytes after each
8 MiB if more data remains. Stop on a changed destination or known
shortfall. Unknown capacity alone does not prevent publication. These
checks reserve no space. A later write or flush can still fail. Cancellation
drops the unpublished file. After forced termination during the copy,
a retry must leave even a recognizable partial untouched.

Before publishing an unnamed Linux download, check that the requested
folder still refers to the open directory. On Windows, recheck the
resolved destination before the local copy and before the final move.
If the destination disappears or changes during these checks, report
`destination_unavailable` and require an explicit retry. A disconnected
device is a local destination failure. For a named staging file, including
the Windows publication copy, check that the temporary name still identifies
the open file before the final move and before cleanup. If identity cannot
be established, leave the entry untouched and refuse publication with
`destination_unavailable`. Cancellation and failed writes must also leave
a replacement untouched. These checks do not lock the directory against
changes between a check and a filesystem operation.

If the final name was created but the directory could not be synchronized
or the selected path could no longer be confirmed,
report `publication_uncertain` as a failure. The file may be present. Leave
it untouched and ask the operator to check the folder before retrying.
Never enable the completed-download action for this result. After an
interruption, warn that a `.partial` is not a backup. Show the same guidance
in the requesting panel and when revisiting the receipt from history.

### Concurrent WebDAV writers

A missing object during discovery can appear before the write. Send
`If-None-Match: *` on every WebDAV PUT, including each part and the length
marker. The server must honor conditional creation. Never retry with an
unconditional write. On HTTP 412, read back the winning object through the
same verification path used after a lost acknowledgement. Only matching
content can lead to a receipt. A conflict must leave the other writer's
object untouched. This does not lock a folder against unrelated clients
or protect against a server that ignores the precondition.
