// Elzevir statement that a patron owes nothing (docs/specs/circulation/discharge.md).
//
// To change it, copy this file into the data directory, edit it and name the copy in
// elzevir.toml:
//
//   [printing]
//   discharges = "modelos/nada-consta.typ"
//
// `paper` has `title`, `branch`, `lines`, `id_number`, `code`, `check`, `patron`, `day` and
// `kind` (`on_date` or `closing`). `lines` is the statement as printed here, in the interface's
// language; a text of the library's own is written from `patron`, `day` and `kind`.
// `branch`, `id_number`, `code` and `check` (where the code is checked) may be `none`.

#let paper = json(bytes(sys.inputs.data)).paper

#set page(paper: "a4", margin: 30mm)
#set text(font: "Libertinus Serif", size: 12pt)
#set par(justify: true, leading: 0.8em, spacing: 1.4em)

#align(center, {
  if paper.branch != none {
    text(size: 14pt, weight: "bold", paper.branch)
    v(8mm)
  }
  text(size: 16pt, weight: "bold", paper.title)
})

#v(12mm)
#for line in paper.lines { par(line) }
#if paper.id_number != none { par(paper.id_number) }

#v(30mm)
#align(center, line(length: 70mm, stroke: 0.4pt))

#if paper.code != none {
  v(1fr)
  align(center, text(size: 11pt, paper.code))
  if paper.check != none { align(center, text(size: 9pt, paper.check)) }
}
