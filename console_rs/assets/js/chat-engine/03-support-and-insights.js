// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

        [tx("refState"), stateLabel(it.state, it.rawStatus)],
      ];
      cardEl.replaceChildren(
        ...[
          el("div", { className: "ed-refs-card-head" }, [
            kindIcon(it.family),
            el("span", { className: "ed-eyebrow" }, catalogLabel("stage", q.stage)),
            el("strong", { className: "ed-refs-card-title" }, textOrUnknown(q.title)),
          ]),
          summary ? el("p", { className: "ed-refs-card-sum" }, summary) : null,
          el(
            "dl",
            { className: "ed-kv" },
            facts.map(([k, v]) => el("div", { className: "ed-kv-row" }, [el("dt", null, k), el("dd", null, v)]))
          ),
          buildQueryDisclosure(q, it.phase, formatCount(q.row_count), tx("refQuery")),
          buildLogQuery(q),
        ].filter(Boolean)
      );
      void drawerEl.offsetHeight;
      drawerEl.classList.add("is-open");
    };

    const refresh = () => {
      const count = items.size;
      root.setAttribute("data-state", state);
      root.setAttribute("data-collapsed", collapsed ? "true" : "false");
      toggleBtn.setAttribute("aria-expanded", String(!collapsed));
      bodyEl.inert = collapsed;
      glyph.setAttribute("data-state", GLYPH_BY_STATE[state] || "unknown");
      const title = state === "streaming" ? tx("refsLive") : state === "complete" ? tx("refsDone") : tx("refsIncomplete");
      titleEl.textContent = title;
      root.setAttribute("aria-label", title);
      activityEl.hidden = state !== "streaming";
      if (state === "streaming") swapText(activityEl, activity || tx("refsPreparing"));
      else activityEl.textContent = "";
      let rowsTotal = 0;
      let rowsKnown = false;
      items.forEach((it) => {
        if (it.rows === null) return;
        rowsTotal += it.rows;
        rowsKnown = true;
      });
      const parts = [tx("refsCount", { n: count })];
      if (rowsKnown) parts.push(tx("refsRows", { n: rowsTotal }));
      if (citedCount !== null) parts.push(tx("refsCited", { n: citedCount }));
      swapText(tallyEl, parts.join(" · "));
      emptyEl.textContent = tx("refsEmpty");
      emptyEl.hidden = !(count === 0 && state !== "streaming");
      root.hidden = state !== "streaming" && count === 0 && famOrder.length === 0 && !citedCount;
      renderFams();
    };

    const ingestStep = (step) => {
      if (!step || typeof step !== "object") return;
      // Until a `step`/`status` event supplies its own label, show the recorded title of the latest step.
      const stepTitle = step.title == null ? "" : softenCopy(String(step.title).trim());
      if (stepTitle && !activityFromStepEvent) activity = stepTitle;
      if (!Array.isArray(step.queries)) {
        refresh();
        return;
      }
      const stepState = normalizeStatus(step.status);
      step.queries.forEach((q, idx) => {
        if (!q || typeof q !== "object") return;
        const key = `${String(step.phase || step.step || "")}#${idx}`;
        const sig = stepSignature([q.stage, q.title, q.row_count, q.duration_ms, q.summary, q.sql, q.iql, stepState]);
        const prev = items.get(key);
        if (prev && prev.sig === sig) return;
        const family = STAGE_FAMILY[String(q.stage || "")] || "other";
        if (!famOrder.includes(family)) famOrder.push(family);
        const rowCount = finiteOrNull(q.row_count);
        const animate = !prev && canAnimate();
        const node = el(
          "li",
          { className: `ed-ref${animate ? " is-entering" : ""}`, "data-ref-state": stepState, "data-family": family },
          el("button", { type: "button", className: "ed-ref-chip", "data-ref-key": key, "aria-expanded": "false" }, [
            kindIcon(family),
            el("span", { className: "ed-ref-kind" }, catalogLabel("stage", q.stage)),
            el("span", { className: "ed-ref-title" }, textOrUnknown(q.title)),
            el("span", { className: "ed-ref-meta" }, [formatCount(q.row_count), finiteOrNull(q.duration_ms) === null ? "" : formatDurationMs(q.duration_ms)].filter(Boolean).join(" · ")),
            createStateGlyph(stepState),
            el("span", { className: "ed-sr" }, stateLabel(stepState, step.status)),
          ])
        );
        if (animate) stagger(node);
        if (prev) prev.node.replaceWith(node);
        else chipsEl.appendChild(node);
        items.set(key, {
          node,
          sig,
          family,
          q,
          rows: rowCount !== null && rowCount >= 0 ? rowCount : null,
          state: stepState,
          rawStatus: step.status,
          stepTitle,
          phase: step.phase,
        });
      });
      refresh();
      if (selectedKey) renderCard();
    };

    toggleBtn.addEventListener("click", () => {
      collapsed = !collapsed;
      userToggled = true;
      refresh();
    });
    famsEl.addEventListener("click", (ev) => {
      const pill = ev.target && ev.target.closest ? ev.target.closest("[data-family]") : null;
      if (!pill || !famsEl.contains(pill)) return;
      const family = pill.getAttribute("data-family") || "";
      focusFamily = focusFamily === family ? "" : family;
      if (focusFamily) {
        collapsed = false;
        userToggled = true;
      }
      refresh();
    });
    chipsEl.addEventListener("click", (ev) => {
      const chip = ev.target && ev.target.closest ? ev.target.closest("[data-ref-key]") : null;
      if (!chip || !chipsEl.contains(chip)) return;
      const key = chip.getAttribute("data-ref-key") || "";
      selectedKey = selectedKey === key ? "" : key;
      userToggled = true;
      renderCard();
    });

    refresh();
    return {
      el: root,
      ingestStep,
      ingestAll(steps) {
        if (Array.isArray(steps)) steps.forEach(ingestStep);
      },
      /* Latest recorded `step`/`status` event label, shown only while the turn is streaming. */
      setActivity(label) {
        const next = label == null ? "" : String(label).trim();
        if (!next) return;
        activity = next;
        activityFromStepEvent = true;
        refresh();
      },
      setCitations(count) {
        citedCount = finiteOrNull(count);
        refresh();
      },
      /* Recorded citations join the family tallies by their panel; `null` means not delivered. */
      setCitationList(list) {
        cited.clear();
        if (!Array.isArray(list)) {
          citedCount = null;
          refresh();
          return;
        }
        citedCount = list.length;
        list.forEach((c) => {
          if (!c || typeof c !== "object") return;
          const family = PANEL_FAMILY[String(c.panel_id || "")] || "other";
          if (!famOrder.includes(family)) famOrder.push(family);
          cited.set(family, (cited.get(family) || 0) + 1);
        });
        refresh();
      },
      /* On completion the lookups fold into the family tallies unless the operator is reading them. */
      settle(next) {
        state = next === "failed" || next === "aborted" ? next : "complete";
        if (state === "complete" && !userToggled && !selectedKey) collapsed = true;
        refresh();
      },
      getCount() {
        return items.size;
      },
    };
  }


  /* The log query behind a part of an answer. Saving hands it to the page, which keeps the saved ones. */
  function buildLogQuery(q) {
    const asked = q && q.log_query;
    if (!asked || !asked.query) return null;
    const save = el("button", { type: "button", className: "ed-btn ed-btn-sm" }, tUi("쿼리 저장", "Save query"));
    save.addEventListener("click", () => {
      window.dispatchEvent(new CustomEvent("fdai:save-query", { detail: asked }));
    });
    return el("div", null, [
      buildCodeDisclosure(tUi("로그 쿼리", "Log query"), String(asked.query), "", { lang: "kql" }),
      document.getElementById("cdQueries") ? el("div", { className: "ed-const-actions" }, [save]) : null,
    ]);
  }

  /* An order from the operator: chat prepared the request, and only this form sends it. */
  const OUTSIDE_WRITES = "/api/v1/chat/outside-writes";
  const ORDER_ENDPOINTS = {
    "/api/v1/operations/incidents/hil-request": (d) => (d.recorded && d.approval_id ? safeInternalHref(d.hil_url, "/operations/hil-queue") : ""),
    "/api/v1/operations/incidents": (d) => (d.recorded ? buildDeepLink("incidents", (d.data && (d.data.id || d.data.incident_id)) || "") : ""),
    "/api/v1/evidence/reports/schedules": () => "/evidence/reports",
    "/api/v1/chat/reports": (d) => (d.saved ? "/chat?view=reports" : ""),
    "/api/v1/chat/checks": (d) => (d.item ? "/chat?view=checks" : ""),
    "/api/v1/chat/memory": (d) => (d.merged ? "#" : ""),
    [OUTSIDE_WRITES]: (d) => (d.posted ? outsideHref(d.link) || "#" : ""),
  };

  function orderErrorText(status, code) {
    if (status === 401) return tUi("로그인이 만료되었습니다. 다시 로그인한 뒤 보내 주세요.", "Your sign-in expired. Sign in again and send it.");
    if (code === "memory_poisoning_blocked") return tUi("명령이나 비밀 값처럼 보이는 문장은 기억할 수 없습니다. 사실만 적어 주세요.", "A note cannot hold a command or a secret. Write only the fact.");
    if (code === "too_many_notes") return tUi("기억할 수 있는 수를 넘었습니다. 먼저 하나를 지워 주세요.", "There are too many notes. Delete one first.");
    if (code === "too_many_checks") return tUi("정기 점검은 한 사람이 10개까지 만들 수 있습니다. 먼저 하나를 지워 주세요.", "One person can have up to 10 regular checks. Delete one first.");
    if (code === "check_only_reads") return tUi("정기 점검은 조회만 할 수 있습니다. 바꾸는 요청은 반복할 수 없습니다.", "A regular check only reads. A request for a change cannot be repeated.");
    if (status === 403) return tUi("이 작업을 할 권한이 없습니다. 관리자에게 역할을 확인해 주세요.", "You do not have permission for this. Ask an administrator about your role.");
    if (code === "the_rule_would_open_remote_access_to_the_internet") return tUi("인터넷에 원격 접속 포트(22, 3389)를 여는 규칙은 만들 수 없습니다. 출발지를 좁혀 주세요.", "FDAI writes no rule that opens remote access (22, 3389) to the internet. Name a narrower source.");
    if (code === "rule_name_missing_or_invalid") return tUi("규칙 이름에는 영문, 숫자, 점, 밑줄, 붙임표만 쓸 수 있습니다.", "The name of a rule can hold letters, digits, dots, underscores and hyphens.");
    if (code === "rule_missing_or_invalid") return tUi("규칙 값을 확인해 주세요. 포트는 8080이나 8000-8100, 주소는 10.0.0.0/24, 서비스 태그, * 중 하나여야 합니다.", "Check the values of the rule. A port is 8080 or 8000-8100, and an address is 10.0.0.0/24, a service tag or *.");
    if (status === 400 || status === 422) return tUi("입력한 값을 확인해 주세요.", "Check the values that you entered.") + (code ? ` (${code})` : "");
    return tUi("보내지 못했습니다. 등록되지 않았습니다.", "It was not sent, and nothing was registered.") + (code ? ` (${code})` : "");
  }

  function sanitizeEngineSessionId(raw) {
    const clean = String(raw || "").trim();
    if (!clean || clean.length > 80 || clean.includes("..")) return "";
    return /^[A-Za-z0-9_.:-]+$/.test(clean) ? clean : "";
  }

  function buildOrderCard(form, opts) {
    const pick = (ko, en) => tUi(String(ko || ""), String(en || ko || ""));
    const support = form.endpoint === "support-draft";
    const resultHref = Object.prototype.hasOwnProperty.call(ORDER_ENDPOINTS, form.endpoint) ? ORDER_ENDPOINTS[form.endpoint] : null;
    if (!support && !resultHref) return null;
    const outside = form.endpoint === OUTSIDE_WRITES;
    const storeKey = `fdai-chat-order:${String(form.id || "")}`;
    const status = el("p", { className: "ed-order-status", role: "status", hidden: true });
    const send = el("button", { type: "submit", className: "ed-link-btn is-primary" }, pick(form.submit_ko, form.submit_en));
    const inputs = {};
    const folded = [];
    const rows = (Array.isArray(form.fields) ? form.fields : []).map((f, i) => {
      const id = `${storeKey.replace(/[^\w-]/g, "-")}-${i}`;
      let input;
      if (f.type === "select") {
        const options = (Array.isArray(f.options) ? f.options : []).map((opt) =>
          el("option", { value: String(opt.value) }, pick(opt.label_ko, opt.label_en)));
        if (!f.value) options.unshift(el("option", { value: "" }, tUi("선택해 주세요", "Choose one")));
        input = el("select", { id }, options);
      } else if (f.type === "textarea") {
        input = el("textarea", { id, rows: outside ? "8" : "3" });
      } else {
        input = el("input", { id, type: f.type === "time" ? "time" : "text" });
        if (f.type === "emails") input.placeholder = "name@example.com, …";
        if (f.type === "number") Object.assign(input, { type: "number", min: String(f.min), max: String(f.max), step: "1" });
      }
      input.value = String(f.value || "");
      input.required = f.required === true;
      inputs[f.key] = { input, type: f.type, list: f.list === true, options: f.type === "select" && Array.isArray(f.options) ? f.options : [] };
      const wide = f.wide === true || f.type === "textarea" || f.type === "emails" || f.key === "target_resource_ref" || f.key === "parameters.revision" || f.key === "_target" || f.key === "topic";
      const row = el("div", { className: wide ? "ed-order-row is-wide" : "ed-order-row" }, [
        el("label", { for: id }, pick(f.label_ko, f.label_en)),
        input,
      ]);
      if (f.more === true) folded.push(row);
      return f.more === true ? null : row;
    }).filter(Boolean);
    const card = el("form", { className: "ed-proposal ed-order", "aria-label": pick(form.title_ko, form.title_en) }, [
      el("div", { className: "ed-proposal-head" }, [el("span", { className: "ed-proposal-title" }, pick(form.title_ko, form.title_en))]),
      el("p", { className: "ed-proposal-note" }, pick(form.note_ko, form.note_en)),
      rows.length ? el("div", { className: "ed-order-fields" }, rows) : null,
      folded.length ? el("details", { className: "ed-order-more" }, [el("summary", null, tUi("다른 값", "More values")), el("div", { className: "ed-order-fields" }, folded)]) : null,
      el("div", { className: "ed-proposal-foot" }, [status, el("div", { className: "ed-proposal-actions" }, [send])]),
    ]);
    const say = (tone, text, href) => {
      status.hidden = false;
      status.dataset.tone = tone;
      status.replaceChildren(document.createTextNode(text));
      if (href && href !== "#") status.append(" ", el("a", outside ? { href, target: "_blank", rel: "noopener noreferrer" } : { href }, tUi("열기 →", "Open →")));
    };
    const settle = (href) => {
      Object.values(inputs).forEach((entry) => { entry.input.disabled = true; });
      send.hidden = true;
      say("done", outside ? tUi("올렸습니다.", "Posted.") : tUi("등록했습니다.", "Registered."), href);
      if (outside) status.append(" · ", el("a", { href: "/chat?view=entries" }, tUi("올린 글 모두 보기", "All posted entries")));
    };
    let sentHref = null;
    try { sentHref = window.localStorage.getItem(storeKey); } catch (_e) { sentHref = null; }
    if (sentHref) settle(sentHref === "#" ? "#" : outside ? outsideHref(sentHref) || "#" : safeInternalHref(sentHref, "#"));

    card.addEventListener("submit", async (ev) => {
      ev.preventDefault();
      if (send.disabled) return;
      const body = JSON.parse(JSON.stringify(form.body || {}));
      /* "parameters.effect" is the field effect of the object parameters, and deeper names work the same. */
      const put = (key, value) => {
        const parts = key.split(".");
        if (parts.some((part) => part === "__proto__" || part === "constructor" || part === "prototype")) return;
        const last = parts.pop();
        let place = body;
        parts.forEach((part) => { place = place[part] = Object.assign({}, place[part]); });
        place[last] = value;
      };
      if (support) {
        openAzureSupportDraftModal({
          userText: String(body.user_text || ""),
          answer: String(body.answer || ""),
          sessionId: sanitizeEngineSessionId(opts.sessionId) || "active",
          turnIndex: 0,
        });
        return;
      }
      Object.keys(inputs).forEach((key) => {
        const raw = inputs[key].input.value.trim();
        if (inputs[key].type === "emails") body[key] = raw.split(/[\s,;]+/).filter(Boolean);
        else if (inputs[key].type === "time") {
          const parts = raw.split(":");
          body.hour = Number(parts[0]);
          body.minute = Number(parts[1]);
        } else if (inputs[key].type === "number") {
          if (raw) put(key, Number(raw));
        } else if (!key.startsWith("_")) put(key, inputs[key].list ? raw.split(",") : raw);
        /* One choice can stand for several values, such as a network and the servers in it. */
        const chosen = inputs[key].options.find((opt) => String(opt.value) === raw);
        Object.entries((chosen && chosen.set) || {}).forEach(([name, value]) => put(name, value));
      });
      /* The person who approves reads the values that this person chose. */
      const chosenFields = (form.fields || []).filter((f) => String(f.key).startsWith("parameters."));
      [["dry_run_summary", "ko"], ["dry_run_summary_en", "en"]].forEach(([key, lang]) => {
        const choices = chosenFields.map((f) => {
          const { input, options } = inputs[f.key];
          const option = options.find((opt) => String(opt.value) === input.value);
          return `${f[`label_${lang}`]}: ${(option && option[`label_${lang}`]) || (input.selectedOptions ? input.selectedOptions[0].text : input.value.trim())}`;
        });
        if (choices.length) body[key] = `${choices.join(" · ")}. ${body[key] || ""}`.trim();
      });
      if (outside) Object.assign(body, { session_id: sanitizeEngineSessionId(opts.sessionId), lang: window.fdaiV1I18n?.isEn?.() ? "en" : "ko" });
      send.disabled = true;
      say("busy", tUi("보내는 중…", "Sending…"));
      try {
        const resp = await fetch(form.endpoint, {
          method: "POST",
          headers: { "Content-Type": "application/json", Accept: "application/json" },
          body: JSON.stringify(body),
        });
        const data = (await resp.json().catch(() => null)) || {};
        const href = resp.ok ? resultHref(data) : "";
        if (href) {
          try { window.localStorage.setItem(storeKey, href); } catch (_e) { /* The form can then be sent again; the server recognizes the same request. */ }
          settle(href);
          return;
        }
        if (outside) {
          // Once it left, the same form never goes out again: the entry could then stand there twice.
          const again = mayPostAgain(data.error);
          say("error", outsideTrouble(resp.status, data, form));
          send.hidden = !again;
          send.disabled = false;
          return;
        }
        say("error", orderErrorText(resp.status, [data.error, data.reason].find((code) => typeof code === "string") || ""));
      } catch (_e) {
        if (outside) {
          send.hidden = true;
          say("error", outsideTrouble(0, { error: "outcome_unknown" }, form));
          return;
        }
        say("error", tUi("응답을 받지 못했습니다. 등록되었는지 해당 화면에서 확인해 주세요.", "No response arrived. Check on the screen of this feature whether it was registered."));
      }
      send.disabled = false;
    });
    return card;
  }

  /* 5. Evidence Block Builder (Discussion + Proposal + Citations + Followups) */
  function buildEvidenceFragment(payload, opts) {
    const o = opts || {};
    const frag = document.createDocumentFragment();
    if (!payload || typeof payload !== "object") return frag;

    if (Array.isArray(payload.agent_discussion) && payload.agent_discussion.length) {
      const grid = el("div", { className: "ed-discuss", role: "list", "aria-label": "멀티 에이전트 협력 검토" });
      payload.agent_discussion.forEach((d, idx) => {
        if (!d || typeof d !== "object") return;
        const item = el("div", { className: "ed-discuss-item", role: "listitem" }, [
          el("div", { className: "ed-discuss-head" }, [
            el("span", { className: "ed-discuss-agent" }, [
              el("img", { src: safeAssetSrc(d.icon, "/agent-icons/bragi.svg"), alt: "", width: "16", height: "16" }),
              String(d.agent || ""),
            ]),
            el("span", { className: "ed-discuss-role" }, String(d.role || "")),
          ]),
          el("p", { className: "ed-discuss-stance" }, String(d.stance || "")),
        ]);
        item.style.setProperty("--i", String(idx));
        grid.appendChild(item);
      });
      frag.appendChild(grid);
    }

    if (payload.proposal_draft && payload.proposal_draft.kind === "order") {
      const card = buildOrderCard(payload.proposal_draft, o);
      if (card) frag.appendChild(card);
    } else if (payload.proposal_draft && typeof payload.proposal_draft === "object") {
      const pr = payload.proposal_draft;
      const hilHref = pr.panel_id
        ? buildDeepLink(pr.panel_id, pr.item_id || pr.id)
        : safeInternalHref(pr.href, buildDeepLink("hil-queue", pr.item_id || pr.id));
      const ontHref = buildDeepLink("ontology", pr.target_id || o.selectedNode || "");
      const sgs = Array.isArray(pr.safeguards) ? pr.safeguards : [];
      const shortFn = window.fdaiV1Humanize && window.fdaiV1Humanize.shortResourceId;
      const cleanTitle = shortFn ? shortFn(pr.title || "조회 전용 검토 초안") : String(pr.title || "조회 전용 검토 초안");
      const sgDetails = sgs.length
        ? el("details", { className: "ed-proposal-sg" }, [
            el("summary", null, [
              el("span", null, `안전장치 ${sgs.length}개`),
              el("span", { className: "ed-chev", "aria-hidden": "true" }),
            ]),
            el(
              "ul",
              { className: "ed-proposal-sg-list" },
              sgs.map((sg, idx) => {
                const li = el("li", { className: "ed-safeguard" }, [createStateGlyph("done"), el("span", null, String(sg))]);
                li.style.setProperty("--i", String(idx));
                return li;
              })
            ),
          ])
        : null;
      frag.appendChild(
        el("section", { className: "ed-proposal", "aria-label": "조회 전용 검토 초안" }, [
          el("div", { className: "ed-proposal-head" }, [
            el("span", { className: "ed-eyebrow" }, "검토 초안"),
            el("span", { className: "ed-proposal-title", title: String(pr.title || "") }, cleanTitle),
            makeBadge("tone-human", `조회 전용 · ${pr.risk_class || "A3"}`, true),
          ]),
          pr.read_only_notice ? (() => { const p = el("p", { className: "ed-proposal-note" }); appendInlineMarkdown(p, String(pr.read_only_notice), null, 0); return p; })() : null,
          sgDetails,
          el("div", { className: "ed-proposal-foot" }, [
            el(
              "span",
              { className: "ed-proposal-id" },
              pr.id ? `검토 번호 ${shortFn ? shortFn(pr.id) : pr.id}` : "승인 워크플로 연계"
            ),
            el("div", { className: "ed-proposal-actions" }, [
              el("a", { className: "ed-link-btn is-primary", href: hilHref }, "승인 검토"),
              el("a", { className: "ed-link-btn", href: ontHref }, "구성도"),
            ]),
          ]),
        ])
      );
    }

    if (Array.isArray(payload.citations) && payload.citations.length) {
      const listEl = el("ol", { className: "ed-src-list" });
      payload.citations.forEach((c, idx) => {
        if (!c || typeof c !== "object") return;
        const id = String(c.id ?? "");
        const href = c.panel_id
          ? buildDeepLink(c.panel_id, c.item_id)
          : safeInternalHref(c.href, buildDeepLink("audit", c.item_id));
        const family = PANEL_FAMILY[String(c.panel_id || "")] || "other";
        const row = el("li", { className: "ed-src-row", "data-cite-item": id, "data-family": family }, [
          el("div", { className: "ed-src-line" }, [
            el("button", { type: "button", className: "ed-src-main", "data-cite-toggle": "", "aria-expanded": "false" }, [
              el("span", { className: "ed-src-num" }, id || "–"),
              el("span", { className: "ed-src-text" }, [
                el("span", { className: "ed-src-label" }, textOrUnknown(c.label)),
                el("span", { className: "ed-src-ref" }, [
                  kindIcon(family),
                  el("span", { className: "ed-src-kind" }, catalogLabel("panel", c.panel_id)),
                                  ]),
              ]),
              el("span", { className: "ed-src-claims", "data-cite-claims": "" }),
              el("span", { className: "ed-chev", "aria-hidden": "true" }),
            ]),
            el("a", { className: "ed-src-open", href, "aria-label": `${tx("srcOpen")} [${id}]` }, tx("srcOpen")),
          ]),
          el("div", { className: "ed-src-detail" }),
        ]);
        row.style.setProperty("--i", String(idx));
        listEl.appendChild(row);
      });
      /* The badge text is filled by the evidence linker from the recorded verification and
         measurement fields only; until then it shows the explicit not-measured label. */
      const verifyBadge = el(
        "button",
        {
          type: "button",
          className: "ed-verify",
          "data-verify-badge": "",
          "data-verify-toggle": "",
          "data-tone": "neutral",
          "aria-expanded": "false",
          title: tx("flowVerifyHint"),
        },
        [
          createStateGlyph("unknown"),
          el("span", { className: "ed-verify-label", "data-verify-label": "" }, tx("notMeasured")),
          el("span", { className: "ed-verify-sub", "data-verify-sub": "" }),
          el("span", { className: "ed-chev", "aria-hidden": "true" }),
        ]
      );
      frag.appendChild(
        el("section", { className: "ed-src", "data-citations-box": "1", "aria-label": tx("srcTitle") }, [
          el("header", { className: "ed-src-head" }, [
            el("span", { className: "ed-eyebrow" }, tx("srcTitle")),
            el("span", { className: "ed-src-count" }, tx("srcCount", { n: payload.citations.length })),
            verifyBadge,
          ]),
          el("div", { className: "ed-verify-panel", "data-verify-panel": "" }, el("div", { className: "ed-verify-panel-inner" })),
          listEl,
        ])
      );
    }

    if (Array.isArray(payload.followups) && payload.followups.length) {
      const fw = el("div", { className: "chat-followups ed-follow" }, el("span", { className: "ed-eyebrow" }, tx("followTitle")));
      let shown = 0;
      payload.followups.forEach((q) => {
        const txt = String(q || "").trim();
        if (!txt) return;
        const followTextEl = el("span", { className: "ed-follow-text", "data-i18n-skip": "" });
        if (typeof window.fdaiRenderInlineCodeText === "function") {
          window.fdaiRenderInlineCodeText(followTextEl, txt);
        } else {
          followTextEl.textContent = txt.replace(/`([^`\n]+)`/g, "$1");
        }
        const chip = el("button", { type: "button", className: "ed-follow-chip", "data-quick-ask": txt }, [
          followTextEl,
          el("span", { className: "ed-follow-arrow", "aria-hidden": "true" }, "↗"),
        ]);
        chip.style.setProperty("--i", String(shown));
        shown += 1;
        if (typeof o.onQuickAsk === "function") {
          chip.addEventListener("click", (ev) => {
            ev.preventDefault();
            ev.stopImmediatePropagation();
            o.onQuickAsk(txt);
          });
        }
        fw.appendChild(chip);
      });
      if (shown) frag.appendChild(fw);
    }

    return frag;
  }

  /* The less used actions of an answer sit in one menu, with the same look as "복사와 저장" elsewhere. */
  let moreMenuSeq = 0;
  function asMenuItem(btn) {
    if (!btn) return btn;
    btn.classList.add("cs-action-menu-item");
    btn.setAttribute("role", "menuitem");
    return btn;
  }
  function buildMoreMenu(items) {
    moreMenuSeq += 1;
    const id = `chatMoreMenu${moreMenuSeq}`;
    return el("span", { className: "cs-action-menu chat-more" }, [
      el("button", {
        type: "button",
        className: "chat-ghost-action",
        "data-chat-menu": "",
        "data-action-surface": "none",
        "aria-haspopup": "menu",
        "aria-expanded": "false",
        "aria-controls": id,
      }, tUi("더 보기", "More")),
      el("div", { id, className: "cs-action-menu-pop", role: "menu", hidden: true }, items.filter(Boolean).map(asMenuItem)),
    ]);
  }

  function closeChatMenus(except) {
    document.querySelectorAll('[data-chat-menu][aria-expanded="true"]').forEach((btn) => {
      if (btn === except) return;
      btn.setAttribute("aria-expanded", "false");
      const pop = document.getElementById(btn.getAttribute("aria-controls") || "");
      if (pop) pop.hidden = true;
    });
  }
  const openChatMenu = () => document.querySelector('[data-chat-menu][aria-expanded="true"]');
  const menuItemsOf = (pop) => Array.from(pop.querySelectorAll('[role="menuitem"]')).filter((n) => !n.hidden && !n.disabled);
  document.addEventListener("click", (ev) => {
    const target = ev.target instanceof Element ? ev.target : null;
    const btn = target && target.closest("[data-chat-menu]");
    if (btn) {
      const open = btn.getAttribute("aria-expanded") !== "true";
      const pop = document.getElementById(btn.getAttribute("aria-controls") || "");
      closeChatMenus(btn);
      btn.setAttribute("aria-expanded", String(open));
      if (!pop) return;
      pop.hidden = !open;
      if (!open) return;
      pop.classList.remove("is-up");
      const scroller = btn.closest(".cd-transcript, .chat-transcript, .chat-sidebar");
      const box = scroller ? scroller.getBoundingClientRect() : { top: 0, bottom: window.innerHeight };
      pop.style.maxHeight = "";
      if (btn.closest(".chat-more")) {
        // The menu goes where there is room, and scrolls when neither side holds all of it.
        const at = btn.getBoundingClientRect(), above = at.top - box.top, below = box.bottom - at.bottom;
        const up = pop.getBoundingClientRect().bottom > box.bottom && above > below;
        pop.classList.toggle("is-up", up);
        pop.style.maxHeight = `${Math.max(132, Math.floor(up ? above : below) - 12)}px`;
      }
      const first = menuItemsOf(pop)[0];
      if (first) first.focus({ preventScroll: true });
      return;
    }
    if (!target || !target.closest(".cs-action-menu-pop") || target.closest("[data-menu-close]")) closeChatMenus();
  });
  document.addEventListener("keydown", (ev) => {
    const btn = openChatMenu();
    if (!btn) return;
    const pop = document.getElementById(btn.getAttribute("aria-controls") || "");
    if (ev.key === "Escape") {
      ev.preventDefault();
      ev.stopPropagation();
      closeChatMenus();
      btn.focus();
    } else if (ev.key === "Tab") {
      closeChatMenus();
    } else if (pop && (ev.key === "ArrowDown" || ev.key === "ArrowUp")) {
      const items = menuItemsOf(pop);
      if (!items.length) return;
      ev.preventDefault();
      const at = items.indexOf(document.activeElement);
      const step = ev.key === "ArrowDown" ? 1 : -1;
      items[(at + step + items.length) % items.length].focus();
    }
  }, true);

  function buildTurnActionBar(opts) {
    const o = opts || {};
    const copyBtn = el("button", { type: "button", className: "chat-ghost-action sse-copy-btn" }, "복사");
    copyBtn.addEventListener("click", () => copyWithFeedback(o.answer || "", copyBtn, tUi("복사", "Copy")));

    const upBtn = el("button", { type: "button", className: "chat-ghost-action", "aria-pressed": "false", title: tUi("답변이 도움이 되었음", "Answer was helpful") }, tUi("도움됨", "Helpful"));
    const downBtn = el("button", { type: "button", className: "chat-ghost-action", "aria-pressed": "false", title: tUi("출처·정확도 보완 필요", "Needs better sources or accuracy") }, tUi("보완 필요", "Needs improvement"));
    const saveVote = async (vote) => {
      const resp = await fetch("/api/v1/chat/feedback", {
        method: "POST",
        headers: { "Content-Type": "application/json", Accept: "application/json" },
        body: JSON.stringify({ request_id: o.reqId, session_id: o.sessionId, vote }),
      });
      if (!resp.ok) throw new Error(`HTTP ${resp.status}`);
    };
    const setVote = async (dir) => {
      const nextUp = dir === "up" && upBtn.getAttribute("aria-pressed") !== "true";
      const nextDown = dir === "down" && downBtn.getAttribute("aria-pressed") !== "true";
      upBtn.setAttribute("aria-pressed", String(nextUp));
      upBtn.classList.toggle("is-active", nextUp);
      downBtn.setAttribute("aria-pressed", String(nextDown));
      downBtn.classList.toggle("is-active", nextDown);
      let note = nextUp || nextDown ? tUi("평가를 저장했습니다.", "Your feedback was saved.") : tUi("평가를 취소했습니다.", "Your feedback was removed.");
      try {
        await saveVote(nextUp ? "up" : nextDown ? "down" : "none");
      } catch (_e) {
        [upBtn, downBtn].forEach((btn) => {
          btn.setAttribute("aria-pressed", "false");
          btn.classList.remove("is-active");
        });
        note = tUi("평가를 저장하지 못했습니다.", "Your feedback could not be saved.");
      }
      if (typeof window.fdaiShowToast === "function") window.fdaiShowToast(note);
    };
    const kept = o.vote === "up" ? upBtn : o.vote === "down" ? downBtn : null;
    if (kept) {
      kept.setAttribute("aria-pressed", "true");
      kept.classList.add("is-active");
    }
    upBtn.addEventListener("click", () => setVote("up"));
    downBtn.addEventListener("click", () => setVote("down"));

    const reaskBtn = el("button", { type: "button", className: "chat-ghost-action" }, tUi("다시 질문", "Ask again"));
    reaskBtn.addEventListener("click", () => {
      if (typeof o.onQuickAsk === "function" && o.userText) o.onQuickAsk(o.userText);
    });

    const linkBtn = el("button", { type: "button", className: "chat-ghost-action", "data-copy-msg-link": "" }, tUi("링크 복사", "Copy link"));
    linkBtn.addEventListener("click", async () => {
      try {
        const u = new URL(window.location.href);
        const sid = sanitizeEngineSessionId(o.sessionId);
        const tidx = Number.isFinite(Number(o.turnIndex)) ? Number(o.turnIndex) : 0;
        if (window.location.pathname.startsWith("/chat")) {
          if (sid && sid !== "active") u.pathname = "/chat/sessions/" + encodeURIComponent(sid);
          u.searchParams.delete("item");
          u.searchParams.delete("session");
        } else if (sid && sid !== "active") {
          u.searchParams.set("chat", sid);
        }
        u.hash = "turn-" + tidx;
        if (navigator.clipboard && typeof navigator.clipboard.writeText === "function") {
          await navigator.clipboard.writeText(u.toString());
          linkBtn.textContent = tUi("링크 복사됨", "Link copied");
          window.setTimeout(() => { linkBtn.textContent = tUi("링크 복사", "Copy link"); }, 1400);
        }
      } catch (_e) {
        linkBtn.textContent = tUi("복사하지 못함", "Not copied");
        window.setTimeout(() => { linkBtn.textContent = tUi("링크 복사", "Copy link"); }, 1400);
      }
    });

    const hasAnswerText = Boolean(String(o.answer || "").trim());
    const reportBtn = hasAnswerText
      ? el("button", { type: "button", className: "chat-ghost-action", "data-save-live-report": "" }, tUi("보고서로 저장", "Save as report"))
      : null;
    if (reportBtn) {
      reportBtn.addEventListener("click", async () => {
        if (reportBtn.disabled) return;
        reportBtn.disabled = true;
        reportBtn.textContent = tUi("저장 중", "Saving");
        try {
          const resp = await fetch("/api/v1/chat/reports", {
            method: "POST",
            headers: { "Content-Type": "application/json", Accept: "application/json" },
            body: JSON.stringify({
              title: String(o.userText || "채팅 실측 분석 리포트").slice(0, 120),
              content: String(o.answer || ""),
              session_id: sanitizeEngineSessionId(o.sessionId) || "active",
              turn_index: Number.isFinite(Number(o.turnIndex)) ? Number(o.turnIndex) : 0,
              verification_status: o.verificationStatus || o.measurement || "verified",
              lang: window.fdaiV1I18n?.isEn?.() ? "en" : "ko",
            }),
          });
          const data = await resp.json().catch(() => null);
          if (resp.ok && data && data.saved) {
            reportBtn.textContent = tUi("보고서 저장됨", "Report saved");
            const linkEl = asMenuItem(el("a", { className: "chat-ghost-action", href: "/chat?view=reports" }, tUi("저장한 보고서 보기", "Open the report")));
            reportBtn.replaceWith(linkEl);
          } else {
            reportBtn.disabled = false;
            reportBtn.textContent = tUi("저장하지 못함", "Not saved");
            window.setTimeout(() => { reportBtn.textContent = tUi("보고서로 저장", "Save as report"); }, 1800);
          }
        } catch (_e) {
          reportBtn.disabled = false;
          reportBtn.textContent = tUi("저장하지 못함", "Not saved");
          window.setTimeout(() => { reportBtn.textContent = tUi("보고서로 저장", "Save as report"); }, 1800);
        }
      });
    }

    const supportBtn = hasAnswerText
      ? el("button", { type: "button", className: "chat-ghost-action", "data-azure-support-draft": "1", "data-menu-close": "" }, tUi("Azure 지원 요청", "Azure support request"))
      : null;
    if (supportBtn) {
      supportBtn.addEventListener("click", () => {
        openAzureSupportDraftModal({
          userText: String(o.userText || ""),
          answer: String(o.answer || ""),
          sessionId: sanitizeEngineSessionId(o.sessionId) || "active",
          turnIndex: Number.isFinite(Number(o.turnIndex)) ? Number(o.turnIndex) : 0,
        });
      });
    }

    const usageSummary = formatUsageLine(extractStepUsage(o.usage));
    const modelCallLines = Array.isArray(o.modelCalls) && o.modelCalls.length
      ? o.modelCalls
          .map((mc) => {
            if (!mc || typeof mc !== "object") return "";
            const st = publicText(mc.title) || publicText(mc.stage) || publicText(mc.phase) || "step";
            const mod = publicText(mc.model) || tx("noLlmCall");
            const uTxt = formatUsageLine(extractStepUsage(mc));
            const msTxt = finiteOrNull(mc.duration_ms) !== null ? formatDurationMs(mc.duration_ms) : "";
            return [st, mod, uTxt, msTxt].filter(Boolean).join(" · ");
          })
          .filter(Boolean)
      : [];
    const techPanel = el("div", { className: "chat-tech-popover", hidden: true }, [
      el("div", { className: "drawer-tech-list" }, [
        el("div", { className: "drawer-tech-row" }, [el("span", null, "요청 ID"), el("code", null, o.reqId || "req-chat")]),
        el("div", { className: "drawer-tech-row" }, [el("span", null, "대화 ID"), el("code", null, o.sessionId || "active")]),
        el("div", { className: "drawer-tech-row" }, [el("span", null, "자료를 준 곳"), el("code", null, o.source || "console-v1-rust")]),
        el("div", { className: "drawer-tech-row" }, [el("span", null, "측정 상태"), el("code", null, o.measurement || "measured")]),
        el("div", { className: "drawer-tech-row" }, [el("span", null, "권한"), el("code", null, o.policyGuard || "read_only_enforced")]),
        o.model ? el("div", { className: "drawer-tech-row" }, [el("span", null, "응답 모델"), el("code", null, String(o.model))]) : null,
        usageSummary ? el("div", { className: "drawer-tech-row" }, [el("span", null, "사용한 토큰"), el("code", null, usageSummary)]) : null,
        modelCallLines.length
          ? el("div", { className: "drawer-tech-row" }, [el("span", null, "단계별 호출"), el("code", null, modelCallLines.join(" / "))])
          : null,
        o.timeLabel ? el("div", { className: "drawer-tech-row" }, [el("span", null, "기록 시각"), el("code", null, o.timeLabel)]) : null,
      ]),
    ]);

    const techBtn = el("button", { type: "button", className: "chat-ghost-action", "aria-expanded": "false", "data-menu-close": "" }, tUi("기술 정보", "Technical details"));
    techBtn.addEventListener("click", () => {
      techPanel.hidden = !techPanel.hidden;
      techBtn.setAttribute("aria-expanded", String(!techPanel.hidden));
    });

    const delivery = buildAnswerDelivery(o);
    const moreMenu = buildMoreMenu([linkBtn, reportBtn, ...delivery.items, supportBtn, techBtn]);
    const buttons = [copyBtn, o.userText && typeof o.onQuickAsk === "function" ? reaskBtn : null, upBtn, downBtn, moreMenu];
    return { bar: el("div", { className: "chat-action-bar" }, buttons), techPanel: el("div", { className: "chat-action-more" }, [delivery.place, techPanel]) };
  }

  /* 6c. Phase 1 Read-Only 4-Step Azure Support Request Draft Modal (LLM-assisted) & Document PIP Helper */
  const SUPPORT_CONTACT_STORAGE_KEY = "fdai-support-contact-profile";
  function loadSavedSupportContact() {
    try {
      const raw = window.localStorage.getItem(SUPPORT_CONTACT_STORAGE_KEY);
      const obj = raw ? JSON.parse(raw) : null;
      return obj && typeof obj === "object" ? obj : {};
    } catch {
      return {};
    }
  }
  function saveSupportContact(contact) {
    try {
      window.localStorage.setItem(SUPPORT_CONTACT_STORAGE_KEY, JSON.stringify(contact || {}));
    } catch (_e) { if (window.__fdaiReportDiag) window.__fdaiReportDiag("fdai-chat-engine", _e); }
  }
  function clearSavedSupportContact() {
    try {
      window.localStorage.removeItem(SUPPORT_CONTACT_STORAGE_KEY);
    } catch (_e) { if (window.__fdaiReportDiag) window.__fdaiReportDiag("fdai-chat-engine", _e); }
  }
  function safeSvgPathD(raw) {
    const s = String(raw || "").trim();
    return /^[MLCQSTAHVZmlcqstahvz0-9.,\s-]+$/.test(s) ? s : "";
  }

  function downloadSupportBundleFile(draftState) {
    try {
      const c = draftState.contact || {};
      const md = [
        `# ${draftState.title || "Azure Support Request Draft"}`,
        "",
        `- **Ticket Draft Key**: ${draftState.ticket_name || "fdai-sup-draft"}`,
        `- **Category / Severity**: ${draftState.category || "technical"} / ${draftState.severity || "moderate"}`,
        `- **Azure Service**: ${draftState.service_display_name || ""} (${draftState.service_id || ""})`,
        `- **Problem Classification**: ${draftState.problem_classification_name || ""} (${draftState.problem_classification_id || ""})`,
        `- **Problem Start Time (UTC)**: ${draftState.problem_start_time || ""}`,
        `- **Advanced Diagnostic Consent**: ${draftState.advanced_diagnostic_consent || "Yes"}`,
        `- **Support Language / Availability**: ${draftState.preferred_support_language || "ko-KR"} / ${draftState.require_24x7_response ? "24x7" : "Business Hours"}`,
        `- **Target Resource ID**: ${draftState.resource_id || "(not specified)"}`,
        `- **Contact**: ${c.first_name || ""} ${c.last_name || ""} (${c.email || ""}) · ${c.country || "KOR"}`,
        "",
        "## Description & Grounded Evidence",
        "",
        String(draftState.description || ""),
      ].join("\n");
      const blob = new Blob([md], { type: "text/markdown;charset=utf-8" });
      const url = URL.createObjectURL(blob);
      const a = document.createElement("a");
      a.href = url;
      a.download = `${String(draftState.ticket_name || "fdai-azure-support").replace(/[^a-zA-Z0-9_-]/g, "_")}.md`;
      a.click();
      window.setTimeout(() => URL.revokeObjectURL(url), 1500);
    } catch (_e) { if (window.__fdaiReportDiag) window.__fdaiReportDiag("fdai-chat-engine", _e); }
  }

  /** The findings of the answer as a PDF for the support engineer. `null` when the answer is not stored. */
  function supportEvidence(ctx, isEn) {
    if (!ctx.sessionId || ctx.sessionId === "active") return null;
    const url = `/api/v1/chat/sessions/${encodeURIComponent(ctx.sessionId)}/turns/${ctx.turnIndex}/file?format=pdf&lang=${isEn ? "en" : "ko"}`;
    return () => saveAnswerFile(url, "fdai-evidence.pdf");
  }

  async function openSupportPipHelperWindow(draftState, savePdf) {
    const isEn = !!(window.fdaiV1I18n && typeof window.fdaiV1I18n.isEn === "function" && window.fdaiV1I18n.isEn());
    const t = (ko, en) => (isEn ? en : ko);
    const buildHelperDom = (doc) => {
      const mk = (tag, styleText, text) => {
        const n = doc.createElement(tag);
        if (styleText) n.setAttribute("style", styleText);
        if (text != null) n.textContent = String(text);
        return n;
      };
      const c = draftState.contact || {};
      doc.title = t("FDAI · Azure 지원 요청 4단계 PIP 도우미", "FDAI · Azure Support 4-Step PIP Helper");
      doc.body.setAttribute(
        "style",
        "margin:0;padding:14px;font-family:system-ui,-apple-system,sans-serif;font-size:13px;line-height:1.5;background:#f8fafc;color:#0f172a;display:grid;gap:10px;"
      );
      const head = mk("div", "display:flex;justify-content:space-between;align-items:center;gap:8px;border-bottom:1px solid #cbd5e1;padding-bottom:8px;");
      const progBadge = mk("span", "font-size:12px;font-weight:600;color:#334155;", "");
      progBadge.className = "ed-pip-progress";
      head.append(
        mk("strong", "font-size:13px;", t("Azure 지원 요청 4단계 PIP 도우미", "Azure Support 4-Step PIP Helper")),
        progBadge
      );
      doc.body.appendChild(head);

      let copyableTotal = 0;
      const copiedSet = new Set();
      const refreshPipProgress = () => {
        progBadge.textContent = t(`복사 완료 ${copiedSet.size}/${copyableTotal}`, `Copied ${copiedSet.size}/${copyableTotal}`);
      };

      const addStep = (stepTag, label, value, copyable) => {
        const box = mk("div", "background:#ffffff;border:1px solid #cbd5e1;border-radius:6px;padding:8px 10px;display:grid;gap:5px;");
        const top = mk("div", "display:flex;justify-content:space-between;align-items:center;gap:8px;");
        const titleEl = mk("strong", "font-size:12px;", `${stepTag} · ${label}`);
        top.appendChild(titleEl);
        if (copyable) {
          const stepKey = `${stepTag}:${label}`;
          copyableTotal += 1;
          const btn = mk(
            "button",
            "padding:4px 8px;font-size:12px;border:1px solid #94a3b8;border-radius:4px;background:#f1f5f9;color:#0f172a;cursor:pointer;",
            t("복사", "Copy")
          );
          btn.type = "button";
          btn.addEventListener("click", async () => {
            try {
              await navigator.clipboard.writeText(String(value || ""));
              btn.textContent = t("완료 ✓", "Copied ✓");
              box.style.borderColor = "#2f7d57";
              copiedSet.add(stepKey);
              refreshPipProgress();
            } catch {
              btn.textContent = t("복사 실패", "Failed");
            }
          });
          top.appendChild(btn);
        }
        box.appendChild(top);
        const preview = mk(
          "div",
          "font-size:12px;color:#334155;white-space:pre-wrap;word-break:break-word;max-height:76px;overflow:auto;",
          String(value || "(비어 있음)").slice(0, 360)
        );
        box.appendChild(preview);
        doc.body.appendChild(box);
        refreshPipProgress();
      };

      const sevKo = draftState.severity === "critical" ? "A - 심각 영향" : draftState.severity === "minimal" ? "C - 최소 영향" : "B - 보통 영향";
      addStep("Step 1", t("문제 유형 · 서비스 · 문제 분류", "Category · Service · Classification"), `${draftState.category || "technical"} / ${draftState.service_display_name || ""} > ${draftState.problem_classification_name || ""}`, true);
      addStep("Step 1", t("요약* (Summary / Title)", "Summary* (Title)"), draftState.title, true);
      addStep(
        "Step 2",
        t("지원 방법 선택 요약", "Support Method Summary"),
        `${t("심각도", "Severity")}: ${sevKo} · ${t("고급진단", "Diag Consent")}: ${draftState.advanced_diagnostic_consent || "Yes"} · ${t("연락", "Method")}: ${draftState.preferred_contact_method || "email"} · ${t("가용성", "Availability")}: ${draftState.require_24x7_response ? "24x7" : t("업무 시간", "Business Hours")} · ${t("언어", "Lang")}: ${draftState.preferred_support_language || "ko-KR"}`,
        false
      );
      addStep("Step 3", t("문제 시작 시각 (UTC / KST)", "Problem Start Time"), `${draftState.problem_start_time || ""} (${draftState.preferred_time_zone || "Korea Standard Time"})`, true);
      addStep("Step 3", t("상세 설명* (시크릿 마스킹됨)", "Description* (Secret-Redacted)"), draftState.description, true);
      if (draftState.resource_id) {
        addStep("Step 3", t("대상 리소스 ARM ID", "Target Resource ARM ID"), draftState.resource_id, true);
      }
      addStep(
        "Step 4",
        t("연락처 정보 (이름 · 성 · 이메일 · 국가)", "Contact Details"),
        `${c.first_name || ""} / ${c.last_name || ""} / ${c.email || ""}${c.phone ? ` / ${c.phone}` : ""} / ${c.country || "KOR"}`,
        true
      );
      if (c.email) {
        addStep("Step 4", t("이메일* 단독 복사", "Primary Email*"), c.email, true);
      }

      const foot = mk("div", "display:flex;flex-wrap:wrap;gap:8px;padding-top:4px;");
      const dlBtn = mk(
        "button",
        "padding:6px 10px;font-size:12px;border:1px solid #94a3b8;border-radius:4px;background:#ffffff;color:#0f172a;cursor:pointer;",
        t("Step 3 첨부용 진단 증적 (.md) 내려받기", "Download Step 3 Evidence (.md)")
      );
      dlBtn.type = "button";
      dlBtn.addEventListener("click", () => downloadSupportBundleFile(draftState));
      foot.appendChild(dlBtn);
      if (savePdf) {
        const pdfBtn = mk("button", dlBtn.getAttribute("style"), t("Step 3 첨부용 조사 내용 (PDF) 내려받기", "Download Step 3 Findings (PDF)"));
        pdfBtn.type = "button";
        pdfBtn.addEventListener("click", savePdf);
        foot.prepend(pdfBtn);
      }
      doc.body.appendChild(foot);
    };

    try {
      if (window.documentPictureInPicture && typeof window.documentPictureInPicture.requestWindow === "function") {
        const pipWin = await window.documentPictureInPicture.requestWindow({ width: 410, height: 600 });
        buildHelperDom(pipWin.document);
        return "document_pip";
      }
    } catch (_e) { if (window.__fdaiReportDiag) window.__fdaiReportDiag("fdai-chat-engine", _e); }
    try {
      const pop = window.open("", "fdaiAzureSupportPip", "width=420,height=620,resizable=yes,scrollbars=yes");
      if (pop && pop.document) {
        pop.document.body.replaceChildren();
        buildHelperDom(pop.document);
        return "popup_fallback";
      }
    } catch (_e) { if (window.__fdaiReportDiag) window.__fdaiReportDiag("fdai-chat-engine", _e); }
    return "blocked";
  }

  function openAzureSupportDraftModal(ctx) {
    const isEn = !!(window.fdaiV1I18n && typeof window.fdaiV1I18n.isEn === "function" && window.fdaiV1I18n.isEn());
    const t = (ko, en) => (isEn ? en : ko);

    let closed = false;
    let caseState = "opening";
    const caseView = createSupportCaseOpeningView(t, () => retryInitialDraft());
    const bodyEl = el("div", { className: "ed-support-body" }, [caseView.root]);
    const closeBtn = el("button", { type: "button", className: "ed-agui-tool-btn" }, t("닫기 (Esc)", "Close (Esc)"));
    const modal = el("div", { className: "ed-support-modal ed-support-studio", role: "dialog", "aria-modal": "true", "aria-label": t("Azure 지원 요청 초안", "Azure Support Request Draft") }, [
      el("div", { className: "ed-support-head" }, [
        el("div", { className: "ed-agui-head-text" }, [
          el("span", { className: "ed-support-eyebrow" }, "MICROSOFT AZURE SUPPORT · CASE STUDIO"),
          el("span", { className: "ed-support-title" }, t("Azure 지원 요청(SR) AI 작성 스튜디오", "Azure Support Request (SR) AI Studio")),
          el("span", { className: "ed-agui-sub" }, t("기본 심각도 C(최소 영향) · LLM 맞춤 설명 보강 · 시크릿 자동 마스킹 · 2단계 승인 후 SR 생성", "Default Severity C (Minimal) · AI refinement · Auto secret redaction · 2-step HIL SR creation")),
        ]),
        el("div", { className: "ed-agui-tools" }, [closeBtn]),
      ]),
      bodyEl,
    ]);
    const backdrop = el("div", { className: "ed-agui-fs-backdrop" }, modal);
    const activeControllers = [];
    const closeModal = () => {
      closed = true;
      caseView.dispose();
      document.removeEventListener("keydown", onEsc);
      activeControllers.forEach((c) => { try { c.abort(); } catch (_e) { if (window.__fdaiReportDiag) window.__fdaiReportDiag("fdai-chat-engine", _e); } });
      backdrop.remove();
    };
    const onEsc = (ev) => {
      if (ev.key === "Escape") {
        ev.preventDefault();
        closeModal();
      }
    };
    closeBtn.addEventListener("click", closeModal);
    backdrop.addEventListener("click", (ev) => {
      if (ev.target === backdrop) closeModal();
    });
    document.addEventListener("keydown", onEsc);
    document.body.appendChild(backdrop);

    const requestDraft = async (optsReq) => {
      const ro = optsReq || {};
      const savedContact = loadSavedSupportContact();
      const ctrl = typeof AbortController === "function" ? new AbortController() : null;
      if (ctrl) activeControllers.push(ctrl);
      let timedOut = false;
      const timer = ctrl
        ? window.setTimeout(() => {
          timedOut = true;
          ctrl.abort();
        }, SUPPORT_DRAFT_TIMEOUT_MS)
        : null;
      try {
        const resp = await fetch("/api/v1/chat/support-tickets/draft", {
          method: "POST",
          headers: { "Content-Type": "application/json", Accept: "application/json" },
          signal: ctrl ? ctrl.signal : undefined,
          body: JSON.stringify({
            session_id: ctx.sessionId,
            turn_index: ctx.turnIndex,
            user_question: ctx.userText,
            assistant_answer: ctx.answer,
            severity: ro.severity || "minimal",
            category: ro.category || "technical",
            use_llm: ro.useLlm !== false,
            draft_language: ro.draftLang || (isEn ? "en" : "ko"),
            service_name: ro.serviceName || "",
            refinement_instruction: ro.refinementInstruction || "",
            current_description: ro.currentDescription || "",
            contact_first_name: savedContact.first_name || "",
            contact_last_name: savedContact.last_name || "",
            contact_email: savedContact.email || "",
            contact_phone: savedContact.phone || "",
            contact_country: savedContact.country || "KOR",
            additional_emails: Array.isArray(savedContact.additional_emails) ? savedContact.additional_emails : [],
          }),
        });
        const data = await resp.json().catch(() => null);
        return { ok: resp.ok, data, status: resp.status, timedOut };
      } catch {
        return { ok: false, data: null, status: 0, timedOut };
      } finally {
        if (timer) window.clearTimeout(timer);
      }
    };

    const renderDraftForm = (data) => {
      const draft = JSON.parse(JSON.stringify(data.draft || {}));
      if (!["minimal", "moderate", "critical"].includes(draft.severity)) draft.severity = "minimal";
      const pf = data.preflight || {};
      const prof = data.operator_profile || {};
      const svcs = Array.isArray(data.services_options) ? data.services_options : [];
      let pcs = Array.isArray(data.problem_classifications) ? data.problem_classifications : [];
      const savedContact = loadSavedSupportContact();
      let severityAConfirmed = false;

      // Top 4-Step Progress Bar
      const stepPills = [
        el("span", { className: "ed-sup-step-pill" }, t("1. 문제 설명", "1. Problem")),
        el("span", { className: "ed-sup-step-pill" }, t("2. 지원 방법", "2. Support")),
        el("span", { className: "ed-sup-step-pill" }, t("3. 상세 설명", "3. Details")),
        el("span", { className: "ed-sup-step-pill" }, t("4. 연락처", "4. Contact")),
      ];
      const stepNav = el("div", { className: "ed-sup-stepper" }, stepPills);

      // Step 1 controls
      const catSelect = el("select", { className: "ed-support-input" }, [
        el("option", { value: "technical" }, t("기술 (Technical)", "Technical")),
        el("option", { value: "quota" }, t("서비스 및 구독 한도 (Quota)", "Quota")),
        el("option", { value: "billing" }, t("청구 (Billing)", "Billing")),
        el("option", { value: "subscription_management" }, t("구독 관리 (Subscription Management)", "Subscription Management")),
      ]);
      catSelect.value = draft.category || "technical";

      const subInput = el("input", {
        type: "text",
        className: "ed-support-input",
        value: prof.subscription_name || t("현재 로그인 활성 구독", "Active signed-in subscription"),
        readOnly: true,
      });

      const svcSelect = el(
        "select",
        { className: "ed-support-input" },
        svcs.length
          ? svcs.map((s) => {
              const opt = el("option", { value: s.id || "" }, s.display_name || s.name || "");
              opt.dataset.svcName = s.name || "";
              if (s.id === draft.service_id) opt.selected = true;
              return opt;
            })
          : [el("option", { value: draft.service_id || "" }, draft.service_display_name || "Azure Service")]
      );

      const pcSelect = el("select", { className: "ed-support-input" });
      const populatePcSelect = (list, selectedId) => {
        pcSelect.replaceChildren();
        if (!list.length) {
          pcSelect.appendChild(el("option", { value: selectedId || "" }, draft.problem_classification_name || "General Technical Issue"));
          return;
        }
        list.forEach((p) => {
          const opt = el("option", { value: p.id || "" }, p.display_name || p.name || "");
          if (p.id === selectedId) opt.selected = true;
          pcSelect.appendChild(opt);
        });
      };
      populatePcSelect(pcs, draft.problem_classification_id);

      svcSelect.addEventListener("change", async () => {
        const svcName = svcSelect.selectedOptions?.[0]?.dataset?.svcName || "";
        if (!svcName) { syncAll(); return; }
        pcSelect.disabled = true;
        try {
          const r = await fetch(`/api/v1/chat/support-tickets/classifications?service=${encodeURIComponent(svcName)}`, { headers: { Accept: "application/json" } });
          const j = await r.json().catch(() => null);
          if (r.ok && j && Array.isArray(j.problem_classifications)) {
            pcs = j.problem_classifications;
            populatePcSelect(pcs, pcs[0]?.id || "");
          }
        } catch (_e) { if (window.__fdaiReportDiag) window.__fdaiReportDiag("fdai-chat-engine", _e); }
        pcSelect.disabled = false;
        syncAll();
      });

      const titleInput = el("input", { type: "text", className: "ed-support-input", value: draft.title || "" });

      // Step 2: Segmented Severity Cards (Default C = minimal; A triggers cost/severity 2-step confirmation!)
      const sevCards = [
        { val: "minimal", code: "C", title: t("최소 영향 (권장)", "Minimal (Default)"), desc: t("점검 확인 · 작업 자문 · 권한 문의", "Checks, guidance & permissions") },
        { val: "moderate", code: "B", title: t("보통 영향", "Moderate"), desc: t("비핵심 기능 저하 · 부분 오류", "Degraded non-critical workload") },
        { val: "critical", code: "A", title: t("심각 영향 (주의)", "Critical (Caution)"), desc: t("프로덕션 전면 장애 전용", "Production-wide outage only") },
      ];
      const sevBtnMap = new Map();
      const sevAGuard = el("div", { className: "ed-sev-a-guard", hidden: true });

      const renderSevAGuard = () => {
        sevAGuard.replaceChildren();
        if (draft.severity !== "critical") {
          sevAGuard.hidden = true;
          return;
        }
        sevAGuard.hidden = false;
        if (severityAConfirmed) {
          const undoBtn = el("button", { type: "button", className: "ed-agui-tool-btn" }, t("C(최소 영향)로 변경", "Switch to C (Minimal)"));
          undoBtn.addEventListener("click", () => selectSeverity("minimal"));
          sevAGuard.append(
            el("div", { className: "ed-sev-a-head" }, [
              el("strong", {}, t("심각도 A(Critical) 확인됨 — 프로덕션 전면 장애 기준", "Severity A (Critical) confirmed")),
              undoBtn,
            ])
          );
          return;
        }
        const toCBtn = el("button", { type: "button", className: "ed-agui-tool-btn ed-support-primary-btn" }, t("C (최소 영향)로 되돌리기 (권장)", "Revert to C (Recommended)"));
        const toBBtn = el("button", { type: "button", className: "ed-agui-tool-btn" }, t("B (보통 영향)로 변경", "Switch to B (Moderate)"));
        const keepABtn = el("button", { type: "button", className: "ed-agui-tool-btn" }, t("실제 프로덕션 전면 장애임 — A 유지 확인", "Confirm production outage — keep A"));
        toCBtn.addEventListener("click", () => selectSeverity("minimal"));
        toBBtn.addEventListener("click", () => selectSeverity("moderate"));
        keepABtn.addEventListener("click", () => {
          severityAConfirmed = true;
          renderSevAGuard();
          syncAll();
        });
        sevAGuard.append(
          el("div", { className: "ed-sev-a-title" }, t("심각도 A (Critical) 선택 확인 — 비용 · SLA 에스컬레이션 안내", "Severity A (Critical) Confirmation — Cost & Escalation Notice")),
          el(
            "p",
            { className: "ed-insight-note" },
            t(
              "심각도 A는 실제 프로덕션 비즈니스 전면 중단 장애에만 사용해야 합니다. 24×7 긴급 에스컬레이션 및 지원 플랜 정책에 따라 비용·내부 심사 대상이 될 수 있으며, FDAI 점검 확인·작업 가이드·권한 문의는 심각도 C(최소 영향) 또는 B를 강력히 권장합니다.",
              "Severity A is reserved for critical production outages. It may trigger 24x7 escalation/support-plan cost review. For verification, guidance, or permission inquiries, Severity C or B is strongly recommended."
            )
          ),
          el("div", { className: "ed-agui-tools" }, [toCBtn, toBBtn, keepABtn])
        );
      };

      const selectSeverity = (val) => {
        draft.severity = val;
        if (val !== "critical") severityAConfirmed = false;
        sevBtnMap.forEach((b, k) => {
          const active = k === val;
          b.classList.toggle("is-active", active);
          b.setAttribute("aria-pressed", active ? "true" : "false");
        });
        renderSevAGuard();
        syncAll();
      };

      const sevGrid = el(
        "div",
        { className: "ed-sev-grid", role: "group", "aria-label": t("심각도 선택", "Severity") },
        sevCards.map((sc) => {
          const b = el("button", { type: "button", className: `ed-sev-card${draft.severity === sc.val ? " is-active" : ""}`, "aria-pressed": draft.severity === sc.val ? "true" : "false" }, [
            el("div", { className: "ed-sev-card-top" }, [
              el("span", { className: "ed-sev-code" }, sc.code),
              el("strong", {}, sc.title),
            ]),
            el("span", { className: "ed-sev-desc" }, sc.desc),
          ]);
          b.addEventListener("click", () => selectSeverity(sc.val));
          sevBtnMap.set(sc.val, b);
          return b;
        })
      );

      const consentSelect = el("select", { className: "ed-support-input" }, [
        el("option", { value: "Yes" }, t("액세스 허용 (권장 · 읽기 전용)", "Allow access (Recommended)")),
        el("option", { value: "No" }, t("액세스 허용 안 함", "Do not allow")),
      ]);
      consentSelect.value = draft.advanced_diagnostic_consent || "Yes";

      const contactMethodSelect = el("select", { className: "ed-support-input" }, [
        el("option", { value: "email" }, t("이메일 (Email)", "Email")),
        el("option", { value: "phone" }, t("전화 (Phone)", "Phone")),
      ]);
      contactMethodSelect.value = draft.preferred_contact_method || "email";

      const availSelect = el("select", { className: "ed-support-input" }, [
        el("option", { value: "business" }, t("업무 시간 (Business Hours)", "Business Hours")),
        el("option", { value: "24x7" }, t("24x7 연중무휴 지원", "24x7 Support")),
      ]);
      availSelect.value = draft.require_24x7_response ? "24x7" : "business";

      const langSelect = el("select", { className: "ed-support-input" }, [
        el("option", { value: "ko-KR" }, t("한국어 (ko-KR)", "Korean (ko-KR)")),
        el("option", { value: "en-US" }, t("English (채팅 지원 가능)", "English (Chat supported)")),
      ]);
      langSelect.value = draft.preferred_support_language || (data.draft_language === "en" ? "en-US" : "ko-KR");

      // Step 3 controls + Interactive AI Description Refinement Studio
      const toLocalDatetimeInput = (iso) => {
        const d = iso ? new Date(iso) : new Date();
        if (Number.isNaN(d.getTime())) return new Date().toISOString().slice(0, 16);
        const pad = (n) => String(n).padStart(2, "0");
        return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}T${pad(d.getHours())}:${pad(d.getMinutes())}`;
      };
      const startTimeInput = el("input", { type: "datetime-local", className: "ed-support-input", value: toLocalDatetimeInput(draft.problem_start_time) });
      const useNowCheck = el("input", { type: "checkbox" });
      useNowCheck.addEventListener("change", () => {
        if (useNowCheck.checked) {
          startTimeInput.value = toLocalDatetimeInput(new Date().toISOString());
          syncAll();
        }
      });
      const tzSelect = el("select", { className: "ed-support-input" }, [
        el("option", { value: "Korea Standard Time" }, "(UTC+09:00) 서울 (Korea Standard Time)"),
        el("option", { value: "UTC" }, "(UTC+00:00) 협정 세계시 (UTC)"),
        el("option", { value: "Pacific Standard Time" }, "(UTC-08:00) 태평양 표준시 (PST)"),
      ]);
      tzSelect.value = draft.preferred_time_zone || "Korea Standard Time";
      const resInput = el("input", {
        type: "text",
        className: "ed-support-input",
        value: draft.resource_id || "",
        placeholder: "/subscriptions/.../resourceGroups/.../providers/...",
      });
      const descArea = el("textarea", { className: "ed-support-textarea", rows: "9" });
      descArea.value = draft.description || "";

      // Interactive AI Refinement Bar right below Description
      const refineInput = el("input", {
        type: "text",
        className: "ed-support-input ed-support-refine-input",
        placeholder: t("AI에게 설명 보강 지시 (예: 이 작업을 수행하려면 어떤 권한이 있어야 하는지도 포함시켜줘)", "Ask AI to refine description (e.g., Include what RBAC permissions are needed for this change)"),
      });
      const refineBtn = el("button", { type: "button", className: "ed-agui-tool-btn ed-support-primary-btn" }, t("✨ AI 설명 재생성", "✨ AI Rewrite"));
      const refineStatus = el("span", { className: "ed-insight-note" }, "");

      const runDescriptionRefine = async (instructionText, langOverride) => {
        const inst = String(instructionText || refineInput.value || "").trim();
        const targetLang = langOverride || (langSelect.value === "en-US" ? "en" : "ko");
        refineBtn.disabled = true;
        refineStatus.textContent = t("AI가 Microsoft 지원 엔지니어용 설명을 다시 작성 중…", "AI is rewriting case description for Microsoft Support…");
        const res = await requestDraft({
          draftLang: targetLang,
          useLlm: true,
          severity: draft.severity,
          category: catSelect.value,
          serviceName: svcSelect.selectedOptions?.[0]?.dataset?.svcName || "",
          refinementInstruction: inst,
          currentDescription: descArea.value,
        });
        refineBtn.disabled = false;
        if (res.ok && res.data && res.data.draft) {
          if (res.data.draft.title) titleInput.value = res.data.draft.title;
          if (res.data.draft.description) descArea.value = res.data.draft.description;
          refineInput.value = "";
          refineStatus.textContent = res.data.llm_refined
            ? t("✓ AI가 요청 사항을 설명에 자연스럽게 반영했습니다.", "✓ AI updated the description with your request.")
            : t("✓ 요청 사항을 설명 섹션에 반영했습니다.", "✓ Added your request to the description.");
          syncAll();
        } else {
          refineStatus.textContent = t("재생성 실패 — 잠시 후 다시 시도해 주세요.", "Rewrite failed — please retry.");
        }
      };
      refineBtn.addEventListener("click", () => runDescriptionRefine(refineInput.value, null));
      refineInput.addEventListener("keydown", (ev) => {
        if (ev.key === "Enter") {
          ev.preventDefault();
          runDescriptionRefine(refineInput.value, null);
        }
      });

      const quickRefineChips = [
        [t("+ 필요 권한(RBAC) 문의 포함", "+ Ask required RBAC permissions"), t("이 작업을 수행하려면 어떤 Azure RBAC 권한이 필요한지도 엔지니어가 안내할 수 있도록 설명에 자연스럽게 포함시켜줘", "Include a clear question asking what minimum Azure RBAC permissions are required to perform this task.")],
        [t("+ 단계별 절차·롤백 안내 요청", "+ Ask step-by-step & rollback"), t("안전한 단계별 작업 절차와 문제 발생 시 롤백 방법도 함께 안내해 달라고 포함시켜줘", "Ask Microsoft Support for official step-by-step remediation steps and a safe rollback procedure.")],
        [t("+ 영문 엔지니어 톤으로 변환", "+ Rewrite in English"), t("Microsoft Support 엔지니어용 명확하고 정중한 영문 케이스로 전체 재작성해줘", "Rewrite the entire title and description in crisp professional English for Microsoft Support engineers."), "en"],
        [t("+ 핵심만 간결하게 요약", "+ Make concise"), t("불필요한 중복을 줄이고 핵심 사실과 질문 위주로 간결하게 재작성해줘", "Make the description more concise while preserving all technical facts and questions.")],
      ].map(([label, promptTxt, forcedLang]) => {
        const chip = el("button", { type: "button", className: "ed-refine-chip" }, label);
        chip.addEventListener("click", () => {
          if (forcedLang === "en") langSelect.value = "en-US";
          runDescriptionRefine(promptTxt, forcedLang || null);
        });
        return chip;
      });

      const aiRefineBox = el("div", { className: "ed-support-refine-box" }, [
        el("div", { className: "ed-support-refine-head" }, [
          el("strong", {}, t("✨ AI 설명 맞춤 보강", "✨ AI Case Description Refiner")),
          el("span", { className: "ed-insight-note" }, t("원하는 확인 사항을 입력하면 지원 엔지니어용 본문에 자연스럽게 녹여 다시 씁니다.", "Describe what else to ask and AI rewrites the engineer-ready case body.")),
        ]),
        el("div", { className: "ed-refine-chips" }, quickRefineChips),
        el("div", { className: "ed-support-refine-row" }, [refineInput, refineBtn]),
        refineStatus,
      ]);

      // Step 4 controls
      const cInit = draft.contact || {};
      const fnInput = el("input", { type: "text", className: "ed-support-input", value: cInit.first_name || savedContact.first_name || prof.first_name || "", placeholder: t("이름", "First name") });
      const lnInput = el("input", { type: "text", className: "ed-support-input", value: cInit.last_name || savedContact.last_name || prof.last_name || "", placeholder: t("성", "Last name") });
      const emailInput = el("input", { type: "email", className: "ed-support-input", value: cInit.email || savedContact.email || prof.email || "", placeholder: "name@company.com" });
      const phoneInput = el("input", { type: "tel", className: "ed-support-input", value: cInit.phone || savedContact.phone || "", placeholder: "+82-10-0000-0000" });
      const countrySelect = el("select", { className: "ed-support-input" }, [
        el("option", { value: "KOR" }, t("대한민국 (KOR)", "Korea (KOR)")),
        el("option", { value: "USA" }, t("미국 (USA)", "United States (USA)")),
        el("option", { value: "JPN" }, t("일본 (JPN)", "Japan (JPN)")),
        el("option", { value: "SGP" }, t("싱가포르 (SGP)", "Singapore (SGP)")),
      ]);
      countrySelect.value = cInit.country || savedContact.country || "KOR";
      const addEmailInput = el("input", {
        type: "text",
        className: "ed-support-input",
        value: Array.isArray(cInit.additional_emails) && cInit.additional_emails.length
          ? cInit.additional_emails.join(", ")
          : Array.isArray(savedContact.additional_emails)
          ? savedContact.additional_emails.join(", ")
          : "",
        placeholder: "teammate@company.com",
      });
      const saveContactCheck = el("input", { type: "checkbox" });
      saveContactCheck.checked = true;
      const clearContactBtn = el("button", { type: "button", className: "ed-agui-tool-btn" }, t("저장된 연락처 삭제", "Clear Saved Contact"));
      clearContactBtn.addEventListener("click", () => {
        clearSavedSupportContact();
        saveContactCheck.checked = false;
        fnInput.value = "";
        lnInput.value = "";
        emailInput.value = "";
        phoneInput.value = "";
        addEmailInput.value = "";
        syncAll();
      });

      // Right Sidebar: Live Readiness + Engineer Preview + Existing Tickets + API JSON
      const readinessText = el("div", { className: "ed-sup-readiness-txt" }, "");
      const readinessFill = el("div", { className: "ed-sup-progress-fill" });
      const checklistEl = el("div", { className: "ed-sup-checklist" });
      const engPreviewEl = el("div", { className: "ed-sup-eng-preview" });
      const previewPre = el("pre", { className: "ed-insight-code cs-code-block" }, "");

      const existingTickets = Array.isArray(pf.existing_tickets) ? pf.existing_tickets : [];
      const preflightCard = el("div", { className: "ed-sup-side-card" }, [
        el("div", { className: "ed-sup-side-title" }, t("Microsoft.Support 연결 현황", "Microsoft.Support Preflight")),
        el("div", { className: "ed-const-chips" }, [
          el("span", { className: "cs-badge tone-neutral" }, pf.provider_reachable ? t(`서비스 ${pf.services_catalog_count || 0}개 연결`, `${pf.services_catalog_count || 0} services`) : t("오프라인 폴백", "Offline")),
          el("span", { className: "cs-badge tone-neutral" }, t(`기존 티켓 ${pf.existing_tickets_count || 0}건`, `${pf.existing_tickets_count || 0} tickets`)),
          el("span", { className: "cs-badge tone-neutral" }, t(`시크릿 마스킹 ${draft.redacted_secret_count || 0}건`, `Redacted ${draft.redacted_secret_count || 0}`)),
        ]),
        existingTickets.length
          ? el(
              "div",
              { className: "ed-agui-tree" },
              existingTickets.slice(0, 3).map((tk) =>
                el("div", { className: "ed-agui-tree-row" }, [
                  el("span", {}, String(tk.title || tk.support_ticket_id || "Ticket").slice(0, 34)),
                  el("span", { className: "cs-badge tone-neutral" }, `${tk.status || "Open"} · ${tk.severity || ""}`),
                ])
              )
            )
          : null,
      ]);

      // Footer Sticky Action Bar + 2-step SR Creation Confirmation Panel
      const srConfirmWrap = el("div", { className: "ed-sup-confirm-panel adv-inline-confirm", hidden: true });
      const srResultEl = el("div", { className: "ed-sup-result", hidden: true });
      const pipStatus = el("span", { className: "ed-insight-note" }, "");

      const syncAll = () => {
        draft.category = catSelect.value;
        draft.service_id = svcSelect.value;
        draft.service_display_name = svcSelect.selectedOptions?.[0]?.textContent || draft.service_display_name;
        draft.problem_classification_id = pcSelect.value;
        draft.problem_classification_name = pcSelect.selectedOptions?.[0]?.textContent || draft.problem_classification_name;
        draft.title = titleInput.value.trim();
        draft.advanced_diagnostic_consent = consentSelect.value;
        draft.preferred_contact_method = contactMethodSelect.value;
        draft.require_24x7_response = availSelect.value === "24x7";
        draft.preferred_support_language = langSelect.value;
        const dtParsed = startTimeInput.value ? new Date(startTimeInput.value) : new Date();
        draft.problem_start_time = Number.isNaN(dtParsed.getTime()) ? new Date().toISOString() : dtParsed.toISOString();
        draft.preferred_time_zone = tzSelect.value;
        draft.resource_id = resInput.value.trim();
        draft.description = descArea.value;
        const addList = addEmailInput.value
          .split(",")
          .map((s) => s.trim())
          .filter((s) => s.includes("@"));
        draft.contact = {
          first_name: fnInput.value.trim(),
          last_name: lnInput.value.trim(),
          email: emailInput.value.trim(),
          phone: phoneInput.value.trim(),
          country: countrySelect.value,
          additional_emails: addList,
        };
        if (saveContactCheck.checked) saveSupportContact(draft.contact);
        else clearSavedSupportContact();

        const step1Ok = Boolean(draft.service_id && draft.problem_classification_id && draft.title);
        const step2Ok = draft.severity !== "critical" || severityAConfirmed;
        const step3Ok = Boolean(draft.description.trim());
        const step4Ok = Boolean(
          draft.contact.first_name &&
          draft.contact.last_name &&
          draft.contact.email.includes("@") &&
          (draft.preferred_contact_method !== "phone" || draft.contact.phone)
        );
        const stepStates = [step1Ok, step2Ok, step3Ok, step4Ok];
        const doneCount = stepStates.filter(Boolean).length;
        stepPills.forEach((pill, i) => pill.classList.toggle("is-done", stepStates[i]));
        readinessFill.style.width = `${Math.round((doneCount / 4) * 100)}%`;

        const missing = [];
        if (!draft.service_id) missing.push(t("Step 1 서비스*(Step 1 Service*)", "Step 1 Service*"));
        if (!draft.problem_classification_id) missing.push(t("Step 1 문제 분류*", "Step 1 Classification*"));
        if (!draft.title) missing.push(t("Step 1 요약*", "Step 1 Title*"));
        if (draft.severity === "critical" && !severityAConfirmed) missing.push(t("Step 2 심각도 A 확인*", "Step 2 Confirm Severity A*"));
        if (!draft.description.trim()) missing.push(t("Step 3 설명*", "Step 3 Description*"));
        if (!draft.contact.first_name) missing.push(t("Step 4 이름*", "Step 4 First Name*"));
        if (!draft.contact.last_name) missing.push(t("Step 4 성*", "Step 4 Last Name*"));
        if (!draft.contact.email.includes("@")) missing.push(t("Step 4 이메일*", "Step 4 Email*"));
        if (draft.preferred_contact_method === "phone" && !draft.contact.phone) missing.push(t("Step 4 전화번호*", "Step 4 Phone*"));

        readinessText.textContent = missing.length === 0
          ? t("✓ 4/4 단계 준비 완료 — SR 생성 또는 포털 PIP 도우미로 바로 진행할 수 있습니다.", "✓ 4/4 Steps Ready — click Create SR or open Portal + PIP Helper.")
          : t(`${doneCount}/4 단계 완료 · 누락: ${missing.join(" · ")}`, `${doneCount}/4 ready · Missing: ${missing.join(" · ")}`);

        checklistEl.replaceChildren(
          ...[
            [t("1단계 · 서비스 · 분류 · 요약", "Step 1 · Service & Summary"), step1Ok],
            [t("2단계 · 심각도 · 진단 허용", "Step 2 · Severity & Consent"), step2Ok],
            [t("3단계 · 발생 시각 · 상세 설명", "Step 3 · Time & Description"), step3Ok],
            [t("4단계 · 이름 · 성 · 이메일", "Step 4 · Operator Contact"), step4Ok],
          ].map(([lbl, ok]) =>
            el("div", { className: "ed-sup-check-item" }, [
              el("span", { className: `ed-sup-dot${ok ? " is-ok" : ""}` }),
              el("span", {}, lbl),
            ])
          )
        );

        const sevLabel = draft.severity === "critical" ? "A · Critical" : draft.severity === "moderate" ? "B · Moderate" : "C · Minimal";
        engPreviewEl.replaceChildren(
          el("div", { className: "ed-const-row" }, [el("span", { className: "ed-const-row-key" }, t("요약", "Summary")), el("span", { className: "ed-const-row-val" }, draft.title || "—")]),
          el("div", { className: "ed-const-row" }, [el("span", { className: "ed-const-row-key" }, t("서비스 경로", "Service")), el("span", { className: "ed-const-row-val" }, `${draft.service_display_name || "—"} › ${draft.problem_classification_name || "—"}`)]),
          el("div", { className: "ed-const-row" }, [el("span", { className: "ed-const-row-key" }, t("심각도 · 언어", "Severity · Lang")), el("span", { className: "ed-const-row-val" }, `${sevLabel} · ${draft.preferred_support_language}`)]),
          el("div", { className: "ed-const-row" }, [el("span", { className: "ed-const-row-key" }, t("연락처", "Contact")), el("span", { className: "ed-const-row-val" }, `${draft.contact.first_name} ${draft.contact.last_name} (${draft.contact.email || "—"})`)])
        );

        const putObj = JSON.parse(JSON.stringify(draft.api_put_preview || {}));
        if (putObj.body && putObj.body.properties) {
          const pr = putObj.body.properties;
          pr.title = draft.title;
          pr.description = draft.description;
          pr.severity = draft.severity;
          pr.serviceId = draft.service_id;
          pr.problemClassificationId = draft.problem_classification_id;
          pr.problemStartTime = draft.problem_start_time;
          pr.require24X7Response = draft.require_24x7_response;
          pr.advancedDiagnosticConsent = draft.advanced_diagnostic_consent;
          pr.contactDetails = {
            firstName: draft.contact.first_name || "<REQUIRED_FIRST_NAME>",
            lastName: draft.contact.last_name || "<REQUIRED_LAST_NAME>",
            preferredContactMethod: draft.preferred_contact_method,
            primaryEmailAddress: draft.contact.email || "<REQUIRED_EMAIL>",
            preferredTimeZone: draft.preferred_time_zone,
            country: draft.contact.country,
            preferredSupportLanguage: draft.preferred_support_language,
          };
          if (draft.contact.phone) pr.contactDetails.phoneNumber = draft.contact.phone;
          if (addList.length) pr.contactDetails.additionalEmailAddresses = addList;
          if (draft.resource_id && draft.category === "technical") {
            pr.technicalTicketDetails = { resourceId: draft.resource_id };
          } else {
            delete pr.technicalTicketDetails;
          }
        }
        const jsonStr = JSON.stringify(putObj, null, 2);
        if (window.fdaiCodeHighlight && typeof window.fdaiCodeHighlight.paint === "function") {
          let codeEl = previewPre.querySelector(":scope > code");
          if (!codeEl) {
            codeEl = document.createElement("code");
            previewPre.replaceChildren(codeEl);
          }
          previewPre.classList.add("cs-code-pre", "ed-hl", "has-lines");
          previewPre.setAttribute("data-lang", "json");
          window.fdaiCodeHighlight.paint(codeEl, jsonStr, "json", { lineNumbers: true });
        } else {
          previewPre.textContent = jsonStr;
        }
      };

      [
        catSelect, svcSelect, pcSelect, titleInput,
        consentSelect, contactMethodSelect, availSelect, langSelect,
        startTimeInput, tzSelect, resInput, descArea,
        fnInput, lnInput, emailInput, phoneInput, countrySelect, addEmailInput, saveContactCheck,
      ].forEach((n) => n.addEventListener("input", syncAll));
      renderSevAGuard();
      syncAll();

      // Side-by-Side Split Window + Always-on-Top Document PIP Helper (best-possible Page-in-Page under browser X-Frame-Options/CSP)
      const portalPipBtn = el(
        "button",
        {
          type: "button",
          className: "ed-agui-tool-btn",
          title: t(
            "브라우저 보안 정책(X-Frame-Options/CSP)으로 Azure Portal의 직접 iframe 임베드는 차단되므로, 화면 우측 나란히 창 + 항상 위에 떠 있는 Document PIP 도우미로 연결합니다.",
            "Azure Portal blocks iframe embedding via CSP/X-Frame-Options; opens a side-by-side Portal window + Always-on-Top Document PIP helper."
          ),
        },
        t("Azure Portal 나란히 열기 + PIP 도우미", "Open Portal Side-by-Side + PIP")
      );
      portalPipBtn.addEventListener("click", async () => {
        syncAll();
        const portalUrl = String(draft.portal_deeplink || "https://portal.azure.com/#create/Microsoft.Support");
        if (portalUrl.startsWith("https://portal.azure.com/")) {
          const sw = window.screen?.availWidth || 1440;
          const sh = window.screen?.availHeight || 900;
          const pw = Math.max(760, Math.round(sw * 0.54));
          const left = Math.max(0, sw - pw);
          window.open(
            portalUrl,
            "fdaiAzurePortalSplit",
            `left=${left},top=0,width=${pw},height=${sh},resizable=yes,scrollbars=yes`
          );
        }
        const mode = await openSupportPipHelperWindow(draft, savePdf);
        pipStatus.textContent =
          mode === "document_pip"
            ? t("우측 Azure Portal 창과 항상 위 Document PIP 도우미가 열렸습니다.", "Side-by-side Portal + Always-on-Top PIP opened.")
            : mode === "popup_fallback"
            ? t("우측 Azure Portal 창과 도우미 팝업이 열렸습니다.", "Side-by-side Portal + helper popup opened.")
            : t("팝업 차단을 해제하거나 증적(.md)을 내려받아 붙여넣으세요.", "Allow popups or download evidence (.md).");
      });

      const dlBtn = el("button", { type: "button", className: "ed-agui-tool-btn" }, t("증적 (.md)", "Evidence (.md)"));
      dlBtn.addEventListener("click", () => { syncAll(); downloadSupportBundleFile(draft); });

      const savePdf = supportEvidence(ctx, isEn);
      const pdfBtn = savePdf ? el("button", { type: "button", className: "ed-agui-tool-btn", "data-support-pdf": "" }, t("조사 내용 (PDF)", "Findings (PDF)")) : null;
      pdfBtn?.addEventListener("click", async () => {
        pdfBtn.disabled = true;
        await savePdf();
        pdfBtn.disabled = false;
      });
      const attachCheck = savePdf ? el("input", { type: "checkbox" }) : null;
      if (attachCheck) attachCheck.checked = true;

      // Primary SR Creation CTA with 2-step HIL confirmation (Constitution Principle 7)
      const createSrBtn = el(
        "button",
        { type: "button", className: "ed-sup-cta-btn", "data-create-azure-sr": "1" },
        t("SR 생성 (Azure 지원 요청)", "Create SR (Azure Support)")
      );
      createSrBtn.addEventListener("click", () => {
        syncAll();
        srResultEl.hidden = true;
        if (draft.severity === "critical" && !severityAConfirmed) {
          renderSevAGuard();
          sevAGuard.scrollIntoView({ behavior: "smooth", block: "center" });
          return;
        }
        srConfirmWrap.hidden = false;
        srConfirmWrap.replaceChildren();
        const cancelConfirmBtn = el("button", { type: "button", className: "ed-agui-tool-btn" }, t("취소", "Cancel"));
        const finalExecBtn = el("button", { type: "button", className: "ed-sup-cta-btn" }, t("최종 확인 · SR 생성 실행", "Confirm & Create SR"));
        cancelConfirmBtn.addEventListener("click", () => { srConfirmWrap.hidden = true; });
        finalExecBtn.addEventListener("click", async () => {
          finalExecBtn.disabled = true;
          finalExecBtn.textContent = t("Azure 사전 검증 · SR 처리 중…", "Verifying & creating SR…");
          try {
            const resp = await fetch("/api/v1/chat/support-tickets/submit", {
              method: "POST",
              headers: { "Content-Type": "application/json", Accept: "application/json" },
              body: JSON.stringify({
                confirm_human_approval: true,
                confirm_severity_a: severityAConfirmed,
                session_id: ctx.sessionId,
                turn_index: ctx.turnIndex,
                title: draft.title,
                description: draft.description,
                severity: draft.severity,
                category: draft.category,
                resource_id: draft.resource_id,
                service_id: draft.service_id,
                service_display_name: draft.service_display_name,
                problem_classification_id: draft.problem_classification_id,
                problem_classification_name: draft.problem_classification_name,
                advanced_diagnostic_consent: draft.advanced_diagnostic_consent,
                preferred_contact_method: draft.preferred_contact_method,
                require_24x7_response: draft.require_24x7_response,
                preferred_support_language: draft.preferred_support_language,
                problem_start_time: draft.problem_start_time,
                preferred_time_zone: draft.preferred_time_zone,
                contact_first_name: draft.contact.first_name,
                contact_last_name: draft.contact.last_name,
                contact_email: draft.contact.email,
                contact_phone: draft.contact.phone,
                contact_country: draft.contact.country,
                additional_emails: draft.contact.additional_emails,
                attach_evidence: Boolean(attachCheck?.checked),
                evidence_lang: isEn ? "en" : "ko",
              }),
            });
            const resJson = await resp.json().catch(() => ({}));
            srResultEl.hidden = false;
            srConfirmWrap.hidden = true;
            if (resp.ok && resJson.ok && resJson.receipt) {
              const rc = resJson.receipt;
              if (rc.submitted) {
                srResultEl.textContent = t(
                  `✓ Azure Support Request 생성 완료 · 티켓 번호: ${rc.support_ticket_id || rc.ticket_name} (상태: ${rc.status || "Open"})`,
                  `✓ Azure Support Request created · Ticket ID: ${rc.support_ticket_id || rc.ticket_name}`
                );
                if (attachCheck?.checked) {
                  srResultEl.textContent += rc.evidence_attached ? t(" 조사 내용 PDF도 첨부했습니다.", " The findings are attached as a PDF.")
                    : t(" PDF는 첨부하지 못했습니다. 아래에서 내려받아 Azure Portal의 지원 요청에 올려 주세요.", " The PDF could not be attached. Download it below and add it to the request in the Azure portal.");
                }
              } else {
                const availTxt = rc.name_check?.checked
                  ? (rc.name_check.name_available ? t("티켓명 사용 가능 ✓", "Ticket name available ✓") : t("티켓명 중복", "Name unavailable"))
                  : t("로컬 사전 검증 완료", "Local precheck passed");
                srResultEl.textContent = `${availTxt} — ${isEn ? (rc.message_en || "") : (rc.message_ko || "")}`;
              }
            } else {
              const miss = Array.isArray(resJson.missing_fields) ? ` (${resJson.missing_fields.join(", ")})` : "";
              srResultEl.textContent = t(
                `SR 생성 보류: ${resJson.message || resJson.error || `HTTP ${resp.status}`}${miss}`,
                `SR creation blocked: ${resJson.message || resJson.error || `HTTP ${resp.status}`}${miss}`
              );
            }
          } catch {
            srResultEl.hidden = false;
            srResultEl.textContent = t("네트워크 오류로 SR 요청에 실패했습니다.", "Network error submitting SR.");
          } finally {
            finalExecBtn.disabled = false;
            finalExecBtn.textContent = t("최종 확인 · SR 생성 실행", "Confirm & Create SR");
          }
        });
        srConfirmWrap.append(
          el("div", { className: "ed-sup-confirm-msg" }, t(
            `최종 확인: [${draft.service_display_name || "Azure"}] · 심각도 ${draft.severity.toUpperCase()} · 담당자 ${draft.contact.email || "(미입력)"}로 Azure 지원 요청(SR)을 생성할까요? (시크릿 자동 마스킹 적용됨)`,
            `Final confirmation: Create Azure SR for [${draft.service_display_name || "Azure"}] (${draft.severity.toUpperCase()}) with contact ${draft.contact.email || "(missing)"}?`
          )),
          el("div", { className: "ed-agui-tools" }, [cancelConfirmBtn, finalExecBtn])
        );
      });

      const stepBox = (stepTitle, children) =>
        el("section", { className: "ed-support-step" }, [
          el("div", { className: "ed-support-step-title" }, stepTitle),
          ...children,
        ]);

      const leftCol = el("div", { className: "ed-sup-col-main" }, [
        stepBox(t("1단계 · 문제 설명", "Step 1 · Problem Description"), [
          el("div", { className: "ed-support-row2" }, [
            el("label", { className: "ed-support-field" }, [el("span", {}, t("문제 유형 *", "Issue Type *")), catSelect]),
            el("label", { className: "ed-support-field" }, [el("span", {}, t("구독", "Subscription")), subInput]),
          ]),
          el("div", { className: "ed-support-row2" }, [
            el("label", { className: "ed-support-field" }, [el("span", {}, t("서비스 *", "Service *")), svcSelect]),
            el("label", { className: "ed-support-field" }, [el("span", {}, t("문제 분류 *", "Problem Classification *")), pcSelect]),
          ]),
          el("label", { className: "ed-support-field" }, [el("span", {}, t("요약 * (Summary)", "Summary *")), titleInput]),
        ]),
        stepBox(t("2단계 · 지원 방법 선택", "Step 2 · Support Method"), [
          el("div", { className: "ed-support-field" }, [el("span", {}, t("심각도 * (기본 C 권장)", "Severity * (Default C recommended)")), sevGrid]),
          sevAGuard,
          el("div", { className: "ed-support-row2" }, [
            el("label", { className: "ed-support-field" }, [el("span", {}, t("고급 진단 정보 수집 허용 *", "Advanced Diagnostic Consent *")), consentSelect]),
            el("label", { className: "ed-support-field" }, [el("span", {}, t("기본 연락 방법 *", "Contact Method *")), contactMethodSelect]),
          ]),
          el("div", { className: "ed-support-row2" }, [
            el("label", { className: "ed-support-field" }, [el("span", {}, t("가용성 *", "Availability *")), availSelect]),
            el("label", { className: "ed-support-field" }, [el("span", {}, t("지원 언어 *", "Support Language *")), langSelect]),
          ]),
          el("p", { className: "ed-insight-note" }, t("안내: Azure Portal 기준 채팅은 영어로만 지원됩니다. 영문 케이스가 필요하면 아래 'AI 설명 맞춤 보강'의 영문 변환 칩을 클릭하세요.", "Note: Azure Portal live chat is supported in English only. Use the English chip below to rewrite cleanly.")),
        ]),
        stepBox(t("3단계 · 상세 정보 추가 (엔지니어용 설명)", "Step 3 · Additional Details (Engineer-Ready)"), [
          el("div", { className: "ed-support-row2" }, [
            el("label", { className: "ed-support-field" }, [el("span", {}, t("문제가 언제 시작되었나요? *", "When did the problem start? *")), startTimeInput]),
            el("label", { className: "ed-support-field" }, [el("span", {}, t("시간대 *", "Time Zone *")), tzSelect]),
          ]),
          el("label", { className: "ed-support-check" }, [useNowCheck, el("span", {}, t("확실하지 않습니다. 현재 시간을 사용하세요.", "I'm not sure — use current time."))]),
          el("label", { className: "ed-support-field" }, [el("span", {}, t("대상 리소스 ARM ID (선택)", "Target ARM Resource ID (optional)")), resInput]),
          el("label", { className: "ed-support-field" }, [el("span", {}, t("설명 * (시크릿 자동 마스킹 완료)", "Description * (Secret-Redacted)")), descArea]),
          aiRefineBox,
          attachCheck && el("label", { className: "ed-support-check" }, [attachCheck, el("span", {}, t("조사 내용을 PDF로 첨부 (질문, 답변, 표, 그래프, 확인한 자료. 비밀 값은 가립니다)", "Attach the findings as a PDF (question, answer, tables, charts, sources; secrets are hidden)"))]),
        ].filter(Boolean)),
        stepBox(t("4단계 · 연락처 정보 확인", "Step 4 · Contact Information"), [
          el("div", { className: "ed-support-row2" }, [
            el("label", { className: "ed-support-field" }, [el("span", {}, t("이름 *", "First Name *")), fnInput]),
            el("label", { className: "ed-support-field" }, [el("span", {}, t("성 *", "Last Name *")), lnInput]),
          ]),
          el("div", { className: "ed-support-row2" }, [
            el("label", { className: "ed-support-field" }, [el("span", {}, t("이메일 *", "Email *")), emailInput]),
            el("label", { className: "ed-support-field" }, [el("span", {}, t("전화번호", "Phone Number")), phoneInput]),
          ]),
          el("div", { className: "ed-support-row2" }, [
            el("label", { className: "ed-support-field" }, [el("span", {}, t("국가/지역 *", "Country/Region *")), countrySelect]),
            el("label", { className: "ed-support-field" }, [el("span", {}, t("추가 알림 이메일 (쉼표 구분)", "Additional Emails")), addEmailInput]),
          ]),
          el("div", { className: "ed-agui-tools" }, [
            el("label", { className: "ed-support-check" }, [saveContactCheck, el("span", {}, t("이후 지원 요청을 위해 연락처 저장", "Save contact for future requests"))]),
            clearContactBtn,
          ]),
        ]),
      ]);

      const rightCol = el("aside", { className: "ed-sup-col-side" }, [
        el("div", { className: "ed-sup-side-card" }, [
          el("div", { className: "ed-sup-side-title" }, t("케이스 준비 상태", "Case Readiness")),
          el("div", { className: "ed-sup-progress-bar" }, readinessFill),
          readinessText,
          checklistEl,
        ]),
        el("div", { className: "ed-sup-side-card" }, [
          el("div", { className: "ed-sup-side-title" }, t("지원 엔지니어 수신 요약", "Support Engineer Preview")),
          el("div", { className: "ed-const-list" }, [engPreviewEl]),
        ]),
        preflightCard,
        el("details", { className: "ed-session-insight" }, [
          el("summary", { className: "ed-session-insight-head" }, [
            el("span", { className: "ed-eyebrow" }, "2024-04-01 PUT"),
            el("span", { className: "ed-session-insight-title" }, t(`API 페이로드 (${draft.ticket_name})`, `API Payload (${draft.ticket_name})`)),
            el("span", { className: "ed-chev", "aria-hidden": "true" }),
          ]),
          el("div", { className: "ed-session-insight-body" }, [previewPre]),
        ]),
      ]);

      const cancelFooterBtn = el("button", { type: "button", className: "ed-agui-tool-btn" }, t("취소", "Cancel"));
      cancelFooterBtn.addEventListener("click", closeModal);
      const stickyFoot = el("div", { className: "ed-sup-sticky-foot" }, [
        srConfirmWrap,
        srResultEl,
        el("div", { className: "ed-sup-foot-bar" }, [
          el("div", { className: "ed-agui-tools" }, [pdfBtn, dlBtn, portalPipBtn, pipStatus].filter(Boolean)),
          el("div", { className: "ed-agui-tools" }, [
            cancelFooterBtn,
            createSrBtn,
          ]),
        ]),
      ]);

      const studioWrap = el("div", { className: "ed-sup-studio-shell" }, [
        stepNav,
        el("div", { className: "ed-sup-2col" }, [leftCol, rightCol]),
        stickyFoot,
      ]);
      studioWrap.classList.add("ed-case-reveal");
      bodyEl.replaceChildren(studioWrap);
    };

    /* Case-opening flow: opening -> ready | failed, failed -> opening (retry). A result that
       arrives after the dialog closed, or outside an allowed transition, is dropped. */
    const moveCaseState = (requested) => {
      const next = nextSupportCaseState(caseState, requested);
      if (next === null) return false;
      caseState = next;
      return true;
    };
    const failCase = (reason, status) => {
      if (closed || !moveCaseState("failed")) return;
      if (!bodyEl.contains(caseView.root)) bodyEl.replaceChildren(caseView.root);
      caseView.showFailed(reason, status);
    };
    const runInitialDraft = async () => {
      caseView.showOpening();
      const res = await requestDraft({ draftLang: isEn ? "en" : "ko", useLlm: true, severity: "minimal" });
      if (closed) return;
      const reason = classifyDraftFailure(res);
      if (reason !== null) {
        failCase(reason, res.status);
        return;
      }
      if (!moveCaseState("ready")) return;
      caseView.showReady(settleSupportCasePhases(res.data));
      await caseView.settle();
      if (closed || caseState !== "ready") return;
      try {
        renderDraftForm(res.data);
        caseView.dispose();
      } catch (err) {
        if (window.__fdaiReportDiag) window.__fdaiReportDiag("fdai-chat-engine", err);
        failCase("invalid", 0);
      }
    };
    const retryInitialDraft = () => {
      if (closed || !moveCaseState("opening")) return;
      caseView.focus();
      runInitialDraft();
    };
    runInitialDraft();
  }

  /* 5c. Session Insight & Inline Autonomous Tool Cards (Calm Slate, DOM API only, 0 accent rails). */
  /* What the answer rests on and how it was checked. Made from the recorded states, so that answers
     stored with older wording read the same. */
  function insightHeadline(insight, t, measured) {
    const mode = insight.epistemic_mode;
    // Without a record there is nothing that the answer was checked against.
    if (mode === "no_records" || mode === "ungrounded_general" || (measured === false && mode === "observed_fact" && insight.verification_status === "unverified"))
      return t("확인된 기록 없음", "No confirmed records");
    if (insight.verification_status === "partial_records") return t("일부 기록만 봄", "Only a part of the records was read");
    const basis = {
      observed_fact: t("기록으로 확인", "From the records"),
      verified_absence: t("해당 기록 없음을 확인", "No such record found"),
      ontology_inference: t("기록으로 추론", "Inferred from the records"),
      ontology_forecast: t("추세로 예측", "Forecast from the trend"),
      unmeasured_boundary: t("수집하지 않는 범위", "Not collected"),
    }[mode];
    const checked = {
      v_claim_passed: t("대조 통과", "checked"),
      verified: t("대조 통과", "checked"),
      v_claim_retried_passed: t("고쳐 쓴 뒤 대조 통과", "corrected, then checked"),
      fail_closed_verified_evidence: t("확인된 기록만 표시", "confirmed records only"),
      denied_read_only: t("변경은 실행하지 않음", "no change was made"),
      l0_meta_grounded: t("제품 안내 기준", "from the product guide"),
      l0_meta_grounded_ops_unavailable: t("제품 안내 기준, 기록 연결 안 됨", "from the product guide, records not connected"),
      order_prepared: t("양식만 준비함", "form prepared only"),
      records_shown: t("AI 답변 없이 기록만 표시", "records without an AI answer"),
    }[insight.verification_status] || t("대조하지 않음", "not checked");
    return [basis, checked].filter(Boolean).join(" · ");
  }

  function buildSessionInsightCard(insight, measured) {
    if (!insight || typeof insight !== "object") return null;
    const isEn = uiLocale() === "en";
    const t = (ko, en) => (isEn ? en : ko);
    const headline = insightHeadline(insight, t, measured);
    const findings = Array.isArray(insight.key_findings) ? insight.key_findings.map(publicText).filter(Boolean) : [];
    const tools = Array.isArray(insight.tools_executed) ? insight.tools_executed : [];
    const mem = insight.memory_status && typeof insight.memory_status === "object" ? insight.memory_status : null;
    const cov = publicText(insight.coverage_note);

    const bodyKids = [];
    if (findings.length) {
      bodyKids.push(
        el(
          "ul",
          { className: "ed-insight-list" },
          findings.map((f) => el("li", null, readableLookupScope(f)))
        )
      );
    }
    if (tools.length) {
      const toolList = el("div", { className: "ed-insight-tool-list" });
      tools.forEach((tItem) => {
        if (!tItem || typeof tItem !== "object") return;
        const copyQBtn = el("button", { type: "button", className: "ed-btn ed-btn-sm" }, t("쿼리 복사", "Copy query"));
        copyQBtn.addEventListener("click", async (ev) => {
          ev.stopPropagation();
          try {
            if (navigator.clipboard && tItem.query) {
              await navigator.clipboard.writeText(String(tItem.query));
              copyQBtn.textContent = t("복사됨", "Copied");
              window.setTimeout(() => { copyQBtn.textContent = t("쿼리 복사", "Copy query"); }, 1200);
            }
          } catch (_e) { if (window.__fdaiReportDiag) window.__fdaiReportDiag("fdai-chat-engine", _e); }
        });
        toolList.appendChild(
          el("details", { className: "ed-insight-tool" }, [
            el("summary", { className: "ed-insight-tool-head" }, [
              el("span", { className: "ed-insight-tool-title" }, publicText(tItem.title) || publicText(tItem.tool)),
              el("span", { className: "ed-insight-tool-meta" }, `${formatDurationMs(tItem.duration_ms)} · ${publicText(tItem.summary)}`),
              el("span", { className: "ed-chev", "aria-hidden": "true" }),
            ]),
            el("div", { className: "ed-insight-tool-body" }, [
              tItem.query ? el("pre", { className: "ed-insight-code" }, el("code", null, String(tItem.query))) : null,
              tItem.query ? el("div", { className: "ed-const-actions" }, [copyQBtn]) : null,
            ]),
          ])
        );
      });
      bodyKids.push(toolList);
    }
    if (mem) {
      const memLine = mem.merged
        ? t(`기억한 운영 정보에 추가했습니다 (v${mem.version})`, `Added to the remembered facts (v${mem.version})`)
        : t(`기억한 운영 정보를 함께 썼습니다 (v${mem.version})`, `Used the remembered facts (v${mem.version})`);
      bodyKids.push(el("p", { className: "ed-insight-note" }, memLine));
    }
    if (cov) {
      bodyKids.push(el("p", { className: "ed-insight-note" }, cov));
    }
    return el("details", { className: "ed-session-insight", "data-session-insight": "1" }, [
      el("summary", { className: "ed-session-insight-head" }, [
        createStateGlyph("done"),
        el("span", { className: "ed-eyebrow" }, t("답변 요약", "Answer summary")),
        el("span", { className: "ed-session-insight-title" }, headline),
        el("span", { className: "ed-chev", "aria-hidden": "true" }),
      ]),
      el("div", { className: "ed-session-insight-body" }, bodyKids),
    ]);
  }

