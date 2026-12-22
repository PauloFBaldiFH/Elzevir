# Evolution of the operational panel after Milestone B

## Continuity decision

The functional and visual basis is Milestone B, commit `1045e117`, descended from Milestone A integrated by PR #252. The comparison was made against this tree. The main consulted in `79c3a3de` also contains later work of librarian management. The study is part of the executable panel and the operating contracts. The deployment continues with a TUI per institution, local administrative channel and server worker. The browser remains the team's workplace and the users of the catalog. [Previous diagnosis](operations-panel-assessment.md) · [Decisions](architecture/04-decisions.md) · [Definitions](architecture/05-implementation-decisions.md) · [ADRs 0004–0006](adr/) · ZZXZZ

The first adjustment of C is to make ** Schedules** a place where you can consult the local policy and external plans before deciding whether something needs to change. In B, the button opens directly a local retention form. The operator does not find out what is already programmed in the cloud. By entering the Cloud tab, he finds another navigation, with commands of a letter and editable IDs. Creating, checking uploads and daily calculation already have implementations. Rebuilding them in the TUI would create two responsible for the same operation.

## What the images show

The 36 images of the five folders in the package were examined. The thirteen proposals give good reading order to the tasks. 05 puts the agenda next to the editing, 06 separates connection and test and 07 associates provider and instruction. This distinction is more important than playing each box. In 08–09 the exchange risk appears only after choosing the file. In 10–12 there are two publishing paths and a later test. 13 ends the installation with a destination to continue. These screens depend on actual server states.

The nine original references record the passage of a technical list of sections to places recognizable by task. On the two conceptual boards, the color hierarchy works at a distance, but the icons and the number of columns would harm narrow terminals. In the three rejected, large dark rectangles separate titles and text with little indication of where to click. It is worth preserving the contrast, the button text and the distinction between primary, secondary and destructive already implemented in A.

In the nine recent images, the comparison of the dashboard (01), the controls (02–03) and the compact accesses (04) show the improvement in the location of the actions. Comparison and backup references (05–06) show that the selected file already organizes the flow. The details on wide screen (07) leave room without explaining the next providence. The accepted generic operation footer competes with the file result. The compact plant and explorer (08–09) give priority to the list and compress context and destinations. The current text of B uses “Local copy” in the summary. In polishing, check the label against the executable and link the next step to the receipt of the operation. [Evidence A](evidence/milestone-a/README.md) · [Evidence B, including bid and binary side by side](evidence/milestone-b/README.md)

## Review of Koha Nexus

