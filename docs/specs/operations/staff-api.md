# System accounts and the staff API

> Status: approved by Paulo on 2026-12-31. Card `U-04` of [doc 03](../../architecture/03-reconstruction-strategy.md), roadmap work `T-DOC-09`. Part 1 of section 9 is implemented: the module, the accounts with their keys, the token, the record of the calls and the screen; the addresses of sections 4 and 6 (item 32) are not there yet. It extends the [REST API](../opac/api.md), whose items 1 to 4 (address, contract, errors, dates and money) hold here too. Reference: Koha 26.05.06, `Koha/REST/V1/Auth.pm`, `Koha/REST/V1/OAuth.pm`, `api/v1/swagger/paths/patrons.yaml` and `holds.yaml`, and the table `api_keys`.

Another system of the institution works with the library without a person at a screen: the academic system registers who enrolled, a portal shows whether a book is in, an app places a hold for a student. It does so with an account of its own, which reaches only what the library gave it, and every call is on record.

## 1. The system account

1. **What it is.** A staff account of another kind, for a program. It follows a profile and has a reach of branches like any other ([staff profiles](staff-profiles.md), items 3 and 42a), and may have "see patrons of other branches" (item 42b there). The rules of permission, reach and sight are the same functions, not copies.
2. **What it is not.** It has no password and no session. It does not open the staff interface, a self-check terminal, or a report by address, whose keys stay as they are. The other way round, a session of the staff interface does not open the staff API.
3. **Creating it.** On a page of its own in Administration, "Accounts of other systems", by whoever manages the staff accounts: a name, what it is for, who answers for it at the institution, its profile and its reach. A reach is asked: "every branch" is chosen, never assumed. The guard of the **system** permission holds (staff profiles, item 48a), and whoever works at some branches only creates and changes one within those branches and the permissions it has itself (item 48b).
4. **Never for a program.** Whatever the profile says, the staff API has no address for: merging, anonymizing or deleting a patron; staff accounts and profiles; the library's rules and choices; money; reading history. The page of the account shows which permissions of its profile have an effect here.
5. **Disabling it** stops the next call. It is never deleted, because the History names it.

## 2. Keys and tokens

6. **Keys.** A key is an identifier and a secret of 256 random bits. The secret is shown once and only its SHA-256 is kept. An account has up to 2 keys in force, so that one is changed without stopping the other system. A key is valid for 90 days, 1 year (the start) or 2 years, and the notice center warns 30 days before it ends.
7. **Token.** `POST /api/v1/staff/tokens` with `grant_type=client_credentials`, and the key by `Authorization: Basic` or in the form, as in RFC 6749. The answer is `{"access_token", "token_type": "Bearer", "expires_in": 3600}`. The token lasts one hour, is kept in memory only, and ends with its key, its account, or a restart. The addresses below take only the token. Koha works in the same way, so a program written for it changes addresses and not its way of signing in.
8. **Refused keys** wait as a refused sign-in does (staff profiles, items 21 to 25), and the answer does not say whether the identifier exists.
9. **From where.** An account may be limited to a list of network addresses. The address is that of the connection, and forwarding headers are not believed, except from a proxy that the library named ([addresses](access-addresses.md), §9). Behind another tunnel or proxy every call has the same address, and the screen says that the list then protects nothing.
6. **Keys.** A key is an identifier and a secret of 256 random bits. The secret is shown once and only its SHA-256 is kept. An account has up to 2 keys in force, so that one is changed without stopping the other system. A key is valid for 90 days, 1 year (the start) or 2 years, and in the last 30 days its account warns on the list and on its page, and so does the page of the server's health ([system health](system-health.md)), which the hub counts among what is pending. The notice center is of the notices to patrons, so it says nothing.
7. **Token.** `POST /api/v1/staff/tokens` with `grant_type=client_credentials`, and the key by `Authorization: Basic` or in the form, as in RFC 6749. The answer is `{"access_token", "token_type": "Bearer", "expires_in": 3600}`. The token lasts one hour, is kept in memory only, and ends with its key, its account, or a restart. The addresses below take only the token. Koha works in the same way, so a program written for it changes addresses and not its way of signing in. A key has up to 20 tokens at once, and one more takes the place of the oldest. `GET /api/v1/staff/account` answers with the name, the permissions and the branches of the account, to try a key with, and `GET /api/v1/staff/openapi.json` is the contract.
8. **Refused keys** wait as a refused sign-in does (staff profiles, items 21 to 25), and the answer does not say whether the identifier exists. They are counted apart from the refused passwords, so a wrong key never makes a person wait, with the same number the library chose. A wrong secret for a key that exists is on record at the account, whose page shows it.
9. **From where.** An account may be limited to a list of network addresses. The address is that of the connection, and forwarding headers are not believed. Behind a tunnel or a proxy every call has the same address, and the screen says that the list then protects nothing. A call from another address is answered `forbidden` with `reason: address`, and an account has up to 20 of them.
10. **Encrypted.** The page shows the address the other system uses. When the public address is not `https`, it warns that the key would travel in the open.

