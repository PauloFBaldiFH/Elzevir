# ADR 0033: Which branch pulls the Item of a hold

- **Status:** accepted (Paulo, 2026-12-23, roadmap card `T-ADR-06`), with
  alternative C, by his approval of the enabler R plan in doc 03. Card
  `R-04` follows it.
- **Roadmap:** [doc 03](../architecture/03-reconstruction-strategy.md),
  "Evolution roadmap (v7.5 audit)", enabler R (`R-04`).
- **Basis:** proposals S-RES-05 and S-RED-04 of Pass 3 of the v7.5 audit
  (documents 70, section 4, and 75, section 1), approved with the roadmap
  on 2026-12-19; decision E6 (networks of branches after the pilot).
- **Specifications it governs:** [holds](../specs/circulation/holds.md)
  (section 6, where the computed queue is out of scope today),
  [holds to pull](../specs/circulation/holds-to-pull.md) (items 3 and 6)
  and [transfers](../specs/circulation/transfers.md), each updated by the
  `R-04` slice that touches it.

## Context

A patron asks for a title to pick up at branch A. Copies stand on the
shelves of B and of C. On `main` on 2026-12-23:

1. **The list of holds to pull shows the hold to every branch with an Item
   on the shelf.** Somebody at B and somebody at C both fetch a copy. The
   first check-in takes the hold; the second copy was fetched for nothing.
   With one branch this cannot happen, so the list is right as it is there.
2. **The hold names no branch.** `holds` has the patron, the Instance, the
   Item when one was asked for, the pickup branch and the position.
3. **There is no way to say "it is not on the shelf".** The row stays on the
   list of B every day until somebody marks the Item lost.
4. **The queue is a parity area.** Which hold an Item fills at check-in
   ([holds](../specs/circulation/holds.md), item 13), the positions and the
   rows and numbers of the list are proven against recorded scenarios.

Koha 26.05.06 builds a queue (`C4::HoldsQueue`): for each title with holds
it matches Items to holds and writes one Item per hold in `tmp_holdsqueue`
and `hold_fill_targets`. A nightly program rebuilds it whole
(`misc/cronjobs/holds/build_holds_queue.pl`), and with `RealTimeHoldsQueue`
each event that touches a title rebuilds the queue of that title
(`BatchUpdateBiblioHoldsQueue`). For a hold on the title it tries, in this
order (`MapItemsToHoldRequests`): an Item held at the pickup branch that
belongs to the patron's branch; an Item that belongs to the pickup branch,
wherever it stands; any other Item at the pickup branch; then the other
branches in the order of `StaticHoldsQueueWeight`, or shuffled with
`RandomizeHoldsQueueWeight`, leaving out the closed ones with
`HoldsQueueSkipClosed`. `UseTransportCostMatrix` replaces that order with a
table of costs for each pair of branches. Koha also keeps the older list
(`circ/pendingreserves.pl`), which is the one Elzevir reproduces and which
has the problem of item 1.

## Decision

