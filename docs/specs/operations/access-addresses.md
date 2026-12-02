# Addresses and access — P4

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
   or panel configuration editor. The Addresses and access section (`a`)
   shows the three modes and their options.
6. Metadata gains an optional `staff` field with the mode and the
   port bound at runtime. Status returns it only after confirming the
   server as in A4. Old metadata is still valid. Without the field, status
   reports it as unknown and does not infer it from the TOML.
7. The panel shows the configuration loaded at open, the confirmed running
   instance, and the test result separately, with UTC time. The runtime mode
   or port can differ from the file because of the CLI, a file change, or
   OS assignment when port zero was requested.
8. Local URLs come from confirmed listeners. Wildcards use loopback and
   specific binds use the bound IP. In hostname mode, URLs use configured
   names and the observed HTTP port without claiming DNS works. Generated
   URLs are direct HTTP. HTTPS, proxy, and tunnel support follow later.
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
    TLS, or internet access. Internet and tunnel remain unconfigured.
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

TUI editing and installation, applying changes without restart, built-in TLS,
trusted proxy for recovering the original IP, DNS, firewall, browser and
clipboard actions, QR, and publishing and tunneling (P5–P7). Hostnames
separate routing and still require authentication. Ports on the same host
share the browser cookie scope.

## 7. Panel address center (Milestone E)

The overview offers observed addresses for this computer, the network, and
the internet, with catalog and staff actions. Two equally prominent entries
lead to registration through the address service and publication on a
custom domain. Choosing a path or reviewing results only changes the screen.
Authorization, publication, and revocation go through the host's operations
and confirmations.

On the address service screen, the operator can request, resume, or recover
registration. The panel identifies the phase, local connector, time, and
assignment when observed. An absent or unknown registration does not prove
that the broker is online. On the custom domain path, the operator authorizes
Cloudflare, reviews catalog and staff names, and then requests configuration.

Tests and events have their own entries. Loopback and public HTTPS probes
identify their scope and result. At 80×24 and on wide screens, the same
flows accept clicks and Tab/Enter. Sharing uses only the catalog HTTPS URL
validated under the existing contract.
