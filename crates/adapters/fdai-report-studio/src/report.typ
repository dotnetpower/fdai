// Every value comes from data.json. This file holds only the layout, so no text of a report is ever code.
#let d = json("data.json")
#let L = d.labels
#let C = d.colors
#let ink = rgb(C.ink)
#let muted = rgb(C.muted)
#let hair = rgb(C.line)
#let soft = rgb(C.soft)
#let accent = rgb(C.accent)
#let alarm = rgb(C.alarm)
#let possible = rgb(C.possible)

#set document(title: d.title, author: "FDAI")
#set page(
  paper: "a4",
  margin: (x: 17mm, top: 24mm, bottom: 17mm),
  header: { grid(columns: (auto, 1fr, auto), align: horizon, image("logo.png", height: 11pt), text(7.5pt, fill: muted)[#h(10pt) #d.running], text(7.5pt, fill: muted, d.mark)); v(-3pt); line(length: 100%, stroke: 0.4pt + hair) },
  footer: context text(7.5pt, fill: muted)[#d.report_id #h(1fr) #counter(page).display("1 / 1", both: true)],
)
#set text(font: "Pretendard", size: 9.2pt, fill: ink, lang: d.lang)
#set par(leading: 0.62em)
// Korean lines break between words, not inside them.
#show regex("[^\\s]{0,12}[가-힣][^\\s]{0,14}"): it => box(it)
// A long resource name may break anywhere, so that it stays inside its column.
#show regex("[A-Za-z0-9_@.]{22,}"): it => it.text.clusters().join(sym.zws)
#show heading.where(level: 1): it => block(below: 9pt, text(17pt, weight: "semibold", it.body))
#show heading.where(level: 2): it => block(above: 16pt, below: 7pt, text(11pt, weight: "semibold", it.body))

#let ids(v) = text(7.6pt, fill: accent, weight: "medium", v.join("  "))
#let lead(t) = block(below: 11pt, text(10pt, fill: muted, t))
#let tag(p) = box(fill: rgb(p.color), radius: 2pt, inset: (x: 4pt, y: 2pt), baseline: 2pt,
  text(7.6pt, weight: "bold", fill: if p.dark { white } else { ink }, p.code))
#let grid-table(cols, head, rows) = table(
  columns: cols, stroke: (x, y) => (bottom: if y == 0 { 0.7pt + rgb(C.rule) } else { 0.4pt + hair }),
  inset: (x: 5pt, y: 6pt), align: left + top,
  table.header(..head.map(h => text(8pt, weight: "semibold", fill: muted, h))),
  ..rows.flatten(),
)

// Stacked columns: open risks by period and priority.
#let trend(height) = {
  let top = calc.max(1, ..d.trend.map(p => p.total))
  let colors = d.priorities.map(p => rgb(p.color))
  block(width: 100%, {
    text(8pt, fill: muted, d.priorities.map(p => box[#box(width: 7pt, height: 7pt, fill: rgb(p.color)) #p.code #p.meaning]).join(h(9pt)))
    v(5pt)
    grid(columns: d.trend.map(_ => 1fr), column-gutter: 10pt, row-gutter: 4pt, align: center + bottom,
      ..d.trend.map(p => box(height: height, align(bottom, stack(dir: ttb, spacing: 1.2pt,
        align(center, text(8.5pt, weight: "bold", str(p.total))), v(3pt),
        ..p.values.enumerate().rev().filter(x => x.at(1) > 0).map(x =>
          rect(width: 100%, height: (height - 18pt) * x.at(1) / top - 1.2pt, fill: colors.at(x.at(0)), stroke: none,
            inset: 0pt, align(center + horizon, text(7.4pt, fill: if x.at(0) < 2 { white } else { ink }, str(x.at(1)))))))))),
      ..d.trend.map(p => text(7.6pt, fill: muted, p.label)))
  })
}

// ---------- Cover ----------
#page(margin: 0pt, header: none, footer: none, {
  place(top + left, dx: 17mm, dy: 20mm, image("logo.png", height: 24pt))
  place(top + left, dx: 17mm, dy: 84mm, block(width: 150mm, {
    set par(leading: 0.5em)
    text(33pt, weight: "semibold", d.title)
    v(8pt)
    text(12pt, fill: muted, d.cover.join("   ·   "))
    if d.mark != "" { v(2pt); text(9.5pt, fill: accent, weight: "medium", d.mark) }
  }))
  place(bottom + left, image("cover.jpg", width: 210mm))
  place(bottom + left, dx: 17mm, dy: -17mm, text(9.5pt, fill: rgb("FFFFFFCC"), d.cover_foot.join("   ·   ")))
})

// ---------- 1. One page for the decision ----------
#text(19pt, weight: "semibold", d.title)
#v(-5pt)
#text(9pt, fill: muted, d.subtitle)
#v(3pt)
#block(fill: soft, width: 100%, inset: (x: 14pt, y: 13pt), radius: 4pt, {
  text(8.4pt, weight: "semibold", fill: accent, L.first); linebreak(); v(1pt)
  text(12.5pt, weight: "semibold", d.lead)
})
#v(2pt)
#grid(columns: d.cards.map(_ => 1fr), column-gutter: 8pt,
  ..d.cards.map(c => block(width: 100%, stroke: (top: 0.9pt + ink), inset: (top: 8pt), {
    text(8.2pt, fill: muted, c.label); linebreak(); text(25pt, weight: "medium", c.value); linebreak(); text(7.8pt, fill: muted, c.note)
  })))
