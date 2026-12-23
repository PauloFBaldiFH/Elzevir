// Elzevir agreement of a gift or exchange (docs/specs/acquisitions/gifts.md, item 33).
//
// To write the library's own agreement, copy this file into the data directory, edit it
// and name the copy in elzevir.toml:
//
//   [printing]
//   gift_agreement = "modelos/termo.typ"
//
// `paper` has `title`, `branch`, `day`, `donor`, `address` (its lines), `opening` and
// `closing` (paragraphs), `rows` and `refused` (each with `title`, `author`, `isbn`,
// `copies` and `destination`) and `texts`, the words around the data in the interface's
// language. The lines for a document, the day and the signatures are filled in by hand.

#let paper = json(bytes(sys.inputs.data)).paper
#let texts = paper.texts

#set page(paper: "a4", margin: (x: 20mm, y: 18mm), numbering: "1 / 1")
#set text(font: "Libertinus Serif", size: 11pt)
#set par(spacing: 3.5mm)

#let line-for(width) = box(width: width, stroke: (bottom: 0.5pt), outset: (bottom: 1.5pt))

#let called(row) = {
  row.title
  if row.author != "" {
    linebreak()
    text(size: 9pt, row.author)
  }
}

#let head(..cells) = table.header(..cells.pos().map(strong))

#text(size: 12pt, paper.branch)

#text(size: 16pt, weight: "bold", paper.title) \
#paper.day

#v(3mm)
#strong(paper.donor)
#for part in paper.address [ \ #part]

#texts.document #line-for(60mm)

#v(2mm)
#for part in paper.opening { par(part) }

#if paper.rows.len() > 0 {
  v(1mm)
  text(weight: "bold", texts.rows)
  table(
    columns: (1fr, auto, auto),
    stroke: (x: none, y: 0.4pt),
    inset: (x: 1.5mm, y: 1.5mm),
    align: (left, left, right),
    head(texts.title, texts.isbn, texts.copies),
    ..paper.rows.map(row => (called(row), row.isbn, row.copies)).flatten(),
  )
}

#if paper.refused.len() > 0 {
  v(1mm)
  text(weight: "bold", texts.refused)
  table(
    columns: (1fr, auto, auto),
    stroke: (x: none, y: 0.4pt),
    inset: (x: 1.5mm, y: 1.5mm),
    align: (left, left, right),
    head(texts.title, texts.destination, texts.copies),
    ..paper.refused.map(row => (called(row), row.destination, row.copies)).flatten(),
  )
}

#v(2mm)
#for part in paper.closing { par(part) }

#block(breakable: false, {
  v(4mm)
  [#texts.signed_on #line-for(45mm)]
  v(14mm)
  grid(
    columns: (1fr, 1fr),
    column-gutter: 12mm,
    ..(paper.donor, paper.branch).map(name => block(
      width: 100%,
      stroke: (top: 0.5pt),
      inset: (top: 2mm),
      align(center, name),
    )),
  )
})
