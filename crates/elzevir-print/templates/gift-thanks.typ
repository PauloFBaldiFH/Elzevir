// Elzevir letter of thanks for a gift or exchange (docs/specs/acquisitions/gifts.md,
// item 34).
//
// To write the library's own letter, copy this file into the data directory, edit it and
// name the copy in elzevir.toml:
//
//   [printing]
//   gift_thanks = "modelos/agradecimento.typ"
//
// `paper` has the same fields as in the agreement: `title`, `branch`, `day`, `donor`,
// `address` (its lines), `opening` and `closing` (paragraphs), `rows` (the titles that
// joined the collection, each with `title`, `author`, `isbn` and `copies`) and `texts`.

#let paper = json(bytes(sys.inputs.data)).paper
#let texts = paper.texts

#set page(paper: "a4", margin: (x: 25mm, y: 22mm))
#set text(font: "Libertinus Serif", size: 12pt)
#set par(spacing: 5mm)

#text(weight: "bold", paper.branch) \
#paper.day

#v(6mm)
#paper.donor
#for part in paper.address [ \ #part]

#v(6mm)
#text(size: 14pt, weight: "bold", paper.title)

#for part in paper.opening { par(part) }

#if paper.rows.len() > 0 {
  text(weight: "bold", texts.rows)
  list(..paper.rows.map(row => {
    emph(row.title)
    if row.author != "" { [, #row.author] }
  }))
}

#for part in paper.closing { par(part) }

#block(breakable: false, {
  v(16mm)
  block(width: 75mm, stroke: (top: 0.5pt), inset: (top: 2mm), align(center, paper.branch))
})
