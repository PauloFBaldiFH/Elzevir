# The library's privacy policy and the patron's answer to it (v0)

> Status: v0, item `W2-26` of the [evolution roadmap](../../architecture/03-reconstruction-strategy.md#evolution-roadmap-v75-audit). Based on: [patron account](patron-account.md), [LGPD](../circulation/lgpd.md) and [policy choices](../operations/policy-choices.md). Based on Koha 26.05.06.

A library publishes how it treats personal data and may ask each patron to accept it. Koha calls this the consent to the privacy policy. Elzevir already tells the patron what is kept and for how long (the Privacy page) and lets them ask for the erasure; this item adds the library's own policy, the patron's yes or no to it, and what happens after a no.

## 1. The policy and the choice

1. **The address.** `policy_url` in `[privacy]` of `elzevir.toml` (Koha: `PrivacyPolicyURL`) is the public page with the policy: `http` or `https`, at most 2,000 characters. Anything else stops the server at the start, with the key named. It is a key of the installation, since the page lives outside Elzevir.
2. **The choice.** `circulation.privacy.policy_consent` (Koha: `PrivacyPolicyConsent`), in the group "Privacy" of the [choice registry](../operations/policy-choices.md): whether patrons are asked to accept the policy. "No" in a new library, as in a new Koha; "Ask, and let them go on" (Koha: permissive); "Ask, and close the account until they accept" (Koha: enforced). It needs the permission **privacy policy**.
3. **Without an address nobody is asked**, whatever the choice: an answer to a text nobody can read is worth nothing. The preview of the choice counts the patrons who can sign in and have not accepted.

## 2. The patron's answer

4. **The page.** While patrons are asked, `/conta` and the Privacy page link "Privacy policy" to `GET /conta/politica` (session required). It has the link to the policy, the question, "I accept" and "I do not accept", none marked for a patron who never answered, and the day of the last answer. `POST` saves it (`patrons.answer_policy`), with the token of the session. Without a choice made the page answers 422 and says so. The same answer again changes nothing and keeps its day.
5. **Asked, not required.** With "let them go on", a patron who has not accepted sees one line on `/conta`, with the link, and uses everything.
6. **Required.** With "close the account", every other page of the account leads to `/conta/politica` until the patron accepts, and then back to `/conta`. Three things stay open, because they are the patron's right and not a service of the account: the Privacy page with its download, its erasure request, and signing out. The API answers 403 with the type `policy-not-accepted` on the patron's own addresses, except the patron's own data and signing out.
7. **Refusing while it is required** saves the answer and ends the session, as in Koha. The page says before what will happen.
8. **Self-registration.** While patrons are asked, the form has a box "I accept", required, with the link. The answer is kept with the request and becomes the patron's when the library approves it, with the day the box was ticked.
9. **What is asked is the present.** Turning the choice off keeps the answers and stops asking. Changing the address does not ask again: a new version of the policy is the library's to announce.

## 3. After a refusal

10. **The days to change their mind.** `circulation.privacy.unsubscribe_reflection_days` (Koha: `UnsubscribeReflectionDelay`), a whole number of days, zero for never, in the same group and with the same permission. A patron who refused the policy, or whose request to erase their data waits ([patron account](patron-account.md), item 80), and does not change their mind in that many days, has the account closed by the daily run.
11. **Closing** ends the enrolment on the day before the run and cancels the patron's holds, as Koha does. It happens once for each answer or request. An expired patron cannot sign in or borrow; the library renews the enrolment to open the account again. Loans and debts are not touched.
12. **What comes next** is not decided here: a waiting request is still answered by the staff, and with `anonymize_expired_days` the daily run anonymizes the record that many days after the enrolment ended, while no loan, hold or debt is open ([LGPD](../circulation/lgpd.md), item 14).
13. **The patron knows.** With a number of days set, the page of the policy and the request to erase say until which day they may change their mind.

## 4. Privacy and history

14. One row per patron: the answer, its day and the address of the policy at that moment. It is in the patron's data export (`policy_consent`), goes with the anonymization, and follows the record kept when two are merged, the latest answer winning.
15. The History of the patron says that they accepted or refused the policy, and that the account was closed because of it or of the request. The staff read the answer and its day on the patron's record and cannot give it for them.

## 5. Edge cases

1. The choice changes while a patron is signed in: the next page asks.
2. The patron accepts in one tab and refuses in another: the last one written stands.
3. The choices cannot be read: nobody is asked and no account is closed.
4. The patron renewed their enrolment after a refusal and did not answer again: the account was closed once for that answer and is not closed again.
5. The patron takes the request back, or accepts, on the last day before the run: the account stays open.

## 6. Origin in Koha

- `opac/opac-patron-consent.pl` (one answer a type, the redirect after a refusal), `C4::Auth::get_template_and_user` (the redirect of every page while enforced), `opac/opac-memberentry.pl` (the box of the self-registration, required while the preference is set), `Koha::Patrons::search_unsubscribed`, `Koha::Patron::lock` with `expire` and `remove`, and `misc/cronjobs/cleanup_database.pl`. Table `patron_consent`, type `GDPR_PROCESSING`.

## 7. The switch from Koha

16. `PrivacyPolicyURL` becomes `policy_url`; `PrivacyPolicyConsent` and `UnsubscribeReflectionDelay` become the two choices. An empty delay is never, as in Koha. Koha reads `0` as the next run of its job; it becomes 1, the shortest wait here.
17. The answers of `patron_consent` with the type `GDPR_PROCESSING` come with the patrons, with their days. Types that a plugin added are counted among what does not come.

## 8. Deviations and choices

- Koha shows the enforced question before the page with what it keeps. Here the Privacy page, the download and the erasure request stay open without accepting: LGPD art. 18 does not depend on consent.
- Koha closes only after a refused policy. Here a request to erase counts too, since it is the same will said in another place.
- Koha marks the account as locked by the administration. Here the end of the enrolment already closes it.
- In Koha the renewal of the enrolment does not undo the refusal, and the next run closes the account again. Here it is closed once for each answer.
- The API of Koha does not ask. Here it does, so that the choice means the same in every way in.
