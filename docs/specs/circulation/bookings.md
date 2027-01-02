# Booking an item for given days

> Status: evolution card `H-01b`, under [ADR 0042](../../adr/0042-recall-and-booking-beside-the-hold-queue.md), in parts: the recorded scenarios, the rules, the booking, and what it does to loans, renewals and holds; then the calendar, the messages, the OPAC, the API and the switch from Koha. Booking by the hour (section 7a) came after them. Based on Koha 26.05.06.

A class needs the projector on the 15th, a patron wants the travel guide for the week of the trip. A hold does not serve them: it has a place in a queue and no date. A booking keeps a copy for a patron between two days.

## 1. The module and its rules

1. Bookings are a module, `bookings`, **off in a new library**. With it off no page, permission, rule or message of it appears, and no loan, renewal or hold reads a booking.
2. **What may be booked.** A circulation policy says whether its Items are for booking, no at first, and an Item may say otherwise for itself (Koha: `itemtypes.bookable` and `items.bookable`). Who sets the circulation policy says both, on a page of the bookings (`/equipe/circulacao/agendamentos/materiais`). An Item that is lost, withdrawn, not for loan or kept damaged is not for booking while it is so.
3. **Two kinds of rule**, with the days an Item needs to be made ready: `bookings_lead_period`, before a booking, and `bookings_trail_period`, after it. They are read at the home branch of the Item, for its policy. Koha reads the first, at the desk, only from the rule for all branches ([DEV-0105](../../known-deviations.md)).

## 2. A booking

4. It has the patron, the title, the first and the last day, the pickup branch, the Item it has now, and whether the patron asked for that Item or for any copy. Its bounds are moments, the beginning of the first day and 23:59 of the last, so a booking by the hour (section 7a) needs no second table.
5. **It is open** until it is collected, cancelled, or not collected by the end of its last day, when the daily run closes it. Koha leaves that one open for ever.
6. **Two bookings of an Item never meet**, the ends included: with one through the 9th, the next begins on the 10th at the earliest. The days of preparation of both stand between them, those after the first and then those before the second. A booking does not begin on a day an Item is still on loan.
7. **Refused**, in this order: it ends before it begins; its first day is over; nothing of the title is for booking; no copy is free. The last says from which day as many days are free. Koha accepts the first two from its API ([DEV-0105](../../known-deviations.md)).
8. **Any copy** gets one at once: of those free, the one free for longest afterwards, so that the others stay for whoever needs few days (Koha: `_select_optimal_item`).
9. **The copy changes by itself.** A booking of any copy whose Item is lost, withdrawn, late from its loan, or no longer for booking gets another that is free, at the act that took it away and at the daily run. With none free, or for one given Item, the booking stays open and goes to the list of those **without a copy**. Koha keeps the Item, whatever happens to it.
9a. **An Item with a booking is not deleted**, nor one of a title with a booking without a copy: the booking is cancelled or changed first. An Item that moves to another title takes its bookings along, and so does a title joined to another. An Item that comes back from the bin is for booking as its policy says, whatever was chosen for it alone.
10. **Changing** the days, the branch or the Item is checked as a new booking is, without itself in the way; one that already began may keep its first day. **Cancelling** may give a reason, from the reasons of the holds.

## 3. Loans, renewals and holds

11. **A checkout to somebody else** asks when the loan would reach the days of preparation of a booking, and says the last day the loan may have: "lend until the 13th" does so with one key. Without a day left to offer, or to lend for longer, the desk exception is needed.
12. **A booking that already began** refuses the checkout to anybody else. The desk exception passes it.
13. **No checkout cancels a booking.** One that passed goes on as in item 9. In Koha a checkout somebody confirms cancels it ([DEV-0104](../../known-deviations.md)).
14. **The patron's own booking** is collected by the checkout, which closes it and keeps it with the loan; the loan is due at the end of the booking, whatever its rule says, unless the desk chose the date (Koha: `circulation.pl`). A checkout undone opens it again. Before its first day the desk asks first.
15. **A renewal** into a booking of somebody else is refused, with its date (Koha: `booked`): at the desk, on the OPAC, through the API, at a terminal and by the daily run. One's own does not stop it.
16. **A hold** of somebody else is not filled by an Item whose booking, with its days of preparation, begins by the last day the hold would wait on the shelf. The order of the queue does not change: the Item serves nobody then, and another copy may. After that day the hold is filled, and the checkout offers the shorter loan of item 11. The list of what to pull leaves the Item out only when no hold of the title may have it. With no booking in the library, every recorded scenario of holds reads as before.
17. **At the check-in** of an Item whose booking begins today or whose days of preparation have begun, the desk is told to set it aside, for which day and at which branch, never for whom before it opens the booking.

## 4. The desk

