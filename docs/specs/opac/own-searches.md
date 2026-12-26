# A visitor's own searches (v0)

> Status: v0, evolution roadmap item `W4-12`. Based on Koha's `EnableOpacSearchHistory`, `LoadSearchHistoryToTheFirstLoggedUser`, `C4::Search::History` and `opac-search-history.pl`. Written before the code.

Somebody compares three searches and wants the first one back. Koha lists the searches of the visit, which it keeps in the server's session, and gives them to the account of whoever signs in. Here the list is offered without the library ever receiving it, and a patron who wants to find their searches again on another day asks for it.

## 1. Behavior

1. **The choice** `catalog.portal.own_searches`, under Administration > What the public does not see: whether the OPAC offers the list. It is on until the library says otherwise, as in Koha. It takes effect at once, is versioned, can be undone and shows in the History of the catalog settings.
2. **The searches of a visit never leave the browser.** They are in the storage of the tab (`sessionStorage`) and no request carries them. The server draws the same page for every visitor.
3. **What is a search.** A page of results with words, rows of the advanced search or filters, with or without results. The list shows it in words, as the page does ("casmurro · Language: Portuguese"), with how many records it found. Another page of the same search is the same search. A search asked again goes to the top. The list keeps the 50 latest.
4. **The link.** "My searches" shows in the OPAC bar once there is a search in the list, on every page of the OPAC.
5. **The page.** `GET /my-searches` lists them, the latest first, each leading to the search. It says where the list is and when it goes away. Without scripts it says why it needs them. Search engines are asked to leave it out. It answers 404 while the library does not offer the list.
6. **Forgetting.** Each search has "Forget" and the list has "Forget all". The focus goes to the next search, or to the text of the empty list.
7. **The end of the visit.** The list goes away with the tab. It is also forgotten when somebody signs in or out, in every open tab of the OPAC, together with the list of results the visitor was walking through (search-and-record.md, item 21a): on a computer of the library, whoever signs in may be somebody else.
8. **The switch** brings Koha's `EnableOpacSearchHistory`.

## 1a. Kept on the account

9. **Nothing is kept until the patron asks.** A signed-in patron sees, on the same page, "Keep my searches on my account", with what is kept, for how long and who can read it. The consent is of its own: the reading history, the privacy policy and signing in say nothing about it. The Privacy page of the account leads there.
10. **What is kept.** From then on, each search (item 3) made while signed in goes to the account with its address, its words, how many records it found and when, and no longer to the list of the tab. A search asked again goes to the top. The searches already in the tab are not taken along. The browser tells the server which search it shows, so a page fetched ahead and never shown is no search, and without scripts nothing is kept.
11. **For how long.** The 50 latest, each for 180 days after it was last made; the daily run of retention deletes the older ones.
12. **The page** lists those of the account first, and those of the visit, if any, apart. Each has "Forget" and the list has "Forget all"; both work without scripts.
13. **Stopping** deletes everything kept, at once. While the library does not offer the list (item 1), nothing new is kept and the page stays open only to the patrons whose account still has the list, so that they can forget it.
14. **Who sees it.** Only the patron. No staff screen shows the searches or that they are kept. The audit log has who chose to keep them or to stop; of a search kept or forgotten it has only that it happened, without the patron or the words.
15. **Personal data.** The searches are in the patron's copy of their data and are counted under "What we keep". Anonymizing the patron deletes them. When two records are merged, those of the record that goes are deleted: the consent was given for that account.

## 2. Edge cases

1. The browser refuses the storage: there is no list and no link, and the search works.
2. The library turns the choice off during a visit: the next page forgets the list.
3. The storage holds something else: only addresses of a search of this OPAC become links.
4. A page brought back by the Back button shows the list as it is now, not as it was.
5. A sign-in that fails also ends the visit: the browser cannot tell, and forgetting too much is the safe side.
6. A patron's session that ends by itself does not empty the list: the server cannot reach the tab. Closing the tab does.
7. A search that cannot be kept on the account, because its address is too long or the storage fails, is answered all the same.
8. A patron who stopped in another tab: the search under way is not kept.

## 3. Origin in Koha

- Preferences `EnableOpacSearchHistory` (on in a new Koha) and `LoadSearchHistoryToTheFirstLoggedUser`.
- `C4::Search::History` and `opac-search-history.pl`.

## 4. Deviations and choices

- **Kept in the browser, not in the server's session.** Koha's server knows what each visitor searched for.
- **`LoadSearchHistoryToTheFirstLoggedUser` is never followed.** It gives the searches of a visit to the account of the first person who signs in, who on a shared computer may be somebody else.
- **On the account only with a consent of its own.** Koha keeps the searches of every signed-in patron in `search_history` while the preference is on, and never asks.
- **Koha's `search_history` does not come with the switch.** Nobody consented to it. The report of what stays behind counts its rows.
- **At most 50 searches and 180 days**, fixed. Koha has no limit but the cleanup job the library may schedule (`cleanup_database.pl --searchhistory`).

## 5. Parity

`livre`. The behavior was read in Koha's source; there is no recorded scenario. Exit class N2, awaiting N4 for the interface.
