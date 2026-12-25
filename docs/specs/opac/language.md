# The language of each OPAC visitor (v0)

> Status: v0, item `W4-10` of the [evolution roadmap](../../architecture/03-reconstruction-strategy.md#evolution-wave-4-reports-opac-and-visible-operations), delivered in five parts (§6). Based on [search and record](search-and-record.md) and [appearance](../interface/appearance.md). Based on Koha 26.05.06.

A library has one language, and its public has several. Until this item the server had a single one, so a visitor who reads English met a Portuguese page. Now each visitor of the OPAC reads it in their own language, among those the library offers, and the staff interface follows each account.

## 1. Behavior

1. **The languages offered.** The OPAC offers one or more of the languages the interface is written in, today English (`en`) and Brazilian Portuguese (`pt-BR`), in the library's order (Koha: `OPACLanguages`). The first one answers whoever asks for none of them. A library that offers one language has the OPAC it had before this item, whatever a browser asks for. **An OPAC starts with the library's language alone**, until somebody offers another on the screen (item 15). Starting this way is a provisional choice, made without Paulo's answer (2026-12-23): nothing changes for the public on an update, and many computers in Brazil have a browser set to English.
2. **The browser says which.** With several languages offered, a visitor reads the one their browser prefers, from the `Accept-Language` header: the highest quality wins, and on a tie the one named first. `*` stands for every language not named, and the library's first wins there. Quality zero refuses a language.
3. **A region does not take a language away.** `pt-PT` and `pt` read Brazilian Portuguese, and `en-GB` reads English, in their place in the visitor's order.
4. **No header, or one that cannot be read,** gives the library's first language: that is what a search robot gets. What is not a language range is skipped, and only the first 32 are read.
5. **Every public page**, and every part of one that a script asks for: the home, the search and its counts, the record, lists, news, pages, the repository, and the patron's account with its sign-in, registration and password pages. The facets, the kinds of material and the values of the vocabularies come in the same language. The names the library gave to branches and collections are shown as they are; its news, pages and site areas follow items 16 to 21.
6. **The staff interface** (`/equipe` and everything under it) is in the language each account chose ([account preferences](../interface/account-preferences.md), items 27 to 30), or else in the library's, the one of `elzevir.toml`. The browser, the cookie and the address of the OPAC visitor change nothing there. The protocols, the REST API and the files have no interface text and answer the same to everyone.
7. **A kept page is kept for its language.** The record's fields are kept in memory by version **and language** ([search and record](search-and-record.md), items 9 and 11), and so are the blocks drawn the same for every reader (the footer and the two sign-in places). With several languages offered, every page says `Vary: Accept-Language, Cookie` and `Content-Language`, so a cache between the server and the visitor keeps one copy for each language, and `<html lang>` always names the language of the page.
8. **One session, whatever the language.** The language changes only the texts. A patron who changes it stays signed in, and the limits on searches and on refused sign-ins count the same visitor once.
9. **Paid for when used.** The texts and the routes of a second language are read when a visitor first asks for it. A library that offers one language uses the memory it used before.
10. **One library.** The name, the logo, the colors, the background and the public lists are the same in every language.
11. **What is sent to the visitor at that moment**, the message that confirms a registration and the one with the link to a new password, is in the language of the page it was asked from.

### The choice of the visitor and of the library (part 2)

12. **Who decides, in order:** the address, then the choice the browser remembers, then what the browser prefers (item 2), then the library's main language. An address says it with `idioma=en` or `idioma=pt-BR` in its query, on any public page: it is the link a library puts on its own site for readers of another language. A language that is not offered, there or in the memory, is as if nothing were said.
13. **The choice on the page.** With two or more languages offered, the bar shows a button for each of the other languages, and the foot of every page shows them all, the current one marked. Each language is written in its own name ("English", "Português"), whatever the language of the page, so whoever cannot read the page finds theirs. It works without scripts and by keyboard. Choosing (`POST /idioma`) shows the same page again in that language, with its search, filters and page number; the `idioma` the address may have is taken out, so the choice wins. When the browser does not say which page it was, the home opens. The answer never leads to another server.
14. **Remembered in the browser.** The choice, and the language of an address with `idioma`, are kept in the cookie `elzevir_language` for a year. It holds the tag of the language and nothing else; the server keeps nothing. Signing out does not forget it. An address opened by somebody else never carries it.
15. **On the screen.** The page Appearance ([appearance](../interface/appearance.md), item 6) has the group "OPAC languages": the **main language**, the **languages offered** (the main one always is, marked or not) and **where visitors change it**: in the bar and at the foot (the start), only in the bar, only at the foot, or nowhere, which leaves it to the browser and the address. `POST /equipe/admin/aparencia/idiomas` runs `appearance.languages`, with the permission **portal and appearance**, the version it read (a version that changed meanwhile is refused and the form keeps what was chosen) and an entry in the History of the appearance. It takes effect at the next request. Two columns of the `appearance` row keep it: `opac_languages`, the tags in order, empty while the library has not chosen, and `language_selector`.

### What the library writes (part 3)

16. **A text for each language.** A news item, a page or an entry of a site area keeps its own text, the **main text**, which the library writes in its own language, and may have one more for each other language. Only the title and the text change with the language. The days, the state, the branch, the audience, the position, the place and the address are the content's, one for all. Its form leads to each language the OPAC offers (`/equipe/conteudo/{id}/idioma/{tag}`), says how it stands there (not written, written, to review) and shows the main text beside the fields. A text not written yet starts from a copy of the main one, so a page in blocks keeps its shape. The rules of a title and of a text are the same in every language ([news and pages](../interface/news-and-pages.md), items 2 and 9), blocks included, where the content takes them.
17. **Who reads what.** A visitor sees the text of their language when there is one, and else the main text, in every place the content shows: the home and its board, `/news`, the page, the site areas, the foot, the sign-in, and the pages found by a search. A list ordered by title follows the titles the visitor sees. The staff interface shows them in the library's language.
18. **Marked for what it is.** A main text shown on a page of another language carries its own `lang`, so a screen reader says it in the right voice.
19. **To review.** When the main text is saved after the text of another language, the form and the staff list mark that one "to review", until it is saved again. It goes on being shown.
20. **Found in any language.** A search in the OPAC finds a page by the words of any of its texts ([page builder](../interface/page-builder.md), item 34), and shows it in the visitor's.
21. **Kept and taken away.** `content.translate` writes a text over the version it read, and `content.remove_translation` takes one away, both with the permission **news and pages** and in the audit. Whoever reads that language sees the main text again. Removing the content removes its texts; "Duplicate" copies them. An image that only one of them shows is kept. A language that stops being offered keeps its texts, still reachable from the form, and they show again when it comes back. A content for the staff alone has only its main text. Table `content_translations`, one row for each content and language.

### The switch from Koha (part 5)

22. **What comes, and when.** `switch-from-koha` brings the library's choices of languages and forms (items 23 and 24), and with `migrate-koha`, which reads no other preference, the texts and the choices of the patrons (items 25 to 27). The library's language is the one of `--lang`, as for the news.
23. **The languages of the OPAC.** `OPACLanguages` gives the languages offered, in Koha's order, the first one the main. `en` and its regions are English and `pt-BR` is Brazilian Portuguese. Any other code has no interface here, `pt-PT` included, and the report names it. With fewer than two languages left there is no choice to bring, and the OPAC answers in the library's language. `opaclanguagesdisplay` and `OpacLangSelectorMode` say where the choice shows; with the first one off, nowhere, as in Koha, where the browser still chose.
24. **The forms.** `dateformat`: `metric`, `dmydot` and `iso` become `31/12/2026`, `31.12.2026` and `2026-12-31`. `TimeFormat`: `12hr` and `24hr`. `CurrencyFormat`: `FR` and `CH` become `1 234,56` and `1'234.56` ([written forms](written-forms.md)). `us` and `US`, Koha's defaults, bring nothing: nobody can tell a library that chose them from one that never looked, so its dates and amounts follow the language, and the page Appearance changes them.
25. **The texts of the news, pages and blocks.** The main text is the one of the library's language, else `default`, else the first by code ([news and pages](../interface/news-and-pages.md), item 21). The text of each other language with an interface here comes as that language's (item 16), with its images. Left out and counted: a language without an interface, the `default` text beside one of the library's language, an empty or too long text, a second text of the same language (`en` and `en-GB`), and those of a content for the staff alone, which has only its main text.
26. **The choice of each patron.** While `TranslateNotices` was on, `borrowers.lang` becomes the language of the patron's messages ([notice language](../circulation/notice-language.md), item 1). `default`, a language without an interface here and the library's own bring no choice, so the patron follows the library. With `TranslateNotices` off, its default, the column has no effect in Koha and does not come.
27. **The letters of a language.** While `TranslateNotices` was on, a letter with a `lang` that translates exactly ([cutover](../migration/koha-cutover.md), item 9d) becomes the library's text of that notice in that language. One of the library's own language is left out, because there the notice has one text, the one of `default`. A text the library already wrote here stays.
28. **The report** says the languages offered and where the choice shows, the codes without an interface, each form with the preference it came from, how many texts of the news came in other languages and how many did not, how many patrons keep a language of their own, and how many letters came in other languages. No name and no text.

## 2. Edge cases

- Two people write the English text of the same page: the second is refused and keeps what they typed.
- A Markdown entry with an English text in blocks moves to a place that takes only Markdown: its main text shows there until the English one is written again.
- A language that is not offered and has no text, the library's own, and a content that does not exist: 404.

- A library takes a language away while a visitor remembers it: they read the main one, and theirs again if it comes back.
- `idioma=xx`, `idioma=` and `idioma` twice: the first is read, and one that is not offered is ignored.
- A page that answers a form is chosen in another language: the address of the page opens again, without what was typed.
- Whoever has no permission gets the refusal page that explains, and the form token is required.
- Two visitors with different languages open the same record one after the other, in any order, before and after it was kept: each gets their own. This is the acceptance proof, for every public page.
- A record changes: the bodies of both languages are rendered again, since both carry the version.
- A visitor from another country follows an address somebody shared: the address has no language in it, so they read it in their own.
- The library's day turns, or a block changes: the blocks of every language are read again.
- A page in a language with a missing message shows the English one, as the interface already does.

## 3. Origin in Koha

- `C4::Languages::getlanguage`: the address (`language=`), then the cookie `KohaOpacLanguage`, then the browser (`accept_language`), then the first of `OPACLanguages`, then English.
- `opac/opac-changelanguage.pl` and `C4::Templates::setlanguagecookie`: the choice kept in the cookie and the page shown again, without `language` in its address (`Koha::Util::Navigation::local_referer`).
- `opaclanguagesdisplay` (starts off) and `OpacLangSelectorMode` (`top`, `footer`, `both`; starts as `both`) in `masthead.inc` and `opac-bottom.inc`: whether and where the choice shows. Here they are one choice, whose fourth value is "nowhere".
- `Koha::AdditionalContent::translated_content` and `additional_contents_localizations`: the text of the visitor's language, or `default`.
- `borrowers.lang`, `letter.lang` and `TranslateNotices` in `Koha::Notice::Templates::find_effective_template`: the patron's letter, or `default`.
- `C4::Languages::accept_language`: the browser's ranges by quality against the languages installed.

## 4. Deviations and choices

This is not a parity area ([doc 04](../../architecture/04-decisions.md), §2).

- Koha picks among every language **installed** and drops the choice afterwards when the library does not offer it, so a visitor who prefers a language installed but not offered gets the library's first even when their second choice is offered. Here the choice is among the offered ones.
- In Koha a range with a region the library does not have (`pt-PT` where only `pt-BR` exists) is considered only after every exact one, so `pt-PT, en;q=0.5` reads English. Here the visitor's order rules.
- Koha treats quality zero as any other missing range, and `*` as the first language of the list even when the visitor refused it. Here a refused language stays refused while another is offered.
- Koha's `language=` holds for that page alone, and the parts its scripts ask for next follow the cookie. Here `idioma=` is remembered, so the links and the parts of the page stay in the language the visitor came for.
- Koha's cookie ends when the browser closes. Here the choice lasts a year.
- Koha shows the choice only when `opaclanguagesdisplay` is on, which it is not at the start, so a library that offers two languages may not notice that nobody can change them. Here offering two shows the choice, unless the library says "nowhere".
- Koha keeps the main text as the language `default`, beside the others, and lets only the others be missing. The rule is the same here.
- In Koha each text in another language is a tab of one form, saved together. Here each language has its own form and version, so whoever translates does not hold up whoever changes the days.
- Koha does not say that a text was left behind by the main one, nor marks the language of a text shown in the place of another. Here it does (items 18 and 19).
- Earlier versions are kept of a page's main text only; those of the other languages are in the audit.
- The parameter is `idioma`, as the other addresses of Elzevir, and not Koha's `language`.

## 5. Tests

- `crates/elzevir-domain/src/language.rs`: the choice, with a property test that any header gives an offered language.
- `crates/elzevir/tests/visitor_language.rs`: the acceptance proof. A bilingual server answers every public address in both languages, in alternating order, twice, and each answer is the same as the one of a server that has only that language.
- The same file: the order of item 12, the choice remembered, the page shown again, the choice on the screen with its refusals and History.
- `crates/elzevir-store/tests/appearance.rs`: the languages kept, with a stale version refused, and the migration run twice.
- `crates/elzevir-store/tests/content_translations.rs` and `crates/elzevir/tests/content_languages.rs`: the texts of the contents by language, with the refusals.
- `crates/elzevir-app/src/koha_languages.rs` and `koha_migration/notice_languages.rs`: what the switch reads of each preference and of each patron, with fictional patrons.
- `crates/elzevir-store/tests/koha_contents.rs` and `koha_notice_texts.rs`: the texts of other languages through the store, and `crates/elzevir/tests/koha_languages.rs`: the whole switch, its report and its verification.
- `e2e/visitor-language.mjs`: two browsers with different languages read the same record at the same time, one of them changes language by keyboard, and the library offers the languages on the screen.

## 6. Parts

1. The language of the request, and the memory by language (items 1 to 11).
2. The languages offered, on the screen, with the selector and its memory (Koha: `OPACLanguages`, `opaclanguagesdisplay`, `OpacLangSelectorMode`).
3. News, pages and blocks with a text for each language.
4. [Notices in the patron's language](../circulation/notice-language.md), and [the form of dates, times and amounts](written-forms.md) (Koha: `TranslateNotices`, `dateformat`, `TimeFormat`, `CurrencyFormat`).
5. The switch from Koha (items 22 to 28). `LanguageToUseOnMerge` has nothing to bring: it picks, among the headings of several languages of a UNIMARC authority, the one a merge copies into the records, and here the records point at the authority.
