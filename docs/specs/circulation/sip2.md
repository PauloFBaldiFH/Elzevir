# SIP2 server (v0)

> Status: v0, task 4.5. Based on 3M Standard Interchange Protocol 2.00, [checkout](checkout.md), [check-in](check-in.md), [renewal](renewal.md), [patrons](patrons.md), and [the account](account.md). Task criterion: **SIP2 scenarios with the same responses as the oracle with SIP enabled**.

Self-service terminals, return kiosks, and gates use SIP2 to talk to the library system. Elzevir responds like Koha's SIP server (`C4::SIP`), using the same rules as the desk. SIP2 is a codec translating messages into circulation commands and rejections into responses (doc 03, §1.2, item 11).

The task has two parts, each in its own PR:

- **4.5a, codec:** frames, checksum, reading requested messages, and writing responses without networking (items 1 to 15).
- **4.5b, server:** connection, terminal accounts, login, and each message tied to circulation, with oracle scenarios (items 16 onward).

## 1. Behavior

### Frames (4.5a)

1. A message ends in CR (`\r`). Before reading, clean the message as in Koha (`C4::SIP::SIPServer::read_request`): remove leading whitespace and characters that are not letters, digits, or `[\]^_\``; saem do começo e do fim os caracteres de controle e brancos; saem os LF e CRLF do meio. Uma mensagem vazia depois da limpeza é respondida com `96`.
2. A message has at most 8 KiB before CR. Above that, close the connection without responding (Koha has no limit. Elzevir bounds it, as it does all external input).
3. Read bytes as UTF-8. An invalid byte becomes U+FFFD in the field value without rejecting the message.
4. A response ends in CRLF, or CR with `terminator = "cr"` in the terminal account (Koha default: CRLF). Fixed response `96` (request to resend) and literal resend of the last response always end with CR, as in Koha.

### Error detection (4.5a)

5. The checksum is the 16-bit two's complement of the sum of message bytes through `AZ` inclusive, written as four uppercase hexadecimal digits (`C4::SIP::Sip::Checksum`). For example, `12345` gives 65281 (`FF01`).
6. A message longer than 11 bytes whose ninth byte from the end starts `AY` enables error detection in the session. The sequence number is the byte after `AY`, and the checksum after `AZ` is checked. A wrong checksum receives `96AZFEF6` and the message is not processed. `97AZFEF5` also enables detection and requests a resend.
7. With detection on, append `AY<sequência>AZ<checksum>` to every response, using the request sequence (0 if the request had none). A message without `AY` while detection is enabled disables it.
8. **Resend** (`97`): with no previous response, reply `96`. With a previous response without `AY`, repeat it literally. With `AY`, repeat it with the new sequence and checksum.

### Request messages (4.5a)

9. The message code is the first two bytes. Fixed fields follow Koha's layout (`C4::SIP::Sip::MsgType`, `%handlers`), sliced to each width, with trailing whitespace removed (like Perl `unpack "A"`). A message shorter than the layout has the fields that fit and no variable fields.
10. Variable fields follow fixed fields, separated by `|`. Each has a two-character code and value. An unknown code for the message is ignored. A duplicate code keeps the first value.
11. Elzevir reads these messages:

    | Code | Message | Fixed fields | Variable fields |
    |---|---|---|---|
    | `93` | Login | user algorithm (1), password algorithm (1) | `CN`, `CO`, `CP` |
    | `99` | SC Status | status (1), print width (3), protocol version (4) | |
    | `97` | Resend | | |
    | `23` | Patron Status | language (3), date (18) | `AO`, `AA`, `AC`, `AD` |
    | `63` | Patron Information | language (3), date (18), summary (10) | `AO`, `AA`, `AC`, `AD`, `BP`, `BQ` |
    | `17` | Item Information | date (18) | `AO`, `AB`, `AC` |
    | `11` | Checkout | SC renewal policy (1), no block (1), date (18), no-block due date (18) | `AO`, `AA`, `AB`, `AC`, `CH`, `AD`, `BO`, `BI` |
    | `09` | Checkin | no block (1), date (18), return date (18) | `AP`, `AO`, `AB`, `AC`, `CH`, `BI` |
    | `29` | Renew | third party (1), no block (1), date (18), no-block due date (18) | `AO`, `AA`, `AD`, `AB`, `AJ`, `AC`, `CH`, `BO` |
    | `65` | Renew All | date (18) | `AO`, `AA`, `AD`, `AC`, `BO` |
    | `37` | Fee Paid | date (18), fee type (2), payment type (2), currency (3) | `BV`, `AO`, `AA`, `AC`, `AD`, `CG`, `BK` |
    | `15` | Hold | mode (1), date (18) | `BW`, `BS`, `BY`, `AO`, `AA`, `AD`, `AB`, `AJ`, `AC`, `BO` |
    | `01` | Block Patron | card retained (1), date (18) | `AO`, `AL`, `AA`, `AC` |
    | `25` | Patron Enable | date (18) | `AO`, `AA`, `AC`, `AD` |
    | `19` | Item Status Update | date (18) | `AO`, `AB`, `AC`, `CH` |
    | `35` | End Patron Session | date (18) | `AO`, `AA`, `AC`, `AD` |

