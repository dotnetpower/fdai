// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

      /* ── Address, tools and start ── */
      // What the address says about the view. A drawer adds its own "item" and must not change the view.
      const KEEP = 12;
      function mine() {
        const q = new URLSearchParams();
        if (ox.tab === "resource") { q.set("tab", "instances"); if (ox.item) q.set("root", ox.item); if (ox.layers.size) q.set("with", [...ox.layers].join("~")); }
        if (ox.tab === "concept") { q.set("tab", "schema"); q.set("concept", ox.concept); if (ox.conceptMap) q.set("view", "map"); }
        // What was unfolded is part of the view, so that "back" folds it again and a link shows the same picture.
        if (ox.tab !== "flow" && !(ox.tab === "concept" && ox.conceptMap)) [["open", ox.open], ["unfold", ox.unfolded]].forEach(([k, set]) => { if (set.size) q.set(k, [...set].slice(-KEEP).join("~")); });
        if (ox.tab === "flow") { q.set("tab", "lineage"); if (ox.as === "nodes") q.set("as", "nodes"); if (ox.scope === "all") q.set("scope", "all"); if (ox.picks.length) q.set("pick", ox.picks.map((p) => `${p.c}:${p.k}`).join("~")); if (ox.stage !== null) q.set("stage", ox.stage); if (ox.follow) q.set("follow", ox.follow); }
        return `?${q}`;
      }
      function address(push) {
        const now = mine(); push = push && ox.was !== now; if (push && ox.was) { ox.trail.push(ox.was); renderCrumbs(); } ox.was = now;
        const u = new URL(location.href); u.search = mine();
        if (ox.leaving) { ox.leaving = u; return; }
        if (push && drawerFree()) {
          // An open panel owns the present step of the history. It takes that step back first, then the new view gets its own.
          ox.leaving = u; P().drawer.close();
          setTimeout(() => { const to = ox.leaving; ox.leaving = null; if (to) history.replaceState({ ox: 1 }, "", to); }, 500); return;
        }
        if (u.href !== location.href) history[push ? "pushState" : "replaceState"]({ ox: 1 }, "", u);
      }
      // Closing a drawer steps back in the history a moment later, so a move to another view waits for it.
      function leaveDrawer(then) {
        let done = false;
        const go = () => { if (done) return; done = true; removeEventListener("popstate", after); then(); }, after = () => setTimeout(go);
        addEventListener("popstate", after); P().drawer.close(); setTimeout(go, 200);
      }
      function readAddress() {
        const q = new URLSearchParams(location.search), tab = q.get("tab") || "", item = q.get("item") || "";
        ox.tab = /concept|schema|graph|semantic|knowledge/.test(tab) ? "concept" : tab === "lineage" ? "flow" : "resource";
        if (/^kg:/.test(item)) { ox.tab = "concept"; ox.concept = item.slice(3); } else if (ox.tab === "resource" && (q.get("root") || /^scope-/.test(item))) ox.item = q.get("root") || item;
        ox.detail = item;
        if (q.get("concept")) ox.concept = q.get("concept");
        if (ox.tab === "resource") ox.layers = new Set((q.get("with") || "").split("~").filter((x) => ["rules", "rights", "norights", "parts"].includes(x)));
        ox.open = new Set((q.get("open") || "").split("~").filter(Boolean)); ox.unfolded = new Set((q.get("unfold") || "").split("~").filter(Boolean));
        ox.conceptMap = q.get("view") === "map" || tab === "graph"; ox.follow = q.get("follow") || "";
        ox.as = q.get("as") === "nodes" ? "nodes" : "flow"; ox.scope = q.get("scope") === "all" ? "all" : "open"; ox.stage = /^[0-5]$/.test(q.get("stage") || "") ? Number(q.get("stage")) : null;
        ox.picks = (q.get("pick") || "").split("~").filter((x) => /^[0-5]:./.test(x)).map((x) => ({ c: Number(x[0]), k: x.slice(2) }));
      }

      const seg = (items, active, act, label) => { const g = h("div", "ox-seg"); g.setAttribute("role", "group"); g.setAttribute("aria-label", label); items.forEach(([k, text]) => { const b = btn("", () => act(k), text); b.setAttribute("aria-pressed", String(k === active)); g.append(b); }); return g; };
      // The colours of the lines, with an action that ran only when there is one.
      function legend() {
        const s = $("oxSum");
        const key = (c, t) => h("span", `ox-key ${c}`, h("i"), t);
        s.replaceChildren(...(ox.flow?.columns[4].nodes.some((n) => DEPTH[partsOf(4, n.k)[0]] === 3) ? [key("reach-3", T("조치 실행까지", "Action run"))] : []), key("reach-2", T("승인 요청까지", "Approval requested")), key("reach-1", T("조치 제안까지", "Action proposed")), key("reach-0", T("판정까지", "Judged only")));
      }
      function tools() {
        const box = $("oxTools"), s = $("oxSum"), b = (v) => h("b", "", v);
        const search = $("oxSearch");
        search.placeholder = ox.tab === "resource" ? T("리소스 찾기", "Find a resource") : ox.tab === "concept" ? T("개념 찾기", "Find a concept") : T("위반이나 알림 찾기", "Find a violation or alert");
        search.setAttribute("aria-label", search.placeholder);
        if (ox.tab === "resource") {
          const n = ox.net?.byId.get(ox.item), isOn = (key) => (key === "rights" ? showsRights() : ox.layers.has(key));
          // One resource shows its rights by itself, so switching them off there is a choice of its own.
          const flip = (key) => { if (key !== "rights") { if (!ox.layers.delete(key)) ox.layers.add(key); return; } const want = !showsRights(); ox.layers.delete("rights"); ox.layers.delete("norights"); if (showsRights() !== want) ox.layers.add(want ? "rights" : "norights"); };
          const toggle = (key, label, count) => { const x = btn("ox-toggle", () => { flip(key); tools(); const ready = key === "rights" && isOn(key) && !ox.rights ? loadRights() : null, draw = () => { redraw(resourceSource, ox.item); tools(); }; if (!ready) return draw(); $("oxSheet").classList.add("is-busy"); ready.catch(() => {}).then(() => { $("oxSheet").classList.remove("is-busy"); draw(); }); }, label, count ? h("span", "", N(count)) : ""); x.setAttribute("aria-pressed", String(isOn(key) && Boolean(count))); if (!count) { x.disabled = true; x.title = !n ? T("구독이나 리소스를 고르면 볼 수 있습니다", "Choose a subscription or a resource first") : key === "rules" ? T("여기에는 위반한 규칙이 없습니다", "No rule is violated here") : key === "parts" ? T("여기에 접어 둔 항목이 없습니다", "Nothing is folded here") : T("여기에 주어진 접근 권한이 없습니다", "No access right is given here"); } return x; };
          box.replaceChildren(toggle("rules", T("위반한 규칙", "Violated rules"), n ? new Set(n.v.map((v) => v[1])).size : 0), toggle("rights", T("접근 권한", "Access rights"), countRights(n)), toggle("parts", T("딸린 항목", "Parts"), foldedOf(n)));
          s.replaceChildren(...(ox.net ? [T("리소스 ", "Resources "), b(N(ox.net.counted)), T("개", "")] : []));
          if (ox.net && ox.states?.azure_resource_isolated) s.lastChild.textContent = T(`개 · 연결 없는 리소스 ${N(ox.states.azure_resource_isolated)}개`, ` · ${N(ox.states.azure_resource_isolated)} without a link`);
          if (ox.net?.truncated) s.append(T(" · 많아서 앞부분만 표시", " · only the first part is shown"));
        } else if (ox.tab === "concept") {
          box.replaceChildren(seg([["one", T("고른 개념의 관계", "Relations of one concept")], ["map", T("전체 개념", "All concepts")]], ox.conceptMap ? "map" : "one", (k) => { ox.conceptMap = k === "map"; address(true); show(); }, T("보기", "View")));
          s.replaceChildren(...(ox.graph && ox.states ? [T("개념 ", "Concepts "), b(N(ox.graph.nodes.length)), T("개 중 기록이 있는 것 ", ", with records "), b(N(ox.graph.nodes.filter((n) => amount(n.id)).length)), T("개", "")] : []));
        } else {
          box.replaceChildren(seg([["flow", T("흐름", "Flow")], ["nodes", T("노드", "Nodes")]], ox.as, (k) => { ox.as = k; address(true); tools(); drawFlow(); }, T("보기 방식", "View as")), seg([["open", T("열린 것", "Open")], ["all", T("해결된 것 포함", "With solved")]], ox.scope, (k) => { ox.scope = k; if (k === "open" && ox.one && ox.one.result !== "open") ox.follow = ""; address(true); drawFlow(); tools(); }, T("범위", "Which ones")));
          legend();
        }
      }

      // The item of the address is open again after a reload, and for whoever gets the link.
      function openLinked() {
        if (!ox.drawn) return;
        const id = ox.detail; ox.detail = "";
        if (!id || drawerOpen() || !canAutoOpenDeepLinkInspector("ontology", id, {})) return;
        const card = [...$("oxSheet").querySelectorAll(".ox-i")].find((b) => b.dataset.open === id.replace(/^kg:/, ""));
        if (/^kg:/.test(id)) { if (ox.graph?.nodes.some((n) => n.id === id.slice(3))) openConcept(id.slice(3), card); }
        else if (/^rule:/.test(id)) openRule(id.slice(5), card);
        else if (R().is(id)) openRight(id, card);
        else if (/^scope-.+\//.test(id)) openResource(thing(id), card);
      }

      // The names of who has access need the directory. The picture does not wait for them.
      function lateRights(run) {
        if (ox.rights || !showsRights()) return;
        loadRights().then(() => { if (run !== ox.run || ox.tab !== "resource") return; if (rightsHere().length) drawRelations(resourceSource, { fit: false, hold: ox.item }); tools(); }, () => {});
      }

      async function show() {
        const run = (ox.run = (ox.run || 0) + 1); ox.drawn = false;
        $("oxTabs").replaceChildren(...[["resource", T("리소스 관계", "Resource relations")], ["concept", T("개념 관계", "Concept relations")], ["flow", T("데이터 계통", "Data lineage")]].map(([k, label]) => { const b = btn("", () => { if (ox.tab === k) return; ox.tab = k; ox.open.clear(); ox.unfolded.clear(); ox.spot = null; ox.side = null; closeFinder(); $("oxSearch").value = ""; address(true); show(); }, label); b.setAttribute("role", "tab"); b.setAttribute("aria-selected", String(k === ox.tab)); return b; }));
        tools(); renderCrumbs(); if (ox.tab !== "flow" || !ox.flow) $("oxSide").hidden = !ox.side; fillPage(); tell();
        clearTimeout(ox.again);
        try {
          const old = ox.net && ox.net.at < Date.now() - STALE, places = P().where.load();
          // The lineage draws without the relations and takes the names from them when they are there.
          const net = ox.net && !old ? null : Promise.all([get(`${API}/relations`), places]).then(([g]) => { ox.net = indexGraph(g); updateHeaderSubFilterFromScopes([...ox.net.subs.values()].map((id) => P().where.idOf(id) || P().where.keyOf(id))); });
          const need = [places];
          if (ox.tab === "resource") need.push(net, R().is(ox.item) || ox.layers.has("rights") ? loadRights().catch(() => {}) : null); else net?.then(() => { if (ox.tab === "flow" && ox.flow && run === ox.run) renderCrumbs(); }, () => {});
          if (ox.tab === "concept" && !ox.graph) need.push(get(`${API}/graph`).then((g) => { ox.graph = g; }));
          if (ox.tab !== "flow" && (!ox.states || old)) need.push(get(`${API}/instances/states`).then((s) => { ox.states = s; }));
          const slow = setTimeout(() => { if (run === ox.run) tell(P().loading(6)); }, 150);
          try { await Promise.all(need); } finally { clearTimeout(slow); }
          if (run !== ox.run) return;
          tell();
          if (ox.tab === "resource") {
            // An old link to a right leads to what it is given on, with the right itself open beside it.
            if (R().is(ox.item)) { const id = ox.item, at = rightLines().find((l) => l.r.id === id); if (at) { ox.item = at.to; ox.detail = id; address(false); } }
            if (ox.item && ox.item !== "*" && !ox.net.byId.has(ox.item)) { cv.world().replaceChildren(); tell(P().state("empty", { title: T("리소스를 찾지 못했습니다", "Resource not found"), text: T("지워졌거나 아직 읽지 않은 리소스입니다. 위에서 다른 리소스를 찾으세요.", "It was deleted or has not been read yet. Find another one above.") }), btn("ox-link ox-way", () => setRoot("*"), T("전체 구독 보기", "Show all subscriptions"))); ox.look = ""; tools(); return; }
            if (!ox.item) { const real = (id) => linksOf(id).length; ox.item = [...ox.net.byId.values()].filter((n) => /^compute\./.test(n.type) && inSub(n)).sort((a, b) => real(b.id) - real(a.id))[0]?.id || ox.net.byId.keys().next().value; address(false); }
            if (!ox.item) { tell(P().state("empty", { title: T("아직 읽은 리소스가 없습니다", "No resource has been read yet"), text: T("첫 수집이 끝나면 여기에 관계가 나옵니다.", "The relations appear here after the first read.") })); return tools(); }
            drawRelations(resourceSource); lateRights(run);
          } else if (ox.tab === "concept") { if (!ox.graph.nodes.some((n) => n.id === ox.concept)) ox.concept = "Resource"; if (ox.conceptMap) drawConceptMap(); else drawRelations(conceptSource); }
          else { await drawFlow(); if (!ox.rights) loadRights().then(() => { if (run === ox.run && ox.tab === "flow") drawFlow(); }, () => {}); }
          tools(); report("measured"); ox.drawn = true; openLinked();
        } catch (err) { if (run === ox.run) { report("not-measured"); tell(P().failure(err, show)); } }
      }

      function begin() {
        const sheet = $("oxSheet");
        cv = P().canvas(sheet, {
          item: ".ox-node, .ox-bar-node, .ox-grip", frame: ".ox-frame", lines: ".ox-wires, .ox-names, .ox-stream",
          onPoint: (el) => point.over(el),
          onEmpty: () => { if (drawerFree()) P().drawer.close(); },
          onEscape: () => { if (drawerOpen() || !ox.up) return false; ox.up(); return true; },
        });
        sheet.append(cv.buttons());
        sheet.addEventListener("focusin", (e) => { if (e.target.matches(":focus-visible")) point.over(e.target.closest(".ox-node, .ox-bar-node")); });
        readAddress(); ox.was = mine();
        { const b = $("fdaiDrawerBackdrop"); if (b) new MutationObserver(() => { if (b.hidden) point.choose(null); }).observe(b, { attributes: true, attributeFilter: ["hidden"] }); }
        const search = $("oxSearch"), list = $("oxFindList"), find = $("oxFind"); $("oxSearchBox").prepend(drawing(LENS));
        let w; search.addEventListener("input", () => { clearTimeout(w); w = setTimeout(() => { find.hidden = false; fillFinder(); }, 150); });
        search.addEventListener("focus", () => { if (find.hidden) { ox.every = false; find.hidden = false; list.replaceChildren(); fillFinder(); } });
        search.addEventListener("keydown", (e) => { if (e.key === "Enter") list.querySelector(".ox-item")?.click(); if (e.key === "Escape") { closeFinder(); search.blur(); } if (e.key === "ArrowDown") { e.preventDefault(); list.querySelector(".ox-item")?.focus(); } });
        list.addEventListener("keydown", (e) => { const all = [...list.querySelectorAll("button")], i = all.indexOf(document.activeElement); if (e.key === "ArrowDown") { e.preventDefault(); all[i + 1]?.focus(); } if (e.key === "ArrowUp") { e.preventDefault(); (all[i - 1] || search).focus(); } if (e.key === "Escape") { search.focus(); closeFinder(); } });
        document.addEventListener("pointerdown", (e) => { if (!e.target.closest("#oxFind, #oxSearchBox")) closeFinder(); });
        addEventListener("popstate", () => {
          if (ox.leaving) { const to = ox.leaving; ox.leaving = null; history.pushState({ ox: 1 }, "", to); return; }
          arrive();
        });
        document.querySelector("select[data-sub-filter]")?.addEventListener("change", () => { if (!active()) return; if (ox.tab === "flow") drawFlow(); else if (ox.tab === "resource" && ox.item === "*") drawRelations(resourceSource); });
        addEventListener("fdai:i18n-ready", () => { if (active() && ox.look) show(); });
        let r, last = 0;
        new ResizeObserver(() => {
          const now = panel.clientWidth; if (!now || now === last) return; last = now; clearTimeout(r);
          r = setTimeout(() => { fillPage(); if (ox.tab === "flow" && ox.flow) paintFlow(ox.flow, ox.one); else if (ox.tab === "concept" && ox.conceptMap && ox.graph) drawConceptMap(); else fit(held, 0); }, 80);
        }).observe(panel);
        show();
      }
      // The address was changed by the browser, by a link of another screen or by an answer of the chat.
      function arrive() {
        if (!cv || !active()) return;
        const was = mine(), old = ox.item, place = () => [ox.tab, ox.item, ox.concept, ox.conceptMap].join("|"), stood = place(); if (ox.tab === "resource") ox.item = "";
        readAddress(); if (!ox.item) ox.item = old;
        const now = mine(); ox.was = now;
        if (now === was) return openLinked();
        if (ox.trail.at(-1) === now) ox.trail.pop(); else ox.trail.push(was);
        // The same place with more or less unfolded: the picture changes under the eyes instead of starting again.
        if (place() === stood && ox.drawn && (ox.rights || !ox.layers.has("rights")) && ox.tab !== "flow" && !ox.conceptMap) { drawRelations(ox.tab === "concept" ? conceptSource : resourceSource, { fit: false }); tools(); return openLinked(); }
        ox.spot = null; ox.side = null; ox.shut = false; show();
      }
      // The badge at the top of the page says how fresh the picture is.
      const report = (state) => { panelStates.set("ontology", state); panelSources.set("ontology", "postgres-direct"); if (state === "measured") panelLastFetchedAt.set("ontology", Date.now()); if (active()) updateLiveStatusBadge("ontology", state, "postgres-direct"); };
      const STALE = 300000;
      window.fdaiOntologyScreen = {
        arrive,
        refresh(force) { if (!cv || !active()) return; if (force) { kept.clear(); if (ox.net) ox.net.at = 0; show(); } else report(panelStates.get("ontology") || "loading"); },
        // New data came in: the relations are read again without a jump of the picture.
        async pulse() {
          if (!cv || ox.tab !== "resource" || !ox.net) return true;
          if (ox.pulsing || isGovInteractionBlockedForPulse()) return false; // asked again with the next pulse
          ox.pulsing = true;
          try {
            const net = indexGraph(await get(`${API}/relations?version=${enc(window.FdaiFresh.version().slice(0, 200))}`));
            if (isGovInteractionBlockedForPulse()) return false;
            if (ox.tab !== "resource" || !net.byId.has(ox.item) && ox.item !== "*") return true;
            ox.net = net; report("measured"); drawRelations(resourceSource, { fit: false, hold: ox.item }); tools();
            return true;
          } catch { return false; } finally { ox.pulsing = false; }
        },
        title: () => (ox.tab === "resource" ? ox.net?.byId.has(ox.item) && nameOf(ox.net.byId.get(ox.item)) : ox.tab === "concept" ? cname(ox.concept) : ox.one && ruleName(ox.one.rule)) || "",
      };
      const panel = document.querySelector('.panel-view[data-panel-id="ontology"]');
      const active = () => activeGovernancePanelId() === "ontology";
      // Nothing is read before someone opens the screen.
      const wake = () => { if (!active()) return; if (cv) arrive(); else if (window.FdaiParts?.canvas) begin(); };
      addEventListener("fdai:panelchange", wake);
      new MutationObserver(wake).observe(panel, { attributes: true, attributeFilter: ["class", "hidden"] });
      if (document.readyState === "loading") document.addEventListener("DOMContentLoaded", wake); else wake();
