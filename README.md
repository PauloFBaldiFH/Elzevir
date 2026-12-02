# Elzevir
A modern and lightweight library system

## Quick installation

**Linux (Bash)**

```bash
curl -fsSL https://raw.githubusercontent.com/PauloFBaldiFH/Elzevir/main/install.sh | bash
```

**Windows (PowerShell)**

```powershell
irm https://raw.githubusercontent.com/PauloFBaldiFH/Elzevir/main/install.ps1 -OutFile "$env:TEMP\elzevir-install.ps1"
powershell -NoProfile -ExecutionPolicy Bypass -File "$env:TEMP\elzevir-install.ps1"
```

If your antivirus blocks the script, keep protection enabled. To install
without the script, download `elzevir-windows-x86_64.zip` e `SHA256SUMS` from the
[latest release](https://github.com/PauloFBaldiFH/Elzevir/releases),
check the hash with `Get-FileHash elzevir-windows-x86_64.zip` (it must
match the file's entry in `SHA256SUMS`), extract the archive, and run
`.\elzevir.exe start` in the extracted directory.

The installers verify the package's SHA-256 hash and add `elzevir` to the user's
PATH. They look up the latest stable release. Until there is a stable release,
they use the latest prerelease. On Linux, run `source ~/.bashrc` in the
terminal where the installer ran or open another terminal, as the installer
indicates, to make the command available.

Open Elzevir from the terminal.

```sh
elzevir
```

On the first run, the panel shows the selected directory. You can explore
the tabs or exit. To create the library, open **Settings → Set up library** and
choose the name, administrator username, password, and initial profile. When
you finish, open **Service → Start** to serve the catalog.

On subsequent launches, `elzevir` and `elzevir start` automatically start
a healthy personal installation that is stopped. The server keeps running
when the panel closes. Use `elzevir stop` to shut it down. You can also
run `elzevir serve` and `elzevir panel` in separate terminals or use
`elzevir panel --demo` to explore with simulated data.

## First startup

```sh
elzevir init
elzevir start --lang pt-BR
```

The default directory is `$XDG_DATA_HOME/elzevir` or
`~/.local/share/elzevir` on Linux and macOS, and
`%LOCALAPPDATA%\Elzevir\data` on Windows. The operational configuration
is in `server.toml` in that directory. `--data-dir` and `--config`
accept explicit paths. `--lang` overrides the system language.

For automation, pass `--name` and read the password from
`ELZEVIR_STAFF_PASSWORD` or use `--password-stdin` with redirected
input. `--profile public`, `school`, and `university` are optional.

```sh
elzevir init --name "Minha biblioteca" --password-stdin < senha.txt
elzevir serve
```

To update a personal installation, stop the server and run
`elzevir update`. The command verifies the official package's SHA-256 hash,
takes a precautionary backup, and replaces the executable. Use
`update --data-dir CAMINHO` to update a personal installation with data outside
the default directory. WinGet continues to manage its own installations. Use
`elzevir update --no-self-update` to decline the replacement. See the
[operations guide](docs/operations.md) and the
[startup specification](docs/specs/operations/startup.md).

## Local health

`serve` announces a health URL at `127.0.0.1` on a port selected by the
system. It returns JSON and HTTP 200 when the database and indexer are ready
and 503 otherwise. The route is unavailable at the catalog address.
See the [local health contract](docs/specs/operations/local-health.md).

## Check the status

```sh
elzevir status --config elzevir.toml
elzevir status --config elzevir.toml --json
```

The query reports `running`, `degraded`, `stopped`, or `unavailable` without
opening SQLite or creating files. It returns a zero exit code only when the server
is ready. See the [local status contract](docs/specs/operations/local-status.md).

## Operational logs

`serve` writes JSON events to `DATA_DIR/logs/elzevir.DATA.jsonl` with a UTC
date, daily rotation, and retention configured for seven files. Startup,
shutdown, and indexing events omit request contents. See the
[operational logs contract](docs/specs/operations/operational-logs.md).

## Administration panel

```sh
elzevir panel --demo --lang pt-BR
elzevir panel --lang pt-BR
```

Demo mode uses simulated data. Connected mode queries the selected institution
and shows the actions available in each section. Operations that control services
and installation files require operator privileges. See the
[guide and operational roadmap status](docs/operations.md).
