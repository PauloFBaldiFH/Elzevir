# Milestone F · First use and installation diagnosis

> The PNG screen captures this page used to link were removed from the repository on 2026-12-21, because evidence is kept as text (see "Evidence without images" in `CLAUDE.md`). The labels below remain as a record of what was captured. The images are still in the git history before that change.

The operator chooses a language and reviews the institution, administrator login, profile, data directory, configuration path, listening address and available space. Returning to an earlier step keeps the draft editable. Creating the library and starting its service are separate decisions.

Previous wizard · Design reference · Language choice · Review in 80×24 · Review in 160×45 · Completion · Diagnosis

## Functional and consistency review

The Linux terminal exercise creates an isolated institution with a random password. It cancels once, switches languages, pastes the institution name, verifies password masking, revisits the review, checks the destination before confirmation and reads the resulting TOML. It explicitly starts the service and signs in through the staff HTTP interface. A separate invalid configuration opens a specific diagnosis and remains byte-identical after exit.

Run `cargo build --locked -p elzevir` and `python3 tools/panel/capture_first_use.py --output /tmp/first-use` from the repository root. The capture scripts use Linux PTYs, pyte, Pillow and DejaVu fonts. Native Windows, graphical desktop launch, remote SSH, external accounts and public DNS still need acceptance on those platforms.

## Remaining design decisions

Keep the TUI actions tied to operator tasks and observable outcomes. For storage, show connection authorization, write access, uploaded data and verified backup as distinct states. For publication, show registration, connector health and external HTTPS separately. Include cancellation, lost connectivity, stale state and recovery in the final cross-screen review.

Evaluate Apache OpenDAL behind the existing storage operations first. Verify provider-specific authorization and token refresh, remote listing and pagination, streaming upload and download, digest verification and safe retention. The proof should restore an existing encrypted backup using its separate key, then exercise a scheduled upload and recovery after interruption. Inventory existing rclone connections and test migration and rollback before changing the default.

Evaluate the embedded Cloudflare Tunnel separately. The crates.io index lists unycfd-libcfd 0.3.0 as yanked. Establish the maintained source, reason for withdrawal and a supported release before adopting it. Test tunnel reconnect, credential isolation, service restart and public catalog reachability with the staff route protected. Domain registration, DNS changes and credential rotation require their own acceptance even if the connector runs successfully.

## Cross-screen results on the merged base

| Area | Observed in the Linux terminal |
| --- | --- |
| Dashboard | Mouse press/release, keyboard, modal cancellation, resize, scrolling, local HTTP and a verified encrypted backup. |
| Backup center | Two real archives, selection by ID, collision protection, recovery key, offline export and history. |
| Schedules | Cancel preserved the policy. A mouse edit was read back through IPC. An offline institution refused edits. Managed provider discovery reported failure on this host. |
| Restore | Mouse selection of archive and key led to verification and review. The personal CLI restored the configuration and the restarted service answered IPC. |
| Addresses | Both publication routes were reachable by mouse and keyboard. Cancel produced no job. Local catalog and staff endpoints answered. An unregistered institution produced a failed lookup receipt. |

The main consistency gap is the handoff between a successful local check and proof on another machine. The final acceptance run should pair a desktop operator with a remote SSH client, check clipboard and keyboard focus in both, and verify what an external visitor and a staff member can actually reach.

The second schedules run supplied the installed rclone catalogue. Pause, resume and stale edit rejection passed. A failed delivery retained a verified archive. External OAuth and a successful remote delivery remain outstanding.

On the merged base `2e6fce53`, all 1,450 workspace tests passed with ignored tests enabled. The repository CI checks also passed, including links, Fluent parity and English documentation.
