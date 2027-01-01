# Identity port

Every sign-in of staff and patrons goes through one port, which separates **who the person is** from **how they proved it**. Today the port has one provider, the local password. This is roadmap item `W2-36` of [doc 03](../../architecture/03-reconstruction-strategy.md) (proposal S-UNI-01, step 1, of the v7.5 audit); it prepares institutional identity (`U-01`) and changes nothing a person can see.

## 1. Behavior

1. **One question.** An entry hands the port a *proof* and receives an identity or a refusal. The port is `elzevir_app::identity::IdentityProvider`, with one method for staff accounts and one for patrons. The entry does not read the stored password and does not know how the proof was checked.
2. **The proof.** Today there is one kind: a name (the staff login, or the patron's card number) and a password. Another provider adds its own kind of proof. A proof never shows its password in debug output.
3. **The local provider.** `LocalIdentities` answers with the accounts and passwords the Elzevir keeps, by the rules already written: for staff, [staff profiles](staff-profiles.md), items 14, 19 and 24; for patrons, [patron account](../opac/patron-account.md), items 1, 4a, 6 and 8. Where the institution has no patron accounts, no patron proof is accepted.
4. **Proving is not being admitted.** Whether a proven staff account may enter is the library's rule, not the provider's: a disabled account and an account without the staff interface are refused, in this order and only after the proof is accepted (`StaffAccount::admitted`). Every provider answers through it, so that no other proof opens a door the library closed.
5. **What stays with the entry.** The counting of refusals and their waits (staff profiles, items 21 to 26; patron account, item 7), the session or token, the audit row and the words of the answer. Refusals reach the entry as the same values as before, so each one answers as it did.
6. **The entries.** The staff sign-in (`POST /equipe/login`), the patron sign-in (`POST /conta/entrar`), the API's patron token (`POST /api/v1/patron/tokens`) and the login of a SIP2 terminal ([SIP2](../circulation/sip2.md)).

## 2. Edge cases

1. Unknown name, or a patron without a password: the same refusal as a wrong password, after the same password work.
2. A disabled staff account with the wrong password: refused as a wrong password, so the answer does not tell that the account exists.
3. A patron whose hash came from Koha: the sign-in replaces it, as before; a check that only reads does not.
4. Storage unavailable: a refusal of its own, which the entries do not count as a wrong password.

## 3. Origin in Koha

`C4::Auth::checkpw` tries LDAP, CAS, Shibboleth and the local password one after another inside the same function, and the pages of `Koha::Auth::Identity::Provider` (OpenID Connect and OAuth) enter by another way. The Elzevir puts the providers behind one port instead. No rule changes, and sign-in is not a parity area.

## 4. Out of scope

- Any provider other than the local one, matching by an external identifier, and what to do with a person who has no record: `U-01`, by [ADR 0049](../../adr/0049-institutional-identity.md). A provider can already be registered and tested, without signing anybody in ([institution's login](institutional-login.md)).
- A second factor for staff, which comes after the identity is proved ([second factor](second-factor.md)).
- **Checks of the local password that are not sign-ins.** The patron's password in the SIP2 patron messages, the password asked again before the download of the Privacy page, and the change of one's own password compare the password the Elzevir keeps, by definition. What they do for a person without a local password is decided with `U-01`.
