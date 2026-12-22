# Addresses and access — P4

The screens follow [panel-screens.md](panel-screens.md), which wins over any description of layout below.

## 1. Behavior

1. `[staff]` adds three typed modes to the A1 TOML. When absent, the
   default remains `mode = "same_address"`, with the catalog at `/`
   and staff at `/equipe`.
2. `mode = "hostname"` requires distinct ASCII DNS `catalog_host`
   and `staff_host` names, without a scheme, port, path, wildcard, or
   credentials. Names are normalized to lowercase and may have a trailing DNS
   dot. On the main listener, all staff routes require the staff Host and
   catalog routes require the catalog Host. Static assets work on both. GET
   `/equipe` on the catalog redirects to the staff address without serving
   staff login on the catalog. Subroutes and POST requests are still rejected.
   Public links on the staff listener or host redirect to the catalog.
   Redirects use the ports bound at runtime and the configured names or
   specific bound IP. For a wildcard port bind, they use the validated
   request hostname. They preserve the browser's HTTP or HTTPS scheme.
   A redirect requires a confirmed port. Unknown, repeated, invalid, or
   absolute-URI-mismatched Host headers are rejected before the handlers.
3. `mode = "separate_listener"` requires `listen`. Optional
   `allow_ips` allows up to 32 IPv4/IPv6 addresses or CIDR networks.
   The catalog listener rejects staff routes. The staff listener redirects
   public GET navigation to the catalog and still serves assets. Catalog
   handlers do not execute there. An empty list imposes no IP restriction.
   A nonempty list requires the real TCP peer and never uses Forwarded or
   X-Forwarded-For. IPv4-mapped IPv6 is compared as IPv4. A missing peer
   means access is denied.
4. Both listeners share the institution, sessions, and services without
   opening another writer. Failure to bind either port prevents the readiness
   announcement. Ctrl+C stops both listeners, health, and IPC. Cookies still
   omit Domain. Staff access still requires authentication, permissions, and
   CSRF protection.
5. Configuration is checked before opening data. Fields incompatible with the
   mode and invalid names or networks are rejected without printing TOML values.
   Change the TOML and restart to apply changes. This delivery has no hot reload
   for these modes; the panel edits only the name, address and language.
6. Metadata gains an optional `staff` field with the mode and the
   port bound at runtime. Status returns it only after confirming the
   server as in A4. Old metadata is still valid. Without the field, status
   reports it as unknown and does not infer it from the TOML.
7. The panel shows the configuration loaded at open, the confirmed running
   instance, and the test result separately, with the time of the test. The runtime mode
   or port can differ from the file because of the CLI, a file change, or
   OS assignment when port zero was requested.
8. Local URLs come from confirmed listeners. Wildcards use loopback and
   specific binds use the bound IP. In hostname mode, URLs use configured
   names and the observed HTTP port without claiming DNS works. Generated
   URLs are direct HTTP. The public address is the one in
   [publishing.md](publishing.md).
9. Network alternatives use only interfaces observed by the OS, with up to
   eight eligible IPs per listener in the bind's address family. They exclude
   loopback, unspecified, multicast, and unscoped link-local addresses.
   A loopback bind offers no LAN alternatives. A specific bind suggests only
   its own IP. A wildcard allows local IPs. Hostnames require DNS or hosts
   entries on the client and do not produce incompatible IP-based URLs.
10. `v` tests the catalog (`/`) and login form
    (`/equipe/login`) in the background. The test never checks
    credentials or follows redirects. Hostname mode uses the local IP with
    an explicit Host and no DNS lookup. Each request has a 500 ms timeout,
    uses no proxy, follows no redirects, and reads no body. HTTP 200 is
    success. Other responses are failures. Probing a specific IP requires
    observing it on a local interface. Without evidence, its status is
    unknown. There is no network scan.
11. P3 tests reuse the probes to avoid duplication. Address tests do not run
    `quick_check` or export a ZIP. The existing worker coalesces
    requests. Checks and exports include address tests when requested
    together. Polling does not rerun HTTP tests.
