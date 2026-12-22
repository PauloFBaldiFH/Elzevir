# ADR 0029: Direct publishing with the server's own HTTPS

- Status: accepted (Paulo, 2026-12-21, direct publishing before the tunnel)
- Specification: [publishing.md](../specs/operations/publishing.md)

## Context

A library with no technician has to put its catalog on the internet. Until now the
server spoke plain HTTP and someone had to install and keep a reverse proxy and its
certificates. Paulo asked for a path with no central server and no mandatory company,
in the single executable, and chose direct publishing first and the library's own
tunnel second.

## Decision

1. The server terminates TLS itself with `rustls`, which it already uses to speak to
   other servers, on a listener of its own. The local listeners do not change.
2. Certificates come through ACME with TLS-ALPN-01. It needs only port 443: with
   HTTP-01 the library would open port 80 too, and DNS-01 would need the password of
   the library's DNS provider.
3. `instant-acme` speaks ACME over the HTTP client the program already has. The
   alternatives `rustls-acme` and `tokio-rustls-acme` decide the moment of each
   attempt by themselves and do not tell why the authority refused, and telling the
   operator what to fix is half of this feature.
4. The choice to publish is operational state in the data folder, changed through the
   private administrative channel, and not a key of `elzevir.toml`. It applies without
   a restart, and a backup restored elsewhere does not open that computer to the
   internet.
5. Only the catalog is published unless the operator asks for the staff area too.

## Consequences

- The server accepts connections from strangers, so the listener has its own limits of
  connections and time, apart from the ones of the application.
- New direct dependencies: `instant-acme` (Apache-2.0), `rcgen` and `x509-parser`
  (MIT or Apache-2.0) and `tokio-rustls`, already in the lock file through others.
- The systemd service always receives `CAP_NET_BIND_SERVICE`, the permission to use
  ports below 1024 and nothing else, because the port is now chosen after the
  service is installed.
- The names of published libraries are public in the certificate transparency logs.
  The panel says so before the confirmation.
