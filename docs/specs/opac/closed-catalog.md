# The catalog only for who signed in (v0)

> Status: v0, item `W4-18`, group 1, of the [evolution roadmap](../../architecture/03-reconstruction-strategy.md#evolution-roadmap-v75-audit). Based on: [policy choices](../operations/policy-choices.md), item 83, [patron account](patron-account.md), and [REST API](api.md).

A school or a company may show its catalog only to its own people. Another library may want an OPAC to search in, with no accounts of patrons at all. Two choices decide it, and each holds on every way into the server: a page closed with the API left open would protect nothing.

## 1. Behavior

### The catalog

1. **The choice.** `opac.portal.public_catalog` (Koha: `OpacPublic`, yes): whether anyone reads the catalog without signing in. It applies to the next request, without a restart.
2. **Who enters while it is off:** a signed-in patron, a signed-in staff member, and on the API a program with a patron's token. The [rules of what the public sees](../catalog/opac-visibility.md) go on for each of them as before.
3. **What stays open is a list, and any other address is closed.** A page written later is closed until somebody adds it to the list. Open are:
   - the staff interface, the patron's account (signing in, a new password, self-registration), the patron's part of the API, and the reports by address, which ask for their own sign-in, token or key;
   - the contract of the API, which holds nothing of the library;
   - the files and images the pages above load, and the choice of language;
   - the check of a [discharge](../circulation/discharge.md), for whoever receives one;
   - `robots.txt` (item 7);
   - the page of the OPAC that holds the library's privacy policy, when `[privacy]` names one: people read it before they have an account.
3a. **The reading lists of the courses** are closed with the catalog, and also on their own, when the library shows them only to who signs in ([course reserves](../circulation/course-reserves.md), item 26c). A visitor then gets what item 4 says, and the bar and the record do not name them.
4. **What a visitor gets.** A browser goes to the sign-in page, which says the catalog is only for who has an account, and leads back to the page asked. The way back takes only addresses of the OPAC itself. Part of a page whose session ended takes the browser to the sign-in as a whole. A form sent, a cover, the site map, or a download asked by a program gets 403.
5. **The interfaces for programs.** The API answers `unauthorized` (401) without a patron's token. OAI-PMH and SRU answer 403. Z39.50 closes the connection without an answer, and does so too with a client that was connected when the library closed the catalog.
6. **What a browser keeps.** An answer of the closed catalog is `private, no-cache`: no shared cache keeps it, and the browser asks again each time, so that nothing opens after signing out. Copies kept while the catalog was public are out of the library's reach.
7. **Search engines.** `robots.txt` closes the whole address, and the site map is closed with the rest.
8. **A choice that cannot be read** lets nobody in: the answer is 503. The staff interface goes on.

### The accounts

9. **The choice.** `opac.portal.patron_accounts` (Koha: `opacuserlogin`, yes): whether patrons have an account on the OPAC. While it is off the home has no sign-in, and no page offers what needs an account: holds, suggestions, lists of one's own, alerts of new issues, and reporting a mistake when only patrons may.
10. **The addresses of the account** answer with a page that says the library has none (404), sessions that were open included, and the patron's part of the API answers `not_found`. Passwords are kept: the desk still sets them, SIP2 still checks them, and they open the account again if the library changes its mind.
11. **Before saving**, the preview says how many patrons have a password. Closing the catalog also says how many have none and would need one; ending the accounts says what they could no longer do. Each preview says that with both choices off only the staff gets in. The library may still choose it, and the page then says that the catalog is not open to the public.

### The Koha switch

12. `OpacPublic` and `opacuserlogin` come as they are in Koha. `RESTPublicAPI` and `RESTPublicAnonymousRequests` have no choice of their own: the API shows the same records as the pages, so it is open or closed with them.

## 2. Koha origins

- `C4::Auth::get_template_and_user`: each script of the OPAC passes `authnotrequired` from `OpacPublic`; `opacuserlogin` hides the sign-in in the templates.
- `Koha::REST::V1::Auth`: `RESTPublicAPI` and `RESTPublicAnonymousRequests`.

## 3. Parity

Not a parity area.

## 4. Deviation

- In Koha `OpacPublic` closes only the scripts that ask for it: covers, OAI-PMH, SRU and Z39.50 stay open, and the API has its own preferences. Here one choice closes them all, because a library that closes its catalog does not expect it to be read by another address.
- Koha keeps the patron pages reachable by their address with `opacuserlogin` off. Here they answer that there is no account.

## 5. Out of scope

- Letting in who is in the building, by network address, without signing in: Koha has it for one page only, and so does Elzevir ([restricted pages](restricted-pages.md), item 9).
