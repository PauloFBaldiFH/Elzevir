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
| Service starts after an elevated restore without manual permission changes | not stated in the report | yes: straight to `Running` |
| `previous-copies`, `remove-previous-copy` refused without `--confirm-removal`, removal with it | yes | yes |
| `operations.previous_copy_removed` in `audit_log` | yes (SQLite query) | not queried |
| `recover-restore` refused without `--confirm-restore` | yes | yes |

Times are for databases of about 2 MB; they say the restore adds no
noticeable wait at that size, not what it costs on a production database.

**Maximum loss.** What was recorded after the backup was made: the restore
said so (`replaced_database_written_after_the_backup`), and that data stays
only in the previous copy until its retention ends.

## Not yet rehearsed

The item stays open until these are run on Paulo's machine:

1. **Forced interruption.** With a 2 MB database the restore ended before
   `kill -9` took effect, so `recover-restore` after a real interruption was
   not observed. It needs a database large enough to interrupt (thousands of
   records). The recovery itself is covered by
   `restore_journal::tests::crash_between_file_moves_is_recoverable_without_an_available_live_database`.
2. **Return to the previous copy** by hand (step 6 of the script).
3. **First desk service after the restore**, with the time from start to
   the first checkout and the hold (step 7; reported as partial).
4. **Debian with this build:** that the service starts after `sudo backup
   restore` without `chown`.
5. **Removal while the service runs** (recorded through the administration
   channel), on either platform.