Study revision `620735bbbfbb1260040d7960a7cb85bb771ce939`. The study began in `e2fc5db` with Textual screens, including demonstrations. The later tree records U1–U11 deliveries. U1–U2 show how translation, visible action since opening and stable positions reduce errors. U3–U4 separate pre-validation, current stage and completion condition. U5–U7 make the addresses navigable and say which computer came out of the test. U8 describes the range of recovery. U9–U10 review ports and distinguish catalogue and team paths. U11 demonstrates the value of preserving data and reviewing reach before a destructive operation. The combination of Koha, Tainacan and DSpace, WSL services and cron belong to the implementation of Nexus. [Study, reviews and catches](https://github.com/PauloFBaldiFH/koha.nexus/tree/620735bbbfbb1260040d7960a7cb85bb771ce939/docs/estudo-usabilidade) · [Manuals 02, 03, 08 and 09](https://github.com/PauloFBaldiFH/koha.nexus/tree/620735bbbfbb1260040d7960a7cb85bb771ce939/docs/manual/en) · [Recovery Scope](https://github.com/PauloFBaldiFH/koha.nexus/tree/620735bbbfbb1260040d7960a7cb85bb771ce939/docs/backups)

### Matrix of evidence and impact

All the references below Nexus use the revision set above. Python modules are related to `panel/kei_panel/`. Elzevir references use B and, unless specified, the files are `crates/elzevir-panel/src/` and the specs are in `docs/specs/operations/`. “Code” means reading the implementation. “Test” identifies automated verification. “PTY” means running binary on Linux. Discoverability assessments are inspection inferences. Employee measurement remains pending.

| ID | Nexus and observed behavior | Equivalent in Elzevir and baseline B | Problem for operator |
| --- | --- | --- | --- |
| 01 | Study §§2.1, 17, 26 and menus.py, fixed primary action and places per task (study/code) | dashboard, overview, ui::Scene, control panel, PTY A. Existing | Headers and gestures change when leaving the center. Confirm that the user returns to the starting point. |
| 02 | screens/save_backup.py, SaveBackupScreen and manual 03, destination selection and transfer (code/manual) | manual_backup, transfer and backup_center, backup and panel-operations, PTY B with collision. Partial | The path belongs to the host. At SSH, the operator may think the copy has already reached his computer. |
| 03 | webtransfer.py, TransferServer, browser transfer session (code) | transfer, isolation contract-http, PTY B covers the preparation of SCP. Temporary service absent | SCP requires client, path and machine identification. |
| 04 | schedules.py, collect/fill_times and cron.py, describe, schedule gathers sources, distinguishes calculation and last record (code) | operations_config and cloud_plans in binary, backup_center::footer and cloud_tabs_show_destination_quota_pending_status_and_bound_actions. Partial | Schedules lead to local edition. Names, destinations and time zone are scattered. |
| 05 | screens/cloud_remote.py, RemoteFormScreen, and screens/oauth.py, OAuthScreen, questions depend on the provider (code) | cloud:::CloudQuestion, operation_view::connection_rows, cloud/tools, cloud_provider_answers_are_masked_and_bound_to_the_current_question_revision. Partial | Requires to know shortcuts and IDs. Loopback link requires different route when the browser is on another computer. |
| 06 | screens/cloud_plan.py, PlanFormScreen and manual 03, destination and account visible in revision (code/manual) | cloud_plans::upsert/remote_files, backup_center::cloud_options, destination/digest retention and reconciliation tests. Partial | You need to know which plan, folder and file will be used even if the list updates. |
| 07 | Manual 03 and docs/backups/nexus-completo.pt-BR.md, temporary test and content inventory (manual) | restore_paths, ApplyRestore and ADR 0006, backup/panel-operations. Existing review, future isolated trial | The operator needs to understand what comes back, what key is needed, when there is stop and how to return after failure. |
| 08 | Study §§22, 25, 29, broker/src/provisioner.ts, configured address and perspective test (study/code) | address_view, tunnel_view, broker, address-access, isolation-http and address/broker tests. Partial | Assignment, connector process and HTTPS response can diverge. Differentiate catalog and team audiences. |
| 09 | screens/port_field.py, PortScreen and screens/install_flow.py, CheckReportScreen/CompletionScreen (code) | setup, initialization/configuration and init/service tests. Partial | First installation must identify existing institution, port and operational account and end verifiable access. |
| 10 | screens/diagnostics.py, DiagnosticsScreen, bridge.py, TaskOutcome, and manual 09, diagnosis by symptom (code/manual) | diagnostic_view, diagnostic, log-operational, health-local, export by CLI. Partial | Translate “the catalogue does not open” in a specific survey, with the scope of the report and next step. |
| 11 | Study §§24–25, windows/KohaEasy.Tray.ps1 and manual 08, test from Windows (study/code) | elzevir-tray, access_actions, service/distribution, PTY A for dispatch. Integration exists, native experience unknown in this essay | Open program, copy text, check HTTP and access through another computer have different results. |
| 12 | schedules.py, next_run, cron.py, Preset and manual 08, wider frequencies and administration (code/manual) | scheduler and operations_config, daily time IANA, an execution by civil date and retention by count. Weekly/monthly missing | Small libraries may need different cadence and retention. |
| 13 | Manual 09, search for symptoms and maintenance routines (manual) | diagnostic and administrative channel, health reading of the existing indexer. New administrative reconstruction action requires contract | Distinguishing late index, verification and intervention with cost of availability. |
| 14 | Study §§9, 12, 23 and 30, distinguish name of identity installation, adopt old installations (study) | installation by directory and key, ADR 0004–0006, backup/service. Partial recovery migration, multi-installation future | Preserve identity, key and ports when changing machines. Several units do not require various services. |
| 15 | 08 manual, menus.py and different system screens (code/manual) | Management of records/readers, librarian preferences and reports belong to the web. General administration of the OS out of scope | A second interface for collection, AI, reports or LGPD would increase the cost of training and permissions. |

### Decisions, dependencies and acceptance criteria

Priority P0 protects data and identity, P1 makes the main flow operable, P2 expands capacity and P3 enhances convenience. Relative effort small, medium or large. The following milestones depend on revision as the previous planning. “All” covers desktop, VPS and remote keyboard.

| ID | Destination and proposal, with alternative | Priority · effort · risk | Dependence, authorization and proof of acceptance |
| --- | --- | --- | --- |
| 01 | TUI, reuse Button/Scene and maintain action/back in stable position. Shortcuts as second path | P1 · small · low | A/B approved, cross-sectional in all. Tab and loose click on the same target, Esc, change of size and focus visible in ASCII/no color. |
| 02 | Host/TUI, identify server folder and offer home folder when accessible. Remote alternative is SCP watched | P1 · medium · medium | Existing B, refinement. Test Unicode path, without permission, collision, missing media and full copy on target computer. |
| 03 | Transient private service, only after drawing link to file, single-use authorization, expiration, limits and recovery. | P2 · large · high | Request decision before creating listener. Linux/Windows/SSH, prove cancellation, expiration, integrity and absence of permanent exposure. |
| 04 | TUI/service, local policy consultation center and external daily plans. Open editing explicitly | P1 · small · medium | First increment of C, all. Identify destination, retention and time/fuse or no policy. Cancel without writing and reread change by service. |
| 05 | TUI/worker, actual catalog selection and private rclone questions. Desktop open/copy link allowed, SSH explains loopback forwarding. Evaluate rclone authorize apart | P1 · medium · high | C, rclone checked and limited account. Test expiration, busy door, masked token, old response and cancellation. External test account to approve each provider. |
| 06 | TUI/worker, select by identity, review destination and send result. Alternative keep advanced manual choice | P0 · medium · high | C, ready connection and observed plan. Destination change after revision needs to refuse upload, remote failure preserves local file and history. |
| 07 | TUI/CLI, selector → authentication → scope → confirmation → receipt. Existing alternative is revision by CLI | P0 · medium · high | Restore mark, temporary directory and actual copy. Diverging key testing, file exchange and interruption. Separate full trial requires approval, isolation, disk budget and proven cleaning. |
| 08 | TUI/broker, parallel paths for own and free domain, DNS test, connector and HTTPS. Preserve the QR of the catalog already implemented in sharing::public_url/qr | P0 · medium · high | Address mark, test domain and publication authorization. Test DNS failure, active tunnel with failed HTTPS checks and restricted staff access. In ASCII and when QR does not fit, check the textual alternative. |
| 09 | TUI/composition, prelight prior to recording, access profile and completion with real actions. Alternative CLI init existing | P1 · medium · high | First access mark, Linux and Windows. Busy port, existing installation, cancellation and restart should not lose data. |
| 10 | TUI/CLI, choose symptom and show specific observation, test and action. | P1 · medium · medium | Diagnostic mark. Validate exported file, absence of credentials and accessible destination. New external notification needs authorization and delivery contract. |
| 11 | Host, detect graphical shell capacity and tray. Keyboard navigable alternative, selectable text and source scan | P1 · medium · low | Cross-check with real customers. Confirm opening, collage and HTTP separately and register which machine you checked. |
| 12 | Native service, distinct proposal for new frequencies, retention band, band and retry. Alternative daily policy already supported | P2 · large · high | Architectural approval before implementation. Specify end of month, summer time, migration, shutdown, competition and protection of the last copy. |
| 13 | TUI/CLI, first reading diagnosis. Index intervention only with defined command and privilege | P2 · medium · high | New command approval if necessary. Prove impact, lock of institution, interruption and final report. |
| 14 | CLI/TUI, test machine change with native copy and separate key. Current alternative is assisted procedure | P2 · medium · high | In the restoration framework, test preserved origin, isolated destination, revised access and schedule. Multi-installation accurate product decision and ADR. |
| 15 | Web for librarian management, external backend for VPN and firewall. In the TUI just open the authorized destination | Out · without implementation | Preserve HTTP isolation and privilege separation. Test catalog publication with team access still restricted. |

## Implementation and validation

1. **C, agendas.** View read policy and external plans. Differentiate unavailable server, unknown policy, no scheduling and unplanned cloud. Analyze the actual local operation with click, cancel, edit and reread PTY.
2. **C, cloud.** Identify the provider in the installed catalog, answer current session questions, test the connection and identify the temporary object. Take a connection ready for plan creation. Run through execution, history and recovery from the selected connection and file. Preview and last execution need data attributable to the plan. If the contract does not provide them, display the available information. Evaluate OAuth desktop and SSH separately before declaring support.
3. **Restauration and migration, then addresses, diagnosis and first access.** Link revision and execution to the same file and institution. Before publishing on the internet, confirm who you can access. Before installing or updating, consult service and disk. Display the result and a next action based on what has been observed. Wait for the expected revision of each milestone.
4. **Transversal revision.** Rehearsal on 80×24, 100×30, 120×30, 160×45, 180×50 and 200×60, long names, accents, ASCII and colorless palette. On a large screen approach detail and action, in compact keep main action visible and page the contents. Validate wheel, scroll per page, click/drop, focus after return and no effect when resizing with pressed button.

| Environment | Entry, presentation and selection | Open, copy, tray and authenticate |
| --- | --- | --- |
| Desktop Linux | SGR mouse and hover depend on the emulator. Review keyboard, ASCII, local folder and permissions | Test real manager and browser, tray available and paste in destination. OAuth loopback in the correct host. |
| Linux headless | Host Folder Keyboard and Explorer. Check available action even without hover | Show path and URL and prepare SCP. Presence of OSC 52 alone does not prove copying. |
| Native Windows | Test Terminal/PowerShell, Unit/UNC paths, Unicode, events and scale | Validate service under limited account, open Explorer/navigator, tray and callback into test account. |
| WSL2 | Identify Linux filesystem and Windows mount point. Test WSL selection, focus and restart | Test access from Windows. Publication, tray and callback depend on the side that executes them. |
| SSH/VPS | A mouse with SGR can work without hover. Tab/Enter, Esc and paste path need to suffice | Operator browser and server directory are distinct. SCP or loopback forwarded, no public callback. QR of the configured catalog depends on space and Unicode. |

### Tasks for evaluation with people

Deliver each task without specifying menu or key. Use test institution, private key and test domain. Note per participant success without help, clicks, screens, mandatory keys, time to recognize status, hesitations, errors, requests for help and observed consequence. Repeat on desktop and VPS. The goals below are route checks, not human results.

| Unguided task | Observe and prove | Evidence available at the base |
| --- | --- | --- |
| Start, identify health, open catalog and team | Identifies institution and recipient, distinguishes HTTP response opening request | PTY A and local probes, pending graphical client |
| Create, choose folder, take copy to another device and locate key | Real creation, hashes on both ends, no destructive collision. Name of which machine is the folder | PTY B for copy in the host and preparation of SCP, second pending host |
| Connect Google Drive and set up a daily copy | Differentiate authentication, write test and first backup checked. Can see destination, time zone and retention before saving | Provider configuration tests and policy. Foreign account pending |
| Find failed and restore chosen file | Identifies step, chooses key, recognizes unavailability and manages to cancel before exchange | Recovery tests and receipts, pending human exercise |
| Publish catalog and keep staff restricted | Understands the address, result of the verification and origin of the test | Probes and adapters, domain/real client pending |
| Update and request support | Identifies preconditions and result, generates sanitized report without including key | Local tests and CLI, pending native service approval |

Accounts of incidents and human clicks remain open. Previous diagnosis records 87/92 Nexus tests approved in this host and five explorer timesouts. Replay with accessible folder distinguished a limitation of fixture. Catches A/B, PTY and Elzevir suite provide stronger operational evidence than a model and cover different parts of the experience. An accepted OAuth, Windows, production restoration or external DNS requires corresponding exercise.

## Result of the first increment of C

PR #275 integrated Milestone B into `0b509cd9`, with `1045e117` as second parent. C branch incorporated this base. The checks for this increment are in the continuity record. [P.R. of Milestone B](https://github.com/PauloFBaldiFH/Elzevir/pull/275) · [Catches, tests and limits of Milestone C](evidence/milestone-c/README.md)

The 04 opportunity already has consultation before editing, modification observation by another client and revision of execution linked to the plan, connection and folder. 05 has gained searchable catalog and mouse access to provider questions. The review of the test facility has encountered two distinct problems. The managed tool was unavailable in the host and the catalog returned by the distribution rclone contained compound names that Elzevir refused. The second was corrected and played with the actual executable, from discovery to testing a private disk connection. The authorization of external accounts, remote browser validation and session recovery still need to be tested on their own.

| Played Task | Measure in executable | What the route allows you to complete |
| --- | --- | --- |
| View schedules from the overview | 2 clicks, in Central Backups & Schedules | No writes. The operator reads time, time zone, retention, and folder before choosing to edit. |
| Edit the time and time zone from the schedule view | 4 clicks, to edit, focus the time, focus the time zone, and confirm. | The value observed by another client corresponds to the completion. Esc or Cancel preserve the policy. |
| Search and open provider configuration from connections | 2 clicks, in New connection and in the result line, with optional typing to filter | The form opens with the chosen type. The test used actual public cache catalog and cancelled before authorization. |
| Pause and reactivate an existing plan | From the selected plan, 2 clicks to pause and confirm. To reactivate, 4 clicks with time and time zone typing | CLI confirmed the same identity, connection and folder. A concurrent retention change was also preserved after the TIU refused the old revision. |
| Create a plan from the Plans tab | 2 clicks to get to the form, in New plan and in the connection by name. After filling in the fields, 1 click Confirm | The service assigned the ID. CLI reread connection, folder, retention, time and time zone. The selector also accepts keyboard. |
| Consult the result of an Schedule plan | 1 click on plan name | The revised request ended with failure and the TUI identified the corresponding attempt. CLI verified the local encrypted file by the work ID. |
| Investigating discovery failure without managed rclone | From the connection page, 3 clicks, on View Providers, Confirm and Cloud History | The worker's record distinguishes failure of completion. The test proved the result by CLI. |

The additional external study consulted the distributed help with rclone. `rclone authorize --help` describes the use of a machine with browser for installations without a graphical environment. `rclone check --help` describes source verification and destination without file change. TUI now guides the opening of the link in the appropriate host and forwarding loopback to those using SSH. The test with an external account shall verify the return of the authorisation, the writing test and the verification of the copy. The official pages of Cockpit, Restic, GNOME Files and rclone returned HTTP 403 in this environment. The conclusions on visual interfaces are based on Nexus reference, usability study, 36 images delivered and Elzevir executions.

## Continuity after Milestone C

PR #300 has integrated Milestone C. Milestone D covers the opportunity 07 with file and key selection by mouse, validation, scope review and host receipts. The personal installation trial has recovered the configuration of the copy and confirmed the response of the server restarted. The replacement by the TUI in personal installation and the creation of an isolated test function have their own proposals for revision. [Comparison with proposals 08 and 09, tests and to-dos](evidence/milestone-d/README.md)

## Continuity of Milestone E

The PR #304 integrated Milestone D into `be79b410`. Milestone E meets the 08 opportunity. The operator chooses between free address and own domain, reviews the scope of the publication and consults the evidence of registration, connector, local HTTP and public HTTPS. In terminal, the test library responded to the two local probes. The explicit query in installation without registration produced a failure receipt. External publication and separate diagnosis of DNS, connection and TLS have their own approval conditions. Milestone F starts with the experience of first access after the review of this milestone. [Comparison with references 10 to 12, reproduction and to-dos](evidence/milestone-e/README.md)

## Milestone F and the next review

The first-use wizard now ends with a review and an explicit service decision. The terminal exercise follows the operator into the live staff site and checks how an invalid installation is diagnosed. The next architecture study covers storage and tunnel adapters independently. Its acceptance criteria and the remaining cross-platform checks are recorded with the [Milestone F evidence](evidence/milestone-f/README.md).


## Current acceptance scope

This section supersedes the historical milestone proposals above. Keep operational
tasks in the single Rust binary and library work in the web interface. The
panel tests local HTTP and can publish with the server's own HTTPS or through the library's own
tunnel. The operator controls DNS, the router, the firewall, any reverse proxy and the account
at Cloudflare.

### Order of the deliveries (2026-12-21)

Paulo asked for the panel to become the easy way to install, publish, copy and
recover a library, and chose the way to the internet: **direct publishing with the
server's own HTTPS first, then a tunnel in the library's own Cloudflare account**.
Names under `elzevir.app` wait for a separate decision. This replaces the earlier
sentence that kept tunnels out of scope.

| Order | Delivery | What it gives |
| --- | --- | --- |
| 1 | One frame for every section (#1544) | [Screens of the panel](specs/operations/panel-screens.md): the same places, words and way back everywhere |
| 2 | Backup schedule (#1547) and failed runs | [Days of the week, missed and failed runs](specs/operations/scheduler.md), next run and last failure in view |
| 3 | [Restore on a new installation](specs/operations/backup.md) | Start from "I already have a backup", with no empty library first |
| 4 | Files and folders | One picker on every screen, the Windows file type, measured compression levels |
| 5 | [S3 connection](specs/operations/cloud.md#remote-folder-google-drive-an-s3-bucket-or-webdav) | A short wizard for S3-compatible storage |
| 6 | [Direct publishing](specs/operations/publishing.md) | Built-in HTTPS, explained router steps, nothing opened without consent |
| 7 | [The library's own tunnel](specs/operations/tunnel.md) | In the library's own account, never in the project's |
| 8 | [Updates from GitHub](specs/operations/distribution.md#personal-installation-update) | Install from the panel in every installation, each step in view, return to the previous version when the new one fails |
| 9 | [Google Drive](specs/operations/cloud.md#google-drive) | A link that the person opens to allow it, without requiring `rclone` |
| 10 | [Backups of another computer](specs/operations/cloud.md#backups-of-another-computer) | A new computer finds the backups of the lost one in the remote folder |
| 11 | [One page for the cloud](specs/operations/cloud.md#the-cloud-page), first findings of the audit | The built-in services come first and `rclone` is one optional button; Home names the next step of protection |
| 12 | [Time zone of the library](specs/operations/panel-screens.md#3-time) | Chosen in Settings, for a server whose clock is in another zone |
| 13 | [Local network](specs/operations/access-addresses.md#7-the-access-section-of-the-panel) | One question instead of a technical address, and the address to type on the other computers |
| 14 | [Restore in one place](specs/operations/backup.md#choosing-the-backup-in-the-panel) | The list opens first, the review names the library and the day, and a running server stops, is checked again and starts from the same page |
| 15 | [Restart from Settings](specs/operations/panel-screens.md#6-what-each-section-answers) | What was saved offers its restart in place, and a backup made with the server stopped appears in the panel |
| 16 | Names under `elzevir.app` | Only after Paulo decides |
| 17 | Final audit | Both systems, SSH, sizes and people |

Limits that hold in every step:

- No port is opened, no service is published and no DNS record is created without
  the operator's explicit consent on the screen.
- Library tunnels never live in the project's Cloudflare account, and no
  administrative credential of `elzevir.app` ships in the binary.
- FerroTunnel and Tailscale are not used.
- Remote deletion and retention stay off by default, and opening a backup never
  starts a restore.
- Tests use disposable, local environments. A real account, a real DNS record or
  an external test needs Paulo's word each time.

### Evidence and remaining work by area

| Priority | Area and evidence | Remaining work |
| --- | --- | --- |
| 1 | WebDAV recovery. PRs #902, #914 and #922 cover receipt history and Windows cleanup. Multipart recovery checks space before the first part. Tests cover simulated capacity limits, redirected folders and reused Unix staging names. | Exercise real Windows quota exhaustion and volume loss on disposable storage. A forced exit during final copying can leave a private-data-bearing `.partial`. Never sweep the folder or reuse these files. |
| 2 | [OpenDAL WebDAV](specs/operations/cloud.md) uses 8 MiB objects up to 8 GiB per archive. The [loopback HTTPS test](../e2e/webdav-upload-restart.py) kills the worker before acknowledgement for a single object and during the second of three parts. It checks retries, a lost marker acknowledgement, corruption, missing data, offline restore and search. Two writers can share identical bytes. A conflicting write preserves the existing object and issues no receipt. | Servers must honor conditional PUT. Check provider behavior before deployment. Retrying a download starts over. Keep remote deletion off by default. |
| 3 | [Local backups](specs/operations/backup.md) use Zstandard without a password. In an isolated Linux profile, GIO associated a verified `*.elzevir.zst` with the backup icon, left other `.zst` files alone and reverted on launcher removal. | Linux opens a backup with a double click and Windows with a right-click command, [without taking over unrelated Zstandard files](specs/operations/backup.md#opening-a-backup-from-the-file-manager); see the command on a native Windows desktop. S3 was proven against a local Garage server; R2, B2 and Amazon S3 still need a trial with an authorized account. Preserve legacy readers and plans during migration. |
| 4 | Linux terminal exercises in `tools/panel` cover setup, staff sign-in, local HTTP checks and service loss, backup creation, scheduling and personal restore. At 80×24, cancelling a WebDAV upload sent nothing. Confirmation produced one verified copy. During recovery, replacing the destination triggered a folder warning. Retrying in another folder recovered identical bytes. | Repeat the complete journey on native services and SSH, including rollback and post-restore search. Review mouse and keyboard use, resizing, both languages and compact terminals with operators before final acceptance. |

**Linux size check.** A debug CLI sent and retrieved 8 GiB over loopback
HTTPS. Each of 1,024 synthetic 8 MiB blocks began with its little-endian
64-bit index, followed by zeros. The recovered size and SHA-256 matched.
Peak client RSS was about 86 MiB for `storage put` and 75 MiB for
`storage get`. Temporary allocation sampled every 50 ms reached about 8 GiB
in each direction. An extra byte caused rejection before any PUT. These
measurements exclude database verification, the server and filesystem caches.
