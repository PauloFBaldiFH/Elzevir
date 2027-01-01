# Publishing on the internet with the server's own HTTPS

The decision is in [ADR 0029](../../adr/0029-direct-publishing.md). The panel's
rules are in [panel-screens.md](panel-screens.md).

## 1. Behavior

1. A library that owns a name on the internet, such as `library.example.org`,
   can publish from the server itself: no other program, no reverse proxy and no
   company in the middle. The server answers visits over HTTPS, and obtains and
   renews the certificate by itself.
2. **Nothing is published without an explicit request.** A new library, a library
   restored on another computer and an update never publish. The request is made in
   the panel (Access, "Publish on the internet") or with `elzevir publish start`.
   Both state what becomes visible and ask for the acceptance of the terms of the
   certificate authority; the panel opens the confirmation on "Back".
3. The choice is kept in `publication.toml`, in the data folder, written by the
   server at the request of the operator through the private administrative
   channel, like the backup schedule. It applies at once, without a restart, and
   comes back when the server restarts. Backups do not carry it, nor the
   certificate, nor the account with the authority. Restoring a backup over the same
   library keeps the publication in force.
4. **The local addresses stay as they are.** Publishing opens another listener.
   When it fails, the library goes on at the desk as before.
5. **Only the catalog by default.** `/equipe` answers 404 to a visit from the
   internet, unless the operator also publishes the staff area. With
   `mode = "hostname"` ([access-addresses.md](access-addresses.md)), the published
   name must be the catalog's, and publishing the staff area adds the staff name to
   the certificate. With `mode = "separate_listener"` the staff area is not
   published. The catalog's address also carries the REST API and the OAI-PMH and SRU
   protocols, which hold public records and, with a patron's own token, that patron's
   account.
6. **One port.** Visitors always use port 443 of the public address. The server
   listens on the port the operator chooses, 443 or 1024 and above, on IPv4 and on
   IPv6 when the computer has it. Behind a router, the operator forwards port 443
   to this computer and port; the panel shows both numbers and the address of this
   computer. Elzevir does not change the router and does not open the firewall.
7. The listener speaks TLS 1.2 and 1.3 and HTTP/1.1 only. A request for a name that
   is not the published one gets no certificate; one that names another host inside
   the connection gets 421. Cookies leave with `Secure` even when the local address
   uses plain HTTP, and links the server writes use `https`. Every answer asks the
   browser to open this name by HTTPS alone for the next 30 days
   (`Strict-Transport-Security`), so a visit typed without `https://` does not
   leave unencrypted. The local address and the tunnel do not send it: the first
   has no HTTPS, and in the second the edge decides.
8. **Limits of the listener.** 512 connections at a time, 128 from one address (one
   `/64` in IPv6), 10 seconds to complete the TLS handshake and 180 seconds without
   traffic in either direction. The limits of sign-in attempts are the same as on
   the local address.

## 2. The certificate

1. The authority is Let's Encrypt, through ACME (RFC 8555) with the TLS-ALPN-01
   challenge (RFC 8737): the authority visits port 443 of the name. The challenge
   needs no second port, so it also proves that the library can be reached.
   `authority` in `publication.toml` accepts the `https` directory of another ACME
   authority, such as the one of a university, and `authority_root` its root
   certificate in PEM.
2. The account and the certificate are in `https/`, in the data folder, readable
   only by the account that runs the server. No e-mail or other data of the library
   is sent: only the name.
3. **Renewal** happens at the moment the authority suggests (RFC 9773), asked every
   twelve hours, or after two thirds of the validity when it suggests none, and never
   after five sixths, so that there is time to try again. The
   validity is read from the certificate and never assumed: Let's Encrypt goes from
   90 to 64 days on 2027-02-10 and to 45 in 2028. The new certificate replaces the
   old one without closing connections.
4. **After a failure** the server tries again after 5 minutes, 20 minutes, 1 hour, 4
   hours and then every 12 hours, also across restarts; a refusal for too many
   requests waits at least 4 hours. The operator can ask for another attempt at any
   time, up to 4 attempts in an hour, because the authority accepts 5 failures an
   hour. A valid certificate goes on being used while the renewal fails.
5. Before it asks Let's Encrypt, the server looks the name up. A name that does not
   exist yet spends no attempt with the authority.

## 3. What the operator sees

| State | Meaning |
| --- | --- |
| Off | Not published |
| Obtaining | Asking for the certificate |
| Published | The address opens with HTTPS; shows until when the certificate is valid |
| Waiting | It could not publish; shows the reason, the step to take and the next attempt |
| Port in use | Another program uses the port; tried again every minute |
| Port refused | The system does not let this account use the port |

The reasons, each with its next step: the name does not exist yet; the visit did not
arrive (router, firewall or a provider that shares one address among customers);
another program answered in place of the library; the owner of the name does not
allow this authority; the authority refused the name; too many attempts; no
connection to the authority; any other refusal.

"Published" states that the authority reached the library on port 443 to grant the
certificate. It does not promise that every network reaches it now.

The panel takes two steps to publish. The form asks the name, the port and, when the
installation allows it, whether the staff area is included; it accepts a name pasted with
`https://`. The review states the address, what becomes public, that the name enters a
public record of certificates for good, whose terms are accepted and what to set in the
router. It opens on "Back", which returns to the form with what was typed. The suggested
port is 443, or 7443 in a personal installation on Linux, where 443 needs administrator
rights. The address of this computer comes from the system's own routing table, without
sending anything; a computer with a public address is told to allow the port in the
firewall instead. A change made in the panel keeps the authority chosen on the command
line and names it in the review.

`elzevir publish status|start|stop|retry` does the same as the panel, for scripts and
remote terminals. `start` requires `--name` and `--accept-terms`.

## 4. Koha origins

There is no Koha behavior to port.

## 5. Edge cases

- The name is a DNS name with at least two labels; an address, a wildcard, a port or
  a path is refused before anything is written.
- Two visits for the certificate at the same time, a restart in the middle, a
  damaged `publication.toml` or certificate: the library opens locally, the damaged
  certificate is asked for again and a damaged choice is shown as a failure.
- Changing the name asks for a new certificate and keeps the old one out of use.
- Stopping closes the listener and its connections, and keeps the certificate so
  that publishing the same name again spends no request.
- A server of an earlier version ignores `publication.toml`: it does not publish.

## 6. Proof

- `crates/elzevir/src/publishing/tests.rs`: the choice, its refusals, the waits, the limits
  of the listener, the renewal and that a backup carries neither the choice nor the key.
- `crates/elzevir-web/tests/access.rs`: names, staff area and cookies of an encrypted visit.
- `e2e/publish-pebble.py` and `tools/panel/capture_publication.py`: the real binary, from the
  command line and from the panel, against Pebble, the test authority of Let's Encrypt, on
  this computer. Neither uses the internet.

Not proven: a certificate from the real Let's Encrypt, a real router, and native Windows.

## 7. Out of scope

Opening the port on the router automatically (UPnP, NAT-PMP, PCP), dynamic DNS,
names under `elzevir.app`, a redirect from port 80 and certificates for addresses
without a name. A library whose provider shares one address among customers (CGNAT)
cannot be reached this way over IPv4; it publishes through its
[own tunnel](tunnel.md), the other way that the form offers.
