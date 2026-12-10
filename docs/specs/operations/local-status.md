# Local status discovery and query — A3.2

## Behavior

1. `serve` publishes `DATA_DIR/elzevir-runtime.json` after binding
   both listeners and before announcing startup. The document has schema 1,
   a random run identity, the PID, and the loopback health listener address.
   The temporary file is synchronized and published through atomic replacement.
   On Unix it is created with mode 0600. Unrecognized existing content or a
   symlink is rejected and the file is preserved.
2. Publication requires the data directory lock that `serve` already holds.
   Normal shutdown removes only metadata with this run's identity and reports
   cleanup failures. An abrupt exit can leave stale metadata.
3. `elzevir status --data-dir PASTA` or `--config ARQUIVO`
   queries the existing lock and local health without opening SQLite, making
   directories, or writing files. CLI settings override the file and resolve
   paths as in A1. Without either option, the command queries the personal
   installation's default data directory, the one first use creates
   (`%LOCALAPPDATA%\Elzevir\data` on Windows, `$XDG_DATA_HOME/elzevir` or
   `~/.local/share/elzevir` elsewhere); a missing one is `unavailable`.
   `--json` emits schema 1, state, optional health, the observed listen address
   and staff topology, and optional reason. While the server answers
   (`running` or `degraded`), it also carries `catalog_url` and `staff_url`,
   the addresses on this computer that the tray opens; otherwise both are
   null. The desktop window ([ADR 0010](../../adr/0010-desktop-shell.md))
   reads these fields instead of repeating the address rules. Without the
   flag, the command gives a text summary.
4. A free lock means `stopped` even with stale metadata. A held lock
   requires a health response with schema, identity, and PID matching the
   metadata. A 200 response with ready components means `running`.
   A 503 response with unready components means `degraded`.
5. Missing or inaccessible files, invalid contents, unsuitable file types,
   inconsistent protocol, or unreachable health mean `unavailable`.
   Only `running` exits with status zero. Configuration or argument
   failures remain CLI errors and emit no status document.
6. Metadata must be a regular file limited to 4 KiB. It accepts only schema 1,
   a nonzero PID, a 32-character hexadecimal identity, and a loopback address
   with a nonzero port. Responses are also limited to 4 KiB and reject unknown
   fields. Errors exclude the raw contents.
7. The HTTP query has a two-second total timeout and a 4 KiB limit on headers.
   It follows no redirects and uses no environment proxies. The lock must also
   be a regular file and symlinks are never followed.

## Origin and scope

An operational improvement without Koha parity, based on A3 of the panel
assessment provided by Paulo. It reuses existing [local health](local-health.md),
ureq, serde_json, and tempfile. It adds no dependencies or package versions.
The observation describes a moment without guaranteeing future availability.
Structured logs, administrative IPC, and service control come in later slices.
Other commands holding the lock may produce `unavailable` because they
offer no server health endpoint.

## Verification

Tests cover a running server and its addresses, the default data directory,
abrupt and normal shutdown, reads with no side
effects on the data, relative paths and precedence, unrecognized content,
identity mismatch, excessive data, remote addresses, links, inconsistencies
between HTTP status and components, and environment proxies.
