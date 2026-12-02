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
affect the policy. Responses retain their security headers.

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
