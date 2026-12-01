# ADR 0004: Local administration channel with system permissions

- **Status:** adopted during A4, following the recommended option in
  the panel analysis provided by Paulo. Continued implementation was authorized.
- **Spec:** [administration channel](../specs/operations/administration-channel.md).

## Context

The server holds the institution's exclusive lock. The panel and CLI cannot
open a second writer to administer a running server. The A3 HTTP endpoint
is a health probe without authorization for commands.

## Decision

1. Use native IPC without an administrative TCP port: a Unix socket in a private
   temporary directory (0700, socket 0600) and a local named pipe on Windows.
   Use the safe `interprocess` API (Apache-2.0/0BSD) without unsafe code in Elzevir.
2. Windows: a protected DACL grants full access exclusively to SYSTEM, Administrators,
   and the object owner (Owner Rights). The backend refuses remote clients.
   Unix: the client requires a private directory and socket without links,
   owned by the effective user or accessible to root.
3. The address is unique to each run and is discovered through an optional
   `admin` field in `elzevir-runtime.json`. Institutions share no global
   name. The temporary directory shortens the Unix path, which still must fit
   the OS address length limit. Configuration of the service runtime directory
   is deferred to A7.
4. One JSON line per connection, with schema, run identity, numeric ID, and a
   typed command. Responses echo the ID and identity. A4 offers only `Status`.
   SQL, arbitrary paths, shell, backup, and shutdown are unavailable.
5. The server dispatches operations without duplicating business rules. Future
   writes must use writer commands. Long-running tasks require workers.
6. `status` uses IPC when it is advertised. IPC failure does not fall back to
   HTTP. Older A3 metadata without `admin` continues to use only the HTTP probe.

## Consequences

- The operating system handles local authorization separately from web login.
  The channel has no token in a variable, file, or parameter.
- For the Windows service, an administrator may need an elevated terminal.
  A7 will address the administrative Unix group and service account ACLs.
- The connection queue and frames are bounded. The timeout also applies to
  clients that do not finish a line. This stage makes no job progress guarantees.
- On normal shutdown, tasks and the endpoint close and the private directory
  is removed. A kill or crash may leave the temporary directory behind. The next
  run avoids reusing it or blindly removing old paths.
- A3 keeps a separate health listener. A4 exposes no commands over HTTP.
- The transitive dependencies `recvmsg` 1.0.0 and `doctest-file` 1.1.1 use 0BSD.
  Their LICENSE.txt files were checked and grant unrestricted use, copying,
  modification, and distribution without conditions incompatible with the GPL.
  `deny.toml` allows that license for those versions only, leaving the global list intact.
- IPC metadata protects against accidental discovery of a different run. It
  does not authenticate the identity against a user who already controls the
  server files or account.

## Alternatives

- Local HTTP with a token: would require managing a secret and a privileged
  administration port. The supported local transports make that unnecessary.
- A fixed global `/run/elzevir` directory: requires service provisioning and
  permissions that do not yet exist. A7 may define a shared directory.
- Open SQLite from the panel: violates single-writer ownership and the existing lock.
