# Staff profiles

A staff profile is a named set of permissions that the library edits and gives to staff accounts, so that a desk team, a cataloguing team and an administrator each have their own set without ticking permissions account by account. This is task 8.1 of [doc 03](../../architecture/03-reconstruction-strategy.md) (gap G5, inventory item A9 of the [cutover gaps](../migration/gaps.md)).

Task 8.1 is delivered in three parts:

- **8.1a** (this part): the registry of profiles, giving a profile to an account, and the page that does both (items 1 to 9).
- **8.1b**: permissions finer than today's (for example, circulation without fines, or cataloguing without deleting), checked by the writer for every command and by every staff route, with a test per permission.
- **8.1c**: the switch maps Koha's `flags` and `user_permissions` to profiles and staff accounts, with a proof on the oracle.

## 1. Behavior

1. **Permissions.** A permission names what a staff member may do. The set is fixed by the Elzevir (`elzevir_app::staff::Permission`): staff interface, administration, cataloguing, circulation, patrons, and the three report permissions. A profile is made of these; the library cannot invent permissions, because each one must be checked by code.
2. **Profile.** A profile has:
   - a name of 1 to 80 characters, with spaces at the ends trimmed, no control characters, and unique in the institution without regard to case;
   - a set of permissions, which may be empty.

   The institution holds at most **100 profiles**.
3. **An account and its profile.** A staff account either follows one profile or keeps its own permissions. Accounts made before profiles existed, and accounts made by `elzevir init` and `elzevir add-staff`, keep their own permissions until someone gives them a profile. Giving a profile replaces the account's permissions with the profile's; there is no mix of both.
4. **Editing a profile.** Saving a profile's permissions changes every account that follows it, in the same transaction. Renaming a profile changes nothing else.
5. **Removing a profile.** A profile that any account follows cannot be removed; the refusal says how many accounts follow it.
6. **Keeping one administrator.** A change that would take away the last account holding both staff interface and administration is refused, whether it edits a profile or gives one to an account. An institution that has no such account yet (made by hand) may still change its profiles. Otherwise the library could lock itself out of this page and need the command line to come back.
7. **When it takes effect.** On the next request. The writer returns the accounts whose permissions changed, and the staff interface updates their open sessions at once; a session whose account lost the staff interface is ended.
8. **Page.** `GET /equipe/admin/perfis` lists the profiles, each with its permissions as boxes to tick and the number of accounts that follow it, a form for a new profile, and the staff accounts with the profile each follows (or "own permissions"). `POST /equipe/admin/perfis` saves, removes or gives a profile. Every `POST` carries the session CSRF token. The page needs the administration permission (8.1b gives it a permission of its own); without it, the answer is 403.
9. **Audit.** The `staff.save_profile`, `staff.remove_profile` and `staff.give_profile` commands go to `audit_log` with the person who ran them.

## 2. Edge cases

1. Two profiles whose names differ only in case: the second is refused as a name in use.
2. A name of spaces only, or longer than 80 characters: refused before the writer.
3. A form that names an unknown permission, profile or account: 400 for a malformed form, and a refusal for an id that no longer exists.
4. The last administrator gives themselves a profile without administration, or removes administration from the profile they follow: refused (item 6).
5. Giving an account the profile it already follows: accepted, and no account changes.
6. Removing a profile no account follows: accepted.

## 3. Origin in Koha

Koha has no profiles. Each staff account holds its own permissions:

- `borrowers.flags` is a bit mask of the modules of `userflags` (bit 0 `superlibrarian` gives everything; bit 2 `catalogue` is needed to log in to the staff interface);
- `user_permissions` holds the sub-permissions of `permissions` for the modules whose bit is off;
- `C4::Auth::haspermission` reads both on every request, so a change takes effect on the next page;
- `members/member-flags.pl` needs the `permissions` flag (and `staffaccess` for a staff patron) and can give any permission to any account, its own included.

The Elzevir keeps per-account permissions for the accounts with no profile (item 3) and adds the profile as the way to give them, as the gap inventory asks (A9). Item 6 is an improvement: Koha lets the last superlibrarian remove their own flag. Staff accounts are outside the parity areas.

## 4. Out of scope

- Permissions by branch (Koha's `IndependentBranches` and `view_borrower_infos_from_any_libraries`).
- Staff accounts on the page beyond giving a profile: creating, renaming, disabling and resetting passwords stay in the command line until task 8.1b.
- Two-factor authentication for staff (out of Phase 8).
