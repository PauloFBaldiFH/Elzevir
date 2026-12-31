# ADR 0049: The institution signs people in, and the library decides who they are

- **Status:** accepted (Paulo, 2026-12-31).
- **Cards:** `U-01`; it also prepares `U-02` and `U-04`. Roadmap work `T-ADR-08`.
- **Basis:** the [identity port](../specs/operations/identity.md) (`W2-36`), the
  [external identifier](../specs/circulation/patrons.md) of a patron (`W2-37`), Koha
  26.05.06, [OpenID Connect Core 1.0](https://openid.net/specs/openid-connect-core-1_0.html)
  and [RFC 9700](https://www.rfc-editor.org/rfc/rfc9700.html).

## Context

A university already has a sign-in for its people. It wants them to use it in the library,
and it wants whoever leaves to stop entering without anybody telling the library.

Elzevir has one provider behind its identity port, the local password. The port separates
the proof from the admission: the provider says who someone is, and the library's own
rules say whether that person enters.

Koha has two generations of this. LDAP, CAS and Shibboleth are tried inside
`C4::Auth::checkpw`. OAuth and OpenID Connect are registered on a page
(`Koha::Auth::Identity::Provider`), with a rule for each e-mail domain. The person is found
at every sign-in by e-mail, user name, or card number, and may be created on the spot.

Two facts weigh on the decision:

- **An e-mail is not an identity.** The standard says that only the issuer and the subject
  (`iss` and `sub`) together identify a person, and that an e-mail, a user name, or a name
  must not be used for it, because each may change or go to someone else (section 5.7).
  [Google](https://developers.google.com/identity/openid-connect/reference) and
  [Microsoft](https://learn.microsoft.com/entra/identity-platform/claims-validation)
  say the same of their own.
- **The Brazilian academic federation (CAFe) is built on SAML.** Its version over OpenID
  Federation is
  [described as the next one](https://sol.sbc.org.br/index.php/sbseg_estendido/article/view/44475)
  in a paper of 2026. OpenID Connect serves an institution with Google Workspace,
  Microsoft Entra ID, Keycloak, or a CAS server that speaks it. One that has only CAFe
  needs a bridge of its own, or the protocol named in item 17.

## Decision

### The provider

1. **OpenID Connect first**, by the authorization code flow with PKCE, `state` and `nonce`.
   The library registers up to 5 providers, each with a name for the button, the issuer
   address, the client identifier, and where it is offered: staff, OPAC, or both.
   Everything else is read from the provider's own configuration document.
2. **The answer is checked whole.** The signature against the provider's keys, with a closed
   list of algorithms (`RS256` and `ES256`), the issuer, the audience, the validity, and the
   `nonce`. An attempt is of one browser and one provider, is used once, and ends in
   10 minutes. Each provider has its own return address, and an answer that names another
   issuer is refused.
3. **Only people of the institution.** A provider that also serves other organizations asks
   for the organization accepted: the `hd` claim at Google, the `tid` claim at Microsoft.
   Without it, the screen refuses to turn such a provider on.
4. **The client secret goes to a secret file on the server**, by the store that ADR 0028
   made for the AI key. It is never in the database, in the History, in a log, or on the
   screen after it is saved.
5. **Addresses are `https`.** One on the library's own network, common on a campus, needs
   the same tick that the catalog servers have. The return address comes from the public
   address in the configuration, never from the request.

### From the institution's person to the library's

6. **A link is stored**: provider, issuer and subject, to one staff account or one patron.
   After the first sign-in only the link is read, so a changed e-mail loses nobody and an
   e-mail given to someone else opens nothing.
7. **The first sign-in of a patron** finds the record by one field the library chooses for
   that provider: the external identifier (recommended), the card number, or the e-mail.
   The e-mail counts only when the provider says it is verified and exactly one patron has
   it. Nothing found, or more than one, links nobody and says to go to the desk.
8. **A staff account is linked by a person, never by a coincidence.** Whoever manages staff
   accounts creates a link of one use for the account, valid for 7 days, or the person
   links their own account while signed in with the local password. A provider never creates
   a staff account and never gives a permission.
9. **Who has no record at the library.** The library chooses, for each provider:
   - **refuse** and say to go to the desk (the start);
   - **send a registration request**, filled in, to the queue the staff already answer;
   - **register at once**, in a branch and a category it names, as Koha allows.
10. **Updating the record at each sign-in** (Koha: `update_on_auth`) is a choice, off at
    first, over a list of fields the library ticks among name and e-mail. It never touches
    category, branch, validity, restrictions, or the number of item 7.

### The local password

11. **The library chooses, for staff and for patrons apart**, whether the local password goes
    on working beside the institution's sign-in or only the institution's is accepted (Koha:
    `staffShibOnly`, `OPACShibOnly`). In the second case an account already linked no longer
    enters by password. Without this, whoever left would go on entering by the old password,
    and the screen says so while the first choice is in force.
12. **There is always a local way in.** At least one enabled account that manages staff
    accounts is marked **emergency access**. It keeps its local password whatever item 11
    says. "Only the institution" cannot be turned on without one, and the writer refuses to
    disable the last one, or to take its mark or its permission away. Its sign-ins are
    always recorded.
13. **With the provider down**, nobody new enters by it, the page says so and offers the
    local sign-in, and who is already in goes on working. The desk serves patrons as always,
    because reading a card is not a sign-in.
14. **Whoever leaves stops entering.** The provider refuses the next sign-in, and Elzevir
    asks it again at the latest 12 hours after the last one: a session opened by a provider
    never lasts longer, used or not. Disabling the account in Elzevir ends its sessions at
    once, as today. The loans and debts of a patron who left stay.

### Where a password is asked again

15. **An act that asks for the password again** (downloading one's data, asking for erasure,
    authorizing an exception at another person's desk) asks for a new sign-in at the provider
    instead, for that act only, and checks when it happened (`auth_time`). A provider that
    does not say when is not accepted for these acts. An exception
    authorized this way leaves the session of the desk as it was.
16. **Shared computers.** The OPAC asks the provider for the password every time
    (`prompt=login`) and, on leaving, also signs the person out of the provider when it
    offers that. Not every provider honors both, so the test of item 18 tells what this one
    did.
    - **SIP2 and the patron API** keep comparing the local password. A patron without one is
      answered as having no valid password, as today. The accounts of self-check terminals
      stay local, always.

### Around it

17. **SAML is the next protocol, in a card of its own**, behind the same links and the same
    choices. CAS and LDAP follow only when a library that uses Elzevir has nothing else. An
    identity is never read from a header that a web server put in the request.
18. **It is turned on after a test.** The screen signs the administrator in at the provider
    without changing anything, and shows what came: which field would match, and what is
    missing. History keeps who changed what, without the secret.
19. **From Koha**, the switch brings each OpenID Connect provider with its matching field and
    domain rules, turned off and without the secret, for review and test. An e-mail domain
    rule becomes the accepted organization only when somebody confirms it.

## Alternatives considered

**A. Match by e-mail at each sign-in, as in Koha.** It is the easiest to start and hands a
record to whoever receives a recycled address. Kept only for the first sign-in, by choice.
**B. SAML first, for CAFe.** It reaches the federation today. It also brings signed XML,
the harder of the two to check safely, and a contract with the federation, before any
library asked for it. **C. A sign-in program in front of Elzevir** that passes the person in
a header. Little code here, one more program for a library with no technician, and a wrong
setting there opens everything here. **D. Only LDAP.** Elzevir would receive the
institution's password itself, and there would be no second factor of the institution.
**E. OpenID Connect behind the existing port, with stored links (chosen).**

For the check of item 2, two ways were compared:

- the crate [`openidconnect`](https://crates.io/crates/openidconnect) 4.1.1 (MIT), which
  brings `oauth2`, `rsa`, `p256`, `p384`, `ed25519-dalek` and `chrono`, among others;
- a small module over `ring`, `ureq` and `serde_json`, which are already in the tree, with
  the two algorithms and one flow.

The recommendation is the crate if `cargo deny` passes and its transport accepts our `ureq`
client: the checks have been read by many more people than ours would be. The pull request
that brings it records the measure, and falls back to the module only with the reason.

**Measured on 2026-12-31: the module.** The crate worked with our `ureq` client and passed the
licences and the sources. It takes the time from `chrono`, so a clock given to it, which every
test of a validity needs, makes `chrono` a direct dependency of ours, and `cargo deny` 0.22.2,
the version of the CI, refuses that: the crate is marked as unmaintained
([RUSTSEC-2026-0543](https://rustsec.org/advisories/RUSTSEC-2026-0543)), with no version to go
to. As a dependency of a dependency it passes, so the way around would have been to build that
time without naming its type. It also brought 31 packages the tree did not have. The module is
`elzevir-identity`: it adds no package, leaves every signature to `ring`, and has a test in
which only one check fails at a time, besides the signed example of RFC 7515. What is lost is
the reading of many people, so its code is kept small and is read alone in its pull request.

## Consequences

- One migration for providers and links, and one more for the mark of emergency access. They
  take the next free numbers when written.
- The [identity port](../specs/operations/identity.md) gains a second kind of proof.
  Admission (`StaffAccount::admitted`), waits, sessions and the History stay as they are.
- The link is personal data of the patron. It goes in the copy of their data, and leaves with
  anonymization and with deletion. A merge keeps the links of both records.
- The known deviations from Koha, each with its reason, are written with the code: the stored
  link, no staff account created by a provider, and the longest session.
- `AllowPKIAuth` stays deferred, as the preference triage says.

## Pull requests

| # | What | Why it is apart |
|---|---|---|
| 1 | Links, emergency access and the choice of item 11, with the local password only | The guard against locking everybody out is on `main` before anything can lock |
| 2 | The provider: registration, secret, test, and the checks of item 2 | It is where an error is most serious, so it is read alone. Nobody can sign in by it yet |
| 3 | Staff sign-in and the acts of item 15 for staff | |
| 4 | Patrons: first sign-in, who has no record, the acts of item 15, and the switch from Koha | |

## Proof required

A simulated provider, in the tests, signs each kind of answer. Every check of item 2 has a
test in which only that check fails and nobody enters. With the simulated provider stopped,
the emergency account enters and an open session goes on. A person removed from the provider
does not enter again, and an open session ends by the limit, with an injected clock. The last
emergency account cannot be lost by any command. Two patrons with one e-mail link nobody. An
e-mail that passes to another person opens neither record. No page, log, or History line has
the secret. A real provider needs an account that belongs to a library, so until one tests
it the card closes at **N2, awaiting N4**.
