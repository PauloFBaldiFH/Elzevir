# Known deviations

**Intentional** differences between Elzevir and Koha 26.05.06 in areas requiring parity (dates and calendars, fines, the hold queue, MARC export, SIP2, Z39.50. See [doc 04](architecture/04-decisions.md), §2).

The rule is exact parity by default. A differential scenario may diverge from the Koha oracle only if the deviation is listed here. The scenario runner (task 1.0) reads this file, accepts a listed scenario's difference, and rejects all others. `cargo xtask check-deviations` validates the format in CI.

## Format

Each deviation is a `## DEV-NNNN: título` section with **one** `deviation` block of simple keys, followed by the reason in prose:

````text

## DEV-0001: Vencimento não cai em feriado cadastrado depois do empréstimo

```deviation
id: DEV-0001
area: circulacao
koha: C4::Circulation::CalcDateDue
scenarios: scenarios/circulacao/vencimento-feriado-posterior.yaml
decided_by: Paulo
date: 2026-11-12
```

Por que divergimos, o que o Koha faz, o que o Elzevir faz e como isso aparece para a biblioteca.
````

| Key | Required | Contents |
|---|---|---|
| `id` | yes | `DEV-` + 4 digits, matching the title, in ascending order |
| `area` | yes | `circulacao`, `multas`, `reservas`, `marc`, `sip2`, or `z3950` |
| `koha` | yes | Affected Koha subs, separated by commas |
| `scenarios` | yes | Diverging scenarios, separated by commas |
| `decided_by` | yes | Who approved it |
| `date` | yes | `AAAA-MM-DD` |

## Outside the parity areas

Acquisitions, serials, imports, and the screens of settings are not parity areas: their differences are kept in their own rules, each marked "deviation, on purpose". This is the list of them, so that one page says where Elzevir differs on purpose (audit of rules, item 45).

| What Koha does | What Elzevir does | Rule |
|---|---|---|
| A line already received can be cancelled, and a basket with received lines deleted | Refuses both, with what was received | [orders](specs/acquisitions/orders.md), items 7 and 19 |
| The button pressed twice makes two baskets, lines, adjustments or titles | Makes one | [orders](specs/acquisitions/orders.md), item 29 |
| The reasons to cancel are authorized values that an administrator keeps | The people who cancel keep the list | [orders](specs/acquisitions/orders.md), item 19 |
| Moving the lines of a year twice carries what was left twice | Carries it once and says when | [budgets](specs/acquisitions/budgets.md), item 25 |
| A fund saved from an older page is written over | Whoever saves second is told | [budgets](specs/acquisitions/budgets.md), item 28 |
| Undoing a receipt brings back what had been cancelled | What was cancelled stays cancelled | [receiving](specs/acquisitions/receiving.md), item 20 |
| The warning of a repeated invoice is a preference, and lists numbers that contain the one typed | Always warns, of the same number only | [receiving](specs/acquisitions/receiving.md), item 3 |
| Receiving makes available the suggestion of the same record | Makes available the suggestion linked to the line | [receiving](specs/acquisitions/receiving.md), item 18 |
| The purge of suggestions takes the ones that became an order | Keeps them | [suggestions](specs/acquisitions/suggestions.md), item 28 |
| The position of an issue is counted from the dates, so a skipped issue can be the one after the one marked | Skips the issue the preview marks | [prediction](specs/serials/prediction.md), item 7.1 |
| An issue lost after it arrived is still in what the library has, and a corrected number is added beside the old one | Leaves the list, and the new number takes the place of the old | [receiving of serials](specs/serials/receiving.md), items 9.6 and 9.7 |
| A month of usage that comes again with another number is added beside the first one, and both are summed | The later report takes the place of the earlier one | [electronic resources](specs/acquisitions/electronic-resources.md), items 48 and 68 |
| The ISBN of a whole set joins the second volume to the record of the first | An ISBN said to be of the set is no key while the volume has its own | [record matching](specs/catalog/record-matching.md), item 3a |
| Rules saved from an older page are written over | Only what the person changed is saved, and two changes to one rule are told | [rules](specs/circulation/rules.md), item 12a |
| A choice left as it was installed has no "undo" of the change before it | Undo goes back to what was installed | [policy choices](specs/operations/policy-choices.md), item 20a |
| The OAI-PMH harvest writes to the catalog by itself, over what was edited there, and deletes a record at the word of the other repository | What a harvest brings waits in an import batch, and a deletion at the other side is a line for a person to decide | [oai-harvesting](specs/catalog/oai-harvesting.md), items 5 and 17 |
| The OAI-PMH harvest writes over an authority that changed in the other repository, also when it was edited here, and deletes one at its word | New authorities wait in an import batch; one that changed or was deleted there is a line for a person to decide | [oai-harvesting](specs/catalog/oai-harvesting.md), item 18e |
| The harvest skips a record by its `datestamp` | It leaves out the records whose content is the same as here | [oai-harvesting](specs/catalog/oai-harvesting.md), item 16 |

## Deviations

## DEV-0001: Deleting a weekly or annual closure keeps open exceptions

```deviation
id: DEV-0001
area: circulacao
koha: C4::Calendar::delete_holiday
scenarios: crates/elzevir-store/tests/calendar.rs
decided_by: Paulo
date: 2026-11-19
```

When deleting a weekly closure, Koha marks as closed (`isexception = 0`) the branch's exceptions whose MySQL `WEEKDAY()` equals the stored day. Because `WEEKDAY()` counts from Monday and the stored day from Sunday, the dates affected are those on the following day. When deleting an annual closure, it does the same with exceptions for that day and month. In both cases, dates the library intentionally opened become closed. Elzevir deletes only the closure and keeps the exceptions as they are. Due date and fine calculations for a given calendar match Koha. The difference appears only after this edit ([calendar](specs/circulation/calendar.md), §5).

## DEV-0002: A new closure on an already closed day replaces the title

```deviation
id: DEV-0002
area: circulacao
koha: C4::Calendar::insert_single_holiday, C4::Calendar::insert_week_day_holiday, C4::Calendar::insert_day_month_holiday
scenarios: crates/elzevir-store/tests/calendar.rs
decided_by: Paulo
date: 2026-11-19
```

Koha's `tools/newHolidays.pl` does not save an entry on an existing holiday (`isHoliday`). Elzevir saves it and replaces the title of the entry of the same type. The closed days are the same, and only the displayed name changes ([calendar](specs/circulation/calendar.md), §5).

## DEV-0003: The SIP2 server takes no transactions queued offline

```deviation
id: DEV-0003
area: sip2
koha: C4::SIP::Sip::MsgType::send_acs_status
scenarios: crates/elzevir-sip2/tests/codec.rs, crates/elzevir/tests/sip2_oracle.rs
decided_by: Paulo
date: 2026-11-26
```

Koha accepts transactions a terminal queued offline (`BI`, and `98` with `offline_ok`). Elzevir says `N` in `offline_ok`, and a terminal that follows it does not send them ([SIP2](specs/circulation/sip2.md), item 29). Until `W4-16` this deviation also covered the messages Elzevir answered with `96`: blocking patrons (`01`), holds (`15`), item updates (`19`), enabling patrons (`25`), and payment (`37`). They are answered now.

## DEV-0004: SIP2 uses the Elzevir name in its greeting and branch names for branches

```deviation
id: DEV-0004
area: sip2
koha: C4::SIP::ILS::Patron::new, C4::SIP::ILS::Item::new
scenarios: crates/elzevir/tests/sip2_server.rs, crates/elzevir/tests/sip2_oracle.rs
decided_by: Paulo
date: 2026-11-26
```

Koha starts the patron screen message with `Greetings from Koha. ` and writes branches (`AO`, `AQ`, `AP`, `BG`, `CT`) by `branchcode` and patron category (`PC`) by `categorycode`. Elzevir writes `Greetings from Elzevir. ` and uses names for branches and categories because the core has no branch or category codes ([architectural boundary](../CLAUDE.md)). A terminal configured with a Koha branch code switches to the name registered in Elzevir ([SIP2](specs/circulation/sip2.md), items 16 and 30).

## DEV-0005: SIP2 charges no checkout or renewal fees (closed)

```deviation
id: DEV-0005
area: sip2
koha: C4::SIP::ILS::Transaction::Checkout::do_checkout, C4::SIP::ILS::Transaction::Renew::do_renew
scenarios: crates/elzevir/tests/sip2_server.rs
decided_by: Paulo
date: 2026-11-26
```

**Closed** by item `W2-33`: Elzevir has loan fees now and says them in `12` and `30` as Koha does, with the fields `BV`, `BH` and `BT` ([SIP2](specs/circulation/sip2.md), items 26a and 28a). No difference is accepted under this number any more; the section stays because the numbers are not used again.

## DEV-0006: Deleting an Item in transit is refused

```deviation
id: DEV-0006
area: circulacao
koha: Koha::Item::safe_to_delete, Koha::BackgroundJob::BatchDeleteItem
scenarios: crates/elzevir-store/tests/item_deletion.rs
decided_by: Paulo
date: 2026-12-10
```

Koha's `safe_to_delete` does not look at transfers, so a batch deletes an Item on its way between branches, and its transfer goes with it. The receiving branch then waits for an Item that no longer exists. Elzevir refuses that Item as "in transit", after Koha's own reasons, so an Item that Koha would refuse is refused for Koha's reason ([item batches](specs/catalog/item-batches.md), item 24).

## DEV-0007: The server refuses the Item choice that `opacitemholds` forbids

```deviation
id: DEV-0007
area: reservas
koha: C4::Reserves::CanItemBeReserved, C4::Reserves::CanBookBeReserved, Koha::CirculationRules::get_opacitemholds_policy
scenarios: crates/elzevir-store/tests/hold_rules/opac_item.rs
decided_by: Paulo
date: 2026-12-21
```

Koha applies `opacitemholds` only while building the OPAC hold form (`opac-reserve.pl`, `opac-reserve.tt`): under "N" it offers no Item, and under "F" it leaves out "next available item". When the form is posted, `opac-reserve.pl` checks the request with `CanItemBeReserved` or `CanBookBeReserved`, which do not read `opacitemholds`, so a request made by hand still places an Item hold under "N" or a record hold under "F". Elzevir checks the rule again on the server, at the boundary where the patron's request comes in (the OPAC form and the API), and refuses with `ItemChoiceNotAllowed` or `ItemChoiceRequired`. What the form offers is the same as Koha's in every recorded case (`crates/elzevir-store/tests/data/koha-opac-item-holds-oracle.tsv`); only a request the form does not offer gets a different answer ([holds](specs/circulation/holds.md), item 4.9).

## DEV-0008: An on-site loan is not lengthened by the shorter loan of a much-held record

```deviation
id: DEV-0008
area: circulacao
koha: C4::Circulation::CanBookBeIssued, C4::Circulation::checkHighHolds, C4::Circulation::AddIssue
scenarios: crates/elzevir-store/tests/hold_rules/high_holds.rs
decided_by: Paulo
date: 2026-12-21
```

When many patrons wait for the record, Koha asks to confirm the shorter loan of `decreaseLoanHighHolds` for an on-site checkout too (`checkHighHolds` measures against `CalcDateDue`, which ignores the on-site flag), and the desk form then sends the shorter due date with the checkout (`circulation.tt` sets `duedatespec` to `returndate`), so an on-site loan, due at the end of the day, comes out due days later. Elzevir asks the same confirmation, as recorded (`crates/elzevir-store/tests/hold_rules/koha-high-holds-checkout.tsv`, case "desk on site asks"), but keeps the earlier of the two due dates, so an on-site loan still ends the same day. A shorter loan exists to bring the Item back sooner; lengthening an on-site loan would do the opposite ([high holds](specs/circulation/high-holds.md), item 15).

## DEV-0009: A return date after the check-in or before the loan is refused

```deviation
id: DEV-0009
area: circulacao
koha: C4::Circulation::AddReturn, circ/returns.pl
scenarios: crates/elzevir-store/tests/backdated_returns.rs, crates/elzevir/tests/sip2_server.rs
decided_by: Paulo
date: 2026-12-21
```

Koha takes any return date `AddReturn` is given. Its desk's date picker offers only past dates, but the server does not check: a date in the future charges the fine up to that date (17.00 for a return date 22 days late, recorded on the oracle), and a date before the checkout closes the loan before it began, with no fine. Elzevir refuses both, with nothing written: `ReturnedInFuture` with the date given and `ReturnedBeforeCheckout` with the day of the checkout. Every other recorded case gives Koha's fine, check-in date and suspension (`crates/elzevir-store/tests/data/koha-backdated-returns-oracle.tsv`; [check-in](specs/circulation/check-in.md), item 20). The return box is never refused for a loan newer than its date: Koha closes that loan before it began there too, and Elzevir ends it at the check-in and says so (item 23). A return date from a SIP2 terminal is not refused either (confirmed by Paulo on 2026-12-22), because nobody at a kiosk can correct it: one after the check-in or before the checkout counts as the time of the check-in, where Koha charges up to the future date (17.00 recorded) or closes the loan before it began. Koha's server fails on a return date that is no date, with the Item still on loan; Elzevir checks the Item in at the time of the check-in (`crates/elzevir/tests/data/koha-sip2-return-date-oracle.tsv`; [SIP2](specs/circulation/sip2.md), item 27).

