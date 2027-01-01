# ADR 0051: A certificate of the library for its own network

- Status: accepted (Paulo, 2026-12-31, the certificate and the server in front)
- Specification: [access-addresses.md](../specs/operations/access-addresses.md), §8 and §9

## Context

A library with more than one desk opens the staff area to its own network over HTTP,
where whoever is on the same Wi-Fi can read a password. Doc 04 §5 asks for built-in
HTTPS and for the option of a reverse proxy. Publishing on the internet (ADR 0029)
brings HTTPS, but a library that only lends at the desk has neither a domain nor a
reason to be on the internet, and a public authority gives no certificate to an
address such as `192.168.0.10`.

## Decision

1. Elzevir makes an authority for each library and signs with it the certificate of its
   protected address. Each desk installs the authority once.
2. The authority can only vouch for the private ranges and for names in `.local`, by a
   critical name constraint. Installing a root is a serious thing to ask for: with the
   constraint, whoever steals its key cannot imitate a bank to that desk.
3. A certificate signed by itself, with no authority, was refused: the address of the
   computer changes, and every desk would have to accept the certificate again.
4. The protected address stands beside the main one, which keeps the catalog as it was,
   and the staff area for this computer alone. A mode of its own in `[staff]`, and not a
   switch on the existing ones, so a staff area that is protected and open at once
   cannot be written.
5. The authority is not in a backup. A restored library makes another, and the desks
   install it: a key that opens what every desk trusts does not travel in a pen drive.
6. For a library with a server of its own in front, `trusted_proxies` names it. Its
   word about the visitor is believed only then.

## Consequences

- No new dependency: `rcgen`, `x509-parser` and `tokio-rustls` came with ADR 0029.
- A desk without the certificate sees the warning of the browser. The panel says how to
  install it.
- The barcode reading by the camera works at every desk, because browsers only allow
  the camera on a protected page.
