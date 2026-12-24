# The language of each OPAC visitor (v0)

> Status: v0, item `W4-10` of the [evolution roadmap](../../architecture/03-reconstruction-strategy.md#evolution-wave-4-reports-opac-and-visible-operations), being delivered in five parts (§6). Part 1 is this version. Based on [search and record](search-and-record.md) and [appearance](../interface/appearance.md). Based on Koha 26.05.06.

A library has one language, and its public has several. Until this item the server had a single one, so a visitor who reads English met a Portuguese page. Now each visitor of the OPAC reads it in their own language, among those the library offers, and the staff interface stays in the library's.

## 1. Behavior

1. **The languages offered.** The OPAC offers one or more of the languages the interface is written in, today English (`en`) and Brazilian Portuguese (`pt-BR`), in the library's order (Koha: `OPACLanguages`). The first one answers whoever asks for none of them. A library that offers one language has the OPAC it had before this item, whatever a browser asks for. **An OPAC starts with the library's language alone**: the screen that offers another comes with part 2, and until then no installation changes. Starting this way is a provisional choice, made without Paulo's answer (2026-12-23): nothing changes for the public on an update, and many computers in Brazil have a browser set to English. It can be turned around before part 2 is on `main`.
2. **The browser says which.** With several languages offered, a visitor reads the one their browser prefers, from the `Accept-Language` header: the highest quality wins, and on a tie the one named first. `*` stands for every language not named, and the library's first wins there. Quality zero refuses a language.
3. **A region does not take a language away.** `pt-PT` and `pt` read Brazilian Portuguese, and `en-GB` reads English, in their place in the visitor's order.
4. **No header, or one that cannot be read,** gives the library's first language: that is what a search robot gets. What is not a language range is skipped, and only the first 32 are read.
5. **Every public page**, and every part of one that a script asks for: the home, the search and its counts, the record, lists, news, pages, the repository, and the patron's account with its sign-in, registration and password pages. The facets, the kinds of material and the values of the vocabularies come in the same language. What the library typed (the names of branches and collections, a news item) is shown as it is.
6. **The staff interface** (`/equipe` and everything under it) is in the library's language, the one of `elzevir.toml`, whoever asks. The protocols, the REST API and the files have no interface text and answer the same to everyone.
7. **A kept page is kept for its language.** The record's fields are kept in memory by version **and language** ([search and record](search-and-record.md), items 9 and 11), and so are the blocks drawn the same for every reader (the footer and the two sign-in places). With several languages offered, every page says `Vary: Accept-Language` and `Content-Language`, so a cache between the server and the visitor keeps one copy for each language, and `<html lang>` always names the language of the page.
8. **One session, whatever the language.** The language changes only the texts. A patron who changes it stays signed in, and the limits on searches and on refused sign-ins count the same visitor once.
9. **Paid for when used.** The texts and the routes of a second language are read when a visitor first asks for it. A library that offers one language uses the memory it used before.
10. **One library.** The name, the logo, the colors, the background and the public lists are the same in every language.
11. **What is sent to the visitor at that moment**, the message that confirms a registration and the one with the link to a new password, is in the language of the page it was asked from.

## 2. Edge cases

- Two visitors with different languages open the same record one after the other, in any order, before and after it was kept: each gets their own. This is the acceptance proof, for every public page.
- A record changes: the bodies of both languages are rendered again, since both carry the version.
- A visitor from another country follows an address somebody shared: the address has no language in it, so they read it in their own.
- The library's day turns, or a block changes: the blocks of every language are read again.
- A page in a language with a missing message shows the English one, as the interface already does.

## 3. Origin in Koha

- `C4::Languages::getlanguage`: the address (`language=`), then the cookie `KohaOpacLanguage`, then the browser (`accept_language`), then the first of `OPACLanguages`, then English. This part has the last three.
- `C4::Languages::accept_language`: the browser's ranges by quality against the languages installed.

## 4. Deviations and choices

This is not a parity area ([doc 04](../../architecture/04-decisions.md), §2).

- Koha picks among every language **installed** and drops the choice afterwards when the library does not offer it, so a visitor who prefers a language installed but not offered gets the library's first even when their second choice is offered. Here the choice is among the offered ones.
- In Koha a range with a region the library does not have (`pt-PT` where only `pt-BR` exists) is considered only after every exact one, so `pt-PT, en;q=0.5` reads English. Here the visitor's order rules.
- Koha treats quality zero as any other missing range, and `*` as the first language of the list even when the visitor refused it. Here a refused language stays refused while another is offered.

## 5. Tests

- `crates/elzevir-domain/src/language.rs`: the choice, with a property test that any header gives an offered language.
- `crates/elzevir/tests/visitor_language.rs`: the acceptance proof. A bilingual server answers every public address in both languages, in alternating order, twice, and each answer is the same as the one of a server that has only that language.

## 6. Parts

1. The language of the request, and the memory by language (items 1 to 11).
2. The languages offered, on the screen, with the selector and its memory (Koha: `OPACLanguages`, `opaclanguagesdisplay`, `OpacLangSelectorMode`).
3. News, pages and blocks with a text for each language.
4. Notices in the patron's language, and the way dates, times and amounts are written (Koha: `TranslateNotices`, `dateformat`, `TimeFormat`, `CurrencyFormat`).
5. The switch from Koha.
