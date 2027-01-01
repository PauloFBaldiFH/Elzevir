# Typed server configuration — A1

## 1. Behavior

1. `elzevir serve --config CAMINHO` explicitly reads a UTF-8 TOML file.
   It does no automatic configuration discovery or variable interpolation.
2. The `[server]` section accepts `data_dir` (the institution
   directory), `listen` (IP and port, including IPv6 in brackets),
   `insecure_cookies` (boolean), `iri_base` (base for BIBFRAME
   IRIs), `public_address` (the address readers reach the server at,
   such as `https://biblioteca.example`: `http://` or `https://`, a host,
   an optional path, no query, fragment, user, space or trailing `/`, at
   most 200 characters; the exports write a deposit's `856` with it, see
   [deposit](../repository/deposit.md), item 26), `staff_address` (the
   address the staff open Elzevir at, by the same rules, which the
   [institution's login](institutional-login.md) sends the browser back to.
   Without it, it is `public_address` when the staff use the same address,
   and `public_address` with the staff's host when they have a host of their
   own. A separate listener has to have it written), and `lang` (`en` or
   `pt-BR`. `--lang` takes precedence and the system language applies when
   neither is set), and `blocking_threads` (the most threads the server
   keeps for blocking work: store reads, searches and page rendering; a
   whole number from 1 to 512, `--blocking-threads` takes precedence, and
   without either the server uses two per logical core, never fewer than 4
   or more than 16. Requests beyond the limit wait for a free thread. See
   the [performance report](../../performance/2026-12-otimizacao.md), step 1), and `trusted_proxies` (the servers of the library in front of
   this one that say who each visitor is; see
   [access-addresses.md](access-addresses.md), §9).
   The example file is `elzevir.example.toml`.
3. Precedence is explicit CLI options, then the file, then internal defaults.
   `listen` defaults to `127.0.0.1:7390` (an available IANA
   registry port away from 8080, which other services often use).
   `insecure_cookies` defaults to false. `data_dir` must come
   from the file or CLI. This stage still serves one institution per process.
   The directory identifies the institution.
4. `serve --data-dir PASTA [--listen IP:PORTA] [--insecure-cookies]`
   remains valid. To override `insecure_cookies = true`, use
   `--insecure-cookies=false`. A bare flag still means true.
5. A relative directory in the file resolves against the file's directory.
   CLI directories resolve against the working directory. There is no
   expansion of `~` or `$VAR`. The configuration file is read
   and never rewritten.
6. Unknown keys or sections, wrong types, invalid addresses, an empty
   directory value, invalid TOML, or a file larger than 64 KiB are rejected
   before creating the data directory or opening the database or index.
   The file must be valid even when the CLI overrides an option. Errors
   report the path and, when available, line and column, without repeating
   file contents. They name the section and the key of the line, and say what
   the key takes when the program knows it: `[opac] self_registration:
   expected true or false, without quotes` (audit of rules, CFG-9). The two
   files with the name `elzevir.toml` keep the names they have, and a section
   that belongs to the other one is refused saying which one that is.
7. The startup announcement gives the bound listener address, including
   when the configured port is zero and the OS assigns one.
8. `--iri-base` remains available and overrides `server.iri_base`.
   If neither is present, the base is still derived from the request.
9. Explicit operational configuration is separate from the domain file
   `DATA_DIR/elzevir.toml`. The existing routine still loads its
   `[call_number]` section and the author table. This stage keeps
   the two file schemas separate. Without that second file the server starts
   with every default and says so when it starts and on the page of the
   [system's health](system-health.md) (item 13).

10. The optional `[institution]` section accepts `name`, a name
    of 1 to 200 characters after trimming, without control characters.
    `init` writes this name. A1 files without the section remain valid.
    The catalog does not yet use the name for customization.

## 2. Koha origins

There is no Koha behavior to port. This follows doc 04, §5 and §7, doc 06,
and stage A1 of the panel assessment Paulo supplied on 2026-11-16.

## 3. Parity

Flexible. `serde` handles typed deserialization and `toml`
(MIT/Apache-2.0) reads the format. Bibliographic and circulation rules retain
their behavior.

## 4. Edge cases

- A file starts the catalog and applies cookie policy.
- Explicit CLI options override the file, including false.
- The old mode starts without a file and uses Secure cookies by default.
- A path relative to the file does not depend on the working directory.
- Missing, oversized, or non-UTF-8 files, unknown keys, and invalid values
  fail without creating data or showing file values.
- The CLI can supply `data_dir` when missing from the file. An empty
  directory value is invalid.
- Typed resolution covers IPv6 and defaults.

## 5. Deviations

None, because this delivery has no parity area.

## 6. Out of scope

[A2](startup.md) covers institution initialization. Separate staff
addresses, `public_url`, `[backup]`, `[tunnel]`, reload,
secrets, built-in HTTPS, and service handling have their own stages.
Unimplemented keys are rejected.

The library's policy choices, which ADR 0021 moves from the domain file to
typed rows of the database, are listed in the
[choice registry](policy-choices.md).