## 3. Rules of every call

11. **The same rules as the desk.** A write goes through the same command and the same writer as the screen. The API decides nothing by itself.
12. **Out of reach is absent.** A patron the account does not see is answered as `not_found`, like one that does not exist.
13. **Refusals** use the codes of the API: `unauthorized` (401), `forbidden` (403) with `permission`, the one that is missing, and `refused` (409) with `reason` and, when one choice or one circulation rule of the library decided, `rule` with its key.
14. **Two writers.** What can be changed comes with `ETag`. A change sends it back in `If-Match`. Without it the answer is 428 with `if_match`, and with an old one 412 with `changed`, and nothing is written.
15. **Repeating safely.** Each `POST` that creates something takes an `Idempotency-Key`. The same key from the same account within 24 hours gives the first answer again and creates nothing. The same key with other content is refused. The key is kept in the transaction of the write, so a fall in between leaves both or neither. The answer says the number, the card and the end of the enrolment, and nothing else of the person. A refused request wrote nothing, so it may be sent again with its key. `POST /patrons/{id}/enrolment` takes the key too, because renewing twice is two periods; without the header the answer is 400 with `idempotency_key`.
16. **The desk comes first.** An account has up to 4 calls at a time and 300 a minute. Above that the answer is `busy` (429) with `Retry-After`. The calls turned away so are not written one by one, which would be the load the limit avoids: the next call on record says how many came before it. What systems write enters the writer's queue one at a time, whichever the system, so a desk waits behind at most one such write, and not behind all that were asked for at the same moment. Both are confirmed by a measure with eight desks at work and ten systems at their limit ([T-MED-01](../../performance/t-med-01-writer-queue.md)).
17. **Lists** have `total`, `page` and `has_next`, up to 100 to a page.
18. Answers with data of a person carry `Cache-Control: no-store`. A search for a person goes in the body, never in the address, because addresses stay in logs.

## 4. First addresses

All start with `/api/v1/staff`. The names of the permissions are those of staff profiles, item 41.

### Patrons

| Call | What it does | Permission |
|---|---|---|
| `POST /patrons/lookup` | Finds one by card number, external identifier or ID number, compared whole | see patrons |
| `GET /patrons` | A page of patrons by branch, category and end of enrolment, only with number, card, external identifier, branch, category and end | see patrons |
| `GET /patrons/{id}` | One record | see patrons |
| `POST /patrons` | Registers | register and edit patrons |
| `PATCH /patrons/{id}` | Changes only the fields sent | register and edit patrons |
| `POST /patrons/{id}/enrolment` | Renews the enrolment, by the category or to a date | register and edit patrons |

