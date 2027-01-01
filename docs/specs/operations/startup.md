# Institution initialization — A2

## 1. Behavior

1. `elzevir init --name "Minha biblioteca"` creates the first administrator (`admin`), the database, index and configuration in the user directory. `--config`, `--data-dir`, `--login`, `--listen` and `--insecure-cookies` select destinations and preferences. With explicit directory, the default configuration file is `elzevir.toml` in the current directory.
2. Explicit destinations require an existing parent directory and a new final path. The default path accepts the empty folder created by the installer. Configuration, existing data and links are preserved in all attempts.
3. The name has 1 to 200 characters after removing spaces at the ends and does not contain controls. The login has 1 to 64 characters ASCII: letters, digits, `_`, `-` or `.`. The name is `[institution].name`; the data folder is saved as absolute path in TOML, using the A1 serializer.
4. The password follows the rule of every new staff password ([staff profiles](staff-profiles.md), item 26b): 8 characters or more, at most 1,024 bytes, and none of those that anybody tries first. In an interactive terminal, it is typed without echo and confirmed. `--password-stdin` reads a line without prompt and takes precedence over `ELZEVIR_STAFF_PASSWORD`; without this flag, the variable is used when present. Without terminal and without these sources, the command fails. The stdin flag is refused in an interactive terminal to not echo the password.
5. Invalid password, different confirmation, invalid paths or non-serializable configuration fail before creating data. There is no password by argument. Passwords and hashes do not appear in messages or in TOML.
6. The administrator has the staff interface permission, every part of the administration permission ([staff profiles](staff-profiles.md), item 43d), and those of cataloging. Its creation goes through the `StaffCommand::Create` command and the writer, with Argon2id and existing audit. Profiles are optional.
7. In Linux, the filesystem type is consulted via `statfs`; only recognized local types are accepted. In macOS, `statfs` requires the local volume mark; in Windows, the destination needs to match a recognized local volume. Network volumes and unknown results are rejected; there is no option to ignore the verification.
8. In Unix, the directory is created with mode 0700 and temporary TOML with 0600. In Windows, permissions are inherited; service-specific ACLs stay for their own step.
9. After creating the administrator, the writer shuts down and confirms the database checkpoint before publishing the TOML. A failure in this step prevents the publication of the configuration. The file is staged in its own directory, synchronized and published without overwriting existing destination, including in a race between processes. On an ordinary failure, cleanup removes only the directory newly created by this run and reports any cleanup failure. Preexisting files are never removed.
10. The operating configuration remains separate from the `DATA_DIR/elzevir.toml` domain file used by the author table. `init` does not save domain configuration or change `--iri-base` from A1.
11. On success, the command reports the configuration path and the loan rule the library starts with ([circulation rules](../circulation/rules.md), items 20 to 24), which every new library gets, with or without a profile. The user can run `elzevir serve --config CAMINHO`. The command installs and starts no services.

## 2. Koha origins

There is no Koha behavior to port. This follows doc 04, §6/§7 and stage A2 of panel analysis provided by Paulo.

## 3. Parity

Free. `rpassword` (Apache-2.0) reads the password without echo. `tempfile`, already used by workspace, publishes the file without overwriting; `toml` also writes the configuration. `rustix` (already transitive; MIT/Apache-2.0) offers safe statfs on Linux/macOS; `sysinfo` (MIT, disk feature) inspects the volumes on Windows.

## 4. Edge cases

- The administrator authenticates with the chosen password and has all three permissions.
- The configuration generated is read by A1 and starts the catalog.
- Repeating initialization or finding a preexisting file, directory, or link preserves contents and password.
- Invalid name, login, password and entry size do not create installation.
- Competing publication of TOML fails without overwriting and undoes new data.
- UTF-8, spaces and quotation marks on the paths are serialized correctly.
- Interactive input hides both password entries; Ctrl+C does not create installation.

## 5. Deviation

None: there is no parity area.

## 6. Out of scope

