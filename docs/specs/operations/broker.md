# Elzevir domain and tunnel — P6/P7

> **Not in the product.** The code this document describes was removed, and the panel and the CLI have no
> registration and no tunnel. It stays as a record of the earlier design. Paulo decided on 2026-12-21 that
> publishing starts with the server's own HTTPS and then a tunnel in the library's own Cloudflare account. The use
> of names under `elzevir.app` waits for a separate decision. See the
> [roadmap](../../operations-panel-roadmap.md).

The default service is https://broker.elzevir.app and the requested domain is
elzevir.app. The CLI accepts --broker/--broker-url. ELZEVIR_BROKER_URL overrides
the default when no flag is set. In the panel, an empty URL uses the environment
or default. The endpoint is persisted with the identity, so changing the
environment does not silently switch the service for an existing enrollment.
Installing or starting Elzevir does not automatically register a library,
DNS, or tunnel.

## Registration

The client requires neither /v1/capabilities nor the B1 announcement from the
earlier prototype. POST /v1/device/start sends institution_name, contact_email,
requested_name if provided, and domain=elzevir.app. It omits CNPJ and requires
no extra fields or extensions from the previous broker. The HTTP loopback origin
and configured port stay in local records so the client can validate resumption
and recovery. The response reports status, domain, suggested_slug, expires_in,
and interval. verification_uri and hostnames are optional. An approved response
proceeds directly to enroll. A pending response waits for interval before each
POST /v1/device/poll, honors a new valid interval, and stops on approved, denied,
or expired. Polling and provisioning have a total deadline and an injectable
clock in tests. Consumed remains valid for retrying enroll after a lost response.

POST /v1/enroll sends device_code and a raw 32-byte Ed25519 public key in
standard Base64. It accepts 202 with library_id, job_id, domain, and hostnames.
Before making changes on the host, the client checks domain=elzevir.app and
the pair <slug>.elzevir.app / <slug>-admin.elzevir.app. The client publishes
Elzevir under its own identity and requires separate hostnames for the two uses.

The client generates the key locally and saves it before sending enrollment.
Private configuration in DATA_DIR/secrets/broker.json contains private_key
(a 32-byte Ed25519 seed in Base64), library_id, hostnames, domain, URL, and
progress. The client also reads the legacy seed/library/hosts names. It
persists IDs before waiting on GET /v1/jobs/<id>. Retrying resumes the job
without generating another identity. Old configurations lacking a domain
remain readable and keep their endpoint.

## Signatures and operations

The four X-KEI-Library/Timestamp/Nonce/Signature headers follow KEI-SIG-v1.
Sign the uppercase method, exact path/query, UTC seconds, URL-safe nonce,
and SHA-256 hex digest of the body, separated by newlines with no trailing
newline. GET/DELETE requests without a body sign the empty bytes. Operations
with no response payload accept 204.

GET /v1/jobs/<id> waits for done. On failed, it preserves the identity and
reports a classified error without exposing tokens or arbitrary remote text
in the interface. GET /v1/tunnel-token passes the token to cloudflared in a
private file (token-file), equivalent to --token without exposing the secret
in argv. GET /v1/library observes state, hostnames, staff_remote_access,
and staff_allow_cidrs. The new contract treats fields such as
services/public_listing as optional.

PUT/DELETE /v1/staff-credentials manages remote access independently of the
local password. Passwords have 12–256 characters, input is masked, and
CIDRs are validated. POST /v1/rotate fetches a new token and reconnects.
POST /v1/heartbeat sends installer_version. DELETE /v1/library stops the
connector and deprovisions it. The client clears the local association
only after remote confirmation, allowing new registration. The HTTPS URL,
bodies, deadlines, nonce, names, and files have explicit limits.

## Panel and recovery

The Addresses section presents the Domain & Tunnel (*.elzevir.app) flow,
with separate actions to register or resume, refresh status, configure or
disable staff access, rotate, and unlink. It shows the authorization,
provisioning, or connection phase, assigned addresses, remote observations,
and local cloudflared service status. Public availability is tested with
HTTPS and displayed separately from assigned or configured addresses.
Opening the screen makes no broker request. Without observing the local
service manager, connector state is unknown, including before enrollment.

Identity export requires a new private file. Recovery validates the domain,
library, and key before persisting, renews the token, and supports retry
after failure. The QR code represents only the public catalog URL. Contract
validation uses simulated responses and creates no actual account, DNS,
tunnel, or enrollment.