## DEV-0010: One request to cancel a waiting hold, and no fixed reason from SIP2

```deviation
id: DEV-0010
area: reservas
koha: Koha::Hold::add_cancellation_request, circ/returns.pl, C4::SIP::ILS::Transaction::Checkin::do_checkin
scenarios: crates/elzevir-store/tests/hold_rules/cancellation_requests.rs
decided_by: Paulo
date: 2026-12-21
```

Koha stores one row each time a patron asks to cancel a waiting hold, so a request sent twice (a repeated API call) gives the hold two. Its check-in then meets the hold twice, and the second cancellation stops the check-in with an error, as seen on the oracle (`tools/koha-parity/hold_cancellation_requests.pl`; the recording keeps the two rows, case "asked twice"). Elzevir keeps the first request and answers the second one the same way, so the check-in works. The switch from Koha does the same: a hold with repeated requests comes with the first one, and the report counts the others. Koha's SIP2 server also writes the fixed English text "Cancelled by SIP" as the cancellation reason; Elzevir's reasons are the library's own list, and no one chose one here, so the ended hold has none, as when the desk checks the Item in ([holds](specs/circulation/holds.md), items 43 and 44).

## DEV-0011: An exported authority names its links by `$0`, not by Koha's `$9`

```deviation
id: DEV-0011
area: marc
koha: Koha::Exporter::Record::export
scenarios: crates/elzevir-store/tests/authority_export_koha/mod.rs
decided_by: Paulo
date: 2026-12-21
```

Koha exports the stored authority as it is, so a `5XX` linked to another authority keeps `$9` with its `authid`. That number means something only inside the Koha that wrote it, and Koha gives the authorities new numbers when it imports the file. Elzevir writes `$0` with the agency and the number of the record the link leads to, as MARC21 defines it, and drops a `$9` whose number no authority has, keeping its heading as text. Whoever reads the file can follow the links ([exporting authorities](specs/catalog/authority-export.md), item 12).

## DEV-0012: An exported authority always has its agency in `003`

```deviation
id: DEV-0012
area: marc
koha: C4::AuthoritiesMarc::AddAuthority, Koha::Exporter::Record::export
scenarios: crates/elzevir-store/tests/authority_export_koha/mod.rs
decided_by: Paulo
date: 2026-12-21
```

Koha writes `003` from `MARCOrgCode` when it saves an authority, and an empty `003` when that preference is empty. The `$0` of DEV-0011 needs an agency, so Elzevir fills the empty `003` with the agency the record got when it came in ([authority merge](specs/catalog/authority-merge.md), item 37). A `003` that has a value goes out as it is ([exporting authorities](specs/catalog/authority-export.md), items 7 and 11).

## DEV-0013: A link in an exported authority shows the current heading

```deviation
id: DEV-0013
area: marc
koha: C4::AuthoritiesMarc::ModAuthority, C4::AuthoritiesMarc::merge
scenarios: crates/elzevir-store/tests/authority_export_koha/mod.rs
decided_by: Paulo
date: 2026-12-21
```

When an authority is renamed, Koha corrects the bibliographic records linked to it and leaves the old heading in the `5XX` of other authorities, until someone edits each. In Elzevir the link names the authority and not its text, so the exported `5XX` has the heading in use ([exporting authorities](specs/catalog/authority-export.md), item 11). The renamed record itself goes out byte for byte as Koha's, but for the old form it keeps (DEV-0014).

## DEV-0014: A corrected authority heading keeps its old form as a `4XX`

```deviation
id: DEV-0014
area: marc
koha: C4::AuthoritiesMarc::ModAuthority
scenarios: crates/elzevir-store/tests/authority_export_koha/mod.rs
decided_by: Paulo
date: 2026-12-19
```

Koha replaces the heading and loses the old one, unless the cataloger types it as a `4XX`. In Elzevir the old form becomes a variant form unless "Forget the old form" is chosen (the design of `S-BLK-03`, approved with Pass 3 of the v7.5 audit; [authorities](specs/catalog/authorities.md), item 46), so a search for it still finds the records and the exported authority has one `4XX` more. With the old form dropped, the record goes out byte for byte as Koha's.

## DEV-0015: The same Item read twice at the desk counts no in-house use

```deviation
id: DEV-0015
area: circulacao
koha: C4::Circulation::AddReturn
scenarios: crates/elzevir-store/tests/in_library.rs
decided_by: Paulo
date: 2026-12-19
```

With `RecordLocalUseOnReturn` on, Koha counts an in-house use for every reading of an Item that is not on loan, so a book read twice by mistake after its return counts as used in the library. At the staff's desk Elzevir answers that the Item had already been returned and counts nothing when its last loan ended there in the last 5 minutes (item `W2-07` of the evolution roadmap, approved on that date: "a repeated checkout or check-in answers already done"; [operating by code](specs/catalog/barcode-scan.md), item 21). SIP2 terminals keep Koha's count.

## DEV-0016: A chosen due date after the loan period needs a desk exception

```deviation
id: DEV-0016
area: circulacao
koha: circ/circulation.pl, C4::Circulation::CanBookBeIssued, C4::Circulation::AddIssue
scenarios: crates/elzevir-store/tests/checkout_policy_choices/chosen_due.rs
decided_by: Paulo (roadmap card W2-16 and decision S-CIR-01 of Pass 3, document 70, approved on 2026-12-19)
date: 2026-12-22
```

With `SpecifyDueDate` on, any Koha desk account may type any due date, and a date years after the loan period is accepted without a question. Elzevir takes the same date as Koha in every recorded case (`crates/elzevir-store/tests/data/koha-chosen-due-dates-oracle.tsv`), a day before the checkout included, which both ask to confirm, but after the loan period it asks for a desk exception with its reason. Choosing a date is also a permission of its own ([checkout](specs/circulation/checkout.md), items 33 to 37).

## DEV-0017: Merging two records keeps the place of a patron who had a hold on both

```deviation
id: DEV-0017
area: reservas
koha: C4::Reserves::MergeHolds
scenarios: crates/elzevir-store/tests/record_bin/koha-merge-holds.tsv
decided_by: Paulo
date: 2026-12-22
```

Koha orders the queue of the record that stays by the date of placing and remembers one hold for each patron and date. When a patron placed holds on both records on the same day, the second one takes the place of the first in that list: the first patron of the queue goes to the end, and two holds end with the same priority (case "one patron on both, same day" of the recording). Elzevir gives each hold its own place, by the date and then by the order of placing, so nobody loses the turn and no two holds share a priority ([merging records](specs/catalog/record-merge.md), item 6).

## DEV-0018: Merging a record without holds leaves the queue of the other as the staff arranged it

```deviation
id: DEV-0018
area: reservas
koha: C4::Reserves::MergeHolds
scenarios: crates/elzevir-store/tests/record_bin/koha-merge-holds.tsv
decided_by: Paulo
date: 2026-12-22
```

Koha orders the queue of the record that stays again by date even when the absorbed record had no hold, which undoes in silence an order the staff had given to it (case "nothing on the absorbed one" of the recording). In Elzevir a queue that gains no hold does not change ([merging records](specs/catalog/record-merge.md), item 6). When holds do come from the absorbed record, the queue is ordered by date, as in Koha.

## DEV-0019: A failed notice restricts the patron only for the patron's own address

```deviation
id: DEV-0019
area: circulacao
koha: Koha::Notice::Message::restrict_patron_when_notice_fails, C4::Letters::SendQueuedMessages
scenarios: crates/elzevir-store/tests/event_notices/failed.rs
decided_by: Paulo
date: 2026-12-22
```

With `RestrictPatronsWithFailedNotices` on, Koha restricts the patron of every e-mail or SMS that failed, whatever the reason but a repeated message, and its daily job reads the failures of the last seven days again, so a patron freed by the staff is restricted again for the same notice. Elzevir restricts when the notice fails, once, and only when the record has no address, the address cannot be read, or the mail server says that nobody receives there. A wrong server password, a daily limit reached, a sender the server does not take, a missing phone channel, or a refusal by a phone channel restricts nobody, because the fault may be the library's; the first three do not even fail the notice, which waits, while Koha marks it as failed and does not send it again ([notices](specs/circulation/notices.md), items 17b and 17c). A mailbox that refuses for now, as a full one, restricts nobody either: its notice waits and fails only after five days of tries (items 21b and 21c).

## DEV-0020: A checkout made by mistake can be undone

```deviation
id: DEV-0020
area: circulacao
koha: C4::Circulation::AddIssue, C4::Reserves::MoveReserve
scenarios: crates/elzevir-store/tests/checkout_policy_choices/undo.rs
decided_by: Paulo (ADR 0024, accepted on 2026-12-20, option A on both choices)
date: 2026-12-20
```

Koha has no undo; a mistaken checkout is corrected by a check-in, which counts a checkout and a check-in in the statistics, keeps the loan in the reading history, and does not give back the hold the checkout filled. Elzevir undoes a checkout within the same service while nothing else happened to it: the Item, the hold and the statistics are as before, and `audit_log` keeps both operations ([checkout](specs/circulation/checkout.md), items 38 to 43; [ADR 0024](adr/0024-undoing-a-checkout.md)).

## DEV-0021: A discount on a fine still growing does not start a second fine

```deviation
id: DEV-0021
area: multas
koha: Koha::Account::Line::reduce, C4::Overdues::UpdateFine
scenarios: crates/elzevir-store/tests/checkout_reductions/mod.rs
decided_by: Paulo
date: 2026-12-21
```

Koha writes `DISCOUNTED` or `REFUNDED` over the state of the charge. `UpdateFine` looks for the growing fine of a loan by its state `UNRETURNED`, so after a discount it finds none and charges the whole fine again in a new line, as seen on the oracle (`tools/koha-parity/manual_account.pl`: a fine of 2.00, a discount of 1.00 and one more day leave 4.00 owed for a fine of 3.00). Elzevir keeps the state of the charge. The fine goes on growing from its own amount and the discount stays ([account](specs/circulation/account.md), item 49). For a charge that no longer grows, the amounts are the same as Koha's.

## DEV-0022: A refund gives back only what somebody gave, and works on a charge partly paid

```deviation
id: DEV-0022
area: multas
koha: Koha::Account::Line::reduce, Koha::Account::Line::payout, members/boraccount.pl
scenarios: crates/elzevir-store/tests/checkout_reductions/mod.rs
decided_by: Paulo
date: 2026-12-21
```

Koha offers a refund on every charge that owes less than its amount, whatever lowered it, so a charge that was only written off can be paid out in cash to a patron who gave nothing. Elzevir counts what was given for the charge and leaves out write-offs, forgiven amounts, discounts and cancellations. And when a charge partly paid is refunded in cash, Koha puts the refund on what the charge still owes and then stops with an error, because the refund has nothing left to pay out; Elzevir records the refund and the payout, and the charge keeps what it owes. Both were seen on the oracle (`tools/koha-parity/manual_account.pl`). Every other step of the recording leaves the same lines and the same balance as Koha ([account](specs/circulation/account.md), items 46 and 47, edge cases 17 and 18).

## DEV-0023: The terminal says nothing of a restriction a rule made, beyond that the patron is blocked

```deviation
id: DEV-0023
area: sip2
koha: Koha::Patron::Debarments::UpdateBorrowerDebarmentFlags, C4::SIP::ILS::Patron::new
scenarios: crates/elzevir/tests/sip2_renew_all/mod.rs, crates/elzevir/tests/data/koha-sip2-renew-all-oracle.tsv
decided_by: Paulo
date: 2026-12-23
```

Koha joins the comments of all the patron's restrictions and the terminal shows them. The restriction of an overdue notice has the comment `OVERDUES_PROCESS` and a date, and the one of a failed e-mail `Email address invalid`: an internal code and an English sentence, which do not tell the patron what to do. Elzevir shows the text the staff wrote for the patron, as Koha does, and for a restriction a rule made only blocks the patron, with the same flags as Koha ([SIP2](specs/circulation/sip2.md), item 21a).

## DEV-0024: The hold for who suggested a purchase follows the hold rules

```deviation
id: DEV-0024
area: reservas
koha: Koha::Suggestion::place_hold
scenarios: crates/elzevir-store/tests/hold_rules/suggester_hold.rs
decided_by: Paulo
date: 2026-12-21
```

With `PlaceHoldsOnOrdersFromSuggestions`, Koha calls `AddReserve` when a suggestion is ordered: it checks no rule, so a restricted patron gets a hold too, and it never tries again. In Elzevir the same choice places the hold only when the rules of every other hold allow it, on ordering or, when there was no Item to hold yet, on the receipt (card `W3-24` of the evolution roadmap; [purchase suggestions](specs/acquisitions/suggestions.md), item 24a). The library sees fewer holds that nobody could fill, and a reader without the hold still hears that the title arrived.

## DEV-0025: A claim that the Item was already returned stops the suspension too

