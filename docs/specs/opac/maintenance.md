# The OPAC closed for maintenance (v0)

> Status: v0, item `W4-07`, part 3, of the [evolution roadmap](../../architecture/03-reconstruction-strategy.md#evolution-roadmap-v75-audit). Based on: [policy choices](../operations/policy-choices.md), [appearance](../interface/appearance.md) (items 10 to 13, the blocks), and [what an update changed](../operations/what-changed.md).

Before an update, or while the catalog is being put in order, the library may not want readers searching it. Closing the OPAC tells them so, in the library's words, while the staff goes on working.

## 1. Behavior

1. **The choice.** `opac.portal.maintenance` (Koha: `OpacMaintenance`, no): whether the OPAC is closed. It is a [policy choice](../operations/policy-choices.md) of the permission system, with its History, and applies to the next request, without a restart.
2. **What closes.** Every page for readers, the patron's account, the lists, the repository and the former Koha addresses included, answers with the maintenance page: status 503 with `Retry-After`, so that a search engine does not take the page for the catalog, and `no-store`, so that it goes when the OPAC opens. The staff interface, the images and files its pages load, the choice of language, the REST API, OAI-PMH, SRU, SIP2 and Z39.50 stay open, as in Koha, where only the pages look at the preference.
3. **The text.** The page has the library's name and logo and a text of Elzevir. A block with the place "OPAC while closed for maintenance" (Koha: `OpacMaintenanceNotice`), written in [news and pages](../interface/news-and-pages.md), takes the place of that text; several show in their order, each in the reader's language when the library wrote it in that language ([language](language.md), item 17). It is for every branch and in Markdown, as the blocks of the sign-in places. It may be written before the OPAC is closed.
4. **Nothing on the page leads to a closed page:** it has no search, no lists and no footer links. It keeps the languages the OPAC offers, the theme, and the link to the staff interface, where the OPAC is opened again.
5. **So that nobody forgets.** While the OPAC is closed, the card Administration of the staff home says so to who may open it, with a link to the choice.
6. **The Koha switch.** The block of `OpacMaintenanceNotice` comes, by item 13 of [appearance](../interface/appearance.md). The preference comes when it is off. An OPAC that Koha kept closed on the day of the switch is not brought closed: the report lists `OpacMaintenance` as not brought, and the library closes the OPAC when it wants to.

## 2. Koha origins

- `C4/Auth.pm`, `_version_check`: with `OpacMaintenance` every page of the OPAC goes to `maintenance.pl`.
- `opac/maintenance.pl` and `maintenance.tt`: the page, with the HTML customization `OpacMaintenanceNotice` in place of its own text.

## 3. Parity

Not a parity area.

## 4. Edge cases

- **The program itself stopped**, as in the seconds of an update: nothing answers, because the page is served by the same program. Closing the OPAC before does not change that.
- **A choice that cannot be read** leaves the OPAC open, and each page answers for itself.
- **A reader with a form open** when the OPAC closes gets the page, and nothing is recorded.
- **An update** does not close the OPAC nor open it: the choice stays as it was. The check of the update reads `/health`, which does not close.

## 5. Deviation

Koha answers the page with 200 after a redirect. Elzevir answers 503 at the address asked, so that a bookmark and a search engine keep the address.

## 6. Out of scope

- Closing at a set time, and opening by itself.
- Letting a signed-in staff member see the closed OPAC.
