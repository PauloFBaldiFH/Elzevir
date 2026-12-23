# Noticeboard

Library notes are kept on the server and shown on the staff home page and, when public, on the OPAC home page. This follows the noticeboard in draft home-v11 (interface, §22 item 11 and §23 item 7).

## 1. Behavior

1. **Note.** Each note has:
   - text of 1 to 1,400 characters, with spaces at the ends trimmed and line breaks preserved;
   - one of four types: Staff, Institutional, Personal, and Urgent;
   - an audience, Staff or OPAC;
   - the writer and date of the last change, in the library's time zone.

   The text is plain text, never HTML.
2. **Limit.** The board holds at most **50 notes**. The 51st is rejected with a message so the board does not turn into an archive.
3. **Permissions.**
   - Any staff member can create, edit, and remove staff notes.
   - An OPAC note is public, so creating, editing, or removing one, or changing a note's audience, requires the portal and appearance permission ([staff profiles](../operations/staff-profiles.md), item 43d).
   - The command carries the audience and the server checks it against the stored note. Permission is decided before the command reaches the writer thread.
4. **Concurrency.** Edits carry the note version (`row_version`). If someone else changed it first, the edit is rejected with a message and the typed text is returned in the form.
5. **Staff home page.**
   - Shows every note from newest to oldest, cycling through the draft colors: yellow, blue, pink, and green.
   - Each note shows its type, text, author, and date. An OPAC note has an "OPAC" marker.
   - The "+ New note" button opens the form.
   - Each note has an "Edit" link. Removal is inside the edit form to avoid deletion from a stray click.
   - If there are no notes, show the fixed welcome note.
6. **OPAC home page.**
   - Shows only OPAC notes, up to 6, newest to oldest.
   - Each note shows type, text, and date, without the writer's name.
   - If there are no public notes, show the fixed welcome note.
7. **Routes.**
   - `GET /equipe/mural/nova` opens the form.
   - `POST /equipe/mural` creates a note.
   - `GET /equipe/mural/{id}` and `POST /equipe/mural/{id}` edit a note.
   - `POST /equipe/mural/{id}/remover` removes a note.
   - Every `POST` carries the session CSRF token. A missing note returns 404, and missing permission returns 403.
8. **Audit.** The `board.add`, `board.update`, and `board.remove` commands go to `audit_log` with the person who ran them, like other commands.
9. **News.** Published news ([news-and-pages.md](news-and-pages.md), items 11 and 15) appear on the board before the notes, as notes of the "News" type. They have their own form, dates and permission, and the limit of 50 notes does not count them.
10. **What you ordered arrived** (evolution card `W3-24`). When an order line is received, in full or in part, whoever created it is told on their own staff home, above the news and the notes.
    1. One note lists what arrived and was not yet seen: title, copies and day received, the newest first, five at a time, with how many more there are. The title opens the line, for staff who work with orders.
    2. "Seen" takes the listed ones away, and the next ones take their place. Only the person told sees or takes away their note, and it does not count in the limit of item 2.
    3. Who receives what they ordered themselves is not told. Undoing the receipt takes the note away, and receiving again tells again. A receipt brought by the Koha switch tells no one: it is in the past.
    4. The route is `POST /equipe/mural/chegadas`, and the command `board.arrivals_seen`. It needs no other permission than the staff interface.
    5. There is no e-mail: a staff account keeps no address. The reader who suggested the purchase has a notice of their own ([suggestions](../acquisitions/suggestions.md), items 24 and 24a).

## 2. Origin in Koha

Corresponds to Koha news (`Koha::AdditionalContents`, the "News" tool), which has a display location (staff or OPAC), title, HTML content, and validity dates. All of Koha's tool requires `tools.edit_additional_contents`. Here, staff notes are open to all staff as in the draft, and only public notes require the portal and appearance permission. Content is plain text, so no external HTML enters the OPAC. This is outside parity areas.

Koha tells of a receipt only the staff listed on the order (`aqorder_users`, `C4::Acquisition::NotifyOrderUsers`), by e-mail and without the person who created it. Here the person who created the line is told (item 10); a list of other people to tell is outside this version.

## 3. Outside this version

- Other people to tell when an order line arrives (Koha: `aqorder_users`; the switch counts them).
- Validity, with publication and expiry dates, for notes (news have it).
- Notes by branch and language.
- Pinned notes.