```deviation
id: DEV-0025
area: circulacao
koha: Koha::Checkout::claim_returned, C4::Circulation::_debar_user_on_return
scenarios: crates/elzevir-store/tests/return_claims.rs
decided_by: Paulo
date: 2026-12-23
```

In Koha, a patron's claim that they already returned an Item stops the fine but not the suspension: a loan due 8 days ago, claimed at 5 and found at 8, is fined for 5 days and suspends the patron for 8, as seen on the oracle (`tools/koha-parity/return_claims.pl`). The days between are the ones the book spent lost inside the library. Elzevir counts the days late up to the claim for both. The suspension still starts on the day of the check-in, and every other step of the recording is the same as Koha's ([return claims](specs/circulation/return-claims.md), item 18).

## DEV-0026: The `T-prefix` filter leaves alone what is not a number

```deviation
id: DEV-0026
area: circulacao
koha: C4::Circulation::barcodedecode
scenarios: crates/elzevir-domain/tests/data/koha-barcode-filter-oracle.tsv
decided_by: Paulo
date: 2026-12-22
```

With `itemBarcodeInputFilter` set to `T-prefix`, Koha turns any text that is not a number into one: `B-77` becomes `T0000000`, and `2600 23 15` becomes `T0002600`, which can be the barcode of another Item. In the cataloguing form the same function runs on saving, so an Item typed as `B-77` is saved as `T0000000`. Elzevir leaves such text as it was typed, so the desk answers "unknown barcode" and the form keeps what the person wrote. The other 151 readings of the recording are the same as Koha's ([checkout](specs/circulation/checkout.md), item 12a).

## DEV-0027: An item type's price of zero is no price

```deviation
id: DEV-0027
area: circulacao
koha: C4::Overdues::CalcFine
scenarios: crates/elzevir-store/tests/data/koha-default-replacement-cost-oracle.tsv
decided_by: Paulo
date: 2026-12-22
```

This is about a fine whose rule stops at the replacement price, with `useDefaultReplacementCost` on. When the item type's price is zero and the Item has none, Koha stops the fine at zero, so nothing is ever owed for that Item. When the Item's price is zero and the item type has none, Koha does the opposite and does not stop the fine at all, though it does with the preference off. In Elzevir a policy either has a price above zero or has none, and without one the Item's own price decides: no price does not stop the fine, and zero stops it at zero. What a loss charges is the same as Koha's in all 36 recorded cases ([lost items](specs/circulation/lost-items.md), item 4a).

## DEV-0028: A default time of zero does not end the hold on the day it is placed

```deviation
id: DEV-0028
area: circulacao
koha: Koha::Hold::_set_default_expirationdate
scenarios: crates/elzevir-domain/tests/data/koha-hold-end-oracle.tsv
decided_by: Paulo
date: 2026-12-22
```

Koha installs `DefaultHoldExpirationdatePeriod` as 0, so a library that only turns `DefaultHoldExpirationdate` on has every new hold cancelled the day after it was placed, unless a day was asked for. An empty period means no end date there. In Elzevir zero is no end date too, and the library writes a time to give one. The other 145 recorded cases are the same as Koha's ([holds](specs/circulation/holds.md), item 9a).

## DEV-0029: An Item set aside before its hold's first day is not lent to someone else

```deviation
id: DEV-0029
area: circulacao
koha: C4::Reserves::_Findgroupreserve
scenarios: crates/elzevir-domain/tests/data/koha-future-holds-oracle.tsv
decided_by: Paulo
date: 2026-12-22
```

With `ConfirmFutureHolds`, Koha sets an Item aside at check-in some days before the first day of a hold. `CheckReserves` at the checkout looks no day ahead, so until that day it does not see the hold though the Item waits on the shelf for its patron, and lends it to anyone with no warning. In Elzevir an Item set aside is its patron's at every desk, whatever the day. This is 14 of the 138 recorded cases; the other 124 are the same as Koha's ([holds](specs/circulation/holds.md), item 3b).

## DEV-0030: Closing a record with a discharge ends the enrolment

```deviation
id: DEV-0030
area: circulacao
koha: Koha::Patron::Discharge::discharge
scenarios: crates/elzevir-domain/tests/data/koha-discharges-oracle.tsv
decided_by: Paulo
date: 2026-12-19
```

Koha's discharge cancels the holds and restricts the patron, and leaves the enrolment with the end it had, sometimes years ahead. In Elzevir the closing also ends the enrolment, on the day of the statement; one that had already ended keeps its day. The time the library keeps the data of a patron who left then counts from the closing. Reversing the closing gives the former end back, unless the enrolment was renewed since. The holds and the restriction are the same as Koha's in the 27 recorded cases ([discharge](specs/circulation/discharge.md), items 13 to 15).

## DEV-0031: The server refuses the pickup branch that the hold form closes

```deviation
id: DEV-0031
area: reservas
koha: opac-reserve.pl
scenarios: crates/elzevir-domain/tests/data/koha-shelf-pickup-oracle.tsv
decided_by: Paulo
date: 2026-12-22
```

With `OPACHoldsIfAvailableAtPickup` off, Koha's OPAC hold form does not let the patron choose a branch that has the title on the shelf. When the form is sent, `opac-reserve.pl` means to check it again, but it adds a set of Items where it meant to add their number, so the check never refuses and a request made by hand is accepted. Elzevir refuses it on the server, in the OPAC and in the API. The branches closed are the same as in Koha's form in all 40 recorded cases ([holds](specs/circulation/holds.md), item 4.10).

## DEV-0032: Other catalogs do not receive what is the staff's in an Item

```deviation
id: DEV-0032
area: z3950
koha: Koha::Z3950Responder::Session::fetch_handler, Koha::Filter::MARC::ViewPolicy::filter
scenarios: crates/elzevir-app/tests/data/koha-public-items-oracle.tsv
decided_by: Paulo
date: 2026-12-25
```

Koha's Z39.50 and SRU servers send the record as it is in the index, with every subfield of the `952`: the note only the staff reads (`$x`), the prices, who sold or gave the Item, its internal numbers and its circulation counts. The same record downloaded from the OPAC goes through `ViewPolicy`, which hides the staff note there. Both were recorded on the oracle (`tools/koha-parity/public_items.pl`). Elzevir sends the same closed list of subfields by every way out ([what the public does not see](specs/catalog/opac-visibility.md), item 11a). The barcode, the branches, the shelving place, the collection, the call number, the statuses and the public note go out as in Koha. The staff's exports keep everything. Paulo chose on 2026-12-25 that the prices and the origin never go to other catalogs, asked about OAI-PMH, and on the same day (14:08 BRT) that the staff note never does, asked about Z39.50 and SRU.

## DEV-0033: A lent Item leaves every location it only passes through

```deviation
id: DEV-0033
area: circulacao
koha: C4::Circulation::AddIssue
scenarios: crates/elzevir-domain/tests/data/koha-shelf-rule-oracle.tsv
decided_by: Paulo
date: 2026-12-22
```

Koha has two locations an Item only passes through, `CART` (the shelving cart) and `PROC` (processing). A loan takes the Item out of the cart, back to its own location, but leaves it in `PROC` until a rule moves it, though the Item is with the patron. In Elzevir the library says which locations are of passage, and a loan takes the Item out of any of them. This is 8 of the 156 recorded cases; the other 148 are the same as Koha's ([Item status](specs/circulation/lost-items.md), item 2b).

## DEV-0034: A hold filled at a terminal stays in the queue until the staff read the Item in

```deviation
id: DEV-0034
area: sip2
koha: C4::Reserves::ModReserveAffect
scenarios: crates/elzevir/tests/data/koha-terminal-hold-oracle.tsv
decided_by: Paulo
date: 2026-12-22
```

With `HoldsNeedProcessingSIP`, Koha ties the hold to the Item returned at the terminal and calls it "in processing" until the staff confirm it. Elzevir leaves the hold in its place in the queue: it is in the list of holds to pull, the Item is lent to nobody else without a warning, and the staff's check-in offers the hold and tells the patron, as in Koha. Two things differ meanwhile: the hold does not say that a copy was found, and the terminal's item information gives the status of an available Item with one hold (`03`) where Koha gives `08`, on the hold shelf. If the Item answers another hold when the staff read it in, that one is offered ([holds](specs/circulation/holds.md), item 14b).

## DEV-0035: The Item of an expired hold is passed on only when the next patron can have it

```deviation
id: DEV-0035
area: reservas
koha: Koha::Hold::cancel, C4::Reserves::CancelExpiredReserves
scenarios: crates/elzevir-store/tests/data/koha-expired-hold-next-oracle.tsv
decided_by: Paulo
date: 2026-12-22
```

With `ExpireReservesAutoFill`, Koha gives the Item of an expired hold to the next hold in the queue even when the Item is marked lost or withdrawn, and tells the patron it is ready. It also cancels the holds one by one, so an Item can go to a hold that is past its own day too: its patron is told to come, and the same run cancels the hold a moment later. In Elzevir a lost or withdrawn Item stays as it is, and the run ends every hold past its day before passing any Item on. These are 3 of the 26 recorded cases; the other 23 are the same as Koha's ([holds](specs/circulation/holds.md), item 18b).

## DEV-0036: What an offline desk did waits for a person when it contradicts the library

```deviation
id: DEV-0036
area: circulacao
koha: C4::Circulation::ProcessOfflineOperation
scenarios: crates/elzevir-store/tests/data/koha-offline-oracle.tsv
decided_by: Paulo
date: 2026-12-24
```

Koha applies every line of an offline desk over what it finds: it lends an Item that was lent to somebody else since, ending the newer loan before it began; it takes away what was set aside for another patron; it renews when the patron already has the Item; and the same line sent twice renews or pays twice. In Elzevir each of these waits in a list for a person, and a line sent again does nothing. These are 5 of the 14 recorded cases; the due dates, the loan of somebody else ended at the line's moment, and the return are the same as Koha's ([offline circulation](specs/circulation/offline.md), item 21).

## DEV-0037: The fee of a hold on a title is always the one the patron was told

```deviation
id: DEV-0037
area: reservas
koha: Koha::Hold::calculate_hold_fee, C4::Reserves::AddReserve
scenarios: crates/elzevir-store/tests/data/koha-hold-fees-oracle.tsv
decided_by: Paulo
date: 2026-12-22
```

Koha works out the fee of a hold on a title after placing it, from the Items the patron could still hold. The hold just placed counts against the patron's own limits, so with one hold allowed per record, Koha's default, or at the last hold the category allows, no Item is left and nothing is charged, though the portal had announced the fee. Koha also counts the Items that are lost. Elzevir works the fee out before placing the hold, from the Items that may answer it, and charges what it told the patron. These are 6 of the 120 recorded cases; the others are the same as Koha's ([hold fees](specs/circulation/hold-fees.md), item 7).

## DEV-0038: A payment at a terminal goes where the patron meant, and only once

```deviation
id: DEV-0038
area: sip2
koha: C4::SIP::Sip::MsgType::handle_fee_paid, C4::SIP::ILS::Transaction::FeePayment::pay
scenarios: crates/elzevir/tests/sip2_server.rs, crates/elzevir/tests/data/koha-sip2-money-and-holds-oracle.tsv
decided_by: Paulo
date: 2026-12-25
```

In three cases Koha answers that a payment was taken and records something else. A payment sent again after a dropped connection is recorded twice, although the terminal numbers it (`BK`). An amount with a comma, `1,50`, is recorded as 1.00. And with the number of a charge of someone else (`CG`), the patron's money pays that charge. Elzevir records a numbered payment once and answers `Y` to the repetition, reads the comma as a point, and refuses the charge of another patron. These are 3 of the 55 recorded messages about money; the others are the same as Koha's ([SIP2](specs/circulation/sip2.md), item 32a).

## DEV-0039: A hold at a terminal follows the rules of the desk, and can be cancelled and changed there

```deviation
id: DEV-0039
area: sip2
koha: C4::SIP::ILS::cancel_hold, C4::SIP::ILS::alter_hold, C4::SIP::ILS::Transaction::Hold::do_hold
scenarios: crates/elzevir/tests/sip2_server.rs, crates/elzevir/tests/data/koha-sip2-money-and-holds-oracle.tsv
decided_by: Paulo
date: 2026-12-25
```

A terminal always places a hold on the title, but Koha looks for the one to cancel only among those tied to the Item, so the patron gets an error until the Item arrives. Changing the pickup branch never finds the hold, and the last day the patron wants the title is dropped. Elzevir cancels the hold on the title, changes its pickup branch where the library lets patrons do it, and keeps the last day. Koha also places the hold as the staff would, whatever the library decided for the patrons' own holds; in Elzevir a card out of date, a pickup branch the library chooses and a branch that has the title on the shelf count at the terminal as on the OPAC (Paulo, 2026-12-28; item 33b). Koha's terminal also places the hold of a restricted patron, and one on a title whose Items are all lost, withdrawn or not for loan, which its own forms refuse; Elzevir refuses them everywhere. A pickup branch that does not exist, an unknown card in `01` and an unknown barcode in `19` make Koha end the connection; Elzevir answers them. Where the staff confirm a cancellation, as Koha's preference asks, only a hold already set aside waits for them; one still in the queue is cancelled at once, since there is no Item on the shelf to put away, unless the library chooses that the staff confirm these too (Paulo, 2026-12-26). These are 13 of the 48 recorded messages compared; the others are the same as Koha's ([SIP2](specs/circulation/sip2.md), items 33a, 34 and 46).

