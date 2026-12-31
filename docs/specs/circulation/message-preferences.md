# Message preferences (v0)

> Status: v0, task 8.2 of [doc 03](../../architecture/03-reconstruction-strategy.md) (Phase 8, approved by Paulo on 2026-12-04; gap inventory item A15 of the [cutover gaps](../migration/gaps.md)). Based on: [due notices](due-notices.md), [automatic renewal](automatic-renewal.md), [notices](notices.md) (the hold notice), and Koha's `C4::Members::Messaging`.

Each patron chooses, for each message the library sends, how they want it: by e-mail, by SMS, or not at all. The patron's category gives the choices a new patron starts with. Koha calls these the messaging preferences (`EnhancedMessagingPreferences`).

Task 8.2 is delivered in five parts:

- **8.2a**: one set of preferences for the six messages, with the transports, for patrons and categories; the hold notice follows the patron's preference (items 1 to 8).
- **8.2b**: the switch brings every message's preferences, with SMS (item 9).
- **8.2c**: the checkout and check-in notices, queued at the desk (items 10 to 12).
- **8.2d**: messages to the phone (items 13 to 18; Paulo approved the design on 2026-12-04), in three parts:
  - **d-1**: the patron's mobile number, and what the switch brings of it;
  - **d-2a**: the WhatsApp and SMS channels, the queue to the phone and the built-in short texts (items 19 to 21);
  - **d-2b**: the mobile boxes and number on the screens, the library's own short texts and the test message (items 22 to 24);
  - **d-3**: Telegram (items 25 to 27).
- **8.2e**: the proof on the oracle: the notices queued on the same day match Koha's set.

## 1. Behavior

1. **Messages.** The Elzevir has twelve messages a patron may want: nine of Koha's `message_attributes`, one for its three of interlibrary loan ([interlibrary loan](interlibrary-loan.md), item 60), the library's answer to a purchase suggestion, and the alert of a new serial issue. Koha sends these two by e-mail to every reader without a preference ([suggestions](../acquisitions/suggestions.md), item 24, and [serial alerts](../serials/history-and-alerts.md), item 28):

   | Message | Koha | Digest | Days |
   |---|---|---|---|
   | before the due date | `Advance_Notice` | yes | 1 to 30 |
   | on the due date | `Item_Due` | yes | no |
   | automatic renewal result | `Auto_Renewals` | yes | no |
   | hold waiting | `Hold_Filled` | yes | no |
   | checkout | `Item_Checkout` | no | no |
   | check-in | `Item_Check_in` | no | no |
   | the enrolment that is about to end ([expiry notices](expiry-notices.md)) | `Patron_Expiry` | no | no |
   | hold still waiting for pickup ([hold reminder](hold-reminder.md)) | `Hold_Reminder` | no | no |
   | a book on loan is asked back ([recall](recall.md), item 29) | `Recall_Requested` | no | no |
   | purchase suggestion | none | no | no |
   | new serial issue | none | no | no |
   | requests to other libraries | `Ill_ready`, `Ill_unavailable`, `Ill_update` | no | no |

   Koha's three messages of interlibrary loan become the one here: a patron or a category with any of them has it, by every transport one of the three has. In a Koha where nobody chose any of the three, everyone starts with it by e-mail, as in a new library.

   Koha's `Recall_Waiting` is the message of the hold that is waiting ([recall](recall.md), item 31).
