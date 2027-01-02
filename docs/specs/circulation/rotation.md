# Balancing the collection among branches

> Status: v1, task `W7-09` of [doc 03](../../architecture/03-reconstruction-strategy.md). Koha 26.05.06, recorded in `koha-collection-balance-oracle.tsv` by `tools/koha-parity/collection_balance.pl`. Not validated with people yet.

Two ways of answering "where should this book stand": a **rotation**, which takes Items from branch to branch on a plan, and a **limit of Items by branch**, which sends a returned book to the branch that has the fewest for its size. An Item on a rotation that is on never follows the limits.

## 1. Rotations

1. **The module** `rotation` starts off ([modules](../operations/modules.md)). Off, its pages do not exist and no return reads a rotation; what was kept stays for when it comes back.
2. **A rotation** (Koha: `stockrotationrotas`) has a [name](../interface/names.md), which no other has, a note, whether it starts again after the last stage (Koha: `cyclical`), and whether it is on (Koha: `active`). Off, its Items go nowhere and follow the usual rule of a return.
3. **Stages** (Koha: `stockrotationstages`), in order: a branch and how many days an Item stands there, from 1 to 3,650. The same branch may come twice. At most 100.
4. **Its home.** By default an Item keeps its home branch while it rotates, so its rules, its reports and its owner do not change. A rotation may say that each stage becomes the home branch, as Koha always does; then the home changes when the Item is sent.
5. **Items** (Koha: `stockrotationitems`) are added by barcode, up to 1,000 at a time, and each is on one rotation at most: adding one that is on another moves it. The page says which barcodes no Item has. An Item starts at the first stage. If it stands there, its days start at once; otherwise they start when it arrives (item 8).
6. **When it moves.** An Item that has stood at its stage for the days of it is due to go to the next one, counted in whole days from the day it arrived: at a stage of 10 days, 9 days later it stays and 10 days later it goes. After the last stage it goes to the first, when the rotation starts again, or leaves the rotation.
7. **Out of place.** An Item that stands at another branch and is not travelling is due to go to the branch of its stage.
8. **Arriving.** An Item read at the branch of its stage starts its days there, whatever brought it.
9. **No run moves anything.** Koha moves the plan in a daily command and then waits for the desk. Here what is due is worked out from the days, so the list below is always of today, and the plan moves when the book leaves.

### What a branch sends

10. **The list** `/equipe/circulacao/rodizio` shows, for a branch, the Items that stand there and are due: title, barcode, call number, location, where each goes and why, in the order of the shelves, 50 a page. An Item on loan, in transit, set aside for a hold, lost or withdrawn is not there, because nobody finds it on the shelf; it goes when it is returned or is right again. Those a limit between branches does not let go ([transfers](transfers.md), item 11) show apart and say so.
11. **Sending.** The ticked ones are sent at once, and may then leave together in a shipment ([transfers](transfers.md), item 19). One that changed meanwhile is left and counted. An Item that leaves the rotation because it ended stays where it is when the stages are its home, and otherwise goes back to its home branch.
12. **At the check-in desk** the same happens to an Item read there, returned from a loan or taken from the shelf: when it is due it is sent to the next stage, or to the branch of its stage when it is elsewhere, and the desk reads why. A hold comes first, as in every return: the Item answers it and its plan waits.
13. **A limit between branches** that forbids the move keeps the Item where it was read. Koha passes over the limits.
14. **Keeping it longer** (Koha: `toggle_indemand`). From the page of the rotation, an Item in demand stays at its stage for the same days once more. Pressed again, it is undone. Pressed while the Item is on its way to the next stage, the journey is cancelled and its days start again at the stage it was leaving.
15. **Changing a rotation.** Stages may be added, changed, moved and taken out. One that has Items is not taken out: they are moved or removed first, because Koha drops them from the rotation without a word. Removing a rotation asks first, saying how many Items it has, and leaves each where it stands.
16. **Who.** `rotation_plans` keeps the rotations (Koha: `stockrotation.manage_rotas`) and `rotation_items` adds, removes and keeps Items longer (Koha: `manage_rota_items`). The list of item 10 is for who works at the desk, within the branches they reach.
17. **History.** A rotation has its History, and what it does to an Item shows in the Item's.
18. **Merging, moving and deleting.** An Item moved to another record stays on its rotation. A deleted one leaves it, and does not come back to it when it is restored.

## 2. Limits of Items by branch

19. **The choice** `circulation.branches.item_limits` starts off (Koha: `UseLibraryFloatLimits`). It is for a collection that floats: one whose return rule leaves the Item where it was returned.
20. **The limits** (Koha: `library_float_limits`) are kept by circulation policy and branch, from 0 to 1,000,000, on the page of the limits between branches. Empty is no limit, and that branch takes no part. Zero sends its returns away and brings it none. Two people who change the same limits at once do not undo each other: the second is told, and keeps what they typed.
21. **On a return**, when the rule keeps the Item at the desk's branch and that branch has a limit for its policy, the Item goes to the branch with the smallest share: the Items of the policy that stand there and are not on loan, plus those on their way to it, less those on their way from it, over its limit. The Item being returned counts at the desk. The branch of the desk wins a tie.
22. **A tie of two others** goes to the first by name. Koha draws one, so the same return may give two answers.
23. **Who may take it.** With `returnbylibrarygroup`, only branches that share returns with the desk. A branch a limit between branches does not let it go to is passed over for the next one.
24. The limits are asked whenever the return keeps the Item at the desk, at its home branch too, as in Koha. A limit is not a wall: a branch over its limit still takes Items when the others are fuller, and one under it still sends an Item to an emptier one. A hold comes first.

## 3. From Koha

25. The switch brings `stockrotationrotas`, `stockrotationstages` and `stockrotationitems`, with each stage as the home branch, as there. The days of an Item start at the arrival of its last `StockrotationAdvance` transfer, and one just put on the rotation (`fresh`) starts at the first stage, as it would there. A stage of a branch that did not come, an Item that did not come, and a rotation with no stage left are counted and left. `StockRotation` switches the module on.
26. It brings `library_float_limits`, and `UseLibraryFloatLimits` as the choice of item 19.

## 4. Edge cases

1. A book lent at the end of its stage and returned a month later goes to the next stage from the desk it was returned at, or stays when that is the next branch.
2. A stage shortened while an Item stands there may make it due at once.
3. Two desks send the same Item: the second finds it in transit and counts it as changed.
4. A rotation of one stage that starts again: the Item is due to go where it is, so its days start again and nothing moves.
5. An Item whose branch is changed by hand starts its days at its stage when a desk reads it there.
6. An Item added to a rotation with no stage is refused; a rotation is switched on only with one.

## 5. Differences from Koha

- The plan moves when the book leaves, not when a command runs (item 9). The recorded stage after each move is the same.
- A lost or withdrawn Item, and one a hold asks for, is not moved (items 10 and 12). Koha asks for its transfer, which nobody can send.
- The home branch is kept unless the rotation says otherwise (item 4), and the limits between branches are kept (item 13).
- A tie is not drawn (item 22).

## 6. Out of scope

- The e-mail of `stockrotation.pl` to each branch: the list of item 10 is always of today, and its number shows with the work of the branch.
- `rotating_collections`, Koha's older tool that moves a whole list by hand to one branch: sending by hand and shipments do it ([transfers](transfers.md)).
