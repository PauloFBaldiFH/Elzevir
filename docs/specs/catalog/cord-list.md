# The list of cords

> Status: v0, roadmap item `W3-07` of [doc 03](../../architecture/03-reconstruction-strategy.md) (evolution wave 3), in three steps. Step 1: the list and the `C` key (items 1 to 14). Step 2: the role on the cord and the action that gives it. Step 3: the browser script of the whole journey. Design: v7.5 audit, S-BLK-01 and S-BLK-02.

The cords of the canvas ([listing](listing.md), items 45j to 45l) say how the blocks of a family are linked, but only to someone who sees the drawing: the SVG is `aria-hidden`, no key follows a cord, and a relation to a record outside the family has no cord at all. The list of cords is the same information as text: one line per relation of a block, with what it is, its role, and a way to the block at the other end. The interface calls it "Relationships" ("Relações"), since "cord" is the name of the drawing.

## 1. Behavior

### The list

1. **One list per block.** `GET /equipe/acervo/cordas/{block}` lists the relations of one block of the canvas. `{block}` is `matriz-{id}` (Hub), `obra-{id}` (Work), `instancia-{id}` (Instance), `exemplar-{id}` (Item), `autoridade-{id}` (agent) or `assunto-{id}` (subject). Each block of the canvas carries the same name in `data-block`.
2. **What each block lists**, in this order. "To" is the block at the other end.

