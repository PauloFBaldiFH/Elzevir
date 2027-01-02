# Home delivery

> Status: v0, evolution roadmap item `W7-12` ([doc 03](../../architecture/03-reconstruction-strategy.md)). Based on Koha 26.05.06. Base: [patrons](patrons.md), [LGPD](lgpd.md), [modules](../operations/modules.md).

Some patrons cannot come to the library, and somebody takes the books to them. The library keeps when they like to be visited and what they like to read, who chooses the books, who takes them, and the visits ahead. Who gets books at home often does because of their health, and the system never needs to know why: there is no place to write it, the patron agrees first, few people see it, and it goes by itself after a while (Paulo, 2027-01-01).

## 1. Behavior

1. **A module.** `home_delivery`, off in every library. Off, no page, no search result, and no patron page says anything of it. It is not switched off while somebody is in the service.
2. **One permission**, `home_delivery`, sees and keeps all of it. Who edits patrons does not have it, and who does not have it is not told that a patron is in the service: not on the patron's page, not in their History, not in a refusal. It is granted by hand, knowingly, as anonymizing is.

### In the service

3. **Joining.** On `/equipe/leitores/{id}/entrega-em-casa`, reached from the patron's page: the preferred day of the week, or any; how often, every one to 52 weeks, or only when the patron asks; and, when the patron tells them, the kinds of material, subjects and authors they like, and a note for whoever goes there, each of up to 1,000 characters. The page says, above the note, not to write why the patron is visited at home.
4. **The patron agrees.** Joining needs the box "The patron agreed that the library keeps this", with what is kept and for how long beside it. The day is kept. Without it nothing is saved.
5. **Until when.** An agreement is worth a number of months the library chooses, `circulation.home_delivery.consent_months`, 12 at first ([policy choices](../operations/policy-choices.md)). The page says the day it ends. "The patron agreed again" starts it again from today. Changing the other fields does not.
6. **Leaving.** "End the service" erases what items 3 to 5 keep and every visit of the patron, at once and for good. The patron's record is not touched.
7. **The end comes by itself.** When the day of item 5 passes, the daily run of the retention ([LGPD](lgpd.md), item 15) does what item 6 does. The list of item 13 shows, 30 days before, whose agreement is ending.

### Who helps

8. **Helpers** are patrons of the library, volunteers or not, who choose the books, take them, or both. They are added by card number on `/equipe/circulacao/entrega-em-casa/ajudantes`, and removed there. Being a helper says nothing of the person but that, and only who has the permission sees it. Removing one leaves the visits ahead without that person, and the answer says how many.

### Visits

9. **A visit** of a patron in the service has a day, a part of it (morning, afternoon or evening), and, when already known, who chooses and who takes, each a helper who does that. One patron has one visit for each part of a day. It is changed and removed on the patron's page.
10. **The next day.** The form of a new visit starts with the next day that fits: the preferred day, the weeks of item 3 after the last visit, from tomorrow on.
11. **A past day** is accepted, for a visit that was made without being written down, up to the number of days of item 12.
12. **Past visits go.** The library chooses for how many days a past visit is kept, `circulation.home_delivery.past_visit_days`, 30 at first. The daily run erases the older ones.
13. **The list**, on `/equipe/circulacao/entrega-em-casa`: the visits of a period, of today and the six days after it at first, by day and part of the day, each with the patron, the address, the phone, who chooses and who takes; of one helper only, when chosen. Then who is in the service and has no visit ahead (but who is visited only when they ask), and whose agreement is ending or is still to be asked. It is a page that prints.
14. The module lends nothing. The books are lent to the patron at the desk as always, by the rules of the library.

### Privacy

15. **The copy** of the patron's data has `home_delivery`, `home_delivery_visits` and `home_delivery_helper` ([LGPD](lgpd.md), item 9), because it is theirs; whoever prepares copies sees it there. Anonymizing or deleting the patron erases all of it, and takes them off the visits where they were the helper. Merging two records keeps the service of the record that stays, or brings the other's when it has none; the visits that do not repeat come along.
16. **The audit log** never has the texts of item 3. What was done shows in a History of its own, with the permission of item 2, and not in the patron's. When the service ends (items 6, 7 and 15), the lines stay and no longer say whose it was.
17. Reports do not offer these tables, and the assistant does not read them.

### The switch from Koha

18. `housebound_profile`, `housebound_role` and `housebound_visit` come, the patrons by their record there. The frequency `EW` is every week; any other, which is a text of that library, is "only when the patron asks", and the report counts them. `referral`, how the patron came to the service, stays in Koha, and the report says so.
19. Koha does not ask whether the patron agreed. Who comes from there is in the service **with the agreement still to be asked**, and the list says so. Until somebody marks it, no visit is added. After 90 days without it, the daily run ends the service as in item 7.
20. Koha shows all this to whoever edits patrons. The switch gives the permission to who has every permission there, and to nobody else; the report says to give it by hand.

## 2. Origin in Koha

- `members/housebound.pl`, `Koha::Patron::HouseboundProfile`, `HouseboundVisit` and `HouseboundRole`; the preference `HouseboundModule` is the switch of the module.
- Koha keeps the free text `referral`, shows all of it to `borrowers.edit_borrowers`, keeps it with no end, and asks for no agreement. None of these comes, by decision of Paulo (2027-01-01).
- Koha writes the frequency as an authorised value of the library. Here it is a number of weeks, which is what lets the next day be told (item 10).
- Koha has no list of the visits of everybody. Item 13 is new.

## 3. Proof

No parity area: no due date, fine or hold depends on it. The rules are proven by the tests of the domain and of the store, and the pages by `crates/elzevir/tests/home_delivery_pages/`.

## 4. Edge cases

- A patron whose enrolment ended stays in the service; the list marks it.
- A helper who is anonymized or deleted leaves the visits, as in item 8.
- A weekly visit whose last one is long past starts again from tomorrow on, and not from the past.
- The library lowers the months: the agreements in force keep the day they were told. The new number is for the next ones.

## 5. Out of scope

- What the patron has read is in the reading history of their record, when they agreed to keep one, with its own rules. This page does not repeat it.
- Routes on a map, and messages to the patron or to the helper about a visit.
