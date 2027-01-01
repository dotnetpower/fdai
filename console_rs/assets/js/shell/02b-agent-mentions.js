// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

  /* ------------------------------------------------------------------
     @agent and #resource in a question field: the list while typing, and the chips that show who is asked
     and about what.
     One set of listeners on the page serves every field with [data-agent-mentions].
     "chips" shows the chosen agents above the field, "text" only completes the name.
     ------------------------------------------------------------------ */
  /* Short role, duty, tone: also the tooltip of an agent in the drawings. */
  const AGENT_ROLES = {
    Odin: ["조정", "도메인 목표가 충돌할 때 하나를 고르고 매주 결과를 정리", "live"],
    Heimdall: ["이상 탐지", "지표 이상·예측·표류 감지, 변경 후 상태 확인", "live"],
    Huginn: ["신호 수집", "변경·경보·지표·비용 신호를 모아 이벤트로 게시", "auto"],
    Freyr: ["용량 예측", "용량이 찰 시점을 예측하고 크기 조정을 제안", "sre"],
    Forseti: ["판정", "규칙과 위험도로 자동·사람 승인·거부를 판정", "sre"],
    Njord: ["비용 감시", "비용 급증과 월 예산 초과를 감지", "auto"],
    Loki: ["복원력 점검", "승인받은 실험과 되돌리기 연습을 제안", "sec"],
    Var: ["승인 관리", "사람에게 승인을 묻고 기한과 필요한 인원을 확인", "human"],
    Thor: ["실행", "승인된 변경만 격리 실행기로 실행", "human"],
    Vidar: ["되돌리기", "잘못된 변경을 이전 상태로 되돌림", "live"],
    Bragi: ["설명·알림", "질문에 답하고 중요한 결과를 사람에게 알림", "auto"],
    Saga: ["감사 기록", "모든 이벤트를 해시로 이어 기록하고 변조를 감시", "live"],
    Mimir: ["규칙 관리", "규칙을 배포하고 배운 규칙의 사용을 관리", "auto"],
    Norns: ["학습", "결과와 사람의 결정에서 새 규칙을 제안", "auto"],
    Muninn: ["기억", "상태와 과거 사례를 보관하고 찾아 줌", "auto"]
  };

  window.fdaiAgentMentions = (function () {
    /* Order of the list, Korean name, English role and duty. */
    const AGENTS = [
      ["Thor", "토르", "Execution", "Runs approved changes only, in an isolated executor"],
      ["Forseti", "포르세티", "Judgment", "Judges findings and signals by rules and risk"],
      ["Var", "바르", "Approvals", "Asks people for approval and checks who may answer"],
      ["Vidar", "비다르", "Undo", "Brings a wrong change back to the earlier state"],
      ["Heimdall", "헤임달", "Anomalies", "Finds unusual behavior and changed settings, and checks changes"],
      ["Huginn", "후긴", "Signals", "Collects changes, alerts, metrics and cost"],
      ["Njord", "뇨르드", "Cost", "Finds unusual cost and watches budgets"],
      ["Freyr", "프레이르", "Capacity", "Forecasts when a resource is full"],
      ["Loki", "로키", "Resilience", "Scores resilience and proposes drills"],
      ["Odin", "오딘", "Arbitration", "Decides between opposed goals and reviews the week"],
      ["Mimir", "미미르", "Rules", "Checks proposed rules and manages their use"],
      ["Norns", "노른", "Learning", "Proposes rules from results and decisions"],
      ["Muninn", "무닌", "Memory", "Keeps snapshots and earlier cases"],
      ["Saga", "사가", "Audit", "Writes the audit chain and watches for tampering"],
      ["Bragi", "브라기", "Narration", "Answers questions and alerts people"],
    ].map(([name, ko, roleEn, dutyEn]) => ({
      name,
      ko,
      role: () => tUi(AGENT_ROLES[name][0], roleEn),
      duty: () => tUi(AGENT_ROLES[name][1], dutyEn),
      roles: `${AGENT_ROLES[name][0]} ${roleEn}`.toLowerCase(),
      duties: `${AGENT_ROLES[name][1]} ${dutyEn}`.toLowerCase(),
    }));
    const MAX_ASKED = 3;
    const FIELD = "[data-agent-mentions]";
    const icon = (name) => `/agent-icons/${name.toLowerCase()}.svg`;

    /* `@Thor`, `@thor가` and `@토르에게`, but not `someone@thor.com` or `@thorium`. */
    const MENTION = /(^|[^\p{L}\p{N}_.@/-])@([a-z]+(?![a-z0-9_-]|\.[a-z0-9])|[가-힣]+)/giu;
    function mentions(text) {
      const out = [];
      for (const m of String(text || "").matchAll(MENTION)) {
        const word = m[2].toLowerCase();
        const agent = AGENTS.find((a) => a.name.toLowerCase() === word) || AGENTS.find((a) => word.startsWith(a.ko));
        if (!agent) continue;
        const start = m.index + m[1].length;
        const length = word.startsWith(agent.ko) ? agent.ko.length : m[2].length;
        out.push({ name: agent.name, start, end: start + 1 + length });
      }
      return out;
    }
    /* The agents that a text asks, each once. */
    function inText(text) {
      return Array.from(new Set(mentions(text).map((m) => m.name))).slice(0, MAX_ASKED);
    }

    /* The name first, then the role, then the rest of the duty. */
    function matching(query) {
      const q = query.toLowerCase();
      if (!q) return AGENTS;
      const rank = (a) => (a.name.toLowerCase().startsWith(q) || a.ko.startsWith(q) ? 0 : a.roles.includes(q) ? 1 : a.duties.includes(q) ? 2 : 3);
      return AGENTS.map((a) => [rank(a), a]).filter(([r]) => r < 3).sort((x, y) => x[0] - y[0]).map(([, a]) => a);
    }

    /* `#name` of a resource that was picked from the list. The text shows the name, and the ID says which one. */
    const MAX_RESOURCES = 5;
    const picked = [];
    /* Where the picked names stand. Of two with one name, each place has its own. */
    function resourceMentions(text) {
      const out = [];
      const names = Array.from(new Set(picked.map((r) => r.name))).sort((a, b) => b.length - a.length);
      if (!names.length) return out;
      const name = names.map((n) => n.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")).join("|");
      const places = Array.from(String(text || "").matchAll(new RegExp(`(^|[^\\p{L}\\p{N}_#&/-])#(${name})(?![a-z0-9_-]|\\.[a-z0-9])`, "giu")));
      const same = (a, b) => a.toLowerCase() === b.toLowerCase();
      places.forEach((m, i) => {
        const of = picked.filter((r) => same(r.name, m[2]));
        const left = places.slice(i + 1).filter((other) => same(other[2], m[2])).length;
        const start = m.index + m[1].length;
        out.push({ item: of[Math.max(0, of.length - 1 - left)], start, end: start + 1 + m[2].length });
      });
      return out;
    }
    const resources = (text) => Array.from(new Set(resourceMentions(text).map((m) => m.item))).slice(0, MAX_RESOURCES);
    /* For the request: the picked resources that the text still names. */
    const resourcesIn = (text) => resources(text).map((r) => ({ id: r.id, name: r.name }));

    /* The `#…` that ends at the caret. `#12` is a number of something else. */
    function resourceToken(input) {
      const caret = input.selectionStart;
      if (input.getAttribute("data-agent-mentions") !== "chips" || typeof caret !== "number" || caret !== input.selectionEnd) return null;
      const m = /(?:^|[^\p{L}\p{N}_#&/-])#([\p{L}\p{N}_.-]{0,80})$/u.exec(input.value.slice(0, caret));
      return m && !/^\d+$/.test(m[1]) ? { start: caret - m[1].length - 1, end: caret, query: m[1].replace(/[ㄱ-ㅎㅏ-ㅣ]+$/u, "") } : null;
    }

    let asking = 0;
    let wait = 0;
    /* The answer of an earlier letter never replaces the one of a later letter. */
    function findResources(input, token) {
      const mine = ++asking;
      window.clearTimeout(wait);
      wait = window.setTimeout(async () => {
        let items = [];
        try {
          const res = await fetch(`/api/v1/console/autocomplete?limit=8&q=${encodeURIComponent(token.query)}`, { headers: { Accept: "application/json" } });
          items = res.ok ? (await res.json()).items || [] : [];
        } catch (_) { /* The name stays an ordinary word. */ }
        const now = document.activeElement === input ? resourceToken(input) : null;
        if (mine !== asking || !now || now.start !== token.start || now.query !== token.query) return;
        const taken = resources(input.value.slice(0, token.start) + " " + input.value.slice(token.end)).map((r) => r.id);
        const found = taken.length >= MAX_RESOURCES ? [] : items.filter((r) => r && r.id && r.name && !taken.includes(r.id));
        if (found.length) open(input, found.map(resourceRow), tUi("질문할 리소스", "Resource to ask about"));
        else close();
      }, 120);
    }
    const resourceRow = (r) => ({
      id: `fdaiResourceOption-${String(r.id).replace(/[^a-z0-9]+/gi, "-")}`,
      icon: r.icon || "/azure-icons/resource-groups.svg",
      title: r.name,
      role: "",
      duty: r.rg || "",
      word: `#${r.name}`,
      picked: () => picked.push({ id: r.id, name: r.name, icon: r.icon, group: r.rg || "" }),
    });
    const agentRow = (a) => ({
      id: `fdaiAgentOption-${a.name}`,
      icon: icon(a.name),
      title: a.name,
      role: tUi(`${a.ko} · ${a.role()}`, a.role()),
      duty: a.duty(),
      word: `@${a.name}`,
    });

    let menu = null;
    let field = null;
    let rows = [];
    let active = 0;
    let dismissedAt = -1;
    let pickWhenComposed = false;

    /* The `@…` that ends at the caret. A syllable that is still being typed is not searched yet. */
    function tokenAtCaret(input) {
      const caret = input.selectionStart;
      if (typeof caret !== "number" || caret !== input.selectionEnd) return null;
      const m = /(?:^|[^\p{L}\p{N}_.@/-])@([a-z가-힣ㄱ-ㅎㅏ-ㅣ]{0,14})$/iu.exec(input.value.slice(0, caret));
      return m ? { start: caret - m[1].length - 1, end: caret, query: m[1].replace(/[ㄱ-ㅎㅏ-ㅣ]+$/u, "") } : null;
    }

    function close() {
      if (menu) menu.hidden = true;
      if (field) {
        field.removeAttribute("aria-activedescendant");
        if (field.dataset.ownControls !== undefined) {
          field.setAttribute("aria-controls", field.dataset.ownControls);
          field.setAttribute("aria-expanded", "false");
          delete field.dataset.ownControls;
        } else {
          field.removeAttribute("aria-controls");
        }
      }
      field = null;
      rows = [];
    }
    const isOpen = () => Boolean(field && menu && !menu.hidden);

    function select(index) {
      active = (index + rows.length) % rows.length;
      Array.from(menu.children).forEach((node, i) => {
        node.classList.toggle("is-active", i === active);
        node.setAttribute("aria-selected", String(i === active));
        if (i === active) {
          field.setAttribute("aria-activedescendant", node.id);
          node.scrollIntoView({ block: "nearest" });
        }
      });
    }

    /* Above the field, or below it when there is more room. */
    function place() {
      const box = (field.closest(".chat-pill-box") || field).getBoundingClientRect();
      const above = box.top - 12;
      const below = window.innerHeight - box.bottom - 12;
      const up = above >= Math.min(260, below) || above >= below;
      const width = Math.min(Math.max(box.width, 280), window.innerWidth - 16);
      menu.style.width = `${width}px`;
      menu.style.left = `${Math.max(8, Math.min(box.left, window.innerWidth - width - 8))}px`;
      menu.style.maxHeight = `${Math.max(120, Math.min(320, up ? above : below))}px`;
      menu.style.top = up ? "auto" : `${box.bottom + 6}px`;
      menu.style.bottom = up ? `${window.innerHeight - box.top + 6}px` : "auto";
    }

    function open(input, found, label) {
      if (!menu) {
        menu = document.createElement("div");
        menu.id = "fdaiAgentMenu";
        menu.className = "agent-mention-menu";
        menu.setAttribute("role", "listbox");
        /* The field keeps the focus, so the caret stays where the name goes. */
        menu.addEventListener("mousedown", (ev) => ev.preventDefault());
        menu.addEventListener("click", (ev) => {
          const row = ev.target instanceof Element ? ev.target.closest("[role=option]") : null;
          if (row && isOpen()) pick(rows[Array.from(menu.children).indexOf(row)]);
        });
        document.body.appendChild(menu);
      }
      if (field && field !== input) close();
      if (field !== input) {
        field = input;
        if (input.hasAttribute("aria-controls")) input.dataset.ownControls = input.getAttribute("aria-controls");
        input.setAttribute("aria-controls", menu.id);
        if (input.dataset.ownControls !== undefined) input.setAttribute("aria-expanded", "true");
      }
      rows = found;
      menu.setAttribute("aria-label", label);
      menu.replaceChildren(...found.map((a) => {
        const row = document.createElement("div");
        row.id = a.id;
        row.className = a.role ? "cmd-row agent-mention-row" : "cmd-row agent-mention-row is-resource";
        row.setAttribute("role", "option");
        row.setAttribute("data-i18n-skip", "");
        const img = document.createElement("img");
        img.src = a.icon;
        img.alt = "";
        img.className = "agent-ico";
        const name = document.createElement("strong");
        name.textContent = a.title;
        const role = document.createElement("span");
        role.className = "agent-mention-role";
        role.textContent = a.role;
        const duty = document.createElement("span");
        duty.className = "agent-mention-duty";
        duty.textContent = a.duty;
        row.append(img, name, role, duty);
        return row;
      }));
      menu.hidden = false;
      place();
      select(0);
    }

    function update(input) {
      const isHere = document.activeElement === input;
      const resource = isHere ? resourceToken(input) : null;
      if (resource && resource.start !== dismissedAt) {
        dismissedAt = -1;
        findResources(input, resource);
        return;
      }
      asking += 1;
      const token = isHere ? tokenAtCaret(input) || resource : null;
      if (!token || token.start === dismissedAt) {
        if (!token) dismissedAt = -1;
        close();
        return;
      }
      dismissedAt = -1;
      /* Three agents answer one question at most, and a chosen one is not offered again. */
      const others = inText(input.value.slice(0, token.start) + " " + input.value.slice(token.end));
      const found = others.length >= MAX_ASKED ? [] : matching(token.query).filter((a) => !others.includes(a.name));
      if (found.length) open(input, found.map(agentRow), tUi("질문할 에이전트", "Agent to ask"));
      else close();
    }

    function pick(row) {
      const input = field;
      const token = input && (tokenAtCaret(input) || resourceToken(input));
      asking += 1;
      close();
      if (!row || !token) return;
      if (row.picked) row.picked();
      const after = input.value.slice(token.end);
      input.setRangeText(`${row.word}${/^\s/.test(after) ? "" : " "}`, token.start, token.end, "end");
      input.dispatchEvent(new Event("input", { bubbles: true }));
      input.focus();
    }

    /* The chips follow the text, so a sent, restored or edited question always shows who is asked. */
    function showChips(input) {
      if (input.getAttribute("data-agent-mentions") !== "chips") return;
      let bar = input.previousElementSibling;
      if (!bar || !bar.classList.contains("agent-ask-chips")) bar = null;
      const asked = [
        ...inText(input.value).map((name) => ({ id: name, name, icon: icon(name), of: () => mentions(input.value).filter((m) => m.name === name), remove: tUi(`${name}에게 묻지 않기`, `Do not ask ${name}`) })),
        ...resources(input.value).map((r) => ({ ...r, of: () => resourceMentions(input.value).filter((m) => m.item === r), remove: tUi(`${r.name} 빼기`, `Remove ${r.name}`) })),
      ];
      const key = `${document.documentElement.lang}:${asked.map((one) => one.id).join()}`;
      if ((bar ? bar.dataset.key : `${document.documentElement.lang}:`) === key) return;
      if (!bar) {
        bar = document.createElement("div");
        bar.className = "agent-ask-chips";
        bar.setAttribute("data-i18n-skip", "");
        input.before(bar);
      }
      bar.dataset.key = key;
      bar.hidden = !asked.length;
      bar.replaceChildren(...asked.map((one) => {
        const chip = document.createElement("span");
        chip.className = "agent-ask-chip";
        const img = document.createElement("img");
        img.src = one.icon || "/azure-icons/resource-groups.svg";
        img.alt = "";
        const remove = document.createElement("button");
        remove.type = "button";
        remove.textContent = "×";
        remove.setAttribute("aria-label", one.remove);
        if (one.group) chip.title = one.group;
        remove.addEventListener("click", () => {
          one.of().reverse().forEach((m) => {
            const space = /\s/.test(input.value[m.end] || "") ? 1 : 0;
            input.setRangeText("", m.start, m.end + space, "preserve");
          });
          input.dispatchEvent(new Event("input", { bubbles: true }));
          input.focus();
        });
        chip.append(img, document.createTextNode(one.name), remove);
        return chip;
      }));
    }
    /* A send, a recalled question or a click elsewhere changes the text without an input event. */
    let queued = false;
    function showChipsSoon() {
      if (queued) return;
      queued = true;
      window.setTimeout(() => {
        queued = false;
        document.querySelectorAll(FIELD).forEach(showChips);
      }, 0);
    }

    const fieldOf = (ev) => (ev.target instanceof Element && ev.target.matches(FIELD) ? ev.target : null);
    document.addEventListener("input", (ev) => {
      const input = fieldOf(ev);
      if (!input) return;
      showChips(input);
      update(input);
    });
    /* In the capture phase, so that Enter picks a name before the field sends the question. */
    document.addEventListener("keydown", (ev) => {
      const input = fieldOf(ev);
      if (!input) return;
      showChipsSoon();
      if (!isOpen() || input !== field) return;
      const composing = ev.isComposing || ev.keyCode === 229;
      const picks = (ev.key === "Enter" && !ev.shiftKey) || ev.key === "Tab" || (composing && (ev.code === "Enter" || ev.code === "Tab"));
      if (!picks && !["ArrowDown", "ArrowUp", "Escape"].includes(ev.key)) return;
      ev.preventDefault();
      ev.stopPropagation();
      if (picks && composing) pickWhenComposed = true;
      else if (picks) pick(rows[active]);
      else if (ev.key === "Escape") {
        const token = tokenAtCaret(input) || resourceToken(input);
        dismissedAt = token ? token.start : -1;
        close();
      } else select(active + (ev.key === "ArrowDown" ? 1 : -1));
    }, true);
    /* A Korean syllable has to be finished before the name can replace it. */
    document.addEventListener("compositionend", (ev) => {
      const input = fieldOf(ev);
      if (!input || !pickWhenComposed) return;
      pickWhenComposed = false;
      window.setTimeout(() => {
        /* The list of resources needs an answer first, so the row that is marked now is taken. */
        if (!resourceToken(input)) update(input);
        if (isOpen()) pick(rows[active]);
      }, 0);
    });
    document.addEventListener("click", (ev) => {
      showChipsSoon();
      const trigger = ev.target instanceof Element ? ev.target.closest("[data-agent-mention-for]") : null;
      const input = trigger ? document.getElementById(trigger.getAttribute("data-agent-mention-for")) : null;
      if (input) {
        input.focus();
        const caret = input.selectionStart;
        const lead = caret && !/\s/.test(input.value[caret - 1]) ? " " : "";
        const mark = trigger.dataset.mark || "@";
        if (!(mark === "#" ? resourceToken(input) : tokenAtCaret(input))) input.setRangeText(`${lead}${mark}`, caret, input.selectionEnd, "end");
        dismissedAt = -1;
        input.dispatchEvent(new Event("input", { bubbles: true }));
      } else if (fieldOf(ev)) {
        update(ev.target);
      } else if (isOpen() && !menu.contains(ev.target)) {
        close();
      }
    });
    document.addEventListener("submit", showChipsSoon, true);
    document.addEventListener("focusin", showChipsSoon);
    document.addEventListener("focusout", (ev) => {
      if (field && ev.target === field) close();
    });
    window.addEventListener("resize", () => { if (isOpen()) place(); });
    window.addEventListener("load", showChipsSoon);

    return { inText, resourcesIn, icon };
  })();