19. **What a record gives.** Name, card number, external identifier, branch, category, end of the enrolment, contacts, additional fields, whether there are restrictions, and what is owed in all. The ID number comes masked, as on the screen. While the library hides contacts from the staff ([patrons](../circulation/patrons.md), item 8a), they do not come either, and the answer says they are hidden.
20. **What it never gives.** The password or its hash, the ID number whole, the note of the staff, the reading history, and who opened the record. A field of sensitive data that has a value comes with `covered` true and no value, whatever the permissions of the account: only a person at the desk sees it ([additional fields](../circulation/patron-attributes.md), item 28). The password can be neither read nor set.
21. **Registering** asks for the same fields and refuses the same things as the form: a number somebody has, a missing field the library requires, a category that is not for that age. A possible duplicate is refused with `possible_duplicate` and the numbers of the ones in sight. Sending `accept_duplicate` with a reason registers anyway, and the reason stays in the History.

    a. **How the fields are sent.** By the names that a record gives. The branch and the category go by number or by name, never both, and an additional field by its name. In a change, what is not sent stays, and `null` empties a field that may be empty; the values sent of an additional field take the place of all it had. A field that the API does not know is `bad_request`, so that a misspelt one is not lost in silence. The date of birth is written and never given back. The note of the staff cannot be written: a library that requires it registers at the desk.
    b. **Refusals.** `reason` says why and `field` where, in codes that do not follow the language of the screens. A value that an additional field does not accept ([additional fields](../circulation/patron-attributes.md)) is `format`; one that was already in the record and did not change is kept. What is covered is changed only at the desk: sending it, `null` included, is `covered`, and nothing of the change is saved. A patron without a value there may be given one, and it is covered from then on.
    c. **A change of category** takes from the new one what the library chose for that change ([patrons](../circulation/patrons.md), items 58 to 62). Where the screen would ask, it is the answer that the question starts with. A field that the form of the new category leaves out is kept on the record ([patron form](../circulation/patron-form.md), item 29); the other system empties it by sending `null`.
22. **Whoever left the institution** has the enrolment ended with `POST /patrons/{id}/enrolment` and a date. Nothing is deleted: loans and debts stay.

### Availability

| Call | What it does | Permission |
|---|---|---|
| `POST /items/lookup` | One Item by its barcode | none of its own (item 23) |
| `GET /items/{id}` | One Item | the same |
| `GET /instances/{id}/items` | The Items of a record, the ones hidden from the public included | the same |

23. Any enabled system account may read availability, because every staff account may read the catalog. The answer has what the [public one](../opac/api.md) has (item 7 there), and also the barcode, whether the public sees it, and how many holds wait. It does not say who has the Item, nor give the note of the staff. A barcode is read as the desk reads it, through the barcode filter of the library ([checkout](../circulation/checkout.md), item 12a).

### Holds

| Call | What it does | Permission |
|---|---|---|
| `GET /holds` | By patron, record, pickup branch and state. One of the first three is asked | place and change holds |
| `POST /holds` | Places one for a patron, on the record or on an Item | place and change holds |
| `PUT` and `DELETE /holds/{id}/suspension` | Suspends and resumes | place and change holds |
| `PUT /holds/{id}/pickup` | Changes where it is picked up | place and change holds |
| `DELETE /holds/{id}` | Cancels, with one of the library's reasons | place and change holds |
| `PUT /holds/{id}/position` | Moves it in the queue, with a reason | reorder a hold queue |

24. The fields and the reasons of refusal are those of the patron's own holds ([API](../opac/api.md), items 16 to 16b), with the rules of the desk where the two differ. Each patron of a page of `GET /holds` counts as read in a list, as in item 27, and the page gives their number and no more. A record is held through any of its Items, so one without a barcode to name it by is refused with `unavailable`. The desk has no command to change the pickup branch, so `PUT /holds/{id}/pickup` follows the choice of what a patron may change ([patron account](../opac/patron-account.md), item 25b). `POST /holds` takes the `Idempotency-Key` of item 15. The others leave the hold the same when they are repeated, or find it gone.
25. **Going past a refusal.** Koha has `x-koha-override`. Here `POST /holds` takes `exception`, with a reason, and it passes only what the library lets the desk pass and only for an account with **open a desk exception** ([desk exceptions](../circulation/desk-exceptions.md)). The History shows the exception with the name of the system account. A refusal that an exception would pass says so in `exception`: `possible`, or `not_permitted` for an account without the permission.

