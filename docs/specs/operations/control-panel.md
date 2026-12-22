# Connected control panel — P2

The screens follow [panel-screens.md](panel-screens.md), which wins over any description of layout below.

[P3](diagnostics.md) adds explicit checks, logs and export in the Diagnostic section, preserving the light observations described in this step. [P4](access-addresses.md) provides URLs compatible with the effective staff access mode and the address section with alternatives/tests separated from the configuration.

## 1. Behavior

1. `elzevir panel --config elzevir.toml [--lang pt-BR] [--ascii]` opens the connected TUI; `--data-dir` overrides the file folder as in A1. It is mandatory to provide config, data-dir or `--demo`; demo does not accept config/data-dir. The P1 demonstration remains independent of the server and real measurements.
2. The UI receives snapshots typed by a function provided by the binary. The panel crate does not depend on database, HTTP, IPC or implementation of operations.
3. A thread queries status the same way as the CLI (`Status` by IPC from A4, or legacy A3 probe). The query does not open SQLite. Updates every second after completing the previous reading. The `f` key requests update; requests are coalesced.
4. There is only one reading in progress and a snapshot pending. The render thread never waits for network, filesystem or a full queue. Exit restores the terminal without waiting for a reading still blocked; the worker receives stop signal and does not start another query. There are no write commands at this stage.
5. The control panel shows state, version, PID, uptime seconds, database and indexer. Healthy state is green, degraded yellow; stopped and reading failure are neutral and distinct. A text label always accompanies the color.
6. It shows the age since the start of the collection, so a slow read cannot make old data look current. Without reading, the panel shows that a query is in progress; after five seconds without new observation, it does not show old health as current. A failure replaces the previous result and the next reading can recover the screen.
7. CPU and memory are from the machine where the panel runs, not exclusive consumption of Elzevir. `sysinfo` only provides CPU after two samples with sufficient interval; errors and invalid values are unknown and never reported as zero.
8. Free space, database and WAL file size are filesystem queries (`fs4` and metadata). These queries do not open the database. A missing WAL counts as zero only if the database file exists. Errors and unknown files never count as zero.
9. The name of the institution comes from the configuration when present. Configured and observed are separate fields: the execution metadata includes optional `listen` with the bound IP and port. The panel uses it as an observation only after confirming the report. With older metadata lacking this field, the value is unread.
10. The local address of the catalog and staff derives from the confirmed listener; bind in 0.0.0.0 or :: uses loopback for the address of this computer. HTTP test, LAN accessibility or internet publication is not stated. This part of the matrix appears as not measured/not configured until P4/P5.
11. The other sections remain navigable and identified as not yet available in connected mode. Backup, tunnel, update and restart are not simulated as real operations. The actions are later deliveries.
12. All texts use Fluent (en/pt-BR). External values are limited and filtered before the terminal to prevent control sequences and bidi.

## 2. Koha origins

There is no Koha behavior to port. Base: P2 of the panel analysis provided by Paulo, using the observed states of the A3/A4 steps.

## 3. Parity

Free. `sysinfo` starts to measure the host on all supported platforms. `fs4` (MIT/Apache-2.0, already transitive) query space without local unsafe code. The HTTP/IPC health contract remains the same; `listen` is optional extension of the discovery metadata without new administrative commands.

## 4. Edge cases

- Demonstration preserves snapshots; connected does not show demo badge.
- Running, degraded, stopped, unavailable and stale observation are distinct.
- Failure removes previous health values; reconnect recovers the screen.
- A blocked backend does not block exit or build up a refresh queue.
- Absent fields and initial CPU are unknown; external controls do not reach the terminal; both translations cover the connected mode.
- Invalid configuration or use without a TTY does not create files or emit escapes.
- Real panel follows stop/restart on Linux terminal test.

## 5. Deviation

None: there is no parity area.

## 6. Out of scope

