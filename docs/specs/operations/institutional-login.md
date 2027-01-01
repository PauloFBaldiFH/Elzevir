# Institution's login

A university or a city often has a sign-in of its own. This specification says how a library registers it in Elzevir and proves that it works. It carries out [ADR 0049](../../adr/0049-institutional-identity.md) (card `U-01`), and how the staff enter by it. The [emergency access](staff-profiles.md) (items 62 to 67) is what lets the library back in when it fails.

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

12. **It is a real sign-in that opens nothing.** The administrator goes to the provider, which is asked for the password even of whoever is already signed in there, and comes back. The page shows, once, what came: name, e-mail and whether it was verified, user name, number of the person, the names of the other fields that came (by which the library picks the one of item 26), whether the provider says when the password was typed, and whether it ends its own session when asked. Nothing of the person is kept, and the History says only that the test worked.
13. **What the test counts for.** A change of the address, the client, the domains, the own network or the secret takes the test away; a change of the name does not. A provider changed while the test went on keeps no result.
14. **A failure says what to do.** Each kind of failure has its own words: no answer, a certificate that is not trusted, an address inside a private network, an address that is not a provider's, a provider that says it is another, a client that was not accepted, an error the provider named by its code, and each check of item 9. Text that came from outside is shown only when it is a code of the standard, or the address the provider gives itself, cut to a short length.

## 4. The staff enter by it

15. **Offering it.** On the page of a provider whose test holds, a button offers it to the staff, and another takes it back. From then on the sign-in page has a link with its name below the password form. A change that takes the test away (item 13) hides the link until the test passes again, and the page of the provider says so. The password kept here goes on working beside it.
16. **An account is linked by a person, never by a coincidence.** A provider that proves somebody without a link opens nothing: the page says that the institution confirmed who they are, that no account of the library is linked to them, and the two ways to link one. Nobody is found by e-mail, user name or name, and no account is created. A link says that this subject, at this provider, is this account. A person of a provider is of one account, and an account has one person at each provider.
17. **Linking one's own account.** Signed in, the person opens "My sign-in" from "My preferences" and follows the link of the provider. The provider asks for the password of there. Back here, the page shows who came and asks for the **password of here**, which counts as in any sign-in (staff-profiles.md, items 21 to 26). Only then is the link kept. An open session left alone at a desk therefore links nobody.
18. **An invitation.** Whoever keeps the staff accounts makes, on the page of an account, an address of one use, valid for 7 days, and gives it to the person. It is shown once; the database keeps only its digest. Making another, or taking it back, ends the one before. Whoever opens it sees the login it is for, goes to the provider, and on the way back confirms that they are who came. It asks for no password of here, because it is made for an account without one that is known. It is refused for a disabled account, and under the protection of the accounts with the system permission (staff-profiles.md, item 48a) and of those beyond the branches and the permissions of who asks (item 48b) as a new password is: whoever holds the address enters by the account.
19. **Undoing a link.** The person undoes their own under "My sign-in", and whoever keeps the accounts undoes any on the page of the account, which also ends its open sessions, as a new password does, and under the same protections. While the link is the only way in (item 33), the person does not undo their own.
20. **What a provider with links accepts.** The address and the client identifier of a provider with linked accounts or patrons do not change, because the same number may be of somebody else at another address, and some providers give each client numbers of its own. The refusal says how many are linked and to register the new one beside it. Removing a provider undoes its links and ends the sessions opened by it; the page says how many before.
21. **The library's own refusals hold.** A disabled account, and one without the staff interface, do not enter, with the same words as by password. So do the branch asked at the sign-in and the network of the branch (staff-profiles.md, items 57 to 60): when the library asks for the branch, it is asked on the way back, once, within 10 minutes.
22. **The session.** One opened by a provider ends 12 hours after it began, used or not, besides the time without use the library chose: whoever left the institution stops entering here at most 12 hours after. At each sign-in the provider is asked for the password even of whoever is signed in there, because desks share computers and leaving Elzevir does not leave the provider.
23. **What is kept.** Each sign-in recorded says by which provider it was (staff-profiles.md, item 25a). The History of the account has the invitation, the link and its end, with the provider; the number of the person at the provider is not shown there.
24. **With the provider down**, the sign-in page says that it did not answer and keeps the password form. Whoever is in goes on working.
25. **Attempts without end.** Beginning one takes no account, so what the provider says about itself is asked at most once in 10 minutes, and when 500 attempts wait, the oldest of the origin with the most of them gives way.