18. **Bookings** (`/equipe/circulacao/agendamentos`), under Circulation: those that begin in the next seven days at the branch, first the ones without a copy; filters by days, branch and state. Koha's list is `circ/pendingbookings.pl`.
19. **From the title**: who may manage bookings has "Book" on the record of a title with something for booking, and the list of its open bookings by copy. A **calendar** shows each copy, fourteen days at a time from today: free, booked, on loan or not for booking. The days of preparation are not drawn, since they depend on where the copy is picked up; the booking counts them.
20. **From the patron**: their open bookings, with the holds.
21. **Permission** `manage_bookings` (Koha: `circulate.manage_bookings`). The migration to this version gives it to nobody: the module is off. The switch from Koha reads Koha's own permission.
22. **History.** `bookings.make`, `bookings.change`, `bookings.cancel` and `bookings.close` show in the History of the title, the Item and the patron.

## 5. Personal data

23. The calendar and the refusals say that days are taken, never by whom, unless the operator may see patrons.
24. A booking that ended follows the retention of returned loans ([LGPD](lgpd.md)): it loses its patron when a loan of that day would. The lines of the log lose them too, once they have no open booking of the title. A closed account has its bookings cancelled.

## 6. Messages

25. The patron is told by e-mail when a booking is **made**, when its days or its pickup branch **change**, and when it is **cancelled**, with the title, the days, the branch and, when one was given, the reason. These are Koha's letters `BOOKING_CONFIRMATION`, `BOOKING_MODIFICATION` and `BOOKING_CANCELLATION`. Changing only the copy tells nobody: Koha would write, but nothing the patron needs to know changed. A patron who cancels their own booking also gets the message, as proof.
26. It goes from the pickup branch, in the patron's language, and its text is changed with the others in [notices](notices.md), where it is offered while the module is on. A patron without an address has it kept as not sent, so that the library sees it. The switch from Koha brings the texts the library changed.
27. A message names no other patron. What it says is kept with it (`notice_bookings`) and leaves with it.

## 7. The patron, in the OPAC and the API

28. `/conta/agendamentos`, from the account, while the module is on: their open bookings, by the first day, each with a button that cancels it. Koha's OPAC shows no booking and lets nobody make one; here the patron sees and cancels, and booking stays at the desk.
29. `GET /api/v1/patron/bookings` and `DELETE /api/v1/patron/bookings/{id}` ([api.md](../opac/api.md), item 16e) do the same. A booking of somebody else answers as one that does not exist.

## 7a. By the hour

30. **What is lent by the hour is booked by the hour**, such as a room, a laptop or a game for the afternoon: the form has two times beside the two days, for an Item that the loan rules lend by the hour to some patron. With both times empty the booking is for whole days. A time asked of an Item lent by the day is refused, and "any copy" chooses among those lent by the hour. Koha books whole days alone.
31. **The time a booking ends is not part of it**: after one from 10:00 to 12:00, the next may begin at 12:00. It may go from one day to another. The days of preparation (item 3) count here too, as whole days, so an Item booked several times a day needs rules that give none.
32. **Refused** when its last hour is over, in place of its first day (item 7). What the refusal offers is the first hour from which as much time is free.
33. **Loans.** A loan that would reach the booking is offered until the minute before it, and the checkout of the booking itself is due at its last minute, 11:59 in the example. An Item whose loan is due today is for booking today, after that time; one already late is not before tomorrow.
34. **Not collected**, it stays open until the daily run, as the others do, but once it is over it stops no loan and is not announced at the desk.
35. The lists, the calendar, the messages, the account and the API say the times, and a day with some hours taken shows which. A booking of whole days reads as before.

The switch from Koha is in [koha-circulation.md](../migration/koha-circulation.md), items 30 to 34.

## 8. Proof

`crates/elzevir-domain/tests/data/koha-bookings-oracle.tsv`, recorded on the oracle (Koha 26.05.06, 2026-12-31) by `tools/koha-parity/bookings.pl` inside a transaction it undoes: whether two bookings, or a booking and a loan, may stand together; which copy "any copy" takes; what a checkout asks or refuses; what becomes of the booking after it; and the renewal.

## 9. Out of scope

- Preparation in hours between two bookings, and bookings that follow the opening hours of the branch.
- A booking that repeats every week. Koha has none.

## 10. Origin in Koha

`Koha/Booking.pm`, `Koha/Bookings.pm`, `Koha/Item.pm` (`check_booking`, `find_booking`), `Koha/Biblio.pm` (`check_booking`, `bookable_items`), `C4/Circulation.pm` (`CanBookBeIssued`, `AddIssue`, `CanBookBeRenewed`), `circ/pendingbookings.pl`, `place_booking.js`, `t/db_dependent/Koha/Booking.t`, `t/db_dependent/Koha/Bookings.t`.