## DEV-0040: A payment at the second of the closing always belongs to one session

```deviation
id: DEV-0040
area: multas
koha: Koha::Cash::Register::outstanding_accountlines, Koha::Cash::Register::Cashup::summary
scenarios: crates/elzevir-store/tests/data/koha-cash-register-oracle.tsv
decided_by: Paulo
date: 2026-12-25
```

Koha separates its cash-ups by the clock, with "later than". A payment made after the cash-up and in the same second enters neither the total of that cash-up nor the next one, though the summary read back later shows it. In Elzevir an account line keeps the number of the session that was open when it was written, so it is in one session and only in one ([cash register](specs/circulation/cash-register.md), items 14 and 21).

## DEV-0041: A payment that was voided leaves the count of the cash register

```deviation
id: DEV-0041
area: multas
koha: Koha::Account::Line::void, Koha::Cash::Register::add_cashup
scenarios: crates/elzevir-store/tests/data/koha-cash-register-oracle.tsv
decided_by: Paulo
date: 2026-12-25
```

In Koha the void of a payment belongs to no register, so the cash-up still adds up a payment that was voided five minutes after it was made, and the drawer is short by it with nobody at fault. In Elzevir the void belongs to the session of the payment while that one takes money, or else to the session open now at the desk, and takes the amount out of what is expected ([cash register](specs/circulation/cash-register.md), item 18).

## DEV-0042: A receipt number is never given twice

```deviation
id: DEV-0042
area: multas
koha: Koha::Account::Line::store
scenarios: crates/elzevir-store/tests/data/koha-receipt-number-oracle.tsv
decided_by: Paulo
date: 2026-12-25
```

With `AutoCreditNumber` by year or by branch, Koha finds the greatest number by comparing text, so after `9999` it gives `10000` to every credit until the year or the month ends. Its continuous count also starts at 1 although the receipts printed until then showed the numbers of their lines. In Elzevir each series keeps how far it went: after `10000` comes `10001`, and the continuous one starts after the numbers already shown ([receipts](specs/circulation/receipts.md), item 9).

## DEV-0043: An edit to an Item during a course is kept

```deviation
id: DEV-0043
area: circulacao
koha: C4::CourseReserves::_RevertFields
scenarios: crates/elzevir-domain/tests/data/koha-course-reserves-oracle.tsv
decided_by: Paulo
date: 2026-12-24
```

Koha writes the values of the course in the Item and keeps the ones it had beside it. When the course is switched off it writes those back, so an edit made meanwhile in one of these fields is lost. In Elzevir the Item is never rewritten: the edit is its own value at once, and shows when the course no longer says otherwise ([course reserves](specs/circulation/course-reserves.md), item 3).

## DEV-0044: Two courses that disagree about an Item are refused

```deviation
id: DEV-0044
area: circulacao
koha: C4::CourseReserves::ModCourseItem
scenarios: crates/elzevir-domain/tests/data/koha-course-reserves-oracle.tsv
decided_by: Paulo
date: 2026-12-24
```

In Koha an Item in two courses has one rule, and the last course to be saved changes it for the other one too, without a word. In Elzevir each course keeps what it says, and one that would say something else about the same value on the same day is refused, with the other course, its days and the value ([course reserves](specs/circulation/course-reserves.md), item 8).

## DEV-0045: A course does not change the branch of an Item

```deviation
id: DEV-0045
area: circulacao
koha: C4::CourseReserves::_SwapAllFields
scenarios: crates/elzevir-domain/tests/data/koha-course-reserves-oracle.tsv
decided_by: Paulo
date: 2026-12-24
```

In Koha a course may give the Item another home and holding branch while it lasts, which moves its ownership in every count and leaves it out of place when the course ends. In Elzevir a course changes the circulation policy, the location and the collection, and a book goes to another branch by a transfer ([course reserves](specs/circulation/course-reserves.md), item 9).

## DEV-0046: A request for any edition ends whole, follows its Work and has one fee

```deviation
id: DEV-0046
area: reservas
koha: Koha::HoldGroup, Koha::Hold::cleanup_hold_group
scenarios: crates/elzevir-domain/tests/hold_groups.rs, crates/elzevir-store/tests/hold_rules/any_edition.rs
decided_by: Paulo
date: 2026-12-23
```

Koha has hold groups, which the staff make by hand from any titles. When one hold of a group is cancelled, or not picked up, the others go on, and nothing enters the group by itself. In Elzevir the request is for any edition of a Work ([ADR 0034](adr/0034-holding-any-edition-of-a-work.md)): cancelling it, or not coming for the edition set aside, ends the whole request, because bringing the next edition to somebody who did not come would occupy a second copy; the patron may take one edition out instead. An edition cataloged later joins it, and one moved to another Work leaves it. Where the library charges for holds, Koha charges each hold of a group and Elzevir charges the request once, by its editions as if they were one title, unless the library chooses to charge each edition (Paulo, 2026-12-25). What the two share, how it counts in the limits, passing over the others while one is set aside and ending them when it is met, is the same, as recorded on the oracle (`tools/koha-parity/hold_groups.pl`; [any edition](specs/circulation/any-edition.md), sections 3 and 8).

## DEV-0047: A call number that starts with a letter is in no range of class numbers of a sorter

```deviation
id: DEV-0047
area: sip2
koha: C4::SIP::ILS::Transaction::Checkin::_get_sort_bin
scenarios: crates/elzevir/tests/sip2_server.rs, crates/elzevir/tests/data/koha-sip2-choices-oracle.tsv
decided_by: Paulo
date: 2026-12-26
```

Koha compares the call number as a Perl number, and one that starts with a letter counts as zero, so a novel labelled by its author falls in the bin of the lowest class numbers. In Elzevir it has no class number and meets no rule that asks for a range; it falls in the bin of another rule or in none, and then the machine is told no bin. This is 1 of the 20 recorded returns; the others fall in the same bin as in Koha ([SIP2](specs/circulation/sip2.md), items 50 and 51).

## DEV-0048: Where one branch pulls for a hold, a copy already at the pickup branch comes first

```deviation
id: DEV-0048
area: reservas
koha: C4::HoldsQueue::MapItemsToHoldRequests, C4::Reserves::_Findgroupreserve
scenarios: crates/elzevir-domain/tests/data/koha-holds-queue-branches-oracle.tsv
decided_by: Paulo
date: 2026-12-23
```

[ADR 0033](adr/0033-which-branch-pulls-a-hold.md) replaces Koha's computed queue, which names one Item for each hold, by one branch for each hold, for a network that chooses so. Three things differ from Koha. First, a copy already at the pickup branch is pulled before one that belongs to that branch and stands elsewhere, so the patron waits for no transport; in 66 of the 600 recorded titles this changes the answer, and the other 534 are the same. Second, reading an Item fills the first hold of the queue it can: in Koha a hold that the computed queue names passes ahead of an earlier one. Third, a branch outside the order of the network is asked last, where Koha never asks a branch missing from `StaticHoldsQueueWeight`. Where every branch pulls, which is the starting value, the list is Koha's ([holds to pull](specs/circulation/holds-to-pull.md), items 11 to 20).

## DEV-0049: The loan of a partner's book is never renewed past the day the partner wants it back

```deviation
id: DEV-0049
area: circulacao
koha: C4::Circulation::AddIssue, C4::Circulation::AddRenewal
scenarios: crates/elzevir-domain/tests/data/koha-interlibrary-loan-oracle.tsv, crates/elzevir-store/tests/interlibrary_requests.rs
decided_by: Paulo
date: 2026-12-24
```

In both, the loan of a book from another library is due on the day that library wants it back, whatever the rules say and whatever day the desk chose. In Koha a renewal forgets that day: a loan due in 5 days and renewed for 7 is due in 12, and the book is late at the partner with nobody told. In Elzevir a renewal stops at that day and is refused, with the day, when it would gain nothing, at the desk, in the portal, by SIP2 and in the automatic renewal; when the partner gives more time, the staff change the day on the request and the loan can be renewed ([ADR 0040](adr/0040-interlibrary-loan.md), item 4; [interlibrary loan](specs/circulation/interlibrary-loan.md), items 35 to 37).

## DEV-0050: A return changes the interlibrary request of the Item returned, and only that one

```deviation
id: DEV-0050
area: circulacao
koha: C4::Circulation::AddReturn, C4::Circulation::MarkIssueReturned
scenarios: crates/elzevir-domain/tests/data/koha-interlibrary-loan-oracle.tsv, crates/elzevir-store/tests/interlibrary_requests.rs
decided_by: Paulo
date: 2026-12-24
```

Koha looks for the request by the record and the patron and marks the first one it finds as returned: with two requests of one title, returning the book of the second marks the first, and returning another Item of the record marks a request whose book is still out. In Elzevir each book belongs to its request, and where it is follows from its own loans, so a return cannot touch another request ([interlibrary loan](specs/circulation/interlibrary-loan.md), item 34).

## DEV-0051: An exception at a renewal passes only what the library opened, and tells the rest

```deviation
id: DEV-0051
area: circulacao
koha: C4::Circulation::CanBookBeRenewed
scenarios: crates/elzevir-domain/tests/data/koha-renewal-overrides-oracle.tsv
decided_by: Paulo
date: 2026-12-27
```

Koha answers a renewal with the first reason against it, and its pages renew once that reason is overridden. A loan of a patron who owes over the limit, on an Item another patron waits for, is refused for the debt; with the override of the debt it is renewed, and nobody at the desk hears of the hold. The same happens to a renewal asked too early. In Elzevir an exception goes past every row the library opened, and the first reason that no open row covers still refuses: the desk is told of the hold, and renews past it only where the library lets an exception do so. The patron in the queue is not made to wait longer by an oversight, and a library that wants Koha's result turns it on with the choice `circulation.desk_blocks.renewal_exception_passes_rest` (Paulo, 2026-12-27; [desk exceptions](specs/circulation/desk-exceptions.md), items 44 to 47).

## DEV-0052: The book of a partner library serves only the patron it came for

```deviation
id: DEV-0052
area: reservas
koha: C4::Circulation::CanBookBeIssued, C4::Circulation::AddReturn, C4::Reserves::CanItemBeReserved
scenarios: crates/elzevir-domain/tests/data/koha-interlibrary-item-oracle.tsv, crates/elzevir-store/tests/interlibrary_requests.rs
decided_by: Paulo
date: 2026-12-28
```

Koha lends the book of another library to any patron, takes holds on it, and keeps it for the next hold when it is returned, so it stays past what was agreed and the partner is not told. In Elzevir the desk lends it only to who asked and takes no hold on it, each time with the reason, and the return says to send it back. It is no choice of the library, for the book is not its own ([interlibrary loan](specs/circulation/interlibrary-loan.md), items 35, 38 and 113).

## DEV-0053: One closed list of fields for every public copy of a record

```deviation
id: DEV-0053
area: z3950
koha: Koha::Filter::MARC::ViewPolicy::filter, Koha::Z3950Responder::Session::fetch_handler, Koha::OAI::Server::Repository::get_biblio_marcxml
scenarios: crates/elzevir-app/src/export/public_fields.rs, crates/elzevir/tests/public_copy/mod.rs
decided_by: Paulo
date: 2026-12-28
```

In Koha what a copy of a record has depends on the way it goes out. What the OPAC downloads goes through `ViewPolicy`, which takes out what the framework marks as hidden there; OAI-PMH, Z39.50 and SRU do not call it. In Elzevir every public copy has the same closed list of fields, by whatever way it goes ([what the public does not see](specs/catalog/opac-visibility.md), item 11b). Beside what Koha's OPAC sends with its standard framework, Elzevir also keeps in: the local notes that the record does not say the public reads (`590`; Koha shows them), the source of acquisition and the prices (`037`, `020 $c`, `024 $c`, `350`, `365`, `366`), the action and the copyright notes that do not say they are not private (`583`, `542`), what signs in at an address (`856 $k $l`), the local added entries (`79X`, `89X`), and the fields of other systems (`9XX` but `942`, `952` and `999`; `886`, `887`). What Koha's framework hides in the OPAC stays in here too, and a test compares the two field by field. A Koha library can change its framework; here the list is the program's. The staff's exports and the backup keep everything. Paulo approved it on 2026-12-28, with the audit's plan of corrections, and that what Koha leaves out of its own filter is corrected here and recorded as a deviation. DEV-0032 is the same choice for the subfields of an Item.

## DEV-0054: A self-check terminal waits after wrong passwords in a row

```deviation
id: DEV-0054
area: sip2
koha: C4::SIP::Sip::MsgType::login_core, C4::Auth::checkpw, Koha::Patron::account_locked
scenarios: crates/elzevir/tests/sip2_server.rs
decided_by: Paulo
date: 2026-12-28
```

