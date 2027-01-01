// Elzevir order of a closed basket group (docs/specs/acquisitions/orders.md, item 9), in
// place of Koha's `printbasketgrouppdf`.
//
// `order` has `title`, `day`, `vendor`, `billing`, `delivery`, `comment`, `baskets` (each
// with `name`, `lines`, `total` and `untaxed`; each line with `title`, `isbn`, `quantity`,
// `price`, `total`, `discount`, `tax_rate` and `untaxed`), `notice`, the library's own text
// or `none`, `taxes`, whether the last three columns are printed, `total` and `texts`, the words around the data in the interface's
// language. `billing`, `delivery` and `comment` may be `none`; every amount is already
// written out.

#let data = json(bytes(sys.inputs.data)).order
#let texts = data.texts

// With the columns of the taxes the sheet lies down, so that the title keeps its room.
#set page(paper: "a4", flipped: data.taxes, margin: (x: 18mm, y: 16mm), numbering: "1 / 1")
#set text(font: "Libertinus Serif", size: 10pt)

#text(size: 16pt, weight: "bold", data.title) \
#data.day

#v(3mm)
#grid(
  columns: (auto, 1fr),
  column-gutter: 3mm,
  row-gutter: 1.5mm,
  strong(texts.vendor), data.vendor,
  ..if data.billing != none { (strong(texts.billing), data.billing) },
  ..if data.delivery != none { (strong(texts.delivery), data.delivery) },
  ..if data.comment != none { (strong(texts.comment), data.comment) },
)

#if data.notice != none {
  v(4mm)
  data.notice.split("\n").join(linebreak())
}

#let taxed = data.taxes

#for basket in data.baskets {
  v(5mm)
  text(size: 12pt, weight: "bold", basket.name)
  table(
    // The ISBN goes under the title, which has the room that the amounts leave.
    columns: (1fr, ..range(if taxed { 6 } else { 3 }).map(_ => auto)),
    stroke: (x: none, y: 0.4pt),
    inset: (x: 1.5mm, y: 1.5mm),
    align: (column, _) => if column < 1 { left } else { right },
    table.header(
      strong(texts.title), strong(texts.quantity), strong(texts.price),
      ..if taxed { (strong(texts.discount), strong(texts.tax_rate), strong(texts.untaxed)) },
      strong(texts.total),
    ),
    ..basket.lines.map(line => (
      if line.isbn == "" { line.title } else [#line.title \ #text(size: 9pt)[#texts.isbn #line.isbn]],
      line.quantity, line.price,
      ..if taxed { (line.discount, line.tax_rate, line.untaxed) },
      line.total,
    )).flatten(),
    table.footer(
      table.cell(colspan: if taxed { 5 } else { 3 }, align: right, strong(texts.total)),
      ..if taxed { (strong(basket.untaxed),) },
      strong(basket.total),
    ),
  )
}

#v(5mm)
#align(right, text(size: 12pt, weight: "bold")[#texts.grand_total #data.total])
