// Elzevir card plans (docs/specs/circulation/patron-cards.md, item 19).
//
// Built into the binary and not meant to be changed: Rust plans every line, bar and
// image, and this program only puts them where the plan says. Lengths arrive in
// micrometres; each card's lines, bars and images are relative to the card's top-left
// corner, drawn in order and clipped to it. Images are read from in-memory files by path.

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

// Dark modules as runs along each row; a run is drawn a hair taller and longer so
// neighbouring runs leave no seam, and the quiet zone stays unprinted (item 51).
#let qr-at(code) = {
  let module = code.size / code.modules
  for run in code.runs {
    place(top + left, dx: um(code.x + run.at(1) * module), dy: um(code.y + run.at(0) * module), rect(
      width: um(run.at(2) * module + 1),
      height: um(module + 1),
      fill: black,
      stroke: none,
    ))
  }
}

#let image-at(entry) = place(top + left, dx: um(entry.x), dy: um(entry.y), image(
  entry.path,
  width: um(entry.width),
  height: um(entry.height),
  fit: "stretch",
))

// A line every step, stronger every fifth and tenth, and the card's size in two
// corners (item 11.3).
#let grid-on(grid, width, height) = {
  let ink = rgb(0, 90, 200, 75%)
  let stroke(k) = if calc.rem(k, 10) == 0 {
    0.45pt + ink
  } else if calc.rem(k, 5) == 0 {
    0.25pt + rgb(0, 90, 200, 55%)
  } else {
    0.1pt + rgb(0, 90, 200, 35%)
  }
  for k in range(int(calc.floor(width / grid.step)) + 1) {
    place(top + left, dx: um(k * grid.step), line(length: um(height), angle: 90deg, stroke: stroke(k)))
  }
  for k in range(int(calc.floor(height / grid.step)) + 1) {
    place(top + left, dy: um(k * grid.step), line(length: um(width), stroke: stroke(k)))
  }
  let size = text(size: 5pt, fill: ink, font: "Liberation Sans", top-edge: "cap-height", grid.size)
  place(top + left, dx: 0.6mm, dy: 0.6mm, size)
  place(bottom + right, dx: -0.6mm, dy: -0.6mm, size)
}

#let card-at(entry) = {
  place(top + left, dx: um(entry.x), dy: um(entry.y), block(
    width: um(entry.width),
    height: um(entry.height),
    clip: true,
    {
      for drawn in entry.drawn {
        if "line" in drawn { line-at(drawn.line) }
        if "barcode" in drawn { barcode-at(drawn.barcode) }
        if "image" in drawn { image-at(drawn.image) }
        if "qr" in drawn { qr-at(drawn.qr) }
      }
      if entry.grid != none { grid-on(entry.grid, entry.width, entry.height) }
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
  for entry in plan.cards.filter(entry => entry.page == page) { card-at(entry) }
}
