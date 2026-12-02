# Mark C — Cloud Schedules and Connections

Continuity of the consolidated proposal. PR #275 has integrated Milestone B into the main in `0b509cd9`. The working branch is `codex/painel-marco-c`. The study commit is `9cfb0625`, the agenda center and cloud navigation are in `0bf0c92d`, the catalog correction in `47285011`, the setting of the compact terminal reading in `71b0e0b9` and the protected edition of the plan agenda in `d4120873`. [Study and matrix of priorities](../../operations-panel-roadmap.md) · [Panel contract](../../specs/operations/operations-panel.md) · [Cloud Contract](../../specs/operations/cloud.md)

## What the operator can do

- Open ** Schedules** to view the local agenda and external plans. In local policy, check destination, quantity, time and time. On a large screen, the recent activity groups server backup receipts. Editing part of the observed policy. If observation is missing or changed before confirming, the panel requires a new read.
- Select a plan and review the destination before running, edit retention or pause the schedule. To reactivate it, choose a new time and time zone. Confirmation shows the connection and folder, which remain linked to the plan. Selection survives reordering the list. Changing the connection or folder invalidates the selection. Queries and cancellations leave the queue intact.
- Browse by Connections, Plans, Cloud and History using click or Tab/Enter. Consult providers, filter the catalog by name or description, open the configuration with the type filled, answer the provider's question, and review operations. The wizard preserves session validations, private rclone options, and the existing administrative channel.
- Create a plan in **Nuvem → Plans → New plan**. The list shows the name and provider of the ready connections. The service assigns the ID when confirming it. The operator chooses the subfolder, retention, time and time zone. The review requires that the chosen connection remains available.
- Refer to the last attempt of the plan on ** Schedules** or on the **Planos** tab. The TUI shows the status of the work and the time of the request on UTC. A receipt with an old or no registered destination brings this indication. The history is limited to the 64 works retained by the service.
- Read the discovery failure in the history. Actions that depend on the service available have protection also on the keyboard. Long cloud panel descriptions break in lines and the paginator uses the amount of lines effectively drawn.

## Before and after in executable

| Course | Evidence and conditions |
| --- | --- |
| Mark B, before the change | [Schedules open a form](before-schedules.png) · [Previous Cloud Area](before-cloud.png) |
| Organisation | [160×45](schedules-160x45.png) · [80×24](schedules-80x24.png). Policy recorded by the panel and reread by the server CLI. |
| External plan | [Plan selected in 160×45](selected-plan.png) · [80×24](selected-plan-80x24.png) · [Widescreen Editing](edit-plan.png) · [Compact editing](edit-plan-80x24.png). The review shows name, retention, time and time zone. |
| Guided creation | [Connection choice](select-plan-connection-80x24.png) · [Review of the new plan](new-plan-80x24.png). CLI reread the identity of the connection and the policy recorded by the service. |
| Result of the attempt | [160×45](plan-last-attempt.png) · [80×24](plan-last-attempt-80x24.png). Sending failure in the test with the local encrypted copy authenticated by CLI. |
| Cloud Center | [160×45](cloud-160x45.png) · [80×24](cloud-80x24.png) · [Registered failure to consult providers](cloud-query-failed.png). The test installation starts without connections. |
| New connection | [Can not open message](provider-filter.png) · [Compact Search](provider-filter-80x24.png) · [Configuring with the chosen provider](provider-review.png). Images show selection and revision. No Google account has been authenticated. |
| Comparison with visual intent | [05–07 proposals next to executable screens](comparison.png). In 80 columns the local schedule is above the list of plans. The catalog has filter and focus per line. |

## Exercised operations

