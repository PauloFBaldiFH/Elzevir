# Self-service in the browser

> Status: v1, evolution roadmap item `H-02` ([doc 03](../../architecture/03-reconstruction-strategy.md)): the stations, and borrowing on the patron's own device. Study: [Koha modules left out of the roadmap](../../architecture/koha-modules-study.md), section 10. Based on: [SIP2](sip2.md), [checkout](checkout.md), [check-in](check-in.md), [renewal](renewal.md) and [module switch](../operations/modules.md). Based on Koha 26.05.06.

A small library cannot buy a self-check terminal, and an old computer with a barcode reader serves as one. Here that computer is a **station**: the patron identifies, reads the books and takes them, or gives them back, without the desk.

## 1. Behavior

### The station

1. **The module `self_service`** is off in every library. With it off, no address below exists.
2. **A station is a device the library authorizes**, under Administration > Self-service stations, with the permission of the self-check terminals. It has a name, a branch, and what it does. Nobody signs in at it with a staff account, and no password stays in it: in Koha the kiosk stays signed in as a staff member.
3. **Authorizing.** Adding a station, or asking for a new code for one, shows a code of eight characters once. It is typed on the computer, at `/autoatendimento`, within 15 minutes, and works once. That browser is then the station, until the library takes the authorization away or asks for another code. Only a hash of the code and of what the browser keeps is stored. Ten wrong codes in 15 minutes from one address stop that address from trying for as long.
4. **What it does**, by station:

   | Choice | Koha | At first |
   |---|---|---|
   | Lends and renews | `WebBasedSelfCheck` | yes |
   | Takes books back | `SelfCheckInModule`, `SCOAllowCheckin` | no |
   | How the patron identifies: card and password, or card alone | `SelfCheckoutByLogin` | card and password |
   | Shows the loans the patron already has | `SCOLoadCheckoutsByDefault` | only when asked |
   | Shows the holds of the patron | `SCOLoadHoldsByDefault` | only when asked |
   | Renews for who owes more than the limit of the renewals | `FineNoRenewalsBlockSelfCheckRenew` | yes |
   | The categories whose patrons read several books in one go | `SCOBatchCheckoutsValidCategories` | none |
   | Seconds without use until it clears, from 15 to 600 | `SelfCheckTimeout`, `SelfCheckInTimeout` | 60 |
   | On, or off for a while | | on |

   With the card alone, whoever finds a card borrows with it, and the page of the station says so beside the choice.
5. **What a station may do is closed**: lend, renew and take back, at its own branch. It opens no other page of the staff, and the writer checks again, for each act, that the station is on and does that.

### The visit

6. **The first screen** has what the station does, in large type, with one field ready for the card, or for the book when it only takes books back. Every screen works with the keyboard and the reader alone, and no page is kept by the browser.
7. **Identifying.** A card nobody has and a wrong password give one same answer. Wrong passwords count for the same limit as on the patron's account in the OPAC ([patron account](../opac/patron-account.md)). A patron whose enrolment ended, who has a restriction or who owes gets in, sees their loans, and is told why when a book is refused.
8. **Lending.** One book at a time, by its barcode. The rules are those of a self-check terminal ([SIP2](sip2.md), items 21 to 26), with the same choices of the library. **What asks somebody of the staff to confirm is never confirmed by itself**: it is refused, with the reason and "take it to the desk". Two things only inform, and the loan goes on, telling them: the time is shorter because many want the title, and the patron had it before. A refusal never names another patron. Each book lent goes to the list of the visit, with its due day and hour.
8a. **Several books in one go.** A patron of a category the station lets do it may also read up to 50 barcodes into one larger field and borrow them together. Each is decided as in item 8, in the order read, and one that is refused stops none of the others; the screen has a line for each, with its barcode when it was not lent. Those that cost something are not lent until the patron says "yes" to what they cost together. A barcode read twice counts once. The fee of one book is a debt from then on: where any debt stops a loan, the next one goes to the desk, as in Koha.
9. **A fee.** When lending costs, the screen says how much and asks; only a "yes" lends.
10. **A book the patron already has** is offered to be renewed or, where the station takes books back, given back. Reading it twice in a row changes nothing and says until when it is lent.
11. **The loans**, when asked for or always (item 4): each with its due day, late or not, and "Renew" where a renewal at a terminal would be done ([renewal](renewal.md)). What the patron owes does not stop it, as in Koha, unless the station says so (item 4); every other reason does.
11a. **The holds**, when asked for or always (item 4): the title, where it is picked up, and where it stands, as on the patron's account. One that waits for them stands out. Nothing is changed here.
12. **Giving back** asks nobody to identify. The answer is the title and "returned", or that it goes to the staff: one that waits for a hold, goes to another branch, or has parts to check where the library checks them. It never says who had it nor who waits for it. What it owes for being late is on the patron's account, and the screen does not tell.
13. **Ending.** "Finish" clears the screen and shows how many books were lent. With no use for the seconds of item 4 the same happens by itself, with a warning in the last 15. The visit lives only in the server's memory and in that browser: a server that restarts ends it, and no loan is lost.
14. **The slip.** At the end the patron may print what was lent in the visit: titles, due days and the name of the library, without the patron's name.