## 5. The patrons enter by it

26. **Offering it.** A provider whose test holds is offered to the patrons on its page, apart from the staff, together with how the first sign-in finds the record: by the **external identifier** of the patron ([patrons](../circulation/patrons.md), items 47 to 50), by the card number, or by the **e-mail**. The first two take the name of the field of the provider that has the number, which the test shows. The external identifier is the one recommended, and the page says how many patrons have each of the three, so that nobody offers a sign-in that finds no one. The way back is `/conta/entrar/{number}` under `server.public_address`; without that address it is not offered. The page shows it, because the institution registers it beside the one of the staff.
27. **The first sign-in** looks for one patron by that field, and from then on by the link alone. It links only when exactly one patron who is not anonymized has it, and nobody else at that provider is linked to them. The e-mail counts only when the provider says that it is verified, and both addresses of a record count for telling whether somebody else has it. The number counts only whole, and only as the field was chosen when the person was sent there. When nothing is found, more than one is, or the record is already of another person of the provider, nobody is linked: the page says to ask at the desk, and does not say which of the three it was.
28. **The way.** The sign-in page and the panel of the public site have a link with the name of each provider. It leads back to the page asked for before ([lists](../opac/lists.md), item 19). The attempts of the patrons wait apart from the staff's (item 25), so that no visitor takes the place of a desk.
29. **The session.** The provider is asked for the password every time, because the catalog is open on shared computers. The session ends as any other of a patron does, and 12 hours after it began at most. Signing out leads on to the provider's own way out, when it has one; no address to come back to is sent, because a provider where that address is not registered would refuse the whole request and leave its session open. An anonymized record does not enter, and neither does anybody while the library offers no accounts. Whoever enters this way is not asked to change the password that the staff set, which they did not use.
30. **Undoing it.** The patron undoes their own link in the account, unless it is their only way in (item 33), and whoever changes patrons undoes any beside the password of the record. Both end the sessions that it opened. The record says by which providers its patron enters and since when, never the number of the person there. Taking the password away does not take the links, and the page says so.
31. **The link is the patron's personal data.** It is in the copy of their data, goes when the record is anonymized or deleted, and in a merge the links of both stay with the record that is kept (ADR 0049). The History of the patron has the link and its end, with the provider alone.
32. **What an application asks.** SIP2 and the patron API go on with the card and the password kept here. A patron who has none is answered as having no valid password.

## 6. Only the institution's login

33. **The choice.** Two policy choices, one for the staff (Koha: `staffShibOnly`) and one for the patrons (Koha: `OPACShibOnly`), both off at first, say that whoever is linked to a provider enters only by it ([policy choices](policy-choices.md), item 154). An account or a patron **without a link** goes on with the password kept here, because otherwise nobody could make the first link, and a visitor of the city with no account at the university would be left out. With the choice off, the page of the provider says that whoever leaves the institution goes on entering by the password kept here.
34. **There is always a way in.** The accounts marked as emergency access ([staff profiles](staff-profiles.md), items 62 to 67) keep their password whatever the choice says. The choice for the staff is not saved while none of them counts, and has no effect if it came by another way, such as the switch from Koha, before one does.
35. **A password stops opening only for a provider that can be used:** one offered to that person's side, whose test holds, whose secret is here, and at a server that can talk to it. If the library takes the provider back, removes it, or restores a backup without its secret, the password opens again. A provider that is only not answering keeps the password closed, and the refusal says whom to ask. The words of the refusal come only after the right password, so a wrong one never tells that an account is linked. No session that is open ends when the choice is saved, no password is erased, and the preview says how many stop opening.
    SIP2 and the patron API go on comparing the password kept here (item 32), and so do the accounts of the self-check terminals.
