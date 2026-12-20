# Staff profiles

A staff profile is a named set of permissions that the library edits and gives to staff accounts, so that a desk team, a cataloguing team and an administrator each have their own set without ticking permissions account by account. This is task 8.1 of [doc 03](../../architecture/03-reconstruction-strategy.md) (gap G5, inventory item A9 of the [cutover gaps](../migration/gaps.md)).

Task 8.1 is delivered in four parts:

- **8.1a**: the registry of profiles, giving a profile to an account, and the page that does both (items 1 to 9).
- **8.1b**: holds, fines and staff accounts become permissions of their own, and the writer checks every command a staff member sends (items 10 to 12).
- **8.1c**: the staff accounts on the page: creating, disabling and setting passwords (items 13 to 15).
- **8.1d**: the switch maps Koha's `flags` and `user_permissions` to profiles and staff accounts, with a proof on the oracle (items 16 to 20).

## 1. Behavior

1. **Permissions.** A permission names what a staff member may do. The set is fixed by the Elzevir (`elzevir_app::staff::Permission`): staff interface, administration, staff accounts, cataloguing, circulation, holds, fines, patrons, and the three report permissions (item 10). A profile is made of these; the library cannot invent permissions, because each one must be checked by code.
2. **Profile.** A profile has:
   - a name of 1 to 80 characters, with spaces at the ends trimmed, no control characters, and unique in the institution without regard to case;
   - a set of permissions, which may be empty.

   The institution holds at most **100 profiles**.
3. **An account and its profile.** A staff account either follows one profile or keeps its own permissions. Accounts made before profiles existed, and accounts made by `elzevir init` and `elzevir add-staff`, keep their own permissions until someone gives them a profile. Giving a profile replaces the account's permissions with the profile's; there is no mix of both.
4. **Editing a profile.** Saving a profile's permissions changes every account that follows it, in the same transaction. Renaming a profile changes nothing else.
5. **Removing a profile.** A profile that any account follows cannot be removed; the refusal says how many accounts follow it.
6. **Keeping one administrator.** A change that would take away the last account holding both staff interface and staff accounts is refused, whether it edits a profile or gives one to an account. An institution that has no such account yet (made by hand) may still change its profiles. Otherwise the library could lock itself out of this page and need the command line to come back.
7. **When it takes effect.** On the next request. The writer returns the accounts whose permissions changed, and the staff interface updates their open sessions at once; a session whose account lost the staff interface is ended.
8. **Page.** `GET /equipe/admin/perfis` lists the profiles, each with its permissions as boxes to tick and the number of accounts that follow it, a form for a new profile, and the staff accounts with the profile each follows (or "own permissions"). `POST /equipe/admin/perfis` saves, removes or gives a profile. Every `POST` carries the session CSRF token. The page needs the staff accounts permission; without it, the answer is 403.
9. **Audit.** The `staff.save_profile`, `staff.remove_profile` and `staff.give_profile` commands go to `audit_log` with the person who ran them.

