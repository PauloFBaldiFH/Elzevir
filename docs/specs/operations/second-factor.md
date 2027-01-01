# Second factor for the staff

> Status: roadmap item `U-02` of [doc 03](../../architecture/03-reconstruction-strategy.md). It builds on [ADR 0049](../../adr/0049-institutional-identity.md) and on [staff profiles](staff-profiles.md).

Whoever learns the password of a staff account can enter by it. With a second factor, entering also takes the phone of the person: an app on it shows a six-digit code that changes every 30 seconds. The library decides whether anybody uses it, and for which profiles it is required. It starts off.

## 1. The library's choice

1. **Three answers.** The choice `staff.accounts.second_factor` of the group "Staff and access" ([policy choices](policy-choices.md)) says (Koha: `TwoFactorAuthentication`):
   - **nobody uses it** (Koha: `disabled`): the start. No code is asked, also of who turned one on before; what they had stays, for when the choice goes back;
   - **who wants to, and the profiles that require it** (Koha: `enabled`, which has no profiles);
   - **everybody** (Koha: `enforced`).
2. **A profile may require it.** The page of a profile has a box for it, which counts while the choice is the second one. Koha cannot say it of some and not of others. An account that follows no profile is required only by the third answer. The box changes nothing in the permissions of the profile, and is changed by whoever may change them.
3. **What changes for whom.** The preview of the choice says how many enabled accounts would be asked for a code at the next sign-in, and how many would have to turn it on first. No session that is open ends.

## 2. Turning it on

4. **By the person alone.** Under "My sign-in" the person asks for it and types their password, because an open session left at a desk would otherwise tie the account to somebody else's phone. An account that only the institution's login opens has no such password; there the session is enough, and the History tells it.
5. **The key.** The page shows a square to be read by the phone and the same key in letters, for who types it. It is of the common standard (RFC 6238: SHA-1, 6 digits, 30 seconds, a key of 160 bits), which every authenticator app reads, and names the library and the login. It is drawn here and goes to nobody else: no picture is asked of another site.
6. **It counts after the first code.** The person types a code of the app, and only then is the key kept. Until then nothing changed, and the page is good for 10 minutes. A clock that is wrong is the usual reason of a refusal, and the refusal says so.
7. **Recovery codes.** Right after, the page shows ten codes, once, to print or write down. Each opens the account a single time in the place of the phone. The database has only their digests. The person makes ten new ones, which end the old, under "My sign-in".
8. **Turning it off, or making new recovery codes,** takes a code of the app or a recovery code. An account from which it is required cannot turn it off, and may change the phone: turning it on again, with a code of the one before.

## 3. The sign-in

9. **After the first proof.** With the right password, or on the way back from the institution's login, a page asks for the code. No session is open yet: nothing of the library is seen, and the page is good for 10 minutes, in that browser alone. The branch chosen at the sign-in is kept for after.
10. **Which code counts.** The one of now, or the one before or after it, for clocks that differ (Koha: `mfa_range`, 1). A code counts once: the same one, or an earlier one, does not open a second session.
11. **Wrong codes wait** as wrong passwords do (staff profiles, items 21 to 26), counted apart from them, so that typing the password again does not begin the count again. Each goes to the History of the account as a refused sign-in **after the right password**, which is what tells that somebody else knows it.
12. **Required, and not yet turned on.** In the place of the code, the page of item 5 opens: the person turns it on there, sees the recovery codes, and goes in. Whoever does not finish does not enter (Koha does the same).
13. **After the institution's login** the code is also asked, as Koha does. An institution that asks for a second factor of its own would ask twice, so the choice `staff.accounts.second_factor_after_institution` (yes) may say not to: then neither the code nor the turning on is asked of who came by it.
14. **What does not ask for it:** a terminal that signs in over [SIP2](../circulation/sip2.md), which has nobody to type a code (Koha too), and the username and password that authorize **one** operation at a desk ([desk exceptions](../circulation/desk-exceptions.md)), which open no session and take being at the desk. Patrons have none (Koha: "only available for the staff interface").

## 4. When it is lost

