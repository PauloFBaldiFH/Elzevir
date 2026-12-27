# Routing lists

> Status: task 10.7 ([doc 03](../../architecture/03-reconstruction-strategy.md), Phase 10), approved by Paulo on 2026-12-06 (PR #536), and kept after the 10.0 count found no lists on his instance, since other libraries that leave Koha may use them; this specification is proposed. Koha 26.05.05: `C4::Serials::addroutingmember`, `reorder_members`, `delroutingmember`, `getroutinglist`, `check_routing`, `serials/routing.pl`, `serials/routing-preview.pl` (with `AddReserve` and `ModReserve` from `C4::Reserves`), `opac/opac-routing-lists.pl`, `Koha::Patron::get_routing_lists`, the templates `routing.tt`, `routing-preview.tt`, `routing-preview-slip.tt` and `opac-routing-lists.tt`, the table `subscriptionroutinglist`, the column `serial.routingnotes`, the permission `serials.routing`, the preferences `RoutingSerials` and `RoutingListAddReserves`, and the additional content location `RoutingListNote`.
>
> Delivered in parts:
> - **10.7b, the rules and the staff screens** (items 1 to 13):
>   - b1: the list, its order, the note, the permission and storage (items 1 to 6, and the storage of item 7);
>   - b2: the setting and the routing list page (items 7 to 10);
>   - b3: the routing slip and its block (items 11 to 13).
> - **10.7c, holds from the list** (items 14 to 16).
> - **10.7d, the patron's side** (items 17 to 19): the OPAC page, and anonymizing, exporting and merging.
> - **10.7e, the switch and the proof** (items 20 to 24).

A routing list says who reads a subscription's issues, and in which order: each arrived issue goes from one reader to the next, often among the library's own staff or a department. Staff keep the list, print a slip for an issue that travels with it, and may place holds in the list's order so the issue goes to the first reader when it comes back.

## 1. The list (10.7b1)

1. **What a list is.** Each subscription has at most one routing list: patrons in order, each at most once (Koha's `subscriptionroutinglist`, unique on subscription and patron). Positions are 1, 2, 3… with no gaps.
2. **Adding.** Staff add one or more patrons by card number, in the order typed. Each goes to the end of the list (Koha's `addroutingmember`: the highest position plus one). A patron already on the list is no change, as Koha's page ignores the duplicate. A card number that names no patron, or an anonymized one, is reported and skipped; the others are still added. The list holds at most 500 patrons, and adding beyond that is refused for the whole request.
3. **Moving.** Staff move a patron to another position. The others keep their order, and the list is numbered again 1, 2, 3… (Koha's `reorder_members`, which takes the patron out and puts them back at the chosen position). A position past the end puts the patron last.
4. **Removing.** Staff remove one patron, and the list is numbered again (Koha's `delroutingmember` with a member, which renumbers through `reorder_members`). "Delete the list" removes every patron and the note (Koha's `routing-preview.pl` `cud-delete`, which also clears `routingnotes`).
5. **The note.** Each list has one note, up to 2,000 characters, printed on every slip (item 12). Koha keeps it in `serial.routingnotes` and writes the same text on every issue of the subscription when the list is saved; its pages read it from the first issue `GetSerials` returns. Elzevir keeps one note per subscription, which is what Koha's pages show.
6. **Permission.** A new permission, "Keep routing lists" (`routing_lists`, Koha's `serials.routing`), lets staff see a subscription's list with its patrons' names and card numbers, change it, and print its slips. The list shows patron data, so it lives on its own route under the subscription and every change is audited without the patrons' names, as the [Catalog and Patrons boundary](../../UI_BIBFRAME_INTERACTION_SPEC.md) asks. Koha shows the slip to any staff with a serials permission; Elzevir asks for this one, since the slip names patrons. The migration gives it to every account and profile that may edit subscriptions, since none held it before. What an account sees of patrons of other branches is in [staff profiles](../operations/staff-profiles.md), item 42c.
7. **The setting.** The choice `technical.serials.routing_lists` ([policy choices](../operations/policy-choices.md), item 130), or `[serials] routing_lists` in `elzevir.toml` while nothing is saved (on by default, as Koha's `RoutingSerials`) shows routing lists on the staff screens and the OPAC. Turned off, the lists are kept but not shown, and their pages answer "not found", as Koha's OPAC page does.

   Storage: one migration adds `routing_lists` (one row per list: subscription, note and version) and `routing_list_patrons` (subscription, patron and position, unique on subscription and patron and on subscription and position). Deleting a subscription deletes its list and note. The writer stores a changed list whole, numbered 1 to N.

## 2. The routing list page (10.7b2)

8. **Where.** `/equipe/periodicos/assinaturas/{id}/circulacao` (Koha's `routing.pl`). The subscription page shows "Routing list (N)" when the setting is on and the staff may keep lists, or "Create routing list" when it has none (Koha's `check_routing`).
9. **What it shows.** The title, then the patrons in order: position, name, card number and home branch, each with a position box and "Remove". Below, the note, and the form to add card numbers (one per line or separated by spaces). Buttons: "Save" (positions and note), "Print slip…" (item 11), and "Delete the list" after a confirmation.

   "Save" moves each patron whose box changed, from the top of the page down, as moving them one at a time would (Koha's page moves one patron per change of its box), then keeps the note, all as one change; a box left empty or at 0 changes nothing. Card numbers that find no patron are reported and stay in the box; the others are added. The page's address after a change carries counts only, never a name or card number. Staff with only this permission also see the subscriptions, so they can reach the list.
10. **Concurrency.** The page sends the list's version back with each change, so a change made on a list someone else changed since is refused with "the list changed; check it and try again", as other Elzevir lists do.

## 3. The routing slip (10.7b3)

11. **Which issue.** The slip is for one issue: staff choose among the subscription's arrived and missing issues, newest published first (Koha's `GetLatestSerials` in `routing.pl`). The slip names the issue as Koha's does: its number and, in brackets, its published date.
12. **What it prints** (`/equipe/periodicos/assinaturas/{id}/circulacao/guia?fasciculo={issue}`, Koha's `routing-preview-slip.tt`), as a page made for printing:
    - "Routing slip for {title}" as the heading;
    - the branch's name: the holding branch of the record's first Item, or the subscription's branch when the record has no Item (Koha's `routing-preview.pl`). Items are taken in the order of Koha's `search_ordered` for a serial: by the published date of the issue each belongs to, an Item of no issue or of an undated issue first, then by Item number (Koha's next key, `enumchron`, is left out; the proof of item 23 checks the branch);
    - the title and the issue;
    - a table with the patrons' names in list order and an empty "Date due" column to fill by hand;
    - the library's routing slip blocks (item 13), then the list's note.

    A list without patrons prints the slip with an empty table, as Koha's.
13. **The library's text.** A new place for blocks, **routing slip** (Koha's `RoutingListNote`), joins those of [appearance](../interface/appearance.md), item 10. Its blocks belong to the staff interface and are written in Markdown. The slip shows the blocks for every branch and those of the slip's branch (item 12). Koha picks `RoutingListNote` by the signed-in staff member's branch; Elzevir's staff sign in without a branch, so the slip's own branch stands for it. Migration 194 rebuilds `contents` to take the place `staff_routing_slip`, keeping the former names and history of pages.

## 4. Holds from the list (10.7c)

14. **The setting.** The choice `technical.serials.routing_adds_holds` ([policy choices](../operations/policy-choices.md), item 130), or `[serials] routing_adds_holds` in `elzevir.toml` while nothing is saved (off by default, as Koha's `RoutingListAddReserves`). With it on, printing a slip places holds in the list's order, so that when the issue's Item comes back, check-in offers it to the next reader. The routing list page's "Print slip…" then sends the form (with the list's version, item 10) and the slip shows, on screen only, how many holds were placed, moved and left; with it off, the slip only prints, as Koha's `print` does.
15. **What printing does** (Koha's `routing-preview.pl` `cud-save_and_preview`). For each patron, in list order, on the subscription's record at the slip's branch (item 12):
    - a patron with any hold on the record: when one of their holds is a record-level hold still in the queue (not for one Item, not set aside), it moves to the queue position equal to their list position, and its pickup branch becomes the slip's branch (Koha's `ModReserve` with `rank` and `branchcode`, which finds only a hold whose `itemnumber` is empty, then `FixPriority` with that rank); a patron whose holds are all for one Item or set aside keeps them as they are, and no hold is placed;
    - a patron with no hold on the record gets a record-level hold, picked up at the slip's branch, with their list position as its priority; the queue is then numbered again in priority order, a hold placed earlier going first among equal priorities (Koha's `AddReserve` with `priority`, then `FixPriority`). So with a queue already longer than the position, the new hold lands one place after it. Koha makes room at that position (`_ShiftPriority`) only with `AllowHoldDateInFuture`, which Elzevir keeps off ([holds](../circulation/holds.md), out of scope).

    Koha places these holds without checking the circulation rules or the patron's blocks; Elzevir does the same, since the list is the library's own decision, and says so on the routing list page while the setting is on. The holds are written in one command (`routing_lists.place_holds`, audited without names) with the list's version; a list changed since it was read refuses the whole printing.
16. **Limits.** A hold set aside (waiting or in transit) is not moved, and a list position past the end of the queue puts the hold last. The holds count against the patron's limits afterwards, as any hold. Printing again moves each patron's record-level hold to their position again.

## 5. The patron's side (10.7d)

17. **On the OPAC** (`/conta/listas-de-circulacao`, Koha's `opac-routing-lists.pl`, shown only while the setting is on). "Your routing lists" lists the titles of the subscriptions whose lists name the patron, by title and with the subscription's library, each linking to its record (a record hidden from the OPAC shows its title unlinked), with "If you wish to make changes, please contact the library." A patron on no list reads "You are currently not listed on any routing lists." The account menu shows the page only to a patron on a list.
18. **For staff, on the patron's page.** Staff with the patrons permission see the lists that name the patron, with the library and the patron's position, each linking to its routing list page for staff who may keep lists.
19. **Privacy** ([LGPD](../circulation/lgpd.md)). A place on a list is personal data:
    - anonymizing a patron removes them from every list, and each list is numbered again;
    - the patron's export carries their lists (title, branch and position);
    - merging patrons gives the kept patron the merged one's places; on a list naming both, the kept patron keeps the better position, and the list is numbered again.

    A list changed this way keeps its note and gets a new version, so a routing list page read before refuses its change.

    Koha removes a patron from every list only when the patron is deleted (`ON DELETE CASCADE`), and its merge deletes the merged patron with their places, which section 6 records.

## 6. The switch and the proof (10.7e)

20. **What the switch brings.** `subscriptionroutinglist` rows whose subscription and patron came, in each subscription's order of `ranking` and then `routingid` (Koha's `getroutinglist` sorts by `ranking`, where MySQL puts an empty `ranking` first; rows of the same `ranking` are ordered by `routingid`), numbered 1, 2, 3…. A row without a patron, whose subscription or patron did not come, whose patron is anonymized, or past the 500 places a list holds, is listed by `routingid` (never by patron). The note is the `routingnotes` of the issue Koha's page reads (item 5): `GetSerials` gives first the issues of other statuses, then those arrived, missing or not issued, each newest first by the published date, else the planned one (an issue with neither comes last; issues of the same day keep the order of `serialid`), and the page reads the first. The note is trimmed and cut to 2,000 characters, which the report counts. A list with a note and no patron still comes. A switch run again finds the lists by subscription and does not add them twice.
21. **Permissions and preferences.** The staff switch maps Koha's `serials.routing` to "Keep routing lists". `import-koha-prefs` writes `routing_lists` from `RoutingSerials` and `routing_adds_holds` from `RoutingListAddReserves`. Category `html_customizations` blocks with location `RoutingListNote` come as routing slip blocks ([appearance](../interface/appearance.md), item 13).
22. **The verifier.** `verify-koha` compares the routing lists by `routingid`: subscription, patron and position ([Koha verification](../migration/koha-verification.md), item 29).
23. **The proof.** A script in `tools/koha-parity/` creates, with Koha's own functions and inside a transaction it rolls back, fictional patrons, a subscription and its list: it adds, moves and removes members, saves a note, and places the holds as `routing-preview.pl` does with `RoutingListAddReserves` on (the script calls `AddReserve` and `ModReserve` as the page does, so no preference is changed), including a patron who already had a hold. It records the list after each step, the note, the slip's patrons and branch, and the hold queue. A test switches the recording and replays the steps: the same patrons in the same order on each step and on the slip, and the same hold positions.

    **Result** (recorded on the oracle, Koha 26.05.05, 2026-12-17, with `tools/koha-parity/serials_routing.pl`, in `crates/elzevir/tests/data/koha-routing-lists-oracle.sql`; replayed by `crates/elzevir/tests/koha_routing_lists_proof.rs`). A monthly subscription at one branch has two arrived issues, each with an Item; the later issue's Item has the lower number and is held at a third branch, so only the issues' order names the slip's branch. Three holds wait on the record before the list exists: a reader who later joins the list, a reader who never does, and a hold for an Item. `switch-from-koha` brings them in Koha's queue order. The ten steps (add three, add one already on the list with a new one, move to the top, move past the end, remove, save the note, add, move, print the slip with holds, delete) leave the same patrons in the same order after each step, with Koha's rankings 1 to N, and the same note. The slip names the branch of the earliest issue's Item and the same patrons. The holds come out the same: new holds at the list positions, the queued record-level hold moved to its position with the slip's branch, the reader who is not on the list pushed down, and the hold for an Item left at its branch, last. No difference was found.
24. **Anonymizing.** A store test anonymizes a patron on two lists and checks that they are on none and both lists are numbered again.

## 7. Deviations from Koha

- **One note per subscription** (item 5), where Koha writes it on each issue.
- **The slip needs the routing permission** (item 6), where Koha shows it to any serials staff.
- **The routing slip blocks follow the slip's branch** (item 13), where Koha follows the signed-in staff member's branch, which Elzevir does not have.
- **Anonymizing removes the patron from every list, and merging moves their places** (item 19), where Koha keeps the places until the patron is deleted, and loses them on a merge.
- **A card number that names no patron is reported** (item 2), where Koha's page only adds patrons chosen in its search.

## 8. Out of scope

- Routing lists for one issue only, or several lists per subscription (Koha has neither).
- Sending the slip by e-mail; Koha prints it.
- Koha's `IndependentBranches` limits.

## 9. Tests

1. Domain: adding, moving and removing keep positions 1 to N without gaps; moving past the end; the hold positions of item 15.
2. Store: the commands with their refusals and versions, the 500 limit, deleting a subscription, anonymizing, exporting and merging (items 2 to 7 and 19).
3. Server: the routing list page and its permission and setting, the slip with its branch, blocks and note, the OPAC page with and without lists, and the patron page (items 8 to 18).
4. The switch, the verifier and the oracle proof (items 20 to 24).
