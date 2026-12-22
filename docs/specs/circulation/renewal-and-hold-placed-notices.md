# Notices of a renewal and of a hold placed (v0)

> Status: v0, item `W2-25`, PR 4 of the [evolution roadmap](../../architecture/03-reconstruction-strategy.md#evolution-roadmap-v75-audit). Based on: [notices](notices.md), [message preferences](message-preferences.md), [policy choices](../operations/policy-choices.md), [renewal](renewal.md) and [holds](holds.md). Based on Koha 26.05.06.

Three messages Koha can send when something is done, and that a new Koha does not send: a loan was renewed, a hold was placed (to its patron), and a hold was placed (to the library). The library turns on each.

## 1. Behavior

1. **The choices.** Three yes-or-no choices of the [choice registry](../operations/policy-choices.md), in the group "Notices of renewals and new holds", all "no" in a new library, as in a new Koha. The switch from Koha saves the values Koha had.

   | Choice | Koha |
   |---|---|
   | `circulation.renewal_notices.renewal_notice` | `RenewalSendNotice` |
   | `circulation.hold_notices.hold_placed_patron_email` | `EmailPatronWhenHoldIsPlaced` |
   | `circulation.hold_notices.hold_placed_library_email` | `emailLibrarianWhenHoldIsPlaced` |

2. **Renewal** (`RENEWED`; Koha's letter `RENEWAL`). While the choice is on, each loan renewed queues a notice for a patron who wants the "checkout" message, by the transports of that preference. It holds for every way to renew: the desk, the patron's account, the API, SIP2 and the automatic renewals. It comes from the branch the renewal was made at, or from the one that holds the Item when no desk made it, and lists the Items with their new due dates. Like the checkout notice ([message preferences](message-preferences.md), item 11), a renewal joins the patron's notice of a renewal that has not gone out.
3. **The preference says so.** While the choice is on, the box of the "checkout" message reads "checkout and renewal" on the patron's form, in the OPAC and in the categories, as in Koha's OPAC.
4. **Hold placed, to the patron** (`HOLDPLACED_PATRON`). While the choice is on, a hold placed at the desk, in the OPAC, by the API or by a routing slip ([routing lists](../serials/routing-lists.md)) queues an e-mail for its patron, from the pickup branch. It confirms the hold and says that the library tells when the Item is ready. It is no preference of the patron, as in Koha. A patron without an address gets nothing, and the notice center shows no failure ([messages about the account](account-messages.md), item 2).
5. **Hold placed, to the library** (`HOLDPLACED`). While the choice is on, the same hold queues an e-mail to the patron's home branch, at the e-mail address of the branch. It names the title, the patron with their card number, and the pickup branch. A branch without an address gets nothing; before the choice is saved, its preview says how many branches have none.
6. **The title.** Both messages keep the title of the hold until they go, and then it is deleted, as for a cancelled hold ([holds](holds.md), item 24): a list of what a patron asked for would be a reading history they did not agree to keep. One that failed keeps it, to go again.
7. **The texts** can be changed and previewed ([notices](notices.md), items 34 to 37 and 51 to 55). The renewal has the placeholders of the checkout; the confirmation to the patron has `{name}`, `{library}` (the pickup branch) and `{title}`, and the message to the library has `{name}`, `{library}`, `{title}`, `{pickup}` and `{card}`. The renewal has a short text for the phone; the two others go by e-mail only.
8. **The notice center** shows them by kind and sends one again: a renewal and a hold placed to the patron's address of now, and the message to the library to the branch's; without one, the page says that the branch has none. A message about a hold that has gone out cannot go again, since its title was deleted, and the page says why (`Forgotten`).

## 2. Edge cases

1. The choices at no: nothing is queued, and turning one on tells of nothing that happened before.
2. A renewal refused, or a hold refused: nothing is queued.
3. Two loans renewed before the sender runs: one notice with both Items. The same loan renewed twice: one line, with the last due date.
4. A patron with "checkout" by mobile and no number: the notice of the renewal is queued as failed, and the day's renewals join it.
5. A patron with "checkout" and with the result of the automatic renewals: both notices go, as in Koha.
6. A hold cancelled before the e-mail goes: the e-mail goes, since the hold was placed; the cancellation has its own notice.
7. The home branch and the pickup branch are different: the message to the library goes to the home branch, as in Koha, and names the pickup branch.
8. Anonymizing the patron: the messages that wait never go, and their titles are deleted ([LGPD](lgpd.md), item 4).
9. Holds the switch brings from Koha: no message.

## 3. Origin in Koha

- `C4::Circulation::AddRenewal` (`RenewalSendNotice`) and `SendCirculationAlert` (letter `RENEWAL`, preference `Item_Checkout`).
- `C4::Reserves::AddReserve` (`emailLibrarianWhenHoldIsPlaced`, letter `HOLDPLACED`, `Koha::Library::inbound_email_address`; `EmailPatronWhenHoldIsPlaced`, letter `HOLDPLACED_PATRON`).

## 4. Deviations and choices

- **A branch without an e-mail address gets nothing.** Koha falls back to the address of the whole system (`ReplytoDefault`, `KohaAdminEmailAddress`). Here the message is queued with the address of the branch, and the preview of the choice says which branches miss one; the address for answers ([notices](notices.md), item 18a) only receives answers.
- **The message to the library also names the pickup branch and the card number**, which Koha's own text leaves out, so that the staff find the hold.
- **The letters' own texts do not come from Koha**, as the text of no circulation letter does ([cutover](../migration/koha-cutover.md), item 9d).

## 5. Parity

`livre` for the texts. When each notice is queued follows Koha's code, with no recorded scenario: with the three preferences at their values of a new Koha nothing is sent.
