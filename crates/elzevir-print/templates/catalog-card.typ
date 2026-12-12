// Elzevir catalog card, printed on the back of the title page
// (docs/specs/catalog/catalog-card.md, items 15 to 18).
//
// To change the card, copy this file into the data directory, edit it and name the copy
// in elzevir.toml:
//
//   [printing]
//   catalog_card = "templates/card.typ"
//
// `card` has `call_number` (lines for the left margin), `heading` (the main entry, or
// `none` for a title main entry), `body`, `paragraphs`, `tracings` and `classification`,
// all already punctuated, and `prepared_by`, the line naming the librarian who made the
// card, or `none` (item 19).

// The card: 12.5 cm by 7.5 cm, growing downwards when the text needs it.
#let width = 125mm
#let height = 75mm
// The call number's margin, the first indention (the heading) and the second (the body).
#let margin = 18mm
#let second = 4mm

#let card = json(bytes(sys.inputs.data)).card

#set page(width: width + 10mm, height: auto, margin: 5mm)
#set text(font: "Libertinus Serif", size: 10pt, lang: "pt")
#set par(justify: false, leading: 0.5em, spacing: 0.7em)

// A paragraph that starts at the second indention and goes back to the first.
#let indented(body) = pad(left: margin, par(first-line-indent: (amount: second, all: true), body))

#let content = {
  grid(
    columns: (margin, 1fr),
    align: (left + top, left + top),
    card.call_number.join(linebreak()),
    if card.heading != none {
      card.heading
      parbreak()
      par(first-line-indent: (amount: second, all: true), card.body)
    } else {
      // A title main entry: the body hangs from the first indention.
      par(hanging-indent: second, card.body)
    },
  )
  for paragraph in card.paragraphs {
    indented(paragraph)
  }
  if card.tracings != "" {
    v(2mm)
    indented(card.tracings)
  }
  if card.classification.len() > 0 {
    v(2mm)
    align(right, card.classification.join(h(4mm)))
  }
}

#let inset = 4mm

// Never shorter than the card; longer when the text needs it.
#context {
  let size = measure(block(width: width - 2 * inset, content))
  block(
    width: width,
    height: calc.max(size.height + 2 * inset, height),
    stroke: 0.5pt,
    inset: inset,
    content,
  )
}

// Under the border, as CFB Resolution 184/2017 asks for the librarian's registration.
#if card.prepared_by != none {
  block(width: width, above: 2mm, align(center, text(size: 9pt, card.prepared_by)))
}