Koha counts the wrong passwords of a terminal's login only when the library sets `FailedLoginAttempts`, which comes empty, and then locks the account until the staff unlock it, wherever the wrong passwords came from. In Elzevir they always count, together with those of the staff interface: the answer is the same `940`, after a wait that grows up to 15 minutes and ends by itself, counted by login and address, so that a machine of the library that is already working is not kept out by what comes from another address ([SIP2](specs/circulation/sip2.md), item 18a). A machine that had the right password from the start notices nothing; one whose password was just corrected, in the machine or in Elzevir, may wait up to 15 minutes to sign in, and the screen of the terminals says so. Paulo approved it on 2026-12-28, with the audit's plan of corrections.

## DEV-0055: Staff entries must work as entered and blank loan units mean days

```deviation
id: DEV-0055
area: circulacao
koha: Koha::CirculationRules::set_rule, Koha::Charges::Fees::accumulate_rentalcharge
scenarios: crates/elzevir/tests/circulation_rules.rs, crates/elzevir-domain/src/rental_fee.rs, crates/elzevir/tests/koha_switch_page.rs
decided_by: Paulo
date: 2026-12-28
```

Koha's rule writer checks the scope, blank handling and decimal syntax of marked amounts. Elzevir also checks the format of each new staff entry and accepts a comma for money, storing a dot. This keeps a typo from changing a loan or charge silently. The switch preserves legacy text and reports amounts that cannot fit in cents. In the pinned Koha source the rental calculation returns zero without a unit rule and selects the daily rate only for an explicit `days`. Elzevir uses days for a missing or deliberately blank effective unit, including on imported rules, so the fee follows the loan period. Only future checkouts and renewals use this default. See [circulation rules](specs/circulation/rules.md) and [fees of loans](specs/circulation/rental-fees.md).

Elzevir limits new loan, renewal and pickup periods entered by staff to 0 through 3,650 in the rule's own unit ([circulation rules](specs/circulation/rules.md), item 5). The pinned Koha rule writer has no such limit. Existing and imported periods keep their values. When a period cannot fit the calendar, the checkout or renewal cannot calculate a due date. Pickup keeps its existing fallback to the last supported date. No live comparison of these extreme dates was available.

## DEV-0056: A fine that goes down twice gives back all that was paid over it

```deviation
id: DEV-0056
area: multas
koha: Koha::Account::Line::adjust
scenarios: crates/elzevir-store/tests/data/koha-overpaid-fines-oracle.tsv, crates/elzevir-store/tests/checkout_reductions/overpaid.rs
decided_by: Paulo
date: 2026-12-28
```

When a fine that was paid goes down below what was paid of it, Koha gives the difference back as an `OVERPAYMENT` credit, less what was written off, and Elzevir does the same. Koha works the difference out from what the fine owed just before and takes the write-offs off it each time, so a fine that goes down twice gives back too little: 8.00 with 2.00 written off and 6.00 paid that becomes 5.00 and then 3.00 gives back 1.00 and then nothing, and the library keeps 5.00 for a fine of 3.00; the oracle did the same with 6.00, 3.00 and 2.00 (`tools/koha-parity/overpaid_fines.pl`). Elzevir counts what was given for the fine, less what came back already, so it gives back 1.00 and then 2.00, and it does not give back again what the desk had refunded ([account](specs/circulation/account.md), item 5a, edge cases 21 and 22). Paulo decided on 2026-12-28 that a mistake of Koha against the patron or the till is corrected here and recorded.

## DEV-0057: A late loan's fine worth nothing goes to zero at the renewal too

```deviation
id: DEV-0057
area: multas
koha: C4::Circulation::_CalculateAndUpdateFine
scenarios: crates/elzevir-store/tests/data/koha-fines-worth-nothing-oracle.tsv, crates/elzevir-store/tests/checkout_reductions/worth_nothing.rs
decided_by: Paulo
date: 2026-12-28
```

A fine that had grown may be worth less later on: closed days recorded after the fact, a longer grace period, or a rule with no fine. Koha lowers it at the return and at the renewal, but when nothing is left of it only the return does so. The renewal leaves the old fine and closes it as `RENEWED`, so nothing lowers it afterwards: with four days late, one day of grace and a fine of 4.00, two days recorded as closed leave 2.00, and three days leave the 4.00. Elzevir brings the fine of a late loan to zero at the renewal as at the return, and what had been paid of it becomes a credit ([account](specs/circulation/account.md), items 5a and 5b). A loan renewed before it is late keeps its fine, as in Koha. Paulo decided on 2026-12-28 that a mistake of Koha against the patron or the till is corrected here and recorded.

## DEV-0058: A loan by the hour never suspends

```deviation
id: DEV-0058
area: circulacao
koha: C4::Circulation::_debar_user_on_return, C4::Circulation::_calculate_new_debar_dt
scenarios: crates/elzevir-domain/src/suspension.rs, crates/elzevir-app/src/koha_switch_report/tests.rs, crates/elzevir/tests/circulation_rules.rs
decided_by: Paulo
date: 2026-12-28
```

In Koha the suspension in days also holds for a loan by the hour, and there each hour late counts as a day late and the days of the rule are multiplied by 24: with one day of suspension, an Item lent by the hour and returned two hours late suspends the patron for 48 days. The comment beside the calculation expects one day for each hour. This was read in Koha's source and not recorded on the oracle. In Elzevir a loan by the hour never suspends; its late return is fined as usual ([suspension](specs/circulation/suspension.md), item 2a). So that no library counts on a rule that does nothing, the rules screen and the loan simulator say it beside the suspension, and the report of the switch from Koha says it of each suspension rule it brings that covers loans by the hour. Paulo decided on 2026-12-28 to keep this and to say it.

## DEV-0059: A lost Item found gives back only money that was given and did not come back

```deviation
id: DEV-0059
area: circulacao
koha: Koha::Item::_set_found_trigger
scenarios: crates/elzevir-store/tests/data/koha-loss-money-oracle.tsv, crates/elzevir-store/tests/checkout_reductions/loss_money.rs
decided_by: Paulo
date: 2026-12-28
```

When a lost Item is found, Koha gives back what is owed of its charge plus every credit applied to it but write-offs. A discount counts as money given, and a refund the desk had made is not taken off: 45.00 discounted whole gives the patron a credit of 45.00 they never paid, and 45.00 paid and refunded gives it a second time (`tools/koha-parity/money_of_a_loss.pl`). Elzevir gives back what is owed and the money that was given and did not come back ([lost items](specs/circulation/lost-items.md), item 11). A charge settled without money, by a copy the patron brought or by work done, gives back no money by itself: the desk is told how much was settled that way, and decides whether to refund it. Paulo decided on 2026-12-28 that a mistake of Koha against the patron or the till is corrected here and recorded.

## DEV-0060: The cap on fines never holds a fine that goes down

```deviation
id: DEV-0060
area: multas
koha: C4::Overdues::UpdateFine
scenarios: crates/elzevir-store/tests/data/koha-loss-money-oracle.tsv, crates/elzevir-store/tests/checkout_reductions/loss_money.rs
decided_by: Paulo
date: 2026-12-28
```

`MaxFine` limits what a patron may owe in fines. Once they owe the cap, Koha leaves every fine as it is, so a return dated earlier, which makes the fine smaller or none, changes nothing: with a cap of 5.00 and a fine of 5.00, an Item returned in time through the book drop keeps the 5.00. In Elzevir the cap stops a fine from growing and never from going down ([account](specs/circulation/account.md), item 6). Paulo decided on 2026-12-28 that a mistake of Koha against the patron or the till is corrected here and recorded.

## DEV-0061: The processing fee of a lost Item is charged once for each loan

```deviation
id: DEV-0061
area: circulacao
koha: C4::Accounts::chargelostitem
scenarios: crates/elzevir-store/tests/data/koha-loss-money-oracle.tsv, crates/elzevir-store/tests/checkout_reductions/loss_money.rs
decided_by: Paulo
date: 2026-12-28
```

Before it charges a loss, Koha looks for the price it may have charged already, and not for the processing fee. An Item with no price that is claimed as returned and then given up as lost pays the fee twice: 3.00 and 3.00. In Elzevir each of the two is charged once for the loan ([lost items](specs/circulation/lost-items.md), item 4). Paulo decided on 2026-12-28 that a mistake of Koha against the patron or the till is corrected here and recorded.

## DEV-0062: A lost Item found under the rule that charges the fine keeps one fine

```deviation
id: DEV-0062
area: multas
koha: C4::Circulation::AddReturn, C4::Circulation::_FixOverduesOnReturn
scenarios: crates/elzevir-store/tests/data/koha-loss-money-oracle.tsv, crates/elzevir-store/tests/checkout_reductions/loss_money.rs, crates/elzevir-store/tests/return_claims.rs, crates/elzevir-store/tests/checkout.rs
decided_by: Paulo
date: 2026-12-28
```

With the rule that charges the fine of a lost Item when it is found, Koha opens a new fine for the whole delay and leaves the one that the loss had stopped: ten days late at 1.00, with 8.00 when the Item was lost, leave 18.00 in fines. In Elzevir the fine that the loss stopped goes on to 10.00, with what was paid of it, and one that the loss forgave is owed again, as that rule means ([lost items](specs/circulation/lost-items.md), item 13). Paulo decided on 2026-12-28 that a mistake of Koha against the patron or the till is corrected here and recorded.

## DEV-0063: A finding settles the charge of the loss also when nothing is given back

```deviation
id: DEV-0063
area: circulacao
koha: Koha::Item::_set_found_trigger
scenarios: crates/elzevir-store/tests/data/koha-loss-money-oracle.tsv, crates/elzevir-store/tests/checkout_reductions/loss_money.rs, crates/elzevir-store/tests/checkout_policy_choices/lost_items.rs, crates/elzevir-store/tests/return_claims.rs
decided_by: Paulo
date: 2026-12-28
```

An Item found after the term for a refund, or under a rule of no refund, gives nothing back in Koha and in Elzevir. Koha leaves its charge open to a refund, so when the same Item is lost on the shelf months later and found within the term, the patron of the old loss gets the money back. In Elzevir the charge becomes `FOUND` at the first finding: what is owed stays owed, and a later finding does not touch it ([lost items](specs/circulation/lost-items.md), item 16). The staff can still refund it on the account. Paulo decided on 2026-12-28 that a mistake of Koha against the patron or the till is corrected here and recorded.

## DEV-0064: Voiding a refund asks whether the money left

```deviation
id: DEV-0064
area: circulacao
koha: Koha::Account::Line::void
scenarios: crates/elzevir-store/tests/cash_register.rs, crates/elzevir-store/tests/checkout_payments_report/mod.rs
decided_by: Paulo
date: 2026-12-28
```

Koha voids a refund handed in cash by making its payout owe again, which is right when the patron took the money. When the refund was only typed by mistake, the patron is left owing money they never got. Elzevir asks the desk whether the patron got the money: "Yes" does what Koha does, and "No" voids the refund and its payout together, so the patron owes what they owed before ([account](specs/circulation/account.md), item 48a). Paulo decided on 2026-12-28 that a mistake of Koha against the patron or the till is corrected here and recorded.

## DEV-0065: An Item type is never "not for loan": each Item is

```deviation
id: DEV-0065
area: circulacao
koha: C4::Circulation::CanBookBeIssued
scenarios: crates/elzevir/tests/koha_switch_notices.rs
decided_by: Paulo
date: 2026-12-28
```

Koha can mark a whole item type as not for loan, and then no Item of it leaves, whatever its own status. In Elzevir only the status of the Item says so. The switch gives the status to each Item of such a type that had none, and whoever catalogs a new Item of the type is told to do the same ([cutover](specs/migration/koha-cutover.md), item 8c; [Item grid](specs/catalog/items.md), item 48). The library sees it when a new reference book, for instance, could leave until its status is chosen. Paulo approved on 2026-12-28 the plan of the audit of rules, which has every difference said to the library before it accepts the switch.

## DEV-0066: A limit counts the Items of its own type, never those of a parent type

```deviation
id: DEV-0066
area: circulacao
koha: C4::Circulation::TooMany
scenarios: crates/elzevir/tests/koha_switch_notices.rs
decided_by: Paulo
date: 2026-12-28
```

In Koha a limit on an item type that has children counts the loans of all of them together, such as one medium at a time, DVD or CD. Elzevir has no parent types, so each type has its own limit. The report before the switch and the one after it name each parent type with a limit and the types it counted ([cutover](specs/migration/koha-cutover.md), item 7g), and the library writes a limit for each of them. Paulo approved on 2026-12-28 the plan of the audit of rules, which has every difference said to the library before it accepts the switch.

## DEV-0067: A debt that does not count to the limit gives no warning at the loan

```deviation
id: DEV-0067
area: circulacao
koha: C4::Circulation::CanBookBeIssued
scenarios: crates/elzevir-store/tests/checkout_policy_choices/debts_not_counted.rs
decided_by: Paulo
date: 2026-12-28
```

