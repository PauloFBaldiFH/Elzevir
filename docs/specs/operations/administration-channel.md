# Local administration channel — A4

[P3](diagnostics.md) extends this protocol with the read-only `diagnose`
command, preserving the limits and keeping administration off HTTP.
[A7](service.md) provides a private `RuntimeDirectory`/`TMPDIR`
under systemd. On Unix, IPC remains available only to the service account
or root. Run the panel as one of those OS identities after service installation.

## 1. Behavior

1. `serve` creates the [ADR 0004](../../adr/0004-local-administration-channel.md)
   IPC endpoint before announcing readiness. Permissions are fixed at this
   stage. On Unix they allow the owner and root. On Windows they allow the
   owner, SYSTEM, and Administrators.
2. Metadata has an optional `admin` entry with the transport and address.
   Unix announces `{"transport":"unix","path":"…/elzevir-admin-…/admin.sock"}`.
   Windows announces `{"transport":"windows","name":"elzevir-admin-<instance>"}`.
   The client checks the local address and permissions before connecting.
3. The request is `{"schema":1,"instance":"<id>","id":1,"command":{"type":"status"}}`
   followed by LF. The response has schema, instance, id, and a typed result
   containing `{"type":"status","health":…}` or `{"type":"error","code":…}`.
   The id is null if the request cannot be decoded.
4. Each connection handles one request and one response. Frames have a
   4096-byte limit including LF. Invalid UTF-8 or JSON, extra fields, and
   unknown commands yield `invalid_request`. A wrong schema yields
   `unsupported_schema` and a mismatched run yields `instance_mismatch`.
   Errors never echo received content.
5. The client checks the schema, id, and identity of the response and the
   embedded report. Only a real report with database and indexer `ok`
   counts as healthy.
6. Connection, request, and response share a two-second deadline. The server
   handles up to eight connections at once and closes excess connections.
   Slow clients cannot block the accept loop or accumulate without limit.
   The shared probe allows four simultaneous reads. The worker holds its
   permit even if the client cancels or times out.
7. `Status` reuses the A3 probe. It opens no client-side SQLite
   connection, runs no migration, creates no data, and sends no write commands.
8. `status --config ARQUIVO --json` (or `--data-dir`) prefers the
   channel when IPC metadata exists. Failure yields `unavailable`
   without silently falling back to HTTP. Old metadata without IPC retains
   A3 compatibility.
9. Ctrl+C closes the channel and cancels pending requests. The private
   directory and socket are removed after the listener closes. An abrupt
   exit leaves the next start possible because each run gets a new address.
10. Messages and logs omit raw frames, rejected requests, and secrets.
    Public health and web login permissions retain their existing scope.

## 2. Koha origins

There is no Koha behavior to port. This follows A4 and §4.3 of Paulo's panel assessment.

## 3. Parity

Flexible. `interprocess` provides Unix and Windows IPC with Tokio.
`widestring` (MIT/Apache-2.0, Windows only) encodes the DACL without
local unsafe calls.

## 4. Edge cases

- Live status works with the lock held and confirms identity through IPC.
- An invalid, unknown, oversized, or incomplete request leaves the server running.
- A mismatched version or identity receives a typed rejection.
- Status never uses HTTP to bypass an announced but unavailable channel.
- Unix follows no links and rejects open permissions on the directory or socket.
- A dead address from a previous run is never reused on startup.
- The A3 HTTP channel and the web listener expose no IPC commands.

## 5. Deviations

None, because there is no parity area.

## 6. Out of scope

Backup and verification (A5), scheduling (A6), service and shutdown (A7),
full reindexing, reload, job progress, configurable groups, and the live P2
interface. Cross-compilation on this machine can check only the Windows
transport. Runtime tests require a Windows runner.
