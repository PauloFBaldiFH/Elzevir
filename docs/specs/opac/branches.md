# The branches in the OPAC (v0)

> Status: v0, item `R-05` of the evolution roadmap, third part (enabler R, branch networks). Based on [search and record](search-and-record.md), [advanced search](../catalog/advanced-search.md) and [branch groups](../operations/branch-groups.md). Based on Koha 26.05.06.

A network has one catalog and many doors. The visitor needs to know at which door a copy is, and to look for titles near them.

## 1. Behavior

### Where a copy is

1. **The branch of a copy.** Each copy of a title shows one branch, and `opac.portal.copies_show` (Koha: `OpacLocationBranchToDisplay`) says which: `holding`, the one where the copy is now, or that lent it, which is Koha's default; `home`, the one it belongs to; or `both`, which reads "Centro (belongs to Bairro)" and shows one name alone when the two are the same. The shelf and the call number stay in their own places in the line (Koha: `OpacLocationOnDetail`).
2. **The branches that narrow a search.** `opac.portal.branch_facets` (Koha: `DisplayLibraryFacets`) says which list of branches the filters offer, in the OPAC and in the staff catalog: `holding`, the ones where the Items are now, Koha's default; `home`, the ones they belong to; or `both`, in two lists. The address of each is its own, `f=branch_now:3` and `f=branch:3`. A filter that came in an address kept or saved still holds when its list is not offered, and shows as chosen.
3. **An Item that moves is found where it went.** A return, a transfer or a loan at another branch changes the list of item 2 as soon as it is saved, as the availability does. The list of Items of a search in the staff catalog ([items as a list](../catalog/items-as-a-list.md)) reads the same filter from the database.
4. **Old addresses and sets.** A Koha address with `holdingbranch` narrows by where the Items are now, and `branch` and `homebranch` by where they belong. A set for harvest over field 952 `b` becomes the first, and over 952 `a` the second.

## 2. Koha origins

`opac-detail.tt` (the column of the branch), `Koha/SearchEngine/Elasticsearch/Search.pm` and `C4/Search.pm` (the facets), and the preferences named in the items above.

## 3. Tests

- `crates/elzevir/tests/branch_portal/mod.rs`: a network of three branches, with Items away from home.
- `crates/elzevir-search/src/facets_tests.rs`: the counts of every facet, this one too, against a plain count.