15. **A recovery code** takes the place of the app at the sign-in and in item 8. Each use is in the History of the account, and "My sign-in" shows how many are left. With two or fewer, it says to make new ones.
16. **Whoever keeps the staff accounts** removes the second factor of another account, on its page, which says since when it is on and how many recovery codes are left. It ends the open sessions of the account, as a new password does, and is in the History with who did it. The guard of who administers the system (staff profiles, item 48a) holds for it, and so does the one of the branches and the permissions of who asks (item 48b). If the phone was stolen, the page says to give a new password too. Nobody removes their own there: that is item 8.
17. **On the server,** `elzevir staff remove-second-factor --login LOGIN`, with the service stopped, does the same for the last person who could (Koha: `misc/admin/reset_2fa.pl`). It is in the History as the system's. Whoever can run it can already read the database.
18. **When it is required,** the account whose second factor was removed turns it on at its next sign-in (item 12).

## 5. What is kept, and where

19. **The key of each person** is in the database, sealed (ChaCha20-Poly1305) with a key of the installation, and bound to the account: copied to another account, it does not open. The key of the installation is the file `second-factor.key` of the data folder, made at the first use, that only the service reads (Koha: `encryption_key`, in `koha-conf.xml`). It does not go in the backup, so that a copy of the library is not enough to make anybody's codes.
20. **After a restore without that file** no code of an app is accepted, because none can be checked. The recovery codes go on working, since they are not sealed, and so do items 16 and 17. The sign-in page says so to who has the right password. Turning it on again makes a new key.
21. **History.** Turning on, turning off, new recovery codes, the use of one, and the removal by somebody else are in the History of the account, never with a key or a code. A code of the app that is accepted is told by the record of the sign-ins, when the library keeps it (staff profiles, item 25a).

22. **Coming from Koha.** The switch saves the preference `TwoFactorAuthentication` as the choice of item 1, which has the same values. The keys do not come: Koha closes each with a key of its server (`encryption_key`, in `koha-conf.xml`), which is in no copy of the database, so the switch counts who had one among what stays behind (`borrowers.auth_method` and `borrowers.secret`). Who has to have one turns it on at the first sign-in (item 12); the others, when they want to.

## 6. Edge cases

1. The code is right and the account was disabled in the meantime: it does not enter.
2. The choice is turned off while somebody is at the page of the code: the next request asks for nothing more, and enters.
3. Two pages of the same sign-in: the code opens one, and the other says that it was used.
4. The person turns it on in two pages: the second key replaces the first only with a code of the second, and the first phone stops working.
5. A recovery code typed with spaces, without the hyphens, or in capitals: the same code.
6. The same recovery code in two browsers at once: one enters.
7. The clock of the server goes back: a code already used does not count again until it passes the last one.
8. The key file is there and is not a key: nothing is made in its place, the page of the code says what the server's page says, and the recovery codes work.
9. The profile begins to require it while the person works: asked at the next sign-in.
10. The removal while the account waits at the page of the code: the code is refused, and the person begins again with the password.
11. The emergency accounts (staff profiles, item 62) follow the same rules, since they are the ones most worth keeping. The page of the mark says to keep their recovery codes in a safe place.

## 7. Origin in Koha

`Koha::Auth::TwoFactorAuth`, `members/two_factor_auth.pl`, `Koha::REST::V1::TwoFactorAuth`, `misc/admin/reset_2fa.pl` and the preference `TwoFactorAuthentication`. The standard, the numbers of item 5, the window of item 10, who may remove it and the turning on at the sign-in are those of Koha. Differences, each for a reason:

- Koha requires it of everybody or of nobody; here also of some profiles (item 2), as the roadmap asks.
- Koha has no recovery codes: a lost phone waits for a superlibrarian or for the server.
- Koha sends the code by e-mail when asked, and tells by e-mail that it was turned on or off. A staff account has no e-mail here, and a code in a mailbox opened by the same password would be no second factor. The recovery codes and the History take their place.
- Koha accepts the same code again within its minute and a half; here a code counts once, as the standard asks (RFC 6238, section 5.2).
- Koha does not ask for the password before turning it on, nor for a code before turning it off.

## 8. Out of scope

- Keys of hardware and passkeys (WebAuthn): another way to prove, with needs of its own in each browser.
- Remembering a computer, so that it does not ask: the desks are shared.
- A second factor for patrons.
