// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

      /* ── Data lineage: the picture, as flow or as nodes ── */
      // Asks for the counts, then draws. A later question makes an earlier answer worthless.
      async function drawFlow() {
        const run = (ox.flowRun = (ox.flowRun || 0) + 1), mine = () => run === ox.flowRun && ox.tab === "flow";
        const slow = setTimeout(() => { if (mine()) { if (ox.flow) $("oxSheet").classList.add("is-busy"); else tell(P().loading(6)); } }, 200);
        try {
          let one = null;
          if (ox.follow) {
            one = ox.one?.id === ox.follow ? ox.one : (await askItems({ id: ox.follow })).items[0] || null;
            if (!mine()) return;
            if (one && one.result !== "open" && ox.scope === "open") { ox.scope = "all"; address(false); tools(); }
          }
          const [f, around] = await Promise.all([loadFlow(one), one ? askItems({ ...filter(), limit: 500 }) : null]);
          if (!mine()) return;
          ox.flow = f; ox.one = one; ox.around = around;
          tell(); paintFlow(f, one);
          if (ox.follow && !one) tell(P().state("empty", { title: T("위반이나 알림을 찾지 못했습니다", "Violation not found"), text: T("지워졌거나 주소가 잘렸습니다. 위의 경로에서 전체 흐름으로 돌아가세요.", "It was deleted or the address is cut off. Go back to the whole flow in the path above.") }));
          // The first look at a large installation counts the read records in steps.
          clearTimeout(ox.again);
          if (!f.reads_complete) ox.again = setTimeout(() => { if (ox.tab === "flow") { kept.clear(); drawFlow(); } }, 2500);
        } catch (err) { if (mine()) tell(P().failure(err, () => { tell(); drawFlow(); })); }
        finally { clearTimeout(slow); if (run === ox.flowRun) $("oxSheet").classList.remove("is-busy"); }
      }

      function paintFlow(f, one) {
        renderCrumbs(); renderSide(); legend();
        // The same picture with other picks, or as nodes, moves into place. One violation is another picture.
        const nodes = ox.as === "nodes", look = `flow:${one ? `${one.id}:${ox.as}` : ""}`, stays = ox.look === look, was = String(ox.look), first = !was.startsWith("flow:");
        const enter2 = stays ? null : cv.swap(), old = stays ? cv.places() : null; ox.look = look;
        point.reset(() => {});
        const boxW = $("oxSheet").clientWidth, W = Math.max($("oxSide").hidden ? 1180 : nodes ? 1110 : 1040, boxW - 44), room = $("oxSheet").clientHeight - 44, colW = W / 6, top = 74;
        const m = model(f), t = f.totals, svg = svgEl("svg", { width: W, height: 100, "aria-hidden": "true" }, "ox-stream");
        const lone = !one && !t.violations && !t.resources && ox.picks.length === 1 && ox.picks[0].c === 0;
        // Some reads belong to no resource, so the canvas has nothing to draw but the list on the right does.
        const loose = lone ? f.sources.find((x) => x.id === ox.picks[0].k)?.reads || 0 : 0;
        const sums = [loose || m.cols[0].list.reduce((s, n) => s + n.n, 0), t.resources, t.violations, t.judged, t.acted, t.passed];
        const counting = f.reads_complete ? T("읽은 기록", "reads") : T(`읽은 기록 (${Math.floor(f.reads_counted_share * 100)}% 셈)`, `reads (${Math.floor(f.reads_counted_share * 100)}% counted)`);
        const small = [counting, T("리소스", "resources"), ox.scope === "all" ? T("위반과 알림, 해결 포함", "violations and alerts, solved ones too") : T("열린 위반과 알림", "open violations and alerts"), T("판정이 기록됨", "with a verdict"), T("조치가 제안됨", "with a proposed action"), T("해결이 확인됨", "confirmed as solved")];
        const heads = STAGES().map((s, c) => { const n = btn(`ox-stage${ox.stage === c ? " is-open" : ""}`, () => openStage(c), h("span", "", s), h("b", "", N(sums[c])), h("small", "", small[c])); n.title = T(`${s} 단계의 전체 목록`, `Everything in this stage: ${s}`); n.style.left = `${c * colW}px`; n.style.width = `${colW - 14}px`; n.dataset.key = `stage${c}`; return n; });
        const world = dress(`${nodes ? "ox-noding" : "ox-flowing"}${one ? " is-follow" : ""}`);
        const done = () => { fit(null, stays ? 85 : 0); if (stays) cv.settle(old); else enter2({ deeper: Boolean(one) || first }); };
        const trailAt = (y) => { const box = h("div", "ox-trail"); box.style.top = `${y}px`; box.style.width = `${W}px`; return box; };
        if (one && nodes) {
          const trail = trailAt(top + 14); world.replaceChildren(...heads, trail); cv.size(W, room); done(); return drawTrail(trail, one, colW);
        }
        const H = one ? Math.max(170, Math.min(230, room * 0.3)) : Math.max(nodes ? 380 : 430, room - top);
        const bars = (nodes ? layNodes : layFlow)(m, { one, W, H, colW, top, svg });
        svg.setAttribute("height", top + H + 8);
        // Pointing at an entry or a line lights every thread through it.
        let over = svgEl("g", {}, "ox-over"); svg.append(over);
        const paint = (test, readTest, guess) => {
          // The last light fades while the next one comes up.
          const last = over; over = svgEl("g", {}, "ox-over"); last.after(over);
          const out = last.childElementCount && play(last, [{ opacity: 1 }, { opacity: 0 }], 170, { fill: "forwards" });
          if (out) out.onfinish = () => last.remove(); else last.remove();
          if (test) play(over, [{ opacity: 0 }, { opacity: 1 }], 170);
          world.classList.toggle("is-lit", Boolean(test));
          m.links.forEach((x) => x.el.classList.remove("is-on", "is-guess")); bars.forEach((b) => b.classList.remove("is-on"));
          if (!test) return;
          const on = new Set(), sum = new Map(), add = (k, v) => sum.set(k, (sum.get(k) || 0) + v);
          m.paths.filter(test).forEach((p) => { for (let c = 1; c < 6; c += 1) { on.add(`${c}~${p.k[c]}`); if (c < 5) add(`${c}~${p.k[c]}~${p.k[c + 1]}~${p.reach}`, p.n); } });
          m.groups.forEach((g) => g.by.forEach((s) => { const n = readTest(g, s); if (n) { add(`0~${s}~${g.k}~read`, n); on.add(`0~${s}`); on.add(`1~${g.k}`); } }));
          m.links.forEach((x) => { const v = sum.get(x.id); if (!v) return; const p = svgEl("path", { d: x.el.getAttribute("d"), "stroke-width": guess ? (x.c ? 3 : 2.5) : Math.max(1.5, (x.w * Math.min(v, x.v)) / x.v) }, `ox-ribbon is-on${guess && !x.c ? " is-guess" : ""}`); over.append(p); });
          bars.forEach((b) => b.classList.toggle("is-on", on.has(`${b.dataset.c}~${b.dataset.k}`)));
        };
        point.reset(() => (one ? null : paint(null)));
        if (one) {
          const way = [null, one.area, one.origin, one.verdict, one.action, one.result], keys = way.map((k, c) => (c && !m.cols[c].has(k) ? REST : k));
          paint((p) => keys.every((k, c) => !c || p.k[c] === k), (g, s) => (g.k === keys[1] && one.read_by.includes(s) ? 1 : 0), true);
        } else {
          // The reads of the resources behind the lit violations. A resource can carry several of them.
          const readsOf = (test) => { const n = new Map(); m.paths.filter(test).forEach((p) => { const k = `${p.bits}~${p.k[1]}`; n.set(k, (n.get(k) || 0) + p.n); }); return (g) => Math.min(g.n, n.get(`${g.bits}~${g.k}`) || 0); };
          const lightNode = (c, k) => {
            if (c === 0) paint((p) => p.by.includes(k), (g, s) => (s === k ? g.n : 0));
            else if (c === 1) paint((p) => p.k[1] === k, (g) => (g.k === k ? g.n : 0));
            else { const test = (p) => p.k[c] === k; paint(test, readsOf(test)); }
          };
          bars.forEach((b) => point.on(b, () => lightNode(Number(b.dataset.c), b.dataset.k)));
          m.links.forEach((x) => {
            const grip = svgEl("path", { d: x.el.getAttribute("d"), "stroke-width": Math.max(12, x.w), "data-click": "" }, "ox-grip"); grip.dataset.link = x.id;
            const said = svgEl("title"); said.textContent = `${labelOf(x.c, x.a)} → ${labelOf(x.c + 1, x.b)}: ${x.c ? cnt(x.v) : T(`리소스 ${N(x.v)}개`, `${N(x.v)} resources`)}`; grip.append(said);
            point.on(grip, () => { if (x.c === 0) paint(() => false, (g, s) => (s === x.a && g.k === x.b ? g.n : 0)); else { const test = (p) => p.k[x.c] === x.a && p.k[x.c + 1] === x.b; paint(test, readsOf(test)); } });
            // A line means both of its ends, so both become the filter.
            grip.addEventListener("click", () => {
              const add = [[x.c, x.a], [x.c + 1, x.b]].filter(([, k]) => k !== REST).map(([c, k]) => ({ c, k }));
              const next = [...ox.picks.filter((p) => !add.some((a) => a.c === p.c && !inside(p.k, a.k))), ...add];
              if (JSON.stringify(next) === JSON.stringify(ox.picks)) { ox.shut = false; ox.stage = null; drawFlow(); } else drill(next);
            });
            svg.insertBefore(grip, over);
          });
        }
        const empty = !one && !t.violations && !t.resources;
        world.replaceChildren(svg, ...heads, ...bars, ...(empty ? [h("p", "ox-none", loose ? T("이 기록은 리소스에 이어지지 않아 그릴 흐름이 없습니다. 오른쪽 목록에서 원본 기록을 열 수 있습니다.", "These reads belong to no resource, so there is no flow to draw. Open the original records from the list.") : T("고른 조건에 맞는 기록이 없습니다. 위의 경로에서 한 단계 돌아가세요.", "Nothing matches these picks. Go one step back in the path above."))] : []));
        bars.forEach((b) => { b.dataset.key = `${b.dataset.c}~${b.dataset.k}`; });
        cv.size(W, one ? top + H + 338 : top + H + 8);
        const trail = one ? trailAt(top + H + 24) : null; if (trail) world.append(trail);
        done();
        if (trail) drawTrail(trail, one, colW);
        else if (!ox.drawn) play(svg, [{ clipPath: "inset(0 100% 0 0)" }, { clipPath: "inset(0 0 0 0)" }], 700, { easing: "ease-out" });
        ox.drawn = true;
      }

      // Flow view: bars as high as what passes them, ribbons as wide as their count.
      function layFlow(m, { one, H, colW, top, svg }) {
        const bar = 10, lab = one ? 32 : 36, gapY = one ? 10 : 22, cols = m.cols;
        const space = (c) => H - gapY * (cols[c].list.length - 1), total = (c, side) => cols[c].list.reduce((s, n) => s + n[side], 0) || 1;
        const kRead = Math.min(26, Math.min(space(0) / total(0, "out"), space(1) / total(1, "in")) * 0.72), kItem = Math.min(26, Math.min(...[1, 2, 3, 4, 5].map((c) => space(c) / total(c, c === 1 ? "out" : "in"))) * (one ? 0.8 : 0.72));
        const scale = (c) => (c === 0 ? kRead : kItem), idx = (c, k) => cols[c].list.findIndex((n) => n.k === k), get2 = (c, k) => cols[c].get(k);
        cols.forEach((col, c) => {
          const list = col.list; list.forEach((n) => { n.h = Math.max(4, n.in * (c > 0 ? scale(c - 1) : 0), n.out * scale(c)); });
          const need = list.reduce((s, n) => s + Math.max(n.h, lab), 0), g = Math.min(one ? 14 : 46, (H - need) / Math.max(1, list.length));
          let y = top + (H - need - g * (list.length - 1)) / 2;
          list.forEach((n) => { const box = Math.max(n.h, lab); n.x = c * colW + 6; n.y = y + (box - n.h) / 2; n.yi = n.y; n.yo = n.y; y += box + g; });
        });
        const deep = (x) => DEPTH[x.reach] ?? 0;
        m.links.sort((x, y) => x.c - y.c || idx(x.c, x.a) - idx(y.c, y.a) || deep(y) - deep(x) || idx(x.c + 1, x.b) - idx(y.c + 1, y.b));
        m.links.forEach((x) => { const a = get2(x.c, x.a); x.w = Math.max(1, x.v * scale(x.c)); x.ya = a.yo + x.w / 2; a.yo += x.v * scale(x.c); });
        [...m.links].sort((x, y) => get2(x.c, x.a).y - get2(y.c, y.a).y || deep(y) - deep(x)).forEach((x) => { const b = get2(x.c + 1, x.b); x.yb = b.yi + x.w / 2; b.yi += x.v * scale(x.c); });
        m.links.forEach((x) => { const x1 = get2(x.c, x.a).x + bar, x2 = get2(x.c + 1, x.b).x, q = (x1 + x2) / 2; x.el = svgEl("path", { d: `M${x1} ${x.ya}C${q} ${x.ya} ${q} ${x.yb} ${x2} ${x.yb}`, "stroke-width": x.w }, `ox-ribbon reach-${x.c === 0 ? "read" : deep(x)}`); svg.append(x.el); });
        return cols.flatMap((col, c) => col.list.map((n) => {
          const b = btn(`ox-bar-node${c === 5 && n.k === "open" ? " is-missing" : ""}`, () => enter(c, n.k, b), h("i"), h("span", "", h("strong", "", labelOf(c, n.k)), h("small", "", sizeText(c, n)))), hh = Math.max(n.h, lab);
          Object.assign(b.style, { left: `${n.x}px`, top: `${n.y + n.h / 2 - hh / 2}px`, height: `${hh}px`, width: `${colW - 26}px` }); b.firstChild.style.height = `${n.h}px`; b.dataset.c = c; b.dataset.k = n.k; b.title = `${labelOf(c, n.k)}\n${hintOf(n)}`; return b;
        }));
      }

      // Node view: every entry is a card. A stacked card still holds more, a plain one is a single thing.
      function layNodes(m, { H, colW, top, svg }) {
        const tight = colW < 195, hh = 58, w = colW - (tight ? 34 : 44), cols = m.cols, tops = Math.max(...m.links.filter((x) => x.c).map((x) => x.v), 1), topR = Math.max(...m.links.filter((x) => !x.c).map((x) => x.v), 1);
        cols.forEach((col, c) => { const g = Math.min(34, (H - col.list.length * hh) / Math.max(1, col.list.length)); let y = top + 6 + (H - col.list.length * hh - g * (col.list.length - 1)) / 2; col.list.forEach((n) => { n.x = c * colW + 4; n.y = y; y += hh + g; n.i = 0; n.o = 0; }); });
        const pairs = new Map();
        m.links.sort((x, y) => (DEPTH[x.reach] ?? 0) - (DEPTH[y.reach] ?? 0)).forEach((x) => { const k = `${x.c}~${x.a}~${x.b}`; pairs.set(k, [...(pairs.get(k) || []), x]); });
        pairs.forEach((list) => list.forEach((x, i) => {
          const a = cols[x.c].get(x.a), b = cols[x.c + 1].get(x.b), x1 = a.x + w, x2 = b.x - 5, y1 = a.y + hh / 2 + (i - (list.length - 1) / 2) * 5, y2 = b.y + hh / 2 + (i - (list.length - 1) / 2) * 5, q = Math.max(18, (x2 - x1) / 2);
          x.w = 1.4 + 4.6 * Math.sqrt(x.v / (x.c ? tops : topR)); x.el = svgEl("path", { d: `M${x1} ${y1}C${x1 + q} ${y1} ${x2 - q} ${y2} ${x2} ${y2}`, "stroke-width": x.w }, `ox-ribbon reach-${x.c === 0 ? "read" : DEPTH[x.reach] ?? 0}`); svg.append(x.el);
        }));
        const svg16 = (d) => `<svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">${d}</svg>`;
        const MARK = ['<path d="M8 2.5v7M5 7l3 3 3-3M3 13h10"/>', "", '<path d="M8 2l5 2v3.6c0 3-2 5.1-5 6.4-3-1.300-5-3.400-5-6.400V4z"/>', '<path d="M3 4.500l1.200 1.200L6.500 3.500M3 11l1.200 1.200L6.500 10M9 5h4.500M9 11.500h4.500"/>', '<path d="M9 2L4 9h4l-1 5 5-7H8z"/>', '<path d="M4 14V2.500M4 3h8l-1.800 2.700L12 8.500H4"/>'].map((d) => d && svg16(d));
        const stageMark = (c) => { const i = h("i", `ox-stage-mark is-${c}`); i.append(drawing(MARK[c])); return i; };
        return cols.flatMap((col, c) => col.list.map((n) => {
          const el = h("div", `ox-node ox-bar-node is-card${isGroup(n) ? " is-fold" : ""}${c === 5 && n.k === "open" ? " is-missing" : ""}`), icon = iconAt(c, n.k);
          const face = btn("ox-face", () => enter(c, n.k, face), icon ? pic(icon) : tight ? null : stageMark(c), h("span", "", h("strong", "", labelOf(c, n.k)), h("small", "", sizeText(c, n))));
          face.title = `${labelOf(c, n.k)}\n${hintOf(n)}`; el.append(face); el.dataset.c = c; el.dataset.k = n.k;
          const parts = partsOf(c, n.k), info = c === 1 && parts.length === 3 ? (b) => openResource(thing(parts[2]), b) : c === 2 && parts.length === 2 ? (b) => openRule(parts[1], b) : null;
          if (tight) el.classList.add("is-tight");
          if (info && !tight) { const b = btn("ox-i", () => info(b)); b.append(drawing(INFO)); b.dataset.open = n.k; b.title = T("상세 보기", "Details"); b.setAttribute("aria-label", T(`${labelOf(c, n.k)} 상세 보기`, `Details of ${labelOf(c, n.k)}`)); el.append(b); } else el.classList.add("is-wide");
          Object.assign(el.style, { left: `${n.x}px`, top: `${n.y}px`, width: `${w}px`, height: `${hh}px` }); return el;
        }));
      }

