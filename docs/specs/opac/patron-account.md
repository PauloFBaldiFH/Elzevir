# Patron account in OPAC

> Status: task 3.10, parts a through d. Based on Koha 26.05.05, [doc 03](../../architecture/03-reconstruction-strategy.md) (Phase 3 table, row 3.10), and [interface](../../UI_BIBFRAME_INTERACTION_SPEC.md) §23 item 6. Parts: sign-in (a), loans and debts (b), renewal (c), holds and reading history (d).

## 1. Behavior

### Patron password (part a)

1. **No password, no account.** A patron can sign in to OPAC only after staff set a password. A new patron has no password.
2. **Who sets it.** A user with patron permission sets the password while editing the patron, using `patrons.set_password`. A new password replaces the previous one. Removing the password is also possible and prevents the patron from signing in.
3. **Password rule.** The password has 8 to 128 characters. It cannot equal the card number or CPF.
4. **Storage.** The server stores only the Argon2id hash, never the password. The command logged in `audit_log` carries only the hash.
4a. **Password from Koha.** A patron migrated from Koha brings its bcrypt hash ([migration](../migration/koha-patrons.md), item 12a). Sign-in verifies it as Koha does (`C4::Auth::checkpw_hash`, using the password's UTF-8 bytes) and, on a match, replaces it with the Argon2id hash of the same password via `patrons.set_password` without a staff user. If replacement fails, the patron still signs in and it is retried at the next login. This also applies to API tokens ([API](api.md), item 8).

### Sign-in (part a)

5. **How to sign in.** The patron signs in with card number and password in the "Patron account" panel on the OPAC home page or at `GET /conta/entrar`. The form posts to `POST /conta/entrar` and never asks for a name.
6. **Identical rejection.** An unknown card number, a patron without a password, and a wrong password receive the same rejection, "Incorrect card number or password." Response time is also the same because the server checks a dummy hash when there is no real hash. This keeps OPAC from revealing which card numbers exist.
7. **Attempts.** After **5 consecutive rejections** for the same card number in 15 minutes, that number is locked for 15 minutes even with the correct password, with the message "Too many attempts. Try again later." The counter is in server memory and disappears on restart. A successful sign-in resets it. REST API rejections count toward the same limit ([API](api.md), item 13).
8. **Expired enrollment or suspension** does not prevent sign-in. The patron needs to see their own status. Blocks apply to actions (parts c and d) with the same rejections as at the desk.

### Session (part a)

9. **Separate session.** The patron session is separate from the staff session:
   - cookie `elzevir_patron` with `HttpOnly` and `SameSite=Lax`, and `Secure` outside test mode;
   - a separate anti-forgery token;
   - session expiration after 30 minutes of inactivity.

   A person can be signed in as staff and patron in the same browser without either session granting access to the other.
10. **Sign out.** `POST /conta/sair` with the token ends the session and returns to the home page.
11. **Access boundary.** The record page is cached by version and never carries patron data. The OPAC home page shows only the signed-in patron's first name in the panel and is served with `Cache-Control: no-store`. So is the account page.

### Account page

12. `GET /conta` shows the patron's own name, card number, branch, category, and enrollment expiry. With no patron session, redirect to `/conta/entrar`.
13. **Loans (part b).** The page lists the patron's loans, earliest due first, with title, due date (time only when it is not end of day), "overdue" marker, renewal count, and item barcode, as in Koha (`opac-user.pl`).
14. **Restrictions.** An effective suspension shows when it ends, or a notice to contact the library when only staff can lift it. An overdue restriction appears as a block for overdue items. A patron cannot lift a restriction.
15. **Debts.** The page shows the total owed when applicable and account lines, newest first: date, type (overdue fine, lost item, fee, payment, write-off, with item barcode for a line tied to an item), amount, and balance. Payment is at the desk only.
16. The data comes from the same queries as the staff patron record. Opening one's own account does not write to `audit_log`. The open event is for staff viewing someone else's data.

### Renewal (part c)

17. Each loan shows how many renewals remain under the rules (Koha: `GetRenewCount`, `renewsleft`). When renewals remain and the loan is not on-site, it also shows "Renew."
18. `POST /conta/renovar` with the patron session token and barcode renews using `circ.renew` with the same rules and order as the desk ([renewal](../circulation/renewal.md)), without any override. The command carries the patron (`by_patron`) and has no staff actor in `audit_log`.
19. OPAC-specific rejections before the rules:
   - someone else's loan is treated as no loan, so the page reveals nothing about it;
   - a patron with a restriction in effect today (suspension or overdue block) cannot renew in OPAC. The page hides the buttons and says to renew at the desk. Koha: `opac-user.pl` hides renewal for patrons with `debarred`.
20. After renewal the page returns to `/conta`. On success it shows title and new due date. Otherwise it gives the patron the reason in text.

### Holds and reading history (part d)

21. **Link.** The OPAC record page shows "Place hold" when the record has items and OPAC has patron accounts. The link is the same for everyone (`/conta/reservar/{registro}`). It does not depend on the visitor, so the page remains cached by version without patron data (item 11).
22. **Hold page.** `GET /conta/reservar/{registro}` requires a patron session (without one, redirect to `/conta/entrar`) and is served with `Cache-Control: no-store`. It shows the title and pickup branch, defaulting to the patron's branch.
23. **Place hold.** `POST /conta/reservar/{registro}` with the patron session token places a **record-level hold** via `circ.place_hold`, with the same rules and order as the desk ([holds](../circulation/holds.md), items 3 and 4), no override, and the debt check above `maxoutstanding` that rejects only here and in the API (item 3.3 there; Koha: `opac-reserve.pl` with `can_place_holds`). There is no staff actor in `audit_log`. On success, return to `/conta` with the notice. Otherwise, redisplay the hold page with the reason in text for the patron (status 422).
24. **List.** `/conta` lists the patron's holds in staff-record order with title, pickup branch, and status: queue position, in transit, or "waiting for you until" the last pickup day.
25. **Cancel.** `POST /conta/reservas/{reserva}/cancelar` with the token cancels using `circ.cancel_hold` marked as the patron's request. The patron can only cancel their own hold that has not been set aside. A hold set aside (waiting or in transit) is rejected and only the desk can cancel it. Koha: `Koha::Hold::is_cancelable_from_opac`.
25a. **Suspend and resume.** With `patrons_suspend` enabled in `[circulation.holds]` in `elzevir.toml` (default, like `SuspendHoldsOpac`), each hold still to be set aside has "Suspend," with an optional end date, and each suspended hold has "Resume." `POST /conta/reservas/{reserva}/suspender` (with token and `until` blank or `AAAA-MM-DD`) and `POST /conta/reservas/{reserva}/retomar` (with token) go through `circ.suspend_hold` with the same rules as at the desk ([holds](../circulation/holds.md), item 19). The hold keeps its position and the list shows "Suspended" or "Suspended until" the date. A hold set aside is rejected with a notice. Another patron's or missing hold makes no change and returns to `/conta`. An unreadable date gives 400. Disabling the key hides buttons and both routes give 404. Koha: `opac-modrequest-suspend.pl` suspends and resumes holds accepted by `is_cancelable_from_opac`.
26. **Reading history.** `/conta` says whether the library keeps the items the patron checks in and offers a button to change that. `POST /conta/historico` with the token saves the choice via `patrons.set_reading_history`, increases the patron's `row_version`, and has no staff actor in `audit_log`.
27. The choice applies to future check-ins. Stopping retention does not erase history already kept, as in Koha (`opac-privacy.pl`, `OPACPrivacy` preference). Deleting old history comes later.

### Password recovery (task 8.5a)

28. **Off by default.** The library turns it on with `password_reset = true` in `[opac]` in `elzevir.toml` (Koha: `OpacResetPassword`, off by default). It needs the OPAC's public address in `address` of the same section, where the e-mailed link points, and the mail server of `[notices.email]`; without either, the configuration does not load. The address is never taken from the request, since a forged `Host` would send the link, and the key in it, elsewhere. Off, the sign-in panel has no link and the routes of items 29 to 33 answer 404.
29. **Asking for a link.** The sign-in panel and `GET /conta/entrar` show "Forgot your password?", which opens `GET /conta/senha`. The patron types their card number or their e-mail address, and `POST /conta/senha` (with the sign-in form's token) answers with the same page whatever happened: "If this card number or e-mail belongs to an account with an e-mail address, a link to choose a new password is on its way. It works once, for 2 days." Koha says when no account matches, which tells anyone which card numbers and addresses exist; this follows item 6 instead.
30. **When the link is sent.** Only when the text matches **one** patron who is not anonymized: by card number, or by e-mail address with letters compared without case (Koha: `opac-password-recovery.pl`, which refuses an address that several patrons share). The link goes to the patron's e-mail address. A patron without one, an address several patrons share, or a link asked within the last 15 minutes sends nothing. A new request after that replaces the earlier link, which stops working (Koha: a pending link blocks a new one until `resendEmail`). The same per-number limit of item 7 counts the requests, so a burst cannot fill someone's mailbox.
31. **The link.** The key is 32 random bytes, written in the link as 64 hexadecimal characters (`{address}/conta/senha/nova?chave=...`); a longer key is refused without a lookup. The server keeps only its SHA-256, with the moment it stops working, 2 days after the request (Koha: `Koha::Patron::Password::Recovery`, 2 days for patrons), through `patrons.start_password_recovery`. The mail is sent at once, not through the notice queue (Koha: `SendQueuedMessages` for that one message); the text is in the server's language and names no one but the library. If the mail server refuses or cannot be reached, the link is taken back and the answer stays the same, with an `error` line in the log (`patrons.recovery_mail_failed`) and `patrons.withdraw_password_recovery` in `audit_log`.
32. **Choosing the password.** `GET /conta/senha/nova?chave=...` shows the form for a working key, or "This link no longer works; ask for a new one" (status 410) for a key that is unknown, used or past its time. `POST /conta/senha/nova` with the key, the password typed twice and the page's token sets the Argon2id hash through `patrons.recover_password`, under the rule of item 3. Two different passwords, or one the rule refuses, show the form again with the reason (status 422) and the key still works.
33. **After it.** The key stops working, the per-number limit of item 7 is reset, and the page says the password changed, with the sign-in form. An open session of the patron is not ended (as in Koha). Neither command has a staff actor in `audit_log`, and neither keeps the key or the password there: only the patron, for the first, and nothing for the second.
34. **Removed with the patron.** Anonymizing a patron ([LGPD](../circulation/lgpd.md)) deletes their pending link, and the patron data export lists it without the key's hash. The switch from Koha brings no pending link (`borrower_password_recovery`): they last 2 days.

### Self-registration (task 8.5b)

35. **Off by default.** The library turns it on in `[opac]` with `self_registration = true` and the name of the patron category new patrons wait in, `self_registration_category` (Koha: `PatronSelfRegistration`, off by default, and `PatronSelfRegistrationDefaultCategory`). `self_registration_branches` lists the branches a patron may choose by name; without it, every branch (Koha: `PatronSelfRegistrationLibraryList`). The server finds these names when it starts, and a name that is not a category or a branch stops it with the reason. Off, the sign-in panel has no link and `/conta/cadastro` answers 404.
36. **The form.** The sign-in panel shows "Create an account", which opens `GET /conta/cadastro`: surname and given name (required, Koha's default `PatronSelfRegistrationBorrowerMandatoryField`), date of birth, e-mail, phone and address (optional), the branch (a list; fixed when only one is offered) and the password typed twice. The card number, CPF, category, dates, staff note and additional fields are not on it: the library sets them at the desk. A field hidden from people (`site`) must stay empty; a form with it filled is refused (status 400) and nothing is saved.
37. **Checks.** `POST /conta/cadastro` with the page's token applies the rules of [patrons](../circulation/patrons.md) item 4 to each field (a date of birth after today is refused) and the rule of item 3 to the password. Two different passwords, a field the rules refuse, or a branch that is not offered show the form again with the values typed, except the passwords, and the reason (status 422). An existing patron, not anonymized, with the same surname and given name compared without case and, when a date of birth was typed, the same date or none, refuses the form with "An account with these details may already exist; ask at the library" (status 409) and saves nothing (Koha: `PatronDuplicateMatchingAddFields`, `surname|firstname|dateofbirth` by default).
38. **The new patron.** `patrons.self_register` enrols them, with no staff actor, in the waiting category and the branch chosen, from today in the library's time zone, with the expiry of that category, reading history not kept and the category's due notices, as the staff form does. The card number is the largest card number made only of digits, current or replaced ([patrons](../circulation/patrons.md), item 30), plus one, `1` when there is none (Koha: `autoMemberNum` and `Koha::Patron::fixup_cardnumber`, without the `autoMemberNumValue` counter); the writer chooses it, so two forms at once get different numbers. The password's Argon2id hash is set in the same write. `audit_log` keeps neither the person's data nor the password.
39. **The answer.** A page with the card number, which the patron signs in with, and the sign-in form (Koha: `opac-registration-confirmation.tt`). The patron is not signed in by it.
40. **At the library.** The patron is a patron like any other in the waiting category. The staff find them by name or card number and confirm the registration by changing the category on the patron form (as in Koha). Removing waiting patrons after some days and verifying the e-mail before the patron exists follow (items 41 to 46).

### Verifying the e-mail and removing waiting patrons (task 8.5c)

41. **Verifying the e-mail, off by default.** With `self_registration_verify = true` in `[opac]` (Koha: `PatronSelfRegistrationVerifyByEmail`, off by default), the patron exists only after they open a link sent to the address they typed. It needs `address` and the mail server of `[notices.email]`, as item 28; without either, the configuration does not load. The e-mail becomes required on the form (as in Koha).
42. **The request.** After the checks of item 37, including the possible duplicate, `POST /conta/cadastro` keeps the request, through `patrons.request_registration`: the typed fields and the password's Argon2id hash, under the SHA-256 of a key of 32 random bytes (64 hexadecimal characters), with its end 2 days later (Koha keeps it until `cleanup_database.pl --del-unv-selfreg`). The mail with `{address}/conta/cadastro/confirmar?chave=...` is sent at once (Koha: `OPAC_REG_VERIFY` through `SendQueuedMessages`). The page says a link went to the address typed and works once, for 2 days. If the mail server refuses or cannot be reached, the request is taken back (`patrons.withdraw_registration`), the log has `patrons.registration_mail_failed`, and the form comes back with "The library could not send the e-mail now; try again later" (status 503).
43. **Opening the link.** `GET /conta/cadastro/confirmar?chave=...` shows a button to create the account, so that a program that opens links in mail does not use it (Koha asks for the same click); a key that is unknown, used or past its time shows "This link no longer works; fill in the form again" (status 410). `POST /conta/cadastro/confirmar` with the key and the page's token enrols the patron through `patrons.confirm_registration`, as item 38, from the day of the click; the request is deleted. A patron who matches item 37 by then refuses it with status 409, and the request ends with its time. The answer is the page of item 39.
44. **Requests past their time** are deleted by every request and confirmation and by the daily run of item 46; neither command keeps the person's data or the password in `audit_log`.
45. **Removing waiting patrons, off by default.** With `self_registration_waiting_days` in `[opac]` (Koha: `PatronSelfRegistrationExpireTemporaryAccountsDelay`, `0` by default, which keeps them), a patron still in the waiting category whose enrolment is before today minus that many days is anonymized as [LGPD](../circulation/lgpd.md) item 2 (Koha: `cleanup_database.pl --del-exp-selfreg` deletes them). A patron with a loan, a hold, a debt or a guarantee of their own stays and is counted as kept (Koha: `Koha::Patron::safe_to_delete`). The staff who confirmed a patron moved them to another category, so they are not touched.
46. **When it runs.** With the daily retention run of [LGPD](../circulation/lgpd.md) item 15, through `patrons.apply_retention`, whose log line counts these patrons with the others.

## 2. Origin in Koha

- Sign-in: `C4::Auth::checkpw` and `opac-user.pl`. Koha accepts `userid` or card number. Here only the card number is used.
- Attempts: `FailedLoginAttempts` preference. Koha locks the account in the database until staff unlock it. Here the lock is temporary and kept in server memory, because a permanent lock would let anyone lock another person's account just by entering the wrong password.
- Password length: `minPasswordLength` and `RequireStrongPassword`. Here the minimum is fixed at 8 characters.
- Renewal: `opac-renew.pl` and `opac-user.pl`. `OpacRenewalAllowed` stays enabled. `BlockExpiredPatronOpacActions` is blank, as in Koha's default: expired enrollment does not prevent renewal. Since `ReturnBeforeExpiry` is off, the new date can exceed enrollment expiry.
- Holds: `opac-reserve.pl`, `opac-modrequest-suspend.pl`, and `Koha::Hold::is_cancelable_from_opac`. `SuspendHoldsOpac` is `patrons_suspend` in `[circulation.holds]`. `AutoResumeSuspendedHolds` stays enabled, so the end date always appears. `OPACHoldRequests` and `OPACAllowUserToChooseBranch` stay enabled, and `OPACAllowHoldDateInFuture` stays disabled. The patron does not select an item.
- Reading history: `opac-privacy.pl` and `OPACPrivacy`, enabled.
- Password recovery: `opac-password-recovery.pl`, `Koha::Patron::Password::Recovery` and `OpacResetPassword`. Koha's per-category switch (`categories.reset_password`) and the staff's 5-day link (`STAFF_PASSWORD_RESET`) are not here: one switch for the library, and the staff set passwords on the patron's record.

- Self-registration: `opac-memberentry.pl`, `PatronSelfRegistration` and `PatronSelfRegistrationDefaultCategory`. Koha's captcha (five letters whose digest is in the page) is replaced by the hidden field of item 36. Koha makes up a password when the patron leaves it blank and shows it on the confirmation page; here the patron always types it. Koha's lists of mandatory and hidden fields (`PatronSelfRegistrationBorrowerMandatoryField`, `PatronSelfRegistrationBorrowerUnwantedField`), `PatronSelfRegistrationEmailMustBeUnique`, `PatronSelfRegistrationConfirmEmail`, age limits and `AutoEmailNewUser` stay at their defaults. Verification: `opac-registration-verify.pl` and `borrower_modifications.verification_token`; cleanup: `misc/cronjobs/cleanup_database.pl` (`--del-exp-selfreg`, `--del-unv-selfreg`). `elzevir import-koha-prefs` brings `OpacResetPassword` and these preferences to `[opac]` ([Koha preferences](../migration/koha-preferences.md), item 4).
- Oracle (Koha 26.05.05, 2026-12-05, fictional patrons, database restored afterwards): with `PatronSelfRegistration`, a category and a branch set, the OPAC form enrolled the patron in that category and branch. The same surname and given name in other letter case with the same date of birth, the same names without a date when the patron on file has one, and the same names with a date when the patron on file has none were each refused as an existing account (item 37). `cleanup_database.pl --del-exp-selfreg` with a delay of 30 days removed a waiting patron enrolled 31 days before and kept one enrolled 30 days before (item 45). The card number came from Koha's `autoMemberNumValue` counter, which was above every card number on file and never goes back; item 38 does not keep it, so a new patron can get the number of a removed one.

This is outside parity areas.

## 3. Outside this version

- Patrons changing their own passwords.
- Signing in with CPF.
- Configuring password rules in `elzevir.toml`.
- Placing a hold on a selected item or with a future date in OPAC.
- Deleting saved reading history.