## 5. What is recorded

26. **Every call**, refused ones included, except the reading of the contract, which is the same for everybody: when, which account and key, from which address, the method and the address *as the contract writes it* (`/patrons/{id}`), the answer, how long it took, and the number of the patron it opened. Never the body, a name, or a number of a document. The record is written before the answer leaves, and an answer that could not be recorded does not leave (`unavailable`). It is a table of its own and not the History, whose lines are of changes.
27. **On the record of the person.** Opening a patron by the API counts as opening it on the screen: it is in the History of the record, with the system account, and in what the patron sees on the Privacy page. A page of `GET /patrons` counts for each patron in it.
28. **What was written** shows in the History of the patron or of the hold, by the system account.
29. **The screen of the account** shows the last calls, the refusals, and when each key was last used. Records of calls are kept for 90 days, or what the library chooses between 30 days and 2 years. The number of the patron leaves with anonymization.
30. Creating, changing and disabling an account, and creating and ending a key, are in the History of the account, never with the secret.

## 6. The module

31. The staff API is a module, `staff_api`, and starts **off** ([modules](modules.md)). Off, its addresses answer as addresses the API does not have, no screen speaks of it, and the accounts and keys stay as they were for when it comes back. Reports by address and the public API do not depend on it.
32. **Pages of other sites** (Koha: `AccessControlAllowOrigin`). The library may list sites whose pages read the **public** addresses of the API in the browser. The patron's and the staff's never answer to one, because a page cannot keep a key.

## 7. Differences from Koha

| Koha | Here | Why |
|---|---|---|
| A key belongs to a patron and has their permissions | A key belongs to a system account | A person who leaves or changes profile would stop, or widen, the other system |
| A key has no end | It ends, with a warning | A forgotten key is otherwise open for ever |
| A staff session opens the API | It does not | Koha's own pages call the API, and ours do not |
| Basic authentication, by choice | Only to ask for the token | It would send the secret in every call |
| `DELETE /patrons/{id}`, and setting a password | Not offered | They cannot be undone, or open the person's account. The screen does both |
| The list of patrons gives whole records | It gives numbers and dates | A whole record is opened one at a time, so the patron can know of it |

`api_keys` is not brought by the switch: Koha keeps only the hash of each secret, and the keys belong to people. The report goes on counting them, so the library knows how many systems to register.

## 8. Edge cases

- The profile changes during a token: the next call has the new permissions.
- The branch of the only reach is deleted: the account sees and does nothing until someone changes it.
- A patron moves to a branch out of sight between two calls: `not_found`.
- Two registrations with the same external identifier at once: one enters, the other is refused.
- The connection falls after the write: the same `Idempotency-Key` gives the answer that was lost, also after a restart.
- The module is turned off during a call: the call ends, and the next is `not_found`.

## 9. Pull requests and proof

| # | What | Proof |
|---|---|---|
| 1 | Module, system account, keys, token, the record of calls, and the screen | A route without a permission, or without a record of the call, fails a test that walks all of them |
| 2 | Availability, and patrons for reading | The same walk with an account of branch A against patrons of B. No answer has a field of item 20 |
| 3 | Patrons for writing | Two at once, repetition after a restart, and the measure of item 16 |
| 4 | Holds, and pages of other sites | The refusals are those of the desk, scenario by scenario |

Each answer is checked against the contract, as in the public API. Everything uses invented people. Exit class: **N2**.

## 10. Out of scope

- Loans, returns, renewals and payments, the catalog for writing, acquisitions and serials: a card each, when a library has the case.
- Events sent to another system: `W7-17`, which uses these accounts for the details.
- Acting in the name of a person who signed in at the institution. That is another flow, with that person's consent.
