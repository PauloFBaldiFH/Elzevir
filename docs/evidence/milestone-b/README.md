# Milestone B — backup center

> The PNG screen captures this page used to link were removed from the repository on 2026-12-21, because evidence is kept as text (see "Evidence without images" in `CLAUDE.md`). The labels below remain as a record of what was captured. The images are still in the git history before that change.

The route starts in **Backup Center → Create backup**. The institution keeps the encrypted copy in the managed folder. Choosing another folder also requires an export. Each copy has its own identity, which accompanies the operator when opening details, checking, exporting or preparing SCP.

## Captures of the running panel

| Screen | What to check |
| --- | --- |
| Central in 160×45 · 120×30 · 80×24 | Two real copies. Selection of the oldest reveals your file and export result. |
| Manual backup in 160×45 · 80×24 | Folder navigation, editable path, subfolder creation and file selection. In 80 columns, **Locals** and **Format and space** open the respective panels. |
| Conclusion · Prepare SCP | Path, size and verification in creation. The preparation of the command uses the selected copy and the SSH destination entered by the operator. |
| Failed to export · History | Destination already contains a file of the same name. Local copy confirmation and export error appear separately. |
| Proposals 02–04 next to the terminal | The proposals provided appear to the left. To the right, each image was captured from the executable. |

In comparison with the proposals, the explorer keeps the three regions on a large screen. On a compact screen it gives priority to listing. The completion keeps the key recovery next to the verification options and groups the transfer actions by file. In the history, old receipts without artifact identity appear as general operations. The daily schedule comes from the institution's policy. The effective time of the next execution and the duration of the last backup are not available in the consulted contract.

## How the flow was validated

The test uses Rust binary, a temporary institution, the loopback server, and a Linux pseudoterminal. Clicks are pairs of pressing and dropping events at cell coordinates. Captures reproduce the cells received from the terminal.

1. Cancel creation leaves work history empty.
2. Paste an absolute path, create a subfolder and choose **Create backup** generates managed copy and additional copy. The trial compares hashes SHA-256.
3. The panel exports the key to a private file. CLI uses this key to authenticate the exported copy and verify database integrity.
4. With the details open, CLI asks for a second backup. The SCP command maintains the name of the first one. When trying to export it again to the busy destination, the test checks the failure and compares the bytes of the two existing files.
5. **Check file** starts work with the identity of the first backup. The test waits for the completion receipt, selects the oldest copy line and confirms the selection after resizing the screen.
6. With the server stopped, the shortcut **e** opens the explorer to export the retained copy to another destination. The test compares its bytes with those of the local copy.

The panel reuses the catalog, native verification, server works, host receipts and unoverwritten file publishing. The explorer consults background folders. The `fs4` and `jiff` dependencies already integrated the project tree and provide available space and modification date.

## Reproduction

Run the commands at the root of the repository. Terminal trials use Python, `pyte`, Pillow and the source DejaVu Sans Mono.

```sh
cargo build -p elzevir --locked
python3 tools/panel/capture_backups.py --output /tmp/elzevir-marco-b
python3 tools/panel/capture_dashboard.py --output /tmp/elzevir-marco-a
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo xtask ci
cargo nextest run --workspace --locked --run-ignored all --test-threads 4
cargo deny check
```

The test simulates the indication of SSH session and checks the prepared command. Transfer to another host, folder opening on a graphical desktop, native Windows browsing, and authenticated sending to a cloud provider depend on these environments. The cloud review and scheduling belongs to Milestone C.

## Execution result

The 1,217 tests in the suite passed, including the optional ones. Formatting, Clippy, `xtask ci` and the four checks of `cargo deny` have passed. Cargo reported a warning of future compatibility of `proc-macro-error2`. The trial of Milestone A's dashboard has also passed.

The path of Milestone B passed in two consecutive executions and in a third with the export shortcut. During validation, recompile the shared binary while the panel was running interfered with the launch of the export process. Now each trial starts from a private copy of the executable. A preliminary execution of the suite was also stuck in the `elzevir-store`-filled queue test. The test passed alone and in complete execution with four test processes.
