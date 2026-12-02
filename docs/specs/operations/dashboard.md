# End-use injection panel — P1

## 1. Behavior

First delivery of the panel provided in doc 04, §7, based on analysis `painel-tui-analise.md` of 2026-11-16 provided by Paulo.

[P2](control-panel.md) adds the mode connected with `--config` or `--data-dir` without requiring `--demo`. The demonstration behavior remains.

1. `elzevir panel --demo` opens a TUI ratatui in the same binary, without privileges, database, network, external commands or system changes.
2. The demonstration mode is explicit and mandatory at this stage. `panel` without `--demo` refuses the operation before modifying the terminal.
3. The six sections are given: Control panel, diagnosis, addresses and access, backup and scheduling, updates and restart. All show demonstrative content without offering real operations.
4. The work appears on the left and the context of the institution selected on the right. The institution is fictitious and identified as a demonstration.
5. Tab/arrows run through the sections, returning to the beginning; d/x/a/b/u/r select directly; Ctrl+P opens the palette; Enter/Esc closes the palette; q/Ctrl+C exits. Key release events are ignored. Mouse selects a section in the menu or palette. Clicks outside these elements do not change the selection.
6. Texts come from Fluent, with `--lang en` (default) and `--lang pt-BR`. `--ascii` uses ASCII borders; no information depends only on color.
7. The animation advances by 150 ms ticks; the reading of events has timeout. There are no external tasks in this step. Terminals smaller than 80×18 show orientation to resize and continue allowing to leave.
8. Input and output need to be interactive terminals. Terminal status (raw mode, alternative screen and mouse capture) is restored when exiting and spreading error. Ratatui hook restores the terminal in case of panic.

## 2. Koha origins

Do not port Koha behavior. Inspiration of Koha Nexus panel flows, as provided by the analysis; do not copy Python or Bash code.

## 3. Parity

Free. ratatui 0.30 and its crossterm backend (MIT) design and control the terminal. Fluent and install are already workspace dependencies. The new `elzevir-panel` script does not depend on storage, web or domain.

## 4. Edge cases

- Navigate before first and after last section keeps selection valid.
- Drop a key does not repeat navigation; Ctrl+C lets you quit the palette.
- Resize and click outside the menu does not cause panic or trigger operations.
- Messages from both languages exist for all sections.
- deterministic yields with TestBackend are compared by snapshot.
- The command without `--demo` and without TTY fails with useful message.

## 5. Deviation

None: there is no parity area on this delivery.

## 6. Out of scope

Real server status, administrative channel, backups, services, installation, releases, tunnel, broker, rclone and real restart. Depending on the subsequent A/P steps of the analysis. There is no Windows validation claim on this machine.

## Interactive navigation

The interactive presentation uses consistent colors, upper bar with version, observed SQLite and Tantivy status and navigation by numbers. Clickable areas follow the frame geometry and active modal. Shortcuts and clicks send the same intentions to the controller. Confirmations continue to require explicit action. The demonstration remains isolated.

The panel does not read or change the catalog or registrations. Records, copies and circulation policies change only by the team interface, with permission and author in `audit_log`; the administrative channel has no catalog command.