Installation of system services, existing installation editing and automatic recovery after power loss. The database and TOML in separate destinations are not a single filesystem transaction: if the process is closed abruptly, an incomplete folder may remain, which the next execution preserves and refuses. Volume checking does not identify every storage layer under overlay or folders synchronized in the cloud; do not use NFS/SMB, OneDrive or equivalent for SQLite data.
## Installer port preflight

`init --check-port` checks if the requested address can be bound before requesting the password or creating data. Keeps the port reserved during creation and releases it upon completion. Verification is optional for offline init usages; installers request it at the first installation.

## First use

Standard mode uses `$XDG_DATA_HOME/elzevir` or `~/.local/share/elzevir` on Linux and macOS and `%LOCALAPPDATA%\Elzevir\data` on Windows. The default operating configuration is `server.toml` in this folder. Explicit options continue to meet custom installations.

`init` in terminal prompts for the library name, login, password with confirmation and, if desired, an initial public, school, university, or specialized profile ([library profiles](library-profiles.md)). The profile uses the existing unit commands and circulation policy. The review step shows the loan rule the library starts with ([circulation rules](../circulation/rules.md), items 20 to 24). The material vocabulary continues coming from the official BIBFRAME lists. The installation prepares SQLite and Tantivy before publishing the configuration.

`panel` and `start` open the overview. In the new home folder, the operator starts the wizard in Settings. The explicit command `serve` maintains its own interactive path. In a healthy personal institution, `start` starts the separate process `elzevir background` and opens the panel attached to it. Closing the panel leaves the server running. `elzevir background` starts the default institution server without opening anything and does nothing if it is already running. The server it starts gets `MIMALLOC_PURGE_DELAY=0`, so that memory freed after a burst of requests returns to the operating system at once; a value already present in the environment is kept. At login, the tray program starts the server: on Linux, by the entry in `~/.config/autostart` created by `elzevir desktop install`; on Windows, by the shortcut in the Startup folder to `elzevir-tray.exe`. Installations without this program use the shortcut to `elzevir background`. `elzevir stop` requests shutdown through the local administrative channel.

