# Service management — A7

## 1. Behavior

1. `elzevir service install --config ARQUIVO [--name elzevir-NOME]`
   registers an already initialized institution. `--dry-run` prints a
   reviewable JSON plan without registering a service, creating a user, or
   changing system files. The executable, configuration, and data must exist.
   The configuration must be a regular file without a symlink so registration
   preserves the base for relative paths. Paths are absolute. Names are
   `elzevir` or `elzevir-` followed by lowercase letters, digits,
   and hyphens, with a maximum of 64 characters. The command interprets no
   shell syntax and rejects control characters.
2. `service start|stop|restart|uninstall --name NOME [--dry-run]` operates
   only on services identified as managed by Elzevir. `service status --name
   NOME` prints JSON for the manager state, distinct from A3 health.
   Tests and panel use never trigger automatic installation or startup.
3. Linux/systemd uses a unit at `/etc/systemd/system/NOME.service` with
   `Type=simple`, restart on failure, SIGTERM, an external stop limit of
   45 s, `User=elzevir` by default (`--account` can select another
   existing non-root account), `UMask=0077`, `NoNewPrivileges`,
   `ProtectSystem=strict`, and `ProtectHome=true`. Only the
   institution directory is writable. The only capability is
   `CAP_NET_BIND_SERVICE`, which allows ports below 1024, because the library may be
   published on port 443 later ([publishing.md](publishing.md)). ExecStart passes the absolute configuration
   path. Paths with spaces, $, %, or quotes use systemd escaping and no shell.
4. Installing under systemd publishes the unit without overwriting, reloads
   the manager, and enables startup at boot. It does not start immediately.
   On failure, it attempts to undo only what this installation created.
   Uninstall stops, disables, and removes only the recognized unit, preserving
   configuration, database, index, and logs. External commands use separate
   arguments with bounded execution time and output.
5. Windows uses a native OWN_PROCESS service, automatic startup, the virtual
   account `NT SERVICE\\NOME`, branding in the display name and description,
   and restart on failure. It uses no WSL, scheduled task, or shell wrapper.
   `service run` is the internal SCM entry point. Use `serve` in
   the terminal. An existing service without the expected display name,
   OWN_PROCESS type, and matching virtual account is preserved. Uninstall
   requests a stop, waits for the stopped state, and deletes only registration.
6. Provision the account, directories, and permissions before starting. The
   Linux account needs read access to the executable and configuration and
   write access to the data directory, outside `/home` and `/root`
   because of ProtectHome. On Windows, the virtual SID needs RX on the
   executable, R on configuration, and modify access to data. A7 leaves ACL changes,
   changes to existing data ownership, and account creation to the A9
   installer. Registration operations require OS privileges.
   A registration that fails takes back the program's institution binding
   (`.elzevir-instance-*.json` beside the executable) when this attempt
   wrote it, so a corrected retry with another configuration is not refused
   as "another institution". A binding that was already there stays.
7. Process shutdown uses the same control for Unix Ctrl+C/SIGTERM and Windows
   SCM STOP/SHUTDOWN. Handlers are installed before announcing readiness.
   SCM receives StartPending, Running only after listeners and metadata are
   ready, StopPending, and Stopped only after cleanup. Failures return an exit code.
8. On shutdown the process stops accepting connections, closes IPC, waits up
   to 30 s for in-flight HTTP, and cancels remaining connections. It stops
   the indexer, drains the writer queue, and runs
   `optimize`/`wal_checkpoint(TRUNCATE)` on the writer connection
   without opening another writable connection. A busy checkpoint or error
   is an explicit failure. Metadata and socket are removed. The data lock is
   released only after closing the database. Operational logs are flushed.
   The UI performs no checkpoint.
9. An HTTP timeout does not cancel I/O blocked in the OS or SQLite. The process
   holds the lock while waiting. The manager's external deadline can forcibly
   terminate it. WAL recovery guarantees apply in that case, without claiming
   clean shutdown. Service status is separate from `elzevir status`.