Koha lets the library say, for each type of charge, whether it counts against new loans (`restricts_checkouts`), and Elzevir does the same, with the marks brought by the switch ([account](specs/circulation/account.md), item 8a). Koha then warns at every loan that the patron has other charges (`OTHER_CHARGES`), which stops nothing. In Elzevir the loan goes through without it, because the record where the loan is made already shows what the patron owes. Until 2026-12-31 this entry said that every debt counted against a new loan.

## DEV-0068: Ended: every branch was offered for pickup

```deviation
id: DEV-0068
area: reservas
koha: Koha::Item::pickup_locations
scenarios: crates/elzevir-store/tests/hold_rules/no_pickup.rs
decided_by: Paulo
date: 2026-12-28
```

There is no difference any more; the entry stays so that the others keep their numbers. Koha can leave a branch out of the pickup branches of a hold (`pickup_location`), and until 2026-12-31 Elzevir offered every branch. It now has the same mark, brought by the switch ([holds](specs/circulation/holds.md), item 5b).

## DEV-0069: A lost card, a wrong address or a card that only counts use is a restriction

```deviation
id: DEV-0069
area: circulacao
koha: C4::Circulation::CanBookBeIssued
scenarios: crates/elzevir/tests/koha_switch_notices.rs
decided_by: Paulo
date: 2026-12-28
```

Koha refuses loans by two marks of the patron's record and by a type of category, each with its own message. Elzevir has one way to keep a patron from borrowing, the restriction, which says why, since when and who placed it. The switch places one for each mark, with the reason in words ([patrons](specs/migration/koha-patrons.md), item 15b). The patron is still refused; the message is that of a restriction, and the staff lift it when the card or the address is right again. Paulo approved on 2026-12-28 the plan of the audit of rules, which has every difference said to the library before it accepts the switch.

## DEV-0070: A hold asks for a title or for one Item, not for a type of Item

```deviation
id: DEV-0070
area: reservas
koha: C4::Reserves::CheckReserves
scenarios: crates/elzevir/tests/koha_switch_notices.rs
decided_by: Paulo
date: 2026-12-28
```

In Koha a hold can ask for any Item of one type, such as the DVD and not the book of a record that has both. In Elzevir a hold asks for the title or for one Item. When the record has one Item of the type, the hold that comes from Koha asks for that Item; otherwise any Item of the title fills it, and the report counts them ([circulation](specs/migration/koha-circulation.md), item 4a). Paulo approved on 2026-12-28 the plan of the audit of rules, which has every difference said to the library before it accepts the switch.

## DEV-0071: No hold stays always last

```deviation
id: DEV-0071
area: reservas
koha: C4::Reserves::ToggleLowestPriority
scenarios: crates/elzevir/tests/koha_switch_notices.rs
decided_by: Paulo
date: 2026-12-28
```

Koha can keep a hold at the end of the queue, behind those placed later (`lowestPriority`). In Elzevir a hold keeps its place in the queue, and the staff move it when they want. Such a hold comes from Koha in the last place it had, and the report counts them ([circulation](specs/migration/koha-circulation.md), item 4b). Paulo approved on 2026-12-28 the plan of the audit of rules, which has every difference said to the library before it accepts the switch.

## DEV-0072: A payment never lifts a restriction by itself

```deviation
id: DEV-0072
area: circulacao
koha: Koha::Patron::Debarments::del_restrictions_after_payment
scenarios: crates/elzevir/tests/koha_switch_notices.rs
decided_by: Paulo
date: 2026-12-28
```

A type of restriction in Koha may end by itself when the patron pays (`lift_after_payment`). In Elzevir a restriction the staff placed ends on its day or when the staff lift it. The report of the switch counts the patrons with a restriction of such a type ([patrons](specs/migration/koha-patrons.md), item 15a). Paulo approved on 2026-12-28 the plan of the audit of rules, which has every difference said to the library before it accepts the switch.

## DEV-0073: A hold whose Item is lost, withdrawn or sent elsewhere goes back to the queue

```deviation
id: DEV-0073
area: reservas
koha: C4::Circulation::LostItem, Koha::Item::store, circ/branchtransfers.pl, circ/returns.pl
scenarios: crates/elzevir-store/tests/data/koha-hold-item-gone-oracle.tsv, crates/elzevir-store/tests/data/koha-audit-code-cases.tsv, crates/elzevir-store/tests/hold_rules/item_gone.rs
decided_by: Paulo
date: 2026-12-29
```

An Item waits on the hold shelf for a patron, or travels to them. When the staff say it is lost, withdraw it, make it not for loan, send it by hand to another branch, or cancel its trip, Koha leaves the hold as it was: the patron is told to pick up a lost book, or waits for one that nobody sends, while another copy that comes back is not offered to them. Elzevir puts the hold back at the head of the queue in all these cases, as both do when the desk lends the Item to someone else, and says so to the desk. A loan written down while the server was off does the same, where Koha's leaves the hold with the Item ([holds](specs/circulation/holds.md), item 16b).

## DEV-0074: The notices of the days the server was off go out when it is on again

```deviation
id: DEV-0074
area: circulacao
koha: misc/cronjobs/overdue_notices.pl, misc/cronjobs/advance_notices.pl
scenarios: crates/elzevir-store/tests/notices_missed_days/mod.rs
decided_by: Paulo
date: 2026-12-29
```

Koha's daily jobs look only at the loans that reach a notice on that very day, and its own manual warns that a day without the job loses its notices. A library that turns the computer off at the weekend never sends the first notice of a loan that reached its day on Sunday, and never restricts the patron. Elzevir remembers the day of the last run and sends, on the first day it is on again, one notice for each loan, of the highest level reached meanwhile, and restricts as that level says; the notice before the due date goes out late only while the due date is ahead, and the one of the due date itself never does. A run missed for more than 31 days, or a library with no run yet, starts from today ([notices](specs/circulation/notices.md), item 10a; [due notices](specs/circulation/due-notices.md), item 6a).

## DEV-0075: A notice about something already settled does not go out

```deviation
id: DEV-0075
area: circulacao
koha: misc/cronjobs/process_message_queue.pl, misc/cronjobs/gather_print_notices.pl
scenarios: crates/elzevir-store/tests/notices_settled/mod.rs
decided_by: Paulo
date: 2026-12-29
```

Koha sends and prints every pending message, whatever happened since it was written. Elzevir checks an overdue, a due or a hold notice again right before: a loan returned or renewed, or a hold picked up, cancelled or with another last day, makes it "not sent: already settled", which the notice center shows. A notice of three loans with one still out goes out with that one ([notices](specs/circulation/notices.md), item 21a).

## DEV-0076: Each loan left decides by the rules of its own branch whether an overdue restriction ends

```deviation
id: DEV-0076
area: circulacao
koha: Koha::Patron::has_restricting_overdues
scenarios: crates/elzevir-store/tests/notices_missed_days/mod.rs, crates/elzevir-store/tests/data/koha-audit-code-cases.tsv, crates/elzevir-store/tests/checkout_policy_choices/overdue_ends.rs
decided_by: Paulo
date: 2026-12-29
```

When a library lets a return end the restriction of an overdue notice, Koha compares the patron's other loans with the notice rules of the branch of the loan that just ended. In a network whose branches have rules of their own, a book returned where the restriction comes at 30 days frees a patron who still has, from another branch, one that restricts at 10. Elzevir looks at each loan with the rules and the calendar of the branch it was made at, which are those that put the restriction ([notices](specs/circulation/notices.md), item 17a). A library of one branch sees no difference.

For the same reason two loans that no notice restricts do not hold the patron (recorded cases `restriction`). Koha counts a lost Item that is still on loan, which its notices pass over, so a patron who brings everything else back stays blocked by a book already declared lost. And for a branch with rules only for another category it applies the general rule, where its notices, and ours, apply none.

## DEV-0077: Messages to the phone go out only from 8:00 to 20:00

```deviation
id: DEV-0077
area: circulacao
koha: misc/cronjobs/process_message_queue.pl
scenarios: crates/elzevir/src/notice_phone.rs
decided_by: Paulo
date: 2026-12-29
```

Koha sends its queue every few minutes at any hour. Elzevir's daily runs start right after midnight, so on a server left on the messages would reach the patrons' phones in the small hours. They wait for 8:00 and stop at 20:00, in the library time zone, and the library changes the hours in `elzevir.toml` ([message preferences](specs/circulation/message-preferences.md), item 20a). E-mail goes at any hour, as in Koha.

## DEV-0078: An expired patron is anonymized without a block first, and never with a debt

```deviation
id: DEV-0078
area: circulacao
koha: Koha::Patrons::search_anonymize_candidates, misc/cronjobs/cleanup_database.pl
scenarios: crates/elzevir-store/tests/patrons.rs
decided_by: Paulo
date: 2026-12-29
```

Koha anonymizes an expired patron only when the account was also locked (`LockExpiredDelay`), and does not look at what the patron owes. Elzevir locks no account of a patron, so the period since the expiry is enough, and a patron with a loan, a hold or a debt stays until that is settled ([LGPD](specs/circulation/lgpd.md), item 14). The period is off until the library turns it on, also after a switch from Koha, because the same number of days reaches more people here.

## DEV-0079: The circulation policy is always the Item's

```deviation
id: DEV-0079
area: circulacao
koha: Koha::Item::effective_itemtype, preference item-level_itypes
scenarios: crates/elzevir-store/tests/koha_migration.rs
decided_by: Paulo
date: 2026-12-29
```

Koha reads the type from the Item or from the record, by `item-level_itypes`. In Elzevir each Item has its own policy and nothing reads one from the record: one policy for the whole record cannot tell the reference copy from the one that is lent ([preferences of Koha](specs/migration/koha-sysprefs.md), `item-level_itypes`). A library that used the record's type gets other due dates after the switch wherever an Item's own type is not the record's.

## DEV-0080: Automatic renewal runs once a day

```deviation
id: DEV-0080
area: circulacao
koha: misc/cronjobs/automatic_renewals.pl
scenarios: crates/elzevir-store/tests/auto_renewal.rs
decided_by: Paulo
date: 2026-12-29
```

Koha renews again each time its cron runs, so a second run on one day spends another renewal and sends another notice. Elzevir runs once a day, and the first attempt of the day is the one that counts ([automatic renewal](specs/circulation/automatic-renewal.md), item 3). The library sees the same as with Koha's own schedule, which is daily.

## DEV-0081: The reading history shows only while the patron keeps one

```deviation
id: DEV-0081
area: circulacao
koha: opac/opac-readingrecord.pl, preference opacreadinghistory
scenarios: crates/elzevir-store/tests/reading_history.rs
decided_by: Paulo
date: 2026-12-29
```

In Koha the page of the past loans stays whatever the patron chose. In Elzevir the page exists only while the patron keeps a history: withdrawing the consent hides it at once, and agreeing again shows what is still kept ([patron account](specs/opac/patron-account.md), items 54 to 58). A patron who does not find the page chose not to keep one.

## DEV-0082: A new password ends what the old one opened

```deviation
id: DEV-0082
area: circulacao
koha: Koha::Patron::set_password
scenarios: crates/elzevir/tests/own_password_page.rs
decided_by: Paulo
date: 2026-12-29
```

In Koha a change of password leaves the other sessions of the patron open. In Elzevir every open session and every token of an application ends, whichever way the password was changed, so who had learned the old one is out ([patron account](specs/opac/patron-account.md), item 63). The patron signs in again on the other devices.

## DEV-0083: Two records of one patron are merged one at a time, and the old card still finds the person

```deviation
id: DEV-0083
area: circulacao
koha: Koha::Patron::merge_with, members/merge-patrons.pl
scenarios: crates/elzevir-store/tests/patron_merge.rs, crates/elzevir-store/tests/patron_enrolment.rs
decided_by: Paulo
date: 2026-12-29
```

Koha merges several records from the patron search and frees the card numbers of the ones that go. Elzevir merges one at a time, from the record that stays, and keeps the numbers: none is given to another person, and at the desk a found card still says whose it was ([patrons](specs/circulation/patrons.md), items 30 to 34).

## DEV-0084: A record without a control number leaves with the library's own

```deviation
id: DEV-0084
area: marc
koha: C4::Biblio::_koha_marc_update_bib_ids
scenarios: crates/elzevir-store/tests/own_number.rs
decided_by: Paulo
date: 2026-12-29
```

MARC21 asks every record for a control number (`001`) and for who gave it (`003`). Koha writes one only when `autoControlNumber` is on, which it is not at first, and otherwise relies on its private `999 $c`. In Elzevir a record that has none leaves with its number here and the code of the library, once the library has a code; nothing is stored. The import can look for a record by that pair, so one that was corrected elsewhere comes back to its place even without an ISBN ([authority export](specs/catalog/authority-export.md), item 4b; [record matching](specs/catalog/record-matching.md), item 5a). A library without a code sees no difference.

## DEV-0085: A merge follows the patron's choice of history, keeps the guarantor and does not repeat a hold

```deviation
id: DEV-0085
area: circulacao
koha: Koha::Patron::merge_with
scenarios: crates/elzevir-store/tests/patron_merge.rs, crates/elzevir-store/tests/patron_merge_changes/mod.rs
decided_by: Paulo
date: 2026-12-28
```

