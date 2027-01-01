# Addresses and access — P4

The screens follow [panel-screens.md](panel-screens.md), which wins over any description of layout below.

## 1. Behavior

1. `[staff]` adds three typed modes to the A1 TOML, and §8 a fourth. When absent, the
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
   A nonempty list requires the real TCP peer, or the visitor that a server named in
   §9 tells of, and never uses Forwarded or X-Forwarded-For from anyone else. IPv4-mapped IPv6 is compared as IPv4. A missing peer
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
   URLs are direct HTTP, except the protected one of §8. The public address is the one in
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
dependency. This implements the three doc 04 modes over HTTP. TLS is in §8 and the
server in front in §9.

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
TUI, applying changes without restart, DNS, firewall, QR, and tunneling. These
addresses speak HTTP, except the one of §8; the server's own HTTPS for the internet is another listener, in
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
nothing, only the catalog, the catalog and the staff area over a protected
connection (§8, the one recommended), or both without protection. The form opens
on what the configuration says now, and nothing changes before Save. A library
that already opens both without protection stays as it is until someone chooses.

- Nothing listens on `127.0.0.1`. The other answers listen on `0.0.0.0`, on the
  same port. An address already chosen for one network interface stays.
- With only the catalog, the staff area gets an address of its own on this
  computer (`mode = "separate_listener"` on `127.0.0.1`, on the next free port),
  so the open address does not have it.
- Without protection, the staff area on the network travels over HTTP. The form
  says so when that answer is chosen. An installation with `insecure_cookies = false` refuses it,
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

## 8. A protected connection in the library's network

The reasons are in [ADR 0051](../../adr/0051-certificate-of-the-library-network.md).

`mode = "encrypted_network"` with `listen` gives the network an HTTPS address, on
a port of its own, with a certificate that Elzevir makes. It needs no internet, no
domain and no paid service.

**Who enters where**

1. The main address keeps the catalog as it is, in HTTP.
2. On this computer nothing changes: the main address keeps the staff area.
   This computer is a visit from a loopback address that no other program passed
   on (`X-Forwarded-For`, `X-Real-IP`, `Forwarded` and `Via` are absent).
3. From any other computer, a staff page asked at the main address is sent to the
   protected address, with the same path, before any password is typed. Anything
   but a page asked for (`GET` or `HEAD`) is refused with 404: a password sent
   without protection is never accepted.
4. The protected address opens the staff area and the catalog, so a staff page
   never brings a part of itself without protection. Cookies set there have
   `Secure`, whatever `insecure_cookies` says, and the links the server writes use
   `https`.
5. It has the limits of the public address ([publishing.md](publishing.md), §1, item
   8), with the longer silence of the local ones
   ([http-isolation.md](http-isolation.md)), because large files are read here.
6. The internet publication treats this mode as `same_address`.

**The certificate**

7. Elzevir makes an authority for this library, valid for ten years, and signs
   with it the certificate the server uses. A desk that installs the authority once
   accepts every later certificate.
8. The authority can only vouch for the private network ranges (`10.0.0.0/8`,
   `172.16.0.0/12`, `192.168.0.0/16`, `fc00::/7`) and, of the names, only for
   those that end in `.local`. This is a critical name constraint, so whoever
   copies its key cannot imitate a site of the internet.
9. The server certificate names the private addresses this computer has now. It
   is made again when an address appears that it does not name, and when a third
   of its validity is left. The server looks at this when it starts and every
   minute, and puts the new one in use with no restart. It is valid for one
   year.
10. Both stay in the private folder `local-https` of the data directory, readable
    by the server alone. They are not in a backup: on another computer the library
    gets another authority, and the desks install it again.
11. A damaged record is made again, and the desks install it again.

**The panel**

12. The protected answer finds a free port and saves it. Unlike the answer without
    protection, it is accepted with `insecure_cookies = false`.
13. **Save the certificate** writes the public certificate of the authority to a
    new file, to take to the other computers. The key is never written there.
14. The card of the addresses shows the protected staff address, says that each desk
    installs the certificate once, and how. Without it the browser warns and lets
    the person go on.
15. The local test opens the protected address by trusting this authority alone.

**Edge cases**

- A public address on the library's network is not named by the certificate: the
  library publishes with a name of its own instead ([publishing.md](publishing.md)).
- At the name of the computer (`https://desk1:7391`) the browser warns even with the
  certificate installed: the certificate names only numbered addresses, which are
  what the panel shows.
- A computer with no private address yet, because the network is off, starts all the
  same, and the certificate follows when the address appears.
- Someone who opened the catalog at the protected address and signed in there has a
  cookie the main address does not receive: they sign in again there.
- A version of Elzevir from before this mode refuses the configuration and says so:
  choose another answer in Local network before going back.

**Out of scope:** installing the certificate from a distance, a certificate of the
institution's own authority, and HTTPS for the catalog alone.

## 9. A server of the library in front of this one

A library with a technician may put a server of its own in front of Elzevir, to care
for the HTTPS of several systems. Every visit then arrives from the address of that
server. `trusted_proxies` in `[server]` names it, and only then is what it says about
the visitor believed.

1. The key is a list of up to 32 addresses or networks. It is empty from the factory,
   and nothing changes. A network larger than `/8` in IPv4, or `/7` in IPv6, is
   refused, because it takes in anyone.
2. For a connection that comes from one of them, the visitor is the last address of
   `X-Forwarded-For` that is not in the list. What comes before it, the visitor may
   have written. `Forwarded` and `X-Real-IP` are not read.
3. The address holds for everything that goes by address: the list of computers of
   the staff area (`allow_ips`), the waits after wrong passwords, the pages open only
   inside the library ([restricted-pages.md](../opac/restricted-pages.md), item 8), and
   the computers of a branch.
4. `X-Forwarded-Proto: https` says that the visitor reached that server by HTTPS:
   cookies get `Secure` and the links the server writes use `https`. A redirect between
   the names of §1, item 2, has no port, because the visitor does not know the one
   behind.
5. A named server that says no address that can be read brings a visit of unknown
   origin: it is never taken for one from inside the library. This computer is the
   exception: a visit from it with no such header is the browser of its own desk.
6. The word of any other address is not believed, as before.
7. The addresses of the internet publication and of §8 do not read the key: nothing
   stands in front of them.

The technician sets the server in front to keep `Host`, to add the visitor's address
at the end of `X-Forwarded-For` and to write `X-Forwarded-Proto`. In nginx:

```nginx
proxy_set_header Host $host;
proxy_set_header X-Forwarded-For $proxy_add_x_forwarded_for;
proxy_set_header X-Forwarded-Proto $scheme;
```

The limit of 128 connections of an address ([http-isolation.md](http-isolation.md))
goes by the connection, so a server in front on another computer has 128 at a time.
The panel does not ask about this: it is a choice of whoever installs that server.
