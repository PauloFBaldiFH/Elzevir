# HTTP access policies — foundation for P4

## Behavior

The web layer provides validated AccessPolicy and restrict_access to wrap a
router. Modes are a shared address, separate hostnames, catalog only, or
staff only with an optional list of up to 32 IPv4/IPv6 addresses or CIDR
networks.

In hostname mode, ASCII DNS names are normalized and must be distinct.
Invalid or duplicate Host headers and hosts that differ from the absolute URI
are rejected. Staff routes (/equipe and subroutes, including POST) do not
respond on the catalog host. Static assets respond on both names. Requests
for unknown hosts never reach the handlers.

In listener mode, the catalog rejects staff routes and the staff listener
rejects catalog routes. The IP list uses only ConnectInfo from the TCP peer.
With an active list, a missing peer means access is denied. IPv4-mapped IPv6
addresses respect IPv4 networks. Forwarded and X-Forwarded-* headers do not
affect the policy, unless they come from a server that the library named
([access-addresses.md](access-addresses.md), §9). Responses retain their security headers.

## Limits of the local addresses

The addresses of this computer and of the local network (catalog, staff, and
health) keep no more than what they can answer, as the public address does
([publishing](publishing.md), §1, item 8):

1. The other computers have 512 connections together in each address, and 128
   each. One more is closed at once.
2. This computer has 512 of its own in each address, and is not counted by
   address, because a proxy or a tunnel in it brings everyone. The desk of this
   computer opens even when the others took every connection.
3. A connection that says nothing is closed after one minute, and one that
   stops after ten. A page that is open keeps no connection for that: the
   browser opens another when it needs one.
4. When it starts, the server asks the system for up to 4096 open files, if the
   system lets it, so that the connections never take those of the database.

## Origin and parity

This implements the boundaries in doc 04 §5. There is no Koha behavior to
port. This slice provides the library. TOML activation, listeners,
navigation between addresses, and the panel follow in later integrations.
The default router remains shared. Authentication, CSRF, and permissions
still apply.

## Verification

Tests cover unknown and duplicate Host headers, invalid ports, mismatched
URIs, encoded paths, GET/POST, assets, invalid networks, list limits,
IPv4-mapped addresses, IPv6, and attempted bypass using proxy headers.
