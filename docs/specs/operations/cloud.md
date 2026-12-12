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

For initial WebDAV setup in Schedules, the limited worker checks folder metadata
over HTTPS before publishing the account and private credential. It refuses to
replace existing settings. A successful read check enables manual use only.
Daily copies require separate confirmation and uploads require digest verification.
