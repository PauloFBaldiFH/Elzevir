# Groups of branches

A network with several branches says which of them act as one. Roadmap item `R-05`, part 1 ([doc 03](../../architecture/03-reconstruction-strategy.md)). Koha: `Koha::Library::Groups`, `Koha::Library::validate_hold_sibling`, `validate_float_sibling` and `get_hold_libraries`.

A library with one branch needs no group, and nothing here changes for it.

## The groups

1. A group has a name, what its branches share, and its branches. It shares **holds**, **returns**, both or nothing. A branch may be in several groups, and two branches share only when one same group has both: with the groups A and B, B and C, the branches A and C share nothing.
2. The page `/equipe/admin/grupos-de-unidades`, linked from Administration, creates, changes and deletes groups, with the circulation policy permission (`circ.change_branch_group`). Tables `branch_groups` and `branch_group_members`.
3. A name is not empty, has at most 100 characters and is no other group's. A group has at least one branch. What was typed stays in the form after a refusal.
4. Deleting a group leaves its branches as they are. A branch that is deleted leaves its groups.
5. Each change shows in the History of the branches it names.
6. **No tree.** In Koha a group has subgroups, but only the root says what is shared, and it is shared by every branch of the root and of its subgroups. Elzevir has the groups that decide and not the levels between them. The Koha switch turns a tree into groups without levels (item 19).

## In holds

7. **Who may hold** (rule `holdallowed` = `from_local_hold_group`). The patron's branch is the Item's home branch or shares holds with it. Otherwise the hold is refused (Koha: `branchNotInHoldGroup`), and the message names the groups as the source.
8. **Where to pick up** (rule `hold_fulfillment_policy`). `holdgroup` offers the branches that share holds with the Item's home branch, and `patrongroup` those that share holds with the patron's branch. As in Koha, a branch in no group that shares holds gets no pickup branch at all, not even itself. A pickup outside the group is refused (Koha: `pickupNotInHoldGroup`).
9. **Which hold an Item fills.** An Item that is returned fills a hold when items 7 and 8 allow it, but `patrongroup` is not asked again: Koha asks it only when the hold is placed and when its queue is computed. So where one branch pulls for each hold ([holds-to-pull.md](../circulation/holds-to-pull.md), item 16), the branch chosen obeys `patrongroup`, and a returned Item does not mind it.
10. The renewal refused for a waiting hold, the shorter loan of a much-held title and the suggestions of the queue read the same function.

## In returns

11. **Where the Item stays** (rule `returnbranch` = `returnbylibrarygroup`). An Item returned in a branch that shares returns with its home branch stays there. In any other branch it goes home.

## In searches

11a. **Where to search.** A group may be marked for the public, for the staff or for both, and then "Where to search" offers it ([the branches in the OPAC](../opac/branches.md), items 5 to 9). The mark says nothing about holds or returns.

## In the work of the staff

11b. **Whose patrons are seen.** An account with a reach sees the patrons of the branches where it works ([staff profiles](staff-profiles.md), item 42b). When a group is marked **sees the patrons of all of them**, an account that works at one of its branches also sees the patrons of the others. It is part of the same one rule, so searches, records, lists and the writer follow it at once, and the pages that say whose patrons the account sees name the added branches. It does not let the account work there. Koha: `ft_hide_patron_info`, without the permission `view_borrower_infos_from_any_libraries`.
11c. **Whose Items are changed.** Everybody who may change Items changes those of any branch, unless the library keeps its branches apart (item 42e there). A group marked **changes the items of these branches, and of no other** limits the accounts that have a reach with one of its branches to the Items of the group. It says nothing of an account that works at every branch, nor of one with no branch in such a group. Where branches are kept apart, each account keeps to its own, and the mark adds nothing, as `IndependentBranches` comes first in Koha. Suggestions and subscriptions do not follow the mark. Koha: `ft_limit_item_editing`, without the permission `edit_any_item`; there, a branch in no group at all is kept to its own Items as soon as the permission is missing, while here that needs the choice, so that nothing is lost by creating a group elsewhere.
11d. Migration 465 adds the two marks, off in every group.

## The branches side by side

13. **The page.** `/equipe/relatorios/unidades`, in Reports, shows a line for each branch and a column for each list of work: holds to pull, holds waiting, overdue loans, Items said to be returned, notes about loans, Items sent on no shipment, Items on their way there and those late, and enrolments about to end. The last line is the sum. It needs the desk permission, as the reports of circulation.
14. **Which branches.** The report branches of the account ([reports](reports.md), "Report branches"): whoever coordinates the network has them granted on the page of the account. An account without any reads who grants them. A group, chosen above the table, shows only its branches; a group with no report branch of the account is not offered.
15. **Each number opens its list at that branch**, and is counted by what the list itself reads. The lists of overdue loans, of Items said to be returned and of enrolments about to end, which open at the branch of the session, take the branch in their address (`?biblioteca=`) and keep it from page to page. A number whose list the account does not open at that branch stays without a link: the lists that name patrons follow item 42b, and transfers and shipments are of where the account works. The list of enrolments of a branch out of sight is refused.
16. **A column shows only to who opens its list**: the holds waiting need the permission of holds, and the enrolments that of editing patrons.
17. The page counts and names nobody. When a count cannot be read the page says so whole, since a sum without a branch would be false. Loans and returns of each day are in the reports of circulation, by branch.

## The switch from Koha

19. **The groups.** `migrate-koha` brings `library_groups` with the rules of circulation, which name them. A group that exists here with the same name, which a second run or the staff made, stays as it is, and one with none of its branches here is not made; the report names both.
    - **Holds and returns** go by the whole tree in Koha: the root (`ft_local_hold_group`, `ft_local_float_group`) becomes one group with every branch under it.
    - **Searches** (`ft_search_groups_opac`, `ft_search_groups_staff`) go by the group that is marked, with every branch under it.
    - **Patrons seen and Items changed** (`ft_hide_patron_info`, `ft_limit_item_editing`) are marked in the root and go by the part of the tree a branch is in: Koha lets a branch see its part and the parts under it, and those do not see it. Without levels, only the branches directly in each part come together, in a group of their own when the part has others under it (its name with "(2)"). So nobody sees more patrons than before; who saw the parts under it sees fewer, and the staff add a group if they want it.
    - A group with no branch, and one under another that says nothing of its own, do not come; the report counts them.
20. **What each branch shows the public.** `branches.public` decides whether the branch is in the OPAC ([the branches in the OPAC](../opac/branches.md), item 11). A Koha without the column shows every branch.

## Out of scope here

18. `LocalHoldsPriority` by group waits for the priority of local holds itself.

## Proof

- `crates/elzevir-domain/tests/branch_groups_oracle.rs`: the 4,800 answers of Koha that `tools/koha-parity/library_groups.pl` recorded, with four fictional branches and eight ways to group them.
- `crates/elzevir-store/tests/transfers.rs`: the same rules through the commands, and the refusals.
- `crates/elzevir/tests/holds_to_pull.rs` (`the_groups_of_the_network`): the page.
- `crates/elzevir/tests/patron_boundary.rs`, `a_coordinator_sees_the_work_of_the_branches_side_by_side`: the page of item 13 with several branches, and the mark of item 11b at the desk; `crates/elzevir-store/tests/items_apart.rs`, `a_group_keeps_its_items_to_who_works_in_it`: the mark of item 11c.
- `crates/elzevir-app/src/koha_migration/branch_groups.rs`: Koha's trees turned into groups; `crates/elzevir/tests/cli.rs`: the switch of a whole dump.