#v(5pt)
#grid(columns: (1.12fr, 1fr), column-gutter: 18pt,
  [== #L.lines
   #for h in d.headlines.slice(1) { block(below: 11pt, [#text(weight: "semibold", h.title) \ #h.text \ #ids(h.refs.slice(0, calc.min(6, h.refs.len()))) #if h.refs.len() > 6 { text(7.6pt, fill: muted, [+#(h.refs.len() - 6)]) }]) }],
  [== #L.trend
   #trend(150pt)])
#if d.decisions.len() > 0 [
  == #L.decide
  #grid-table((auto, 1fr, 92pt, 112pt), (L.action, L.todo, L.owner, L.due),
    d.decisions.map(a => (ids((a.id,)), [#a.title], [#a.owner], text(fill: if a.late { alarm } else { ink }, weight: if a.late { "semibold" } else { "regular" }, a.due))))
]

// ---------- 2. Risks ----------
#pagebreak()
= #L.risks
#lead(L.risks_note)
#grid-table((auto, 34pt, 1fr, 58pt, 62pt), (L.id, L.priority, L.risk, L.verdict, L.change),
  d.findings.filter(f => f.open).map(f => (ids((f.id,)), tag(f.priority), [#text(weight: "semibold", f.title) \ #text(8.5pt, fill: muted, f.plain)], [#f.verdict], [#f.change])))
#if d.closed.len() > 0 [
  == #L.closed
  #grid-table((auto, 1fr, 66pt, 62pt), (L.id, L.item, L.verdict, L.change),
    d.closed.map(f => (ids((f.id,)), [#text(weight: "semibold", f.title) \ #text(8.5pt, fill: muted, f.why) #h(3pt) #ids(f.refs)], [#f.verdict], [#f.change])))
]

// ---------- 3. Corrections and causes ----------
#if d.corrections.len() + d.allowed.len() > 0 [
  #pagebreak()
  #if d.corrections.len() > 0 [
    = #L.corrections
    #lead(L.corrections_note)
    #for c in d.corrections {
      block(width: 100%, below: 9pt, stroke: (left: 2pt + accent), inset: (left: 10pt, y: 3pt), breakable: false, {
        text(weight: "semibold", c.title); h(6pt); ids((c.id,)); linebreak()
        text(fill: muted, strike(c.from)); [ → ]; text(weight: "bold", c.to); linebreak()
        for s in c.reasons { [#s.text #ids(s.refs) \ ] }
      })
    }
  ]
  #if d.allowed.len() > 0 [
    #v(6pt)
    = #L.allowed
    #lead(L.allowed_note)
    #grid-table((auto, 128pt, 1fr, auto), (L.id, L.item, L.reason, L.record),
      d.allowed.map(a => (ids((a.id,)), [#a.title], a.sentences.map(s => [#s]).join(linebreak()), ids(a.refs))))
  ]
]

// ---------- 4. Incident ----------
#for i in d.incidents [
  #pagebreak()
  = #i.title
  #lead(i.timing)
  == #L.timeline
  #for (n, s) in i.steps.enumerate() {
    let last = n == i.steps.len() - 1
    let c = if s.kind == "attack" { ink } else if s.kind == "detection" { rgb(C.detection) } else { rgb(C.done) }
    if s.gap != none { grid(columns: (62pt, 14pt, 1fr), [], align(center, line(angle: 90deg, length: 15pt, stroke: (paint: muted, dash: "dotted"))), align(horizon, text(7.8pt, fill: muted, s.gap))) }
    grid(columns: (62pt, 14pt, 1fr, auto), column-gutter: 0pt, inset: (y: 3.4pt),
      text(8.4pt, fill: muted, s.at), align(center, move(dy: 2pt, circle(radius: 3.2pt, fill: c, stroke: none))),
      [#text(weight: "semibold", s.title) #h(4pt) #text(8.4pt, fill: muted, s.detail)],
      [#text(7.8pt, fill: c, weight: "medium", s.label) #h(5pt) #ids(s.refs)])
  }
  == #L.impact
  #let W = 176mm
  #let H = 74mm
  #block(width: W, height: H, breakable: false, {
    for e in i.edges {
      let (x1, y1, x2, y2) = (e.x1 * W, e.y1 * H, e.x2 * W, e.y2 * H)
      let mid = x1 + (x2 - x1) * e.bend
      let st = if e.dashed { (paint: possible, thickness: 0.8pt, dash: "dashed") } else { (paint: ink, thickness: 0.9pt) }
      place(curve(stroke: st, curve.move((x1, y1)), curve.line((mid, y1)), curve.line((mid, y2)), curve.line((x2 - 3pt, y2))))
      place(polygon(fill: if e.dashed { possible } else { ink }, (x2, y2), (x2 - 4.5pt, y2 - 2.6pt), (x2 - 4.5pt, y2 + 2.6pt)))
    }
    for b in i.boxes {
      let used = b.reach == "used"
      place(dx: b.x * W, dy: b.y * H, rect(width: b.w * W, height: b.h * H, radius: 3pt, inset: 5pt,
        fill: if used { ink } else if b.reach == "blocked" { rgb(C.closed) } else { white },
        stroke: if used { none } else if b.reach == "unknown" { (paint: possible, thickness: 0.9pt, dash: "dashed") } else if b.reach == "reachable" { 0.9pt + accent } else { 0.6pt + rgb(C.rule) },
        align(left + horizon, { set text(fill: if used { white } else { ink }); set par(leading: 0.42em)
          text(8.2pt, weight: "semibold", b.label); linebreak(); text(7.4pt, b.detail) })))
    }
  })
  #text(8pt, fill: muted, i.legend.map(x => {
    box(baseline: 1pt, rect(width: 13pt, height: 7pt, radius: 1.5pt, fill: if x.reach == "used" { ink } else if x.reach == "blocked" { rgb(C.closed) } else { white },
      stroke: if x.reach == "used" { none } else if x.reach == "unknown" { (paint: possible, thickness: 0.8pt, dash: "dashed") } else if x.reach == "reachable" { 0.8pt + accent } else { 0.5pt + rgb(C.rule) }))
    [ #x.label] }).join(h(12pt)))
  #pagebreak(weak: true)
  == #L.questions
  #grid-table((84pt, 1fr, 1fr, 1fr), (L.question, L.fact, L.judgement, L.limit),
    i.questions.map(q => (text(weight: "semibold", q.question), [#q.fact \ #ids(q.refs)], [#q.judgement], text(fill: muted, q.limit))))
]

// ---------- 5. Actions ----------
= #L.actions
#lead(d.actions_note)
#grid-table((auto, 1fr, 88pt, 118pt, 66pt), (L.id, L.todo, L.state, L.seen, L.due),
  d.actions.map(a => (ids((a.id,)), [#text(weight: "semibold", a.title) \ #text(8.2pt, fill: muted)[#a.owner #h(3pt) #ids(a.findings)]],
    text(weight: if a.alarm { "semibold" } else { "regular" }, fill: if a.alarm { alarm } else { ink }, a.state), [#text(8.5pt, a.seen) \ #ids(a.refs)],
    [#a.due \ #text(8pt, fill: if a.late { alarm } else { muted }, a.left)])))

// ---------- 6. Appendix ----------
#pagebreak()
= #L.limits
#lead(L.limits_note)
#grid-table((auto, 92pt, 62pt, 1fr, 42pt), (L.id, L.source, L.coverage, L.gap, L.acts),
  d.sources.map(s => (ids((s.id,)), [#s.name], text(weight: if s.gap != "" { "semibold" } else { "regular" }, fill: if s.gap != "" { rgb(C.detection) } else { ink }, s.coverage), [#s.gap], align(right, s.rows))))
#if d.gaps.len() > 0 [
  == #L.empty
  #grid-table((172pt, 1fr), (L.item, L.why),
    d.gaps.map(g => (text(weight: "semibold", g.name), [#g.reason])))
]
#if d.reasons.len() > 0 [
  = #L.reasons
  #lead(L.reasons_note)
  #for f in d.reasons {
    block(breakable: false, below: 8pt, [
      #text(weight: "semibold")[#f.id #f.title]
      #v(-4pt)
      #grid(columns: (76pt, 1fr, 104pt), column-gutter: 6pt, row-gutter: 4pt, inset: (y: 0.5pt),
        ..f.sentences.map(s => (text(8.2pt, fill: muted, s.kind), text(8.6pt, s.text), ids(s.refs))).flatten())])
  }
]
= #L.numbers
#grid-table((150pt, 48pt, 1fr), (L.number, L.value, L.how),
  d.figures.map(f => ([#f.label], text(weight: "bold", f.value), text(fill: muted, f.definition))))
