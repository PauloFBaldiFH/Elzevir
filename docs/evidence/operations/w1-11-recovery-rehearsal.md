# W1-11 recovery rehearsal record

Item `W1-11` of evolution wave 1: the journey "back up, lose, restore,
serve again" rehearsed as a native service on Paulo's machine, with
measured times, and the restore saying where the previous copy is
(decision D8). The script is the one given in pull request #1332. This
record holds only what Paulo reported; no patron data was used (test
institutions with fictional records).

## Runs

| Run | Date | Build | Platforms |
|---|---|---|---|
| 1 | 2026-12-20 | `0.1.0-alpha.2` (release of 2026-11-19) | Debian on WSL (systemd), Windows 11 (SCM) |
| 2 | 2026-12-20 | `dev-build` from `main` `38dc3b0` (includes #1332 and #1349) | Debian on WSL, Windows 11 |

Run 1 used a build older than the previous-copy commands, so its value is
the defects it found; run 2 is the rehearsal of record.

## Run 1: defects found, fixed in #1349

| Found | Fix |
|---|---|
| After an elevated restore the service did not start on Windows until `icacls` granted the service account access to `data` and `elzevir.toml` | Published files take their folder's access; the configuration keeps the grants of the file it replaces |
| After `sudo backup restore` on Debian the service did not start until `chown -R elzevir data` | Files that replace nothing, such as the rebuilt index, take the owner of the database, not of the folder |
| A failed `service install` left the program binding, and the corrected retry was refused as "another institution" | A failed registration takes back the binding it wrote |
| `backup recover-restore` with nothing pending answered "file unavailable" | It says there is no interrupted restore to recover |

The prerequisites the run needed are in
[service.md](../../specs/operations/service.md), section 1a.

## Run 2: results

| Step | Debian | Windows 11 |
|---|---|---|
| Full backup (`snapshot-zst --full`) | 40 KB archive | 39,479-byte archive |
| Restore by CLI | 130 ms (run 1, twice) | 516 ms, `replaced_database_written_after_the_backup: true` |
| Previous copy named with retention | yes | yes: 3,783,299 bytes, kept 30 days |
| Service starts after an elevated restore without manual permission changes | yes: `sudo backup restore` in 176 ms, service `active (running)`, data still owned by `elzevir` | yes: straight to `Running` |
| `previous-copies`, `remove-previous-copy` refused without `--confirm-removal`, removal with it | yes | yes |
| `operations.previous_copy_removed` in `audit_log` | yes (SQLite query) | not queried (no `sqlite3` on the host) |
| `recover-restore` refused without `--confirm-restore` | yes | yes |
| Removal while the service runs | yes: one copy removed with the service `active`, the other kept | yes: one copy removed with the service `Running` |
| Return to the previous copy by hand | yes: `original-elzevir.db` and `original-index` moved back, service `active` | yes: same files moved back, service `Running`, `server.started` logged without errors |
| Service restart to the first HTTP 200 | 1,546 ms | not measured |

Times are for databases of about 2 MB; they say the restore adds no
noticeable wait at that size, not what it costs on a production database.

**Maximum loss.** What was recorded after the backup was made: the restore
said so (`replaced_database_written_after_the_backup`), and that data stays
only in the previous copy until its retention ends.

## Findings of run 2

- **Returning to the previous copy is manual.** The copy holds
  `original-elzevir.db`, `original-index`, `database.sqlite` and
  `journal.json`; going back means moving files by hand and knowing which
  is which, and clearing the data folder with `rm -rf "$DATA"/*` misses its
  hidden files. A command that puts a previous copy back (stopped
  institution, with its own journal and confirmation) is a candidate
  follow-up; it is not part of `W1-11`.
- **Interrupted attempts leave folders.** After `kill -9`, a `.tmp*`
  folder (the operator-private staging folder) and an
  `.elzevir-restore-*` folder stayed in the parent of the data folder. Nothing removes them. A
  follow-up should let `previous-copies` report such folders and remove
  them on confirmation.

## Not yet rehearsed

The item stays open until these are run on Paulo's machine:

1. **Forced interruption in the middle of the swap.** On Debian, `kill -9`
   50 ms after starting the restore came too late: the restore of a 2 MB
   archive finished in 66 ms, and `recover-restore` answered that there
   was nothing to recover. It needs an archive large enough to interrupt.
   The recovery itself is covered by
   `restore_journal::tests::crash_between_file_moves_is_recoverable_without_an_available_live_database`.
2. **First desk service after the restore**: the time from the service
   start (1,546 ms to the first HTTP 200 on Debian) to a checkout with the
   hold done in the browser.
3. **The `audit_log` row on Windows**: the host has no `sqlite3`; the
   Linux run already showed the row.
