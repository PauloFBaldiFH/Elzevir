# Messages about and to a patron (v0)

> Status: v0, item `W2-24`, part 3 of the [evolution roadmap](../../architecture/03-reconstruction-strategy.md#evolution-roadmap-v75-audit). Based on: [patrons](patrons.md), [patron accounts](../opac/patron-account.md) and [LGPD](lgpd.md). Based on Koha 26.05.06.

A message is a short text about one patron, with its day, its author and its branch. A **message for the desk** reminds whoever serves the patron next ("the lost card was found, it is in the drawer"). A **message for the patron** shows on the patron's account on the public catalog. The staff note of the registration form stays what it is: a lasting remark, without a day or an end.

## 1. Behavior

1. **The two audiences.** Koha's `messages.message_type`: `L`, for the staff, and `B`, for the patron. The author chooses one when writing; it does not change afterwards.
2. **Writing.** On the patron's record, "New message" has the audience and the text, from 1 to 2,000 characters with its line breaks. The message keeps the time in the library time zone, the staff account and the session's branch (`patrons.write_message`). Whoever may operate the desk or see patrons may write: a message is the desk's tool. A page left with a text typed and not kept asks first, a scan at the barcode box included.
3. **For the desk.** Each open message shows in the first zone of the record, after the situation, every time the record opens: the text, the day, the author and the branch, and the button "Resolved". It does not stop a checkout and does not take the focus from the barcode field (Koha: `patron_messages.inc`).
4. **For the patron.** Each open message shows at the top of the patron's account, the latest first, with its day and branch and the button "I have read it", which ends it for the patron (Koha: `opac-dismiss-message.pl`). The author's name does not show to the patron. The record shows the message with the day it was read, or that it was not read yet, and "Take back" while it was not; when the patron has no password for the catalog, it says that too.
5. **Resolving** (`patrons.close_message`, and `patrons.read_message` by the patron). The message leaves the first zone and the account and keeps who ended it and when. It is not deleted: the record lists the last ended messages, 20 to a page, under "Earlier messages" in the section History (interface §24.2, item 8). A message ended meanwhile by someone else is refused with that fact.
6. **History.** Writing, resolving, taking back and reading show in the patron's History, without the text: the text is on the record. The audit log never holds it, the log of the switch from Koha included.
7. **Privacy.** The text is personal data. The patron's data export brings the messages for the patron and those for the desk, with their days. Anonymizing the patron deletes them, and merging two records moves them to the record kept (Koha: `Koha::Patron::merge_with`). The retention of the reading history does not touch them.
8. **The switch from Koha** brings `messages`: the type, text, day, branch and author, and the day the patron read it, with which the message comes ended. Koha deletes a message that was dealt with, so every other message comes open. The author comes as the name Koha has. A row without text, or of a patron that did not come, is left out and counted.

## 2. Edge cases

1. An empty text, one of spaces only or one of more than 2,000 characters: refused, with what was typed kept.
2. Two people resolve the same message: the second is told that it already ended, and the record shows by whom.
3. A patron opens the address of another patron's message: refused as unknown, and nothing is written.
4. A patron with 30 open messages: all show, none is cut.
5. A patron without a password for the public catalog: the message for the patron stays unread, and the record says why while it is open.
6. A message with line breaks and `<`: shown as typed, never read as HTML.
7. A branch or staff account removed afterwards: the message keeps its text and day.

## 3. Origin in Koha

- `Koha::Patron::Message`, `circ/add_message.pl`, `circ/del_message.pl`, `patron_messages.inc`, `opac/opac-dismiss-message.pl`, the table `messages`.

## 4. Deviations and choices

- **A message is not edited.** Koha lets the staff change the text (`cud-edit_message`) under the first author's name and day. A signed text that someone else can change does not say who said what; whoever made a mistake ends the message and writes another.
- **A message is ended, not deleted**, with who ended it (item 5). Koha deletes it and only its log knows.
- **Any branch may resolve it** (Koha: only the branch that wrote it, unless `AllowAllMessageDeletion`), because the patron may come to any branch and who ended it is kept.
- **By e-mail or to the phone.** Koha's same form can send a message by e-mail or SMS (types `E` and `SMS`), without keeping it on the record. Here a message for the patron may also go by the patron's address: a later part of this item, because it needs its own kind of notice.
- **SIP2** (`SIP2AddOpacMessagesToScreenMessage`, off by default): not here; showing the message on the self-checkout terminal is the item `W4-16`.

## 5. Parity

Not an area of required parity. Exit class N2, awaiting N4: `crates/elzevir-store/tests/patron_messages.rs` and `crates/elzevir/tests/patron_messages_page.rs`.