| Block | Relations |
|---|---|
| Work | its Hub ("expression of"); each contributor, the main entry first ("written by" for a main entry, "contribution" for the others); each subject ("about"); its Instances ("edition"); its relations to other Works, then those other Works have to it; its linking entries and those that name it ([linking entries](linking-entries.md), item 16); its series |
| Hub | its Works ("work") |
| Instance | its Work ("edition of"); who contributed to it alone ("contribution", [authorities](authorities.md), item 93); its places of publication ("place of publication", item 100); its digital files; its hosts ("in", or the entry's own relationship text); its Items ("item"); its parts ("part"); its linking entries and those that name it |
| Item | its Instance ("item of") |
| Agent | the Works that name it ("main entry of", "contributes to"), then the Instances that do ("contributes to") |
| Subject | the Works about it ("subject of") |

3. **The role comes from the data.** A contribution's line shows the relator terms stored with it, in order, as the [Works dialog](authorities.md) shows them (item 29), and "main entry" when it is one. An agent with several contributions to one Work is one line with every role, as it is one block and one cord. A contribution without a relator term says "role not given": the list never supposes a role. A subject's line names its kind (topic, place, period, person…), from the subject's stored kind.
4. **Relations between Works** come from `work_relations`, in the stored direction ("translation of", "adaptation of", "part of", "supplement to", "continuation of") and in the other ("translated as", "adapted as", "has the part", "has the supplement", "continued by"). The other direction is read, never stored a second time. A series ([series](series.md), item 2) is a description, not a stored Work, so its line has its title and no link; so has a host that its entry only describes ([parts and host](parts-and-host.md), item 2).
5. **An Item's line** names it by its barcode, else its inventory number, else its call number, and gives its desk signal in words (listing.md, item 6). It never says who has the Item: the list is on the catalog's side of the boundary (interaction specification, §18.1).
6. **Digital files.** An Instance with a deposit has a line for it with the deposit's state, under the same rule as its card in the Items column ([deposit](../repository/deposit.md), stage 5, item 16): the repository on, and an operator who may catalogue.
7. **Total and pages.** The list says how many relations the block has and shows 50 at a time, with `?pagina=N` in the address. Only the relations of the page shown are read in full, so the list of an authority with thousands of Works is bounded by the page. The Works of an authority are in the order of their titles, and those of a Hub in the order the canvas shows them.
8. **What the drawing shows is in the list.** Every cord drawn from or to a block in the canvas is a line of that block's list. The list also has what the canvas does not draw: relations to Works of other families, hosts, parts, series, and the Items beyond the badges shown.
9. **Who may open it.** Every staff member: it only reads the catalog. Without a session, the sign-in page. An unknown block, or a name that is not one, answers 404 with the page that explains it.

### In the canvas

10. **`C`** on a block, Item badges included, opens its list in a dialog over the canvas. The focus starts on the first line. `↓` and `↑` go through the lines and then the links to the other pages, and stop at the ends; `Home` and `End` go to the first and the last. `Esc` closes the list and gives the focus back to the block it was opened from. No other key of the canvas acts while the list is open.
11. **`Enter` on a line goes to the block at the other end**: the list closes and the focus is on that block. When its family is on the page, the family opens if it was closed, a hidden Authorities or Hub column is shown again, and the 80/20 focus of another block is undone, since it leaves its neighbours out of reach. When that would leave an edit not sent, the question about discarding it comes first and nothing moves (interaction specification, §3).
12. **A block outside the page** is reached by its address: the listing page that starts at its family, with the family open and the focus on the block. An Item beyond the badges shown is reached by its barcode, as a scan of it is (listing.md, "Barcode scan").
13. **Without the pointer or a script.** Each block of the canvas has a "Relationships" link to its list, except Item badges, which the Instance's list names. The link works without JavaScript, where the list is a page of its own with the same lines and a way back to the family.
14. **Large lists stay lists.** The links to the previous and next page replace the lines in the dialog, with the focus on the first of the new ones.

### The role on the cord

15. **A cord says the role the record gives it.** On the staff canvas the cord of a contributor carries its relator terms in place of "written by" or "contribution", and the cord of a subject its kind (topic, place, person…), with a dotted line. A contribution that is not the main entry and has no relator term says "no role" and has a broken line: the missing role is seen, never supposed. A main entry without a relator term keeps "written by". The line's drawing never says anything the label or the list does not.
16. **One label per authority.** Where the cords of several authorities meet a Work, each keeps its own label, since the roles differ (listing.md, item 45k). A label longer than the gap between the blocks is cut with an ellipsis; the list has it whole. The Authorities column leaves room for the labels while no level is focused. The OPAC canvas keeps the kinds of link it had and one label per trunk: a role there is a decision of the public record, not of this item.
17. **Giving the role from the list.** Whoever may catalogue has "Give the role", or "Change the role", in each contribution's line, in the list of the Work and in that of the agent. `F2` or `E` on the line opens it, as they edit a block of the canvas. The field takes a relator code or term, with the LC relators offered, exactly as the Work's form does ([editing](editing.md), item 45), and `Enter` saves. `Esc` closes the field and returns to the line. An empty role, or one of more than 100 characters, is refused beside the field with what was typed kept.
18. **It is the edit of the Work.** `POST /equipe/acervo/cordas/{block}/papel` stores the Work's contributors through the command its form uses, with only that role changed: the other contributors, their order, the main entry, name parts and identifiers stay as they are, and a term the record wrote beside the old code goes with it. So the change is in the Work's History, and the version the line was read at is sent back. When someone else changed the Work after that, nothing is stored and the list is read again with the reason. Without permission to catalogue, the answer is the refusal page.
19. **An agent with several contributions to one Work** is one line (item 3), which cannot say which of them the role is for. Its line has no action, and the Work's form, where each contribution is a row, gives each its role.
20. **The canvas follows.** After a role was stored, the list shows it at once with "The role was saved", and closing the list reads the canvas again, with the focus on the block the list was opened from or on the one followed. With an edit not sent in the canvas, nothing is read again and the edit stays.

## 2. Origin in Koha

None. Koha's record page lists headings and linked records by MARC field, with no view of a record's relations and no way to follow one by keyboard.

## 3. Parity

`free`: this is interface. The one thing it stores is a contribution's role, through the edit of a Work that exists since [editing](editing.md), so the exported MARC changes only in that name's `$4` or `$e`, as when the Work's form changes it.

## 4. Out of scope

- The place of publication of an Instance: it has no block in the canvas (interaction specification, §10).
- Giving the role of a contributor of one edition from the list (items 17 to 19): the line says the role, and the link is made again with another.
- Drawing a cord between two Works: roadmap item `W3-11`, with the relations it reads from `780` and `785`.
- What other modules hold about a block (holds, orders, subscriptions): `W3-08`.
- Blocks and cords on the pages of Serials and Acquisitions: [relation map](../interface/relation-map.md).
- Listing relations in the OPAC, and roles on its canvas (item 16).
- Relator codes shown as terms in the interface language: roadmap item `W3-09`, which shows vocabulary values in full. The cord and the line show the role as it is catalogued.

## 5. Tests

- `crates/elzevir-store/tests/cords.rs`: every relation of item 2 in both directions, roles, order, totals and pages, unknown blocks.
- `crates/elzevir/tests/cords/`: the page and the dialog, their words, the pages of a long list, the 404, the sign-in, the patron boundary, and that every cord of the canvas is a line of the list.
- `crates/elzevir/tests/cords/role.rs`: a role given and changed, what stays as it was in the Work and in its exported MARC, the History, each refusal, a Work changed meanwhile, and who has no permission.
- `e2e/catalog-cords.mjs`: `C`, the arrows, `Enter`, `Esc`, a block outside the page, a pending edit, the roles on the cords, and a role given by keyboard.
- `e2e/blocks-acceptance.mjs`: the acceptance journey of the design (v7.5 audit, S-BLK-01 and S-BLK-02): the blocks by the arrows, the relations of a Work, a name corrected in 19 Works beside an edit not sent, the public catalog, the old form put back, and the same BIBFRAME before and after. The steps that need undoing (`W3-03`), the impact preview and the old form as a variant (`W3-08`) and cataloguing in series (`W3-10`) come with those items.