1. **Binary and service on PTY Linux.** An exclusive institution was initialized, the service heard in loopback, and the test sent SGR clicks to press and drop. Open the page and cancel the form preserved the original policy. The edition defined 23h59 in America/Sao_Paulo and another connection to CLI read both values. 80×24, 100×30, 120×30, 160×45, 180×50 and 200×60 were verified. After the stop, the click and shortcut refused to edit an unknown policy.
2. ** service failure and cache reading.** The actual catalog query generated a server job. The official installer of the managed rclone was also exercised in a disposable institution. The receipt was failed and the tool remained unavailable in its protected directory. To exercise separately the case of an installation with a previous catalog, the trial only loaded the public output of `rclone --config /dev/null config providers` in the temporary institution cache. The search, the click on the Drive line and the cancellation ran in the TUI. The queue was checked before and after.
3. **Real rclone in the integration test.** On Linux, the optional test uses the distribution executable in `/usr/bin/rclone` and the same methods of discovery, configuration, response and testing of the worker. The catalog of 46 providers of this version includes names such as `google cloud storage`. The test initially failed because Elzevir refused the entire list. With the correction, created a private alias-type connection to a disposable directory, answered the real question about the destination, sent and checked the test file and removed it. A pre-existing file in the destination retained name and content. Another integration test covers shipping, listing, download, byte comparison and digest conditioned removal. Production torque continues to require the registry and hash of the managed executable.
4. **Regressions A and B.** The scripts exercised encrypted file creation, cancellation and resizing with open modal, file identity upon arriving another copy, export of the key with private access, unoverwritten collision, export with stopped server and preparation of the SCP command. The SSH test between two computers remains pending.

5. **Schedule for an existing destination.** The script created an alias with the real rclone, confirmed that it listed a preexisting file and prepared the registration of this destination at the temporary institution. In the first round, the creation of the plan passed by CLI and the worker. In the current round, the script opens the TUI selector, runs the connections with Tab, selects with Enter and cancels with Esc. Then create the plan with the mouse and check the values persisted by another client. At the TUI, canceling the break preserved the previous time. Confirming withdrew the daily schedule. Reactivate saved the new time and time zone in the same plane, connection and folder. While a new form was open, another client changed the retention to 12. The TUI refused to save the old review and CLI confirmed the retention of 12. The preexisting file kept its contents.

6. **Receipt by plan.** Canceling execution left the queue untouched. The following confirmation created a job with the identity of the selected plan, connection and folder. The job ended in failure in this environment because managed rclone was unavailable. TUI displayed the order result and time in 160×45, 80×24 and 80×18. In the smaller size, the trial opened the review of the execution and left with Esc. CLI authenticated the local copy of the same ID with the temporary institution key. Regression tests cover history without consultation, without attempt of the plan, with previous destination and with old records that only identify the plan, even when the clock retreats.
7. **Authorization Guidance.** A presentation test exercises the instructions in English and Portuguese with a fictitious address. The temporary link of the rclone appears in Connections while the authorization is active. The terminal connection is oriented for local forwarding by SSH. The Cloudflare connector authorization links appear in Addresses. The test does not use external accounts.

## Reproduction

For PTYs you need Linux, pyte, Pillow and DejaVu fonts. Institutions and data used by scripts are temporary. The schedule script accepts an executable B by `--binary` and the `--baseline` flag to get previous images. The `--catalogue-program` option provides a real rclone to prepare disk aliases. It also allows you to exercise a catalog already available in cache when the service discovery fails.

```sh
cargo build --locked -p elzevir --bin elzevir
python3 tools/panel/capture_schedules.py --output /tmp/elzevir-agendas --catalogue-program /usr/bin/rclone
python3 tools/panel/capture_dashboard.py --output /tmp/elzevir-dashboard
python3 tools/panel/capture_backups.py --output /tmp/elzevir-backups
cargo test --locked -p elzevir --bin elzevir installed_provider_catalogue -- --ignored
cargo fmt --all --check
cargo nextest run --workspace --locked --run-ignored all --no-fail-fast --test-threads 4
cargo clippy --workspace --all-targets -- -D warnings
cargo xtask ci
cargo deny check
```

## Workspace Verification

The workspace at the base of PR #275 has passed the full suite of 1,296 tests, including optional trials with rclone. Layer checking, artifact generation, file size limit, deviations and preferences of Koha integrate `cargo xtask ci`. Formatting, Clippy and cargo-deny complete repository validation.

## Delivery Limits

The external cloud approval depends on functional managed rclone and an authorized test account. The local scenario does not measure OAuth, token renewal, provider latency, SSH callback or the browser on the library computer. Native Windows, WSL2, graphical desktop and employee tasks remain in the accepted matrix.

To display the next scheduled execution, the panel needs to know the next eligible date calculated by the service. Today the queue keeps the civil date already claimed by plan, but the query channel exposes only the policy and recent jobs. The proposal is to design the next eligible time from the scheduler rule and test it with change of time zone, summer time and restart. This extension of the contract is for review. The proposals for other frequencies, browser transfer and complete restoration trial are in the study for own decision. Milestone D starts after the review of C.
