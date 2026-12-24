# ADR 0034: Holding any edition of a Work

- **Status:** accepted (Paulo, 2026-12-23, roadmap card `T-ADR-07`), with
  alternative B, by his approval of the evolution wave 4 plan in doc 03.
  Card `W4-13` follows it and adds its deviation to
  [known deviations](../known-deviations.md).
- **Roadmap:** [doc 03](../architecture/03-reconstruction-strategy.md),
  "Evolution roadmap (v7.5 audit)", evolution wave 4, group 4.3 (`W4-13`).
- **Basis:** proposal S-OPA-07 of Pass 3 of the v7.5 audit (document 71,
  section 5), approved with the roadmap on 2026-12-19.
- **Specifications it governs:** [holds](../specs/circulation/holds.md),
  [holds to pull](../specs/circulation/holds-to-pull.md),
  [search and record](../specs/opac/search-and-record.md),
  [patron account](../specs/opac/patron-account.md) and the
  [API](../specs/opac/api.md), each updated by the `W4-13` slice that
  touches it.

## Context

A reader wants to read a novel, and any edition will do. The library has the
2005 edition, with a queue of six, and the 2019 one, with a queue of one. On
`main` on 2026-12-23:

1. **A hold is on one Instance**, or on one of its Items
   ([holds](../specs/circulation/holds.md), item 1). The reader has to find
   the other edition, compare the queues and choose. If they hold both, both
   may arrive, and both count towards their limit.
2. **The catalog already knows the family.** The public record draws the
   Work with its Instances, so what is missing is only the request.
3. **The queue belongs to the Instance and is a parity area.** Positions,
   which hold an Item fills, moving a hold, the limits and the list of holds
   to pull are proven on the oracle, and more than thirty modules of the
   store read or write the rows of `holds` by their Instance.

Koha has no Work, but it has a neighbour: with `DisplayAddHoldGroups` (off by
default) a patron's holds on several titles can be put in a **hold group**,
by hand. The group counts as one hold in the limit of holds
(`CanItemBeReserved`). When one is set aside it becomes the target of the
group and the others are passed over (`set_as_hold_group_target`,
`skip_non_target_holds_query`); if it goes back, they count again; when it is
filled, the others are cancelled (`Koha::Hold::fill`). The triage of
preferences postponed `DisplayAddHoldGroups` and says that this card covers
its most common case.

## Decision

1. **A request for a Work is one request with a hold in the queue of each
   edition that serves**, tied together. Each of those holds is an ordinary
   hold on an Instance: it enters at the end of that queue, has a position
   there, and passes nobody. The queue of each edition stays exactly what the
   recorded scenarios say.

2. **Which editions serve.** The Instances of that Work, visible in the
   portal, with at least one Item this patron may hold by the rules of
   [holds](../specs/circulation/holds.md), items 3 to 5. The page says how
   many, and which are left out.
   - A translation is another Work, tied to this one by the Hub, and so is
     an adaptation. They are not part of the request; the record shows them
     beside it, with their own availability.
   - It is not offered for a serial, nor for a Work with an edition whose
     Items are volumes, because "any" would bring volume 2 to whoever wants
     volume 1.
   - It is not offered when only one edition serves: that is an ordinary
     hold.

3. **It counts as one**, in every limit that counts holds, as Koha counts a
   group. Holding the Work and also one of its editions is refused as a
   repeated hold of that edition.

4. **The first one wins.** When an Item is set aside for one of the holds,
   the others are passed over, keep their positions and stop showing on the
   list of holds to pull. If that hold goes back to the queue, they count
   again. When the patron borrows an Item of any edition of the request, the
   request is met and the others end.

5. **It ends whole.** Cancelling, by the patron or the staff, cancels the
   request and not one edition of it. The same goes for a hold not picked up
   by its last day: the patron did not come, and bringing them another
   edition the next day would occupy a second copy. The patron may take one
   edition out of the request instead of cancelling it.

6. **It is pulled once.** The list of holds to pull shows the request on one
   edition only: the one that the function of
   [ADR 0033](0033-which-branch-pulls-a-hold.md) designates, which for a
   request looks at the Items of every edition of it; without designation,
   the first with an Item on the shelf, by the shortest queue ahead of the
   patron and then the most recent edition.

7. **It follows the Work.** An edition cataloged later joins the request at
   the end of its own queue, through the effect queue, when it serves by item
   2. An edition moved to another Work leaves, unless it is the one set
   aside. Merging Works joins their requests, and two of one patron become
   one, with the older day.

8. **The library chooses.** `circulation.holds.any_edition` starts off, on
   an update and in a new library, because it changes what a queue means for
   whoever is in it. When off, nothing of this shows. When on, the portal,
   the API and the desk offer it.

9. **The group is stored without requiring a Work.** The tie is a request
   with its holds, and the Work is an optional field of it. The switch can
   then bring Koha's hold groups as they are, whether or not their titles
   are of one Work, and they behave by items 3 to 5. Creating a group of any
   titles at the desk stays postponed, as in the triage.

## Consequences

- Storage: the request (patron, Work, day, pickup branch) and, in each hold,
  the request it belongs to. One migration. The rows of `holds` keep an
  Instance always, so no reader has to learn a hold without one.
- History: one entry for the request, and in the ended holds one line, with
  the edition that met it. The other holds of the request do not appear as
  cancelled, which would tell the patron and the statistics something false.
- The patron's account shows one line, with the best position and the
  position in each queue on request.
- The queue of an edition gets longer with people who may be met elsewhere.
  Its page says how many of its holds accept another edition, since the
  suggestion to buy for a long queue reads that number.
- Deviations to register with `W4-13`: the request follows the Work by
  itself, where Koha's group is made by hand and stays as it was made; and a
  request not picked up ends whole, where Koha cancels one hold and the
  others of the group go on.

## Alternatives considered

**A. A hold on the Work, with no Instance.** The purest in the model: one
row, pointing to the Work. But a queue is by Instance, so the row would need
a place in several queues at once, and its position would have to be deduced
from the day, which moving a hold by hand (`W2-21`) contradicts. Every reader
of the queue, in a parity area, would learn the exception.

**B. A request with one hold in each queue (recommended).** Koha's own
mechanism, with the Work doing what the staff do by hand there. The queues
stay proven, the common part has an oracle, and Koha's groups can be
brought. Its cost is following the Work (item 7) and counting right (items
3 and 6).

**C. One virtual queue for the Work, that every edition reads.** Fair to the
eye, one line for everybody. It changes the place of people who asked for
one edition only, and gives up parity for the whole queue.

**D. No request: only show the other editions and their queues beside the
record.** It is the first half of `W4-13` and comes anyway. On its own it
leaves the reader choosing and betting, which is the problem.

## Proof required

- On the oracle, with `DisplayAddHoldGroups` replaced for the process and
  inside a transaction that is undone: the count of a group in the limit,
  the target after setting aside, its return to the queue, and what happens
  to the others when it is filled.
- In the store: each case of items 2 to 7, with concurrency (two desks set
  aside an Item of two editions of one request: the second is offered to the
  next in its queue).
- The recorded scenarios of the queue pass with requests in it from other
  patrons.
- Browser script: holding "any edition" from the public record by keyboard,
  and the account with one line.
