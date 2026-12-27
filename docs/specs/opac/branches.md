# The branches in the OPAC (v0)

> Status: v0, item `R-05` of the evolution roadmap, third part (enabler R, branch networks). Based on [search and record](search-and-record.md), [advanced search](../catalog/advanced-search.md) and [branch groups](../operations/branch-groups.md). Based on Koha 26.05.06.

A network has one catalog and many doors. The visitor needs to know at which door a copy is, and to look for titles near them.

## 1. Behavior

### Where a copy is

1. **The branch of a copy.** Each copy of a title shows one branch, and `opac.portal.copies_show` (Koha: `OpacLocationBranchToDisplay`) says which: `holding`, the one where the copy is now, or that lent it, which is Koha's default; `home`, the one it belongs to; or `both`, which reads "Centro (belongs to Bairro)" and shows one name alone when the two are the same. The shelf and the call number stay in their own places in the line (Koha: `OpacLocationOnDetail`).
1a. **In the list of results.** In a network, each result says at which branches it has a copy available, with how many when there is more than one: "Central (2), Bairro". `opac.portal.results_show` (Koha: `OPACResultsLibrary`) says which branch that is: `homebranch`, the one the copy belongs to, Koha's default; or `holdingbranch`, the one where it is now. A library of one branch sees no difference.
2. **The branches that narrow a search.** `opac.portal.branch_facets` (Koha: `DisplayLibraryFacets`) says which list of branches the filters offer, in the OPAC and in the staff catalog: `holding`, the ones where the Items are now, Koha's default; `home`, the ones they belong to; or `both`, in two lists. The address of each is its own, `f=branch_now:3` and `f=branch:3`. A filter that came in an address kept or saved still holds when its list is not offered, and shows as chosen.
3. **An Item that moves is found where it went.** A return, a transfer or a loan at another branch changes the list of item 2 as soon as it is saved, as the availability does. The list of Items of a search in the staff catalog ([items as a list](../catalog/items-as-a-list.md)) reads the same filter from the database.
4. **Old addresses and sets.** A Koha address with `holdingbranch` narrows by where the Items are now, and `branch` and `homebranch` by where they belong. A set for harvest over field 952 `b` becomes the first, and over 952 `a` the second.

### Where to search

5. **One place at a time.** In a library with two or more branches, the advanced panel of the OPAC and of the staff catalog has "Where to search": every branch, one branch, or a group of branches. The address says it with `f=place:3` for a branch, `f=place:g2` for a group and `f=place:all` for every branch on purpose; the last one wins. It narrows together with every other filter, so a group and "available now" find the titles with an Item in the group and an Item available. The live count, the feed, the REST API and a Showcase that searches read the same address. The Repository scope has no place, because a deposit has no Item. A set for harvest cannot be made of a place, since the branches of a group change.
6. **It is always said.** The page of results says which branch or group the search is kept to, with the link "Search every branch" beside it, also when nothing was found. In the staff catalog it is a chip like the others. A branch or a group that is no longer registered finds nothing, and the page says why, instead of showing the whole catalog as if it were the place.
7. **What counts as being there.** `opac.portal.place_looks_at` (Koha: `SearchLimitLibrary`): `homebranch`, the Items that belong to the branch, Koha's default; `holdingbranch`, the ones that are there now; or `both`, where either is enough.
8. **The groups offered** are the ones marked for it on the page of the [groups of branches](../operations/branch-groups.md): "The public may search only in these branches" and "The staff may search only in these branches" (Koha: `ft_search_groups_opac` and `ft_search_groups_staff`). A group may be only for searching. The list of Items of a staff search in a place shows the Items of that place.
9. **One's own branch first.** With `opac.portal.own_branch_first` (Koha: `SearchMyLibraryFirst`, off), a patron who signed in and searches without naming a place looks in their own branch. The page says so and leads to every branch in one click, and from there the search stays everywhere until a place is chosen again. Who did not sign in, a feed and the API look everywhere. A search that finds nothing in one's own branch is not counted among the [searches without result](searches-without-result.md), and the page is kept by no cache.

A migration adds the two columns of the choices and the two marks of a group.

### The branches and their news

10. **A page of the branches.** `/unidades`, linked at the foot of every page of the OPAC, shows the name, the address, the phone, the e-mail and the web page of each branch, from its registration. With one branch it is the page of that branch, as in Koha. `opac.portal.branch_pages` (Koha: `OPACShowLibraries`, on) turns it off, with its link. The link shows only when the page has something to say: more than one branch the public sees, or the address, the phone, the e-mail or the web page of the one there is; so a library of one branch that registered none of them sees no footer because of it (Koha links the page all the same). With the choice off, the addresses answer that there is no such page.
11. **The branches the public sees.** On the page of the registries, each branch has the mark "The public sees this branch in the catalog" (Koha: `branches.public`), on at first. Without it, as suits a storage room, the branch leaves the page of the branches, "Where to search" and the news to choose. Its Items still show in their titles, with where they are, because a reader may ask for them.
12. **The page of one branch**, `/unidades/3`, has its data, a search box that looks only in it (item 5) and the news. The news of the branch itself are there only when item 13 lets anyone read them; otherwise the ones for every branch are.
13. **Whose news.** News may be of one branch ([news and pages](../interface/news-and-pages.md)), and until now only its signed-in patrons read them. With `opac.portal.news_of_any_branch` (Koha: `OpacNewsLibrarySelect`, off), the list of news has "News of": a branch, or only the ones for every branch, and each news item opens by its address for anyone. A signed-in patron starts at their own branch. Koha puts the choice on the first page; here it is on the list of news, where all of them are, since the first page is composed by the library.

A migration adds the two columns of the choices and the table `branches_not_public`. Another adds the column of item 1a.

## 2. Koha origins

`opac-detail.tt` (the column of the branch), `Koha/SearchEngine/Elasticsearch/Search.pm` and `C4/Search.pm` (the facets), `C4::Search::buildQuery` (`branch:` and `multibranchlimit:`), `C4::Auth::get_template_and_user` (the patron's branch), `Koha::Library::Groups::get_search_groups`, `opac-library.pl`, `opac-main.pl`, and the preferences named in the items above.

## 3. Tests

- `crates/elzevir/tests/branch_portal/mod.rs`: a network of three branches, with Items away from home.
- `crates/elzevir-app/src/search_place.rs`: what each address stands for, and a place that is gone.
- `crates/elzevir-search/src/facets_tests.rs`: the counts of every facet, this one too, against a plain count.
