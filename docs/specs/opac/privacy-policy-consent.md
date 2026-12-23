# The library's privacy policy and the patron's answer to it (v0)

> Status: v0, item `W2-26` of the [evolution roadmap](../../architecture/03-reconstruction-strategy.md#evolution-roadmap-v75-audit). Based on: [patron account](patron-account.md), [LGPD](../circulation/lgpd.md) and [policy choices](../operations/policy-choices.md). Based on Koha 26.05.06.

A library publishes how it treats personal data and may ask each patron to accept it. Koha calls this the consent to the privacy policy. Elzevir already tells the patron what is kept and for how long (the Privacy page) and lets them ask for the erasure; this item adds the library's own policy, and the patron's yes or no to it.

## 1. The policy and the choice

1. **The address.** `policy_url` in `[privacy]` of `elzevir.toml` (Koha: `PrivacyPolicyURL`) is the public page with the policy: `http` or `https`, at most 2,000 characters. Anything else stops the server at the start, with the key named. It is a key of the installation, since the page lives outside Elzevir.
2. **The choice.** `circulation.privacy.policy_consent` (Koha: `PrivacyPolicyConsent`), in the group "Privacy" of the [choice registry](../operations/policy-choices.md): whether patrons are asked to accept the policy. "No" in a new library, as in a new Koha; "Ask, and let them go on" (Koha: permissive); "Ask, and close the account until they accept" (Koha: enforced). It needs the permission **privacy policy**.
3. **Without an address nobody is asked**, whatever the choice: an answer to a text nobody can read is worth nothing. The preview of the choice counts the patrons who can sign in and have not accepted.

## 2. The patron's answer

4. **The page.** While patrons are asked, `/conta` and the Privacy page link "Privacy policy" to `GET /conta/politica` (session required). It has the link to the policy, the question, "I accept" and "I do not accept", none marked for a patron who never answered, and the day of the last answer. `POST` saves it (`patrons.answer_policy`), with the token of the session. Without a choice made the page answers 422 and says so. The same answer again changes nothing and keeps its day.
5. **Asked, not required.** With "let them go on", a patron who has not accepted sees one line on `/conta`, with the link, and uses everything.
6. **Required.** With "close the account", every other page of the account leads to `/conta/politica` until the patron accepts, and then back to `/conta`. Three things stay open, because they are the patron's right and not a service of the account: the Privacy page with its download, its erasure request, and signing out. Changing the password stays open too, because the account may wait for that first ([patron account](patron-account.md), item 85). The API answers 403 `policy_not_accepted` on the patron's own addresses, except their account and their token.
7. **Refusing while it is required** saves the answer and ends the session, as in Koha. The page says before what will happen.
8. **Self-registration.** While patrons are asked, the form has a box "I accept", required, with the link. The answer becomes the patron's when the account is made, also after the confirmation by e-mail, with the day the box was ticked.
9. **What is asked is the present.** Turning the choice off keeps the answers and stops asking. Changing the address does not ask again: a new version of the policy is the library's to announce.

## 3. After a refusal

14. **The days to change their mind.** `circulation.privacy.unsubscribe_reflection_days` (Koha: `UnsubscribeReflectionDelay`), a whole number of days, zero for never, as in a new Koha, where it is empty. It is in the group "Privacy" and needs the same permission. The account of a patron who refused the policy, or whose request to erase their data waits ([patron account](patron-account.md), item 80), is closed by the daily run once that many days are over and they did not change their mind: for an answer of day D and N days, the last day to change it is D + N, in the library's time zone. The preview of the choice counts the accounts the next run would close.
15. **Closing** ends the enrolment on the day before the run, never later than it ended already, and cancels the patron's holds, as Koha does. Loans and debts are not touched. It happens once for each answer or request, so an enrolment the library renews afterwards stays open; a new refusal or a new request counts its days again. Someone whose account was closed can still sign in, as anyone whose enrolment ended ([patron account](patron-account.md), item 8): they see their loans, download their data and may accept the policy, and the library renews the enrolment.
16. **What comes next** is not decided here. A request that waits is still answered by the staff, and with `anonymize_expired_days` the run anonymizes the record that many days after the enrolment ended, while no loan, hold or debt is open ([LGPD](../circulation/lgpd.md), item 14).
17. **The patron knows.** With a number of days set, the page of the policy and the part "Erase my data" of the Privacy page say what will happen before the patron answers or asks, until which day they may change their mind afterwards, and that the account was closed.
18. **Only while the library asks.** With the choice of item 2 off, or without an address, no account is closed for an answer. Requests to erase count all the same: they do not depend on the policy.

## 4. Privacy and history

10. One row per patron: the answer, its day, the address of the policy at that moment and the moment the account was closed for it. It is in the patron's data export (`policy_consent`), goes with the anonymization, and follows the record kept when two are merged, the latest answer winning.
11. The History of the patron says that they accepted or refused the policy, and that the account was closed (`patrons.close_account`, with no staff actor). The staff read it there and cannot answer for them. The History of each hold cancelled says it too.

## 5. Edge cases

1. The choice changes while a patron is signed in: the next page asks.
2. The patron accepts in one tab and refuses in another: the last one written stands.
3. The choices or the answer cannot be read: the page says that the account is unavailable, and nothing is taken as an acceptance.
4. The library takes the address away while the choice is on: nobody is asked, and the answers stay.
5. The patron accepts, or withdraws the request, between the reading of the run and the writing: the writer checks again and closes nothing.
6. The number of days changes: the next run counts with the new one, from the day of the answer. A smaller number may close accounts at once, which the preview says; the accounts already closed stay so.
7. The server was off on the day: the first run after it closes the account. Until then the page says that the patron may still change their mind.
8. Two records are merged: the later answer moves with the moment of its closing, so the account kept is not closed twice.

## 6. Origin in Koha

- `opac/opac-patron-consent.pl` (one answer a type, the redirect after a refusal), `C4::Auth::get_template_and_user` (the redirect of every page while enforced), and `opac/opac-memberentry.pl` (the box of the self-registration, required while the preference is set). Table `patron_consent`, type `GDPR_PROCESSING`.
- `misc/cronjobs/cleanup_database.pl`, with `Koha::Patrons::search_unsubscribed` (refused at least `UnsubscribeReflectionDelay` days ago, and not locked yet) and `Koha::Patron::lock` with `expire` and `remove` (the enrolment ends the day before; holds and article requests go).

## 7. The switch from Koha

12. `PrivacyPolicyURL` becomes `policy_url`, and `PrivacyPolicyConsent` the choice.
19. `UnsubscribeReflectionDelay` becomes the choice of item 14. An empty value is zero, never. Koha's `0` closes at the next run, on the day after the answer, which here is one day.
13. The answers of `patron_consent` with the type `GDPR_PROCESSING` come with the patrons, with their days. Types that a plugin added are counted among what does not come. The days of a refusal count from the day it was given in Koha, so with a number of days set the first run closes the old ones, whose enrolment Koha had already ended.

## 8. Deviations and choices

- Koha shows the enforced question before the page with what it keeps. Here the Privacy page, the download and the erasure request stay open without accepting: LGPD art. 18 does not depend on consent.
- Koha also locks the account it closes, so the person can no longer sign in. Here they can, since downloading their data and changing their answer are their right.
- Koha closes only for a refused policy, and has no request to erase made by the patron. Here a request that waits counts too, by the same days, as the triage of the preferences planned it.
- The API of Koha does not ask. Here it does, so that the choice means the same in every way in.
