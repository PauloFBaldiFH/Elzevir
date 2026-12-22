# ADR 0030: The library's own tunnel runs Cloudflare's program

- Status: accepted (Paulo, 2026-12-21, a tunnel in the library's own account after direct
  publishing)
- Specification: [tunnel.md](../specs/operations/tunnel.md)

## Context

[Direct publishing](0029-direct-publishing.md) needs a public address and a router that
someone can change. Many providers share one address among customers, and then no visit
arrives. Paulo ruled out a central server of the project, tunnels in the project's account,
FerroTunnel and Tailscale, and chose a tunnel in the library's own Cloudflare account.

## Decision

1. Elzevir runs the official `cloudflared`, downloaded after the operator confirms and checked
   against the SHA-256 of the official release. Speaking the protocol inside Elzevir (the
   `libcfd` crate) would spare the download, but it follows an undocumented protocol that
   changes, was not measured here and would make every change of Cloudflare a change of
   Elzevir.
2. The tunnel is created by the library at Cloudflare and Elzevir receives only its code. A
   credential able to create tunnels and DNS records would save the operator two steps, but a
   leak would give away the library's whole domain.
3. The server supervises the program, as a child process: it starts and ends with the
   publication, with no second service to install.
4. The tunnel reaches a listener of its own, on `127.0.0.1`, with the policy of the direct
   way. Pointing it at the desk's address would publish the staff area.
5. "Published" is stated only after the server reaches itself through the public address.

## Consequences

- The library depends on a company for this way, which is optional, and that company can see
  the visits. The panel says so before the confirmation, and PRIVACY.md too.
- The program needs an update at least once a year. Elzevir offers it and does not do it
  alone.
- The tool folder may be the library's own in a personal installation. Only the server, which
  runs with the same account, uses a program from there.