Koha gives the record kept everything the other one had in the tables it lists, and deletes the rest with it. So a patron who asked for no reading history receives the one of the duplicate; a child whose guarantor was the duplicate is left with none, without a word, because `borrower_relationships` goes with the record; and a person with a hold on the same title in both records stands twice in the queue, whatever `holds_per_record` says. In Elzevir the returned loans and ended holds come without a name when the patron kept keeps no history; the guarantor links come too, while the rules allow them, and the screen names who was left without; and of two holds for the same thing the better one stays and the other is cancelled, unless the rule allows both or both are already set aside ([patrons](specs/circulation/patrons.md), items 33a to 33c). Paulo decided on 2026-12-28.

## DEV-0086: A checkout a terminal sends again at once spends no renewal

```deviation
id: DEV-0086
area: sip2
koha: C4::SIP::ILS::Transaction::Checkout::do_checkout
scenarios: scenarios/circulacao/sip2.koha.json, crates/elzevir/tests/sip2_oracle.rs, crates/elzevir/tests/sip2_server.rs
decided_by: Paulo
date: 2026-12-28
```

A terminal whose answer got lost sends the checkout again. Koha takes each repetition as a renewal, and the recording has it: the same message twice in one second answers `121NNY` and then `121YNY` with "Item already checked out to you: renewing item.", until no renewal is left. Elzevir answers the repetition as it answered the checkout, for 60 seconds after the loan, when the same account made it at the same branch and nothing renewed it since. After that, or for a loan made elsewhere, the checkout renews as Koha's does ([SIP2](specs/circulation/sip2.md), item 26b). Paulo decided on 2026-12-28.

## DEV-0087: Anonymizing by period spares a guarantor and an open credit, and takes no zero

```deviation
id: DEV-0087
area: circulacao
koha: Koha::Patrons::search_anonymize_candidates, Koha::Patrons::anonymize
scenarios: crates/elzevir-store/tests/guarantors.rs, crates/elzevir-store/tests/patrons.rs, crates/elzevir-app/src/koha_prefs/mod.rs
decided_by: Paulo
date: 2026-12-29
```

Koha's daily job anonymizes every patron whose enrolment ended `PatronAnonymizeDelay` days ago. It looks at neither whom they answer for nor what the library owes them, so a child who still borrows is left with a guarantor without a name, and a credit with nobody to give it back to; and it takes 0 as "at once". Elzevir leaves a patron who is the guarantor of someone on file, or who has any line of the account open, a credit included, and counts them for the staff. A period of 0 does not start the server, and the switch leaves it off and lists it for review ([LGPD](specs/circulation/lgpd.md), items 12a and 14). Paulo decided on 2026-12-29.

## DEV-0088: The notices sent stay, and lose the titles when the patron asks

```deviation
id: DEV-0088
area: circulacao
koha: C4::Letters::EnqueueLetter, C4::Log::logaction
scenarios: crates/elzevir-store/tests/sent_notices/mod.rs, crates/elzevir-store/tests/patron_loan_log.rs
decided_by: Paulo
date: 2026-12-29
```

Koha keeps the whole text of each message, with the titles, for 30 days, and then deletes the message, as its Debian package runs the cleanup; `action_logs` keeps who borrowed what until the library cleans it. Neither changes when a patron asks to forget their reading history. Elzevir deletes no notice by its age, because a library that updates would lose what it already has. When the patron asks, the Items whose loan or hold ended leave the notices sent about them, except an overdue one still owed for, and the patron leaves the log's lines of those loans and holds ([LGPD](specs/circulation/lgpd.md), items 35a, 39a and 39b). Paulo decided on 2026-12-29.

## DEV-0089: The switch reads a comma in an amount as the decimal point

```deviation
id: DEV-0089
area: multas
koha: C4::Context::preference
scenarios: crates/elzevir-data/src/policy_choice.rs, crates/elzevir-app/src/koha_prefs/mod.rs
decided_by: Paulo
date: 2026-12-29
```

A library whose language writes `20,50` may have typed a debt limit that way. Perl stops at the comma, so Koha's limit was 20, and nobody was told. The switch takes the 20.50 the library wrote, and brings no value with both a point and a comma or with a currency: the report names it with the value that holds in its place ([policy choices](specs/operations/policy-choices.md), item 23). Paulo decided on 2026-12-29.

## DEV-0090: A renewal that gives no more time is refused

```deviation
id: DEV-0090
area: circulacao
koha: C4::Circulation::AddRenewal
scenarios: crates/elzevir-store/tests/checkout_policy_choices/renewal_dates_oracle.rs, crates/elzevir-store/tests/checkout_policy_choices/no_more_time.rs, crates/elzevir/tests/sip2_choices/mod.rs
decided_by: Paulo
date: 2026-12-29
```

Koha never compares the new due date with the old one. With a hard due date that was reached, an enrolment that ended, no renewal period, or a period counted from the day of the renewal, a renewal can keep the date or bring it forward: it spends one of the renewals allowed, charges the loan's fee by the day again, and says "renewed". The nightly run does it every night, and closes the fine each time: with a fine of 1.00 a day, ten days late become 55.00. Elzevir refuses such a renewal, says why, and leaves the loan as it is ([renewal](specs/circulation/renewal.md), item 5a; [automatic renewal](specs/circulation/automatic-renewal.md), item 5b). A desk exception with a day of its own still renews until that day. Paulo decided on 2026-12-29.

## DEV-0091: A loan late by more than its period is renewed from the day of the renewal

```deviation
id: DEV-0091
area: circulacao
koha: C4::Circulation::AddRenewal
scenarios: crates/elzevir-store/tests/checkout_policy_choices/renewal_dates_oracle.rs, crates/elzevir-store/tests/checkout_policy_choices/late_renewal.rs
decided_by: Paulo
date: 2026-12-29
```

With the period counted from the due date, Koha renews a loan 19 days late with a period of 7 days until a day that has passed: the 19 days are charged, the loan is late again at once, and 12 of the same days are charged a second time. Elzevir counts the period from the renewal when, counted from the due date, it would end before it ([renewal](specs/circulation/renewal.md), item 5b). Each late day is charged once. Paulo decided on 2026-12-29.

## DEV-0092: A loan that renews itself is renewed on the day it is due

```deviation
id: DEV-0092
area: circulacao
koha: C4::Circulation::GetSoonestRenewDate
scenarios: crates/elzevir-store/tests/checkout_policy_choices/renewal_dates_oracle.rs, crates/elzevir-store/tests/checkout_policy_choices/late_renewal.rs, crates/elzevir-store/tests/auto_renewal.rs
decided_by: Paulo
date: 2026-12-29
```

With "No automatic renewal before" empty, Koha renews a loan by itself only once its due time, 23:59, has passed: the nightly run always comes a day late, and each automatic renewal charges a day of fine to a patron who was told that the loan renews itself. Elzevir renews a loan in days in the run of the day it is due ([automatic renewal](specs/circulation/automatic-renewal.md), item 5). A library that writes a number in the field keeps it. Paulo decided on 2026-12-29.

## DEV-0093: The automatic renewal makes up for the days the server was off

```deviation
id: DEV-0093
area: circulacao
koha: misc/cronjobs/automatic_renewals.pl
scenarios: crates/elzevir-store/tests/checkout_policy_choices/late_renewal.rs
decided_by: Paulo
date: 2026-12-29
```

Koha runs on a server that stays on, and a night without its run is lost: the loans that would have been renewed are late, and the whole time is charged. Elzevir also runs on a library's own computer, which is turned off for the holidays. When it comes back, the automatic renewal goes through each day the server was off, in order, before today ([automatic renewal](specs/circulation/automatic-renewal.md), item 3a). A day on which the server ran and the automatic renewal was off is not made up for. Paulo decided on 2026-12-29.

## DEV-0094: A renewal ends the restriction of an overdue notice only as the library chose

```deviation
id: DEV-0094
area: circulacao
koha: C4::Circulation::AddRenewal
scenarios: crates/elzevir-store/tests/checkout_policy_choices/renewal_dates_oracle.rs, crates/elzevir-store/tests/checkout_policy_choices/late_renewal.rs
decided_by: Paulo
date: 2026-12-29
```

`AutoRemoveOverduesRestrictions` says when the restriction of an overdue notice ends, and Koha looks at it only at a return: a renewal that leaves nothing overdue lifts the restriction even when the library chose that only the staff do. Elzevir follows the choice at both ([renewal](specs/circulation/renewal.md), item 6b). The choice comes as "only the staff", Koha's own default, so in a library that never changed it a renewal no longer lifts the restriction. Paulo decided on 2026-12-29.

## DEV-0095: A confirmation answers only what the page asked

```deviation
id: DEV-0095
area: circulacao
koha: circ/circulation.pl
scenarios: crates/elzevir/tests/desk_exception_page/asked_again.rs
decided_by: Paulo
date: 2026-12-29
```

In Koha the desk's yes (`issueconfirmed`) passes whatever needs confirming at that moment: an Item reserved on the OPAC between the question and the answer is lent over the hold, and nobody is told. Elzevir lends only when nothing came up since the question, and otherwise asks again with everything there is ([checkout](specs/circulation/checkout.md), item 24a). Paulo decided on 2026-12-29.

## DEV-0096: A MARC export leaves out what has no place in it, and says so

```deviation
id: DEV-0096
area: marc
koha: C4::Biblio::AddBiblio
scenarios: crates/elzevir-app/tests/marc_left_out.rs
decided_by: Paulo
date: 2026-12-31
```

In Koha the record is the MARC record, so whatever was typed leaves in the file. Elzevir keeps the record in BIBFRAME, whose form has properties that the MARC mapping does not write, the duration of a recording among them. Those stay out of MARC21 and UNIMARC, and the other library does not receive them. The export says which, field by field, before the file is made, and names the BIBFRAME export, which has everything ([what a MARC export leaves out](specs/catalog/marc-left-out.md)). The list gets shorter as the mapping grows. Paulo decided on 2026-12-31.

## DEV-0097: A series linked here leaves in `440`

```deviation
id: DEV-0097
area: marc
koha: C4::Biblio::AddBiblio
scenarios: crates/elzevir-app/tests/marc_left_out.rs
decided_by: Paulo
date: 2026-12-31
```

MARC 21 made `440` obsolete in 2008: a cataloger using Koha types the series in `490` and its controlled form in `830`. Elzevir writes a series linked to the Work in `440`, the field its own import reads as a series ([series](specs/catalog/series.md), item 10). On the oracle, Koha's series search finds the book in both. The change to `490` with `830` waits for a librarian to confirm it. Paulo decided on 2026-12-31.

## DEV-0098: A record created here has part of the ISBD punctuation

```deviation
id: DEV-0098
area: marc
koha: C4::Biblio::AddBiblio
scenarios: crates/elzevir-app/tests/marc_left_out.rs
decided_by: Paulo
date: 2026-12-31
```

Koha keeps the punctuation that the cataloger typed. Elzevir has the parts in separate fields and writes the punctuation of the title and of the publication (`São Paulo : Editora, 2020.`), but not that of the physical description (the ` ;` before the dimensions), of the series and of the printer's statement ([MARC21 mapping](specs/catalog/marc21-mapping.md)). The leader says that the record has ISBD punctuation. An imported record that nobody changed keeps its own. Completing it waits for a librarian to confirm it. Paulo decided on 2026-12-31.

## DEV-0099: A recall stops the renewal of the loan it asks for, and of no other copy

```deviation
id: DEV-0099
area: circulacao
koha: C4::Circulation::CanBookBeRenewed, Koha::Item::can_be_recalled
scenarios: crates/elzevir-domain/tests/data/koha-recalls-oracle.tsv, crates/elzevir-store/tests/hold_rules/recalls.rs
decided_by: Paulo
date: 2026-12-31
```

In Koha, a recall of any copy of a title stops the renewal of every copy that is out, though it shortens the loan of one alone: with five copies lent and one patron waiting, five borrowers may not renew. In Elzevir only the loan that was asked for stops. The others still renew by their rules, which already count who waits for the title ([recall](specs/circulation/recall.md), item 17).

## DEV-0100: A recalled book goes to the first of the hold queue

```deviation
id: DEV-0100
area: reservas
koha: C4::Circulation::AddReturn, Koha::Item::check_recalls
scenarios: crates/elzevir-domain/tests/data/koha-recalls-oracle.tsv, crates/elzevir-store/tests/hold_rules/recalls.rs
decided_by: Paulo
date: 2026-12-24
```

Koha looks at the recalls before the holds when a book is returned, so who recalls passes everyone who was already waiting. In Elzevir a recall is an act on a hold, and the book goes to the first of the queue. A library that wants Koha's order turns on the choice `circulation.recalls.recall_goes_first`, and the hold that recalls then goes to the front ([recall](specs/circulation/recall.md), items 8, 9 and 18; [ADR 0042](adr/0042-recall-and-booking-beside-the-hold-queue.md), item 3).

## DEV-0101: The fine of the recalls is of the loan that was asked for alone

