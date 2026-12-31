// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

      /* ── The ontology screen (/governance/ontology): three pictures on the shared canvas ──
         01 base · 02 relations · 03 lineage data · 04 lineage picture · 05 path, lists and search
         06 one violation step by step · 07 detail panels and concepts · 08 address, tools and start */
      const API = "/api/v1/governance/ontology";
      const P = () => window.FdaiParts;
      const T = (ko, en) => P().tx(ko, en);
      const N = (n) => Number(n || 0).toLocaleString();
      const cnt = (n) => T(`${N(n)}건`, N(n));
      const $ = (id) => document.getElementById(id);
      const enc = encodeURIComponent;
      const ox = {
        tab: "resource", item: "", concept: "Resource", conceptMap: false,
        open: new Set(), unfolded: new Set(), layers: new Set(),
        scope: "open", as: "flow", picks: [], stage: null, follow: "", one: null, flow: null, around: null,
        side: null, shut: false, what: "", tree: new Set(),
        net: null, graph: null, states: null, look: "",
        rights: null, lines: null, here: null, // who has which role, and the lines made of it
        was: "", trail: [], // the present view and the views before it, as their addresses
      };
      let cv = null; // the shared canvas
      const h = (tag, cls, ...kids) => {
        const n = document.createElement(tag);
        if (cls) n.className = cls;
        n.append(...kids.flat().filter((k) => k !== null && k !== undefined && k !== ""));
        return n;
      };
      const btn = (cls, onClick, ...kids) => { const b = h("button", cls, ...kids); b.type = "button"; b.addEventListener("click", () => onClick(b)); return b; };
      const iconPath = (src) => (/^\/concept-icons\/[a-z]+\.svg$/.test(src) ? src : safeAssetPath(src));
      const pic = (src) => { const i = h("img"); i.src = iconPath(src); i.alt = ""; return i; };
      const INFO = '<svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.5" aria-hidden="true"><circle cx="8" cy="8" r="6.2"/><path d="M8 7.3v3.6M8 5v.1" stroke-linecap="round"/></svg>';
      const LENS = '<svg class="search-ico" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.6" aria-hidden="true"><circle cx="7" cy="7" r="4.8"/><path d="M10.7 10.7L14 14"/></svg>';
      // The drawings above are fixed texts of this file; nothing that was read goes through here.
      const drawing = (svg) => document.importNode(new DOMParser().parseFromString(svg.replace("<svg", '<svg xmlns="http://www.w3.org/2000/svg"'), "image/svg+xml").documentElement, true);
      const UNREAD = "not-measured";
      const get = (path) => P().fetchJson(path).then((r) => {
        const d = r.data || r;
        if (r.measurement_state === UNREAD || d.measurement_status === UNREAD) throw new Error(T("데이터베이스가 답하지 않았습니다.", "The database did not answer."));
        return d;
      });
      const query = (q) => Object.entries(q).filter(([, v]) => v !== "" && v !== undefined && v !== null).map(([k, v]) => `${k}=${enc(v)}`).join("&");
      // Answers are kept for a minute, as long as the server keeps its own.
      const kept = new Map();
      function ask(path, q = {}) {
        const url = `${API}/${path}?${query(q)}`, old = kept.get(url);
        if (old && old.at > Date.now() - 60000) return old.got;
        const got = get(url).catch((err) => { kept.delete(url); throw err; });
        if (kept.size > 300) kept.clear();
        kept.set(url, { at: Date.now(), got });
        return got;
      }

      // A Korean word put inside a longer sentence is not found by the page translator, so it is translated here.
      const LACKS = { "DNS 영역": "DNS zone", "가상 네트워크": "Virtual network" };
      const tr = (s) => (s ? T(s, LACKS[s] || window.fdaiV1I18n?.translate?.(s) || s) : s);
      const ago = (sec) => tr(govAgoKo(sec));
      const linkName = (k) => tr(hLinkType(k));
      const broken = (n) => T(`위반한 규칙 ${N(n)}건`, `${N(n)} violated ${Number(n) === 1 ? "rule" : "rules"}`);

      const nameOf = (n) => (rightOf(n.id) && R().titleOf(rightOf(n.id))) || (isRight(n) && T("접근 권한", "Access right")) || (n.resource_type === "subscription" && P().where.nameOf(n.id)) || n.display_name || n.name || shortRefName(n.id);
      // Records that carry a stored code or an English phrase as their name.
      const CAUSES = {
        cpu_saturation: ["CPU 포화", "CPU saturation"], memory_pressure: ["메모리 부족", "Low memory"], error_rate_spike: ["오류율 급증", "Rise in errors"],
        latency_degradation: ["응답 지연 증가", "Slower responses"], availability_drop: ["가용성 저하", "Lower availability"], config_change_event: ["구성 변경", "Configuration change"],
        cost_anomaly_spike: ["비용 급증", "Rise in cost"], traffic_load_surge: ["트래픽 급증", "Rise in traffic"], recovery_readiness_gap: ["복구 준비 부족", "Recovery not ready"],
      };
      const recordName = (n) => {
        const name = nameOf(n), cause = /^(\w+)\s*(?:->|→)\s*(\w+)$/.exec(name), cost = /^Daily Cost \((.*)\)$/.exec(name);
        if (cause && CAUSES[cause[1]] && CAUSES[cause[2]]) return `${T(...CAUSES[cause[1]])} → ${T(...CAUSES[cause[2]])}`;
        if (cost) return T(`하루 비용 (${cost[1]})`, `Daily cost (${cost[1]})`);
        return n.resource_type === "inventory.delta" ? T("FDAI가 읽은 변경", "Change read by FDAI") : name;
      };
      const PART = { "compute.vm-run-command": ["VM 실행 명령", "VM run command"], "compute.vm-extension": ["VM 확장", "VM extension"], "compute.vm-shutdown-schedule": ["VM 자동 종료 일정", "VM shutdown schedule"] };
      const kindOf = (n) => PART[n.resource_type] ? T(...PART[n.resource_type]) : tr(n.resource_type_ko || hResourceType(n.resource_type || n.object_type));
      const typeOf = (n) => window.fdaiProducts?.withProduct(kindOf(n), n.id) ?? kindOf(n);
      const iconOf = (n) => (rightOf(n.id) ? R().iconOf(rightOf(n.id)) : iconForResourceType(n.resource_type || n.object_type, n.id));
      const isRes = (n) => (n.object_type || "Resource") === "Resource";
      const subscriptionNow = () => { const sub = document.querySelector("select[data-sub-filter]")?.value || "all"; return sub === "all" ? "" : sub; };
      const inSub = (n) => { const sub = subscriptionNow(); return !sub || P().where.idOf(n.id) === sub || P().where.keyOf(n.id) === sub; };

      // What rules are called: from every answer that names one.
      const titles = new Map();
      const learn = (id, x) => { if (id && x && (x.title_ko || x.say)) titles.set(id, x); };
      const OUTAGE = "fdai.alert.resource_health_outage";
      function ruleName(id) {
        const t = titles.get(id), say = t?.say || "";
        if (id === OUTAGE) return T("Azure가 알린 장애", "Outage reported by Azure");
        if (t?.title_ko) return T(t.title_ko, t.title_en || t.title_ko);
        if (/^defender\.assessment\./i.test(id) && window.fdaiRuleProblem) return window.fdaiRuleProblem(id);
        // A rule of Azure itself has no name of our own: its message is used, or its key is read as words.
        if (say && !/\(.*_.*\)|required - /.test(say)) return tr(say);
        if (/^azure-policy\.[0-9a-f-]{30,}$/.test(id)) return T(`Azure 정책 ${id.slice(13, 21)}`, `Azure policy ${id.slice(13, 21)}`);
        return id.split(".").pop().replace(/-/g, " ").replace(/^./, (c) => c.toUpperCase());
      }

      /* ── The canvas ── */
      const svgEl = (tag, at, cls) => { const n = document.createElementNS("http://www.w3.org/2000/svg", tag); Object.entries(at || {}).forEach(([k, v]) => n.setAttribute(k, v)); if (cls) n.setAttribute("class", cls); return n; };
      const still = () => matchMedia("(prefers-reduced-motion: reduce)").matches;
      const play = (n, from, ms, more = {}) => cv.play(n, from, ms, more);
      const drawerOpen = () => { const b = $("fdaiDrawerBackdrop"); return Boolean(b && !b.hidden); };
      const drawerFree = () => drawerOpen() && !$("fdaiDrawerBackdrop").classList.contains("is-pin-docked");
      const FLOOR = 0.72; // smaller than this the text of a card cannot be read
      const dress = (cls) => { const w = cv.world(); w.className = `fp-canvas-world ox-world ${cls}`; return w; };
      let held = null; // how the picture was fitted last, for a new window size
      const fit = (main = null, ms = 85) => { held = main; cv.fit({ floor: FLOOR, max: 1, main, ms }); };
      const fitsWhole = (s) => { const b = $("oxSheet"); return Math.min((b.clientWidth - 44) / s.w, (b.clientHeight - 44) / s.h) >= FLOOR; };

      /* Links of the card under the mouse light up. While a panel is open, its card stays lit in between. */
      const point = (() => {
        let chosen = null, clear = () => {};
        const off = () => { if (chosen && !chosen.isConnected) chosen = null; if (chosen?.oxLight) chosen.oxLight(); else clear(); };
        return {
          on: (el, light) => { el.oxLight = light; },
          over: (el) => (el?.oxLight ? el.oxLight() : off()),
          choose(from) {
            const el = from?.closest?.(".ox-node, .ox-step, .ox-item, .ox-branch"); if (from && !el) return;
            chosen?.classList.remove("is-sel"); chosen = el || null; el?.classList.add("is-sel");
            if (el) cv.reveal(el);
            off();
          },
          reset: (f) => { clear = f; },
        };
      })();
      const openPanel = (spec, trigger) => { P().drawer.open(spec, trigger); point.choose(trigger); };

      function fillPage() {
        const b = $("oxSheet"), top = b.getBoundingClientRect().top;
        const foot = [...Array(24)].map((_, i) => innerHeight - 2 - i * 6).filter((y) => { const n = document.elementFromPoint(innerWidth / 2, y); return n && !n.closest(".panel-view, .fdai-drawer, .fdai-drawer-backdrop, .drawer-backdrop"); });
        b.style.height = $("oxSide").style.maxHeight = `${Math.max(420, Math.min(innerHeight, ...foot) - top - 12)}px`;
      }
      const tell = (...kids) => { const w = $("oxWait"); w.replaceChildren(...kids); w.hidden = !kids.length; };
