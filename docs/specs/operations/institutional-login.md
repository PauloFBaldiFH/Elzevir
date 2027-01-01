# Institution's login

A university or a city often has a sign-in of its own. This specification says how a library registers it in Elzevir and proves that it works. It carries out [ADR 0049](../../adr/0049-institutional-identity.md) (card `U-01`), and how the staff enter by it. The [emergency access](staff-profiles.md) (items 62 to 67) is what lets the library back in when it fails. The choice of accepting nothing else, and the patrons, come in the parts that follow.

The protocol is OpenID Connect, by the authorization code flow. "Provider" here is the institution's sign-in; the screen calls it "institution's login".

## 1. The registration

1. **The page.** `/equipe/admin/login-da-instituicao`, under Administration, lists the providers by name, each with its address and where it stands: without a secret, not tested since the last change, or tested and when. There are at most 5. A number is never used again after a provider is removed, because it is in the address registered at the institution.
2. **Who.** It takes both **staff accounts** and **system**. Whoever registers a provider decides who may later enter as anybody, so either one alone is not enough. The writer checks again.
3. **The address** is the provider's *issuer*, and the only one typed: every other address is read from the provider's own document. It is `https`, in lower case, without a query, a fragment, a user, or the document's own path. Each refusal says which of these it was. The pair of address and client identifier is of one provider only, and so is the name.
4. **Only people of the institution.**
   - *Google* signs in any Google account, so the library writes the domains accepted, up to 10, and the answer must name one of them in `hd`.
   - *Microsoft* is accepted only with the number of the institution in the address, and the answer must name it in `tid`. The addresses `common`, `organizations` and `consumers`, a domain in place of the number, and the tenant of personal accounts are refused.
   - Services where anybody makes an account and nothing says who is of the institution (Apple, Facebook, LinkedIn, GitLab.com, Yahoo and Microsoft's personal accounts) are refused.
   - At any other address, being signed in is being of the institution. The domains are not kept, because there they would check nothing.
5. **The own network.** Elzevir talks only to public addresses unless the library ticks that the provider is on the institution's own network. The certificate is checked in both cases, no redirection is followed, an answer is read up to 1 MiB, and each request has 10 seconds.
6. **The secret** is in a file of its own in the `sign-in-secrets` folder of the data folder, by the rules of the passwords of servers ([copy cataloging](../catalog/copy-cataloging.md), items 10a to 11c). The database has the name of the file, drawn at random. No backup, export, History, log, page or error has the secret. The field is always blank, and blank keeps the one kept, while the address and the client identifier are the ones it was typed for; if either changes, it is asked for again. A library restored from a backup is asked for it too.
7. **History.** Registering, changing, removing and each test that worked are in the History of the provider, with who and when. A change shows each field before and after; the secret shows only that it changed.

## 2. The conversation

8. **An attempt.** It begins with the provider's document and its keys, which must name the very address that was typed. The browser goes to the provider with the code flow, PKCE (`S256`), a `state` and a `nonce`, and comes back to `/equipe/entrar/{number}`, under the address the staff open (item 11). The attempt waits in memory for 10 minutes, is of one provider at one version and of the browser that began it (by a cookie), and is used once. At most 500 wait at a time, and the oldest gives way.
9. **The answer is checked whole**, and any failure proves nobody:

   | Check | Refused when |
   |---|---|
   | Issuer of the return (RFC 9207) | it names another, or is missing although the provider says it sends it |
   | Algorithm | it is not `RS256` or `ES256` |
   | Signature | it does not match the provider's keys, read again at most once a minute when the key is unknown |
   | Issuer | it is not the address typed |
   | Audience | it is not only this client, or `azp` names another |
   | Time | it is past its validity, or was made in the future, with 2 minutes for clocks that differ |
   | Nonce | it is not the one of this attempt |
   | Organization | it is not the one of item 4 |

10. **What is read of the person.** The issuer and the subject say who it is. The name, the e-mail with whether it was verified, and the user name come from the signed answer or, when they are missing there, from the provider's address for them, which must speak of the same subject. An e-mail not said to be verified counts as not verified.
11. **The address of the staff.** The provider sends the browser back only to an address registered there, so it never comes from the request. It is `server.staff_address` of the server's configuration, or else what `server.public_address` and the staff topology say ([configuration](configuration.md), item 2). Without either, the page says what is missing and offers no test.

## 3. The test

12. **It is a real sign-in that opens nothing.** The administrator goes to the provider, which is asked for the password even of whoever is already signed in there, and comes back. The page shows, once, what came: name, e-mail and whether it was verified, user name, number of the person, whether the provider says when the password was typed, and whether it ends its own session when asked. Nothing of the person is kept, and the History says only that the test worked.
13. **What the test counts for.** A change of the address, the client, the domains, the own network or the secret takes the test away; a change of the name does not. A provider changed while the test went on keeps no result.
14. **A failure says what to do.** Each kind of failure has its own words: no answer, a certificate that is not trusted, an address inside a private network, an address that is not a provider's, a provider that says it is another, a client that was not accepted, an error the provider named by its code, and each check of item 9. Text that came from outside is shown only when it is a code of the standard, or the address the provider gives itself, cut to a short length.

## 4. The staff enter by it

15. **Offering it.** On the page of a provider whose test holds, a button offers it to the staff, and another takes it back. From then on the sign-in page has a link with its name below the password form. A change that takes the test away (item 13) hides the link until the test passes again, and the page of the provider says so. The password kept here goes on working beside it.
16. **An account is linked by a person, never by a coincidence.** A provider that proves somebody without a link opens nothing: the page says that the institution confirmed who they are, that no account of the library is linked to them, and the two ways to link one. Nobody is found by e-mail, user name or name, and no account is created. A link says that this subject, at this provider, is this account. A person of a provider is of one account, and an account has one person at each provider.
17. **Linking one's own account.** Signed in, the person opens "My sign-in" from "My preferences" and follows the link of the provider. The provider asks for the password of there. Back here, the page shows who came and asks for the **password of here**, which counts as in any sign-in (staff-profiles.md, items 21 to 26). Only then is the link kept. An open session left alone at a desk therefore links nobody.
18. **An invitation.** Whoever keeps the staff accounts makes, on the page of an account, an address of one use, valid for 7 days, and gives it to the person. It is shown once; the database keeps only its digest. Making another, or taking it back, ends the one before. Whoever opens it sees the login it is for, goes to the provider, and on the way back confirms that they are who came. It asks for no password of here, because it is made for an account without one that is known. It is refused for a disabled account, and under the protection of the accounts with the system permission (staff-profiles.md, item 48a) and of those beyond the branches and the permissions of who asks (item 48b) as a new password is: whoever holds the address enters by the account.
19. **Undoing a link.** The person undoes their own under "My sign-in", and whoever keeps the accounts undoes any on the page of the account, which also ends its open sessions, as a new password does, and under the same protections.
20. **What a provider with links accepts.** The address and the client identifier of a provider with linked accounts do not change, because the same number may be of somebody else at another address, and some providers give each client numbers of its own. The refusal says how many are linked and to register the new one beside it. Removing a provider undoes its links and ends the sessions opened by it; the page says how many before.
21. **The library's own refusals hold.** A disabled account, and one without the staff interface, do not enter, with the same words as by password. So do the branch asked at the sign-in and the network of the branch (staff-profiles.md, items 57 to 60): when the library asks for the branch, it is asked on the way back, once, within 10 minutes.
22. **The session.** One opened by a provider ends 12 hours after it began, used or not, besides the time without use the library chose: whoever left the institution stops entering here at most 12 hours after. At each sign-in the provider is asked for the password even of whoever is signed in there, because desks share computers and leaving Elzevir does not leave the provider.
23. **What is kept.** Each sign-in recorded says by which provider it was (staff-profiles.md, item 25a). The History of the account has the invitation, the link and its end, with the provider; the number of the person at the provider is not shown there.
24. **With the provider down**, the sign-in page says that it did not answer and keeps the password form. Whoever is in goes on working.
25. **Attempts without end.** Beginning one takes no account, so what the provider says about itself is asked at most once in 10 minutes, and when 500 attempts wait, the oldest of the origin with the most of them gives way.

## 5. Edge cases

1. Two people change the same provider: the second is refused, sees which fields differ, and what was typed stays.
2. The provider is removed while its page is open: the list says so, and nothing changes.
3. Somebody sends the administrator the end of an attempt begun in another browser: refused, and the attempt still waits for its own browser.
4. The return is opened twice: the second time says the test was not completed.
5. The session of the operator ended while they were at the provider: the return asks for the sign-in, and the attempt ends by its time.
6. The provider changed its keys since they were read: they are read again, at most once a minute.
7. The file of the secret disappears between the two halves of the test: the result is not kept.
8. This server has no system certificates: the page works, and says why nothing can be tested.
9. The staff open Elzevir at a listener of its own, or at the protected address of the library's network ([access-addresses.md](access-addresses.md), §8): nothing tells its address, so `server.staff_address` has to be written.
10. An invitation is opened after its 7 days, twice, or after another took its place: the page says it is no longer valid and whom to ask.
11. The person of the provider is already linked to another account: refused, without saying to which.
12. The account is linked by somebody else while its invitation is open: the second is refused.
13. The session ended while the person linked their own account: they sign in and begin again.
14. An account is disabled between the provider and the way back: it does not enter.

## 6. Origin in Koha

`admin/identity_providers.pl` and `Koha::Auth::Identity::Provider` (OAuth and OpenID Connect), with `Koha::Auth::Client`. Differences, each for a reason:

- Koha asks for each address of the provider and for a mapping of fields as free JSON; here the provider's own document says the addresses, and the fields are those of the standard.
- Koha keeps the secret in the database, inside that configuration; here it is in a private file and never shown.
- Koha trusts the connection to the provider for the identity token and also accepts plain OAuth, which is not made to say who somebody is; here only a whole and signed answer counts.
- Koha has no test.
- Koha finds the person at each sign-in by e-mail, user name or card number, and may create the account. Here the staff have a stored link that a person made (ADR 0049, items 6 and 8), because each of those may be given to somebody else.
- Koha's session by a provider lasts as any other. Here it lasts 12 hours at most (ADR 0049, item 14).

## 7. Out of scope

- The choice of accepting nothing else, the authorization of an exception at another person's desk by the provider, and the patrons: the next parts of `U-01`. Until then an exception is authorized by the password kept here.
- Bringing the providers of a Koha: the last part of `U-01`.
- SAML, CAS and LDAP (ADR 0049, item 17).