12. **Protocol version**: the session starts on 1.00. `93` changes it to 2.00. `99` changes it to the version in the field (`1.` gives 1.00, `2.` gives 2.00, anything else gives 1.00). `93` is read in any version (it switches to 2.00 itself). In 1.00, other 2.00-only messages (`63`, `17`, `29`, `65`, `37`, `15`, `25`, `19`, `35`) are not read, and `11` and `09` read only 1.00 fields (`AO`, `AA`, `AB`, `AC` and `AP`, `AO`, `AB`, `AC`).
13. Any other message or a message outside the version receives `96`. `01` is read in both versions; `15`, `19` and `25` only in 2.00. Every message of the standard is answered; `BX` says that all but `19` are there, as in Koha.

### Responses (4.5a)

14. Write each response in Koha field order (`handle_*` in `C4::SIP::Sip::MsgType`):
    - a required field appears even if empty (`AF|`). An empty optional field is omitted;
    - CR, LF, and CRLF inside a value become a space, and `|` becomes `&#124;`;
    - dates and times use `AAAAMMDD    HHMMSS` (four spaces) in the library time zone;
    - the due date is emitted with the loan time truncated to the minute (`C4::SIP::ILS::Item`). A hold's waiting end date (`CM`) is given by day, always with `235900` (`C4::SIP::Sip::timestamp` for a date without time);
    - yes/no values use `Y`/`N`. Denial flags use `Y` when denied and blank otherwise;
    - counts have four digits (`0003`), and `98` timeout and retries have three.
15. Written responses are `94`, `98`, `24`, `64`, `18`, `12`, `10`, `30`, `66`, `38`, `16`, `26`, `20`, `36`, and `96`, each with fields filled by the 4.5b server (items 16 onward).

### Configuration and connection (4.5b)