10. **`start` and `restart` wait for the library to answer**, for a minute at
    most, and only then say that the service started. The configuration is read
    before the service is touched, so a mistake in it stops nothing that runs.
    A server that ends before it answers leaves the reason in
    `start-failure.txt`, a private file of the data folder, which goes away at
    the next start that works. `start`, `restart`, and `service status` (in
    `reason`) show it. When the program that runs the command is not the one
    the service runs, it cannot tell, and says that the start was asked for.
    A unit of systemd that waits for another try after a failure is `failed`,
    and not `starting`.

## 1a. Before installing by hand

What the recovery rehearsal of `W1-11` needed on a machine without the A9
installer (Debian and Windows 11, 2026-12-20):

- **Linux.** The executable is in a folder that `root` controls (for
  example `/opt/elzevir/elzevir`). The configuration and the data folder
  are outside `/home` and `/root` (for example `/etc/elzevir/` and
  `/var/lib/elzevir/data`). The non-root service account exists first:
  `useradd --system --no-create-home --shell /usr/sbin/nologin elzevir`, and
  owns the data folder's contents. A restore run with `sudo` needs the
  folder that holds the data folder to belong to `root` ("privileged
  restore requires an administrator-controlled institution parent").
- **Windows.** `service install`, `start`, `stop` and `backup restore` run
  in an elevated terminal; without elevation the restore of an institution
  that runs as a service refuses before any change and says how to open one,
  while a personal installation restores ("Security ACLs on Windows" in
  [backup.md](backup.md)). The virtual account
  `NT SERVICE\NAME` needs an inheritable grant on the data folder
  (`(OI)(CI)M` or more) and read on the configuration.

A restore keeps these grants: see "Security ACLs on Windows" in
[backup.md](backup.md).

## 2. Koha origins

There is no Koha behavior to port. This follows A7 of Paulo's assessment and
doc 04 §6.

## 3. Parity and architecture

Flexible. Management stays at the edge of the binary, with adapters that
can be tested without a real manager. `windows-service` 0.8.1
(MIT/Apache-2.0) exposes SCM through a safe API. The core and business
commands retain their behavior. Explicit store shutdown exposes the result
of maintenance by the existing writer.

## 4. Edge cases

- A plan creates no files. Invalid names or configuration fail before any action.
- Existing units or services, links, or unknown ownership marks are preserved.
- The root account is rejected. Paths with metacharacters are preserved as arguments.
- The command queue completes before checkpoint. An error stays a failure.
- SIGTERM releases listeners, metadata, socket, and lock. The database can reopen.
- A STOP before Running is retained. Health stays separate.
- Adapters use test doubles. SIGTERM uses a real temporary Linux process.

## 5. Deviations

None, because there is no parity area.

## 6. Limits of this delivery

The distribution includes adapters for systemd, OpenRC, and Windows SCM.
Platforms without an adapter, including macOS/launchd, reject operations.
Installers, ACLs, updates, and panel-driven restart are documented in the
distribution, tools, and panel operations specs. This machine has neither
systemd as PID 1 nor SCM. Real registration and startup tests require runners
on those platforms. Cross-compilation and test doubles do not prove native
installation.

## 7. OpenRC in the A9 distribution

Linux with OpenRC uses a dedicated script in `/etc/init.d`, an ownership
mark, a non-root account, and `supervise-daemon` in functions with
individually quoted arguments. The supervisor starts the server again five
seconds after it dies; after ten times in two minutes it stops trying. A
service installed by an earlier version keeps its script, which does not do
this and always shows as stopped, until it is removed and installed again. Operator paths never go through `eval`.
SIGTERM has a 45-second window before forced termination. Registration uses
`rc-update` and control uses `rc-service` with the same limits as
systemd. The installer provisions the account and permissions. The adapter
rejects ports below 1024. Use an unprivileged port and proxy or tunnel.
The plan executes nothing. The adapter is selected when OpenRC is present
and systemd is inactive.
