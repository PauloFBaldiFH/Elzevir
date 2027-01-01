# Diagnostics and logs — P3

[P4](access-addresses.md) reuses and expands the HTTP probe to all three staff access modes, including login form, an explicit Host without DNS and a specific IP confirmed on a local interface. Each request will have a 500 ms deadline.

## 1. Behavior

1. The Diagnostics section (`x`) of the connected panel shows service, database and indexer health, available space, local volume and basic access to the data folder. It continues using P2's only worker, without I/O in the render thread.
2. `v` performs additional checks in this section; `e` executes and exports a new ZIP in the person's Downloads folder, or in their own folder without one; the working directory is the last resort, because a shortcut may open the panel in a system folder. `elzevir diagnose --output` keeps writing where it is told. The UI shows progress and result/path, without blocking navigation or exit on the worker. Repeated requests are coalesced; export includes verification and has priority over a simple refresh.
3. `elzevir diagnose --config ARQUIVO` (or `--data-dir PASTA`) offers the same operation outside TUI, with JSON output. `--output ARQUIVO.zip` exports without overwriting existing files; the parent directory needs to exist. Negative checks are report results, not CLI failures.
4. In this section and in `diagnose`, `PRAGMA quick_check(1)` requires an explicit request through private IPC using the server read pool. The panel and CLI do not open SQLite. One check can run per process. The job holds the permit even after the client cancels. A progress handler interrupts SQLite work after approximately a second of CPU/execution; I/O blocked by the OS is not cancelable. There is no migration, checkpoint, repair or writing test. Besides this, the server checks the database whole once a day by itself, with no limit of a second ([tasks](tasks.md), item 24a), and the page of the system's health says what it found.
5. The IPC `diagnose` command extends the schema 1 with small response, identity, PID and typed result. It retains the two-second timeout, 4 KiB limit, and A4 validation. A legacy or busy server, or an error, yields unknown and never OK.
6. The explicit HTTP test queries only `/` of the listener observed in loopback (wildcard is converted to loopback), without proxy/redirect and with one-second timeout. HTTP 200 is successful; another result is failure. Specific bind out of loopback gets unchecked until P4. No login or internet tests.
7. Zero available space is failed; other quantities are measurements without asserting backup capacity. Local volume reuses the A2 verifier. In Unix, basic access verifies read, write, and traversal access without creating files; in Windows, where there is no equivalent inspection implemented, it becomes unknown.
8. Time is displayed in UTC; clock synchronization is not proven. Newer tunnel and release are explicitly not checked on this delivery.
9. Explicit checks have their own time and are invalidated by losing the server's confirmed identity or restarting it. `f` updates light observations and logs without repeating `quick_check`. Stale observations follow P2.
10. Live logs are a limited window: maximum 64 directory entries, seven `elzevir.AAAA-MM-DD.jsonl` files, 64 KiB per collection and 40 events. Unexpected links and directories are refused. Reading starts at the end of the newer files, ignores partial lines and signals limited window.
11. Only known events of `elzevir::ops`, `local` institution, with valid identity, valid UTC timestamp and known level. UI/ZIP receive only time, level and event code: message, paths, queries, credentials and additional fields are never copied. Invalid or unknown lines are omitted and counted. No file, error and empty list are distinct situations. There is no search for arbitrary log content.
12. The ZIP contains only `report.json` and `events.jsonl`, with schema and client version, status/checks and allowed measurements. It does not include TOML, database, patron data, institution names, addresses, identities or raw logs. It is generated in a hidden temporary file and published without overwriting, with private permissions on Unix. ZIP is not automatically sent to any service.
13. All UI texts use Fluent en/pt-BR. Demo mode remains independent of live data and offers no export.

## 2. Koha origins

There is no Koha behavior to port. Base: P3 of the panel analysis provided by Paulo and health contracts/IPC of steps A3/A4.

## 3. Parity

Free. Uncompressed ZIP uses documented ZIP32 format (two small files, CRC32, UTF-8), without additional dependency. `jiff` already used in workspace validates timestamps. The rusqlite feature `hooks` allows you to limit checking.

## 4. Edge cases

- A concurrent check is rejected. An error or legacy server never yields a false positive.
- Response identity is checked. Lightweight health remains separate from integrity.
- Large logs, rotation, partial line, invalid JSON, links, unknown events and fields with secrets do not leak to the screen or to the ZIP.
- Existing output file preserved; failure leaves no partial report.
- Export does not repeat `quick_check` in each update; exit does not wait I/O.
- Screen, keys, states and export covered in en/pt-BR and real Linux terminal.

## 5. Deviation

None: there is no parity area.

## 6. Limits

It is not a complete audit, `integrity_check`, restoration test, NTP or Windows ACL synchronization proof. The log window is not a count of errors by 24 h. Tunnel, releases and expanded network tests come later. An abrupt exit may leave a hidden temporary file. The final name appears only after publication.

## Optional AI configuration check

`elzevir diagnose --check-ai` with the usual directory selection runs only
the [offline institution check](../catalog/ai-provider-formats.md#offline-institution-check).
It returns a separate JSON result on standard output. Negative checks remain
report results. The flag conflicts with `--output`. Ordinary diagnostics,
IPC, the panel and support archives retain their existing schema and never
read the credential.
