# Local server health — A3.1

## Behavior

1. `serve` opens a dedicated listener on `127.0.0.1` with a
   system-assigned port. It announces the effective address as
   `elzevir: health on http://IP:PORT/health`. Only this listener offers
   `GET /health`. The route remains absent from the catalog.
2. The JSON response has `schema = 1`, `instance` (32 random hex
   digits per run), `pid`, `version`, `uptime_seconds`,
   `database`, and `indexer`. It excludes paths, configuration,
   credentials, and user data. It returns 200 only when both the database and
   indexer are `ok`, and 503 otherwise. Responses have
   `Cache-Control: no-store`.
3. A small schema query (`staff_accounts`, `audit_log`,
   `effect_outbox`) probes the database through the existing read pool.
   The query runs outside the async threads. It opens no extra connection,
   migrates no data, and runs neither `quick_check` nor a write test.
4. At most four probes run at once. Saturation reports the server as unready.
   The job holds its permit until it finishes, even if the request is canceled.
5. The indexer starts in `starting`, records `ok` after a completed
   cycle and `failed` on failure. An observation over five seconds old is
   also `failed`. Readiness requires a recent completion.
6. If opening the local listener fails, the server does not start. Ctrl+C stops
   both listeners through the same shutdown signal. The catalog retains the
   existing IRI, cookie, and author table options.

## Origin and scope

An operational improvement without Koha parity, based on the architecture
documents' observability guidance and A3 of the panel assessment provided by
Paulo. The existing `getrandom` workspace dependency generates the run
identity. The existing axum, serde, and tokio supply HTTP, JSON, and coordination.

This is the first slice of A3. Local file discovery, `elzevir status`,
structured logs, administrative IPC, full diagnostics, and service signals come
in later slices. Readiness describes a point in time and does not guarantee
future availability or complete database integrity.

## Verification

Tests cover startup without a cycle, indexer failure and stale observations,
probe saturation, the HTTP/JSON contract, binding exclusively to loopback,
public route isolation, and coordinated Ctrl+C shutdown on Unix.