2. **Transports.** Each preference names its transports: e-mail, SMS, or both (Koha's `borrower_message_transport_preferences`). A preference with no transport is no preference. Koha's `phone` and `itiva` transports need telephone services the Elzevir does not have.
3. **Patron and category.** A patron and a patron category each have at most one preference per message, with its transports, its digest where the message has one, and its days for the notice before the due date. A new patron starts with a copy of the category's (Koha: `SetMessagingPreferencesFromDefaults`); a later change to the category does not change its patrons ([due notices](due-notices.md), item 2).
4. **Writes.** `patrons.set_due_notices` replaces all of a patron's preferences, with the patrons permission or by the patron on the OPAC; `circ.set_due_notices` replaces a category's, with the notices permission ([due notices](due-notices.md), item 3). Days outside 1 to 30, a digest for the checkout, the check-in, the purchase suggestion, the new serial issue, the enrolment that ends, the hold reminder, the requests to other libraries or the book asked back, or an unknown patron or category are refused without writes.
5. **The mobile transport on the screens.** Its boxes appear only when the library has a channel to the phone (item 15), as Koha's form shows the SMS column only with `SMSSendDriver`. Until then a preference keeps its SMS transport when the form saves it, so a preference the switch brought is not lost.
6. **Screens.** The patron's form (`/equipe/leitores/{id}/avisos`), the OPAC account (`/conta/avisos`) and each category's row on the "Notices" screen (`/equipe/admin/avisos/vencimento`) show the messages, each a box with its transports, digest and days under it. The box of the enrolment that ends shows only while the library sends that notice ([expiry notices](expiry-notices.md), item 2), and the box of the hold reminder only while it sends that reminder ([hold reminder](hold-reminder.md), item 2).
7. **The hold notice** follows the patron's "hold waiting" preference, in place of the category's choice of e-mail and print of [notices](notices.md), item 23. E-mail goes to the address the library's choice gives ([patrons](patrons.md), item 76). The mobile transport goes to the patron's mobile number (item 14). A transport the patron cannot get (e-mail without an address, mobile without a number) is skipped, and the patron gets one printed notice in its place, however many are skipped, as Koha prints the `HOLD` letter (`_koha_notify_reserve`). A patron with no preference gets no notice.
8. **The stored choices of the Elzevir before 8.2a** (migration 93). The notices before and on the due date and the automatic renewal result keep their days and digest, by e-mail. A category's hold notice with e-mail, print or both becomes the category's "hold waiting" preference by e-mail, and every patron of the category gets a copy, since the category's choice used to apply to them all. A patron without an e-mail address still gets the printed notice (item 7); a patron with one now gets the e-mail where only print was chosen.

10. **The checkout and check-in notices** (8.2c). A checkout queues a notice of the loan for a patron with the "checkout" preference, and a check-in that ends a loan queues one for a patron with the "check-in" preference (Koha: `SendCirculationAlert`, letters `CHECKOUT` and `CHECKIN`). The checkout notice comes from the branch whose rules the loan follows (the Item's holding branch, Koha's `CircControl`) and gives the due date; the check-in notice comes from the desk's branch. Each goes out on the sender's next pass, like the other notices; the library may write its own text for each ([notices](notices.md), items 34 to 37).
11. **One notice for a visit.** While the patron's notice of the same kind and transport has not gone out, a new checkout or check-in adds its Item to it instead of queuing another (Koha: `C4::Message::find_last_message` and `append`). A patron without an e-mail address gets the notice as failed, where Koha's queue ends after its sender finds no address, and the Items of that day join it. By mobile, the same holds for the mobile number: a patron without one gets the notice as failed.
12. **What queues nothing.** A renewal sends no notice until the library turns it on, as Koha with `RenewalSendNotice` off, its default; then the "checkout" preference asks for it too ([notices of a renewal and of a hold placed](renewal-and-hold-placed-notices.md), items 2 and 3). A check-in of an Item not on loan (a local use) has no patron. The switch does not bring Koha's queue, so a notice Koha had not sent stays with Koha.

13. **Messages to the phone.** Koha's `sms` transport is the Elzevir's "mobile" transport: the patron chooses e-mail, mobile or both, and the switch brings Koha's SMS choices to it. Which channel carries a message to the phone is the library's choice, not the patron's, as in Koha Nexus, whose driver sends Koha's SMS notices by Telegram or WhatsApp (`SMS::Send::KohaEasy::Gateway`).
14. **The mobile number** (d-1). A patron has at most one mobile number, stored complete: `+`, the country code and the number (E.164). A typed number is completed with the library's country and area code (`[notices] country` and `area` of `elzevir.toml`; Brazil and no area code by default), by Koha Nexus's rules (`KohaEasy::Messaging::normalize_phone`): punctuation, the trunk zero and the carrier code go; a Brazilian number gets the area code when it has none and the ninth digit of a mobile; a Brazilian landline (eight digits from 2 to 5) is kept, since WhatsApp may reach it; a number with an unknown area code, or that makes no number, is refused. The switch brings Koha's `smsalertnumber` by these rules, and the report counts the numbers complete, corrected, landlines and left out. The number is personal data: anonymizing a patron removes it ([LGPD](lgpd.md)), and the export carries it. Until a channel is configured, the patron's form does not show it and saving keeps it.
15. **Channels** (d-2, d-3). Each is off until `elzevir.toml` configures it, with its token in an environment variable as the mail server's password: WhatsApp, through an Evolution API v2 gateway or a gateway that takes Koha Nexus's JSON body; Telegram, through the library's bot; SMS, through a provider that takes the same JSON body. A message to the phone goes by Telegram when the patron linked the number to the bot, else by WhatsApp, else by SMS, as Koha Nexus tries Telegram before WhatsApp.
16. **Short texts** (d-2). Each notice has a short text for the phone, built in and replaceable by the library's own like the e-mail text ([notices](notices.md), items 34 to 37), and the notices screen sends a test message.
17. **Linking Telegram** (d-3). The patron opens the library's bot and shares their own contact; the server reads the bot in the background and links the chat to the patron with that mobile number; `/stop` undoes it. The link is personal data, removed when the patron is anonymized and carried by the export.
18. **Koha Nexus's own alerts** (reminders before the due date, overdue alerts and the daily digest to the library) are not brought: the notices before and on the due date and the overdue notices do their work, and the server's daily state belongs to the panel.
19. **The queue to the phone** (d-2a). Each transport of a preference queues its own notice: by e-mail as before, and by mobile to the patron's mobile number, for the six messages. The notices before and on the due date, the automatic renewal result and the checkout and check-in notices of a patron without a mobile number are queued as failed, where Koha's sender ends with `MISSING_SMS` (`C4::Letters::_send_message_by_sms`); the hold notice follows item 7. The overdue notices keep the transports of their levels ([notices](notices.md)).
20. **The sender** (d-2a). With `[notices.whatsapp]` (`url`, `token_env`, and `gateway`: `evolution`, the default, which needs `instance`, or `json`) and `[notices.sms]` (`url`, `token_env` and `max_chars`, 160 by default) in `elzevir.toml`, the server sends the pending mobile notices every 15 minutes, as it sends e-mail. Evolution API gets `POST {url}/message/sendText/{instance}` with the token in the `apikey` header and `{"number", "text"}`, the number without `+`; a JSON gateway and the SMS provider get `POST {url}` with `Authorization: Bearer` and `{"number", "to", "text"}`, `to` with `+` (Koha Nexus's `send_whatsapp`). A notice goes by the first channel that takes it (a 2xx answer). A channel that refuses it (another 4xx answer than those below) passes it to the next. One that answers 408 or 5xx leaves this notice for later, as a mail server that refuses for now ([notices](notices.md), items 21b and 21c), and the others go on. One that cannot be reached, answers 429, or refuses the library's key (401 and 403; from Telegram 401 and 404, because its 403 is a patron who blocked the bot) takes nothing more in that run: what is its own waits, and does not go by the next channel (item 20b); the notices of the other channels go on. A refused key shows at once in the health of the system ([system health](../operations/system-health.md), item 10b), and blames no number. A notice that no channel takes fails, or waits while no other goes out ([notices](notices.md), item 17b.1), and so does every pending mobile notice when the library has no channel, as Koha fails an SMS without a driver (`C4::SMS::send_sms`, `SMS_SEND_DRIVER_MISSING`).
20a. **The hours of the day.** Messages to the phone go out from 8:00 to 20:00 in the library time zone, because the daily runs queue most of them right after midnight and a server left on would wake people up. `phone_from_hour` and `phone_until_hour` in `[notices]` of `elzevir.toml` change the hours (0 and 24 for the whole day); the first comes before the second, or the file does not load. Outside them the notices wait, pending, and the test message of item 24 still goes. E-mail has no hours. Koha's queue has none for either ([DEV-0077](../../known-deviations.md)).
20b. **A channel without its token** ([notices](notices.md), item 18f) keeps its place in the order and takes nothing: a notice that reaches it waits, as for a channel that cannot be reached (item 20). It does not go by the next channel, because every message of the library would then go by it, and SMS is usually paid by the message. Telegram without its token holds only the notices of patrons who linked their chat; the others pass on as always. The boxes and numbers stay on the screens (item 22).
21. **The built-in short texts** (d-2a). Each message has one line in the server's language, with the branch's name first, as Koha Nexus's SMS letters: the titles, joined by `; `, each with its due date in the notices before and on the due date, the checkout and the automatic renewal result, where a loan not renewed says so; the hold waiting gives the last day; a decision on a purchase suggestion gives the title, and the reason when declined ([suggestions](../acquisitions/suggestions.md), item 24). By SMS, a text longer than `max_chars` is cut to `max_chars` − 3 characters and `...`, as Koha's `SMSSendMaxChar`; WhatsApp takes it whole.
22. **The mobile boxes and the number** (d-2b). With a channel configured, each message on the three screens (item 6) has a second box, "message to the phone", beside its e-mail box, and a message with either box is wanted. The patron's form at the desk shows the mobile number: a typed number is read by the rules of item 14 and refused, with the form kept as typed, when it is not one; an empty field removes it. The OPAC account shows the boxes but not the number, which the patron changes at the desk until task 8.6. Without a channel, item 5 holds.
23. **The library's short texts** (d-2b). With a channel configured, the notices screen shows each notice's short text below its e-mail text: one line of at most 480 characters (three SMS of 160), with the notice's placeholders (`{name}`, `{library}`, `{items}`, and `{date}` for the hold; `{name}`, `{library}`, `{title}`, `{author}` and `{reason}` for a decision on a purchase suggestion). The built-in text, saved as it is or by its button, removes the library's. The sender fills the library's text as it fills the built-in one (item 21), and cuts it for SMS.
24. **The test message** (d-2b). With a channel configured, the notices screen sends a test message to a mobile number typed by the rules of item 14, by the channels in the order of item 15, and shows which channel took it, or that none did. Nothing is recorded: it is no patron's notice. Koha Nexus's installer has the same test.
25. **The Telegram channel** (d-3). `[notices.telegram]` in `elzevir.toml` gives `token_env`, the variable that holds the bot's token, and `api`, `https://api.telegram.org` by default. A mobile notice goes by Telegram first when one of the patron's links has the notice's number: `POST {api}/bot{token}/sendMessage` with `{"chat_id", "text"}` (Koha Nexus's `send_telegram`); a patron without such a link, or a refusal (another 4xx), passes it to WhatsApp and then SMS (item 20). The test message (item 24) goes by WhatsApp and SMS only, since a typed number has no chat.
26. **Linking** (d-3). Every two minutes, as Koha Nexus's `kei-telegram-link`, the server reads the bot's new messages (`getUpdates` from the last one read, which the database keeps). In a private chat, a shared contact that is the sender's own (`contact.user_id` equal to `from.id`), read by the rules of item 14, links the chat to every patron with that mobile number, in place of the chat's earlier links, and the bot says so, or says that no patron has that number; a contact of someone else is refused. `/stop` removes the chat's links. Any other message gets the request to share the contact, with its button. Groups are ignored. A link keeps the number it was made for, so a patron whose number changes is no longer reached by it.
27. **Privacy** (d-3). A link (chat and number) is personal data: anonymizing the patron removes it and the export carries it ([LGPD](lgpd.md)). The audit log of a reading records only how many changes it made.
28. **The proof** (8.2e). The proof of the notices before and on the due date ([due notices](due-notices.md), items 18 to 20) compares each transport: on the oracle's copy, fictional patrons want them by e-mail, by SMS, by both, and by SMS in a digest, some with a mobile number and one without, and Koha's `advance_notices.pl` queues one letter for each transport, with an SMS letter beside each e-mail letter. The Elzevir gives one notice for each transport too, its mobile transport recorded as Koha's `sms`, and each pair must agree. Koha queues an SMS for a patron without a number, which fails when sent (`MISSING_SMS`), as the Elzevir's mobile notice fails (edge case 17). On 2026-12-04 the oracle's copy gave 13 notices, 4 of them by SMS, and all 13 were the same. The checkout, check-in and hold notices are queued at the desk, not by the day's run; their tests are edge cases 8 to 12 and 16 to 17.

## 2. Edge cases

1. A category with "hold waiting" by e-mail: a new patron of the category gets it; a patron already in the category before the change keeps their own.
2. A patron with "hold waiting" by e-mail and no address: one printed notice.
3. A patron with no "hold waiting" preference: no notice, even when their category has one.
4. A checkout preference with digest: refused.
5. A preference with SMS saved from a form that does not show SMS: SMS stays.
6. A category whose only hold notice was print: its patrons get "hold waiting" by e-mail, and those without an address get the printed notice as before.
7. In the switch, a check-in row by e-mail and SMS with digest comes by both, without digest; a checkout row by SMS only comes by SMS; a check-in row by phone only does not come, and the report counts the patron.

8. Two checkouts by a patron with "checkout" by e-mail, before the sender runs: one notice with both Items; a third after it ran: a new notice.
9. The same Item checked out, returned and checked out again before the sender runs: one checkout notice, with the latest due date, and one check-in notice.
10. A patron with "check-in" by e-mail and no address: one failed notice for the day's check-ins.
11. A patron with "checkout" by SMS alone, or with no preference: no notice.
12. A local use, or a renewal while the library does not tell of renewals: no notice.

13. A patron typed with "(44) 9876-5432": stored as `+5544998765432`. With "9876-5432" and the library's area code 44, the same; without an area code, refused.
14. The switch with `smsalertnumber` "44 3524-1234", "+351 912 345 678" and "abc": the landline and the Portuguese number come, "abc" does not, and the report counts one complete, one landline and one left out.
15. Anonymizing a patron with a mobile number: the number goes.

16. A hold waiting for a patron with "hold waiting" by e-mail and mobile, without an e-mail address and with a number: one printed notice and one mobile notice.
17. A checkout by a patron with "checkout" by mobile and no number: one failed mobile notice, which the day's checkouts join.
18. A mobile notice when WhatsApp answers 400 and SMS answers 200: sent by SMS. When WhatsApp answers 503: still pending after the run. With no channel: failed.
19. An SMS text of 200 characters with `max_chars` 160: 157 characters and `...`.

20. With WhatsApp configured, the patron's form typed with "(44) 9876-5432" stores `+5544998765432`; typed with "12": refused, nothing saved. Without a channel, the number stays as it was.
21. A patron's "checkout" with only the mobile box: by mobile alone. The box absent from the form (no channel): the stored mobile transport stays.
22. A short text with two lines, more than 480 characters, or `{date}` in a checkout text: refused.
23. A test message with no channel taking it: the screen says none did, and the queue is unchanged.

24. A patron who shared their own contact "+55 44 99876-5432": linked; their next mobile notice goes by Telegram. Two patrons with that number (a family): both linked to the chat.
25. A contact of someone else, or a number no patron has: no link, and the bot says why. `/stop`: the links of the chat go, and the next notice goes by WhatsApp.
26. Telegram answers 403 (the patron blocked the bot): the notice goes by WhatsApp.
27. Anonymizing a linked patron: the link goes.

28. The proof's patrons on the oracle: a notice by e-mail and SMS gives two notices on each side; an SMS-only digest of two loans gives one SMS notice with both Items; a patron by SMS without a number still has the notice queued on each side.

## 3. Origin in Koha

- `C4::Members::Messaging` (`GetMessagingPreferences`, `SetMessagingPreference`, `SetMessagingPreferencesFromDefaults`).
- `borrower_message_preferences`, `borrower_message_transport_preferences`, `message_attributes`, `message_transports`.
- `members/messaging.pl` and `opac/opac-messaging.pl`, with `EnhancedMessagingPreferences` and `EnhancedMessagingPreferencesOPAC`, and `SMSSendDriver` for the SMS column.
- `C4::Letters::_send_message_by_sms` (`MISSING_SMS`), `C4::SMS::send_sms` (`SMS_SEND_DRIVER_MISSING`) and the `SMSSendMaxChar` preference.
- `C4::Reserves::_koha_notify_reserve` (`Hold_Filled`) and `C4::Circulation::SendCirculationAlert` (`Item_Checkout`, `Item_Check_in`), with `C4::Message::find_last_message` and `append`, and the `RenewalSendNotice` preference.
- Koha Nexus's `KohaEasy::Messaging` (`normalize_phone`, `send_whatsapp`, `send_telegram`, `telegram_poll`, `telegram_call`) and its SMS::Send driver, in the installer's section "31. MESSAGING".

## 4. Out of scope

- Koha's `phone` and `itiva` transports, and the messages of modules the Elzevir does not have (item 1).
- Koha's circulation alert matrix (`ItemCirculationAlertPreference`), which turns the checkout and check-in notices off by branch, category and item type: Koha installs it with everything on.
