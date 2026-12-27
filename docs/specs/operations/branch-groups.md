# Groups of branches

A network with several branches says which of them act as one. Roadmap item `R-05`, part 1 ([doc 03](../../architecture/03-reconstruction-strategy.md)). Koha: `Koha::Library::Groups`, `Koha::Library::validate_hold_sibling`, `validate_float_sibling` and `get_hold_libraries`.

A library with one branch needs no group, and nothing here changes for it.

## The groups

1. A group has a name, what its branches share, and its branches. It shares **holds**, **returns**, both or nothing. A branch may be in several groups, and two branches share only when one same group has both: with the groups A and B, B and C, the branches A and C share nothing.
2. The page `/equipe/admin/grupos-de-unidades`, linked from Administration, creates, changes and deletes groups, with the circulation policy permission (`circ.change_branch_group`). Tables `branch_groups` and `branch_group_members`.
3. A name is not empty, has at most 100 characters and is no other group's. A group has at least one branch. What was typed stays in the form after a refusal.
4. Deleting a group leaves its branches as they are. A branch that is deleted leaves its groups.
5. Each change shows in the History of the branches it names.
6. **No tree.** In Koha a group has subgroups, but only the root says what is shared, and it is shared by every branch of the root and of its subgroups. Elzevir has the groups that decide and not the levels between them. The Koha switch turns each root into one group (a later part of `R-05`).

## In holds

7. **Who may hold** (rule `holdallowed` = `from_local_hold_group`). The patron's branch is the Item's home branch or shares holds with it. Otherwise the hold is refused (Koha: `branchNotInHoldGroup`), and the message names the groups as the source.
8. **Where to pick up** (rule `hold_fulfillment_policy`). `holdgroup` offers the branches that share holds with the Item's home branch, and `patrongroup` those that share holds with the patron's branch. As in Koha, a branch in no group that shares holds gets no pickup branch at all, not even itself. A pickup outside the group is refused (Koha: `pickupNotInHoldGroup`).
9. **Which hold an Item fills.** An Item that is returned fills a hold when items 7 and 8 allow it, but `patrongroup` is not asked again: Koha asks it only when the hold is placed and when its queue is computed. So where one branch pulls for each hold ([holds-to-pull.md](../circulation/holds-to-pull.md), item 16), the branch chosen obeys `patrongroup`, and a returned Item does not mind it.
10. The renewal refused for a waiting hold, the shorter loan of a much-held title and the suggestions of the queue read the same function.

## In returns

11. **Where the Item stays** (rule `returnbranch` = `returnbylibrarygroup`). An Item returned in a branch that shares returns with its home branch stays there. In any other branch it goes home.

## In searches

11a. **Where to search.** A group may be marked for the public, for the staff or for both, and then "Where to search" offers it ([the branches in the OPAC](../opac/branches.md), items 5 to 9). The mark says nothing about holds or returns.

## Out of scope here

12. What else a Koha group does has its own part: the coordination view of a network, with hiding patrons and limiting the editing of Items (`ft_hide_patron_info`, `ft_limit_item_editing`). `LocalHoldsPriority` by group waits for the priority of local holds itself.

## Proof

- `crates/elzevir-domain/tests/branch_groups_oracle.rs`: the 4,800 answers of Koha that `tools/koha-parity/library_groups.pl` recorded, with four fictional branches and eight ways to group them.
- `crates/elzevir-store/tests/transfers.rs`: the same rules through the commands, and the refusals.
- `crates/elzevir/tests/holds_to_pull.rs` (`the_groups_of_the_network`): the page.
