// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

    // Drawing, clicks, saving, and the address of the page.
    const NOW = { todo: () => st.items, path: () => st.pane, res: () => [...(st.res?.values() || [])], rules: () => st.shown, watch: () => st.pane, adv: () => st.pane, ask: () => st.asks, std: () => st.ref?.rows, vuln: () => (vulnView() === "all" ? st.ref.rows : st.pane) };
    const listed = () => (st.open?.startsWith("res:") ? NOW.res() : NOW[st.tab === "todo" && st.view === "path" ? "path" : st.tab]()) || [];
    const chosen = () => listed().find((o) => o.id === st.open);
    const VIEW = { todo: todoTab, ask: askTab, rules: rulesTab, watch: watchTab, std: standardsTab, vuln: vulnTab, adv: adviceTab };
    const elementOf = (html) => { const holder = document.createElement("div"); holder.append(...nodesOf(html)); return holder; };
    /** Replaces everything around `kept`, so that typing in it (also a half-typed Hangul syllable) goes on. */
    function redrawAround(old, fresh, kept, twin) {
      const at = [...old.children].find((c) => c.contains(kept)), to = [...fresh.children].find((c) => c.contains(twin));
      if (!at || !to) return;
      const list = [...fresh.childNodes], i = list.indexOf(to);
      [...old.childNodes].forEach((n) => n !== at && n.remove());
      at.before(...list.slice(0, i));
      at.after(...list.slice(i + 1));
      if (at === kept) return;
      at.className = to.className;
      redrawAround(at, to, kept, twin);
    }
    function draw(focus) {
      if (!root) return;
      const side = root.querySelector(".rx-side")?.scrollTop || 0, before = root.querySelector(".rx-panel"), at = before?.scrollTop || 0;
      const fresh = elementOf(`<div class="rx-tabs fp-tabs" role="tablist" aria-label="${T("운영 규칙", "Operating rules")}">${TABS.map(([k, t]) => `<button type="button" role="tab" data-tab="${k}" aria-selected="${st.tab === k}">${tx(t)}</button>`).join("")}</div><div role="tabpanel">${VIEW[st.tab]()}</div>`);
      const o = st.open && chosen(), slot = fresh.querySelector(".rx-panel"), stays = o && slot && before?.dataset.mark === markOf(o) && before.childElementCount;
      if (stays) slot.replaceWith(before);
      const typing = document.activeElement?.classList.contains("rx-search") && root.contains(document.activeElement) ? document.activeElement : null, twin = typing && fresh.querySelector(".rx-search");
      if (twin) redrawAround(root, fresh, typing, twin);
      else root.replaceChildren(...fresh.childNodes);
      const tab = root.querySelector(".rx-tabs [aria-selected=true]"), bar = tab.parentElement;
      if (bar.scrollWidth > bar.clientWidth) bar.scrollLeft = tab.offsetLeft - bar.offsetLeft - 40;
      if (stays) before.scrollTop = at; else panel(o);
      const now = root.querySelector(".rx-side");
      if (now) now.scrollTop = side;
      if (focus && !typing) root.querySelector(focus)?.focus({ preventScroll: true });
      fit();
      writePlace();
    }
    /** Keeps the panel above the notice bar at the bottom of the console. */
    function fit() {
      const el = root?.querySelector(".rx-panel");
      if (el && innerWidth > 1080) el.style.maxHeight = `${Math.max(320, innerHeight - Math.max(16, el.getBoundingClientRect().top) - 58)}px`;
    }

    // ---- the address: ?tab=...&view=...&item=... ----
    const LEGACY = ["framework", "control", "sec_rt", "sec_page", "adv_pillar", "adv_rule", "advisor_view", "search", "q", "rule", "sev", "act", "cat", "src", "mode", "page"];
    let written = null;
    const active = () => (window.fdaiResolvePanelFromLocation?.() || "rules") === "rules";
    const subview = () => (st.tab === "todo" ? (st.view === "issue" ? "" : st.view) : st.tab === "rules" ? (st.log ? "log" : "") : st.tab === "vuln" ? vulnView() : st.ref?.key || "");
    const placeOf = (id) => ({ tab: st.tab === "todo" && !subview() && !id ? null : st.tab, view: subview() || null, item: id || null, find: (st.tab === "vuln" && st.vv === "services" && st.rq.trim()) || null });
    function writePlace() {
      if (!st.settled || !active()) return;
      const patch = { ...placeOf(st.open), ...Object.fromEntries(LEGACY.map((k) => [k, null])) };
      window.FdaiUrlState?.set(patch);
      written = location.search;
    }
    const linkTo = (id) => `${location.pathname}?${new URLSearchParams(Object.entries(placeOf(id)).filter(([, v]) => v))}`;
    const openRef = (key, more) => { st.ref = { key, page: 1, ...more }; st.rq = ""; };
    const everything = () => { st.all = { groups: 1e6 }; st.wait = true; };
    function readPlace() {
      const sp = new URLSearchParams(location.search), get = (k) => (sp.get(k) || "").trim(), known = TABS.some(([k]) => k === get("tab"));
      let item = get("item") || get("rule");
      const standard = get("framework").toLowerCase().replace(/^fw-/, "").replace(/_/g, "-"), words = get("search") || get("q");
      Object.assign(st, { tab: "todo", view: "issue", vv: "", ref: null, log: null, open: null, form: "", f: {}, rq: "", svFind: null, q: "", keep: null, said: "", theme: "all", sev: null, rf: noFilter() });
      const go = (tab, open = item) => { st.tab = tab; st.open = open || null; };
      if (known) {
        const view = get("view");
        go(get("tab"));
        // An address from before the setting could be changed here.
        if (st.tab === "watch" && item.startsWith("cause:")) { const s = SETUPS.find((x) => x.owns({ code: item.slice(6) })); if (s) st.open = `setup:${s.id}`; }
        if (st.tab === "todo" && ["res", "path"].includes(view)) st.view = view;
        if (st.tab === "vuln" && ["services", "lens", "policy"].includes(view)) st.vv = view;
        if (st.vv === "services") st.rq = get("find");
        if (st.tab === "vuln" && view === "all") openRef("cves", { all: true });
        if (st.tab === "rules" && view === "log") st.log = {};
        if (st.tab === "std" && view) openRef(view, view === "exempt" ? { from: "todo" } : {});
        if (st.tab === "std" && item) st.rq = view === "exempt" ? "" : item;
      } else if (/^lens:/.test(item) || standard === "sec-unknown") { go("vuln"); st.vv = "lens"; }
      else if (/^sec-policy:/.test(item) || standard === "sec-policies") { go("vuln", item.replace(/^sec-policy:/, "")); st.vv = "policy"; }
      else if (/^CVE-/i.test(item) || ["sec-cves", "msrc"].includes(standard) || get("view") === "security") { item = item.toUpperCase(); go("vuln"); openRef("cves", { all: get("sec_rt") === "0" || Boolean(words) }); st.rq = words; }
      else if (standard === "mandatory-monitoring" || get("view") === "mandatory" || /^fdai\.mon\./.test(item)) go("watch", get("control") || item);
      else if (/^adv-/.test(standard) || get("advisor_view") || /^adv\./.test(item)) { go("adv", get("adv_rule") || item); if (get("adv_pillar") in PILLAR) st.f.p = get("adv_pillar"); if (get("advisor_view") === "retirements") st.f.end = "1"; }
      else if (/^fw-[^:]+:/.test(item)) { const [fw, ...id] = item.split(":"); go("std", id.join(":")); openRef(fw.slice(3).replace(/_/g, "-")); st.rq = st.open; }
      else if (STANDARD[standard]) { go("std"); openRef(standard); st.rq = item; }
      else if (item || words || /^rules-/.test(standard)) { go("rules", item.replace(/^rule[.:]/i, "")); st.rf.q = words; if (standard === "rules-subscription-shield") st.rf.src = "FDAI"; }
      if (st.tab === "vuln" && !st.vv) { if (!st.ref) openRef("cves"); if (/^CVE-/i.test(st.open || "")) { st.rq = st.open; st.ref.all = true; } }
      if (st.tab === "rules" && st.open) st.rf.q = st.open;
      if (st.open) everything();
    }
    function show() {
      if (st.tab === "todo") needIndex();
      else NEED[st.tab]?.();
      if (st.tab === "todo" && st.view === "path") NEED.path();
      if (st.ref) loadRef();
      if (st.tab === "vuln" && st.vv === "services" && st.rq) findServices();
      if (st.log) loadChanges();
      draw();
    }
    /** Opens what the address names. Does nothing for an address that this screen wrote itself. */
    function follow() {
      if (!root || !active() || (st.settled && location.search === written)) return;
      readPlace();
      written = location.search;
      st.settled = true;
      show();
    }

    // ---- saving ----
    const say = (text, near) => { const slot = (near?.closest?.("form, .rx-panel, .rx-sync") || root).querySelector(".rx-said") || root.querySelector(".rx-panel .rx-said"); if (slot) slot.textContent = text; else toast(text); };
    const busy = (button, on) => { if (button) { button.disabled = on; button.toggleAttribute("aria-busy", on); } };
    /** Draws the open panel again although the row is the same. */
    const again = () => { st.stamp = (st.stamp || 0) + 1; draw(); };
    const waitingFor = {};
    function paintSwitch(x) {
      root.querySelectorAll(`[data-sw="${CSS.escape(x.id)}"]`).forEach((b) => b.setAttribute("aria-checked", String(x.on)));
      const line = root.querySelector(`.rx-tr[data-open="${CSS.escape(x.id)}"]`);
      if (line) { line.className = `rx-tr is-${x.st}`; line.querySelector(".rx-st").textContent = tx(LIVE[x.st]); }
      const result = root.querySelector(`[data-outcome="${CSS.escape(x.id)}"]`);
      if (result) result.textContent = outcome(x);
      if (st.tab !== "todo" || !st.items) return;
      st.items.forEach((o) => { if (o.rules.includes(x.id)) root.querySelector(`.td-item[data-open="${CSS.escape(o.id)}"]`)?.classList.toggle("is-mute", muted(o)); });
      const foot = root.querySelector("[data-foot]");
      foot?.replaceWith(...nodesOf(todoFoot()));
    }
    /** One click changes the rule at once. Only a change that was not saved goes back and says so. */
    function flip(id) {
      const x = byId(id);
      if (!x) return;
      const on = !x.on, set = (v) => { x.on = v; settle(x); paintSwitch(x); };
      (st.keep ||= new Set()).add(id);
      set(on);
      waitingFor[id] = (waitingFor[id] || Promise.resolve()).then(() => call(`${GOV}rules/${encodeURIComponent(id)}/activation`, "PATCH", { enabled: on })).then(() => {
        ruleDetails.delete(id);
        fillHistory(id);
      }, (e) => { if (x.on === on) set(!on); toast(`${ruleName(x)}: ${whyNot(e)}`); });
    }
    const picked = () => [...root.querySelectorAll('.rx-picks input[name="res"]')];
    function countPicked() {
      const slot = root.querySelector("[data-picked]"), all = picked();
      if (slot) slot.textContent = T(`${num(all.filter((b) => b.checked).length)}개 선택`, `${num(all.filter((b) => b.checked).length)} selected`);
    }
    /** Marks the chosen resources of a recommendation. The server takes at most 100 of them at once. */
    async function advise(action, more, near) {
      const o = chosen(), ids = picked().filter((b) => b.checked).map((b) => b.value);
      if (!ids.length) return say(T("대상을 하나 이상 고르세요.", "Choose at least one resource."), near);
      for (let i = 0; i < ids.length; i += 100) await call(`${ADV}recommendations/${encodeURIComponent(o.adv.id)}/disposition`, "POST", { resource_ids: ids.slice(i, i + 100), action, ...more });
      st.form = "";
      forget("adv", "ask", "advice");
      await NEED.adv();
      toast({ complete: T("완료로 표시했습니다.", "Marked as done."), postpone: T("14일 뒤로 미뤘습니다.", "Postponed for 14 days."), dismiss: T("제외했습니다.", "Left out."), reopen: T("다시 처리 전으로 옮겼습니다.", "Moved back to open.") }[action]);
      again();
    }
    async function showPlan(near) {
      const o = chosen(), slot = root.querySelector("[data-plan]"), ids = picked().filter((b) => b.checked).map((b) => b.value);
      if (!ids.length) return say(T("대상을 하나 이상 고르세요.", "Choose at least one resource."), near);
      const answer = await call(`${ADV}recommendations/${encodeURIComponent(o.adv.id)}/review-fix`, "POST", { resource_ids: ids }), plan = answer.data || answer, fix = plan.fix_plan || plan.plan || plan;
      const waves = (fix.canary_waves || []).filter((w) => w.count), checks = fix.seven_safeguards || [];
      slot.replaceChildren(...nodesOf(`<div class="rx-plan"><h4>${T("조치 계획", "Plan")}</h4><ol>${waves.map((w, i) => `<li>${i ? T(`문제가 없으면 나머지 ${num(w.count)}개에 적용`, `If that works, change the other ${num(w.count)}`) : T(`${num(w.count)}개에 먼저 적용하고 확인`, `Change ${num(w.count)} first and check it`)}</li>`).join("")}</ol>${checks.length ? `<h4>${T("적용 전에 끝낼 준비", "Before it can be applied")}</h4><ul>${checks.filter((c) => !c.satisfied).map((c) => `<li>${esc(said(c.label_ko, c.label))}</li>`).join("")}</ul>` : ""}<p class="rx-rest">${T("계획만 보여 줍니다. Azure 리소스는 바뀌지 않습니다.", "This is only a plan. No Azure resource is changed.")}</p></div>`));
      slot.scrollIntoView({ block: "nearest" });
    }
    const SEND = {
      async answer(form) {
        const codes = [...form.querySelectorAll('[name="choice"]:checked')].map((b) => b.value);
        if (!codes.length) return say(T("답을 하나 고르세요.", "Choose an answer."), form);
        const saved = await call(`${GOV}assessments/interviews`, "POST", { assessment_key: form.dataset.key, control_id: form.dataset.control, selected_choices: codes, note: form.elements.note.value.trim(), evidence_ref: "" });
        if (saved.persisted !== true && saved.data?.persisted !== true) throw new ApiError(503, "not_saved");
        toast(T("답변을 저장했습니다.", "The answer was saved."));
        forget("ask", "std", "vuln");
        if (st.tab === "ask") { st.open = null; return NEED.ask(); }
        if (st.ref) { st.ref.every = null; NEED.std(); await loadRef(); }
        if (st.tab === "vuln" && st.vv) await NEED.vuln();
        again();
      },
      async use(form) {
        const answer = form.elements.choice.value, i = chosen()?.use;
        if (answer === "yes") return Object.assign(st, { tab: "adv", f: {}, open: i.id, form: "" }), show();
        const d = (await read(`${ADV}recommendations/${encodeURIComponent(i.id)}`)).rule, ids = (d.instances || []).filter((x) => x.effective_bucket === "active").map((x) => x.resource_id);
        for (let n = 0; n < ids.length; n += 100) await call(`${ADV}recommendations/${encodeURIComponent(i.id)}/disposition`, "POST", { resource_ids: ids.slice(n, n + 100), action: "dismiss", reason: T("이전 API를 쓰지 않음", "The old API is not used") });
        toast(T("답변을 저장했습니다.", "The answer was saved."));
        forget("ask", "adv", "advice");
        st.open = null;
        return NEED.ask();
      },
      postpone: (form) => advise("postpone", { reason: form.elements.note.value.trim(), postpone_days: 14 }, form),
      dismiss: (form) => advise("dismiss", { reason: form.elements.note.value.trim() }, form),
      async exempt(form) {
        const { target, days, note: reason } = form.elements;
        const saved = await call(`${GOV}exemptions`, "POST", { exemption_id: `ex-${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 8)}`, rule_id: form.dataset.ruleId, subscription_id: target.value.split("/")[0], target_node_id: target.value, expires_at_ms: Date.now() + Number(days.value) * 864e5 - 6e4, rationale: reason.value.trim() });
        if (saved.persisted !== true && saved.data?.persisted !== true) throw new ApiError(503, "not_saved");
        st.form = "";
        toast(T("예외를 등록했습니다.", "The exemption was registered."));
        await exemptions();
        st.items = problems(st.ix, st.cves);
        again();
      },
      async work(form) {
        const items = [...form.querySelectorAll('[name="work"]:checked')].map((box) => { const [kind, principal] = box.value.split(" "); return { kind, principal }; });
        if (!items.length) return say(T("등록할 작업을 고르세요.", "Select the work to register."), form);
        const n = await saveWork(items, true);
        return toast(T(`정상 작업 ${n}개를 등록했습니다.`, `${n} registered.`));
      },
      async setting(form) {
        const items = [...form.querySelectorAll('[name="setting"]:checked')].map((box) => JSON.parse(box.value));
        if (!items.length) return say(T("허용할 것을 고르세요.", "Select what to allow."), form);
        const n = await saveSettings(form.dataset.group, items, true);
        return toast(T(`${n}개를 허용했습니다.`, `${n} allowed.`));
      },
      async "setting-add"(form) {
        const { kind, name, amount } = form.elements, k = kind?.value || SETTING_GROUP[form.dataset.group].kinds[0];
        await saveSettings(form.dataset.group, [{ kind: k, name: name.value.trim(), amount: k === "ai_model" ? Number(amount.value) : null }], true);
        return toast(T("추가했습니다.", "Added."));
      },
      async limits(form) {
        const { start, end, work_hours: hours } = form.elements;
        if (start.value && end.value) {
          if (Number(start.value) >= Number(end.value)) return say(T("끝나는 시각이 시작보다 늦어야 합니다.", "The end must be later than the start."), form);
          hours.value = Number(start.value) * 100 + Number(end.value);
        }
        const items = [...form.querySelectorAll("[data-was]")].filter((f) => f.value !== "" && f.value !== f.dataset.was).map((f) => ({ kind: f.name, amount: Number(f.value) }));
        if (!items.length) return say(T("바꾼 값이 없습니다.", "Nothing was changed."), form);
        await saveSettings("limits", items, true);
        return toast(T("저장했습니다.", "Saved."));
      },
      async assess(form) {
        const { workload, framework } = form.elements, name = `${tx(EVALUATION[framework.value])} ${T("평가", "assessment")}`;
        await call(`${ADV}assessments`, "POST", { name, framework: framework.value, workload: workload.value.trim() });
        st.form = "";
        toast(T("평가를 시작했습니다.", "The assessment was started."));
        forget("adv");
        return NEED.adv();
      },
    };
    /** Runs a save with its button locked, and says next to it why it failed. */
    async function attempt(button, work) {
      busy(button, true);
      try { await work(); } catch (e) { say(e instanceof ApiError ? (e.status === 422 || e.status === 400) && e.message && e.code !== "setting_not_accepted" ? `${whyNot(e)} (${e.message})` : whyNot(e) : whyNot({ status: -1, code: "" }), button); if (!(e instanceof ApiError)) window.__fdaiReportDiag?.("governance", e); } finally { busy(button, false); }
    }
    const reload = () => { forget("index", "reference", "path", "ask", "adv", "advice", "std", "vuln", "services", "watch", "live", "alerts", "setup"); ruleDetails.clear(); delete st.err.vx; st.vx = null; if (st.ref) st.ref.every = null; NEED[st.tab](); if (st.view === "path") NEED.path(); if (st.ref) loadRef(); if (st.log) loadChanges(); };
    /** Waits for the answers of a check that a person asked for, then shows the new result. */
    const followed = new Set();
    async function followRecheck(o) {
      if (followed.has(o.id)) return;
      followed.add(o.id);
      const title = headline(o);
      try {
        while (recheckWaits(o) && root.isConnected) {
          await new Promise((done) => setTimeout(done, 3000));
          const waiting = rechecksOf(o).filter((r) => r.state === "waiting");
          await Promise.all(waiting.map(async ({ id }) => {
            const d = await read(`${GOV}rules/${encodeURIComponent(id)}/request-verify`).catch(() => null);
            if (d?.recheck && st.ix) st.ix.rechecks[id] = d.recheck;
          }));
        }
        if (!root.isConnected) return;
        forget("index");
        await needIndex();
        toast(`${title}: ${recheckSays(o)}`);
        again();
      } finally { followed.delete(o.id); }
    }
    const JOB = {
      "work-none": (b) => attempt(b, async () => { await saveWork([], true); toast(T("확인한 것으로 기록했습니다.", "Recorded as reviewed.")); }),
      "work-undo": (b) => attempt(b, async () => { await saveWork([{ kind: b.dataset.kind, principal: b.dataset.principal }], false); toast(T("되돌렸습니다. 다시 알립니다.", "Undone. It is reported again.")); }),
      "setting-none": (b) => attempt(b, async () => { await saveSettings(b.dataset.group, [], true); toast(T("확인한 것으로 기록했습니다.", "Recorded as reviewed.")); }),
      "setting-undo": (b) => attempt(b, async () => { await saveSettings(chosen().setup, [{ kind: b.dataset.kind, name: b.dataset.name, amount: b.dataset.amount ? Number(b.dataset.amount) : null }], false); toast(T("되돌렸습니다.", "Undone.")); }),
      ack: (b) => sendOpsAlerts(AQ_ACK, b.dataset.ids.split(" "), b, async () => { forget("alerts"); await load("alerts", readWatchAlerts, "watch"); again(); }),
      "setup-open": (b) => { const url = `/setup/logs?item=${chosen().setup || "defender"}${b.dataset.more}&lang=${isEn() ? "en" : "ko"}`; if (!open(url, "fdai-log-setup", "popup,width=740,height=880")) location.assign(url); },
      "setup-ask": () => { const o = chosen(); copyText(T(`FDAI 설정 요청: ${o.title}\n${o.why}\n콘솔에서 내용을 확인하고 켤 수 있습니다: `, `FDAI setup request: ${o.title}\n${o.why}\nReview it and turn it on in the Console: `) + location.origin + linkTo(o.id), T("요청", "Request")); },
      reload,
      refresh: (b) => attempt(b, async () => { forget("index"); await needIndex(); if (st.err.index) throw st.err.index; toast(T("새로 고쳤습니다.", "Refreshed.")); }),
      again,
      changes: () => loadChanges(true),
      print: () => print(),
      jsonl: () => download(`rules-${today()}.jsonl`, matching().map((x) => JSON.stringify({ id: x.id, name: ruleName(x), original_name: x.n, severity: x.sev, source: x.src, resource_type: x.t, on: x.can ? x.on : null, result: x.base, violated: x.violated })).join("\n"), "application/x-ndjson"),
      brief: () => { const n = (s) => num(st.ix.rows.filter((x) => x.st === s).length); return copyText(`${T("운영 규칙 요약", "Operating rules")} (${when(Date.now())})\n${tx(LIVE.bad)} ${n("bad")}, ${tx(LIVE.ok)} ${n("ok")}, ${tx(LIVE.none)} ${n("none")}, ${tx(LIVE.off)} ${n("off")}`, T("요약", "Summary")); },
      id: () => copyText(plainId(chosen()), "ID"),
      link: () => copyText(location.origin + linkTo(st.open), T("링크", "Link")),
      check: () => window.fdaiRunbookChecklist?.add(headline(chosen()), linkTo(st.open)),
      chat: () => { const o = chosen(), title = headline(o); window.fdaiAskChatWithContext?.({ prompt: T(`'${title}' 항목(${plainId(o)})의 현재 상태와 조치 방법을 알려 줘.`, `Tell me the current state of "${title}" (${plainId(o)}) and what to do about it.`), title, entity_id: plainId(o), source_panel: "rules" }); },
      plan: (b) => attempt(b, () => showPlan(b)),
      "pick-all": () => { picked().forEach((b) => { b.checked = true; }); countPicked(); },
      "pick-none": () => { picked().forEach((b) => { b.checked = false; }); countPicked(); },
      verify: (b) => attempt(b, async () => {
        const o = chosen();
        for (const id of o.rules) {
          const d = await call(`${GOV}rules/${encodeURIComponent(id)}/request-verify`, "POST");
          if (d.persisted !== true) throw new ApiError(503, "not_saved");
          st.ix.rechecks[id] = d.data.recheck;
        }
        again();
      }),
      revoke: (b) => attempt(b, async () => {
        await call(`${GOV}exemptions/${encodeURIComponent(chosen().raw.exemption_id)}`, "DELETE");
        toast(T("예외를 끝냈습니다.", "The exemption was ended."));
        st.open = null;
        st.ref.every = null;
        await loadRef();
        if (st.ix) st.items = problems(st.ix, st.cves);
      }),
      sync: (b) => attempt(b, async () => {
        say(T("공개 목록을 받는 중입니다.", "Reading the public lists."), b);
        const done = await call(`${GOV}security/cves/sync`, "POST");
        st.said = done?.status === "partial" ? T("일부 목록만 갱신했습니다.", "Only some of the lists were updated.") : T("갱신했습니다.", "Updated.");
        await Promise.all([loadRef(), loadPlaces(true)]);
        st.said = "";
      }),
    };
    const copyText = async (text, label) => { const ok = window.fdaiCopyText ? await window.fdaiCopyText(text, label) : await navigator.clipboard.writeText(text).then(() => true, () => false); if (!window.fdaiCopyText) toast(ok ? T("복사했습니다.", "Copied.") : T("복사하지 못했습니다.", "Could not copy.")); };
    const exportCsv = (what) => {
      if (what === "log") return csv(`rule-changes-${today()}.csv`, [[T("시각", "Time"), T("바꾼 사람", "Changed by"), T("계정 ID", "Account ID"), T("규칙", "Rule"), T("규칙 ID", "Rule ID"), T("변경 전", "Before"), T("변경 후", "After")], ...shownChanges().map((e) => [when(e.at_ms), person(e), e.actor_id, changedRule(e), e.rule_id, onOff(e.before), onOff(e.after)])]);
      return csv(`rules-${today()}.csv`, [[T("규칙", "Rule"), T("원래 이름", "Original name"), T("규칙 ID", "Rule ID"), T("서비스", "Service"), T("점검 내용", "Topic"), T("출처", "Source"), T("심각도", "Severity"), T("결과", "Result"), T("사용", "In use")], ...matching().map((x) => [ruleName(x), x.n, x.id, tx(SERVICE[x.s]), tx(TOPIC[x.p]), sourceName(x), sevName(x.sev), x.st === "off" ? "" : tx(LIVE[x.st]), x.can ? onOff(x.on) : x.by ? T("Azure에서 관리", "Managed in Azure") : tx(LIVE.ref)])]);
    };
    const showRule = (id) => { Object.assign(st, { tab: "rules", view: "issue", ref: null, vv: "", log: null, open: id, keep: null, form: "" }); st.rf = { ...noFilter(), q: id }; show(); };
    const atTools = () => root.querySelector(".rx-tools")?.scrollIntoView({ block: "start" });
    // What a button with this data attribute does. The first attribute that a button has decides.
    const CLICK = {
      sw: flip,
      tab(tab) { Object.assign(st, { f: {}, filters: false, all: {}, keep: null, log: null, tab, view: "issue", open: null, ref: null, vv: "", rq: "", form: "" }); if (tab === "vuln") openRef("cves"); show(); root.querySelector(`.rx-tabs [data-tab="${tab}"]`)?.focus({ preventScroll: true }); },
      fset(set) { const [k, v] = set.split("="); st.f[k] = (st.f[k] || "") === v ? "" : v; st.open = null; draw(`[data-fset="${set}"]`); },
      log(on) { Object.assign(st, { log: on ? {} : null, open: null, keep: null }); if (on) loadChanges(); draw(on ? "[data-log]" : '[data-log="1"]'); },
      offs() { Object.assign(st, { tab: "rules", open: null, log: null, keep: null }); st.rf = { ...noFilter(), use: "off" }; show(); },
      rule: showRule,
      goset(id) { Object.assign(st, { open: id, form: "" }); Object.assign(st.f, { s: "", pri: "", tier: "", q: "" }); draw(); root.querySelector(`[data-open="${CSS.escape(id)}"]`)?.scrollIntoView({ block: "center" }); root.querySelector(".rx-panel")?.focus({ preventScroll: true }); },
      cve(id) { Object.assign(st, { tab: "vuln", view: "issue", vv: "", log: null, open: id, form: "" }); openRef("cves", { all: true }); st.rq = id; show(); },
      /** Which services have this vulnerability or package. */
      using(text) { Object.assign(st, { tab: "vuln", view: "issue", vv: "services", ref: null, log: null, open: null, form: "", f: {}, rq: text }); needServices(); findServices(); },
      onMap(name) { Object.assign(st, { vv: "", open: null, f: {}, svFind: null }); openRef("cves"); st.rq = name; show(); },
      csv: exportCsv,
      vv(v) { Object.assign(st, { vv: ["services", "lens", "policy"].includes(v) ? v : "", open: null, f: {}, said: "", rq: "", svFind: null }); if (st.vv) { st.ref = null; if (st.vv === "services") needServices(); else NEED.vuln(); } else { openRef("cves", { all: v === "all" }); loadRef(); } draw(`[data-vv="${v}"]`); },
      rescan,
      regap: rescanGaps,
      cmd: (text) => copyText(text, T("명령", "Command")),
      job: (name, b) => JOB[name]?.(b),
      advise: (action, b) => attempt(b, () => advise(action, {}, b)),
      helpful: (v, b) => attempt(b, async () => { await call(`${ADV}recommendations/${encodeURIComponent(chosen().adv.id)}/feedback`, "POST", { helpful: v === "1" }); b.closest(".rx-ask").replaceChildren(...nodesOf(`<span>${T("의견을 저장했습니다.", "Your answer was saved.")}</span>`)); }),
      form(name) { st.form = name; draw(); root.querySelector(".rx-panel form [name], .rx-form [name]")?.focus({ preventScroll: true }); root.querySelector(".rx-form, .rx-panel form")?.scrollIntoView({ block: "nearest" }); },
      view(v) { Object.assign(st, { view: v, open: null, f: {} }); if (v === "path") NEED.path(); draw(`[data-view="${v}"]`); },
      more() { st.all.groups = (st.all.groups || PAGE) + PAGE; draw(); },
      sheetMore(key) { st.all[`s:${key}`] = true; draw(); },
      group(name, b) { st.all[`g:${name}`] = b.getAttribute("aria-expanded") !== "true"; draw(`[data-group="${CSS.escape(name)}"]`); },
      goto(id) { Object.assign(st, { view: "issue", open: id, sev: null, theme: "all", q: "" }); draw(); root.querySelector(`[data-open="${CSS.escape(id)}"]`)?.scrollIntoView({ block: "center" }); fit(); },
      use(v) { Object.assign(st, { keep: null, open: null }); Object.assign(st.rf, { use: v, page: 1 }); draw(`[data-use="${v}"]`); },
      svc(v) { Object.assign(st, { keep: null, open: null }); Object.assign(st.rf, { s: v, page: 1, d: "" }); draw(`[data-svc="${v}"]`); },
      dist(v) { st.open = null; Object.assign(st.rf, { d: v, page: 1 }); draw(`[data-dist="${v}"]`); },
      page(n) { st.open = null; if (st.ref) { st.ref.page = Number(n); loadRef().then(atTools); } else { st.rf.page = Number(n); draw(); atTools(); } },
      open(id) { Object.assign(st, { open: st.open === id ? null : id, form: "" }); glide(() => draw(`[data-open="${CSS.escape(id)}"]`)); },
      ref(key, b) { const from = b.dataset.from; Object.assign(st, { tab: "std", open: null, form: "" }); openRef(key, { from }); show(); root.querySelector("[data-back]")?.focus({ preventScroll: true }); root.scrollIntoView({ block: "nearest" }); },
      back() { const { key, from } = st.ref; Object.assign(st, { tab: from || "std", ref: null, open: null }); show(); root.querySelector(`[data-ref="${CSS.escape(key)}"]`)?.focus({ preventScroll: true }); },
      state(v) { Object.assign(st.ref, { state: v, page: 1 }); st.open = null; loadRef(); },
      close() { const id = st.open; Object.assign(st, { open: null, form: "" }); glide(() => draw(`[data-open="${CSS.escape(id)}"]`)); },
      sev(k) { st.sev = st.sev === k ? null : k; st.open = null; draw(`[data-sev="${k}"]`); },
      wait() { const all = root.querySelector("[data-wait]")?.getAttribute("aria-expanded") === "true"; if (all && st.asks.some((o) => o.wait && o.id === st.open)) st.open = null; st.wait = !all; draw("[data-wait]"); },
    };
    // "ref" comes with "from", and "rule" can sit in a row, so the order of the table decides, not the order in the markup.
    function click(e) {
      const button = e.target.closest("button"), name = button && Object.keys(CLICK).find((k) => k in button.dataset);
      // A menu closes when something else is clicked or its choice is made. Several filters can be set in one go.
      root.querySelectorAll(".rx-menu[open]").forEach((m) => { if (!m.contains(e.target) || (name && !m.classList.contains("rx-filter"))) m.open = false; });
      // The page opens or closes the menu after this click, so its next state is noted here.
      st.filters = Boolean(root.querySelector(".rx-filter[open]")) !== Boolean(e.target.closest(".rx-filter > summary"));
      if (!button || !root.contains(button)) return;
      if (name) CLICK[name](button.dataset[name], button);
    }
    function change(e) {
      const el = e.target, d = el.dataset;
      if (el.name === "res") return countPicked();
      if (d.themePick) { st.theme = el.value || "all"; st.open = null; return draw("[data-theme-pick]"); }
      if (d.fpick) { st.f[d.fpick] = el.value; st.open = null; return draw(`[data-fpick="${d.fpick}"]`); }
      if (d.rpick) { Object.assign(st.ref, { [d.rpick]: el.value, page: 1 }); st.open = null; return loadRef(); }
      if (d.pick) Object.assign(st.rf, { [d.pick]: el.value, page: 1 });
      else if ("dead" in d) Object.assign(st.rf, { dead: el.checked, page: 1 });
      else return undefined;
      Object.assign(st, { keep: null, open: null });
      return draw(d.pick ? `[data-pick="${d.pick}"]` : "[data-dead]");
    }
    let typing = 0;
    function input(e) {
      const el = e.target, text = el.value;
      if (el.classList.contains("rx-nf")) return el.nextElementSibling.querySelectorAll("li").forEach((li) => { li.hidden = !li.textContent.toLowerCase().includes(text.trim().toLowerCase()); });
      if (!el.classList.contains("rx-search")) return undefined;
      clearTimeout(typing);
      let run = draw;
      if (st.log) st.log.q = text;
      else if (st.tab === "vuln" && vulnView() === "") st.rq = text;
      else if (st.tab === "vuln" && st.vv === "services") { st.rq = text; run = findServices; }
      else if (st.ref) { st.rq = text; st.ref.page = 1; run = loadRef; }
      else if (st.tab === "rules") Object.assign(st.rf, { q: text, page: 1 });
      else if (st.tab === "todo") st.q = text;
      else st.f.q = text;
      st.open = null;
      typing = setTimeout(() => run(), st.ref || run === findServices ? 250 : 120);
      return undefined;
    }
    function submit(e) {
      const form = e.target.closest("form[data-send]");
      if (!form) return;
      e.preventDefault();
      attempt(form.querySelector('[type="submit"]'), () => SEND[form.dataset.send](form));
    }
    function keydown(e) {
      if (!active() || !(e.target === document.body || root.contains(e.target))) return;
      if (e.key === "Escape" && st.open && !e.isComposing) CLICK.close();
      const tab = e.target.closest?.(".rx-tabs [role=tab]");
      if (!tab || !["ArrowRight", "ArrowLeft"].includes(e.key)) return;
      const next = tab[e.key === "ArrowRight" ? "nextElementSibling" : "previousElementSibling"];
      if (next) { next.focus(); next.click(); }
    }
    /** New results come in while the screen is open. They replace the old ones without a loading state. */
    let measuredAt = Date.now();
    function freshen() {
      if (!st.settled || !active() || document.hidden || Date.now() - measuredAt < 60000 || !st.ix) return;
      measuredAt = Date.now();
      detected().then(() => redraw("todo", "rules"), () => {});
      if (st.vx) loadPlaces();
      if (st.sv) read(`${GOV}security/services`).then((d) => { st.sv = d; redraw("vuln"); }, () => {});
      if (st.tab === "watch") readWatchAlerts().then(() => redraw("watch"), () => {});
    }
    // The ontology screen shows the same rule names, and the chat gets the open item by its name.
    window.fdaiRulesRefresh = async () => { reload(); await Promise.allSettled(Object.values(once)); return { ok: !st.err.index }; };
    window.fdaiRuleTitle = (id) => (NAME[id] ? ruleName({ id, n: "", ko: "" }) : "");
    window.fdaiRulesSelectedTitle = () => { const o = st.open && chosen(); return o ? headline(o) : ""; };
    function start() {
      root = document.getElementById("rx");
      if (!root) return;
      for (const [type, run] of Object.entries({ click, change, input, submit })) root.addEventListener(type, run);
      root.addEventListener("toggle", (e) => { if (e.target.classList.contains("rx-filter")) st.filters = e.target.open; }, true);
      // A picture that does not load becomes the plain one. Its error does not bubble, so it is caught on the way down.
      root.addEventListener("error", (e) => { const x = e.target; if (x.matches?.("img.rx-az") && x.getAttribute("src") !== GENERIC) x.src = GENERIC; }, true);
      document.addEventListener("keydown", keydown);
      addEventListener("scroll", fit, { capture: true, passive: true });
      addEventListener("resize", fit);
      for (const type of ["popstate", "fdai:urlstatechange", "fdai:panelchange"]) addEventListener(type, () => setTimeout(follow));
      addEventListener("fdai:live-pulse", freshen);
      addEventListener("fdai:locale-change", () => { st.ix?.rows.forEach(searchable); again(); });
      document.querySelector("select[data-sub-filter]")?.addEventListener("change", () => { forget("index", "reference"); Object.assign(st, { open: null, items: null, ix: null }); if (active()) show(); });
      follow();
    }
    if (document.readyState === "loading") document.addEventListener("DOMContentLoaded", start); else start();
