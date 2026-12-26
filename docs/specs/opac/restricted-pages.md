# Pages only for who signed in (v0)

> Status: v0, item `W4-18`, group 1, of the [evolution roadmap](../../architecture/03-reconstruction-strategy.md#evolution-roadmap-v75-audit). Based on: [page builder](../interface/page-builder.md), [news and pages](../interface/news-and-pages.md), and [the closed catalog](closed-catalog.md).

A library pays for databases whose address and password only its own people may know, or keeps instructions for them alone. It writes that on a page only for who signed in, while the rest of the OPAC stays public.

## 1. Behavior

1. **The mark.** The form of a page has "Who reads it in the OPAC" with one box, "Only who signed in", not ticked. A page shown only to the staff has nothing to restrict, so the mark is not kept there. A copy of a restricted page is restricted. News and area entries have no such mark.
2. **Who reads it:** a signed-in patron and a signed-in staff member, within the rules every page has: published, in its days, and of every branch or of the patron's own.
3. **Anyone else** who opens its address goes to sign in, and then to the page. The way there carries the address typed: an old number or a former name does not tell the page's current name. A restricted page of one branch answers 404 to who is not signed in, as that branch's other pages do. The page that holds the library's privacy policy is read by anyone even when marked, because people read it before they have an account.
4. **Where its name shows.** The home's list, the "Library pages" box of the search and the buttons of other pages show it only to who reads it. It cannot be in the footer links, which are drawn once for everyone: the form says so and keeps what was typed.
5. **Its pictures.** A picture that only restricted pages show, now or in their earlier versions, is given only to who reads them, and answers 404 to anyone else. One that a public page, an area or the appearance also shows is public. A picture already public that comes to be only on a restricted page may stay in the browsers that opened it before.
6. **For the staff.** The list of pages says "Only who signed in" beside where each page is linked, and the form says who reads the page as it is ticked now.

No cache keeps a restricted page or its pictures (`no-store`).

### The Koha switch

7. Koha has one such page, in two preferences: `RestrictedPageTitle` and `RestrictedPageContent`. With a text, it comes as a published page only for who signed in, linked nowhere, as in Koha. Without a title it takes "Restricted page" in the library's language. A text that cannot be kept is listed with its reason, as for the other pages. Another switch replaces it.
8. `GET /cgi-bin/koha/opac-restrictedpage.pl` answers `301` to that page for who may read it, and the sign-in for anyone else; 404 when Koha had none.

## 2. Koha origins

- `opac/opac-restrictedpage.pl` and `opac-restrictedpage.tt`: one page, its title and its HTML, with the sign-in required (`authnotrequired`) outside the networks of `RestrictedPageLocalIPs`.

## 3. Parity

Not a parity area.

## 4. Deviations

- Koha has one page, written as HTML in a preference. Here any page may be restricted, with the editor, the days, the branch and the history of the others.
- Koha gives the page's pictures to anyone who knows their address. Here they follow the page.

## 5. Out of scope

- Reading the page without signing in from the computers of the library, by network address (`RestrictedPageLocalIPs`): the next part of this group.
- A page only for some categories of patron.