```deviation
id: DEV-0101
area: multas
koha: C4::Overdues::CalcFine, Koha::Item::can_be_recalled
scenarios: crates/elzevir-domain/tests/data/koha-recalls-oracle.tsv, crates/elzevir-store/tests/hold_rules/recalls.rs
decided_by: Paulo
date: 2026-12-31
```

In Koha, while a recall of a title is late, every late copy of the title pays the fine of the recalls (`recall_overdue_fine`), also the copies nobody asked for, whose borrowers were told nothing. In Elzevir the loan that was asked back alone pays it, as it alone stops being renewed (DEV-0099), and the others pay the usual fine ([recall](specs/circulation/recall.md), item 17c).

## DEV-0102: A date in doubt charges, suspends and tells nobody

```deviation
id: DEV-0102
area: multas
koha: C4::Overdues::CalcFine
scenarios: crates/elzevir-store/tests/backdated_returns.rs
decided_by: Paulo
date: 2026-12-31
```

Koha's cron jobs and its check-in follow the server's clock, whatever it says: a server in the wrong year charges years of fines, suspends and cancels holds. In Elzevir, when the clock went back more than 24 hours or is more than 90 days ahead of the last moment the server worked, the desk works, and what charges, suspends, tells, ends or deletes by the date waits until somebody confirms it ([the date of the computer](specs/operations/clock.md)). With the date trusted nothing differs from Koha. Setting the clock right does not undo what a wrong date charged and erased. Paulo approved it on 2026-12-31, with the plan of the operation audit.

## DEV-0103: A value that the record template does not show is kept and told

```deviation
id: DEV-0103
area: marc
koha: cataloguing/addbiblio.pl build_tabs, C4::Biblio::TransformHtmlToMarc
scenarios: crates/elzevir/tests/data/koha-frameworks-oracle.tsv, crates/elzevir/tests/form_templates_page.rs
decided_by: Paulo
date: 2026-12-31
```

In Koha, a field that the record has and its framework does not is out of the form, and the next save erases it with no warning; changing the framework of a record does the same. Only a field the framework has and hides is shown again when it has a value. In Elzevir, every field out of the template keeps its value through any save and any change of template, and the form names it above its buttons ([record templates](specs/catalog/record-templates.md), items 1e, 6 and 7).

## DEV-0104: No checkout of somebody else cancels a booking, and the loan is offered until the day before

```deviation
id: DEV-0104
area: circulacao
koha: Koha::Booking::store, C4::Circulation::CanBookBeIssued, C4::Circulation::AddIssue
scenarios: crates/elzevir-domain/tests/data/koha-bookings-oracle.tsv, crates/elzevir-store/tests/hold_rules/bookings.rs
decided_by: Paulo
date: 2026-12-24
```

In Koha, a checkout to somebody else that the desk confirms cancels the booking it goes over, and the patron who booked is left without a copy. In Elzevir the desk is offered the loan until the day before the booking and its days of preparation; to lend for longer, or once the booking began, it needs the desk exception. The booking then goes on: another copy serves it, or it goes to the list of those without a copy ([bookings](specs/circulation/bookings.md), items 11 to 13; [ADR 0042](adr/0042-recall-and-booking-beside-the-hold-queue.md), items 6 and 7).

## DEV-0105: A booking is checked, and gets its days of preparation, the same way everywhere

```deviation
id: DEV-0105
area: circulacao
koha: Koha::Booking::store, Koha::Item::check_booking, C4::Circulation::CanBookBeIssued
scenarios: crates/elzevir-domain/tests/data/koha-bookings-oracle.tsv
decided_by: Paulo
date: 2026-12-31
```

Koha accepts, through its API, a booking whose days are over or whose last day comes before the first. It keeps the days of preparation between two bookings on the page alone, and at the desk it reads those before a booking (`bookings_lead_period`) only from the rule for all branches. It leaves open for ever a booking nobody collected. In Elzevir the first two are refused, the days of preparation come from the rule of the home branch of the Item and stand in every way of booking, and the daily run closes what nobody collected ([bookings](specs/circulation/bookings.md), items 3 and 5 to 7).

## DEV-0106: What a template requires is checked on the server

```deviation
id: DEV-0106
area: marc
koha: cataloguing/addbiblio.pl, C4::Biblio::AddBiblio, C4::Biblio::ModBiblio
scenarios: crates/elzevir/tests/data/koha-frameworks-oracle.tsv, crates/elzevir/tests/form_templates_page.rs
decided_by: Paulo
date: 2026-12-31
```

In Koha, a mandatory field is checked by the script of the cataloging page alone: a form sent without it is saved, even without a title, and so is a record of the REST API or of an import. In Elzevir, the server refuses the form of a person who creates a record without a required field, or who empties one, and says which field and which template. An import, a batch, a merge, an undo and the protocols are still never refused: their records come in and are marked as incomplete ([record templates](specs/catalog/record-templates.md), items 8 to 10).

## DEV-0107: The same Item read twice in Renewal is renewed once

```deviation
id: DEV-0107
area: circulacao
koha: circ/renew.pl, C4::Circulation::AddRenewal
scenarios: crates/elzevir-store/tests/checkout_policy_choices/rental_fees.rs, crates/elzevir/tests/operate_by_code/repeated.rs
decided_by: Paulo
date: 2027-01-01
```

Koha's renewal desk renews at each reading, so a book read twice by mistake takes two periods from the patron's renewals and, where the library charges for a loan, two fees. At the staff's desk Elzevir answers that the loan had already been renewed, and writes nothing, when the staff renewed it in the last 5 minutes, as it answers a checkout or a return read twice (DEV-0015; [operating by code](specs/catalog/barcode-scan.md), item 30). The button of the loan on the patron's record renews each time, the patron's own renewal is not counted as the desk's, and self-service terminals keep the 60 seconds of DEV-0086.

## DEV-0108: A hold for an Item kept in a kit is refused, unless the library accepts it

```deviation
id: DEV-0108
area: circulacao
koha: C4::Reserves::CanItemBeReserved, Koha::Item::add_to_bundle
scenarios: crates/elzevir-domain/tests/data/koha-kits-oracle.tsv
decided_by: Paulo
date: 2026-12-31
```

Koha accepts a hold for a piece of a bundle, and the hold waits for as long as the piece is in it. In Elzevir such a hold is refused by default, and the library may accept it, as in Koha, with `circulation.holds.hold_item_in_kit` ([kits](specs/circulation/kits.md), item 17a).

## DEV-0109: A patron's wrong passwords at a terminal make the card wait, and the wait ends by itself

```deviation
id: DEV-0109
area: sip2
koha: C4::SIP::ILS::Patron::check_password, C4::Auth::checkpw, Koha::Patron::account_locked
scenarios: crates/elzevir/tests/sip2_patron_passwords/mod.rs, crates/elzevir/tests/data/koha-sip2-patron-passwords-oracle.tsv
decided_by: Paulo
date: 2027-01-01
```

Koha counts the wrong passwords of a patron on the OPAC and at the terminals together and, when the library sets `FailedLoginAttempts`, locks the card everywhere until the staff unlock it, so that anyone who knows a card number can lock its owner out. The preference comes empty, and then nothing ever locks. In Elzevir they are also counted together, but always, with the same limit as the OPAC: the card waits 15 minutes at the address the wrong passwords came from, or everywhere after four times as many, and the wait ends by itself. What the terminal is told is the same as in Koha, `CQN`, also for the right password while the card waits. Two counts of Koha are not copied: a `25` with a wrong password counts twice there, because it checks the password twice, and an empty password in a `63` counts as a wrong one, although some terminals always send it. Here the first counts once and the second does not count ([SIP2](specs/circulation/sip2.md), item 21b).

## DEV-0110: A lone accent says that a record is Latin-1

```deviation
id: DEV-0110
area: marc
koha: C4::Charset::MarcToUTF8Record, C4::Charset::_default_marc21_charconv_to_utf8
scenarios: crates/elzevir-marc/tests/charset.rs, crates/elzevir-app/tests/import_damaged.rs
decided_by: Paulo
date: 2027-01-01
```

In Koha, a record that is not in UTF-8 is read as MARC-8 whenever each byte has a place in its tables, and an accent with no letter after it is dropped: `Paraná` in Latin-1 becomes `Paran`. A record of ASCII bytes alone counts as UTF-8, so the escape sequences of MARC-8 stay in the text. In Elzevir, an accent at the end of a value, or before a space or a punctuation sign, says that the record is Latin-1, and the whole record is read so; and a record of ASCII bytes with a MARC-8 escape sequence is converted ([character conversion](specs/marc/character-conversion.md), items 1 and 2a). Records that are right in MARC-8 or in UTF-8 are read as before.

## DEV-0111: What ends a loan closes the fine of that loan

```deviation
id: DEV-0111
area: multas
koha: C4::Circulation::_FixOverduesOnReturn
scenarios: crates/elzevir-store/tests/data/koha-audit-code-cases.tsv, crates/elzevir-store/tests/checkout_policy_choices/fine_of_the_loan.rs
decided_by: Paulo
date: 2027-01-01
```

A patron may have two fines still growing for the same Item: the one of the loan they have, and an older one that an import or an earlier mistake left open. At the return Koha closes the line with the lowest number, whatever its loan, and leaves the other with the state of a fine that grows, though the Item is back (recorded cases `line`). Elzevir closes the fine of the loan that ended, and the older one stops growing too, as returned. No amount changes: the patron owes the same in both systems ([account](specs/circulation/account.md), item 7a).

## DEV-0112: A note too long for ISO 2709 goes as several notes

```deviation
id: DEV-0112
area: marc
koha: MARC::File::USMARC::encode, Koha::Exporter::Record::export
scenarios: crates/elzevir-marc/src/long_notes.rs, crates/elzevir/tests/long_notes.rs
decided_by: Paulo
date: 2027-01-01
```

In Koha, a note of more than 9,999 bytes makes an ISO 2709 record with a wrong directory, and the staff export, which reads each record again, leaves the whole record out of the file. In Elzevir the note goes as several notes of the same kind, broken at a space, and the record goes out with all its text ([MARC writing](specs/marc/writing.md), item 8). A record longer than 99,999 bytes, or with another field too long, stays out of that file in both, and goes whole in MARCXML.

## DEV-0113: A patron who owes over the limit does not borrow on their own device by confirming

```deviation
id: DEV-0113
area: circulacao
koha: Koha::REST::V1::Checkouts::add, Koha::REST::V1::Checkouts::_check_availability
scenarios: crates/elzevir-store/tests/data/koha-trusted-checkout-oracle.tsv, crates/elzevir/tests/self_service_page.rs
decided_by: Paulo
date: 2027-01-01
```

In Koha, a patron who owes more than `noissuescharge` and borrows by themselves in the OPAC is told of the debt and lends the book to themselves by pressing "Confirm". Here the loan is refused and the patron goes to the desk, as at a self-check terminal and at a station, where nobody confirms it either. The library may let them confirm, as in Koha, with the choice `circulation.self_service.own_device_with_debt`, off at first ([self-service](specs/circulation/self-service.md), item 20).

## DEV-0114: A publisher and a place linked to an authority leave in fields of their own

```deviation
id: DEV-0114
area: marc
koha: C4::Biblio::LinkBibHeadingsToAuthorities, C4::Heading::MARC21
scenarios: crates/elzevir-app/tests/data/koha-edition-links-oracle.tsv, crates/elzevir-app/src/export/edition_links.rs
decided_by: Paulo
date: 2027-01-01
```

In Koha, the place and the publisher of `264` are text alone: no authority is linked to them, and a place in `751` is kept but neither linked nor shown on the record page (recorded case `O11`). In Elzevir the library may link the publisher, the printer, the distributor and the places of an edition to authorities, beside the text. In MARC 21 the text leaves in `264` as it is, and the links leave in added entries: `710`, `700` or `711` with `$4 pbl`, `prt` or `dst`, and `751` with `$4 pup`, each with its `$0` ([authorities](specs/catalog/authorities.md), item 102). Koha reads the record with no loss; it shows the `710` among the contributors, with its relator. A record without links leaves as before.

## DEV-0115: A price written as people write it is read, and no day is invented for it

```deviation
id: DEV-0115
area: marc
koha: C4::Items::AddItemFromMarc, Koha::Item::store
scenarios: crates/elzevir-app/tests/data/koha-item-origin-oracle.tsv, crates/elzevir-app/tests/item_origin.rs
decided_by: Paulo
date: 2027-01-02
```

An import of Koha keeps the price of an Item (`952 $g` and `$v`) only when it is written `45.90`. Of `45,90`, `R$ 45,90`, `1.234,56` and `1,234.56` it stores nothing, with no word about it, and it writes the day of the import as the day of the replacement price when the record has none (recorded by `tools/koha-parity/item_origin.pl`). Elzevir reads those prices, counts the ones it cannot read, keeps their text in the `952` that goes out, and leaves the day empty ([items](specs/catalog/items.md), items 52, 54 and 55). What Koha keeps, Elzevir keeps the same. The library may have Koha's way instead, with `technical.cataloging.koha_item_prices` (item 54a).
