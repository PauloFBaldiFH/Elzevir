# Milestone A — visual review of the Elzevir panel

> The PNG screen captures this page used to link were removed from the repository on 2026-12-21, because evidence is kept as text (see "Evidence without images" in `CLAUDE.md`). The labels below remain as a record of what was captured. The images are still in the git history before that change.

The executable overview brings together service status, copy protection, access and updates. The pending visual decision is the approval of this dashboard and its controls before starting Milestone B.

## Screenshots of the running panel

| What to review | Open Image |
| --- | --- |
| Dashboard complete and comparison with the main proposal | Execution in 160×45 · Proposal and implementation side by side |
| Density and hierarchy against the two conceptual boards and the three rejected screens | Visual comparison |
| Reading in intermediate window | 120×30 |
| Fixed actions, scrolling and addresses in the compact window | 80×24 when opening · ♪ After you roll ♪ |
| Empty installation opening and backup confirmation | New installation · Mouse Open Dialog |
| States of the component used on the screens, in the demonstration gallery | Focus and hover · Pressed button · Simulated error result |

Captures were obtained from Linux binary with a temporary library. The test opened a pseudoterminal, sent SGR mouse events to Crossterm, read ANSI output, and rastered cells with pyte, Pillow and DejaVu Sans Mono. Images identified as proposed, inspiration and previous result in comparisons came from the attachment. Colors and the ratio of cells may vary in the operator terminal emulator.

The wide grid keeps the four status cards at the top, the metrics and service actions in the center and the accesses just below. The table includes six destinations to distinguish catalog and staff on the computer, network and internet. In 120×30 the wheel or button **Scroll down** reveals the rest of the table. In 80×24 the cards pass to two columns, the central panels pile up and the shortcuts remain visible.

## What's changed?

| Area | Implementation and evidence |
| --- | --- |
| Reused contracts | `Snapshot`, `Operations`, `Form` and `Worker` remain responsible for observations, confirmation and delivery to the administrative channel. The `dashboard_reports_a_published_backup_even_after_an_export_failure` test verifies the independent states of local copy, order, export and cloud. |
| Shared control | `ui::Button` draws and records the same surface. `ui::Scene` captures press, gives release, manages focus and invalidates targets that leave the screen. The dialog uses the same button in the options, confirmation and cancellation. The interaction tests are in `ui/mod.rs` and `runtime.rs`. |
| Dashboard | `overview.rs` organizes measurements and actions using visible geometry. The only new measure of the collector is the ability of the file system. The protection color depends on the cataloged copy. HTTPS color depends on the public route test. |
| Next operations | The shortcuts open current flows. The backup center, the explorer, the restore assistants and Cloudflate and the complete recast of the first access follow in their respective milestones. |

## Checked journey

1. Opening and leaving a new installation preserved the absence of the database. The test then created a fictional institution and started a loopback server on a dynamically assigned port.
2. Press **Create backup** and release out cancelled the gesture. A full click opened the dialogue. Click on the background was contained by the modal. After reducing from 160×45 to 80×24, **Cancelar** closed the dialogue and the history remained empty.
3. Two clicks, one to open and one to confirm, produced a single completed work. CLI checked the encrypted file with the recovery key exported out of the institution folder.
4. In 80×24, the wheel and **Scroll down** reached the addresses. **Copy** issued OSC 52 with the URL observed. **Test local accesses** confirmed catalog and staff by HTTP. The browser was unavailable in this environment. Effective recording in the clipboard depends on the terminal accepting OSC 52.
5. In the English panel and ASCII mode, the test glued a long entry with accent, checked its suffix, reduced the terminal below the minimum with the dialogue open and cancelled when returning to 80×24. In the gallery, checked block of the controls unavailable and occupied, activation by Tab and Space and return of a simulated action.

The test was local on Linux. Opening a graphical browser, native Windows interaction and public DNS/HTTPS validation are out of this evidence. Measurements come from the host visible to the process. The panel indicates the observed database size. The current collector does not provide separate sizes from the index and digital objects.

## Reproduction

At the root of the repository, with the project toolchain and an interactive terminal, these commands open the selected installation panel and the gallery. Replace the configuration path for the installation you want to observe.

```sh
cargo build -p elzevir --locked
target/debug/elzevir panel --config /caminho/da/biblioteca/server.toml --lang pt-BR
target/debug/elzevir panel --demo --lang pt-BR
```

In the demo, click **Control Gallery**. To repeat the automated proof on Linux, use a Python with the `pyte` and `Pillow` packages and the DejaVu Sans Mono font. The script creates its own temporary installation and accepts an output directory for the captures.

```sh
python3 tools/panel/capture_dashboard.py --output /tmp/elzevir-marco-a
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo xtask ci
cargo nextest run --workspace --locked --run-ignored all
cargo deny check
```

## Result of this implementation

Nextest ran **1,085 tests**, all passed, including those marked as optional. The PTY trial passed in both translations. `public_staff_uses_the_advertised_staff_path_and_respects_remote_opt_out` covers the public URL with path `/equipe` and the lock of the controls when the broker informs remote access of the disabled team.

Formatting, Clippy, and `xtask ci` have passed. `cargo deny` dependencies checks have gone on advisories, prohibited versions, licenses, and origins. The tool has reported warnings of duplicate transitive versions and unmatched advisories exceptions. Cargo has also registered a notice of future compatibility of `proc-macro-error2` transitive dependency.
