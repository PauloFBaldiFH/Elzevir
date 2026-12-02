# Milestone D — restore

Milestone C entered the main by [PR #300](https://github.com/PauloFBaldiFH/Elzevir/pull/300). The basis of this comparison is `c799bd96` and Milestone D code is in `1b6c6d9d`. The comparative study identified two obstacles in the recovery of a copy. It was necessary to discover the F2 key to choose files. In the personal installation, the review also offered a replacement that the helper only performs in managed installations. [Study and priorities](../../operations-panel-roadmap.md) · [Restore contract in the panel](../../specs/operations/operations-panel.md)

## Visual comparison

The core images are the 08 and 09 proposals of the author's package. Images from the external columns came from terminal binary executions. Each image can be opened in the original size.

| Course | Before | Proposal | Mark D |
| --- | --- | --- | --- |
| File Selection | ![Previous selector with shortcuts](before-picker.png) | ![Reference provided for the selector](08-restore-picker.png) | ![Selector with clickable controls and item details](choose-file-160x45.png) |
| Review on personal installation | ![Application choice in the previous version](before-review.png) | ![Reference provided for verification](09-restore-verification.png) | ![Destination, observed conditions, authenticated scope and personal procedure](personal-review-80x24.png) |

The selector gives access to the personal folder, backup folder and cloud files. In 160×45 the list and details are side by side. In 80×24 the list gains the width of the terminal. The review path saves on-screen the destination, copy date, scheme, scope and impact on database and configuration. The free disk and session count are observations of the time of the query. The preparation and security checks continue in the executable.

| Status of operation | Real Capture |
| --- | --- |
| Before first validation | [Restore area](restore-start.png) |
| Choice of copy and key in the panel host | [Copies of the institution](choose-file-80x24.png) · [Files for key selection](key-picker.png) |
| Paths filled before authentication | [Validate copy](verify-key-file.png) |
| Review available after authentication | [Return to power station](verified-copy-80x24.png) · [Personal widescreen review](personal-review.png) |
| Diverging key after previous validation | [Unavailable validation and revision failure](key-mismatch.png) |

## What the trial proved

- The script initialized a temporary library and created a native encrypted copy by the server in loopback. TUI allowed you to choose file and key with clicks, validate, return and reopen the revision. Cancellation preserved the service. Validation with another test identity invalidated the previous revision. A second connection confirmed the server's administrative response.
- In the personal installation, the revision indicates the restoration by CLI with the service stopped. The script stopped exclusively the disposable institution, changed its name in the configuration and executed the actual restoration of the copy with explicit confirmation. The original name returned and the server restarted responded to the policy query by the administrative channel.
- The managed installation maintains the initial decision **Voltar**. The application requires the explicit choice of **Restaurar** and confirmation. The existing assistant checks the signature of the manifest again, serializes the operation, controls the service and query its health. The transition tests cover failure before the exchange, recovery from the previous installation and pending recovery. The TUI history shows the status of the host receipt. Storage tests cover concurrent deletion, daily and re-indexation failure.
- The result of a completed download can open the validation of the local file corresponding to the plan. The interaction test covers the change of destination. The download continues using the Milestone C cloud contract.

The full suite passed with 1,375 tests performed and none ignored. The terminal scripts of Marcos A, B, C and D passed in the binary of this branch. In script C, the cloud sent produced the expected receipt of failure in the environment without managed rclone and CLI checked the retained local copy. Formatting, Clippy, xtask and post-deny passed.

## Reproduction

Debian GNU/Linux 13, Elzevir 0.1.0-alpha.2, test terminal xterm-256color in Brazilian Portuguese. The script uses PTY, SGR events to press and drop the mouse, pyte, Pillow and DejaVu fonts. Temporary directories are unique to each run. Generation of the previous comparison uses base binary with `--baseline`.

```sh
cargo build --locked -p elzevir --bin elzevir
python3 tools/panel/capture_restore.py --output /tmp/elzevir-capturas-d
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo xtask ci
cargo nextest run --workspace --locked --run-ignored all --no-fail-fast --test-threads 4
cargo deny check
```

## Limits and decisions for revision

Personal replacement and return of service were observed in this execution. Systemd or SCM-managed replacement requires approval in a registered test installation. SSH client is also pending on another computer, native Windows, WSL and tasks with library operators.

To offer a personal replacement entirely by the TUI, the proposal is to define how the assistant identifies the institution, waits for the stop, publishes the durable receipt and allows to resume after failure. To offer a function of **restore trial**, the proposal is a private destination with isolated identity, disk budget, inactive external schedules and connectors and proven disposal. These two extensions require contract review. The next milestone of the script is Cloudflare, after the visual and functional revision of D.
