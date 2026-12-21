# Handoff: restore on Windows without administrator rights

**Goal:** a personal installation on Windows restores a backup from an ordinary
PowerShell or panel; an institution run by a service refuses early and says what to do
(Paulo, 2026-12-21). Done when the checks pass and the Windows proof has run.

**Done:** `restore_access.rs` (who keeps the private folders), the owner form of the
ACL in `windows_acl.rs`, the callers, the specifications (`backup.md`, `service.md`),
and `tools/test-personal-restore.ps1`, called by `main.yml`.

**Next:** read the run of `.github/workflows/tmp-personal-restore.yml` on this branch,
fix what it shows, delete that workflow and this file, run every check, open the pull
request ready for review.

**Decisions:** no `/setowner` for the owner form, because an ordinary account cannot
give a folder away; the replaced server configuration takes its folder's permissions
in a personal installation, because `icacls /restore` may need a privilege; grants that
cannot be read count as a service installation.

**How to check:** `cargo nextest run -p elzevir --bin elzevir`, and on Windows, elevated,
`./tools/test-personal-restore.ps1`.