10. **Permissions split out (8.1b).** Three permissions leave broader ones, as in Koha:
    - **holds** (Koha `reserveforothers`): placing, cancelling and suspending a patron's holds at the desk; setting a checked-in Item aside for its hold stays circulation;
    - **fines** (Koha `updatecharges`): payments, write-offs, settlement by replacement or compensation, and voiding a credit;
    - **staff accounts** (Koha `permissions` and `staffaccess`): the profiles page and every staff account command.

    Migration 91 gives holds and fines to every account and profile with circulation, and staff accounts to every account and profile with administration, so no one loses what they could do. `elzevir init` and `elzevir add-staff` keep giving them along with circulation and administration; a profile then takes them away where the library wants.

    **News and pages (9.1a)** leaves administration the same way ([news and pages](../interface/news-and-pages.md), item 6; Koha `tools.edit_additional_contents`): migration 108 gives it to every account and profile with administration. **Purchase suggestions (11.1a)** leaves it too ([suggestions](../acquisitions/suggestions.md), item 23; Koha `suggestions.suggestions_manage`): migration 120 gives it to every account and profile with administration. **Currencies (11.3a)** leaves it as well ([budgets](../acquisitions/budgets.md), item 6; Koha `acquisition.currencies_manage`): migration 139 gives it to every account and profile with administration. **Budgets, funds and all funds (11.3b)** leave it too ([budgets](../acquisitions/budgets.md), items 12 and 15; Koha `acquisition.period_manage`, `budget_manage` and `budget_manage_all`): migration 142 gives them to every account and profile with administration. **Orders and all orders (11.4a)** leave it too ([orders](../acquisitions/orders.md), item 4; Koha `acquisition.order_manage` and `order_manage_all`): migration 190 gives them to every account and profile with administration. **Delete baskets (11.4a4)** leaves it too ([orders](../acquisitions/orders.md), item 7; Koha `acquisition.delete_baskets`): migration 203 gives it to every account and profile with administration. **Basket groups (11.4a6)** leaves it too ([orders](../acquisitions/orders.md), item 9; Koha `acquisition.group_manage`): migration 210 gives it to every account and profile with administration. **Library lists (9.8a)** leave cataloguing ([lists in the OPAC](../opac/lists.md), item 8; Koha `lists.edit_public_lists`): migration 155 gives them to every account and profile with cataloguing. **Labels and cards (9.14a)** leaves cataloguing ([labels](../catalog/labels.md), item 21; Koha `tools.label_creator`): migration 156 gives it to every account and profile with cataloguing. **Delete Items (9.6b1)** leaves cataloguing ([item batches](../catalog/item-batches.md), item 22; Koha `tools.items_batchdel`): migration 164 gives it to every account and profile with cataloguing.
