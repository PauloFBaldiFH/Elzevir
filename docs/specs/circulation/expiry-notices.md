# The notice that an enrolment is about to end (v0)

> Status: v0, item `W2-24`, PR 1 of the [evolution roadmap](../../architecture/03-reconstruction-strategy.md#evolution-roadmap-v75-audit). Based on: [notices](notices.md), [message preferences](message-preferences.md), [policy choices](../operations/policy-choices.md) and [patrons](patrons.md). Based on Koha 26.05.06.

Some days before a patron's enrolment ends, the library tells the patron, who can then renew it before losing the right to borrow. The library chooses how many days before; a patron chooses to get the notice or not, and a category can require it.

## 1. Behavior

1. **The choice.** `circulation.enrolment.membership_expiry_days_notice` (Koha: `MembershipExpiryDaysNotice`, empty by default), a whole number in the group "Enrolment" of the [choice registry](../operations/policy-choices.md): how many days before the last day of the enrolment the notice goes. Zero, the value of a new Koha, sends none.
2. **The message.** "Your enrolment is about to end" is the ninth message of the [message preferences](message-preferences.md) (Koha: `Patron_Expiry`): by e-mail, to the phone or both, with no digest and no days of its own. A new patron starts with the category's preference, like the others. Nobody has it until the patron, the staff or the category's preference asks for it, as in a new Koha. The box shows on the three screens of the preferences only while the choice is not zero (Koha: `messaging-preference-form.inc`); a form saved without the box keeps what is stored.
3. **A category that requires it** (Koha: `categories.enforce_expiry_notice`, off by default). "Always tell patrons that their enrolment is about to end", on the category's form: a patron of the category without a transport for this message gets it all the same, by the first of these the patron has: e-mail, then the phone when the library has a channel to it, then print. A patron with a transport gets the notice by it, as any other.
4. **The daily run.** `circ.queue_expiry_notices`, which the server attempts every hour with the other notices, runs once a day, and only while the choice is not zero. It looks at the patrons whose enrolment ends exactly that many days after today, in the library time zone, whatever their category or restrictions; an anonymized patron has no notice (Koha: `membership_expiry.pl -c`, `search_upcoming_membership_expires`).
5. **A day the server was off.** The run also looks at the days since its last run, up to seven, so a library whose computer is off on Sunday still tells the patrons whose day fell on it. Koha's cron job has the option `-before` for this and leaves it to whoever writes the crontab. The first run looks at one day only.
6. **Where it goes.** One notice for each transport of the preference, from the patron's home branch. A transport the patron cannot get (e-mail without an address, phone without a number) is replaced by one printed notice, however many are replaced (Koha: `Koha::Patron::queue_notice`), as the notice of a hold.
7. **The text** is one of the texts the library can change ([notices](notices.md), items 34 to 37), `MEMBERSHIP_EXPIRY`, with `{name}`, `{library}` and `{date}`, the last day of the enrolment as it was when the notice was queued. It has a short text for the phone.
8. **The impact preview** of the choice says, for the number typed: how many patrons have the enrolment ending on that day, and how many of them the run would tell.
9. **The switch from Koha** brings the choice (`MembershipExpiryDaysNotice`), the preference of each patron and category (`Patron_Expiry`) and the category's requirement (`enforce_expiry_notice`).
10. **History.** The change of the choice, of a preference and of the category's requirement show in the History of each; the run is logged with how many notices it queued.

### The warning on the screens

11. **The choice.** `circulation.enrolment.notify_borrower_departure` (Koha: `NotifyBorrowerDeparture`, 30 by default), a whole number in the group "Enrolment": how many days before the last day of the enrolment the screens start to say so. Zero never warns. It is apart from the notice of items 1 to 10, as in Koha: one tells whoever opens a screen, the other goes to the patron.
12. **On the desk.** The patron's record says "The enrolment ends on ..." under the situation, from that many days before the last day until the last day itself, with "Renew enrolment" for whoever edits patrons. It stops nothing, so it is no line of the situation ([patrons](patrons.md), item 37) and the patron stays in good standing. Once the enrolment ended, the situation says it instead. When the library makes no loan due after the enrolment (`return_before_expiry`), the warning says that too, as Koha's does.
13. **In the patron's account.** The page says the same to the patron, who is asked to talk to the library, and also when the enrolment ended (Koha: `opac-user.pl`, `warndeparture` and `warnexpired`). A patron who may renew their own enrolment is told so instead ([self-renewal](self-renewal.md), item 6).
14. **On the SIP2 terminal.** The screen message says "Your card will expire on ..." where it says that the account has expired ([sip2](sip2.md), item 21). Koha starts it one day later there than on the desk: with 30, the desk warns from 30 days before and the terminal from 29. The terminal keeps Koha's count, and with 1 it warns on the last day only.
15. **The impact preview** says how many patrons have the warning on the desk now and how many would have it with the number typed.
16. **The switch from Koha** brings `NotifyBorrowerDeparture` with the other choices.

### The list of enrolments about to end

17. **What it lists.** `GET /equipe/leitores/vencimentos`, a work list of the Patrons hub: the patrons whose enrolment ends from today until as many days ahead as the choice of item 11 says, so every patron on it has the warning of item 12 on their record and no other patron has. At zero, the library asked for no warning: the list has nobody and says why. An anonymized patron is not on it, nor a registration that waits for acceptance ([patron account](../opac/patron-account.md), item 40), which has its own list. An enrolment that already ended is not work about to come: the situation of the record says it, and the change of many patrons finds it by its dates.
18. **Which branch.** The patrons of the session's active branch, as the loans overdue ([overdue list](overdue-list.md)); every patron in a library without branches.
19. **What it shows.** The last day, the name, which opens the record, the card number and the category, 50 to a page with the total. It opens with the enrolment that ends first; it can also be sorted by name. A page past the end goes to the last one.
20. **Who opens it.** Whoever registers and edits patrons, who are the ones who can renew. The page names patrons.
21. **The count** is on the Patrons card of the staff home and on the Patrons hub, read by the same query as the list; zero is not shown.
22. **From the list to the work.** The record renews one enrolment. "Change the end of all of them" opens the change of many patrons ([patron batches](patron-batches.md), item 5) with the filter filled in: the branch and the two dates of the list. Nothing is changed before its preview.

## 2. Edge cases

1. Choice at 30; enrolments ending in 29, 30 and 31 days: one notice, for the one that ends in 30.
2. The run twice on the same day: the second queues nothing.
3. The server off for two days: the next run tells the patrons of the three days. Off for a month: those of the last seven days and of today.
4. Choice at zero: no run and no notice; turning it on tells only the patrons of the day.
5. A patron with the message by e-mail and to the phone, with neither address nor number: one printed notice.
6. A patron without the message in a category that requires it: by e-mail; without an address, to the phone if the library has a channel and the patron a number; without either, print.
7. A patron without the message in a category that does not require it: nothing.
8. A patron renewed after the notice was queued: the notice goes with the date it had.
9. A number of days that goes past the last date a calendar holds: nobody to tell, no error.
10. The warning at 30: 31 days before, nothing; 30, the desk and the account; 29 to the last day, the terminal too; the day after, the enrolment ended everywhere.
11. The warning with a number past the last date a calendar holds: every enrolment that has not ended has it.
12. An anonymized patron, without an enrolment: no warning.
13. The list at 30: an enrolment that ended yesterday is not on it; one that ends today, tomorrow or in 30 days is; one that ends in 31 days is not.
14. The list and an enrolment renewed while it was open: the next opening leaves the patron out, and the count goes down.

## 3. Origin in Koha

- `misc/cronjobs/membership_expiry.pl`; `Koha::Patrons::search_upcoming_membership_expires`; `Koha::Patron::create_expiry_notice_parameters` and `queue_notice`.
- `Koha::Patron::is_going_to_expire`, of `members/moremember.pl` and `circ/circulation.pl`; `opac/opac-user.pl` (`warndeparture`, `warnexpired`, `returnbeforeexpiry`); `C4::SIP::ILS::Patron::new`.
- `installer/data/mysql/db_revs/241200007.pl` (the message `Patron_Expiry`), `categories.enforce_expiry_notice`, the letter `MEMBERSHIP_EXPIRY`.

## 4. Deviations and choices

- **The days the server was off** (item 5): Koha needs its option.
- **No automatic renewal in place of the notice** (`-renew`), nor the filters `-where`, `-active` and `-branch`: they are options of a crontab, not of the library's policy. A library that needs them asks for its own item.
- **The patron's account warns on the same day as the desk** (item 13): Koha's portal counts like its terminal, one day later, so that on one day the staff see the warning and the patron does not.
- **The patron's language** is not in the notice, as in the other notices.
- **Phone calls** (`phone`, `itiva`) do not exist in Elzevir ([message preferences](message-preferences.md), item 2).
- **The letter's own text does not come from Koha** (item 9), as the text of no circulation letter does ([cutover](../migration/koha-cutover.md), item 9d): the library writes it on the notices screen.

- **The list** (items 17 to 22): Koha has no screen for it, only a guided report the library writes.

## 5. Parity

Rules read in Koha's source and its test `t/db_dependent/Koha/Patrons.t` (`search_upcoming_membership_expires`, whose cases are edge cases 1 and 4). Exit class N2: `crates/elzevir-domain/src/expiry_notice.rs`, `crates/elzevir-store/tests/expiry_notices.rs` and `crates/elzevir/tests/expiry_notices_page.rs`.

The warning (items 11 to 14) closes at N3: 28 cases recorded on Koha 26.05.06 by `tools/koha-parity/enrolment_departure.pl` in `crates/elzevir/tests/data/koha-enrolment-departure-oracle.tsv`, four values of the preference by seven distances to the last day, for the desk and for the terminal, compared by `crates/elzevir/tests/enrolment_choices.rs`.

The list (items 17 to 22) closes at N2, awaiting N4: `crates/elzevir-store/tests/enrolments_ending.rs` and `crates/elzevir/tests/enrolments_ending_page.rs`.
