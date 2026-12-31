# Elzevir operations

The server, panel and administrative commands belong to the same executable. Each institution has its own configuration, data, lock and local channel. The catalog continues to work when the panel is closed.

## Managed installation

Linux x86_64/ARM64 requires systemd or OpenRC to register the service. Windows x64/ARM64 requires Windows 10 1809+ or Server 2019+. The database must stay on local disk. To install on the user's PATH and run through the terminal, follow the
[Install Elzevir](../README.md#install-elzevir).

With the scripts and a release available:

```sh
sudo bash install.sh --name "Minha biblioteca" --dry-run
sudo bash install.sh --name "Minha biblioteca"
```

In elevated PowerShell:

```powershell
.\install.ps1 -Name 'Minha biblioteca' -Plan
.\install.ps1 -Name 'Minha biblioteca'
```

Elzevir prompts for the administrator password and for the library's time zone (`install.sh` also takes `--time-zone America/Sao_Paulo`). A rented server is almost always in UTC, and there the library's day ends at nine in the evening of Brasília. Keep the password out of arguments. The installers verify the release before running the binary, create a restricted service account, and preserve existing installations. Initial setup checks port availability. Firewall setup is opt-in. The installer creates no Defender exclusion. To control the service, open the Start menu panel shortcut with "Run as administrator." Rerunning the installer uses the update flow with a backup and preserves the existing database and administrator.

In the default institution, Linux uses /etc/elzevir/library.toml and /var/lib/elzevir/library; Windows uses ProgramData\Elzevir\library. Additional institutions use --id/-Id, separate directories and executables. Choose different ports for services that share the host. The plan shows the final paths without downloading or installing.

## Panel and status

```sh
elzevir panel --demo --lang pt-BR
elzevir panel --config CAMINHO/server.toml --lang pt-BR
elzevir status --config CAMINHO/server.toml --json
```

When opening `elzevir` in a new personal installation, use **Settings → Configure library** when ready. When finished, the panel returns to the created library. **Service → Start** brings the catalog online. If the panel indicates an invalid configuration or existing data, check the path displayed. For a stopped legacy database, inspection tries to identify an existing administrator.

In **Backup → Transfer**, enter the address or alias you use to enter the server by SSH. Click **Copy command** and run it in an empty folder on your computer, using Bash or PowerShell with OpenSSH 9 or later. The new .elzevir.zst file contains library data in readable form. Store it in a private folder. On a local desktop, **Open folder** leads to the backup directory.

The default language is English; --lang pt-BR selects Portuguese. --ascii allows simple borders in terminals without the characters used by the panel.

The panel separates settings from observed state and local HTTP checks. Each section lists its shortcuts in Help. Write operations require confirmation. Esc cancels a form before submission. Updates and service control require an elevated operator, and so does Restore where Elzevir runs as a service of the system. In a personal installation the account that runs Elzevir restores it, on Windows too. Accepted tasks keep running outside the UI. History shows failures and interruptions without passwords or tokens.

For profiles, author tables and changes of call numbers, see the [staff guide to call numbers](call-numbers.md).

For optional photo transcription, see the [staff guide to assisted cataloging](ai-assistant.md) for setup, data sharing and recovery.

## Choice of import flow

To prepare catalog records, use the staff importer or `elzevir import stage`, check the preview and confirm the review. The Biblivre 949 profile requires the interpretation of the local fields and the selection of the institution's records. An operational migration of Koha installation has own commands, prerequisites and verification. The combined selection of collection, patrons, and authorities is under study. Please refer to class compatibility before offering a migration to the library.
[Catalog import](specs/catalog/universal-import.md) ·
[Koha cutover](specs/migration/koha-cutover.md) ·
[Inventory and limits of v4](evidence/import-v4/README.md)

To check a textual PostgreSQL dump before migration, run `elzevir import inventory "arquivo.backup"` or open **Inventory PostgreSQL tables** in the staff import area. The table shows rows, null and empty per source table. Resend the file to update the inventory. The staff account needs cataloging, patrons, and circulation permissions.

To check a group of files from the same installation, enter a stable source, select the files and click **Prepare source set**. To extract files from a ZIP or gzip, send the container first and open its inventory to choose its members. **Verify source integrity** rereads the private bytes and checks each SHA-256. Cancel the set removes the selected copies. If you also staged the container, cancel its draft separately when finished. Use the set for verification before migration. [CLI commands and limits](specs/catalog/universal-import-v4.md#private-source-set-1b)

In the private set, **Check relationships** allows you to examine keys, pending references and the log hierarchy before migration. CLI offers `elzevir import relations` for the same review. Save `report.plan` to repeat relationships after renaming or reordering files. For new content, check the roles and update digests through inventory. [Example recipe and how to read the report](specs/catalog/cross-source-relationships.md)

In the private set, select the file and the reader in **Inspect source**. CLI offers the same check with `elzevir import inspect`. In SQL, check the table and total of tuples. In the MARCXML report, check item proposals and open details to locate each description in the original. [Commands, limits and decisions](specs/catalog/structural-inventory.md)

To move a whole library in from a database dump or spreadsheets, follow [Bringing a library in from another system](import-from-another-system.md), which also says what to do when the disk fills up, the machine stops or a backup is restored in the middle.

## Passwords of the notices

The password of the mail server and the keys of WhatsApp, SMS and Telegram are never written in `elzevir.toml`, in the database or in a backup. The file has only the name of an environment variable, chosen by you:

```toml
[notices.email]
from = "Biblioteca <biblioteca@example.org>"
host = "smtp.example.org"
user = "biblioteca@example.org"
password_env = "ELZEVIR_MAIL_PASSWORD"
```

The variable has to exist for the account that runs the server. Keep the passwords in a safe place of your own too, because a new computer needs them again. While a variable is missing, Elzevir runs, only that channel stops, its notices wait, and **Administration → System health** says so. After setting it, start the server again.

In the commands below, `elzevir` is the name of the service. Additional institutions have their own, such as `elzevir-ID`.

**Linux with systemd.** Create a file that only the administrator reads, and tell the service about it:

```sh
sudo install -m 600 /dev/null /etc/elzevir/passwords.env
sudo nano /etc/elzevir/passwords.env      # one line for each: ELZEVIR_MAIL_PASSWORD="the password"
sudo systemctl edit elzevir
```

In the editor that opens, write these two lines, save, and restart:

```ini
[Service]
EnvironmentFile=/etc/elzevir/passwords.env
```

```sh
sudo systemctl restart elzevir
```

**Linux with OpenRC.** Write `export ELZEVIR_MAIL_PASSWORD='the password'` in `/etc/conf.d/elzevir`, protect it with `sudo chmod 600 /etc/conf.d/elzevir`, and run `sudo rc-service elzevir restart`.

**Windows service.** In PowerShell opened with "Run as administrator":

```powershell
$service = 'HKLM:\SYSTEM\CurrentControlSet\Services\elzevir'
New-ItemProperty -Path $service -Name Environment -PropertyType MultiString -Force -Value 'ELZEVIR_MAIL_PASSWORD=the password'
Restart-Service elzevir
```

For more than one, write them after `-Value` with a comma between them, because the command replaces the whole list. Other accounts of this computer may read this value.

**Personal installation.** Set the variable for your own account and open Elzevir again. On Windows, search for "Edit environment variables for your account". On Linux and macOS, use the file your session reads when you sign in, such as `~/.profile`.

## Backups and Recovery

```sh
elzevir backup now --config CAMINHO/server.toml
elzevir operations --config CAMINHO/server.toml list
elzevir backup verify --input "CAMINHO/backups/elzevir-<id>.elzevir.zst"
```

A full .elzevir.zst backup includes a consistent SQLite image, library settings and repository objects. Elzevir checks their hashes and rebuilds the search index on restore. Authorize remote storage again after a full restore. On another computer, set the [passwords of the notices](#passwords-of-the-notices) again too: the restore does not need them, and says which ones are missing. Historical .age files require the original recovery key. Save existing cloud plans again to enable automatic uploads in the new format.

The Backup section allows you to create, verify, export, restore and set local and cloud retention/scheduling. Managed restore in the panel stops the service, preserves the previous files, and checks health after restart. In **Backup**, press `o` and use `F2` in the copy or key field. `F4` lists managed copies of the institution. `F3` opens the home folder in the panel host. Use `F5` to include files with other extensions. In SSH, both paths must exist on the server. Pasting a path only fills the field. F7 chooses the literal form and F8 the interpreted when both identify files. **Verify copy** checks the file hashes and SQLite integrity before opening the review. The focus begins at **Back**. To apply, select **Restore** with the arrow and confirm with Enter. **Database only** preserves the installation settings and credentials and rebuilds the index. History distinguishes failure before replacement, return to previous installation and pending recovery. Failure of health causes an attempt to return to the previous installation. The backup restore command is offline and requires stopped server and --confirm-restore.

For a personal installation, stop the server in **Service** before validating the copy. A review made while running cannot authorize replacement. Validate again after stopping. The panel preserves a safety copy and leaves the service stopped. After the completion receipt, review **Settings**, start the server in **Service** and look up a known title in the catalog.

If a file exchange is interrupted, the server refuses to open a pending journal. With the institution stopped, explicit recovery is:

```sh
elzevir backup recover-restore --data-dir CAMINHO/data --config CAMINHO/server.toml --confirm-restore
```

### When the database is damaged or missing

The library's data is in one file, `elzevir.db`, in the data folder. If it
disappears, is emptied or is damaged, Elzevir does not start and does not open
a new library in its place. The backups stay as they are.

1. If the data folder is on an external or network disk, connect it and start
   again.
2. Look in the antivirus quarantine. If `elzevir.db` is there, bring it back to
   the data folder before anything else: it is newer than any backup.
3. Open the panel (`elzevir panel`). It says what it found. Choose **I have a
   backup**, choose the newest file in `backups` and confirm.
4. On a server or without the panel, with the service stopped:

```sh
elzevir backup restore --input CAMINHO/backups/elzevir-<id>.elzevir.zst --data-dir CAMINHO/data --config CAMINHO/server.toml --confirm-restore
```

5. Start the server and look up a known title. What was done after that backup
   has to be done again.

The replaced files stay in a folder beside the data folder, for a person who
repairs databases ([the previous copy](specs/operations/backup.md#the-previous-copy)).

A power cut does not need any of this. The next start applies what was already
confirmed.

To go back to an earlier version of Elzevir after an update, install that
version and restore a backup made with it, in the same way. The database of
the newer version is kept beside the data folder.

## The search index

The folder `index`, inside the data folder, holds what the search needs to be fast. All of it comes from the database, so it can be made again at any time and nothing is lost.

The server does this by itself. When it starts and finds an index damaged, or ahead of the database after a power cut, it makes that index again and says so in the log (`index.remade`) and in **Administration, System health**. The damaged files stay in `index/damaged` until the next time, for whoever wants to look for the cause; they can be deleted. The desk works by barcode meanwhile, and the search fills up again in seconds or minutes, depending on the size of the catalog.

To make every index again by hand, for example when the health page says that a search does not match the database and nothing is on its way:

1. Stop the server.
2. Rename the folder `index` to `index-old`. Leave everything else where it is, above all `elzevir.db`.
3. Start the server. The page of the health shows the changes on their way going down to none.
4. When the search answers as it should, delete `index-old`.

If the health page gives numbers of **records that cannot be read**, making the index again does not help: the damage is in the database. Keep a copy of the data folder as it is and restore the last good backup.

## Storage and local access

The dashboard checks the local catalog over HTTP. A successful check says nothing
about public reachability or TLS.

To put the catalog on the internet, use **Access**, **Publish**, or
`elzevir publish start`. You need a name that belongs to the library and leads to
its internet address, and a router that forwards port 443 to this computer. The
server obtains and renews the HTTPS certificate. The staff area stays out unless
you include it, and **Unpublish** closes the address at once. The rules are in
[publishing.md](specs/operations/publishing.md). A reverse proxy of your own still
works; trust forwarded headers only from explicitly trusted sources.

Use **Schedules** to configure the remote folder (HTTPS WebDAV or an S3 bucket) for the built-in
OpenDAL client. Restrict folder access to trusted accounts. New `.elzevir.zst` backups are unencrypted and may contain
personal data. Before sending, check the filename, account and folder. Elzevir
reads the stored copy back to check its integrity. Daily copies require
separate approval. Keep all parts together for archives over 8 MiB. The
maximum archive size is 8 GiB. Choose a server that honors
`If-None-Match: *` on PUT to prevent simultaneous uploads from overwriting
each other. See the [storage contract](specs/operations/cloud.md)
for limits on older approvals.

Allow room for a temporary copy of the archive in the institution folder
when sending from the panel, or in the system temporary folder for
`storage put`. [Archive verification](specs/operations/backup.md) can also
require space for decompression. For downloads, reserve space in the
destination folder for one copy on Linux and two on Windows during final
publication. For multipart backups, Elzevir checks available space before
fetching the first part. Windows also checks before the final copy. These
checks cannot reserve space and may be unavailable on some filesystems.

Keep the destination connected and in place throughout the download. If
Elzevir reports an unavailable folder, check the drive or share and select
an existing folder. If the final write is uncertain, check the original
location before retrying.

After an interrupted download, open its receipt in **History**. Check the
destination before starting again. A file may already exist even if the final
write could not be confirmed. Validate the complete file before restoring it.
Ignore `.partial` files and protect the folder because incomplete files can
also contain personal data. Retrying downloads the whole file to a new path.

### Legacy cloud plans

Existing provider connections use the separately managed rclone executable.
Remote deletion is disabled by default.

In **Backup**, `[` and `]` alternate between **Connections**, **Plans**, **In the cloud** and **History**. Use `<` and `>` to select the plan. Confirmation shows connection and folder. In **Plans**, `u` creates a new copy and `U` uploads or checks a local copy by ID. To use the same file in multiple plans, mark each destination with `+` and press `M`. PgUp/PgDn traverse the destinations in confirmation.

**Upload to confirm** records a transfer whose result still needs to be checked. Use `U` with the same ID. The service compares the remote SHA-256 and keeps the local copy available for retry. The retention only removes registered objects with verified content. Old records without SHA-256 remain in the remote.

In **In the cloud**, use `l` to view a page of up to 20 files, `,` and `.` to select and `D` to download. The query allows up to 8,192 entries and 2 MiB metadata per folder. The panel shows **Unavailable** if the provider omits the quota. The downloaded file is in `DATA_DIR/cloud-downloads` after size and SHA-256 verification. Use `O` to enter the key and start **Verify copy**. The service remains active until confirmation of restoration.

## Updates

The Updates section checks releases and updates Elzevir and its tools. Elzevir pins the version, verifies the package, backs up the service data, and checks health after updating. The previous executable and database are preserved for rollback. Rclone update refuses tool in use.

After an interrupted update, use r in Updates or another available Elzevir binary to review or recover the installed executable:

```sh
elzevir recover-update --executable CAMINHO/elzevir --dry-run
elzevir recover-update --executable CAMINHO/elzevir --confirm-recovery --wait
```

The private journal identifies the institution. Recovery refuses another config or divergent files. An already healthy new version only completes the journal, preserving its writes, and one that is only off is started first. An incomplete recovery keeps the backup files for a retry.

### When the recovery stops so as not to lose later work

The library was used after the interrupted update, and neither version starts with what is there now. Nothing was removed. Make a copy of the data folder, then ask for help or go back to the moment of the update:

```sh
elzevir recover-update --executable CAMINHO/elzevir --confirm-recovery --wait --set-later-work-aside
```

What was done after the update leaves the library, and the database that was in use stays kept as a previous copy.

## Status of the operational roadmap

| Steps | Code delivered | Later external validation |
|---|---|---|
| A1–A4 | Configuration, init, health/logs/status and local IPC | Use in actual installation |
| A5–A6 | Zstandard backup, verification, restoration, retention and schedules | Recovery with actual copies of the operator |
| A7 | systemd, OpenRC and SCM Windows, shutdown with checkpoint | Registration/starting of each native system |
| A8–A9 | Workflow of four targets, checksums and installers | Run or publish a validated release |
| P1–P4 | Panel, observations, diagnosis and access modes | Evaluation of use |
| P5–P7 | Local HTTP access, diagnostics and publishing with the server's own HTTPS | Publishing with the real authority and a real router |
| P8–P10 | Backup center, WebDAV and legacy plans | [Recovery and platform checks](operations-panel-roadmap.md#current-acceptance-scope) |
| P11 | Updates and recovery of Elzevir and tools | Official packages and native execution |
| P12 | Session count, service restart, and machine restart | Native control on operator machine |

Local testing uses simulated fictional institutions and adapters for services, downloads and cloud. Compilation of Windows adapters checks types/APIs, without running SCM, ACLs or Windows processes. CI has Windows tests and PowerShell checks 5.1; publishing PR allows you to validate them on the platform. macOS/launchd is not part of the four targets of this distribution.