### For the library

15. **History.** Each loan, renewal and return keeps the station that made it, and the History of the Item says its name in place of a person's. A change of a station shows in the History of the stations.
16. **The list of the stations** shows, for each, whether a browser is authorized, since when, and when it was last used.
17. **From Koha.** The choice of item 19 comes from `OpacTrustedCheckout`, and turns the module on. The switch brings no station: Koha has none, only a staff account and addresses. When `WebBasedSelfCheck` or `SelfCheckInModule` was on, the report of the switch says to authorize a station, in place of the preference.

### On the patron's own device

18. **Borrowing by themselves.** Where the library lets it (item 19), a patron signed in to their account finds "Borrow a book here": one field for the barcode, typed or read, with the book in their hands. The answers are those of items 8 to 10, and the questions, too. A book that is already theirs leads to the account, which renews. No password is asked again.
19. **The choice** is `circulation.self_service.own_device_loans` ([policy choices](../operations/policy-choices.md), item 162), off in every library: no; yes, with the loan made at the branch where the Item is; or yes, at the patron's branch, which is what Koha does. The branch decides the rules when the network takes them from the desk, and where the loan is counted. Nothing checks that the patron is inside the library, and the page of the choice says so.
20. **What Koha lets the patron confirm** and a station does not, a device does not either by default: who owes more than the limit goes to the desk (DEV-0113). With the choice `circulation.self_service.own_device_with_debt` on, the page tells the debt, with what the loan costs when it costs something, and lends once the patron says "yes", as in Koha. A "yes" sent while the choice is off lends nothing. Where the library does not let the desk go over a debt (`circulation.desk_blocks.allow_fine_override`), nobody confirms it here. A station never asks it.
21. **History.** The loan shows in the History of the Item and of the patron as made on the patron's own device.

## 2. Origin in Koha

- `opac/sco/sco-main.pl`, `opac/sci/sci-main.pl` and `opac/sco/printslip.pl`. `SelfCheckAllowByIPRanges` has no counterpart: the station is authorized, not its address. 
- `Koha::REST::V1::Checkouts::add` and `_check_availability` on the public side, for items 18 to 20.

## 3. Parity

The due date, the fine and the refusals are those of a checkout at a terminal, already proven by the SIP2 scenarios. What Koha lends on the patron's own device, at which branch and until when, is recorded by `tools/koha-parity/trusted_checkout.pl` in `crates/elzevir-store/tests/data/koha-trusted-checkout-oracle.tsv`. The rest is of the interface.

## 4. Edge cases

1. The station is turned off, or its authorization taken away, in the middle of a visit: the next act is refused and the screen asks for a code.
2. Two browsers with the same code: the first one is the station; the code is spent.
3. The branch of the station closes, or is merged: the station follows the branch.
4. The "Back" key after "Finish": the page is not kept, and the visit is over.
5. The module goes off with somebody in front of a station: the address gives 404.
6. The library takes the choice of item 19 away with somebody on the page: the next book gets 404 and is not lent.
7. A category chosen for item 8a is deleted: it leaves the stations with it.

## 5. Out of scope

- Changing or cancelling a hold at a station, and reading the barcode with the camera of the patron's phone.
- Paying at the station, the patron's photo, and CSS and scripts of the library in these pages (`SCOUserCSS`, `SCOUserJS`, `SelfCheckInUserCSS`, `SelfCheckInUserJS`): no code of the library runs in a page.
