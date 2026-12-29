# Messages about the account: welcome, password change and payment receipt (v0)

> Status: v0, item `W2-25`, PR 2 of the [evolution roadmap](../../architecture/03-reconstruction-strategy.md#evolution-roadmap-v75-audit). Based on: [notices](notices.md), [message preferences](message-preferences.md), [policy choices](../operations/policy-choices.md), [account](account.md) and [patron account](../opac/patron-account.md). Based on Koha 26.05.06.

Three things that happen to a patron's account deserve an e-mail: the account now exists, its password changed, and a payment or a write-off was recorded. None is a preference of the patron, as in Koha: the library chooses whether it sends each.

## 1. Behavior

1. **The choices.** Three yes-or-no choices in the group "Messages about the account" of the [choice registry](../operations/policy-choices.md):

   | Choice | Koha | A new library |
   |---|---|---|
   | `circulation.account_messages.welcome_email` | `AutoEmailNewUser` | no |
   | `circulation.account_messages.password_change_email` | `NotifyPasswordChange` | yes |
   | `circulation.account_messages.payment_receipt_email` | `AutomaticEmailReceipts` | no |

   These are the values of a new Koha, and they hold until the library chooses. The switch from Koha saves the values Koha had.
2. **By e-mail only.** Each goes to the address the library's notices go to, from the patron's home branch for the first two and from the desk of the payment for the receipt, on the sender's next pass. A patron without an address gets nothing: no printed notice and no failure on the notice center. There is no short text for the phone.
3. **Welcome** (`WELCOME`). Queued when the staff add a patron, and when a self-registration becomes a patron. Its text has `{name}`, `{library}` and `{card}`, the card number.
4. **Password change** (`PASSWORD_CHANGE`). Queued when a patron's password is set by the staff, by the patron on the account, or through password recovery. It carries neither the password nor who changed it, and asks the patron to contact the library if they did not ask for the change. Its text has `{name}` and `{library}`.
5. **Payment receipt** (`ACCOUNT_PAYMENT`, and `ACCOUNT_WRITEOFF` for a write-off). Queued with the payment, in the same transaction. Its text has `{name}`, `{library}`, `{amount}` and `{lines}`: one line for each debit the credit went to, with what the debit is, how much of it was paid and how much is left. These values are the ones of that moment: a later payment, or the undoing of this one, does not rewrite a receipt that waits. A settlement by replacement or compensation ([account](account.md), item 34) has no receipt by e-mail, as in Koha, which has no letter for it; the printed one serves it.
6. **The texts** are among those the library can change, with a preview ([notices](notices.md), items 34 to 37 and 51 to 55).
7. **The notice center** shows the messages with the others, by kind, and can send one again ([notices](notices.md), items 42 to 46). A receipt sent again says what the first said.
8. **History.** The change of a choice shows in the History of the choices; the queued messages are among the patron's notices, in the export of the patron's data and in what anonymizing removes ([LGPD](lgpd.md)).

## 2. Edge cases

1. A choice at no: nothing is queued, and turning it on tells of nothing that happened before.
2. A payment refused, or a password change refused: nothing is queued.
3. A payment that covers two fines and part of a third: one receipt with three lines, the third with what is left.
4. A payment larger than the lines chosen goes on to the others ([account](account.md), item 12), as one of a self-check terminal may be (item 56 there): the receipt lists those too, after the ones chosen.
5. The staff remove a patron's password: no message, since there is no new password to warn of.
6. A patron who registers and chooses a password in the same step: the welcome only.
7. Patrons brought by the switch or by a spreadsheet: no message, whatever the choice.
8. A record made by mistake whose patron was already sent the welcome: the notice is movement ([LGPD](lgpd.md), item 41), so the record is anonymized and not deleted.

## 3. Origin in Koha

- `members/memberentry.pl`, `opac/opac-memberentry.pl` and `opac/opac-registration-verify.pl` (`AutoEmailNewUser`, letter `WELCOME`); `Koha::Patron::set_password` (`NotifyPasswordChange`, letter `PASSWORD_CHANGE`); `Koha::Account::pay` (`AutomaticEmailReceipts`, letters `ACCOUNT_PAYMENT` and `ACCOUNT_WRITEOFF`).

## 4. Deviations and choices

- **No message for patrons a spreadsheet brings.** Koha sends the password message for each password the file sets, and the welcome when the import asks for it. A file of a thousand patrons is the library's own act, and a thousand e-mails cannot be taken back.
- **A receipt without an address is not queued.** Koha queues it and its sender marks it as failed. The printed receipt ([receipts](receipts.md)) serves these patrons, and a failure for each of their payments would hide the real ones on the notice center.
- **The same password again.** Koha says nothing when the new password equals the old. Here the message goes: the server keeps only hashes, and an extra warning harms nobody.
- **The letters' own texts do not come from Koha**, as the text of no circulation letter does ([cutover](../migration/koha-cutover.md), item 9d).

## 5. Parity

Rules read in Koha's source; no recorded scenario. Exit class N2: `crates/elzevir-store/tests/account_messages.rs` and `crates/elzevir/tests/account_messages_page.rs`.