16. The `[sip2]` section of `elzevir.toml` enables the server. With no section, no port opens:
    - `listen`: address and port (Koha uses 6001);
    - `timeout_seconds`: inactivity that closes the connection (default 300, Koha's `client_timeout`);
    - `currency`: currency for `BH` (up to three letters. Without it, omit the field);
    - `certificate` and `key`: the files of the secure connection (item 43);
    - `[[sip2.terminals]]`: the terminals as versions before the register kept them. They enter the register once (item 36).
16a. **Response encoding.** Without `encoding`, responses are written as Koha writes them when the `SIPconfig.xml` login has no `encoding`. Perl prints text in Latin-1, one byte per character, and the checksum sums those bytes. If a character does not fit Latin-1 (for example `€`), Perl prints the entire response in UTF-8 but still sums the low byte of each character, so the checksum does not match the transmitted bytes. Elzevir does the same. With `encoding = "utf-8"` (Koha's `encoding="utf8"`), the response is sent in UTF-8 and the checksum uses the UTF-8 bytes. Paulo's choice, 2026-11-27: the default follows Koha so a terminal that works with Koha keeps working after cutover.
17. Up to 64 simultaneous connections. The next one is closed without a response.
18. **Login** (`93`): the connection's first message must be `93`. Another closes the connection without response (Koha `raw_transport`). `CN` and `CO` are the login and password of a staff account with `circulation` permission, and the account must be of a terminal of the register, turned on (item 35). On rejection or an encryption algorithm other than `0`, return `940` and wait for another `93`.
18a. **Wrong passwords wait.** A login of a terminal with a wrong password counts as a refused sign-in of the staff interface, together with those: by login and address, by login, and by address, with the same free refusals, the same growing waits up to 15 minutes and the same number the library chooses ([staff profiles](../operations/staff-profiles.md), items 21 to 23).
    - **While a wait runs** the password is not looked at, and the answer is `940`, as for any other refusal: SIP2 has no other word for it. The machine may go on asking; it neither counts nor makes the wait longer, so it signs in by itself when the wait ends.
    - **Nobody keeps the library's own machine out.** A machine that signed in since the server started answers only for its own mistakes, whatever comes from other addresses.
    - **Not counted:** a login that no terminal has, whose password nobody looks at; a right password refused because the terminal is off or its account may not operate the desk; and a login the storage could not answer. A machine that was trying while the library added it to the register, or turned it on, signs in at once (item 38).
    - **On the screen** (item 41) the last message says that the password was not checked and why, and the log has `waiting`.

    Koha checks this password as any other: with `FailedLoginAttempts` set the account stays locked until the staff unlock it, and with it empty, as it comes, nothing is counted. This is DEV-0054.
19. **SC Status** (`99`): reply `98` with Koha's example policy (`SIPconfig.xml`): check-in, checkout, and renewal yes, item update and offline mode no, timeout `100` and retries `005`, time, version, and, in 2.00, the `BX` from item 13.

### Patron (4.5b)

20. Find the patron by card (`AA`). For the terminal the patron is **blocked** when suspended, expired, or owing above the desk debt limit (`noissuescharge`, default 5.00, the choice `circulation.debt.checkout_debt_limit` of [policy choices](../operations/policy-choices.md), item 23; a limit of 0.00 blocks at any debt, "No limit" never). A blocked patron gets `Y` for the four denial flags (checkout, renewal, recall, and hold). If debt exceeds the limit, the excessive fines and fees flags (positions 11 and 12) also apply. Other flags are blank (Elzevir has no lost-card, claimed-returned, or collections status).
21. The name is `<nome> <sobrenome>`. The screen message follows `C4::SIP::ILS::Patron::new`: `Greetings from Elzevir. `, plus `Your account has expired as of <data>` when expired or `Your card will expire on <data>` when the enrolment is about to end ([the warning](expiry-notices.md), item 14), ` -- Patron blocked by fines` above the limit, the texts of the staff's restrictions (item 21a), and ` -- Patron owes <valor>` with a debit (or ` -- Patron has credit of <valor>` with a credit). The patron password (`AD`) is their OPAC password. If wrong, add ` -- Invalid password`. The password carried over in Koha format (bcrypt) during cutover also works. SIP2 only checks it. OPAC sign-in converts it to Argon2id ([Koha patrons](../migration/koha-patrons.md), item 12a).
21a. **The staff's restriction** (evolution roadmap item `W2-30`). A restriction the staff placed ([suspension](suspension.md), items 14 to 16) blocks the patron at the terminal like any other (item 20) and says ` -- ` and the text the staff wrote for the patron. Several texts are joined, oldest first, with a space where one ends. A restriction without a text only blocks, and one that ended, also today, says and blocks nothing. The staff's own reason never goes to a terminal ([suspension](suspension.md), item 17). A comment that came from Koha is the text for the patron ([Koha patrons](../migration/koha-patrons.md), item 14b), so a terminal goes on saying it after the switch. Koha: `borrowers.debarredcomment`, which `Koha::Patron::Debarments::UpdateBorrowerDebarmentFlags` joins. A restriction a rule made blocks and says no more ([DEV-0023](../../known-deviations.md)).
22. Monetary amounts (`BV`, `CC`, and messages) are written like Perl numbers without trailing zeros (`12.5`, `5`, `0`). `BV` is always present, even at zero. `CC` is the debt limit in force, or 5 when the library chose "No limit" (Koha's `limit || 5`). Koha writes the preference text as it was typed (`5.00`, `0.00`); the choice keeps the amount in cents, so `CC` gives the same number in Perl's form (`5`, `0`).
23. **Patron Information** (`64`): holds (all), overdue loans, loans, charges with something to pay (item 31), recalls (0), and holds not yet waiting. The requested list uses barcodes, sliced by `BP` and `BQ` (starting at 1), like Koha's `x_items`; the loans come latest lent first (Koha: `Koha::Patron::pending_checkouts`). Also return `BD` (address), `BE`, `BF`, `PB` (birth date `AAAAMMDD`), `PC` (category name, where Koha sends its code), and `PI` (`Y` only if the patron has no block of any kind: suspension, expired account, or debt above the limit, because Koha's debt `noissues` also disables `inet`).
24. **End session** (`35`): reply `36` with `Y` and `Thank you!`.

### Items and circulation (4.5b)

25. **Item Information** (`17`), by barcode: status `10` in transit, `12` lost, `04` checked out, `08` set aside for a hold, `01` damaged, `02` with negative "not for loan," `03` available. Security marker `02` and fee type `01` are fixed as in Koha. `AQ`, `AP`, and `BG` take home, current, and home branch names (`AQ` may take the location, item 48). `CF` carries record holds, `AH` the due date, `CM` the last day of a hold waiting for this item, and `CR` the name of its collection.
26. **Checkout** (`11`) in `C4::SIP::ILS::checkout` order at the terminal branch desk:
    1. unknown card, which is also what the card of a patron out of the terminal account's sight is ([staff profiles](../operations/staff-profiles.md), item 42c): `Invalid Patron`. Unknown barcode: `Invalid Item`;
    2. blocked patron: `Patron debarred` (suspended), `Patron expired on <data>`, `Patron has fines`, or `Patron blocked`;
    3. checked out to another patron: `Item checked out to another patron`;
    4. desk rejection: `Issue failed : <motivo>`, with Koha reason name (`TOO_MANY`, `NOT_FOR_LOAN`, `WTHDRAWN`, `RESTRICTED`, `DEBT`, `EXPIRED`, `DEBARRED`);
    5. confirmation requested: checked out to the same patron renews (under the [renewal](renewal.md) rule, as Koha's `AddIssue` calls `AddRenewal`), with `Item already checked out to you: renewing item.`, renewal `Y`, and the new due date. If renewal is refused, `Issue failed : NO_MORE_RENEWALS` (`NO_RENEWAL_FOR_ONSITE_CHECKOUTS` for on-site checkout). Another patron's hold: `Item is reserved for another patron upon return.` or, if set aside or in transit for it, `Item is on hold for another patron.`. Debt: `Outstanding Fines block issue`. Other: `Item cannot be issued: <motivo>`.
    Successful checkout returns the due date, `desensitize` `Y`, and magnetic media `N`.

    **26a. The fee of the loan** ([fees of loans](rental-fees.md)):
    1. A loan with a fixed fee is answered with `BV` (the amount after the discount, with two decimals), `BH` (the currency) and `BT` `06` (rental), when the loan is made and when it is refused after the borrower was checked (steps 4 and 5). A blocked patron, and an Item on loan to someone else, are answered without it.
    2. The terminal says in `BO` what the patron answered. With `Y` the loan is made and charged. With `N`, or no `BO`, the loan is refused and the screen says nothing of its own, so the terminal shows the fee and may ask again with `Y`. Koha also takes any other value as an acceptance.
    3. What refuses the loan for another reason is said first, whatever `BO` says.
    4. Where the library asks before lending with a fee (`circulation.debt.confirm_rental_fee`), only `Y` passes.
    5. The fee by the day or by the hour is charged as at the desk and the terminal says nothing of it, before or after, because Koha does the same. A library that charges by time should tell its patrons in another way.
    6. An Item already on loan to the same patron is renewed, and its fee follows the same steps.
27. **Check-in** (`09`) at the terminal branch desk (`AP`, if present, does not change the desk):
    - unknown barcode: reject with alert `99` and `Invalid Item`. Withdrawn item: alert `99` and `Item withdrawn, return not allowed`; where the library takes withdrawn items back ([desk exceptions](desk-exceptions.md), item 25), it is checked in with alert `99`. Lost item where the library refuses its return (item 26): alert `99` and `Item lost, return not allowed`, on loan or not. No loan: reject with `Item not checked out`;
    - checked in: `AA` with the previous borrower's card, `AQ` (home branch), `AJ`, `CS`, `CR` (the name of the collection), and `CL` (item 49);
    - with a hold: set the item aside for it, as in Koha (`holds_get_captured`). Pickup at this branch, alert `01`. Where the library chose that the hold waits for the staff ([holds](holds.md), item 14b), the item is not set aside and the answer is the same. At another branch, alert `02` (goes in transit). `CY` and `DA` (name, with email and phone in parentheses) for the patron placing the hold and `CT` with the pickup branch. A waiting hold whose patron asked to cancel it is cancelled first, as in Koha, so the answer speaks of the next hold, if any ([holds](holds.md), item 44);
    - without a hold but returning to another branch: alert `04` and `CT` with that branch. When staff still need to transfer it, `This item must still be transferred to <unidade> branch.`;
    - the **return date** (the second date, `YYYYMMDDZZZZHHMMSS`) is when the loan ends, with its fine and suspension ([check-in](check-in.md), items 15 to 19): a return kiosk that was offline, or that keeps the time the item fell in, does not charge the patron for the wait. The time is the library's whatever zone the message names, as Koha reads it. No date, text that is no date, a date after the server's time (a terminal clock that is ahead) and a date before the loan began all count as the time of the check-in, and the item is checked in ([DEV-0009](../../known-deviations.md)). Koha: `C4::SIP::ILS::Transaction::Checkin::do_checkin`; recorded by `tools/koha-parity/sip_return_date.pl` in `crates/elzevir/tests/data/koha-sip2-return-date-oracle.tsv` (Koha 26.05.06, 2026-12-21, eight cases) and compared in `crates/elzevir/tests/sip2_server.rs`;
    - `resensitize` `Y` when checked in. Alert is `Y` when there is a rejection or an alert type.
28. **Renewal** (`29`): unknown card: `Invalid patron barcode.`. Blocked patron: `Renewals not allowed.`. Item outside the patron's loans: `Item not checked out to <nome>`. Desk rejection uses the `CanBookBeRenewed` code, translated as in Koha: `Item unavailable due to outstanding holds`, `Item has reached maximum renewals`, `Item renewal is not allowed` ([renewal](renewal.md), item 9b), and `too_soon`, `overdue`, `onsite_checkout`, `too_much_owing`, and `restriction` unchanged. On renewal: new due date, empty `CK`, and `desensitize` `N`.
28a. **Renew all** (`65`, evolution roadmap item `W2-30`): the terminal renews every loan of the patron with one message. Koha: `C4::SIP::ILS::renew_all` and `C4::SIP::ILS::Transaction::RenewAll::do_renew_all`.
    - Unknown card: `66`, `0` (not done), both counts `0000`, and `Invalid patron barcode.`. Blocked patron (item 20): the same with `Renewals not allowed.`, and no loan is touched. As in Koha, and as for `29`, the patron's password (`AD`) is not checked: `23` and `63` are the messages that say whether it is right.
    - Otherwise `1`, how many loans were renewed, how many were not, then a `BM` with the barcode of each renewed loan and a `BN` with the barcode of each other. No message says why: the terminal that wants to know asks for that loan with `29`. A patron without loans gets `1` and two zeros.
    - Each loan is renewed by the same command as `29`, the desk and the patron's account, so it is refused for the same reasons ([renewal](renewal.md), items 2 and 21), and one refused does not stop the others. An on-site loan is never renewed.
    - The latest lent goes first, and the order decides: the fine of a late loan renewed first can pass the debt limit of the next ones (recorded case `debt_grows`).
    - Each renewal has its own entry in the audit trail, with the terminal's account.
    - When the system has no room for more commands after some loan was renewed, the ones left are in `BN`: `96` would make the terminal send the message again and renew twice what is renewed. With none renewed yet, the answer is `96`.

    Recorded by `tools/koha-parity/sip_renew_all.pl`, through Koha's own message handlers, in `crates/elzevir/tests/data/koha-sip2-renew-all-oracle.tsv` (Koha 26.05.06, 2026-12-23, 23 patrons and an unknown card, with the `23` and the `63` of each) and compared in `crates/elzevir/tests/sip2_renew_all/mod.rs`. `63` is recorded only for the patrons who owe nothing: Koha counts there the charges with something to pay, and Elzevir always says 0 (item 23), a gap left to the roadmap item that completes SIP2 (`W4-16`).

    **28b. The fee of the renewal**: as in item 26a, with `BV`, `BH`, `BT` and `BO`, but the fee is only said when the renewal is allowed. The choice of asking before lending does not reach a renewal, as in Koha. `65` renews each loan by the same rule: a loan with a fixed fee the patron did not accept is in `BN`, and `66` has no field to say the fee, so the terminal asks for that loan with `29`.
29. Messages with "no block" (`no_block`) are treated like other messages. Elzevir does not accept offline transactions.
30. Each processed message is logged with event `sip2.message`: terminal, code, and outcome without passwords, card numbers, or barcodes.

### Money, holds and cards (`W4-16`)

These items say what Koha does, recorded before the code. `tools/koha-parity/sip_money_and_holds.pl` sends each message through Koha's own handlers and writes the answer and what is left on the patron's account and holds in `crates/elzevir/tests/data/koha-sip2-money-and-holds-oracle.tsv` (Koha 26.05.06, 2026-12-25, 79 cases). Until the pull request that brings each message, item 13 is what Elzevir does.

31. **The charges in `64`.** The fourth count is how many charges have something to pay, whatever they are for, and the summary's fourth position lists them in `AV`, oldest first: the description, a space and what is left of it with two decimals. In Elzevir the description is the reason the staff wrote on a charge made by hand, else the title of the Item, else the name of the kind of charge in English, as the other words the terminal shows. Koha writes the description kept with the charge, which for a fine is the title and the due date. `BP` and `BQ` slice the list as in item 23, and a start past the end lists nothing. A charge paid in full is not there, and a credit is not a charge.
32. **Payment** (`37`): the date, the fee type (2), how it was paid (2) and the currency (3), then `BV` (the amount), `AO`, `AA`, `AC`, `AD`, `CG` (the number of a charge) and `BK` (the terminal's number for the payment). The answer is `38`, `Y` or `N`, the date, `AO` and `AA` as they came, `BK` when it came, and `AF` when there is something to say. The message is of 2.00 only.
    - The money pays the oldest charges first. With `CG` it pays that one, and what is over goes to the others. What is over after all of them stays as the patron's credit, so a patron who owes nothing may pay too. An account with `disallow_overpayment` refuses more than the patron's balance, without a message.
    - Zero, a negative amount or a text gets `Amount should be a positive decimal`. No amount gets `A required parameter is missing`. An unknown card gets `Invalid patron barcode.`. A charge number that does not exist is refused without a message.
    - The currency, the fee type and the patron's password are not looked at, and a blocked patron may pay. The way of paying is kept with `SIP` before it (`SIP00`); where the library requires a way of paying, one it does not have gets `Invalid payment type`. An account with `payment_type_writeoff` forgives the debt when that way comes.
    - Koha answers `Y` to `1,50` and records 1.00. It does not look at `BK`: the same payment sent twice is recorded twice. It looks for the charge number among those of every patron, and the money of one patron pays the charge of another, with `Y`.
    - The late loans the payment renewed, when the library renews by itself a loan whose fine is paid ([renewal](renewal.md), item 6d), and those it could not renew, are named in `AF`.
32a. **Payment in Elzevir** answers as item 32 says, through the same write as the desk ([account](account.md), item 56), except where the money would go wrong ([DEV-0038](../../known-deviations.md)):
    - **The same payment sent again is recorded once**, when the terminal numbers its payments (`BK`). The same terminal, number, day (of the date in the message), patron, amount, charge and way of paying are the same payment: nothing is recorded again, and the answer is `Y`, because the money is on the account. A number used again on another day, for another patron or for another amount is another payment. Without `BK` there is nothing to tell a repetition by, and each message is a payment, as in Koha.
    - **An amount** is digits with, after a point or a comma, the cents: `1,50` is 1.50. What is past the cents is dropped. Anything else gets `Amount should be a positive decimal`.
    - **A charge of another patron** is refused as one that does not exist.
    - **The terminal's account** needs the permission to receive payments, or to write off for the way of paying that forgives. Without it the answer is `N` and `Payment not allowed at this terminal`. Koha asks no permission of the account.
33. **Hold** (`15`): the mode (`+` places, `-` cancels, `*` changes) and the date, then `BW`, `BS`, `BY`, `AO`, `AA`, `AD`, `AB`, `AJ`, `AC` and `BO`. The answer is `16`, `1` or `0`, whether the Item is available, the date, `AA`, and when done `BR` (always `0`), `BS` as it came, `AB` and `AJ` (the title); then `AO` and `AF`.
    - **Placing.** The Item comes by its barcode in `AB`, or in `AJ` when there is no `AB`; the title itself finds nothing (`No such item.`). The hold is always on the title, whatever `BY` says, for pickup at `BS` or at the patron's branch, and goes to the end of the queue. The end date in `BW` is not kept. A hold the rules refuse is answered `0` without a message. A patron who owes above the limit is told `Excessive fees blocking placement of hold.` and gets the hold all the same. An expired or restricted patron gets it too, and the password is not looked at.
    - **Cancelling** only finds a hold on that very Item, or one that already waits with it: a hold on the title is answered `Error with transaction drop_hold: `, so what a terminal placed it cannot cancel before the Item arrives. Done, it says `Hold Cancelled.`, or `Hold Cancellation Requested.` with `HoldCancellationRequestSIP`, which only asks the staff to cancel.
    - **Changing** never finds the hold, and always says `No such outstanding hold.`.
    - A pickup branch that does not exist ends the connection.
33a. **Hold in Elzevir** answers as item 33 says, through the hold rules of the desk ([holds](holds.md)), except where Koha's terminal offers what it does not do ([DEV-0039](../../known-deviations.md)):
    - **Placing** refuses what the desk refuses: a restricted patron, and a title whose Items are all lost, withdrawn or not for loan. The answer is `0` without a message, as for any other rule. Koha's terminal does not ask these rules, which its forms at the desk and in the portal do.
    - **Cancelling** finds the hold on that very Item or waiting with it, and when there is none, the patron's hold on the title. A hold on another Item of the title is not touched. The queue moves up, as at the desk.
    - **Changing** moves the hold, found the same way, to the pickup branch in `BS`, and says `Hold updated.`. It asks what the portal asks (`circulation.holds.patron_changes_pickup`, off at first, as in Koha): the library says in which states patrons change the pickup of their holds. Where it does not let them, for a hold that waits, or for a branch that does not serve, the answer is `The pickup location of this hold cannot be changed.`.
    - **The last day the patron wants it** (`BW`) is kept with the hold ([holds](holds.md), item 9a), and comes back in the answer. One that is not a date is left out.
    - **A pickup branch that does not exist** is refused with `No such pickup location.`, and the connection goes on. `BS` has the name of the branch.
34. **Blocking a card** (`01`), **enabling** (`25`) and **changing an Item** (`19`) change nothing. `01` answers `24` with the four denial flags and `Block feature not implemented`; the next `23` shows the patron as before. `25` answers `26` with the flags blank and `Enable feature not implemented.`, also to a restricted patron; with a wrong password it answers the patron as they are. `19` answers `20`, `1` and the properties that came. An unknown card in `01` and an unknown barcode in `19` end the connection; Elzevir answers that nobody has the card, as in `23`, and `20` with `0`. `98` says in `BX` that `01`, `15`, `25` and `37` are there and `19` is not.

### The terminals (`W4-16`)

35. **The register.** The terminals are data of the library, as the servers records are copied from are ([ADR 0032](../../adr/0032-copying-records-from-other-catalogs.md)): `listen`, `timeout_seconds` and `currency` stay in `elzevir.toml`, because they belong to the installation. A terminal has:
    - a **name** of 1 to 80 characters, unique whatever the case of the letters A to Z;
    - its **account**, a staff account, which gives it its login, its password and its permissions. An account is of one terminal, as in Koha (`sip_accounts.login_id`), so that the log and the History say which one did what. Two machines may still connect with it at the same time;
    - its **branch**, used as both transaction desk and response `AO`. A branch with a terminal is in use and is not deleted;
    - how its responses end (CR LF, or CR alone) and how their text becomes bytes (Latin-1 or UTF-8, item 16a);
    - whether what is paid in excess stays as credit (Koha: `disallow_overpayment`, the other way around), and the way of paying that forgives the debt (item 32; Koha: `payment_type_writeoff`);
    - whether it is **turned on**. One turned off does not sign in and keeps what was said of it. Koha has no such switch: there the account is deleted.
    The library keeps up to 200. There is no password in the register, in the History or in a log: it is the account's.
36. **The file enters once.** The first start after the update brings the terminals of `[[sip2.terminals]]` (`login`, `unit`, the name of the branch, `terminator`, `encoding`, `overpayment` and `writeoff_type`), each with its login as its name, and says how many entered. One whose login or branch does not exist is left out and named, and the server starts. After that the file is not read for terminals, so one the library takes away does not come back, and nothing erases the file.
37. **Who keeps them.** Adding, changing and taking away need the permission `self_check_terminals` ([staff profiles](../operations/staff-profiles.md), item 43p; Koha: the `sip2` module). Each change is in the History of the register and of the terminal's account. A change made over an older version of the terminal is refused.
38. **A change holds at once**, with no restart: a terminal added signs in, and the others go on.
39. **What a connection stands on is looked at again at each message.** The connection is closed, without a response and with nothing done, when since the login the password of the account changed, the account was disabled or lost the permission to operate the desk, or the terminal was changed, turned off or taken away. The terminal signs in again, as after any dropped connection, with what holds now. A permission the account gained or lost otherwise holds from the next message. Koha reads the account once, at the login, and keeps the connection until it drops.

40. **The screen**, "Self-check terminals" under Administration (`/equipe/admin/autoatendimento`), for whoever has `self_check_terminals`. It lists every terminal by name, at most 200 and so on one page, with its account, its branch, whether it is connected and its last message. A terminal is added, changed, turned off and deleted there, and the register's History is one link away. The account is chosen from the enabled staff accounts that are of no other terminal; one that may not operate the desk says so in the list. Every refusal says what was typed or found and what to do, and keeps what was typed. No password is asked or shown.
41. **What the terminals are doing.** For each terminal the screen says how many connections it has open and the last message: what it asked (the kind of the message, never the patron or the Item), what came of it and when. One that tried to sign in and was refused says so, which is how a wrong password in the machine is found, and one that waits after too many of them (item 18a) says what to do and for how long. When something in Elzevir keeps a terminal out (it is turned off, its account is disabled or may not operate the desk), that is said in place of "not connected". This is kept in memory since the server started, because a connection ends with the server; what must last is in the log (item 17). When `[sip2]` is not in `elzevir.toml`, the screen says that no machine can connect, and why.

42. **From Koha's file.** Older versions of Koha keep the terminals only in `SIPconfig.xml` (26.05 has them in `sip_accounts` too), so the screen takes its text, pasted whole or only its `<login>` lines, up to 256 KiB and 200 terminals. It shows what it read before anything is added: the login, Koha's code of the branch (`institution`), and what the line asks for and Elzevir does not have, by name. `terminator`, `encoding`, `disallow_overpayment` and `payment_type_writeoff` come over. Each terminal has its login as its name, and the person chooses its branch; one whose name is the code, or the only branch, comes chosen. One whose login no staff account has, or that is already here, is listed apart with what to do. The password in the text is skipped when it is read: no page, refusal, log or History has it, and the text itself is never shown again. A text that is cut, is not XML or has a document type is refused. Each terminal added is in the History as one added by hand.

43. **A secure connection is a choice of the installation.** With `certificate` and `key` in `[sip2]`, two files in PEM named from the data folder, every connection is TLS 1.2 or 1.3, and a machine that does not speak it is closed without an answer. Without them the connection is in clear, as Koha's, and the screen asks to keep the machines on the library's own network. One without the other, a file that cannot be read, or a key that is not the certificate's, stops the server at the start with the reason, never with a piece of the key. Files that change are read again at the next connection, so a renewed certificate needs no restart; while they are wrong, the one in use stays. A certificate that ended does not stop the server, because it is the machine that decides whether to trust it: the screen says when it ends, warns 14 days before, and warns when it has ended. The log says when a connection did not become secure. Koha's server has no TLS of its own.

### What the library chooses for its terminals (`W4-16`)

These are policy choices of the group "Self-service terminals" ([policy choices](../operations/policy-choices.md), item 97), each one of Koha's preferences, saved by the switch. They hold for every terminal, from the next message on. `tools/koha-parity/sip_choices.pl` recorded what Koha answers under each one, in `crates/elzevir/tests/data/koha-sip2-choices-oracle.tsv` (Koha 26.05.06, 2026-12-25), and `crates/elzevir/tests/sip2_choices` replays it.

44. **An Item held for someone else** (`circulation.terminals.terminal_lends_held_items`; Koha: `AllowItemsOnHoldCheckoutSIP`). The terminal lends none (Koha's default), lends one that answers a hold still in the queue, or lends also one set aside, whether it waits on the shelf or travels to the pickup branch. The other patron's hold stays as it is, in its place. What the desk does with such an Item is another choice, and neither changes the other.
45. **An Item on loan to someone else** (`circulation.terminals.terminal_lends_lent_items`; Koha: `AllowItemsOnLoanCheckoutSIP`, off). Turned on, the loan of the other patron ends first, as at the desk ([desk exceptions](desk-exceptions.md), item 31), with its fine. An Item held as well still follows item 44.
46. **Asking the staff to cancel** (`circulation.terminals.terminal_asks_to_cancel`; Koha: `HoldCancellationRequestSIP`). Three values: `no` (at first), every hold is cancelled at once; `set_aside` (Koha's 1), a hold already set aside waits for the staff and one still in the queue is cancelled at once, since nothing of it is on the shelf; `every`, which Koha lacks, for the library that wants to confirm all of them. A hold that waits for the staff changes nothing else: it keeps its place or its Item, and the screen says `Hold Cancellation Requested.`. The staff find one set aside in the group of the holds to collect ([holds](holds.md), items 26 and 43) and one in the queue in a part of the same page (item 46 there), whatever the rule about the OPAC says. Asking twice answers the same and keeps the first request.
47. **The library's messages** (`circulation.terminals.terminal_tells_messages`; Koha: `SIP2AddOpacMessagesToScreenMessage`, on). `24`, `64` and what `23` answers end the screen message with ` Messages for you: ` and the open messages for the patron ([patron messages](patron-messages.md)), the oldest first, each as `<date>: <text>` on one line and with ` / ` between two. A message for the staff is never sent. Shown on a terminal, a message stays open: the screen does not say who read it.
48. **The location in `AQ`** (`circulation.terminals.terminal_tells_location`; Koha: `UseLocationAsAQInSIP`, off). Turned on, `AQ` in `18` and `10` is the name of the Item's location, the one it goes back to while it only passes through another and the one a [course](course-reserves.md) gives it that day, instead of its home branch. An Item without one has no `AQ` in `18` and an empty one in `10`, where the field is required.

49. **The bin of the sorter** (`CL` in `10`, version 2.00; Koha: `SIP2SortBinMapping`). A return machine with a sorter asks which bin the Item falls in. The library writes ordered rules, at most 500, each with a bin of 1 to 20 characters. The first rule the Item meets gives the bin; without one there is no `CL`. The bin comes whatever became of the return (not on loan, refused as withdrawn, held, of another branch), because the machine has the Item in its hands; an unknown barcode has none. A change holds at the next return.
50. **What a rule asks.** Everything it says must be met, and it says at least one thing: the circulation policy, the collection, the location or the home branch is one, or is any other; the class number is in a range, each end included or not. An Item that does not have what is asked about meets neither "is" nor "is not", as in Koha. A location and a collection belong to a branch and the machine takes back Items of all, so they are compared by name; the location is the one the Item goes back to while it only passes through another. The class number is what the call number starts with, compared as a number with any quantity of decimals. A call number that starts with a letter has none and is in no range, where Koha counts it as zero, among the lowest ([DEV-0047](../../known-deviations.md)).
51. **Whose rules, and where they are written.** A rule is for all terminals of a branch or for one terminal, and a terminal that has rules of its own follows only them (Koha: `sip_account_sort_bin_mappings`). They are written in "Bins of the sorter" (`/equipe/admin/autoatendimento/separacao`), under the terminals, with the same permission: a list in the order followed, a button that moves a rule up, and a form with lists of what the library has, so that a code cannot be mistyped. Each change is in the History of the terminals. What a rule names cannot be deleted while the rule exists; a terminal that is deleted takes its rules with it.
52. **From Koha.** The switch brings each line of `SIP2SortBinMapping`, in order, after the catalog, and running it again repeats nothing. Lines Koha skips (empty, a comment) are skipped. `itype`, `ccode`, `location` and `permanent_location`, `homebranch` with `eq` or `ne`, and `itemcallnumber` with `<`, `<=`, `>` or `>=`, come over; `$holdingbranch` becomes the branch of the terminal, where every Item just returned is. A line that asks twice about one thing, or for another column, and one with a code the library does not have, are counted in the report and left out.
53. **The parts of an Item.** While `circulation.loans.confirm_parts` is on (Koha: `CircConfirmItemParts`; [check-in](check-in.md), item 34), a terminal neither lends nor takes back an Item that comes with parts, for somebody has to look at them. `12` says `Item must be checked out at a circulation desk`, and `10` has `ok` 0, the alert type `99` and `Checkin failed`, with the loan as it was. Off, the terminal says nothing of the parts. Koha has one more switch, in the file of its SIP server and for each account, to lend them at the terminal all the same (`allow_additional_materials_checkout`): it is not here, since a library that trusts the terminal with the parts leaves the choice off.
**Deviations** ([known deviations](../../known-deviations.md)): greeting says `Elzevir`, branches are given by name because the core has no branch codes, payments that would go wrong in item 32a, holds in item 33a, the messages of item 34 that end Koha's connection, no comment on a restriction a rule made (item 21a), a return date that cannot be right in item 27, a call number that starts with a letter in item 50, and offline transactions in item 29.

## 2. Origin in Koha

- Frames and checksum: `C4::SIP::SIPServer::read_request`, `C4::SIP::Sip::write_msg`, `C4::SIP::Sip::Checksum`.
- Messages: `C4::SIP::Sip::MsgType` (`%handlers`, `_initialize`, `handle`, `handle_*`, `send_acs_status`, `patron_status_string`).
- Fields: `C4::SIP::Sip::Constants`. Format: `C4::SIP::Sip::add_field`, `maybe_add`, `timestamp`, `add_count`, `sipbool`, `boolspace`, `denied`.
- Koha tests: `t/SIP/Sip.t` (checksum, date, fields) and `t/db_dependent/SIP/Message.t`.
- Intentional differences: 8 KiB limit per message, fixed `|` delimiter (Koha makes it configurable), no `hide_fields`, `allow_fields`, field templates (`ae_field_template`), or custom fields (`custom_patron_fields`) in this task, and item 13 messages.

## 3. Parity

Required (doc 04, §2). Codec tests use messages from Koha's tests and the standard. Server tests use recorded scenarios from the oracle with SIP enabled, never the network.

## 4. Outside this task

- Koha's telnet transport.
- Blocking a card for real when a terminal asks (item 34): Koha does not, and the staff restrict a patron at the desk.
- Output encodings other than Latin-1 and UTF-8 (Koha `encoding` accepts any Perl encoding). Input is still read as UTF-8 (item 3).
