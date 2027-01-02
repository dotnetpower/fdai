// Every value comes from data.json. This file holds only the layout, so no text of an answer is ever code.
#let d = json("data.json")
#let C = d.colors
#let ink = rgb(C.ink)
#let muted = rgb(C.muted)
#let hair = rgb(C.line)
#let soft = rgb(C.soft)

#set document(title: d.title, author: "FDAI")
#set page(
  paper: "a4",
  margin: (x: 19mm, top: 22mm, bottom: 18mm),
  header: { grid(columns: (auto, 1fr), align: (left + horizon, right + horizon), image("logo.png", height: 11pt), text(7.5pt, fill: muted, d.origin)); v(-3pt); line(length: 100%, stroke: 0.4pt + hair) },
  footer: context text(7.5pt, fill: muted)[#h(1fr) #counter(page).display("1 / 1", both: true)],
)
#set text(font: "Pretendard", size: 9.6pt, fill: ink, lang: d.lang)
#set par(leading: 0.66em, spacing: 0.95em)
// Korean lines break between words, not inside them.
#show regex("[^\\s]{0,12}[가-힣][^\\s]{0,14}"): it => box(it)
// A long resource name may break anywhere, so that it stays inside its column.
#show regex("[A-Za-z0-9_@.]{22,}"): it => it.text.clusters().join(sym.zws)
#show heading.where(level: 1): it => block(above: 0pt, below: 8pt, text(16pt, weight: "semibold", it.body))
#show heading.where(level: 2): it => block(above: 15pt, below: 7pt, text(11pt, weight: "semibold", it.body))

#let spans(all) = all.map(one => {
  let it = text(weight: if one.bold { "semibold" } else { "regular" }, one.text)
  if one.code { highlight(fill: soft, extent: 1.5pt, it) } else { it }
}).join()
#let grid-table(b) = table(
  columns: b.widths.map(w => w * 1fr), stroke: (x, y) => (bottom: if y == 0 { 0.7pt + rgb(C.rule) } else { 0.4pt + hair }),
  inset: (x: 4pt, y: 5pt), align: left + top,
  table.header(..b.head.map(h => text(8.4pt, weight: "semibold", fill: muted, h))),
  ..b.rows.flatten().map(cell => text(8.8pt, cell)),
)

#let chart(c) = block(breakable: false, width: 100%, above: 16pt, {
  heading(level: 2, c.title)
  if c.note != "" { text(8pt, fill: muted, c.note); v(2pt) }
  text(8pt, fill: muted, c.lines.map(one => box[#box(width: 8pt, height: 3pt, baseline: -2pt, fill: rgb(one.color)) #one.label]).join(h(10pt)))
  v(3pt)
  let high = 120pt
  grid(columns: (34pt, 1fr), column-gutter: 5pt, row-gutter: 5pt,
    box(height: high, width: 100%, c.ticks.map(tick => place(top + right, dy: (1 - tick.at) * high - 3pt, text(7pt, fill: muted, tick.label))).join()),
    layout(size => box(height: high, width: 100%, {
      for tick in c.ticks { place(top + left, dy: (1 - tick.at) * high, line(length: 100%, stroke: 0.4pt + hair)) }
      for one in c.lines { for part in one.parts {
        let points = part.map(p => (p.at(0) * size.width, (1 - p.at(1)) * high))
        if points.len() == 1 { place(top + left, dx: points.at(0).at(0) - 1.5pt, dy: points.at(0).at(1) - 1.5pt, circle(radius: 1.5pt, fill: rgb(one.color))) } else {
          place(top + left, curve(stroke: 1.2pt + rgb(one.color), curve.move(points.at(0)), ..points.slice(1).map(p => curve.line(p))))
        }
      } }
    })),
    [], grid(columns: (1fr, 1fr), align: (left, right), text(7pt, fill: muted, c.from), text(7pt, fill: muted, c.to)),
  )
})

= #d.title
#if d.more != "" { text(8.6pt, fill: muted, d.more) }

#for b in d.blocks {
  if b.kind == "heading" { heading(level: 2, b.text) }
  else if b.kind == "text" { par(spans(b.spans)) }
  else if b.kind == "item" { block(above: 7pt, below: 7pt, pad(left: b.depth * 12pt, grid(columns: (14pt, 1fr), b.mark, spans(b.spans)))) }
  else if b.kind == "table" { grid-table(b) }
  else { block(fill: soft, width: 100%, inset: 7pt, radius: 3pt, text(8.2pt, b.text)) }
}

#for c in d.charts { chart(c) }
#if d.note != "" { block(above: 14pt, text(8pt, fill: muted, d.note)) }