`elzevir tray` is the tray icon. When opening, it starts the server if it is stopped (even where there is no tray) and shows the state: running, running with problems, stopped, starting, stopping, no response or not yet configured. The menu offers only what the state allows: open the panel (also with a single click), open the catalog and the staff interface in the browser, start or stop the server and close the icon. On Linux it uses the StatusNotifierItem protocol (KDE, XFCE, Cinnamon, MATE, LXQt; GNOME only with the AppIndicator extension). Without tray, the command exits with warning after starting the server. The panel opens via the menu shortcut (`gio launch`), which uses the preferred desktop terminal, or the first recognized terminal found. In the Linux login, the autostart input runs `elzevir tray`. On Windows the icon is in the system tray (Win32, via `tray-icon` and `winit`). Every console application gets a console window on Windows, so login opens `elzevir-tray.exe`: a consoleless program that only starts `elzevir.exe tray` with the hidden console. The panel opens on a new console (in Windows Terminal, when it is the default terminal); catalog and staff open in the default browser. The tray never runs the first-use wizard. If the institution does not exist yet, it shows "not configured" and then shows the server as soon as the panel creates it. The personal update stops the background server before replacing the executable and starts it again afterward, even if the update fails ([personal installation update](distribution.md#personal-installation-update)). On Windows, a running program (the tray, or the panel that requested the update) cannot be replaced, but can be renamed: the update gives it the name `elzevir-previous-` and an identifier, puts the new executable in place and restores the old one on failure. The open tray continues in the old version until the next login. The program replaced by the previous update is deleted during the next one; if it is still in use, the update refuses and asks to close the tray and panel. Versions up to 0.1.0-alpha.5 named it `elzevir.old`, which the next update also deletes. `elzevir` without subcommand equals `elzevir start`, so that daily use does not require remembering commands. If the configured port is occupied, `start` (and the first use) opens in the TUI the "Port in use" warning with the next free port already filled. Enter accepts it. You can type another port (1024 to 65535). The chosen port is tested before closing the notice and recorded in `server.toml`, except when it came from `--listen`, which never rewrites the file. Esc cancels. Without interactive terminal, the error asks for `--listen`. `--lang` selects the language explicitly. Portuguese locales select pt-BR by default.

## Entering the panel

The interactive launch opens the panel for a new or incomplete installation. The inspection distinguishes new destination, preexisting data without configuration, unreadable or invalid configuration, and configuration without a database. Opening, browsing, and exiting in this situation creates no data and starts no server. Settings opens the wizard by explicit choice only in new destination compatible with initialization. Canceling returns to the panel. When stopped, checking the system permission requires the existing lock and a database with no pending journal. After a power cut the journal still holds confirmed changes: the panel then skips this check and starts the server as usual, because the start is what applies them. An immutable SQLite read preserves the institution's files. For legacy data with identified active server, Settings offers to open the active operations session. Configured personal installations preserve automatic start when the stop is confirmed. Editing existing installations and recovering an administrator require their own authorization and checks; absence of TOML does not prove absence of administrator.

The wizard suspends editing and confirmation when the terminal is smaller than 38 columns or ten lines. Enlarging the window restores the entered values. The operator can also cancel on the screen of insufficient size.

On first use, the operator chooses the language and reviews the institution name, login, profile, data and configuration paths, and listening address before creating the library. Back allows corrections. The password stays hidden. The initializer checks the destination again and publishes the configuration only after successful creation.

After a personal installation the operator can start the service or open the dashboard. Managed installations return to the dashboard and keep service control with the host. For an incomplete installation the diagnosis explains what to check based on the observed files.


With the local service running, Settings offers Create administrator. The operator enters a login and confirms a masked password. The private administrative channel submits the account through the institution's existing writer with the same permissions as the first administrator. Cancelling discards the draft. A duplicate login leaves the existing account intact.

## A folder that lost its database

SQLite creates a file that is missing and takes an empty one for a new
database. So a library whose `elzevir.db` was deleted, quarantined by an
antivirus or emptied opened as a new library, with an empty catalog and no
accounts, and its daily backups replaced the good ones.

1. **What is refused.** Every command that opens the library (`serve`,
   `background`, the panel's Start, the offline commands) refuses a folder
   whose `elzevir.db` is missing or has zero bytes when the folder shows that
   it held a library: the search index, the database's `-wal`
   or `-shm`, the list of backups, the job history, the repository, or
   anything in `backups/`. Nothing is created and nothing is changed.
2. **What the refusal says.** The file, what is wrong with it, and the next
   step: connect the disk when the folder is on one, or restore a backup
   ([backup.md](backup.md), "When the library's database is damaged or
   missing"). The panel says the same in its diagnosis.
3. **What is still a new library.** A folder that does not exist, an empty
   one, and one that holds only what can come before the first start:
   `server.toml`, `elzevir.toml`, the lock, the logs, an empty `backups/`. A start with
   `--config` and a data folder that does not exist creates it, as before.
4. **Backups of an empty library remove nothing.** While the library has no
   record and no patron, the local retention removes no older backup
   ([scheduler](scheduler.md)). It is the second barrier: a database replaced
   by a new one does not cost the backups of the library that was there.

## A personal backup on first use

Only a new default personal destination, or a personal library that lost its
database ([backup.md](backup.md), "When the library's database is damaged or
missing"), offers recovery from the overview and the Backup tab. This section
is about the first. The operator chooses the file, sees what it holds and
confirms, and the backup itself becomes the library. No empty library, name
or administrator is created first. Opening the page, choosing a file,
checking it or leaving writes nothing in the destination. The steps and what
each refusal leaves behind are in [backup.md](backup.md), "Restore on a new
installation". Ordinary setup, managed service control and incomplete
installations retain their existing paths.

If validation fails, tell the operator that nothing was restored and to
check or replace the backup. Reserve key guidance for specific legacy key
errors. Both messages must fit the compact restore screen.
