# Screens of the operations panel

This is the contract for how the connected panel looks and answers. The behavior of each operation stays in its
own specification. Where this document and [control-panel.md](control-panel.md) or
[operations-panel.md](operations-panel.md) describe the same screen, this one wins.

The panel serves people who run a small library and are not technicians. It is operational only: installing,
starting and stopping, addresses, copies, versions and diagnosis. Cataloging, circulation, patrons,
acquisitions, reports and the assistant belong to the web interface.

## 1. One frame

Every section is drawn on the same frame, from top to bottom:

1. **Masthead**: the product, the library's name and the state of the server.
2. **Section tabs**, in the order of keys 1 to 7: Home, Health, Access, Backup, Updates, Service, Settings.
3. **One sentence** that says how things stand in this section, or its title.
4. **Cards** with facts and states. Two columns when there is room, one when there is not.
5. **Commands**: one row of buttons, always visible. Scrolling the cards never moves them.
6. **Message line**: the job in progress, or the result of the last one.
7. **Keys** that work here, and the scroll controls when the cards do not fit.

A section has one name, used by the tab, the palette, buttons and texts. The panel works from 80×18 cells.
Below that it asks for a larger window.

## 2. States and words

- A state is a sign and a word. Color never carries the meaning alone.
- What was never checked is "Not checked yet", which is different from a failure and from a success.
- The interface does not show internal terms (database engine, search engine, listener, probe, UTC, IANA).
- A command that does not apply now stays in its place, disabled, and its shortcut does nothing.

## 3. Time

Times use the library's time zone (`[library] time_zone` in the configuration), and the computer's zone when the
library has none or its configuration cannot be read. The format follows the language of the panel. The
form for a new schedule starts with the same zone. A schedule always shows the zone it runs in.

Settings, Time zone, chooses the zone. Due dates, notices and "today" in the reports follow it, and a rented server
usually has a clock of another place, so the person chooses by what can be checked:

- Each line shows the time there now, the name of the zone and, for the zones of Brazil, the states it covers.
- Typing a city or a state shortens the list, without accents or capitals mattering. The list says how many places are
  left out when they do not fit.
- `Enter` takes the first place found, and a second `Enter`, or Save, records it. A text that names no place is never
  sent.
- It is written to `[library] time_zone` in `DATA_DIR/elzevir.toml`. Everything else in the file stays as it was,
  comments included. A file that the server would refuse, or whose section cannot be found safely, is not touched.
- The panel shows the new zone at once. The server applies it when it restarts. The schedule of the backup keeps its own
  zone, and the answer says so when the two differ.

While the library has chosen no zone and the computer follows none (its clock is the universal one), Home asks for the
time of the library before anything else, and Settings says that the time comes from the computer.

## 4. Going back

`Esc` goes back one step at a time: from a dialog to its section, from a page inside Backup to the center, from a
section to Home. It never sends, confirms or stops anything. `Q` leaves the panel and a running job continues.

## 5. Dialogs

- The title is the action. The first line is its effect, when it interrupts someone or changes something the
  person may not expect.
- The confirming button carries the verb of the action (Save, Install, Restart), and never only "OK".
- The number of open staff sessions appears where the action ends them. When the number is not known, the
  dialog says so and does not show zero.
- A field that does not apply is not shown. In a personal installation, installing a version does not ask for
  the name of a system service.
- Opening and cancelling a dialog changes nothing.
- A choice among a few options marks the chosen one with `(*)` and the others with `( )`, in the first setup too. Options
  whose names do not fit side by side are listed one per line, never cut.
- The recovery key of old `.age` backups appears only where it can be used: the field after such a file is chosen, and
  the command to export it in a library that has one.

## 6. What each section answers

| Section | Question | Commands |
| --- | --- | --- |
| Home | Is the library running and protected? | Create a backup, restart, stop, test access |
| Health | Is something wrong, and what do I send to who helps me? | Check now, save the support file |
| Access | On which address does it open, and for whom? | Test local access, copy and open each address, open to the local network, publish, change, try again, unpublish |
| Backup | Which copies exist and when is the next one? | See [operations-panel.md](operations-panel.md) and, for Cloud, [cloud.md](cloud.md#the-cloud-page) |
| Updates | Is there a newer version? | Search, install, reopen the panel in the version just installed, recover an installation that stopped halfway, get rclone, update the tunnel's program when it is in use |
| Service | Is the server running, and who starts it? | Start, stop, restart, restart the computer |
| Settings | What is this library's name, address, language and time? | Edit, choose the time zone, create another administrator; after something is saved, Restart now |

Home also names the next step while the library is not protected: first the [time zone](#3-time), when the computer has
none, then turn on the automatic backup (a library made since 2026-12-31 starts [with it on](scheduler.md)), then keep a copy outside this computer ([cloud.md](cloud.md#the-cloud-page)). It is one button beside the title, it needs the server
running to appear, and it disappears when all are done. The schedule opened from it already suggests every day at 18:00;
nothing is saved before the person confirms.

The Updates section shows only what the moment allows. The panel asks GitHub once when it opens, and again when the
operator searches. Install asks for one confirmation, with the number of the version. During the installation the
heading names the step (downloading, backup, change, start, or return to the previous version), and no other command
stops or starts the server. Closing the panel does not interrupt it. Afterwards the panel still belongs to the previous
version, so the only command is Reopen, which opens the new one in the same terminal. A failed installation says why:
GitHub was out of reach, the version did not work and the previous one came back, it stopped halfway, or it needs an
administrator. An Elzevir installed by the desktop window or by a package manager explains that it is updated there and
offers no installation ([distribution.md](distribution.md#personal-installation-update)).

The Access section says who can open the current address: only this computer, or also the local network. Local network
changes it with one question and shows the address to type on the other computers
([access-addresses.md](access-addresses.md#7-the-access-section-of-the-panel)). The
test runs on this computer and does not prove access from another one.

Its Internet card holds the publication ([publishing.md](publishing.md), [tunnel.md](tunnel.md)). The form asks first how
the visits arrive, and only shows the fields of that way. It comes first while the library is, or
tries to be, on the internet, and the section's title line says which. The card shows the address with Copy and Open,
what is open to everyone, until when the certificate is valid and, after a failure, what happened, what to do, the
numbers to type in the router and when the server tries again. Publishing takes a form and then a review, which opens
on Back, states what becomes public and returns to the form with what was typed. Home repeats the state in one line.

## 7. Keyboard and mouse

`Tab` and `Shift+Tab` cycle through the controls, `Enter` or `Space` activates, the arrows change section, `Ctrl+P`
opens the palette. Every command also has a letter, shown beside it when it fits. Every control accepts a click, and
the wheel scrolls the cards. A button acts when it is released over the place where it was pressed.

## 8. Proof

`crates/elzevir-panel/tests/sections.rs` draws the sections at five sizes and checks the frame, the visible commands,
the absence of internal terms, the time zone, `Esc` and the dialogs. The scripts in `tools/panel/` drive the real
binary in a terminal with a fictional library.
`tests/publication.rs` covers the Internet card, its form and every problem in both languages, and
`tools/panel/capture_network.py` opens the library to the network and closes it, checking each answer at the network
address of the computer.
`tools/panel/capture_publication.py` publishes and unpublishes through the panel against a local test authority.

## 9. Out of scope

Publishing on the internet, weekly schedules and new storage providers have their own deliveries, in the order
of the [roadmap](../../operations-panel-roadmap.md). Validation with people who run a library is pending.
