// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

      /* ---------------- RESOURCES: Classic, the 2D map and the 3D map ----------------
         Every person comes back to the view they clicked last. A link with mode= or view= wins for that visit
         and is not remembered. The filters, the search and the chosen resource stay when the view changes. */
      const OV_RES_MODES = ["classic", "2d", "3d"];
      const OV_RES_MODE_KEY = "fdai_v1_resources_view";
      const OV_RES_MAP = {
        "2d": { make: "fdaiResourceMap", files: ["fdai-resource-map.js"] },
        "3d": { make: "fdaiResourceCity", files: ["fdai-resource-map.js", "fdai-resource-city.js"] },
      };
      const OV_RES_MAP_LIST = 500;
      const resMap = { engine: null, mode: "", data: null, drawn: null, shown: null, sig: "", filter: "", error: null, view: { level: 0 }, picking: 0, goFirst: false };
      let resPicked = "";
      let resModeAsked = false;
      let resModeClicked = false;

      const ovResOnMap = () => resState.mode === "2d" || resState.mode === "3d";

      /** Whether this browser draws WebGL2, and with `fast` whether a graphics card does the work. */
      const resCanDraw = {};
      function ovResCanDraw(fast) {
        if (resCanDraw[fast] === undefined) {
          const gl = document.createElement("canvas").getContext("webgl2", { failIfMajorPerformanceCaveat: fast });
          resCanDraw[fast] = Boolean(gl);
          gl?.getExtension("WEBGL_lose_context")?.loseContext();
        }
        return resCanDraw[fast];
      }
      const ovResUsableMode = (mode) => (!OV_RES_MODES.includes(mode) ? "" : mode !== "classic" && !ovResCanDraw(false) ? "classic" : mode);

      function ovResModeFromUrl(sp = new URLSearchParams(location.search || "")) {
        const asked = String(sp.get("mode") || "").toLowerCase();
        const mode = ovResUsableMode(asked) || (sp.get("view") ? "classic" : "");
        if (mode) resState.mode = mode;
        return mode;
      }

      /** Chooses the view of the first drawing: the address, then the last click of this person, then the 2D map. */
      function ovResStartMode() {
        if (resState.mode || resModeAsked || resolveActivePanelId() !== "resources" || ovResModeFromUrl()) return;
        resModeAsked = true;
        let kept = "";
        try { kept = window.localStorage.getItem(OV_RES_MODE_KEY) || ""; } catch (_e) { /* The server has it too. */ }
        resState.mode = ovResUsableMode(kept);
        const use = (saved) => {
          const mode = ovResUsableMode(saved) || (ovResCanDraw(true) ? "2d" : "classic");
          if (resModeClicked || resState.mode === mode || ovResModeFromUrl()) return;
          resState.mode = mode;
          renderResourceViews();
        };
        window.FdaiParts.fetchJson("/api/v1/overview/resources/view").then((v) => use(v.readable ? v.view : kept)).catch(() => use(kept));
      }

      function ovResSetMode(mode, { save = false } = {}) {
        if (mode !== "classic" && !ovResCanDraw(false)) {
          window.fdaiShowToast?.(ovResTx("이 브라우저는 3차원 그래픽(WebGL2)을 쓸 수 없어 Classic으로 보여 줍니다.", "This browser cannot use WebGL2 graphics, so the Classic view stays."));
          return;
        }
        if (resState.mode === mode && !save) return;
        resModeClicked = true;
        resState.mode = mode;
        window.FdaiUrlState?.set?.({ mode: save ? mode : null, view: mode === "classic" && resState.view !== "list" ? resState.view : null });
        if (mode === "classic") ovResFull(false);
        renderResourceViews();
        if (!save) return;
        try { window.localStorage.setItem(OV_RES_MODE_KEY, mode); } catch (_e) { /* The server keeps it. */ }
        fetch("/api/v1/overview/resources/view", { method: "PUT", credentials: "same-origin", headers: { "content-type": "application/json" }, body: JSON.stringify({ view: mode }) })
          .then((r) => { if (!r.ok) throw new Error(String(r.status)); })
          .catch(() => window.fdaiShowToast?.(ovResTx("고른 보기를 서버에 저장하지 못해 이 브라우저에서만 기억합니다.", "The view could not be saved on the server, so only this browser remembers it.")));
      }

      const ovResScript = (() => {
        const asked = new Map();
        return (file) => {
          if (!asked.has(file)) {
            asked.set(file, new Promise((resolve, reject) => {
              const s = document.createElement("script");
              s.src = `/assets/${file}`;
              s.onload = resolve;
              s.onerror = () => { asked.delete(file); s.remove(); reject(new Error(file)); };
              document.head.append(s);
            }));
          }
          return asked.get(file);
        };
      })();

      // <ov-res-map-data>
      /* 0 normal, 1 not reported, 2 stopped, 3 failed or degraded, 4 security: what the maps color. */
      const ovResMapCode = (key) => ({ sec: 4, sre: 3, failed: 3, stopped: 2, live: 0 }[key] ?? 1);

      /** The answer of the server as subscriptions with groups with the numbers of their resources. */
      function ovResMapData(answer, words) {
        const { kinds, kind, leaf, names } = answer;
        const icons = [];
        const states = answer.states.map(([status, provisioning]) => ovResState({ status, axes: { provisioning } }));
        const code = states.map((s) => ovResMapCode(s.key));
        const subs = new Map();
        const place = kinds.map(([, scope, group, , icon]) => {
          if (!subs.has(scope)) subs.set(scope, { key: scope, name: words.sub(scope), groups: new Map() });
          const sub = subs.get(scope);
          const key = group.toLowerCase();
          if (!sub.groups.has(key)) sub.groups.set(key, { key, name: group || words.noGroup, items: [], sub });
          if (!icons.includes(icon)) icons.push(icon);
          return { group: sub.groups.get(key), icon: Math.min(254, icons.indexOf(icon)) };
        });
        const n = kind.length;
        const state = new Uint8Array(n);
        const type = new Uint8Array(n);
        const problems = [];
        for (let i = 0; i < n; i += 1) {
          state[i] = code[answer.state[i]];
          type[i] = place[kind[i]].icon;
          place[kind[i]].group.items.push(i);
          if (state[i] > 2) problems.push(i);
        }
        return {
          total: n, state, type, icons, types: icons.length, problems,
          subs: [...subs.values()].map((s) => ({ ...s, groups: [...s.groups.values()] })),
          id: (i) => kinds[kind[i]][0] + leaf[i],
          name: (i) => names[i] || leaf[i],
          icon: (i) => kinds[kind[i]][4],
          group: (i) => place[kind[i]].group,
          stateOf: (i) => states[answer.state[i]],
          rawType: (i) => kinds[kind[i]][3],
          /** The number of a resource, or -1. */
          find(id) {
            const want = String(id || "").toLowerCase();
            const fits = kinds.map(([start]) => (want.startsWith(start.toLowerCase()) ? want.slice(start.length) : null));
            for (let i = 0; want && i < n; i += 1) if (fits[kind[i]] !== null && leaf[i].toLowerCase() === fits[kind[i]]) return i;
            return -1;
          },
        };
      }
      // </ov-res-map-data>

      const ovResMapUrl = () => {
        const url = new URL(ovResUrl({ limit: null, offset: null, lens: null }), location.origin);
        return url.pathname + "/map" + url.search;
      };

      function ovResMapStop() {
        resMap.engine?.stop();
        Object.assign(resMap, { engine: null, mode: "", drawn: null, view: { level: 0 } });
        document.getElementById("ovResStage").replaceChildren();
        document.getElementById("ovResZoom").replaceChildren();
      }

      const ovResLook = () => (document.documentElement.dataset.theme === "dark" ? "dark" : "light");

      /** How much of the right side the detail drawer covers. */
      function ovResCovered() {
        const host = document.getElementById("ovResStage").getBoundingClientRect();
        const drawer = window.FdaiParts.drawer.isOpen() && document.querySelector("#fdaiDrawerBackdrop > .drawer-panel")?.getBoundingClientRect();
        const over = drawer ? host.right - drawer.left : 0;
        return over > 0 && over < host.width - 120 ? { r: over } : {};
      }

      function ovResMapStage(mode) {
        const stage = document.getElementById("ovResStage");
        const host = createEl("div", "ov-res-canvas");
        host.setAttribute("aria-label", mode === "3d" ? ovResTx("리소스 3D 지도", "3D map of the resources") : ovResTx("리소스 지도", "Map of the resources"));
        stage.replaceChildren(host); // the map takes its font and its size from the page
        const engine = window[OV_RES_MAP[mode].make]?.(host, {
          text: { count: ovResCount, pin: (name, n) => ovResTx(`${name}: 문제 ${fmtNum(n)}개, 확대`, `${name}: ${fmtNum(n)} with a problem, zoom in`) },
          icon: (t) => resMap.data.icons[t],
          inset: () => ({ l: 8, t: 8, r: 8, b: 8 }),
          cover: ovResCovered,
          onView: (view) => { resMap.view = view; ovResDrawCrumbs(); ovResDrawSide(); },
          onPick: (n, by) => { if (n !== null && by === "map") ovResMapOpen(n); },
        });
        if (!engine) return false;
        const bar = document.getElementById("ovResZoom");
        bar.replaceChildren(window.FdaiParts.zoomNote({ touch: true }));
        const button = (text, label, run) => {
          const b = createEl("button", "", text);
          b.type = "button";
          b.setAttribute("aria-label", label);
          if (label !== text) b.title = label;
          b.addEventListener("click", run);
          return b;
        };
        if (mode === "3d") bar.append(
          button("↺", ovResTx("왼쪽으로 돌리기", "Turn left"), () => engine.turn(-Math.PI / 4)),
          button("↻", ovResTx("오른쪽으로 돌리기", "Turn right"), () => engine.turn(Math.PI / 4)),
        );
        bar.append(
          button("−", ovResTx("축소", "Zoom out"), () => engine.zoom(1 / 1.7)),
          button(ovResTx("전체 보기", "Show all"), ovResTx("전체 보기", "Show all"), () => engine.fly.all()),
          button("+", ovResTx("확대", "Zoom in"), () => engine.zoom(1.7)),
        );
        engine.theme(ovResLook());
        Object.assign(resMap, { engine, mode, drawn: null });
        const colors = engine.colors();
        document.querySelectorAll("#ovResStatStrip [data-res-quick]").forEach((chip) => chip.style.setProperty("--ov-res-dot", colors[ovResMapCode(chip.dataset.resQuick)]));
        return true;
      }

      /** Opens the details of a resource of the map. The map only knows its name, so the record is read first. */
      async function ovResMapOpen(n, trigger) {
        const { data } = resMap;
        const [id, group] = [data.id(n), data.group(n)];
        const run = resMap.picking += 1;
        resPicked = id;
        try {
          let found = ovResFind(id);
          if (!found) {
            const q = new URLSearchParams({ subscription: group.sub.key || "all", rg: ovResBandParam(group.key ? group.name : ""), limit: "200", search: data.name(n) });
            if (resState.parts) q.set("parts", "1");
            const page = await window.FdaiParts.fetchJson(`/api/v1/overview/resources?${q}`);
            found = ovFindLinkedResource((page.data || page).items, id);
          }
          if (run !== resMap.picking || !ovResOnMap()) return;
          if (!found) throw new Error("gone");
          ovResOpen(found, trigger || document.querySelector("#ovResStage .ov-res-canvas"));
        } catch (_e) {
          if (run === resMap.picking) window.fdaiShowToast?.(ovResTx(`${data.name(n)}의 상세 정보를 불러오지 못했습니다. 다시 눌러 주세요.`, `The details of ${data.name(n)} could not be read. Please click again.`));
        }
      }

      /** Marks the chosen resource on the map, or its row in Classic, and brings it into view. */
      function ovResMarkPicked(id, fly) {
        if (id) resPicked = String(id);
        document.querySelectorAll("#ovResourceWorkbench [data-res-select]").forEach((n) => n.classList.toggle("is-picked", n.getAttribute("data-res-select") === resPicked));
        const { engine, data } = resMap;
        if (!ovResOnMap() || !engine || !data || resMap.drawn !== data || !resPicked) return;
        const n = data.find(resPicked);
        if (n < 0) return;
        engine.pick(n);
        const [at, host] = [engine.where(n), document.getElementById("ovResStage")];
        const right = host.clientWidth - (ovResCovered().r || 0);
        if (fly || at.q < 24 || at.x < 20 || at.y < 20 || at.x > right - 20 || at.y > host.clientHeight - 20) engine.fly.item(n);
      }

      const ovResIsShown = (n) => !resMap.shown || resMap.shown.has(n);

      function ovResDrawCrumbs() {
        const host = document.getElementById("ovResCrumbs");
        const { data, engine, view } = resMap;
        if (!data || !engine) return host.replaceChildren();
        const step = (text, icon, go, last) => {
          const b = createEl("button", "");
          b.type = "button";
          const img = createEl("img");
          img.src = icon;
          img.alt = "";
          b.append(img, createEl("span", "", text));
          if (last) b.setAttribute("aria-current", "true");
          b.addEventListener("click", go);
          return b;
        };
        document.getElementById("ovResResultSummary").textContent = resMap.shown && (view.sub || view.group) ? "" : ovResCount(resMap.shown ? resMap.shown.size : (view.group || view.sub || { n: data.total }).n);
        const [subIcon, groupIcon] = ["/azure-icons/subscriptions.svg", "/azure-icons/resource-groups.svg"];
        const steps = [step(data.subs.length === 1 ? ovResTx("구독 1개", "1 subscription") : ovResTx(`전체 구독 ${fmtNum(data.subs.length)}개`, `All ${fmtNum(data.subs.length)} subscriptions`), subIcon, () => engine.fly.all(), !view.sub)];
        if (view.sub) steps.push(step(view.sub.name, subIcon, () => engine.fly.sub(view.sub.key), !view.group));
        if (view.group) steps.push(step(view.group.name, groupIcon, () => engine.fly.group(view.sub.key, view.group.key), true));
        return host.replaceChildren(...steps);
      }

      /** The list beside the map: problems, or the matches of the filters, of the place the map shows. */
      function ovResDrawSide() {
        const host = document.getElementById("ovResSide");
        const { data, view, shown } = resMap;
        if (!data) return;
        const here = (n) => (!view.sub || data.group(n).sub.key === view.sub.key) && (!view.group || data.group(n).key === view.group.key);
        const all = (shown ? [...shown] : data.problems).filter(here).sort((a, b) => Math.max(2, data.state[b]) - Math.max(2, data.state[a]));
        const sig = [resEpoch, resMap.filter, view.sub?.key, view.group?.key, all.length, document.documentElement.lang].join("|");
        if (host.dataset.sig === sig) return;
        host.dataset.sig = sig;
        const parts = window.FdaiParts;
        const head = createEl("div", "ov-res-side-head");
        head.append(createEl("h4", "", shown ? ovResTx("찾은 리소스", "Matches") : ovResTx("지금 확인할 리소스", "To check now")), createEl("span", "fp-count", ovResCount(all.length)));
        let body;
        if (all.length) {
          body = parts.list(all.slice(0, OV_RES_MAP_LIST).map((n) => {
            const st = data.stateOf(n);
            const group = data.group(n);
            return {
              badge: st.problem || shown ? parts.badge(ovResTx(...st.text), st.tone) : null,
              title: parts.resource({ name: data.name(n), icon: data.icon(n) }),
              sub: view.group ? data.kind(n) : view.sub ? group.name : `${group.sub.name} · ${group.name}`,
              onOpen: (node) => { ovResMarkPicked(data.id(n), true); ovResMapOpen(n, node); },
            };
          }), { page: 20 });
          if (all.length > OV_RES_MAP_LIST) body.append(createEl("p", "ov-res-calm", ovResTx(`처음 ${fmtNum(OV_RES_MAP_LIST)}개입니다. 구독이나 그룹을 열면 나머지를 볼 수 있습니다.`, `The first ${fmtNum(OV_RES_MAP_LIST)}. Open a subscription or a group to see the others.`)));
        } else if (shown?.size === 0) {
          body = parts.state("empty", { title: ovResTx("조건에 맞는 리소스가 없습니다.", "No resource matches.") });
          ovResRightsOf(resState.query, body);
          body.append(parts.button({ label: ovResTx("필터 초기화", "Reset the filters"), kind: "main", onClick: () => resetResourceFiltersWithUndo() }));
        } else {
          body = createEl("p", "ov-res-calm", shown ? ovResTx("이 범위에는 조건에 맞는 리소스가 없습니다.", "No match in this place.") : ovResTx("작업이 실패했거나 상태가 나빠진 리소스가 없습니다.", "No resource has failed or is degraded."));
        }
        host.replaceChildren(head, body);
      }

      /** Goes to the subscription or the group when all matches of a new filter lie in one. */
      function ovResFlyToMatches() {
        const { engine, data, shown } = resMap;
        if (!shown?.size) return;
        const groups = new Set([...shown].map((n) => data.group(n)));
        const subs = new Set([...groups].map((g) => g.sub));
        const [group] = groups;
        if (groups.size === 1) engine.fly.group(group.sub.key, group.key);
        else if (subs.size === 1) engine.fly.sub(group.sub.key);
        else engine.fly.all();
      }

      /** Reads the map when the filters or the inventory changed, and draws it. */
      async function ovResDrawMap() {
        const stage = document.getElementById("ovResStage");
        const parts = window.FdaiParts;
        const { mode } = resState;
        const url = ovResMapUrl();
        const lang = document.documentElement.lang;
        const sig = `${url}|${resEpoch}|${mode}|${lang}`;
        if (resMap.sig === sig && !resMap.error) return;
        resMap.sig = sig;
        resMap.error = null;
        if (resMap.engine && resMap.mode !== mode) ovResMapStop();
        if (!resMap.engine) stage.replaceChildren(parts.loading(8));
        const side = document.getElementById("ovResSide");
        side.hidden = false;
        if (!resMap.data) side.replaceChildren(parts.loading(6));
        const isNow = () => resMap.sig === sig && ovResOnMap();
        try {
          const known = resMap.data && resMap.data.lang === lang ? `&known=${encodeURIComponent(resMap.data.version)}` : "";
          const [got] = await Promise.all([
            parts.fetchJson(url + known),
            OV_RES_MAP[mode].files.reduce((before, file) => before.then(() => ovResScript(file)), Promise.resolve()),
            parts.where.load(),
          ]);
          if (!isNow()) return;
          const answer = got.data || got;
          if (!answer.unchanged) {
            const data = ovResMapData(answer, {
              sub: (scope) => parts.where.subscription(scope) || (scope ? scope.slice(0, 14) : ovResTx("구독 기록 없음", "No subscription recorded")),
              noGroup: ovResTx("그룹 없음", "No group"),
            });
            data.kind = (i) => ovResTypeText({ resource_type: data.rawType(i), id: data.id(i) });
            data.note = (i) => ovResTx(...data.stateOf(i).text);
            resMap.data = Object.assign(data, { version: answer.version, lang, scope: resState.sub });
          }
          resMap.shown = Array.isArray(answer.shown) ? new Set(answer.shown) : null;
          if (!resMap.engine && !ovResMapStage(mode)) throw new Error("webgl");
        } catch (err) {
          if (!isNow()) return;
          resMap.error = err;
          ovResMapStop();
          stage.replaceChildren(parts.failure(err, () => { resMap.sig = ""; ovResDrawMap(); }));
          side.hidden = true;
          side.replaceChildren();
          delete side.dataset.sig;
          return;
        }
        const { engine, data } = resMap;
        const first = resMap.drawn === null;
        if (resMap.drawn !== data) {
          const keep = !first && resMap.drawn.scope === data.scope;
          resMap.drawn = data;
          engine.data(data, keep);
          engine.pick(resPicked ? data.find(resPicked) : -1);
        }
        engine.show(resMap.shown ? ovResIsShown : null);
        const isNew = resMap.filter !== url;
        resMap.filter = url;
        ovResDrawCrumbs();
        ovResDrawSide();
        if (first && resPicked) ovResMarkPicked("", true);
        else if (first || isNew) ovResFlyToMatches();
        if (resMap.goFirst) document.querySelector("#ovResSide .fp-row")?.click();
        resMap.goFirst = false;
      }

      /** Shows the parts of the chosen view and hides the others. True when a map is shown. */
      function ovResDrawMode() {
        ovResStartMode();
        const map = ovResOnMap();
        const show = (id, on) => { document.getElementById(id).hidden = !on; };
        document.querySelectorAll("[data-res-mode]").forEach((b) => {
          const on = b.dataset.resMode === resState.mode;
          b.classList.toggle("is-active", on);
          b.setAttribute("aria-selected", String(on));
        });
        ["ovResFigures", "ovResProblemCard", "ovResViews", "ovResLens"].forEach((id) => show(id, !map));
        ["ovResMapPane", "ovResCrumbs", "ovResFullBtn"].forEach((id) => show(id, map));
        document.querySelector("#ovResourceWorkbench h3").hidden = map;
        document.getElementById("ovResStatStrip").classList.toggle("is-key", map);
        if (!map && resMap.engine) { ovResMapStop(); resMap.sig = ""; }
        return map;
      }

      /** Lets the map fill the window below the top bar. */
      function ovResFull(on) {
        document.getElementById("ovResourceWorkbench").classList.toggle("is-full", on);
        const btn = document.getElementById("ovResFullBtn");
        btn.setAttribute("aria-pressed", String(on));
        btn.textContent = on ? ovResTx("작게 보기", "Smaller") : ovResTx("크게 보기", "Larger");
      }

      document.getElementById("ovResFullBtn")?.addEventListener("click", (ev) => ovResFull(ev.currentTarget.getAttribute("aria-pressed") !== "true"));
      document.addEventListener("keydown", (ev) => {
        if (ev.key === "Escape" && !ev.defaultPrevented && !window.FdaiParts?.drawer.isOpen() && document.querySelector("#ovResourceWorkbench.is-full")) ovResFull(false);
      });
      document.querySelectorAll("[data-res-mode]").forEach((btn) => btn.addEventListener("click", () => ovResSetMode(btn.dataset.resMode, { save: true })));
      document.getElementById("ovResParts")?.addEventListener("click", () => {
        resState.parts = !resState.parts;
        syncResFiltersToUrl();
        ovResDrawParts();
        triggerLiveResourceRefresh(true);
      });
      document.getElementById("ovResMoreFilters")?.addEventListener("click", (ev) => {
        const box = document.getElementById("ovResMoreBox");
        box.hidden = !box.hidden;
        ev.currentTarget.setAttribute("aria-expanded", String(!box.hidden));
      });
      document.getElementById("ovResSearch")?.addEventListener("keydown", (ev) => {
        if (ev.key !== "Enter" || ev.defaultPrevented || !ovResOnMap() || !ev.target.value.trim()) return;
        resMap.goFirst = true;
        resMap.sig = "";
        ovResDrawMap();
      });
      new MutationObserver(() => {
        if (!resMap.engine) return;
        resMap.engine.theme(ovResLook());
        const colors = resMap.engine.colors();
        document.querySelectorAll("#ovResStatStrip [data-res-quick]").forEach((chip) => chip.style.setProperty("--ov-res-dot", colors[ovResMapCode(chip.dataset.resQuick)]));
      }).observe(document.documentElement, { attributes: true, attributeFilter: ["data-theme"] });
