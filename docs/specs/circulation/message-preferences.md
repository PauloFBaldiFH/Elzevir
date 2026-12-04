# Message preferences (v0)

> Status: v0, task 8.2 of [doc 03](../../architecture/03-reconstruction-strategy.md) (Phase 8, approved by Paulo on 2026-12-04; gap inventory item A15 of the [cutover gaps](../migration/gaps.md)). Based on: [due notices](due-notices.md), [automatic renewal](automatic-renewal.md), [notices](notices.md) (the hold notice), and Koha's `C4::Members::Messaging`.

Each patron chooses, for each message the library sends, how they want it: by e-mail, by SMS, or not at all. The patron's category gives the choices a new patron starts with. Koha calls these the messaging preferences (`EnhancedMessagingPreferences`).

Task 8.2 is delivered in five parts:

- **8.2a**: one set of preferences for the six messages, with the transports, for patrons and categories; the hold notice follows the patron's preference (items 1 to 8).
- **8.2b**: the switch brings every message's preferences, with SMS (item 9).
- **8.2c**: the checkout and check-in notices, queued at the desk.
- **8.2d**: SMS: the patron's SMS number (with what the switch brings of it), a sender configured in `elzevir.toml` (off by default), and the queue sending SMS notices.
- **8.2e**: the proof on the oracle: the notices queued on the same day match Koha's set.

## 1. Behavior

1. **Messages.** The Elzevir has six messages a patron may want (Koha's `message_attributes`):

   | Message | Koha | Digest | Days |
   |---|---|---|---|
   | before the due date | `Advance_Notice` | yes | 1 to 30 |
   | on the due date | `Item_Due` | yes | no |
   | automatic renewal result | `Auto_Renewals` | yes | no |
   | hold waiting | `Hold_Filled` | yes | no |
   | checkout | `Item_Checkout` | no | no |
   | check-in | `Item_Check_in` | no | no |

   Koha's other messages (interlibrary loans, recalls, the hold reminder and the expiry notice) belong to modules the Elzevir does not have yet.
2. **Transports.** Each preference names its transports: e-mail, SMS, or both (Koha's `borrower_message_transport_preferences`). A preference with no transport is no preference. Koha's `phone` and `itiva` transports need telephone services the Elzevir does not have.
3. **Patron and category.** A patron and a patron category each have at most one preference per message, with its transports, its digest where the message has one, and its days for the notice before the due date. A new patron starts with a copy of the category's (Koha: `SetMessagingPreferencesFromDefaults`); a later change to the category does not change its patrons ([due notices](due-notices.md), item 2).
4. **Writes.** `patrons.set_due_notices` replaces all of a patron's preferences, with the patrons permission or by the patron on the OPAC; `circ.set_due_notices` replaces a category's, with administration permission ([due notices](due-notices.md), item 3). Days outside 1 to 30, a digest for the checkout or check-in, or an unknown patron or category are refused without writes.
5. **SMS on the screens.** The SMS boxes appear only when the library has an SMS sender (8.2d), as Koha's form shows the SMS column only with `SMSSendDriver`. Until then a preference keeps its SMS transport when the form saves it, so a preference the switch brought is not lost.
6. **Screens.** The patron's form (`/equipe/leitores/{id}/avisos`), the OPAC account (`/conta/avisos`) and each category's row on the "Notices" screen (`/equipe/admin/avisos/vencimento`) show the six messages, each a box with its transports, digest and days under it.
7. **The hold notice** follows the patron's "hold waiting" preference, in place of the category's choice of e-mail and print of [notices](notices.md), item 23. E-mail goes to the patron's address. A patron with the preference who cannot get any of its transports (no e-mail address, and no SMS sender or number) gets one printed notice instead, as Koha prints the `HOLD` letter (`_koha_notify_reserve`). A patron with no preference gets no notice. Until 8.2d, SMS is not sent: a preference with SMS alone gives a printed notice.
8. **The stored choices of the Elzevir before 8.2a** (migration 93). The notices before and on the due date and the automatic renewal result keep their days and digest, by e-mail. A category's hold notice with e-mail, print or both becomes the category's "hold waiting" preference by e-mail, and every patron of the category gets a copy, since the category's choice used to apply to them all. A patron without an e-mail address still gets the printed notice (item 7); a patron with one now gets the e-mail where only print was chosen.

## 2. Edge cases

1. A category with "hold waiting" by e-mail: a new patron of the category gets it; a patron already in the category before the change keeps their own.
2. A patron with "hold waiting" by e-mail and no address: one printed notice.
3. A patron with no "hold waiting" preference: no notice, even when their category has one.
4. A checkout preference with digest: refused.
5. A preference with SMS saved from a form that does not show SMS: SMS stays.
6. A category whose only hold notice was print: its patrons get "hold waiting" by e-mail, and those without an address get the printed notice as before.
7. In the switch, a check-in row by e-mail and SMS with digest comes by both, without digest; a checkout row by SMS only comes by SMS; a check-in row by phone only does not come, and the report counts the patron.

## 3. Origin in Koha

- `C4::Members::Messaging` (`GetMessagingPreferences`, `SetMessagingPreference`, `SetMessagingPreferencesFromDefaults`).
- `borrower_message_preferences`, `borrower_message_transport_preferences`, `message_attributes`, `message_transports`.
- `members/messaging.pl` and `opac/opac-messaging.pl`, with `EnhancedMessagingPreferences` and `EnhancedMessagingPreferencesOPAC`, and `SMSSendDriver` for the SMS column.
- `C4::Reserves::_koha_notify_reserve` (`Hold_Filled`) and `C4::Circulation::SendCirculationAlert` (`Item_Checkout`, `Item_Check_in`).

## 4. Out of scope

- Koha's `phone` and `itiva` transports, and the messages of modules the Elzevir does not have (item 1).
- Koha's circulation alert matrix (`ItemCirculationAlertPreference`), which turns the checkout and check-in notices off by branch, category and item type: Koha installs it with everything on.
