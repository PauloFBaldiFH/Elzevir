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

### The computers of the library

7. **The choice.** `opac.portal.library_networks` (Koha: `RestrictedPageLocalIPs`, none), in the group "OPAC" and of the permission system: the addresses of the computers that read the restricted pages without signing in, written as those of a [branch's network](../operations/staff-profiles.md): one address, a network with its fixed bits, or the first numbers. At most 16; an empty text is none. A text that is not a list of addresses is refused, and stays in the form. It applies to the next request.
8. **Which address counts.** The one the server sees. Visits that another server passes on (`X-Forwarded-For`, `X-Real-IP`, `Forwarded` or `Via`) come from that server's address, which could be on the library's network and would let everyone in, so none of them is taken for being in the library: their readers sign in. Through Elzevir's own [publishing](../operations/publishing.md) the visitor's own address is known, and counts; so is it behind a server that the library named ([addresses](../operations/access-addresses.md), §9).
9. **What it opens.** From those computers a visitor reads the restricted pages of every branch's audience and their pictures, and sees their names in the lists, as a signed-in patron of no branch does. It opens nothing else: with the [catalog closed](closed-catalog.md), those computers read the restricted pages and the rest still asks for the sign-in. The account and the staff interface are as before, so nobody can lock themselves out with it. The preview says how many pages are restricted.

### The Koha switch

10. Koha has one such page, in two preferences: `RestrictedPageTitle` and `RestrictedPageContent`. With a text, it comes as a published page only for who signed in, linked nowhere, as in Koha. Without a title it takes "Restricted page" in the library's language. A text that cannot be kept is listed with its reason, as for the other pages. Another switch replaces it.
11. `GET /cgi-bin/koha/opac-restrictedpage.pl` answers `301` to that page for who may read it, and the sign-in for anyone else; 404 when Koha had none.
12. `RestrictedPageLocalIPs` comes when each of its parts is an address or the first numbers of one. Any other pattern is listed as not brought, and nobody is let in by it.

## 2. Koha origins

- `opac/opac-restrictedpage.pl` and `opac-restrictedpage.tt`: one page, its title and its HTML, with the sign-in required (`authnotrequired`) outside the networks of `RestrictedPageLocalIPs`.

## 3. Parity

Not a parity area.

## 4. Deviations

- Koha has one page, written as HTML in a preference. Here any page may be restricted, with the editor, the days, the branch and the history of the others.
- Koha compares the start of the address as text, so `10.1` also lets `10.10.0.1` in. Here a number is whole.
- Koha takes the address of a server in front of it for the visitor's, unless it is set up otherwise. Here such visits sign in (item 8).
- Koha gives the page's pictures to anyone who knows their address. Here they follow the page.

## 5. Out of scope

- A page only for some categories of patron.
