// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

    /* ---------------- 15. SCHEDULED-CONTINUATIONS ---------------- */
    const CONTINUATIONS = [];
    let contState = "all";
    function syncContinuationCounts() {
      const total = CONTINUATIONS.length;
      const activeCnt = CONTINUATIONS.filter((c) => c.state === "active").length;
      const expiredCnt = CONTINUATIONS.filter((c) => c.state !== "active").length;
      const labels = {
        all: `전체 (${total})`,
        active: `예약 활성 (${activeCnt})`,
        expired: `만료 회수 (${expiredCnt})`,
      };
      document.querySelectorAll("[data-cont-state]").forEach((btn) => {
        const k = btn.getAttribute("data-cont-state") || "all";
        if (labels[k]) btn.textContent = labels[k];
        const on = k === contState;
        btn.classList.toggle("is-active", on);
        btn.setAttribute("aria-pressed", String(on));
      });
    }
    function renderContinuations() {
      syncContinuationCounts();
      const tbody = document.getElementById("contTableBody");
      if (!tbody) return;
      const rows = CONTINUATIONS.filter((c) => contState === "all" || c.state === contState);
      const sumEl = document.getElementById("contFilterSummary");
      if (sumEl) {
        const stLbl = contState === "all" ? "전체" : (contState === "active" ? "예약 활성" : "만료 회수");
        sumEl.textContent = `표시 ${rows.length} / 전체 ${CONTINUATIONS.length}건 · 상태 필터: ${stLbl} (만료 시 자동 회수)`;
      }
      if (!rows.length) {
        const msg = !CONTINUATIONS.length
          ? "수집된 예약 후속 점검 항목이 없습니다 (0건)."
          : "선택한 상태의 예약 후속 점검 항목이 없습니다.";
        tbody.replaceChildren(
          domEl("tr", null, domEl("td", { attrs: { colspan: "6" }, style: "text-align:center;padding:18px;color:var(--cs-text-soft)", text: msg }))
        );
        return;
      }
      const frag = document.createDocumentFragment();
      rows.forEach((c) => {
        frag.appendChild(
          domEl(
            "tr",
            { attrs: { "data-cont-id": c.id } },
            domEl("td", null, domEl("div", { className: "cell-strong", text: c.humanTask || c.task }), domEl("div", { className: "ops-muted ops-mono", text: c.id })),
            domEl("td", { text: c.scope }),
            domEl("td", null, mkBadge(c.tone, c.label, true)),
            domEl("td", { className: "ops-mono", text: c.exp }),
            domEl("td", { className: "ops-mono", text: c.digest, attrs: { title: c.rawDigest || c.digest } }),
            domEl("td", null, domEl("button", {
              type: "button",
              className: "cs-btn cs-btn-sm",
              attrs: { "data-action-surface": "sidebar" },
              text: "상세",
              on: {
                click: () => {
                  clearDeepLinkNotFound("scheduled-continuations");
                  openDetailDrawer(
                    c.humanTask || c.task,
                    `상태: ${c.label} · 만료 예정: ${c.exp}`,
                    [["관측 범위 · 원점", c.scope], ["예약 상태", c.label], ["만료 예정", c.exp], ["만료 정책", "만료 시각 경과 시 자동 회수"]],
                    "승인된 조치의 효과가 유지되는지 독립 관측으로 재검증하는 예약 후속 점검 앵커입니다.",
                    {
                      itemId: c.id,
                      badgeText: c.label,
                      badgeTone: c.tone,
                      techFacts: [["앵커 ID", c.id], ...(c.taskId ? [["작업 ID", c.taskId]] : [])].slice(0, 2),
                      footerLinks: [{ label: "관련 운영 이력 검색 →", href: buildAuditSearchUrl(c.taskId || c.id) }],
                    }
                  );
                },
              },
            }))
          )
        );
      });
      tbody.replaceChildren(frag);
    }
    let contFilterSeq = 0;
    document.querySelectorAll("[data-cont-state]").forEach((b) => b.addEventListener("click", () => {
      contState = b.getAttribute("data-cont-state") || "all";
      contFilterSeq += 1;
      renderContinuations();
      const sumEl = document.getElementById("contFilterSummary");
      if (sumEl) sumEl.setAttribute("data-filter-seq", String(contFilterSeq));
      const cnt = CONTINUATIONS.filter((c) => contState === "all" || c.state === contState).length;
      showToast(`${b.textContent || contState} ${cnt}건을 표시합니다.`);
    }));
    /* deferred via registerPanelRenderer("scheduled-continuations") (Wave 4 R040) */

    /* ---------------- 16. PROVISION (3 PATHS + 3 EVIDENCE TABS) ---------------- */
    const PROV_PATHS = {
      hub: { title: "Hub 서명 이미지 · 7단계 배포 재생 현황", desc: "hub.msfdai.com 공개키 신뢰 및 다이제스트 고정 이미지로 배포합니다. 실패 시 임의로 소스 빌드로 우회하지 않습니다." },
      source: { title: "로컬 소스 빌드 (--source) · 7단계 배포 현황", desc: "로컬 체크아웃에서 Hub 없이 직접 컨테이너를 빌드합니다. 기본 30일 Trial이며 업스트림 서명 키 선택 시 전체 권한이 활성화됩니다." },
      offline: { title: "서명 오프라인 패키지 · 7단계 배포 현황", desc: "폐쇄망 내부 저장소로 반입한 서명 패키지의 체크섬 검증 후 배포합니다." },
    };
    const PROV_TAB_ROWS = { stages: null, readiness: null, resources: null };
    let provTab = "stages";
    let provStageStep = 0;
    function renderProvisionTab() {
      const el = document.getElementById("provTabBody");
      const statusEl = document.getElementById("provStageStatus");
      if (!el) return;
      const customRows = Array.isArray(PROV_TAB_ROWS[provTab])
        ? PROV_TAB_ROWS[provTab]
        : (null);
      if (Array.isArray(customRows)) {
        if (!customRows.length) {
          el.replaceChildren(mkEmptyBox("수집된 배포 근거 없음 (미측정)", "PostgreSQL에서 해당 배포 근거 항목이 아직 수집되지 않았습니다."));
        } else {
          const frag = document.createDocumentFragment();
          if (provTab === "stages" && customRows.length > 0) {
            const doneCnt = customRows.filter((r) => r.tone === "live").length;
            const pct = Math.round((doneCnt / customRows.length) * 100);
            frag.appendChild(
              domEl(
                "div",
                { className: "ops-prov-progress" },
                domEl(
                  "div",
                  { className: "ops-prov-progress-head" },
                  domEl("span", { text: `배포 파이프라인 진행률 (${doneCnt} / ${customRows.length}단계 확인)` }),
                  domEl("strong", { className: "ops-mono", text: `${pct}%` })
                ),
                domEl("div", { className: "ops-meter-track" }, domEl("div", { className: "ops-meter-fill", style: `width:${pct}%` }))
              )
            );
          }
          customRows.forEach((r, idx) => {
            const rowId = r.id || `${provTab}-${idx + 1}`;
            if (r.detail) {
              const st = safeTone(r.tone || "neutral");
              const sym = st === "live" ? "✓" : st === "sre" ? "●" : st === "sec" ? "×" : "○";
              const copyEl = domEl(
                "div",
                { className: "ops-prov-stage-copy" },
                domEl("strong", { text: `${sym} ${r.label}` }),
                domEl("span", { text: r.detail })
              );
              frag.appendChild(
                domEl(
                  "div",
                  {
                    className: "ops-prov-stage-row",
                    attrs: {
                      role: "button",
                      tabindex: "0",
                      "data-prov-row-id": rowId,
                      "data-ut-title": r.label,
                      "data-ut-val": `${sym} ${r.badge || "대기"}`,
                      "data-ut-meta": r.detail,
                      "data-ut-tone": st,
                    },
                    on: {
                      click: () => {
                        provStageStep = idx;
                        clearDeepLinkNotFound("provision");
                        reflectSelectedItemUrl(rowId);
                        renderProvisionTab();
                      },
                      keydown: (e) => {
                        if (e.key === "Enter" || e.key === " ") {
                          e.preventDefault();
                          e.currentTarget.click();
                        }
                      },
                    },
                  },
                  copyEl,
                  mkStatusInline(st, r.badge || "-", true)
                )
              );
              return;
            }
            const left = r.icon
              ? domEl("span", { className: "ops-inline-flex" }, mkIcon(r.icon, "ops-ico-sm"), domEl("span", { className: r.mono ? "ops-mono" : "", text: r.label }))
              : domEl("span", { className: r.mono ? "ops-mono" : "", text: r.label });
            frag.appendChild(domEl("div", {
              className: "insp-kv",
              style: "cursor:pointer",
              attrs: { "data-prov-row-id": rowId },
              on: {
                click: () => {
                  clearDeepLinkNotFound("provision");
                  reflectSelectedItemUrl(rowId);
                },
              },
            }, left, mkStatusInline(r.tone || "neutral", r.badge || "-", true)));
          });
          el.replaceChildren(frag);
        }
      } else {
        el.replaceChildren(mkEmptyBox("수집된 배포 근거 없음 (미측정)", "해당 배포 근거 탭에 기록된 항목이 없습니다."));
      }
      const rows = Array.from(el.querySelectorAll(".ops-prov-stage-row, .insp-kv"));
      const total = rows.length;
      if (provTab === "stages" && total > 0) {
        const idx = provStageStep % total;
        rows.forEach((row, i) => {
          row.style.background = i === idx ? "var(--cs-bg)" : "";
          row.style.borderRadius = i === idx ? "var(--cs-radius-sm)" : "";
          row.setAttribute("data-stage-focused", String(i === idx));
        });
        el.setAttribute("data-active-step", String(idx + 1));
        if (statusEl) {
          statusEl.className = "cs-badge tone-live";
          statusEl.replaceChildren(domEl("span", { className: "cs-dot" }), document.createTextNode(`단계 ${idx + 1} / ${total}`));
        }
      } else if (statusEl) {
        const tabName = provTab === "stages"
          ? "단계 근거 미측정"
          : provTab === "readiness"
            ? (total > 0 ? `준비 프로브 ${total}건` : "준비 프로브 미측정")
            : (total > 0 ? `스냅샷/리소스 ${total}건` : "생성 리소스 미측정");
        statusEl.className = `cs-badge tone-${total > 0 ? "live" : "neutral"}`;
        statusEl.replaceChildren(domEl("span", { className: "cs-dot" }), document.createTextNode(tabName));
      }
    }
    document.querySelectorAll("[data-prov-path]").forEach((b) => b.addEventListener("click", () => {
      const k = b.getAttribute("data-prov-path") || "hub";
      document.querySelectorAll("[data-prov-path]").forEach((x) => { const on = x === b; x.classList.toggle("is-selected", on); x.setAttribute("aria-checked", String(on)); });
      const meta = PROV_PATHS[k];
      if (meta) {
        const t = document.getElementById("provPathTitle");
        const d = document.getElementById("provPathDesc");
        if (t) t.textContent = meta.title;
        if (d) d.textContent = meta.desc;
      }
      showToast(`배포 경로 선택: ${meta ? meta.title : k}`);
    }));
    document.querySelectorAll("[data-prov-tab]").forEach((b) => b.addEventListener("click", () => {
      const nextTab = b.getAttribute("data-prov-tab") || "stages";
      if (nextTab === "stages" && provTab === "stages") {
        provStageStep += 1;
      } else {
        provTab = nextTab;
        if (nextTab === "stages") provStageStep = 0;
      }
      document.querySelectorAll("[data-prov-tab]").forEach((x) => { const on = x === b; x.classList.toggle("is-active", on); x.setAttribute("aria-selected", String(on)); });
      renderProvisionTab();
      const statusTxt = document.getElementById("provStageStatus")?.textContent || nextTab;
      showToast(`배포 근거 전환: ${statusTxt}`);
    }));
    /* deferred via registerPanelRenderer("provision") (Wave 4 R040) */

    /* ---------------- 17. ONBOARDING INTERACTIVE CHECKLIST ---------------- */
    const ONB_ITEMS = [];
    function renderOnboarding() {
      const box = document.getElementById("onbChecklist");
      if (!box) return;
      const doneCnt = ONB_ITEMS.filter((i) => i.done).length;
      const hasItems = ONB_ITEMS.length > 0;
      const pct = hasItems ? Math.round((doneCnt / ONB_ITEMS.length) * 100) : 0;
      const fill = document.getElementById("onbProgressFill");
      const track = document.getElementById("onbProgressTrack");
      const badge = document.getElementById("onbStatusBadge");
      const pTxt = document.getElementById("onbPercentText");
      if (fill) fill.style.width = `${pct}%`;
      if (track) track.setAttribute("aria-valuenow", String(pct));
      if (pTxt) pTxt.textContent = hasItems ? `${pct}% (${doneCnt} / ${ONB_ITEMS.length})` : "미측정";
      if (badge) {
        const tone = !hasItems ? "neutral" : (doneCnt === ONB_ITEMS.length ? "live" : "sre");
        const txt = !hasItems ? "미측정 · 수집 대기" : `${doneCnt === ONB_ITEMS.length ? "준비 완료" : "보완 필요"} · ${doneCnt} / ${ONB_ITEMS.length} 완료`;
        badge.className = `cs-badge tone-${tone}`;
        badge.replaceChildren(domEl("span", { className: "cs-dot" }), document.createTextNode(txt));
      }
      if (!hasItems) {
        box.replaceChildren(mkEmptyBox("초기 설정 상태 없음 (미측정)", "초기 설정 원장 데이터가 아직 수집되지 않았습니다."));
        return;
      }
      const frag = document.createDocumentFragment();
      ONB_ITEMS.forEach((it) => {
        const cb = domEl("input", {
          type: "checkbox",
          attrs: { "data-onb-id": it.id },
          on: { change: () => { it.done = cb.checked; renderOnboarding(); } },
        });
        cb.checked = Boolean(it.done);
        const actions = [mkStatusInline(it.done ? "live" : "sre", it.done ? "완료" : "보완 필요", true)];
        if (it.link === "iam") {
          actions.push(domEl("a", { className: "cs-btn cs-btn-sm", href: "/settings/iam", text: "IAM 요청 →" }));
        } else if (it.link === "provision") {
          actions.push(domEl("button", {
            type: "button",
            className: "cs-btn cs-btn-sm",
            text: "배포 관리 →",
            on: { click: () => { location.href = "/settings/provision"; } },
          }));
        }
        frag.appendChild(
          domEl(
            "div",
            {
              className: "ops-check-row",
              attrs: { "data-onb-row": it.id },
              on: {
                click: (ev) => {
                  if (ev.target instanceof Element && ev.target.closest("a, button, input")) return;
                  clearDeepLinkNotFound("onboarding");
                  reflectSelectedItemUrl(it.id);
                },
              },
            },
            domEl("label", { className: "ops-check-label" }, cb, domEl("div", null, domEl("strong", { text: it.title }), domEl("div", { className: "ops-muted", text: it.detail }))),
            domEl("div", { className: "toolbar-inline" }, ...actions)
          )
        );
      });
      box.replaceChildren(frag);
    }
    /* deferred via registerPanelRenderer("onboarding") (Wave 4 R040) */

    /* ---------------- 18. PURE-RUST V1 LIVE API, DB HYDRATION & SSE BRIDGE ---------------- */
    const PANEL_API_MAP = {
      live: "/api/v1/operations/live",
      gpu: "/api/v1/operations/gpu",
      incidents: "/api/v1/operations/incidents",
      "code-security": "/api/v1/operations/security",
      "vulnerability-risk": "/api/v1/operations/security",
      "configuration-baselines": "/api/v1/operations/baselines",
      "hil-queue": "/api/v1/operations/hil-queue",
      "alert-quality": "/api/v1/operations/alert-quality",
      "detection-readiness": "/api/v1/operations/detection-readiness",
      "workflow-apps": "/api/v1/operations/workflow-apps",
      processes: "/api/v1/operations/processes",
      "scheduler-runs": "/api/v1/operations/scheduler-runs",
      "background-tasks": "/api/v1/operations/background-tasks",
      "change-requests": "/api/v1/changes/requests",
      "change-calendar": "/api/v1/changes/calendar",
    };

    let liveEventSource = null;
    let sseErrorCount = 0;

    /* The shared page code writes the names of the subscriptions into the filter. Drawing the filter again keeps them. */
    const opsSubNames = new Map();
    function opsKeepSubNames(select) {
      for (const o of select?.options || []) {
        if (o.value && !/[0-9a-f]{8}(?:-[0-9a-f]{4}|…)/i.test(o.text)) opsSubNames.set(o.value.toLowerCase(), o.text);
      }
    }
    {
      // The names can arrive after the form for a new incident was filled.
      const filter = document.getElementById("opsSubFilter");
      if (filter) new MutationObserver(() => {
        opsKeepSubNames(filter);
        for (const o of document.getElementById("incNewSub")?.options || []) {
          const text = opsNamedOption({ value: o.value, label: o.text }, false).label;
          if (text !== o.text) o.text = text;
        }
      }).observe(filter, { childList: true });
    }
    function opsNamedOption({ value, label, title }, withPrefix) {
      const name = opsSubNames.get(String(value).toLowerCase());
      if (!name) return { value, label, title };
      return { value, label: withPrefix ? name : name.replace(/^(?:구독|Subscription): /, ""), title };
    }

    function syncLiveScopeSelects(effectiveScope) {
      const entries = effectiveScope?.monitoring?.entries;
      const subs = Array.isArray(entries)
        ? entries.map((e) => String(e.subscription || e.address || "").trim()).filter(Boolean)
        : [];
      const uniqueSubs = Array.from(new Set(subs));
      if (uniqueSubs.length) liveKnownSubs = uniqueSubs;
      const effectiveSubs = uniqueSubs.length ? uniqueSubs : liveKnownSubs;
      const fmtSubOpt = (s, withPrefix) => {
        const shortLbl = window.fdaiV1Humanize && typeof window.fdaiV1Humanize.shortSubscription === "function"
          ? window.fdaiV1Humanize.shortSubscription(s)
          : s;
        const label = withPrefix ? (/^구독\b/.test(shortLbl) ? shortLbl : `구독: ${shortLbl}`) : shortLbl;
        return opsNamedOption({ value: s, label, title: s }, withPrefix);
      };
      opsKeepSubNames(document.getElementById("opsSubFilter"));
      const incSel = document.getElementById("incNewSub");
      if (incSel) {
        setSelectOptions(
          incSel,
          effectiveSubs.map((s) => fmtSubOpt(s, false)),
          "연결된 구독 없음 (미등록)"
        );
      }
      const opsSel = document.getElementById("opsSubFilter");
      if (opsSel) {
        const prev = opsSel.value || "all";
        const opts = effectiveSubs.length
          ? [{ value: "all", label: opsSubNames.get("all") && effectiveSubs.every((x) => opsSubNames.has(x.toLowerCase())) ? opsSubNames.get("all") : `구독: 전체 (${effectiveSubs.length})` }, ...effectiveSubs.map((s) => fmtSubOpt(s, true))]
          : [{ value: "all", label: "구독: 연결된 구독 없음 (미등록)" }];
        setSelectOptions(opsSel, opts);
        if (opts.some((o) => o.value === prev)) opsSel.value = prev;
        else { opsSel.value = "all"; currentSub = "all"; }
      }
    }

    function bindAqPickButtons(container) {
      if (!container) return;
      container.querySelectorAll("[data-aq-pick]").forEach((btn) => {
        btn.addEventListener("click", () => {
          const [rule, axis, val] = (btn.getAttribute("data-aq-pick") || "").split("|");
          const rEl = document.getElementById("aqRuleSelect");
          const aEl = document.getElementById("aqAxisSelect");
          const vEl = document.getElementById("aqValueInput");
          if (rEl && rule) rEl.value = rule;
          if (aEl && axis) aEl.value = axis;
          if (vEl && val) vEl.value = val;
          updateAqPreview();
          showToast(opsTx(`초안에 '${opsRuleText(rule)}' 규칙을 넣었습니다.`, `The rule "${opsRuleText(rule)}" is in the draft.`));
          document.getElementById("aqDraftCard")?.scrollIntoView({ block: "nearest", behavior: "smooth" });
        });
      });
    }

    const OPS_LOADING_REASON = "실측 데이터 조회 중...";
    function clearPanelForLive(panelId, reasonMsg) {
      const msg = reasonMsg || opsTx("아직 모은 데이터가 없습니다.", "Nothing has been collected yet.");
      switch (panelId) {
        case "live": {
          updateGuestLogReview(null, null);
          replaceArray(LIVE_TILES, []);
          lastLiveSseRxAt = 0;
          liveSources = [];
          liveEmptyText = msg;
          liveHeatmapState = { isLive: true, weekBuckets: [], dayBuckets: [] };
          renderLiveBoard();
          break;
        }
        case "gpu":
        case "workflow-apps":
        case "processes":
        case "scheduler-runs":
        case "background-tasks":
          clearTaskScreen(panelId, reasonMsg);
          break;
        case "incidents": {
          replaceArray(INCIDENTS, []);
          selectedIncId = "";
          // Waiting for the first answer is not a failure.
          incUnreadReason = reasonMsg === OPS_LOADING_REASON ? "" : msg || "unread";
          renderIncidents();
          break;
        }
        case "hil-queue": {
          hilTotalCountFromDb = null;
          replaceArray(HIL_ITEMS, []);
          selectedHilId = "";
          hilWaiting = null;
          // Waiting for the first answer is not a failure.
          hilUnreadReason = reasonMsg === OPS_LOADING_REASON ? "" : msg || "unread";
          renderHilQueue();
          break;
        }
        case "code-security":
        case "vulnerability-risk": {
          replaceArray(CS_ISSUES, []);
          CS_ENTERPRISE_STATE = null;
          csUnreadReason = reasonMsg === OPS_LOADING_REASON ? "" : msg;
          renderCodeSecurity();
          renderCsEntTab();
          VR_BACKEND_SUMMARY = null;
          replaceArray(VR_ITEMS, []);
          selectedVrId = "";
          vrUnreadReason = reasonMsg === OPS_LOADING_REASON ? "" : msg;
          renderVulnRisk();
          break;
        }
        case "configuration-baselines": {
          baselineCoverageFromDb = null;
          replaceArray(BASELINES, []);
          selectedBlId = "";
          blUnreadReason = reasonMsg === OPS_LOADING_REASON ? "" : msg;
          renderBaselines();
          break;
        }
        case "alert-quality": {
          aqUnreadReason = reasonMsg === OPS_LOADING_REASON ? "" : msg;
          opsAlertQualityData = null;
          opsAlertQualityRows = [];
          replaceArray(AQ_ALERTS, []);
          hydrateAlertQualityPanel(null);
          break;
        }
        case "detection-readiness": {
          detUnreadReason = reasonMsg === OPS_LOADING_REASON ? "" : msg;
          replaceArray(DET_ROWS, []);
          renderDetectionMatrix();
          break;
        }
        case "conversation-delivery": {
          replaceArray(DELIV_ROWS, []);
          const ratioEl = document.getElementById("delivRatioBars");
          if (ratioEl) ratioEl.replaceChildren(mkEmptyBox("채널별 전송 비율 미측정", msg));
          const brkEl = document.getElementById("delivBreakersBody");
          if (brkEl) brkEl.replaceChildren(mkEmptyBox("서킷 브레이커 상태 미측정", msg));
          renderDelivery();
          break;
        }
        case "automation-blueprints": {
          replaceArray(BLUEPRINTS, []);
          const sel = document.getElementById("bpStateFilter");
          if (sel && sel.options.length >= 3) {
            sel.options[0].textContent = "상태: 전체 (0)";
            sel.options[1].textContent = "실제 적용 전환 완료 (0)";
            sel.options[2].textContent = "초안 · 관찰 전용 (0)";
          }
          renderBlueprints();
          break;
        }
        case "scheduled-continuations": {
          replaceArray(CONTINUATIONS, []);
          renderContinuations();
          break;
        }
        case "provision": {
          provStageStep = 0;
          PROV_TAB_ROWS.stages = [];
          PROV_TAB_ROWS.readiness = [];
          PROV_TAB_ROWS.resources = [];
          const covEl = document.getElementById("provCoverageItems");
          if (covEl) {
            covEl.replaceChildren(
              mkBadge("neutral", `배포 상태: ${msg}`, true),
              domEl("span", { className: "ops-coverage-item" }, "최근 실행 ", domEl("strong", { className: "ops-mono", text: "-" })),
              domEl("span", { className: "ops-coverage-item" }, "준비 프로브 ", domEl("strong", { text: "미측정" }))
            );
          }
          const hubBadge = document.getElementById("provHubCardBadge");
          if (hubBadge) {
            hubBadge.className = "cs-badge tone-neutral";
            hubBadge.replaceChildren(domEl("span", { className: "cs-dot" }), document.createTextNode("기본 배포 경로 · 실측 참조"));
          }
          const pTrack = document.getElementById("provProgressTrack");
          const pFill = document.getElementById("provProgressFill");
          if (pTrack) pTrack.setAttribute("aria-valuenow", "0");
          if (pFill) pFill.style.width = "0%";
          const sumEl = document.getElementById("provSummaryPane");
          if (sumEl) {
            sumEl.replaceChildren(
              domEl("div", { className: "card-head" }, domEl("h3", { className: "card-title", text: "배포 요약 · 준비 상태" })),
              mkEmptyBox("배포 근거 미측정", msg)
            );
          }
          renderProvisionTab();
          break;
        }
        case "onboarding": {
          replaceArray(ONB_ITEMS, []);
          const presEl = document.getElementById("onbPresentRes");
          if (presEl) presEl.textContent = "미측정";
          const missResEl = document.getElementById("onbMissingRes");
          if (missResEl) missResEl.textContent = "미측정";
          const missRoleEl = document.getElementById("onbMissingRole");
          if (missRoleEl) missRoleEl.textContent = "미측정";
          const probeDesc = document.getElementById("onbProbeModeDesc");
          if (probeDesc) probeDesc.textContent = "프로브 모드: 미측정";
          const tupleCard = document.getElementById("onbMissingTupleCard");
          if (tupleCard) tupleCard.replaceChildren(mkEmptyBox("RBAC · 유효 범위 미측정", msg));
          renderOnboarding();
          break;
        }
        default:
          break;
      }
    }

    function resetInteractiveModeState() {
      Object.keys(hilDecisions).forEach((k) => delete hilDecisions[k]);
      currentSub = "all";
      liveBoard.kind = "all";
      incFilter = "all";
      incQuery = "";
      window._opsIncInterveneOpen = false;
      if (incCreateModal) incCreateModal.hidden = true;
      if (incCreateOfflineNotice) incCreateOfflineNotice.hidden = true;
      hilFilter = "all";
      hilQuery = "";
      hilKind = "all";
      hilPage = 1;
      window._opsLiveTilesExpanded = false;
      csSev = csLang = csRepo = csExp = "all";
      csFocus = "";
      csQuery = "";
      csPage = 1;
      vrTier = "all";
      vrExp = "all";
      vrConf = "all";
      vrQuery = "";
      vrPage = 1;
      blFilter = "all";
      blPage = 1;
      aqViewMode = "core";
      aqState = "open";
      aqAlertPage = 1;
      aqRulePage = 1;
      syncAqViewChips();
      delivCh = "all";
      Object.values(TASK_SCREENS).forEach((s) => { s.chip = "all"; s.query = ""; s.page = 1; });
      contState = "all";
      ["incSearchInput", "hilSearchInput", "csSearchInput", "vrSearchInput", "wfSearchInput", "procSearchInput", "bgSearchInput", "bpSearchInput"].forEach((id) => {
        const inp = document.getElementById(id);
        if (inp) inp.value = "";
      });
      ["incSearchClear", "hilSearchClear", "csSearchClear", "vrSearchClear"].forEach((id) => {
        const clr = document.getElementById(id);
        if (clr) clr.hidden = true;
      });
    }

    function clearAllPanelsForLive(reasonMsg) {
      hydratedPanels.clear();
      resetInteractiveModeState();
      setHubBadge("hubBadgeIncidents", "-", "장애 대응 실측 조회 중");
      setHubBadge("hubBadgeSecurity", "-", "취약점 · 노출 위험 실측 조회 중");
      setHubBadge("hubBadgeHilQueue", "-", "승인 요청 실측 조회 중");
      const fmtSubShort = (s, withPrefix) => {
        const shortLbl = window.fdaiV1Humanize && typeof window.fdaiV1Humanize.shortSubscription === "function"
          ? window.fdaiV1Humanize.shortSubscription(s)
          : s;
        const label = withPrefix ? (/^구독\b/.test(shortLbl) ? shortLbl : `구독: ${shortLbl}`) : shortLbl;
        return opsNamedOption({ value: s, label, title: s }, withPrefix);
      };
      const opsSel = document.getElementById("opsSubFilter");
      opsKeepSubNames(opsSel);
      if (opsSel) {
        const opts = liveKnownSubs.length
          ? [{ value: "all", label: `구독: 전체 (${liveKnownSubs.length})` }, ...liveKnownSubs.map((s) => fmtSubShort(s, true))]
          : [{ value: "all", label: "구독: 연결 구독 확인 중" }];
        setSelectOptions(opsSel, opts);
        opsSel.value = "all";
      }
      const incSel = document.getElementById("incNewSub");
      if (incSel) {
        setSelectOptions(
          incSel,
          liveKnownSubs.map((s) => fmtSubShort(s, false)),
          "연결된 구독 없음 (미등록)"
        );
      }
      renderLiveConnection();
      [
        "live", "gpu", "incidents", "hil-queue", "code-security",
        "vulnerability-risk", "configuration-baselines", "alert-quality",
        "detection-readiness", "conversation-delivery", "workflow-apps",
        "automation-blueprints", "processes", "scheduler-runs", "background-tasks",
        "scheduled-continuations", "provision", "onboarding",
      ].forEach((pid) => clearPanelForLive(pid, reasonMsg || opsTx("아직 모은 데이터가 없습니다.", "Nothing has been collected yet.")));
    }