1. **A hold in the queue has at most one designated branch**: the one that
   should pull. It is kept beside the hold with the moment and the step of
   item 3 that chose it, so the list can say why ("closest to the pickup
   branch in the network's order"). Holds set aside have none, since they
   have their Item.

2. **One pure function decides for a whole title.** `elzevir-domain`
   receives the holds of an Instance in queue order, the Items that can fill
   them (the same test as [holds to pull](../specs/circulation/holds-to-pull.md),
   item 2, plus the rules and transfer limits of
   [holds](../specs/circulation/holds.md), item 13), the order of the
   branches, those closed today and the current designations, and returns
   the designation of each hold. An Item counts for one hold only, so two
   holds are never answered by the same copy. Holds that ask for one Item
   take it first when their position allows, as in Koha.

3. **The order**, for a hold on any Item:
   1. the branch already designated, while it still has an Item that serves.
      Somebody may be at the shelf, and the row must not jump;
   2. the pickup branch;
   3. a branch where an Item of the pickup branch stands, so that the copy
      goes home;
   4. the other branches, in the order the network registers.

   The network's order is one list, the same for every pickup branch, and
   starts as the order of the branch registry. It may be shuffled instead,
   for a network that wants the work spread; the branch drawn is kept, so
   the shuffle does not repeat at each reading. Closed branches may be left
   out; when all that have a copy are closed, the hold waits without a
   designation and the list says so.

4. **It is recomputed as an effect** (doc 05, section 6, rule 4). A command
   that changes what the function reads writes `circ.designate_holds` for
   the Instance in `effect_outbox`, in its own transaction, and the server
   answers with one command that recomputes the title. The commands are
   those after which Koha rebuilds the queue of a title: a hold placed,
   cancelled, suspended, resumed, moved or changed of pickup branch; a
   checkout, a check-in and a transfer; an Item created, deleted, moved or
   changed of status; records merged. The command is idempotent. The hourly
   run recomputes the titles with a hold and no designation, and those whose
   designation no longer holds, so a forgotten event costs an hour and not a
   hold.

5. **"Not found" passes it on.** On its list the branch says that the Item
   is not on the shelf. The mark is on the Item, with who and when, and does
   not change its status: the Item stops counting for any hold until its
   barcode is read again anywhere (check-in, checkout, inventory, transfer).
   The designation goes to the next Item or branch. Items not found are a
   list of their own, from which the staff mark one as lost when they decide
   to. When no Item is left, the hold is listed apart, "no branch can send
   it", with the reason.

6. **A designation is never a condition.** Check-in and checkout go on
   answering as [holds](../specs/circulation/holds.md), items 13 to 17, say:
   any branch that reads an Item fills the first hold of the queue it can,
   designated there or not, and the effect then recomputes the rest. The
   recorded scenarios of the queue pass unchanged, and a designation that is
   late or missing never stops the desk.

7. **The library chooses.** `circulation.holds.pull_by` has two values:
   "every branch with a copy", which is today, and "one branch". An
   installation that updates stays with the first, and so does one with a
   single branch. A new network starts with the second, through the network
   profile (`W4-19`). With the first value nothing is designated and the
   list is the recorded one.

8. **The local priority of holds stays postponed** (`LocalHoldsPriority` and
   its two companions). It is not about who pulls: it lets the patrons of
   the branch that has the Item pass others in the queue, and so changes the
   parity area this decision leaves alone. When a network in use asks for
   it, it enters the rule of item 13 of holds, with its own scenarios, and
   the designation follows the new order without a change here.

## What becomes of each Koha choice

| Koha | Here |
|---|---|
| `StaticHoldsQueueWeight` | The network's order (item 3), brought by the switch. A branch missing from Koha's list is out of the queue there; it comes at the end of the order here, and the switch report names it |
| `RandomizeHoldsQueueWeight` | The shuffled order (item 3) |
| `HoldsQueueSkipClosed` | Closed branches left out (item 3) |
| `HoldsQueuePrioritizeBranch` | None. The row lists every copy of the branch that serves, in shelf order, and names none first; of them, the calculation counts one of the patron's branch when there is one, which is Koha's default |
| `UseTransportCostMatrix` | Postponed, as the triage of preferences decided. The order of item 3 is the same for every pickup branch, and a matrix is not. It resumes when a network shows that one order is not enough, as another source for step 3.4 |
| `RealTimeHoldsQueue` | Always so, through the effect |

## Consequences

- Storage: the designation of a hold, the mark of an Item not found, and the
  order of the branches. One migration, and nothing is read from Koha's
  computed tables, which are rebuilt at will there too.
- `effect_outbox` gains its first reader other than the indexers. `R-04`
  brings it, unless an earlier item has by then.
- The home count and the hub count of holds to pull follow the active branch
  and count what is designated to it.
- The patron sees no difference in place or in the queue.
- Deviations to register with `R-04`: the queue is by branch and not by
  Item; a designated hold does not pass ahead of an earlier one when its
  Item is read, which in Koha happens once the queue is built
  (`_Findgroupreserve` looks at `hold_fill_targets` first); and a branch
  outside Koha's static list is asked last instead of never.

## Alternatives considered

**A. Keep the list as it is.** No cost. Each hold may be pulled once for
each branch with a copy. Good for one branch and for a network with few
holds, and that is why it remains as a choice (item 7).

**B. Koha's queue: one Item per hold, in tables of its own, with a cost
matrix.** The most complete. The matrix has a cell for each pair of branches
(20 branches make 380) that somebody has to fill in and keep. Naming one
Item sends the person after one barcode when the copy beside it would do.

**C. A designated branch, kept with the hold and recomputed as an effect
(recommended).** Covers the real case with one ordered list, says why, and
does not move while somebody is at the shelf. Its cost is the list of
commands that write the effect, which the hourly run covers.

**D. Compute the branch each time the list opens, and keep nothing.** No
table and no effect. But the answer changes under the person who is at the
shelf as soon as a copy comes back elsewhere, the History cannot say who was
asked, and every opening of the list recomputes every title. A home page
that counts would pay the same.

## Proof required

- Unit and property tests of the function: at most one branch per hold, no
  Item for two holds, a valid designation is kept, the same input gives the
  same answer.
- In the store, with three fictional branches: the journey of Pass 3,
  document 75, section 1.3, steps 1 to 4, with the row at one branch only;
  "not found" at B moves it to C; the last one marks "no branch can send
  it"; two desks at once.
- The recorded scenarios of holds and of the pull list pass with both values
  of the choice of item 7 (the list itself is compared with the first).
- The order of item 3 compared with Koha's queue on the oracle, for three
  branches, built inside a transaction that is undone.
- Measure: the recomputation of a title with 200 holds and 100 Items, and
  the desk with 60 stations (`T-MED-05`), without a change in the 95th
  percentile of the checkout beyond the noise of the measure.
