// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

/* @include: operations/scripts/05b-risk-screen.js */
    /* deferred via registerPanelRenderer("vulnerability-risk") (Wave 4 R040) */

    /* @include: operations/scripts/05c-baseline-screen.js */

    /* ---------------- 7. ALERT-QUALITY PROPOSAL FORM ---------------- */
    let aqViewMode = "core";
    let aqViewChosen = false;
    const AQ_AXIS_TEXT = {
      evaluation: [["알림을 보내는 조건", "When to send the alert"], ["예: 15분 동안 5회 이상", "Example: 5 or more in 15 minutes"]],
      routing: [["알림을 받을 곳", "Who receives the alert"], ["예: 당직 팀 채널", "Example: on-call team channel"]],
      suppression: [["알림을 멈출 시간", "When to pause the alert"], ["예: 02:00-04:00", "Example: 02:00-04:00"]],
    };
    function syncAqViewChips(coreCnt, sigCnt, measured) {
      opsPaintChips("data-aq-view", aqViewMode, AQ_VIEW_TEXT, Number.isFinite(coreCnt) ? { core: measured ? coreCnt : undefined, signals: sigCnt || 0, all: coreCnt + (sigCnt || 0) } : null);
    }
    document.querySelectorAll("[data-aq-view]").forEach((btn) => {
      btn.addEventListener("click", () => {
        aqViewMode = btn.getAttribute("data-aq-view") || "core";
        aqViewChosen = true;
        aqRulePage = 1;
        if (opsAlertQualityData) hydrateAlertQualityPanel(opsAlertQualityData);
        else syncAqViewChips();
      });
    });
    function updateAqPreview() {
      const rule = document.getElementById("aqRuleSelect")?.value || "";
      const axis = AQ_AXIS_TEXT[document.getElementById("aqAxisSelect")?.value] || AQ_AXIS_TEXT.evaluation;
      const input = document.getElementById("aqValueInput");
      const box = document.getElementById("aqPreviewBox");
      if (input) input.placeholder = opsTx(...axis[1]);
      box?.replaceChildren(...(rule
        ? [
          domEl("strong", { text: opsRuleText(rule) }),
          domEl("div", { text: `${opsTx(...axis[0])}: ${input?.value.trim() || opsTx("입력 전", "not entered yet")}` }),
        ]
        : [domEl("div", { className: "ops-muted", text: opsTx("표에서 '초안에 넣기'를 누르거나 규칙을 고르세요.", "Press \"Use in draft\" in the table, or choose a rule.") })]));
    }
    ["aqRuleSelect", "aqAxisSelect", "aqValueInput"].forEach((id) => {
      const el = document.getElementById(id);
      el?.addEventListener("input", updateAqPreview);
      el?.addEventListener("change", updateAqPreview);
    });
    document.getElementById("aqProposalForm")?.addEventListener("submit", (e) => {
      e.preventDefault();
      const ruleVal = (document.getElementById("aqRuleSelect")?.value || "").trim();
      const propVal = (document.getElementById("aqValueInput")?.value || "").trim();
      if (!ruleVal) {
        showToast(opsTx("바꿀 알림 규칙을 먼저 고르세요.", "Choose an alert rule first."));
        return;
      }
      if (!propVal) {
        showToast(opsTx("바꿀 값을 입력하세요.", "Enter the new value."));
        document.getElementById("aqValueInput")?.focus();
        return;
      }
      if (!document.getElementById("aqPrecheck")?.checked) {
        showToast(opsTx("초안임을 확인하는 칸을 선택하세요.", "Confirm that this is only a draft."));
        document.getElementById("aqPrecheck")?.focus();
        return;
      }
      const submitBtn = e.currentTarget?.querySelector('button[type="submit"]');
      const axis = opsTx(...(AQ_AXIS_TEXT[document.getElementById("aqAxisSelect")?.value] || AQ_AXIS_TEXT.evaluation)[0]);
      if (!openChatWithPrompt(opsTx(
        `'${opsRuleText(ruleVal)}' 규칙(${ruleVal})의 ${axis}을(를) '${propVal}'(으)로 바꾸는 초안을 모의 검증으로 검토해 줘. 실제 규칙을 변경하거나 큐에 등록하지 마.`,
        `Review a draft for the rule "${opsRuleText(ruleVal)}" (${ruleVal}) as a simulation. ${axis}: "${propVal}". Do not change the real rule and do not queue anything.`))) return;
      flashBtnFeedback(submitBtn, opsTx("초안 검토", "Draft sent"), 1800);
      showToast(opsTx("채팅에서 초안을 검토하세요. 실제 규칙은 바뀌지 않았습니다.", "Review the draft in the chat. The real rule did not change."));
    });

    /* @include: operations/scripts/05d-detection-screen.js */
    /* deferred via registerPanelRenderer("detection-readiness") (Wave 4 R040) */

    /* ---------------- 9. CONVERSATION-DELIVERY ---------------- */
    const DELIV_ROWS = [];
    let delivCh = "all";
    function syncDeliveryCounts() {
      const total = DELIV_ROWS.length;
      document.querySelectorAll("[data-deliv-ch]").forEach((btn) => {
        const ch = btn.getAttribute("data-deliv-ch") || "all";
        const cnt = ch === "all"
          ? total
          : DELIV_ROWS.filter((r) => String(r.ch || "").toLowerCase() === ch.toLowerCase()).length;
        btn.textContent = ch === "all" ? `전체 채널 (${cnt})` : `${ch} (${cnt})`;
        const on = ch.toLowerCase() === delivCh.toLowerCase();
        btn.classList.toggle("is-active", on);
        btn.setAttribute("aria-pressed", String(on));
      });
    }
    function renderDelivery() {
      syncDeliveryCounts();
      const tbody = document.getElementById("delivTableBody");
      if (!tbody) return;
      const rows = DELIV_ROWS.filter((r) => delivCh === "all" || String(r.ch || "").toLowerCase() === delivCh.toLowerCase());
      const sumEl = document.getElementById("delivFilterSummary");
      if (sumEl) {
        const chLabel = delivCh === "all" ? "전체 채널" : delivCh;
        sumEl.textContent = `표시 ${rows.length} / 전체 ${DELIV_ROWS.length}건 · 선택 채널: ${chLabel}`;
      }
      if (!rows.length) {
        const msg = !DELIV_ROWS.length
          ? "수집된 알림 전송 이력이 없습니다 (미측정 또는 0건)."
          : `선택한 채널(${delivCh})에 전송 이력이 없습니다.`;
        tbody.replaceChildren(
          domEl("tr", null, domEl("td", { attrs: { colspan: "6" }, style: "text-align:center;padding:18px;color:var(--cs-text-soft)", text: msg }))
        );
        return;
      }
      const frag = document.createDocumentFragment();
      rows.forEach((r) => {
        frag.appendChild(
          domEl(
            "tr",
            {
              style: "cursor:pointer",
              attrs: { "data-deliv-id": r.id },
              on: {
                click: () => {
                  clearDeepLinkNotFound("conversation-delivery");
                  openDetailDrawer(
                    `${r.ch} 채널 알림 전송 · ${r.status}`,
                    `전송 시각 ${r.time} · 채널 ${r.ch}`,
                    [
                      ["연계 항목", r.ref],
                      ["완료/지연", r.latency],
                    ],
                    `${r.ch} 채널 알림 전송 결과(${r.status})입니다.`,
                    {
                      itemId: r.id,
                      badgeText: r.status,
                      badgeTone: r.tone,
                      techFacts: [["전송 ID", r.id]],
                      footerLinks: [{ label: "대화 검색에서 보기 →", href: buildPanelItemUrl("conversation-search", r.rawConversationId || r.id) }],
                    }
                  );
                },
              },
            },
            domEl("td", { className: "ops-mono" }, domEl("strong", { text: r.id })),
            domEl("td", null, domEl("span", { className: "ops-muted", text: r.ch })),
            domEl("td", { text: r.ref }),
            domEl("td", null, mkStatusInline(r.tone, r.status, true)),
            domEl("td", { className: "ops-mono", text: r.latency }),
            domEl("td", { className: "ops-mono", text: r.time })
          )
        );
      });
      tbody.replaceChildren(frag);
    }
    let delivFilterSeq = 0;
    document.querySelectorAll("[data-deliv-ch]").forEach((b) => b.addEventListener("click", () => {
      delivCh = b.getAttribute("data-deliv-ch") || "all";
      delivFilterSeq += 1;
      renderDelivery();
      const sumEl = document.getElementById("delivFilterSummary");
      if (sumEl) sumEl.setAttribute("data-filter-seq", String(delivFilterSeq));
      const cnt = DELIV_ROWS.filter((r) => delivCh === "all" || String(r.ch || "").toLowerCase() === delivCh.toLowerCase()).length;
      showToast(delivCh === "all" ? `전체 채널의 전송 이력 ${cnt}건을 표시합니다.` : `${delivCh} 채널의 전송 이력 ${cnt}건을 표시합니다.`);
    }));
    /* deferred via registerPanelRenderer("conversation-delivery") (Wave 4 R040) */

    /* ---------------- 11. AUTOMATION-BLUEPRINTS ---------------- */
    const BLUEPRINTS = [];
    function renderBlueprints() {
      const grid = document.getElementById("bpCardGrid");
      if (!grid) return;
      const q = (document.getElementById("bpSearchInput")?.value || "").trim().toLowerCase();
      const st = document.getElementById("bpStateFilter")?.value || "all";
      const rows = BLUEPRINTS.filter((b) => (st === "all" || b.state === st) && (!q || `${b.id} ${b.title} ${b.scope} ${b.tools}`.toLowerCase().includes(q)));
      if (!rows.length) {
        const msg = !BLUEPRINTS.length
          ? "수집된 자동화 템플릿이 없습니다 (미측정 또는 0건)."
          : "조건에 일치하는 자동화 템플릿이 없습니다.";
        grid.replaceChildren(domEl("div", { className: "ops-wb-empty", style: "grid-column:1/-1", text: msg }));
        return;
      }
      const frag = document.createDocumentFragment();
      rows.forEach((bp) => {
        frag.appendChild(
          domEl(
            "article",
            { className: "surface-card", attrs: { "data-bp-id": bp.id } },
            domEl("div", { className: "ops-tile-head" }, domEl("span", { className: "ops-muted", text: bp.mode }), mkBadge(bp.tone, bp.stateLabel, true)),
            domEl("strong", { style: "font-size:14px", text: bp.title }),
            mkKv("적용 범위", bp.scope, { mono: true }),
            mkKv("격리 프로필", bp.iso, { mono: true }),
            mkKv("허용 도구", bp.tools, { mono: true }),
            mkKv("추정 비용 · 모드", `${bp.cost} · ${bp.mode}`),
            domEl("button", {
              type: "button",
              className: "cs-btn cs-btn-sm",
              attrs: { "data-action-surface": "sidebar" },
              text: "상세 · 격리 정책 확인",
              on: {
                click: () => {
                  clearDeepLinkNotFound("automation-blueprints");
                  openDetailDrawer(
                    bp.title,
                    `상태: ${bp.stateLabel} · ${bp.mode}`,
                    [["적용 범위", bp.scope], ["격리 프로필", bp.iso], ["허용 도구", bp.tools], ["추정 비용", bp.cost]],
                    "자동화 템플릿 후보의 격리 프로필과 허용 도구 경계입니다. 신규 템플릿은 기본 관찰 전용 (Shadow) 모드로 시작합니다.",
                    {
                      itemId: bp.id,
                      badgeText: bp.stateLabel,
                      badgeTone: bp.tone,
                      techFacts: [["템플릿 ID", bp.id]],
                      footerLinks: [{ label: "실제 적용 조건 확인 →", href: buildPanelItemUrl("promotion-gates", bp.id) }],
                    }
                  );
                },
              },
            })
          )
        );
      });
      grid.replaceChildren(frag);
    }
    document.getElementById("bpSearchInput")?.addEventListener("input", opsDebounce(() => renderBlueprints(), 220));
    document.getElementById("bpStateFilter")?.addEventListener("change", renderBlueprints);
    /* deferred via registerPanelRenderer("automation-blueprints") (Wave 4 R040) */
