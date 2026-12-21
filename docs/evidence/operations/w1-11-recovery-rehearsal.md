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
| 3 | 2026-12-21 | `dev-build` from `main` `2e2b711` (`0.1.0-alpha.5`, includes #1377 and #1384; `elzevir.exe` SHA-256 `eba2fe21…66c0`); the first steps with `38dc3b0`, see below | Windows 11, elevated PowerShell, isolated copy |

Run 1 used a build older than the previous-copy commands, so its value is
the defects it found; runs 2 and 3 are the rehearsal of record. Run 3
covers what run 2 left open, on a larger database.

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

## Findings of run 2, and what followed

- **Returning to the previous copy was manual.** The copy holds
  `original-elzevir.db`, `original-index`, `database.sqlite` and
  `journal.json`; going back meant moving files by hand and knowing which
  is which, and clearing the data folder with `rm -rf "$DATA"/*` misses its
  hidden files. Fixed by #1377: `backup restore-previous-copy` (integrity
  check, current state saved first, journal, idempotent, audited).
- **Interrupted attempts left folders.** After `kill -9`, a `.tmp*`
  folder (the operator-private staging folder) and an
  `.elzevir-restore-*` folder stayed in the parent of the data folder.
  Fixed by #1384: `previous-copies` lists them as `leftovers` and `backup
  remove-leftovers` removes them after `--dry-run` or `--confirm-removal`;
  staging folders now carry the institution's prefix.

## Run 3: results (Windows 11, database of 264 MB)

| Step | Result |
|---|---|
| Backup (`snapshot-zst`) | completed (`908dd205c10ac2d52bd73111d4380f35`) |
| Full restore, uninterrupted | 10,483.8 ms |
| Forced interruption in the middle of the swap | `Stop-Process -Force` about 5.2 s into a second restore; `recover-restore --confirm-restore` completed |
| `previous-copies` | two copies listed (587,763,190 and 279,298,310 bytes), retention 30 days |
| `remove-previous-copy --id … --confirm-removal` | `{"removed":["d5b1e2a2…5166"]}` |
| Service start, catalog | served at the local address, catalog opened normally |
| First desk service: service start to a checkout of an Item on hold for the patron, in the browser | 232.5 s (stopwatch, including the operator's sign-in and navigation) |
| `remove-leftovers --dry-run`, then `--confirm-removal` | `would_remove: []`, then `nothing_to_remove` |
| `restore-previous-copy --dry-run` | `integrity: "ok"`, would put back `elzevir.db`, `elzevir.db-wal`, `elzevir.db-shm`, `index` |
| `restore-previous-copy --confirm-restore` | `put_back`, current state saved as `replaced-state-6621b81c….elzevir.zst`; service started and the catalog opened |
| `audit_log` rows on Windows | not queried (no `sqlite3` on the host); the Debian run showed the removal row, and the put-back and leftover rows are covered by unit tests |

**Reading the 232.5 s.** The card asks for measured times, not a
threshold, so the time is recorded, not judged. It is a stopwatch time
that includes the operator's sign-in, finding the patron and the Item, and
the checkout; the split between service start and the person's steps was
not measured on Windows. The service did not rebuild the search index at
start: the restore rebuilds it before it returns (part of its 10.5 s),
and on Debian the service answered its first HTTP 200 1,546 ms after
start. A later run that wants the split should take the first HTTP 200 on
Windows separately.

The steps up to the first desk service ran with the `38dc3b0` executable,
because the new archive had not been downloaded yet; the two new commands
were then run with the `2e2b711` executable, as listed. So the interrupted
restore used an unprefixed staging folder: if it left one, it was empty
(its files had already moved), and `remove-leftovers` does not list an
empty `.tmp…` folder, by design, since nothing ties it to the institution.

## Status

Every step of the item has run on Paulo's machine: backup, simulated loss,
restore with the previous copy named, forced interruption and recovery,
removal and return with confirmation, and the first desk service. `W1-11`
closes at **N2** (behavior proven by execution, on a real machine).
