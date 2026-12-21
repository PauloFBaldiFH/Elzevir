<p align="right"><strong>English</strong> · <a href="README.pt-BR.md" lang="pt-BR">Português (Brasil)</a></p>

Elzevir

**Elzevir is an open-source library system built on BIBFRAME 2.0.** Catalog a collection, lend books and publish a searchable catalog from one Windows or Linux computer. Staff and patrons use a browser. The Rust executable includes the SQLite database engine and Tantivy search engine.

[Website](https://elzevir.app/) · [Releases](https://github.com/PauloFBaldiFH/Elzevir/releases) · [Operations guide](docs/operations.md) · [Privacy](PRIVACY.md) · [GPL-3.0-or-later](LICENSE)

> [!IMPORTANT]
> **Alpha software.** Try the demo or test with a copy of your catalog before considering production use.

## Install Elzevir

Choose the command for your system. The installers verify the package against its SHA-256 checksum and add `elzevir` to your PATH. They prefer the latest stable release and fall back to a prerelease if no stable version exists.

### Linux · Bash

```bash
curl -fsSL https://elzevir.app/install.sh | bash
```

### Windows · PowerShell

```powershell
irm https://raw.githubusercontent.com/PauloFBaldiFH/Elzevir/main/install.ps1 -OutFile "$env:TEMP\elzevir-install.ps1"
powershell -NoProfile -ExecutionPolicy Bypass -File "$env:TEMP\elzevir-install.ps1"
```

<details>
<summary>Install manually on Windows x64</summary>

If antivirus software blocks the script, keep protection enabled. Download `elzevir-windows-x86_64.zip` and `SHA256SUMS` from the [same release](https://github.com/PauloFBaldiFH/Elzevir/releases). In the download folder, run

```powershell
Get-FileHash elzevir-windows-x86_64.zip -Algorithm SHA256
```

Only if the hash matches the archive's entry in `SHA256SUMS`, extract the ZIP and run `.\elzevir.exe start` in the extracted folder.

</details>

## Open your first catalog

Open a new terminal after installation. To explore the administration panel with simulated data, run

```sh
elzevir panel --demo --lang en
```

To create your own library, exit the demo and run

```sh
elzevir start --lang en
```

1. Open **Settings → Set up library**. Confirm the data directory, name your library, choose a profile and create the administrator account.
2. Select **Service → Start**.
3. Open the catalog address shown in the panel in your browser. The default is `http://127.0.0.1:7390/` on the same computer.

Closing the panel leaves the server running. Run `elzevir` to return to the panel in your system language.

## What you can do

A novel can have several editions, and each edition can have several copies. Elzevir links the **Work** (the novel) to each **Instance** (an edition) and **Item** (a copy). A librarian can correct the title once and still track which copy is on loan.

| Task | Available tools |
| --- | --- |
| Cataloging | Authority records, batch editing, copy cataloging via Z39.50 and SRU, MARC 21, MARCXML, UNIMARC and RDF exports. |
| Circulation | Loans, returns, automatic renewals, holds, fines, branch transfers and notices by email, SMS, WhatsApp or Telegram. |
| [Public catalog](docs/specs/opac/search-and-record.md) | Search, record details, self-registration, password recovery and staff review of profile changes. |
| Import | Preview MARC 21, MARCXML, MRK, CSV, TSV, XLSX and ODS files before confirming an import. |
| [Koha migration](docs/specs/migration/koha-cutover.md) | Transfer the collection, patrons, loans, holds and settings from a database dump. |
| Integrations | SIP2 for self-checkout, OAI-PMH for metadata harvesting and a [REST API](docs/specs/opac/api.md) with OpenAPI. |

## Manage a personal installation

Check whether the server is ready. Add `--json` for scripts.

```sh
elzevir status
```

Stop the background server.

```sh
elzevir stop
```

With the server stopped, update a personal installation. Elzevir verifies the package and makes a backup before replacing the executable. For installations managed by WinGet, use WinGet instead.

```sh
elzevir update
```

<details>
<summary>Configuration, automation and diagnostics</summary>

The default data directory contains `server.toml`. Use `--data-dir` to select a different directory or `--config` to specify the configuration file.

- **Linux:** `$XDG_DATA_HOME/elzevir` or `~/.local/share/elzevir`
- **Windows:** `%LOCALAPPDATA%\Elzevir\data`

For a new library, `elzevir init` is the command-line alternative to panel setup. For automation, use `--name` with `ELZEVIR_STAFF_PASSWORD` or pipe a password from a trusted source via `--password-stdin`. Optional profiles are `public`, `school` and `university`. Every new library starts with a loan rule, printed at the end, which the staff change in Administration > Circulation rules.

Run `elzevir serve` in the foreground and `elzevir panel` in a separate terminal. The server prints a separate [local health URL](docs/specs/operations/local-health.md) that returns HTTP 200 when SQLite and the indexer are ready, or 503 otherwise. See [status codes](docs/specs/operations/local-status.md) and [daily JSON logs](docs/specs/operations/operational-logs.md) for troubleshooting.

</details>

## Build from source

From the repository root, use Rust via [rustup](https://rustup.rs/) with the [pinned toolchain](rust-toolchain.toml). Build the executable in `target/debug/`.

```sh
cargo build --locked -p elzevir
```

Run the server health integration tests.

```sh
cargo test --locked -p elzevir --test health
```
