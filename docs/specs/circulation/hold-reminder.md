# The reminder of a hold waiting for pickup (v0)

> Status: v0, item `W2-25`, PR 2 of the [evolution roadmap](../../architecture/03-reconstruction-strategy.md#evolution-roadmap-v75-audit). Based on: [holds](holds.md), [notices](notices.md), [message preferences](message-preferences.md), [the notice that an enrolment is about to end](expiry-notices.md) and [policy choices](../operations/policy-choices.md). Based on Koha 26.05.06.

A patron is told when a hold starts waiting. Some days before the last day for pickup the library can remind the patrons who have not come yet. The library chooses how many days before; a patron chooses to get the reminder or not.

## 1. Behavior

1. **The choice.** `circulation.hold_notices.hold_reminder_days`, a whole number in the group "Holds and loan period" of the [choice registry](../operations/policy-choices.md): how many days before the last day for pickup the reminder goes. Zero, the default, sends none. Koha has no preference for it: the days are a parameter of the cron job (`holds_reminder.pl -days`), and a new Koha runs no such job.
2. **The message.** "A hold is still waiting for you" is the tenth message of the [message preferences](message-preferences.md) (Koha: `Hold_Reminder`): by e-mail, to the phone or both, with no digest and no days of its own. Nobody has it until the patron, the staff or the category's preference asks for it, as in a new Koha. The box shows on the three screens of the preferences only while the choice is not zero; a form saved without the box keeps what is stored.
3. **The daily run.** `circ.queue_hold_reminders`, which the server attempts every hour with the other notices, runs once a day, and only while the choice is not zero. It looks at the holds waiting for pickup (`found` is `W`) whose last day is exactly that many days after today, in the library time zone. The last day is read as stored: a day changed by the staff ([holds](holds.md), item 34) counts as changed, and a hold with no last day, as some brought from Koha are, gets no reminder. A closed day changes nothing, as in [holds](holds.md), item 26. A hold that cannot be read is left out and told ([automatic tasks](../operations/tasks.md), item 6a).
4. **A day the server was off.** The run also looks at the days since its last run, up to seven, but never at a last day before today: a hold past its last day is to collect, not to remind of. The first run looks at one day only.
5. **One reminder for the holds of a patron.** The holds of one patron waiting at one branch with the same last day go in one notice, which lists them (Koha: one notice per patron and branch).
6. **Where it goes.** From the pickup branch, one notice for each transport of the preference. A transport the patron cannot get is replaced by one printed notice, however many are replaced (Koha: `Koha::Patron::queue_notice`), as the notice of a hold. An anonymized patron has no holds.
7. **The text** is one of the texts the library can change ([notices](notices.md), items 34 to 37), `HOLD_REMINDER`, with `{name}`, `{library}`, `{items}` and `{date}`, the last day. It has a short text for the phone, and the preview (items 51 to 55 there).
8. **It never tells what is no longer true.** Between the queue and the sending the patron may pick the hold up or cancel it, or the staff may change the last day. The sender takes only the holds of the reminder that still wait with the day it tells; a reminder with none is not sent. The hourly run takes away the reminders left with no such hold, and those not sent by the end of the last day they tell, before it queues others. A hold whose day changed is reminded again when its new day comes.
9. **Sending again** a reminder with no such hold is refused, with the reason ([notices](notices.md), item 46).
10. **The impact preview** of the choice says, for the number typed: how many holds have their last day on that day, how many patrons they are of, and how many of those the run would tell.
11. **The switch from Koha** brings the preference of each patron and category (`Hold_Reminder`). The days are not in Koha's database, so the choice starts at zero.
12. **History.** The change of the choice and of a preference show in the History of each; the run is logged with how many reminders it queued and how many it took away, and shows with the other daily runs on the notice center.

## 2. Edge cases

1. Choice at 2; holds whose last day is in 1, 2 and 3 days: one reminder, for the one of 2 days.
2. The run twice on the same day: the second queues nothing.
3. The server off for three days, choice at 2: the next run reminds of the last days from today to 2 days from now, and not of yesterday's.
4. Two holds of one patron at one branch with the same last day: one reminder with both. At two branches, or with different days: one for each.
5. Last day changed from the 24th to the 28th before the sending: the reminder of the 24th is not sent, and one goes for the 28th when its day comes.
6. Hold picked up or cancelled before the sending, or its last day over with the reminder still queued: not sent. One of two holds of the reminder picked up: it goes with the other.
7. A patron with the message by e-mail and to the phone, with neither address nor number: one printed reminder.
8. A patron without the message: nothing, and the impact preview counts the patron as not told.
9. A hold with no last day: nothing.
10. Last day changed, after the day's run, to the very day that run looked at: no reminder, since the next run looks at the day after. The staff can notify the patron again from the list of waiting holds ([holds](holds.md), item 33).
11. A hold set aside today whose last day is closer than the choice: no reminder, since the patron has just been told.

## 3. Origin in Koha

- `misc/cronjobs/holds/holds_reminder.pl`; `Koha::Patron::queue_notice`; the message `Hold_Reminder` (`sample_notices_message_attributes.sql`) and the letter `HOLD_REMINDER` of the module `reserves`.

## 4. Deviations and choices

- **Days before the last day, not days waiting.** Koha counts from the day the hold started waiting (`-days`, by default every waiting hold on every run; `-triggered` for exactly that many). Counting back from the last day tells the patron what matters, how long is left, and stays right when the staff change the day. A library that ran Koha's job with `-days 3` and a pickup period of 7 days chooses 4.
- **The days are a choice of the library**, with an impact preview, in place of an option of a crontab.
- **No filters by library, calendar or transport** (`-library`, `-holidays`, `-mtt`): options of a crontab. The transport is the patron's preference.
- **The preference decides.** Koha's job also reads it, unless `-mtt` forces a transport.
- **The letter's own text does not come from Koha**, as the text of no circulation letter does ([cutover](../migration/koha-cutover.md), item 9d).

## 5. Parity

Rules read in Koha's source; no recorded scenario, since when the reminder goes is a deviation (section 4). Exit class N2: `crates/elzevir-domain/src/hold_reminder.rs`, `crates/elzevir-store/tests/hold_reminders.rs` and `crates/elzevir/tests/hold_reminders_page.rs`.
