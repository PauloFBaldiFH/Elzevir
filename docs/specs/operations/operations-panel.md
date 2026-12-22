# Interactive operations — P8/P10/P11/P12

The screens follow [panel-screens.md](panel-screens.md), which wins over any description of layout below.

Write actions are separate from coalesced read refreshes. The UI accepts at most one pending explicit request. Forms have limited fields and separate confirmation; Esc cancels before submission and key repetition does not duplicate the command. Confirmation identifies the operation and the selected institution. Opening a section executes no action.

Backups: create now, verify the last completed file, export a copy in its original format, export a legacy recovery key to a new destination, restore an archive (with a key only for legacy copies) after confirmation and stopped server, and change retention and daily scheduling with a time zone. The screen presents real worker results, including failures and interruptions. It does not show file contents, keys or credentials in logs. Panel updates continue during long server jobs.

Restart and update require confirmation; the unavailability of session observation is never presented as zero sessions. System operation is performed by privileged client outside the process that will be stopped.

Forms show all fields at the same time, each with its label and clickable; Tab and Enter advance, and the edit field is highlighted. Fixed-value fields such as language use choice buttons. Click or use the arrow keys to change the value. Typing leaves it alone. Confirm and Cancel buttons are always visible; click Confirm is explicit confirmation. By keyboard, Enter in the last field leads to confirmation and `y` executes it, as before.

Service section (key `6`). The status of the server is highlighted (colored indicator, uptime, address, and open sessions), followed by large clickable buttons; actions that do not apply to the current state are disabled and do not respond. In the personal installation, without service manager, `i` starts the server in the background, `p` stops it and `t` restarts it (stops and starts again). Each action asks for confirmation, runs on the panel worker and ends there: the panel waits for the server to respond (or release the lock when stopping) and shows "Ready", with the real state at the top, or "refused". Stop leaves the panel open, showing that the server is stopped. In the managed installation (the installation registration for the current executable), the service manager is the owner of the process: the panel only offers `t`, which restarts the service by the privileged helper, and refuses to start and stop. In both, `m` restarts the computer.

Service controls remain visible from 80×18. Enabled buttons show their shortcut. Keyboard focus and disabled actions are distinguishable without color. Shortcuts, Tab navigation and clicks use the same availability rules. A personal server needs an observation at most five seconds old. Start requires a stopped server. Stop and Restart require a running or degraded server. If an action becomes unavailable during confirmation, the panel explains the change and requires a new review before submission. The managed restart remains available without a recent observation when the worker is idle. A stopped managed server points to the service manager.

Settings (its own section, key `7`; shortcut `c` edits): library name, address and port, and language (English or Portuguese). Available only with a configuration file. The panel validates the name (1 to 200 characters), the address (port 1024 or more; a different address from the current one needs to be free) and the language, and records the `server.toml` atomically, keeping the rest. The language is in `server.lang` (`--lang` continues to take precedence; if neither is set, the system language applies). Nothing changes on the running server: the message asks to Restart.

The session count is calculated in the server's own memory state, purging the expired ones without renewing their deadline. The administrative response only contains the number, never identifiers, logins or cookies. The displayed count is an observation, not a transactional lock against new accesses.

Long-running local operations that require a stop use a helper process of the same executable, with private input, reading limits and output receipt. Close the panel does not kill an ongoing restore. The helper serializes host operations with its own lock and accepts no requests over daemon IPC. No token or key content is passed on to subprocess arguments.

Update: Pin the version and verify the package before stopping the service. Create and verify a backup. Then stop the service, replace the executable, restart, and check health. If start/health fails, stop the new version, restore executable and previous data (the new version may have migrated the scheme), start the previous one and check again. A download, hash, or backup failure never stops the service. In Windows the helper is a copy of the executable, allowing to replace the original file while the panel is still open.

## Update Recovery

In the Updates section, `r` prepares the recovery of an interrupted update. The operator informs the installed executable (empty uses the current) and confirms the action. The composition validates that the private journal belongs to the configuration and institution selected before accepting the work. The panel does not interpret the journal or perform service commands directly.


Host operations receipts are limited to 256. Retention removes only recognized receipts from completed jobs, preserving active jobs and unknown files. A job lock allows you to recognize interrupted process without confusing PID reuse. Request that does not start in five minutes appears as interrupted. Observation does not write in history; cleaning happens in publishing a new receipt.

