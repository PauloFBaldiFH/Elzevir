// Elzevir label plans (docs/specs/catalog/labels.md, item 47).
//
// Built into the binary and not meant to be changed: Rust plans every line and bar, and
// this program only puts them where the plan says. Lengths arrive in micrometres; each
// label's lines and bars are relative to the label's top-left corner and clipped to it.

#let plan = json(bytes(sys.inputs.data))
#let um(value) = value * 0.001mm

#set page(width: um(plan.width), height: um(plan.height), margin: 0pt)
// A line is placed by its baseline.
#set text(top-edge: "baseline", bottom-edge: "baseline", hyphenate: false)

#let line-at(line) = place(top + left, dx: um(line.x), dy: um(line.y), box(
  width: 1000mm,
  text(
    font: line.font,
    weight: if line.bold { "bold" } else { "regular" },
    style: if line.italic { "italic" } else { "normal" },
    size: line.size * 1pt,
    line.text,
  ),
))

#let barcode-at(code) = {
  for bar in code.bars {
    place(top + left, dx: um(bar.at(0)), dy: um(code.top), rect(
      width: um(bar.at(1)),
      height: um(code.height),
      fill: black,
      stroke: none,
    ))
  }
  // Centred on the block, by its baseline as every line is.
  place(top + left, dx: um(code.x), dy: um(code.baseline), box(
    width: um(code.width),
    align(center, text(font: "Liberation Mono", size: um(code.size), code.text)),
  ))
}

#let label-at(entry) = {
  place(top + left, dx: um(entry.x), dy: um(entry.y), block(
    width: um(entry.width),
    height: um(entry.height),
    clip: true,
    {
      for line in entry.lines { line-at(line) }
      if entry.barcode != none { barcode-at(entry.barcode) }
    },
  ))
  if entry.outline {
    place(top + left, dx: um(entry.x), dy: um(entry.y), rect(
      width: um(entry.width),
      height: um(entry.height),
      stroke: 0.5pt + red,
    ))
  }
}

#for page in range(calc.max(plan.pages, 1)) {
  if page > 0 { pagebreak() }
  for entry in plan.labels.filter(entry => entry.page == page) { label-at(entry) }
}