Operation buttons, live/diagnostic logs (P3), editing and testing addresses (P4), backup, service, update, list of institutions, history of errors by 24h and count of pending effects. Metrics are instantaneous; in a container, host metrics depend on what the OS provides.

## Operational overview

The local catalog card reports the HTTP check on this host as passed,
failed or not run. It makes no claim about HTTPS or public access.
Checking for a software release has its own independent status.

The protection projection separates four observations: local copy published and verified at creation, last attempt of the server, export result by the operator and transfer of the cloud plan. An old export receipt does not identify the artifact. The panel informs the result as independent observation. An uncataloged file, unreadable catalog and missing cataloged copy prevent claiming that there is verified protection. The screen does not recalculate hashes on each refresh. History uses the request time. Stale information loses its positive status indicator.

In the overview, health, protection, resources and access have their own cards. The process measures come from the confirmed PID and CPU requires two samples. On compact screen the sections retain their names and the content can scroll without moving the actions.

### Overview interaction (Milestone A)

The button records the area it rendered. Pressing captures the control, and releasing in the same area activates a single intention. A change in size, dialog, section or position of the control invalidates capture. Unavailable or busy controls do not accept activation. Tab and Shift+Tab cycle through the available actions; Enter or Space triggers them. Text fields preserve space as input. The dialog captures interaction until confirmation or cancellation.

The overview keeps navigation and quick actions visible. In smaller widths, groups reorganize and the wheel or scroll controls reveal the content. The disk bar uses the available space and capacity observed on the same file system. The lack of measurement does not represent zero. An advertised address, a local HTTP test, and a public HTTPS test are distinct evidence.

### Section navigation and installation inspection

In live and inspection mode the same seven tabs occupy the second terminal
row across the full width. Their order matches keys 1 through 7, the
palette and arrow navigation. The tabs show their numbers from 100 columns
onward. Side menu and panel headings use a readable text color independent
of the decorative frame. Backup pages keep their own controls below the section row. Opening
a modal leaves only its own controls active. Returning to Backup via a tab
or number restores the current page. The explicit backup center action
opens the center itself. Text fields and the provider
filter retain their input shortcuts.

Ctrl+P opens the section palette on the current section. Tab, Shift+Tab
and the arrow keys move a single highlight with wraparound. Home and End
jump to the first and last items. The palette shows each section's number
and letter. Enter or Space opens the highlighted section. A click or a
displayed shortcut opens that section directly. Escape and Ctrl+P cancel.
Browsing and cancelling preserve the original section, scroll position,
backup page and selection. Background scrolling, refresh and operation
shortcuts stay inactive while the palette is open. Resizing preserves the
highlight.

At 80 columns the overview wraps the complete installation issue above the
path and actions. Identify a configuration file, database file or folder
from the startup diagnosis. Use a generic label for an ambiguous path and
show no path label if the location is missing. Scrolling keeps the
section row fixed and clips messages to the same viewport as the rest of the content.

### Terminal contrast

Choose the palette once per interactive session without querying the terminal.
Use RGB where true color is advertised and indexed colors on 256-color
terminals. With a nonempty `NO_COLOR`, a dumb terminal or fewer colors, keep
the operator's default foreground and background. Use reverse video for the
active tab, selected rows and filled indicators. Underline button focus and
hover separately so that moving over another tab does not change the apparent
selection. Keep textual status, disabled and busy cues, hit areas, field
values and keyboard behavior in every mode. Apply this to setup, port
selection and the panel including dialogs.

Target at least 4.5 to 1 contrast for text against its intended fill in the
RGB and standard xterm palettes, including secondary text on a selected
file row. The operator controls the terminal's default colors.

Clear the visible terminal once on entry, including when switching from
inspection to the port dialog or setup. A terminal that keeps its previous
screen must not show old text through spaces in the new message.
When a wide character disappears in monochrome mode, redraw its trailing
cell even if the replacement is a blank with the default style.