12. Changes to identity, listener, or mode, or loss of the server, invalidate
    old tests. Stale observations follow P2 and hide old URLs. Testing on
    this machine does not verify access from other computers, DNS, firewall,
    TLS, or internet access.
13. `elzevir addresses --config ARQUIVO` (or `--data-dir`) prints
    JSON with the same fields. `--test` runs probes. Without it, the
    command makes only lightweight observations. It creates no institution,
    opens no SQLite connection, and rewrites no configuration.
14. The UI uses Fluent en/pt-BR and supports ASCII. It filters external control
    characters. P3 diagnostic export still excludes names, addresses, and IP lists.

## 2. Koha origins

There is no Koha behavior to port. This follows doc 04 §5 and P4 of Paulo's assessment.

## 3. Parity and decisions

Flexible. Access rules stay in the web layer. TOML, listeners, and probes stay
at the binary boundary. The UI receives data only. The existing `sysinfo`
dependency uses its network feature with no local unsafe code or new
dependency. This implements the three doc 04 modes over HTTP. TLS and proxy
configuration follow in later deliveries.

## 4. Edge cases

- Catalog blocks staff GET/POST routes and both sides serve static assets.
- Forged or repeated Host and proxy headers cannot bypass the policy.
- Invalid IP/CIDR, list limits, v4/v6 networks, and binding port zero.
- An occupied second port prevents partial service advertisement.
- Bracketed IPv6 URLs, unverified DNS, and loopback without LAN alternatives.
- Tests expire after stop or restart. Old modes remain valid.
- CLI without a server creates no files. Screen and keys have both translations.

## 5. Deviations

None, because there is no parity area.

## 6. Out of scope

Editing names, lists of allowed computers or a staff address of its own in the
TUI, applying changes without restart, trusted proxy
for recovering the original IP, DNS, firewall, QR, and tunneling. These
addresses speak HTTP; the server's own HTTPS is another listener, in
[publishing.md](publishing.md) or, through a tunnel, in
[tunnel.md](tunnel.md). Hostnames
separate routing and still require authentication. Ports on the same host
share the browser cookie scope.

## 7. The Access section of the panel

The section shows the catalog and staff addresses in use, with copy and open
actions for each, the result of the last local test and who can open the
current address: only this computer, or also the local network. A loopback
address explains that other computers cannot reach it and points to Local
network. The test never claims anything about DNS, TLS or the internet.

**Local network** asks what other computers of the library's network open:
nothing, only the catalog, or the catalog and the staff area. The form opens on
what the configuration says now, and nothing changes before Save.

- Nothing listens on `127.0.0.1`. The other answers listen on `0.0.0.0`, on the
  same port. An address already chosen for one network interface stays.
- With only the catalog, the staff area gets an address of its own on this
  computer (`mode = "separate_listener"` on `127.0.0.1`, on the next free port),
  so the open address does not have it.
- The staff area on the network travels over HTTP. The form says so when that
  answer is chosen. An installation with `insecure_cookies = false` refuses it,
  because staff could not sign in there, and the panel never changes that key.
- Hostnames, a list of allowed computers and a staff address of its own on the
  network were chosen by hand. The button stays disabled for them and the
  configuration is not touched.
- While the staff area is published on the internet, the answer that would move
  it is refused.
- The panel never changes the firewall. It says that the firewall can be the
  reason when another computer cannot open the address.

The server applies the choice when it restarts. Until then the section offers
Restart now in the place of the test. After it, a card shows the address to type
on the other computers, with Copy. The address on a common home or office
network comes first, and the ones that containers and virtual machines use come
last; the others are listed beside it.

The Internet card follows [publishing.md](publishing.md) and [tunnel.md](tunnel.md):
it publishes under a name of the library, directly or through the library's own
tunnel, says who can open it, and explains and corrects what goes wrong. The
panel has no registration of free addresses.