11. **The writer checks.** Every command a staff member sends carries their account, and the writer refuses it (`NotPermitted`, with the permission it needs) when that account lacks the staff interface or the command's permission (`WriteCommand::permission`). A patron's record opens with circulation or patrons, as its pages do. The check reads the account's permissions in the command's own transaction, so a profile changed a moment before applies. Commands with no account (the command line, the nightly runs, the switch, and a patron's own requests on the OPAC and the API) are not staff requests and pass.
12. **The pages check.** Each staff page checks the same permission before it builds a command: the hold form of a patron's record needs holds, its account form needs fines, and the profiles page needs staff accounts. A staff member without them sees the record without those buttons, and a forged form gets 403.
13. **Creating an account (8.1c).** The profiles page creates a staff account with a login, a first password and the profile it follows, in one command (`staff.open_account`). A login has 1 to 64 ASCII letters, digits, dots, underscores or hyphens (the rule of `elzevir init` and `add-staff`) and is unique; a password has 8 characters to 1,024 bytes and is stored only as its Argon2id hash. The audit log records the login, never the hash.
14. **Disabling an account.** A disabled account keeps its login, profile, permissions and history (loans, notes and the audit log still name it), but it cannot log in, and the writer refuses its commands. Disabling ends its open sessions at once; enabling it gives everything back (`staff.set_active`). The login page says the account is disabled only after the right password, so it reveals nothing to someone guessing. Disabling the last enabled account that manages staff accounts is refused (item 6). Accounts are never deleted, because the history refers to them.
15. **Setting a password.** Whoever manages staff accounts sets a new password for any account, their own included (`staff.set_password`); the account's open sessions end, so the old password stops working everywhere. The audit log records the account, never the hash. Koha: `members/member-password.pl` with `staffaccess`.

16. **Koha's staff in the switch (8.1d).** `switch-from-koha` and `migrate-koha` read `borrowers.flags`, `borrowers.userid` and `user_permissions`, and give a staff account to each Koha patron who can log in to Koha's staff interface (`catalogue`, or `superlibrarian`). The patron still comes as a patron too ([koha-patrons.md](../migration/koha-patrons.md), item 18); the account is separate, as accounts made on the profiles page are.
17. **Which permissions.** An account gets a permission when Koha's `C4::Auth::haspermission` grants what Koha's own page for that work requires. `superlibrarian` grants everything, and a module's flag grants all its sub-permissions:

    | Permission | Koha requirement | Koha page |
    |---|---|---|
    | staff interface | `catalogue` | every staff page |
    | administration | `parameters.manage_circ_rules` | `admin/smart-rules.pl` |
    | staff accounts | `permissions` and `staffaccess` | `members/member-flags.pl` on a staff patron |
    | news and pages | `tools.edit_additional_contents` | `tools/additional-contents.pl` |
    | purchase suggestions | `suggestions.suggestions_manage` | `suggestion/suggestion.pl` |
    | currencies | `acquisition.currencies_manage` | `admin/currency.pl` |
    | vendors | `acquisition.vendors_manage` | `acquisition/vendors` |
    | contracts | `acquisition.contracts_manage` | `admin/aqcontract.pl` |
    | labels and cards | `tools.label_creator` | `labels/label-home.pl` |
    | delete Items | `tools.items_batchdel` | `tools/batchMod.pl` (delete) |
    | budgets | `acquisition.period_manage` | `admin/aqbudgetperiods.pl` |
    | funds | `acquisition.budget_manage` | `admin/aqbudgets.pl` |
    | all funds | `acquisition.budget_manage_all` | `admin/aqbudgets.pl` |
    | orders | `acquisition.order_manage` | `acqui/basket.pl` |
    | all orders | `acquisition.order_manage_all` | `acqui/basket.pl` |
    | invoices | `acquisition.edit_invoices` | `acqui/invoice.pl` |
    | reopen invoices | `acquisition.reopen_closed_invoices` | `acqui/invoice.pl` |
    | merge invoices | `acquisition.merge_invoices` | `acqui/invoice.pl` (merge) |
    | delete invoices | `acquisition.delete_invoices` | `acqui/invoice.pl` |
    | delete baskets | `acquisition.delete_baskets` | `acqui/basket.pl` (`cud-delete`) |
    | basket groups | `acquisition.group_manage` | `acqui/basketgroup.pl` |
    | cataloguing | `editcatalogue.edit_catalogue` | `cataloguing/addbiblio.pl` |
    | library lists | `lists.edit_public_lists` | `virtualshelves/shelves.pl` on a public list |
    | circulation | `circulate.circulate_remaining_permissions` | `circ/circulation.pl` |
    | holds | `reserveforothers.place_holds` | `reserve/request.pl` |
    | fines | `updatecharges.remaining_permissions` and `borrowers.edit_borrowers` | `members/pay.pl` |
    | patrons | `borrowers.edit_borrowers` | `members/memberentry.pl` |
    | report studio, SQL reports | `reports.create_reports` | `reports/guided_reports.pl` |
    | report export | `reports.execute_reports` | `reports/guided_reports.pl` |

    Koha permissions with no Elzevir work (the other acquisitions, suggestion and tool permissions, and the rest) give nothing.
18. **Profiles.** Accounts with the same permissions follow one profile. An existing profile with exactly those permissions is used; otherwise the switch creates `Koha 1`, `Koha 2` and so on, the most followed first, skipping names in use. The library renames them on the profiles page. Past 100 profiles (item 2), an account keeps its own permissions.
19. **Login and password.** The login is Koha's `userid`, and the password is Koha's bcrypt hash, which the staff login checks as the OPAC does ([koha-patrons.md](../migration/koha-patrons.md), item 12) until someone sets a new one (item 15). An account whose Koha password is missing or older than bcrypt comes without one, and logs in once a password is set for it.
20. **Left out and report.** An account does not come when its Koha patron cannot log in to the staff interface, has no `userid`, has a `userid` the Elzevir does not accept (item 13), or has a login already in use in the Elzevir, as `elzevir init`'s administrator may have. The report counts the accounts that came, the profiles created and reused, the accounts without a password, and each kind of account left out. It names no one. The `staff.migrate_koha` command goes to `audit_log` with the number of accounts only, never a login or hash.

Proof on the oracle on 2026-12-04: `tools/koha-parity/staff-permissions-setup.sql` added seven fictional staff members at `MAIN` with different module flags and sub-permissions. The switch brought the seven who can log in to Koha's staff interface (one was left out without `catalogue`), in six profiles. A desk day of 88 `may` steps (eight logins, one of them unknown, by the eleven permissions) gave the same answer on Koha (`C4::Auth::haspermission`) and on the Elzevir: 88 of 88 the same. The copy was restored after.

21. **Refused sign-ins are counted (W1-18).** The staff sign-in counts each attempt whose login and password are not accepted, in memory, under three keys: the pair of typed login and origin, the typed login alone, and the origin alone. The origin is the network address the connection comes from; the sign-in trusts no forwarding header, so everyone behind one tunnel or proxy shares an origin. An attempt refused for another reason (a disabled account, an account without the staff interface, storage unavailable) is not counted, because its password was right or was never judged.
22. **A growing wait, never a lock.** The first 4 refusals of a pair cost nothing. The 5th starts a wait of 30 seconds, and each further refusal doubles it (1, 2, 4, 8 minutes) up to **15 minutes**. A login alone and an origin alone start the same series at their **20th** refusal within 15 minutes, which slows guessing spread over many origins or many logins. While a wait runs, the sign-in refuses the attempt **without checking the password**, with status 429 and a `Retry-After` header; such an attempt neither counts nor extends the wait, so the right password enters as soon as the wait ends. A pair's count is forgotten after a sign-in, or 15 minutes after its last refusal and its last wait; the counts of a login alone and of an origin alone are forgotten 15 minutes after their first refusal, once any wait has ended.
23. **Nobody locks another person's desk.** A pair that signed in since the server started answers only for its own count: the waits of its login alone and of its origin alone do not apply to it. Someone guessing an administrator's password from elsewhere therefore cannot keep the administrator's usual workstation out. Behind a shared origin the pair is shared too, and the wait reaches everyone who uses that login through it; it still ends by itself within 15 minutes.
24. **The same answer for every login.** A login that does not exist is counted, waits and answers exactly as one that exists, after the same password work (`elzevir_app::staff::log_in` checks a decoy hash). The page says "Invalid username or password" and, from the 5th refusal on, how long to wait; while waiting it says how long is left and that the password was not checked.
25. **Audit.** Each counted refusal goes to `audit_log` as `staff.sign_in_refused`, with no actor: the account's id when the login exists (never the typed login, which may be a password typed into the wrong field), the origin, the pair's count, the wait it started in seconds, and how many attempts were refused unchecked during the previous wait. Attempts refused during a wait write no row of their own, so that a flood cannot grow the log faster than the waits allow.
26. **Limits.** The counts are lost when the server restarts. At most 10,000 keys are followed; past that, the keys already followed keep counting and new ones are not followed until old ones are forgotten. The numbers are fixed for now: they become choices of the "Staff and access" policy with the choice registry (evolution roadmap). The patron sign-in keeps its own rule ([patron account](../opac/patron-account.md), item 7).
27. **A refusal by permission explains itself (W1-2).** A signed-in staff member who opens, with `GET`, a staff address their permissions do not cover gets the refusal page in the staff frame, with the header working, and the status stays 403. The page states four things: the fact (this account, by its login, may not open the screen, named when the header's registry knows it), the value (the permission the screen asks for, by the name the profiles page gives it; "one of" when any of several opens it), the source (the profile the account follows, or "its own permissions" when it follows none, and the profiles that have the permission, or that no profile has it yet), and the next step (ask whoever manages staff accounts for one of those profiles; a link back to the home). It never lists accounts or logins other than the reader's own.
28. **Where the permission's name comes from.** From the screen itself when its handler states it, and otherwise from the header's registry ([interface](../../UI_BIBFRAME_INTERACTION_SPEC.md) §22 item 5): the entry whose address covers the address asked, and the permissions that, added alone to the account, make that entry appear. So the page and the menu cannot disagree. When neither source explains the refusal (a screen inside an area the account does see, or a rule that is not a permission), the page says that the account's permissions do not cover the screen and names no permission: it never guesses.
29. **Refusal comes before existence.** The answer to an address of a record the account may not see is the same whether the record exists or not: the same status and the same page, which does not repeat the address.
30. **Parts of a page.** A partial request (`HX-Request`) that is refused gets the same sentence as a single alert paragraph, not a whole page. Only a request that asks for HTML by name (`Accept: text/html`, as a browser opening a page sends) gets the page: the requests of scripts and downloads, and every method other than `GET`, keep the bare status.

## 2. Edge cases

1. Two profiles whose names differ only in case: the second is refused as a name in use.
2. A name of spaces only, or longer than 80 characters: refused before the writer.
3. A form that names an unknown permission, profile or account: 400 for a malformed form, and a refusal for an id that no longer exists.
4. The last administrator gives themselves a profile without administration, or removes administration from the profile they follow: refused (item 6).
5. Giving an account the profile it already follows: accepted, and no account changes.
6. Removing a profile no account follows: accepted.
7. A staff member with circulation but not fines pays a debt, or with circulation but not holds places a hold: 403 from the page, and `NotPermitted` from the writer if the command is sent another way.
8. A login with a space or an accent, a login already in use, or a password of 7 characters: refused with a message, and nothing is created.
9. Someone who manages staff accounts disables their own account while another account also manages them: accepted, and their session ends.
10. A Koha account with `circulate` and `borrowers` but not `catalogue`: left out, because it cannot log in to Koha's staff interface either.
11. A Koha account with the `updatecharges` flag but not `borrowers.edit_borrowers`: no fines, because Koha's payment page needs both.
12. A Koha account with `permissions` but not `staffaccess`: no staff accounts, because Koha lets it manage the permissions of patrons only, not of staff.
13. A Koha `userid` that is an e-mail address: left out as a login the Elzevir does not accept; the library opens the account on the profiles page.
14. `migrate-koha` run twice on the same dump: the second run finds every login in use and adds nothing.
15. Six requests with a wrong password sent at the same instant for one pair: each is counted before its password is checked, so at most the first five are checked and the rest wait (item 22).
16. The right password during a wait: refused unchecked, and accepted once the wait ends (item 22).
17. A login longer than 64 bytes, or empty: no account can have it (item 13); all such attempts from one origin share one count.
18. A request with no known origin (a test harness without a connection): counted under one "unknown origin" key.
19. An account with no permission besides the staff interface opens an administration screen: the refusal page, in the frame, naming the permission and the profiles that have it (item 27).
20. A refused address whose area the account does see, such as a payment receipt for someone with patrons but not circulation: the page without a permission name (item 28).
21. The profiles cannot be read: the page goes out without the lines about profiles.

## 3. Origin in Koha

Koha has no profiles. Each staff account holds its own permissions:

- `borrowers.flags` is a bit mask of the modules of `userflags` (bit 0 `superlibrarian` gives everything; bit 2 `catalogue` is needed to log in to the staff interface);
- `user_permissions` holds the sub-permissions of `permissions` for the modules whose bit is off;
- `C4::Auth::haspermission` reads both on every request, so a change takes effect on the next page;
- `members/member-flags.pl` needs the `permissions` flag (and `staffaccess` for a staff patron) and can give any permission to any account, its own included.

The Elzevir keeps per-account permissions for the accounts with no profile (item 3) and adds the profile as the way to give them, as the gap inventory asks (A9). Item 6 is an improvement: Koha lets the last superlibrarian remove their own flag. Staff accounts are outside the parity areas.

**Failed sign-ins (items 21 to 26).** Koha counts wrong passwords in `borrowers.login_attempts` and, with the `FailedLoginAttempts` preference set, `Koha::Patron::account_locked` refuses the account from that number on until staff or a password reset clears it (`C4::Auth::checkpw_internal`). The lock is by account only, so anyone who knows a login can lock it, an administrator's included. The Elzevir counts by account and by origin and answers with a wait that grows and ends by itself (proposal S-SEG-14 of the v7.5 audit): guessing is slowed as much, and no account is taken from its owner. Koha's administrative lock (`login_attempts` of -1) corresponds to disabling the account (item 14).

## 4. Out of scope

- Deleting records: the Elzevir has no command for it yet (Koha `editcatalogue.delete_all_items`). Deleting Items is not out of scope: the batch deletion exists (`crates/elzevir-app/src/item_deletion.rs`) behind its own permission (`DeleteItems` in `crates/elzevir-app/src/staff.rs`; the "delete Items" row of the table in item 17).
- Permissions by branch (Koha's `IndependentBranches` and `view_borrower_infos_from_any_libraries`).
- Renaming a staff account.
- Koha's per-library staff restrictions and its locked accounts (`login_attempts`): an account comes enabled.
- Two-factor authentication for staff (out of Phase 8).
