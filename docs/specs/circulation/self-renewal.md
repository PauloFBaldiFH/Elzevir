# The patron renews their own enrolment (v0)

> Status: v0, item `W2-24` of the [evolution roadmap](../../architecture/03-reconstruction-strategy.md#evolution-roadmap-v75-audit). Based on: [patrons](patrons.md), [expiry notices](expiry-notices.md), [patron account](../opac/patron-account.md) and [guarantors](guarantors.md). Based on Koha 26.05.06.

When the enrolment is about to end, the patron renews it from their account, without a queue at the desk. The library chooses which categories may, from how many days before until how many days after the last day, up to which debt, and what the patron confirms first.

## 1. Behavior

### What the library chooses

1. **By category**, on a page of its own, "Renewal by the patron" (`/equipe/leitores/categorias/{id}/renovacao`), linked from the category on the list of categories, with the permission to register and edit patrons. No category offers it until the library says so, as in Koha.

   | Field | Koha | Empty means |
   |---|---|---|
   | The patrons of the category may renew | `self_renewal_enabled` | no |
   | From how many days before the last day | `self_renewal_availability_start` | the days the library starts to warn ([expiry notices](expiry-notices.md), item 11) |
   | Until how many days after the last day | `self_renewal_if_expired` | none: until the last day |
   | Even over the debt limit, while owing less than | `self_renewal_fines_block` | the limits of a checkout count |
   | Questions | `self_renewal_information_message` | no question |
   | What to say to who answers no | `self_renewal_failure_message` | "This renewal has to be made at the library" |

2. **Limits.** At most 32,767 days (Koha: `smallint`), a debt from zero on, up to 10 questions, one per line, and 500 characters for each text. A value over its limit is refused beside the form, which keeps what was typed. A renewal someone else changed while the page was open is not saved over ([interaction patterns](../interface/interaction-patterns.md), 1.10, item 7).
3. **History.** The change shows in the History of the category.

### When the patron may

4. **The checks**, in this order, each with its reason:
   1. the category offers it;
   2. no restriction holds on the patron ([suspension](suspension.md));
   3. today is within the days of item 1, the first and the last one included;
   4. the debts that stop a checkout do not stop it: the patron's own over the library's limit (`noissuescharge`), and what their guarantees and their family owe over the limits of the category ([guarantors](guarantors.md), item 10). A debt below the amount of item 1 does not stop it, even over those limits. That amount only raises the limit: one lower than the limit of a checkout stops nobody;
   5. the renewal gives a later last day than the one the patron has.
5. **One rule.** The account, the page and the write ask the same function. The write asks again inside its transaction, so an account left open renews nothing that the patron could not renew now, and a button pressed twice renews once.

### What the patron sees

6. **On the account** (`/conta`), under the notice that the enrolment is about to end or ended, "Renew my enrolment", while the checks pass. When the category offers it and only a restriction or a debt stops it, within the days of item 1, the account says which one and that the library can help. Otherwise nothing is said: a category that does not offer it has no button to explain.
7. **The page** (`GET /conta/inscricao`; patron session required, without one, redirect to `/conta/entrar`; `Cache-Control: no-store`) says until when the enrolment goes now and until when it goes once renewed. It shows the e-mail, phone and address the library has, for the patron to check, with a link to change them while the library lets patrons ask for it ([patron account](../opac/patron-account.md), item 47), and each question with "Yes" and "No", none marked.
8. **Renewing.** `POST /conta/inscricao` with the token of the session. A question without an answer shows the page again and says so (422). A "No" renews nothing and shows the library's text (Koha does the same). Otherwise `patrons.renew_own_enrolment` gives the new last day by the rule of the desk ([patrons](patrons.md), item 27: the period of the category, from the base the library chose), and the account says until when it goes.
9. **Refused** (422 on the page, with the reason and the next step) when something changed since the page opened.
10. **History.** The patron's History shows "Enrolment renewed by the patron", with no staff member. `audit_log` keeps the patron, the moment and the base of the period, and no answer.
11. **The answers are not kept**: the patron answers yes to all or does not renew.

### From Koha

12. **The switch** brings the six values with the category. The questions, which Koha joins with `|`, are separated. A category found by name keeps its own values unless Koha offers the renewal there. The failure text Koha's form fills in by itself, in English, is left out, so that the page speaks the language of the library.

### The confirmation

13. **The message** (`MEMBERSHIP_RENEWED`). A renewal by the patron queues, in the same transaction, a message that says until when the enrolment now goes, and to talk to the library if they did not ask for it. The text is one of those the library can change ([notices](notices.md), items 34 to 37), with `{name}`, `{library}` and `{date}`, and it has a short text for the phone. There is no choice to turn it off, as in Koha. A renewal at the desk sends nothing, as in Koha.
14. **Where it goes:** by the ways the patron chose for the notice that the enrolment is about to end ([expiry notices](expiry-notices.md), items 2 and 6). Who chose none gets it as if the category required the notice (item 3 there): by e-mail, else to the phone, else printed.

## 2. Edge cases

1. 30 days before the last day, by the choice of the warning: 31 days before, nothing; 30 days before, on the last day and between them, the button; the day after, nothing.
2. The same with 10 days after: until the tenth day after, and not on the eleventh.
3. The warning at zero and the category without days of its own: only on the last day, and after it for as long as the category says.
4. A debt of 11.00 with the limit at 10.00: stopped. With 12.00 in the category: renewed. With 11.00 in the category: stopped, because it takes a debt below it.
5. A category whose period ends on a fixed date the patron already has, or already past: the renewal has no later day to give, so the button is not there. Koha would write the same day, or an earlier one.
6. A patron renewed at the desk while their page was open: refused, because it is too early again.
7. A patron anonymized or removed while signed in: back to the sign-in page.
8. The button pressed twice: one renewal and one message.

## 3. Origin in Koha

- `Koha::Patron::is_eligible_for_self_renewal`, `Koha::Patron::renew_account`, `Koha::REST::V1::Patrons::SelfRenewal` (`start` and `submit`), `PatronSelfRenewal/VerificationChecks.vue`, `opac/opac-user.pl`, `admin/categories.pl`.

## 4. Deviations and choices

- **Both ends of the window are in.** Koha compares with "less than" on both sides: with 30 it opens 29 days before, and with zero days after it closes the day before the last one, so a patron warned on the last day could not renew. The desk's warning and the button here start on the same day.
- **The reason is said** (item 6). Koha hides the button without a word.
- **The details are shown, and changed on their own page.** Koha puts the whole form of the details inside the renewal. The page the account already has does it here, with its approval by the staff.
- **The confirmation is printed only for who has no other way.** Koha asks for a printed letter for everybody, besides the e-mail. Here the patron has just read the new day on the page, and a letter nobody asked for would wait at the desk for each renewal made from home.
- **The enrolment fee** is charged here as in Koha, and the page says the amount before the patron confirms ([the enrolment fee](enrolment-fee.md), items 5 and 12).
- **By category and not in the policy choices**, as in Koha: it belongs with the period of the enrolment, which is the category's.

## 5. Parity

Rules read in Koha's source and in its test (`t/db_dependent/Koha/Patron.t`, subtest `is_eligible_for_self_renewal`), whose eight cases are a test here.
