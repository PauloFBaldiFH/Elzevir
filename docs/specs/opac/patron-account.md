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

## 2. Origin in Koha

- Sign-in: `C4::Auth::checkpw` and `opac-user.pl`. Koha accepts `userid` or card number. Here only the card number is used.
- Attempts: `FailedLoginAttempts` preference. Koha locks the account in the database until staff unlock it. Here the lock is temporary and kept in server memory, because a permanent lock would let anyone lock another person's account just by entering the wrong password.
- Password length: `minPasswordLength` and `RequireStrongPassword`. Here the minimum is fixed at 8 characters.
- Renewal: `opac-renew.pl` and `opac-user.pl`. `OpacRenewalAllowed` stays enabled. `BlockExpiredPatronOpacActions` is blank, as in Koha's default: expired enrollment does not prevent renewal. Since `ReturnBeforeExpiry` is off, the new date can exceed enrollment expiry.
- Holds: `opac-reserve.pl`, `opac-modrequest-suspend.pl`, and `Koha::Hold::is_cancelable_from_opac`. `SuspendHoldsOpac` is `patrons_suspend` in `[circulation.holds]`. `AutoResumeSuspendedHolds` stays enabled, so the end date always appears. `OPACHoldRequests` and `OPACAllowUserToChooseBranch` stay enabled, and `OPACAllowHoldDateInFuture` stays disabled. The patron does not select an item.
- Reading history: `opac-privacy.pl` and `OPACPrivacy`, enabled.

This is outside parity areas.

## 3. Outside this version

- Patrons changing their own passwords.
- Password recovery by email.
- Signing in with CPF.
- Configuring password rules in `elzevir.toml`.
- Placing a hold on a selected item or with a future date in OPAC.
- Deleting saved reading history.
