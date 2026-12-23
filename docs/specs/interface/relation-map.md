# Blocks and cords outside the canvas

> Status: v0, roadmap item `W3-24` of [doc 03](../../architecture/03-reconstruction-strategy.md) (evolution wave 3). Delivered here: the component and its use in Serials (items 1 to 14). Acquisitions is the next step of the same item. Design: v7.5 audit, S-BLK-10.

The catalog canvas shows a record as blocks joined by cords ([listing](../catalog/listing.md), items 45j to 45l), and the same relations as text ([list of cords](../catalog/cord-list.md)). Serials and Acquisitions have the same kind of question, "what does this belong to, and what came of it?", and answered it with facts spread over several tables. The relation map brings the language of blocks and cords to their pages.

**The rule: a cord is a relation between two entities, never an ornament of the layout.** Two blocks are joined because one row of the database names the other. Nothing is joined because it is near, similar or from the same day.

## 1. The component

1. **One component.** Every module uses the same map: columns of blocks from left to right, and for each block the relations that tie it to blocks further left. A module only declares its columns, its blocks and its relations, each with its words. It does not draw, and it has no text list of its own.
2. **A block** has its kind, its name, and up to a few lines of detail. Its name leads to the page of the entity when there is one and the person may open it. The block of the page itself has no link and is marked as the current one.
3. **A relation has words for each end**: what the right block says of the left one ("issue of") and what the left one says of the right ("issue"). The cord carries one of the two.
4. **A broken cord** is a relation that should have been fulfilled and was not. It is drawn as the catalog draws a missing role, with a broken line, and carries the reason in words in place of the relation. Color and line never say it alone.
5. **The list comes with the drawing.** Below the map, "List of relationships" has one group per block and one line per relation of that block, with the words of that end, the name of the other block and, when the cord is broken, the reason. Both are written from the same declaration, so a cord cannot be drawn without its line. The drawing itself is hidden from screen readers, as in the canvas.
6. **Without a script or on a narrow screen** the blocks are stacked with no cords, and the list says every relation.
7. **Keyboard.** Each block takes the focus. `←` and `→` go to a block it is tied to in the next column, `↑` and `↓` to the one above or below. `Enter` opens the page the name leads to. `C` opens the list at the first line of the block, as in the canvas; there `↑` and `↓` go through the lines, `Enter` goes to the block at the other end, and `Esc` closes the list and gives the focus back to the block it was opened from. The block under the pointer or in focus lights its chain and fades the rest.
8. **Read when shown.** The map stores nothing. It is read for each request from what the entities already record.

## 2. Serials: the page of a subscription

9. **Columns**, on `/equipe/periodicos/assinaturas/{id}`, under the latest issues: the Instance, the subscription, its issues, and the Items made from them.
10. **Relations.**

| Cord | From | Read from |
|---|---|---|
| "subscribes to" | subscription to Instance | the Instance the subscription names |
| "issue of" | issue to subscription | the subscription the issue belongs to |
| "became the item" | issue to Item | the Items made when the issue was received ([receiving](../serials/receiving.md), item 22) |

11. **Which issues.** The latest issues the page already shows ([receiving](../serials/receiving.md), item 27), the expected issue, and every issue that did not come, newest first and at most 12. When the subscription has others, the column says how many and links to the list of issues. An issue leads to its line in that list.
12. **The broken cord of an issue** is drawn for exactly the issues staff may claim ([late issues](../serials/late-issues.md), item 10): late, claimed, missing in any kind, or expected with a planned date of today or earlier. Its reason is "late", "claimed", "did not come" or "past its date". An issue that was not published, or whose subscription stopped, owes nothing and has a whole cord.
13. **Items.** At most 6 Items of each issue are shown, in the order they were made, and the issue's block says how many more there are. An Item is named by its barcode, else its inventory number, else its call number, and with a barcode it leads to its place in the catalog. Nothing on it says who has it: the page is outside the Patrons boundary (interaction specification, §18.1).
14. **Who sees it.** Whoever sees the subscription. The map gives no new permission, and a page that cannot read the Instance's family shows the Instance without a link.

## 3. Origin in Koha

None. Koha shows a subscription, its issues and the items of each issue on separate pages (`subscription-detail.pl`, `serials-collection.pl`, `catalogue/detail.pl`).

## 4. Parity

`free`: this is interface. It changes no data.

## 5. Out of scope

- The titles a serial had before and after: the page has its own history of titles ([linking entries](../catalog/linking-entries.md), item 21).
- The order that pays for a subscription: it enters with the cords of Acquisitions.
- Editing by the map: receiving, claiming and the rest stay in their own forms.

## 6. Tests

1. Every relation of a declared map is a line at both of its ends, and a broken one has its reason in both; a relation to a block that is not in the map is neither drawn nor listed.
2. The page of a subscription draws the Instance, the subscription, its issues and the Items made from them, each cord with its words.
3. A late issue older than the latest ones is in the map with a broken cord, and an expected issue whose day has not come has a whole one.
4. The page never names a patron.
5. In the browser (`e2e/relation-map.mjs`): the cords are drawn and the late one is broken; the whole journey of item 7 by keyboard; on a narrow screen and without a script, no cord is drawn and the list says the same relations.