Tickets and temporary operations directories are private from creation, regardless of the process umask. In Unix, the creator requests 0700 mode for the directory and 0600 for private files. Validation continues to refuse tickets that the operator or other process made accessible to the group/others. The same private creator is used to stage backup and restore data.

The update log compares the path of the previous executable after resolving its parent directory, keeping the name derived from the update identifier. Aliases from the same directory (including the Windows verbatim prefix) are valid; a file in another directory remains rejected before publishing the journal.

## Backup center, manual creation, and completion

The backup center lists cataloged copies by identity. The size and date of the file only appear if the regular file can be observed. Actions on a selected line retain their identity even if another copy ends during review. The export status belongs to the copy identified by the receipt. Old receipts without this identity remain available in the general history.

Manual creation can use the managed folder or select an additional folder on the panel operator's computer. The explorer allows you to browse, edit the path and create an explicit subfolder. Selecting a destination does not request a backup. The server assigns the managed name and checks the copy through the existing flow. The completion screen follows the identity returned by the request, including if the separate export fails.

### Choosing a folder or a file

Every place that asks for a folder or a file uses the same explorer: a new backup, a copy of a backup, the folder of a recovery, the backup to restore and the key of an older archive.

- **Which computer.** A line under the title says whether the folders are of this computer or, over SSH, of the server.
- **Places.** The backup folder, the personal folder, documents, downloads, the disks and each mounted flash drive. Only folders that exist are listed, and slow disks are looked for without holding the keys. A new installation has no backup folder and no cloud to offer.
- **Keys.** The arrows, Page Up, Page Down, Home and End move the selection, and a letter goes to the next name that starts with it. Enter opens the folder or takes the file, and Backspace goes up. Tab moves to the buttons. Esc leaves and keeps what the form had.
- **Files.** For a restore, the newest backup comes first and other files appear only on request. A pasted path to a file finds it even when the list would leave it out. Names that would look alike when shortened are shown whole. One protected entry does not hide the rest of the folder, and a link to a folder opens as a folder.
- **What a choice does.** It fills the field. It never starts a backup, a copy or a restore. A folder can be used only after that exact path was read.

From 80×18, the destination explorer reserves separate rows for visible entries and scroll controls. A disabled control cannot open a folder behind it. The name, type or size and modification time headings must fit and align with their values in both compact and side-by-side views. The selected destination stays visible when reviewing space or locations. Switching views must not leave an active editor hidden.

In the explorer, pasting a path needs no field opened first and replaces the draft. Accept one absolute path including Explorer's double-quoted form. Preserve spaces and Unicode. Reject empty, multiline or oversized pastes (over 512 characters) without applying any previous value or partial input. If keystrokes exceed the same limit, do not interpret the remaining characters as a new path or folder name. Allow correction with Backspace or a replacement paste. Explain how to correct the field. Keep a new folder name separate from path input.

Open the edited path and confirm the listing before offering to create a subfolder there. While editing, keep the old listing inactive. Show the parent when naming a folder. Enter applies the field and Esc cancels the edit, returning to the last confirmed folder. No edit submits the backup or export.

New archives use unencrypted Zstandard and require no recovery key. Show the creation space estimate separately from free space in the selected folder. For export, show the original format and size of the exact selected archive. Only a legacy age archive calls for a key. If a recent observation no longer confirms that file, explain the problem and prevent submission. Never substitute the newest archive.

A retained copy can be exported with the server stopped. The additional copy requires a new file, preserves the original format and has its own receipt. The new authenticated check uses the queue of the active server. The panel separately informs the verification at creation, the latest revalidation observed and the export result. SCP preparation uses the path of the selected copy on the server.

## Viewing and editing schedules

In the center, Schedules opens a query. The local policy shows retention, time and time zone zone read from the server and managed destination. Cloud plans have their own name, connection, folder, retention and time. The first visit, selection and return do not save anything. Without recent observation the panel informs unavailability. The local edition requires accessible server and policy known, including the existing shortcut. Confirmation uses the same CLI IPC. Immediate execution of a plan requires selecting an observed destination and reviewing the operation. A removed or moved plan requires a new selection.