36. **A patron confirms an act at the provider.** Downloading one's data and asking for the erasure ([patron account](../opac/patron-account.md), items 68 and 80) ask again who the person is. A patron linked to a provider does it there, by a button of the Privacy page. One who also has a password that opens may use it instead. The provider is asked for the password, must prove the person linked to that very patron, and must say that the password was typed after the patron was sent there (`auth_time`), with 2 minutes for clocks that differ.
37. **What a confirmation is worth:** one act, the one it was asked for, in the session that asked, for 5 minutes. It opens no session and is kept in no file. The box of the erasure left blank does not spend it. A provider that does not say when the password was typed confirms nothing, and the page sends the patron to the desk.
38. **A desk exception is authorized at the provider** ([desk exceptions](../circulation/desk-exceptions.md), items 39 to 41) by whoever has the permission. The form has a link that opens in another tab, that person signs in there, and the page says that the next exception of this desk is authorized. The time, the use and `auth_time` are those of items 36 and 37. The session of the desk stays as it was, and the page goes on to the provider's way out after 8 seconds, so that the sign-in of who authorized does not stay at the desk. A username and a password typed in the form count before an authorization that waits.

## 7. Who has no record at the library

39. **The library chooses, for each provider**, what happens when a person of the institution enters the public site and no record is found (Koha: `auto_register_opac`, `default_library_id` and `default_category_id` of the provider's domain):
    - **refuse**, and say to ask at the desk: the start;
    - **ask for the registration**: the record is made in the branch chosen here and in the category where new patrons wait ([patron account](../opac/patron-account.md), item 35), and the staff confirm it in the list they already answer (item 40a there). It is refused while no category is marked for that;
    - **register at once**, in the branch and the category chosen here.

    It is for the patrons alone. A provider never makes a staff account (ADR 0049, item 8), which Koha allows (`auto_register_staff`).
40. **Only when nobody can be that person.** A record is made only when the field of item 26 finds none. More than one record, a record of another person of the provider, a record with the same names (by the rule of the self-registration, patron account, item 37), or an e-mail address that a patron has, where the library takes each once (item 37a there), makes none: the page says to ask at the desk, and never which of these it was. With the external identifier as the field, a record of the same names with another identifier is of somebody else and does not stop it, because an institution has people with the same name.
41. **What the record has.** The names come from `family_name` and `given_name`. A provider that gives only the whole name has it put in the surname, for the staff to part; one that gives no name makes no record. The number goes to the field it was looked for in, the external identifier or the card number, and otherwise the card number is the next one, as in the self-registration. The e-mail is kept only when the provider says it is verified. The enrolment begins today and ends by the category. There is no password. The fee of the category is charged, as it is to whoever registers with a password. Fields that the library requires on its form and the institution does not send stay blank, for the desk to ask.
42. **The person enters at once** in both cases, as whoever registers with a password does, and what the category allows is what they may do. Whatever is asked of a patron who enters, such as accepting the privacy policy, is asked of them.
43. **Bringing changes at each sign-in** (Koha: `update_on_auth`) is off at first. The library ticks the **names** and the **e-mail** apart. At each sign-in, the first included, what came different replaces what is on file. A part that did not come changes nothing, the names change only when both came apart, the e-mail only when it is verified, and what the rules of the patron form refuse stays as it was. The person enters all the same. The preferred name, the second e-mail, the category, the branch, the dates, the restrictions and the number are never touched.
44. **History.** The patron's says that the record was made by the login of this name, and each change it brought, by the names of the fields and never by what they had. The provider's says what the library chose.

## 8. The providers of a Koha

45. **What comes.** The switch from Koha registers each provider of `identity_providers`, in the order Koha numbered them, up to the 5 of item 1: the description as the name, the client identifier, and as the issuer the address of its configuration (`well_known_url`) without the ending `/.well-known/openid-configuration`, which is what the standard adds to the one to make the other. From Google come also the domains that let somebody in. Two providers with the same description get their codes, and a name too long is cut.
46. **Nobody enters by it yet.** A provider that comes is offered to nobody, is not tested and has no secret. The secret is not read into anything the switch keeps, shows or records, so the library types it again, registers the new address of return at the institution, and tests. What the library had chosen in `identity_provider_domains` is not turned on: the report names, for each provider, how the patron was found, whether the staff entered, whether records were made or changed at the sign-in, and whether only some domains entered, each with what to choose here in its place. The offer is a choice about who may be somebody else, and finding the patron is not the same here (item 27).
47. **What stays, by name and with the reason:** a provider without that address, as one of plain OAuth, LDAP or CAS, because nothing it sends proves who somebody is (ADR 0049); an address that is not `https` or does not have the ending; one that serves many institutions; Google for every domain; one without a client identifier; and the sixth on. Koha's single sign-on by the web server (`staffShibOnly`, `OPACShibOnly`) is told by the preferences.
48. **History.** The provider's begins with having come from Koha.

## 9. Edge cases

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
15. The field of the patrons' number is changed while somebody is at the provider: what they bring was read from the other field, so nobody is linked, and they try again.
16. Two pages of the same person arrive at once: one link is made, and both enter.
17. The number of a patron changes at the institution, or in the record: the link stays, and the person goes on entering.
18. Whoever has the e-mail address of a patron who left the institution signs in for the first time: the record is of another person there, so they do not enter by it.
19. The wrong person was linked: the staff undo the link, and the next sign-in looks for the record again.

20. The choice for the staff is on and the last emergency account stops counting: it cannot, by the change of the account (staff profiles, item 64).
21. An account linked while the choice is on: from the next sign-in only the provider opens it; the session that made the link goes on.
22. The person proved at the desk is the operator, or an account without the permission: refused as with the password, and the page still goes on to the provider's way out.
23. The patron confirms with another person's sign-in at the institution: refused, without saying whose it is, and nothing is linked.
24. Two confirmations are asked for in the same session: the later one takes the place of the earlier.
25. The session of the desk ended, or another account entered, while the other person was at the provider: nothing is authorized.
26. The permission is taken from whoever authorized before the form is sent: refused, because the writer reads it again.

27. The category where new patrons wait stops being marked after the choice: nobody is registered, the person is told to ask at the desk, and the page of the provider says what is missing.
28. The branch or the category chosen is deleted: refused while a provider names it.
29. The number is longer than a card number may be: no record is made.
30. Two pages of a person without a record arrive at once: one record is made, and both enter.

## 10. Origin in Koha

`admin/identity_providers.pl` and `Koha::Auth::Identity::Provider` (OAuth and OpenID Connect), with `Koha::Auth::Client`. Differences, each for a reason:

- Koha asks for each address of the provider and for a mapping of fields as free JSON; here the provider's own document says the addresses, and the fields are those of the standard.
- Koha keeps the secret in the database, inside that configuration; here it is in a private file and never shown.
- Koha trusts the connection to the provider for the identity token and also accepts plain OAuth, which is not made to say who somebody is; here only a whole and signed answer counts.
- Koha has no test.
- Koha finds the person at each sign-in by e-mail, user name or card number, takes the first when several match, and creates the account when none does. Here the link is stored: a person makes it for the staff, and the first sign-in for the patrons (ADR 0049, items 6 to 9), because each of those may be given to somebody else.
- `staffShibOnly` and `OPACShibOnly` close every password kept in Koha, for Shibboleth alone, and the way back is on the server. Here they close the password of who is linked to a provider, and an emergency account goes on entering (ADR 0049, items 11 and 12).
- Koha's session by a provider lasts as any other. Here it lasts 12 hours at most (ADR 0049, item 14).

## 11. Out of scope

- SAML, CAS and LDAP (ADR 0049, item 17).
