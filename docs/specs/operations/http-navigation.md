# Navigation between catalog and staff on separate addresses

## Behavior

The access policy can receive the effective addresses of both listeners
through `with_listener_addresses`. It enables navigation only when both
ports are nonzero. Without the option, the rejections described in
[HTTP isolation](http-isolation.md) apply.

- GET `/equipe` on the catalog redirects to `/equipe` on the staff address with HTTP 307.
- A GET to a public route on the staff address redirects to the catalog.
- The path and query are preserved. The destination uses the port that was bound.
- Hostname mode uses the configured names. Separate listeners use the
  destination's specific IP. For a wildcard bind, use the request's validated
  Host. IPv6 keeps its brackets. Forwarded headers are ignored, except from a server that the library named ([access-addresses.md](access-addresses.md), §9), whose visitors get a destination with no port.
- The protocol-relative destination preserves the browser's HTTP or HTTPS scheme.
- POST and staff subroutes on the catalog are still rejected. Staff handlers
  never run on the catalog. Authentication, the staff listener ACL, and
  security headers still apply.
- Unknown hosts in hostname mode still receive 404. An invalid or duplicate
  Host used to form the destination still gives 400. Assets remain shared.

## Origin and scope

An operational improvement without Koha parity. It extends existing policies
to support relative interface links in separate installations. This delivery
makes the option available in the web library. The executable will configure
and create listeners in a later integration.

## Verification

Middleware tests check Location, query, IPv4/IPv6, bound ports, zero ports,
rejected methods, invalid Host, and continued isolation.