Cloud navigation shares the center header. Connections, plans, files, and history have click-and-focus targets. Looking up a provider, opening a form, or reviewing a run preserves the existing confirmation step. Actions that depend on the worker require recent observation. The file list, target selection, and history use existing projections. Shortcuts from the previous interface remain available.

New connection provides the catalog returned by the institution's rclone. Name and description can be filtered by text. Selecting a provider opens the configuration with the type filled and the name of the editable connection. The selection is linked to the technical name observed. Updating the list during the click cannot open the configuration of another type. Esc returns to the connections and none of these gestures starts the authorization.

In Schedules, editing a selected plan retains the ID, connection, and folder throughout review. Editing allows you to change name, retention, time and time zone. Pause opens the same revision with empty daily time. To reactivate, the operator chooses the new time and time zone. The panel compares the observed policy when opening and confirming, and refuses to confirm if any reading already shows change. The policy remains subject to the worker validations.

In the Plans tab, New Plan allows you to choose by name a ready connection, review the subfolder and policy and confirm. The identity of the connection is fixed in the selection, including if the list changes order. If the connection is no longer available before confirmation, the review is invalidated. The service assigns the identity of a new plan. Selection, back, and cancel preserve the registration and queue.

The plan view shows the status and time of acceptance of the last request of this plan in the available service history. The order is that of acceptance in the queue. The interface distinguishes unavailable history from available history with no attempt for this plan. Receipts from another destination or no registered destination bring this indication. The receipt itself does not prove the current presence of the remote file.

The temporary authorization address of rclone belongs to the ongoing connection. In the Connections tab, the panel explains where to open the loopback address. In a remote terminal it guides the local forwarding restricted to the loopback by SSH. The address disappears when the service terminates the request.

## Guided restore

The center allows you to start validation by the selected file or by the file and key fields. The explorer allows you to use mouse or keyboard to choose a file in this host. Opening, selecting, and canceling leave the institution untouched. After validation, the center displays the review returned by the helper and the available restore receipts. The review shows target institution, file, scope and impact. The operator needs to expressly choose the replacement and confirm. Managed installations use the registered service helper. Personal installations can replace an initialized library only after the operator stops its service and validates the archive while stopped. A running, stale or unconfirmed target allows inspection only. Back is the default. The operator must select Restore and confirm. A changed review or a new observation of a running server prevents submission.

When a backup path or filename is too wide, mark the omission and keep the
end visible, including the extension. Preserve the beginning when space allows.
Measure terminal cells and keep Unicode graphemes together. Apply this to the
local picker, path fields, the validated source and the replacement review.
A shortened label never replaces the original path or changes what a click
selects. Keep the full keyboard hint visible in the picker at 80 columns.
Keep the impact and confirmation visible in compact reviews.

In the local picker, compare the labels at the current list width before
drawing the visible rows. If multiple entries would share an abbreviated
label, show their full sanitized names across lines. Prefer a nearby space
when breaking a line and keep graphemes intact. Each name remains one
click target and one step with the arrow keys. Keep the selected entry in
view after scrolling or resizing. Leave distinct labels on one line and
keep the review and replacement safeguards unchanged.

Before replacement, distinguish a missing or unreadable backup, an inaccessible
temporary folder, insufficient temporary space, a declared newer format or
database version, and a checksum mismatch. Give a safe next step and say
that nothing was restored. Retain specific legacy key guidance and a generic
fallback. Use static translated text in the compact view. Never display
paths, entry names or raw errors in failure notices. Failed validation
invalidates an earlier review and cannot start a job. The temporary-space
check neither reserves capacity nor predicts final index size.

The personal helper runs under the operator's account and, on Windows, needs no administrator rights ("Security ACLs on Windows" in [backup.md](backup.md)). Before any swap it rechecks the personal installation binding, target directory, current configuration, database and WAL sizes and modification times, format and verified manifest under the institution lock. A pending restore journal blocks replacement. The existing offline restore keeps a safety image, rebuilds search and rolls back on failure. A completed receipt confirms offline replacement only. The panel reloads the restored institution settings for review. The operator reviews settings, starts the service separately and checks the catalog. Closing the panel does not cancel a submitted job.

In the cloud file tab, the receipt of a local download of the selected plan opens the validation of the downloaded copy. The action is linked to the plan and file. Validation keeps the explicit choice of the key and authenticates the local file.
