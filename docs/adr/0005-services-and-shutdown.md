# ADR 0005: Native service and shutdown with checkpoint result

- **Status:** adopted in A7 as part of the authorized continuation of the roadmap.
- **Spec:** [service management](../specs/operations/service.md).

## Decision

The same binary registers and controls systemd on Linux and SCM on Windows.
The CLI offers a `--dry-run` plan. Adapters allow tests without altering host
services. Installation does not start the process, create accounts, or change
existing data permissions. The A9 installer will provision those permissions.

With systemd, the process uses a non-root account and a read-only filesystem,
apart from data and a private `RuntimeDirectory`. `TMPDIR` points to that runtime
directory. A4 sockets remain visible to the service account and root without
the path isolation that `PrivateTmp` would introduce. On Windows, it uses a
dedicated virtual account per service, OWN_PROCESS, restart recovery, and the
safe `windows-service` API. Units and services without the expected marker are
left alone.

SIGTERM, Ctrl+C, and SCM STOP/SHUTDOWN trigger a common durable shutdown control.
HTTP drains for up to 30 seconds. The manager imposes an external shutdown limit.
After closing listeners and the indexer and waiting for blocking reads, the
server consumes the store and asks its writer to perform maintenance.
`Store::shutdown` returns the checkpoint result. `Drop` keeps best-effort
cleanup for other uses. The institution lock remains held until the database
closes. Shutdown opens no second write connection.

## Consequences

- Application health and service manager state remain separate observations.
- A failed or busy checkpoint cannot be reported as a clean shutdown.
- A blocked OS or SQLite runtime cannot be canceled safely. If the manager
  kills the process, SQLite recovers through the WAL with no cleanup guarantee.
- Installation and uninstallation leave the configuration, database, index, and logs intact.
- SCM APIs were verified by cross-compilation. Running the actual manager
  requires Windows or systemd runners. OpenRC and launchd remain planned.
