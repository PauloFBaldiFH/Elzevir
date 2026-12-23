// Elzevir receipt of a payment or other credit (docs/specs/circulation/receipts.md).
//
// To change the receipt, copy this file into the data directory, edit it and name the
// copy in elzevir.toml:
//
//   [printing]
//   receipts = "modelos/recibo.typ"
//
// `receipt` has `title`, `branch`, `day`, `number`, `patron`, `cardnumber`, `method`,
// `void`, `paid` (each with `what` and `amount`), `available`, `total`, `owed` and `texts`, the
// words around the data in the interface's language. `branch`, `method` and `available` may
// be `none`; every amount is already written out.

// A strip of 80 mm, as receipt printers take, as long as the receipt.
#let width = 80mm

#let data = json(bytes(sys.inputs.data)).receipt
#let texts = data.texts

#set page(width: width, height: auto, margin: 5mm)
#set text(font: "Libertinus Serif", size: 10pt)

#let amounts(..rows) = table(
  columns: (1fr, auto),
  stroke: none,
  inset: (x: 0mm, y: 1.2mm),
  align: (left, right),
  ..rows,
)

#align(center, {
  if data.branch != none {
    text(size: 12pt, weight: "bold", data.branch)
    linebreak()
  }
  data.day
  v(2mm)
  text(size: 13pt, weight: "bold", data.title)
  if data.void {
    linebreak()
    text(weight: "bold", upper(texts.void))
  }
})

#v(2mm)
#texts.number #data.number \
#data.patron \
#texts.cardnumber #data.cardnumber
#if data.at("method", default: none) != none [\
  #data.method]

#if data.paid.len() > 0 {
  v(2mm)
  text(weight: "bold", texts.paid)
  amounts(..data.paid.map(row => (row.what, row.amount)).flatten())
}

#line(length: 100%, stroke: 0.4pt)
#amounts(
  ..if data.available != none { (texts.available, data.available) },
  strong(texts.total), strong(data.total),
  texts.owed, data.owed,
)
