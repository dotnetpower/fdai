    function renderHandoverChecklist() {
      const liveMode = isLiveModeNow();
      const measured = !liveMode || hoState.measured;
      const targetSel = document.getElementById("hoTargetSelect");
      if (targetSel) {
        const optFrag = document.createDocumentFragment();
        AGENTS.forEach((a) => {
          const opt = document.createElement("option");
          opt.value = a.name;
          const primLabel = (!liveMode || a.stewardMeasured)
            ? (a.name === "Loki" || a.isAutonomousOnly ? "자율 예외" : (isPrimaryUnassignedAgent(a) ? "미배정" : a.primary))
            : "미측정";
          opt.textContent = `${a.name} · ${a.shortRole} (${primLabel})`;
          optFrag.appendChild(opt);
        });
        targetSel.replaceChildren(optFrag);
        targetSel.value = hoState.target;
      }

      // Practical summary box: core domain, authority tier, 7d live audit activity, steward/escalation, and recent issues
      const summaryBox = document.getElementById("hoAgentSummaryBox");
      if (summaryBox) {
        const ta = AGENT_MAP[hoState.target];
        const sumFrag = document.createDocumentFragment();
        if (ta) {
          if (liveMode && !Array.isArray(ta.liveRecentItems) && typeof fetchAgentRecentEvents === "function") {
            fetchAgentRecentEvents(ta.name);
          }
          const isLoki = ta.name === "Loki" || Boolean(ta.isAutonomousOnly);
          const primMissing = !isLoki && (!ta.primary || Boolean(ta.isPlaceholderSteward) || String(ta.primary).startsWith("미지정") || ta.primary === "미측정");
          const bkpMissing = !isLoki && (!ta.backup || ta.backup === "미지정" || ta.backup === "미측정");
          const auth = typeof getAgentAuthoritySummary === "function"
            ? getAgentAuthoritySummary(ta)
            : { label: ta.authority || "읽기 전용", tone: "live", desc: ta.separation || "" };
          const ownsKoList = Array.isArray(ta.owns) && ta.owns.length > 0
            ? ta.owns.map((o) => H.objectType(o)).join(" · ")
            : ta.branchLabel;
          const ev7d = typeof ta.liveEventCount7d === "number" ? ta.liveEventCount7d : null;
          const evAll = typeof ta.liveEventCount === "number" ? ta.liveEventCount : null;
          const activityText = ev7d != null
            ? `${ev7d.toLocaleString()}건${evAll != null && evAll > ev7d ? ` (누적 ${evAll.toLocaleString()}건)` : ""}${ta.observed && ta.since && ta.since !== "-" ? ` · 최근 ${ta.since}` : ""}`
            : (evAll != null
                ? `${evAll.toLocaleString()}건 (누적)${ta.observed && ta.since && ta.since !== "-" ? ` · 최근 ${ta.since}` : ""}`
                : (liveMode ? "실측 집계 조회 중" : "Sample 표본"));
          const primTxt = !measured ? "미측정" : (isLoki ? "자율 운영 예외" : (primMissing ? "미배정" : ta.primary));
          const bkpTxt = !measured ? "미측정" : (isLoki ? "플랫폼 관리자" : (bkpMissing ? "미배정" : ta.backup));
          const slaTxt = !measured ? "미측정" : (ta.sla || "15분 내 2차 호출");
          const escPath = isLoki
            ? `담당자 승인 후 진행 → 플랫폼 관리자 (${slaTxt})`
            : `${primMissing ? "주 담당자 미배정" : primTxt} → ${bkpMissing ? "백업 미배정" : bkpTxt} → 플랫폼 관리자 (${slaTxt})`;
          const recentIssueTxt = !ta.observed
            ? (liveMode ? "최근 활동 이력 조회 중" : (ta.incidentLabel || "표본 기준 대기"))
            : (Array.isArray(ta.liveRecentItems) && ta.liveRecentItems.length > 0
                ? ta.liveRecentItems.slice(0, 2).map((r) => {
                    const c = H.composeIncidentCopy({
                      agent: ta.name, actor: r.actor || ta.name, action_kind: r.action_kind || "",
                      target_resource_name: r.target_resource_name || "", rule_id: r.rule_id || "", severity: r.severity || ""
                    });
                    return c.headline;
                  }).join(" · ")
                : (ta.incidentLabel || ta.work || "최근 특이 이슈 없음"));

          sumFrag.appendChild(createSummaryCallout(
            `${ta.name}(${ta.shortRole}) · ${ta.branchLabel} 소속. ${auth.desc || ta.separation}`
          ));
          sumFrag.appendChild(createKvGridEl([
            ["주요 담당 영역", ownsKoList],
            ["권한 등급", createBadgeEl(auth.tone, auth.label)],
            ["최근 7일 운영 활동", activityText],
            ["담당자", (primMissing || bkpMissing) && measured
              ? createBadgeEl("sre", stewardPairKo(primTxt, bkpTxt))
              : stewardPairKo(primTxt, bkpTxt)],
            ["비상 연락 경로", escPath],
            ["최근 주요 활동", recentIssueTxt]
          ]));

          const primEditBtn = document.getElementById("hoPrimaryEditBtn");
          const saveBtn = document.getElementById("hoSaveBtn");
          if (primEditBtn) {
            const needsAssign = measured && (primMissing || bkpMissing);
            primEditBtn.textContent = needsAssign ? "담당자 지정 · 편집" : "담당자 매핑 편집";
            primEditBtn.classList.toggle("cs-btn-accent", needsAssign);
            if (saveBtn) saveBtn.classList.toggle("cs-btn-accent", !needsAssign);
          }
        }
        summaryBox.replaceChildren(sumFrag);
      }

      // Context box showing real coverage.findings or Loki autonomous exception for the selected agent
      const findBox = document.getElementById("hoAgentFindingsBox");
      if (findBox) {
        const targetAgent = AGENT_MAP[hoState.target];
        const agFindings = hoState.findingsByAgent[hoState.target] || [];
        const frag = document.createDocumentFragment();
        if (hoState.target === "Loki" || (targetAgent && targetAgent.isAutonomousOnly)) {
          frag.appendChild(createEl("strong", { text: "Loki 자율 운영 예외 (카오스 검증)" }));
          frag.appendChild(createEl("span", { text: "카오스 실험 제안은 항상 명시적 담당자 승인을 거치며 상시 도메인 백업 미지정 경고에서 제외됩니다." }));
        } else if (!measured) {
          frag.appendChild(createEl("strong", { text: `${hoState.target} 담당자 현황 확인 대기` }));
          frag.appendChild(createEl("span", { text: humanizeErrorReason(panelLastError.handover) }));
          if (liveMode) {
            frag.appendChild(createEl("button", {
              type: "button", className: "cs-btn cs-btn-sm", style: "justify-self:start;margin-top:4px",
              attrs: { "data-retry-panel": "handover" }, text: "다시 시도",
              onClick: (ev) => { probePanelEndpoint("handover", { force: true }); flashButtonFeedback(ev.currentTarget, "재조회 중...", 1200); }
            }));
          }
        } else if (Boolean(hoState.overrides && hoState.overrides[hoState.target]) && targetAgent && !isPrimaryUnassignedAgent(targetAgent) && Boolean(targetAgent.backup)) {
          frag.appendChild(createEl("strong", { text: `${hoState.target} 2인 담당 체계 충족 (임시 변경안)` }));
          frag.appendChild(createEl("span", { text: "주·백업 2인 배정 변경안이 작성되었습니다. 상단 '변경안 복사'로 운영 설정에 반영하세요." }));
        } else if (isPrimaryUnassignedAgent(targetAgent) || agFindings.some((f) => f && f.severity !== "info") || (targetAgent && !targetAgent.backup)) {
          const FINDING_KO = {
            backup_missing: "백업 담당자 미배정: 1명 부재 시 대응 공백 위험",
            bus_factor_one: "단독 담당 위험(1인 집중): 주·백업 2인 담당 체계 권장",
            over_assigned: "단일 담당자에게 과다 배정됨: 담당 분산을 권장합니다",
            autonomous_no_steward: "자율 운영 예외: 실행 시 담당자 승인 및 플랫폼 관리자 알림 적용"
          };
          const primMissingTarget = isPrimaryUnassignedAgent(targetAgent);
          const warnItems = agFindings.filter((f) => f && f.severity !== "info" && f.code !== "duty_derived");
          const lines = [];
          if (primMissingTarget) {
            lines.push("주 담당자 미배정: 초기 기본값 상태이므로 실 담당자 지정이 필요합니다.");
            lines.push("백업 담당자 미배정: 부재 시 대응 공백 방지를 위해 2인 체계를 권장합니다.");
          } else if (warnItems.length > 0) {
            warnItems.slice(0, 3).forEach((f) => {
              lines.push(FINDING_KO[f.code] || "담당자 구성 보완이 필요한 항목입니다.");
            });
          } else {
            lines.push("백업 담당자가 아직 지정되지 않았습니다.");
          }
          frag.appendChild(createEl("strong", { text: `${hoState.target} 담당 체계 보완 권장 (${lines.length}건)` }));
          lines.forEach((msg) => {
            frag.appendChild(createEl("span", { text: `· ${msg}` }));
          });
          if (targetAgent && (primMissingTarget || !targetAgent.backup)) {
            frag.appendChild(createEl("button", {
              type: "button", className: "cs-btn cs-btn-sm cs-btn-accent",
              style: "justify-self:start;margin-top:4px",
              text: primMissingTarget ? "지금 주 · 백업 담당자 지정 →" : "지금 백업 담당자 지정 →",
              onClick: () => openHandoverEditFor(hoState.target)
            }));
          }
        } else {
          frag.appendChild(createEl("strong", { text: `${hoState.target} 담당 체계 양호` }));
          frag.appendChild(createEl("span", { text: "보고된 단독 담당 위험 또는 배정 경고가 없습니다." }));
        }
        findBox.replaceChildren(frag);
      }

      const agentChecks = measured ? getChecksForAgent(hoState.target) : [];
      const doneCount = agentChecks.filter((c) => c.done).length;
      const total = agentChecks.length;
      const pct = total > 0 ? Math.round((doneCount / total) * 100) : 0;
      const badge = document.getElementById("hoChecklistBadge");
      const meta = document.getElementById("hoProgressMeta");
      const pctEl = document.getElementById("hoProgressPct");
      const fill = document.getElementById("hoProgressFill");
      const saved = document.getElementById("hoLastSaved");
      const memo = document.getElementById("hoMemoInput");
      const ul = document.getElementById("hoCheckList");

      if (!measured || total === 0) {
        if (badge) setBadgeTextSafe(badge, "neutral", "미측정");
        if (meta) meta.textContent = `${hoState.target} · 담당자 현황 미측정`;
        if (pctEl) pctEl.textContent = "-";
        if (fill) fill.style.width = "0%";
        if (saved) saved.textContent = "마지막 기록: 미측정";
        if (memo && document.activeElement !== memo) memo.value = hoState.memos[hoState.target] || "";
        if (ul) {
          ul.replaceChildren(createEl("li", {
            className: "ag-check-item",
            style: "justify-content:center;color:var(--cs-text-soft);font-size:12.5px"
          }, createEl("span", { text: "수집된 담당자 · 인수인계 데이터가 없습니다 (미측정)." })));
        }
        return;
      }

      if (badge) {
        setBadgeTextSafe(badge, doneCount === total ? "live" : "sre", `${doneCount} / ${total} 완료`);
      }
      const revLabel = hoState.revisionLabel || (hoState.revision != null ? `리비전 #${hoState.revision}` : "실측");
      if (meta) meta.textContent = `${hoState.target} · ${revLabel} · ${doneCount === total ? "인계 준비 완료" : "검토 진행 중"}`;
      if (pctEl) pctEl.textContent = `${pct}%`;
      if (fill) fill.style.width = `${pct}%`;
      if (saved) saved.textContent = `마지막 기록: ${hoState.lastSaved || "-"} (${revLabel})`;
      if (memo && document.activeElement !== memo) memo.value = hoState.memos[hoState.target] || "";

      if (ul) {
        const frag = document.createDocumentFragment();
        const visibleChecks = hoState.incompleteOnly ? agentChecks.filter((c) => !c.done) : agentChecks;
        if (visibleChecks.length === 0) {
          frag.appendChild(createEl("li", {
            className: "ag-check-item",
            style: "justify-content:center;color:var(--cs-text-soft);font-size:12.5px"
          }, createEl("span", { text: "미완료 체크리스트 항목이 없습니다 (모두 완료)." })));
        }
        visibleChecks.forEach((c) => {
          const chk = document.createElement("input");
          chk.type = "checkbox";
          chk.checked = Boolean(c.done);
          chk.setAttribute("data-ho-chk", c.id);
          chk.setAttribute("aria-label", c.title || "점검 항목");
          chk.addEventListener("change", () => {
            c.done = chk.checked;
            saveHoPersistedState();
            renderHandoverChecklist();
          });
          const li = createEl("li", { className: "ag-check-item" },
            createEl("label", { className: "ag-check-label" },
              chk,
              createEl("span", null,
                createEl("strong", { text: c.title }),
                createEl("span", { className: "ag-check-sub", text: c.desc })
              )
            ),
            createStatusInlineEl(c.done ? "live" : "neutral", c.done ? "완료" : "미완료")
          );
          frag.appendChild(li);
        });
        ul.replaceChildren(frag);
      }
      applyDomainI18nSync(document.querySelector('[data-panel-id="handover"]'));
    }

    const hoSearch = document.getElementById("hoSearchInput");
    const hoClear = document.getElementById("hoSearchClear");
    const debouncedHoSearch = debounce(() => { syncAgentUrlParams({ q: hoState.q.trim() }); renderHandoverTable(); }, 220);
    hoSearch?.addEventListener("input", () => {
      hoState.q = hoSearch.value;
      if (hoClear) hoClear.hidden = !hoState.q;
      debouncedHoSearch();
    });
    hoClear?.addEventListener("click", () => {
      if (hoSearch) { hoSearch.value = ""; hoState.q = ""; hoClear.hidden = true; hoSearch.focus(); }
      syncAgentUrlParams({ q: null });
      renderHandoverTable();
    });
    document.getElementById("hoFilterSelect")?.addEventListener("change", (e) => {
      hoState.filter = e.target.value || "all";
      syncAgentUrlParams({ filter: hoState.filter === "all" ? null : hoState.filter });
      renderHandoverTable();
    });
    document.getElementById("hoCopyEscBtn")?.addEventListener("click", (ev) => {
      const rows = hoState.lastRenderedRows || AGENTS;
      const lines = rows.map((a) => {
        const pri = (isLiveModeNow() && !a.stewardMeasured) ? "미측정" : (a.primary || "미지정");
        const bak = (isLiveModeNow() && !a.stewardMeasured) ? "미측정" : (a.backup || (a.name === "Loki" ? "자율 예외" : "미지정"));
        return `${a.name} (${a.shortRole}) | 주: ${pri} | 백업: ${bak} | 기준: ${a.sla || "-"}`;
      });
      copyText(lines.join("\n"), `비상 연락 요약 (${rows.length}건)`, ev.currentTarget);
    });
    document.getElementById("hoIncompleteOnlyBtn")?.addEventListener("click", (ev) => {
      hoState.incompleteOnly = !hoState.incompleteOnly;
      ev.currentTarget.classList.toggle("is-active", hoState.incompleteOnly);
      ev.currentTarget.setAttribute("aria-pressed", String(hoState.incompleteOnly));
      syncAgentUrlParams({ incomplete: hoState.incompleteOnly ? "1" : null });
      pushAgentsActivity("handover.filter.incomplete", String(hoState.incompleteOnly));
      renderHandoverChecklist();
    });
    document.getElementById("hoCopyMdBtn")?.addEventListener("click", (ev) => {
      const target = AGENT_MAP[hoState.target] || AGENTS[0];
      const checks = getChecksForAgent(target.name);
      const memoTxt = (hoState.memos && hoState.memos[target.name]) || "없음";
      const mdLines = [
        `## ${target.name} (${target.shortRole}) 교대 인수인계 요약`,
        `- 주 담당자: ${target.primary || "미지정"}`,
        `- 백업 담당자: ${target.backup || (target.name === "Loki" ? "자율 예외" : "미지정")}`,
        `- 비상 연락 기준: ${target.sla || "-"}`,
        "",
        "### 체크리스트",
        ...checks.map((c) => `- [${c.done ? "x" : " "}] ${c.title}`),
        "",
        `### 교대 메모`,
        memoTxt
      ];
      copyText(mdLines.join("\n"), `${target.name} 인수인계 마크다운 요약`, ev.currentTarget);
      pushAgentsActivity("handover.copy_markdown", target.name);
    });
    document.getElementById("hoPrimaryEditBtn")?.addEventListener("click", () => {
      openHandoverEditFor(hoState.target || "Odin");
    });
    document.getElementById("hoViewActBtn")?.addEventListener("click", () => {
      const targetName = hoState.target || "Odin";
      actState.agent = targetName;
      const sel = document.getElementById("actAgentSelect");
      if (sel) sel.value = targetName;
      renderActivityPanel();
      if (isLiveModeNow() && typeof probeActivityWithFilters === "function") {
        probeActivityWithFilters();
      }
      jumpToTab("agent-activity");
      Sel.set(safeAgentSlug(targetName));
    });
    document.getElementById("hoShiftPkgBtn")?.addEventListener("click", (ev) => {
      pushAgentsActivity("handover.shift_package.download", hoState.target || "all");
      if (window.fdaiShiftHandover && typeof window.fdaiShiftHandover.download === "function") {
        try {
          window.fdaiShiftHandover.download();
          flashButtonFeedback(ev.currentTarget, "다운로드 ✓", 1800);
          return;
        } catch (_e) { window.__fdaiReportDiag?.("agents", _e); }
      }
      try {
        const lines = [
          `# FDAI 교대 인수인계 패키지 (${formatLocalTime(Date.now())})`,
          "",
          "## 15개 에이전트 주 · 백업 담당자",
          ...AGENTS.map((a) => `- **${a.name}** (${a.shortRole}): 주 ${a.primary || "미지정"} / 백업 ${a.backup || (a.name === "Loki" ? "자율 예외" : "미지정")} · ${a.sla || "-"}`)
        ];
        const blob = new Blob([lines.join("\n") + "\n"], { type: "text/markdown;charset=utf-8" });
        const url = URL.createObjectURL(blob);
        const a = document.createElement("a");
        a.href = url;
        a.download = "fdai-shift-handover.md";
        document.body.appendChild(a);
        a.click();
        a.remove();
        setTimeout(() => URL.revokeObjectURL(url), 1000);
        flashButtonFeedback(ev.currentTarget, "다운로드 ✓", 1800);
        showLocalToast("교대 인수인계 문서(.md)를 다운로드했습니다.");
      } catch (_e) { window.__fdaiReportDiag?.("agents", _e); }
    });
    document.getElementById("hoBulkChecklistBtn")?.addEventListener("click", (ev) => {
      const targets = AGENTS.filter((a) =>
        a.name !== "Loki" && !a.isAutonomousOnly && (isPrimaryUnassignedAgent(a) || isBusFactorRiskAgent(a))
      );
      if (targets.length === 0) {
        showLocalToast("미배정 또는 단독 담당 에이전트가 없습니다.");
        return;
      }
      targets.forEach((a) => {
        const reason = isPrimaryUnassignedAgent(a) ? "주 담당자 미배정" : "백업 미배정(단독 담당)";
        addAgentsChecklistItem(`[인수인계] ${a.name} ${reason} 해소`, `${a.shortRole} · 비상 연락: ${a.sla || "-"}`);
      });
      flashButtonFeedback(ev.currentTarget, `${targets.length}건 추가 ✓`, 1800);
      showLocalToast(`미배정·단독 담당 ${targets.length}건을 운영 체크리스트에 추가했습니다.`);
    });
    document.getElementById("hoQuickUnassigned")?.addEventListener("click", () => {
      hoState.filter = hoState.filter === "unassigned" ? "all" : "unassigned";
      const sel = document.getElementById("hoFilterSelect");
      if (sel) sel.value = hoState.filter;
      syncAgentUrlParams({ filter: hoState.filter === "all" ? null : hoState.filter });
      renderHandoverTable();
      const unCount = AGENTS.filter((a) => isPrimaryUnassignedAgent(a)).length;
      showLocalToast(
        hoState.filter === "unassigned"
          ? `담당자 미배정 에이전트 ${unCount}명만 표시합니다.`
          : `전체 ${AGENTS.length}개 에이전트 담당자 현황을 표시합니다.`
      );
    });
    document.getElementById("hoQuickBusFactor")?.addEventListener("click", () => {
      hoState.filter = hoState.filter === "risk" ? "all" : "risk";
      const sel = document.getElementById("hoFilterSelect");
      if (sel) sel.value = hoState.filter;
      syncAgentUrlParams({ filter: hoState.filter === "all" ? null : hoState.filter });
      renderHandoverTable();
      const riskCount = AGENTS.filter((a) => isBusFactorRiskAgent(a)).length;
      showLocalToast(
        hoState.filter === "risk"
          ? `단독 담당(백업 없음) 에이전트 ${riskCount}명만 표시합니다.`
          : `전체 ${AGENTS.length}개 에이전트 담당자 현황을 표시합니다.`
      );
    });
    document.getElementById("hoEditCancel")?.addEventListener("click", () => {
      hoState.editing = null;
      const box = document.getElementById("hoEditBox");
      if (box) box.hidden = true;
      renderHandoverTable();
    });
    document.getElementById("hoEditApply")?.addEventListener("click", async () => {
      if (!hoState.editing) return;
      const a = AGENT_MAP[hoState.editing];
      if (!a) return;
      const pVal = (document.getElementById("hoEditPrimary")?.value || "").replace(/[\u0000-\u001F\u007F]/g, "").trim().slice(0, 80);
      const bVal = (document.getElementById("hoEditBackup")?.value || "").replace(/[\u0000-\u001F\u007F]/g, "").trim().slice(0, 80);
      const sVal = document.getElementById("hoEditSla")?.value || a.sla;
      const errEl = document.getElementById("hoEditError");
      if (errEl) { errEl.hidden = true; errEl.textContent = ""; }
      const pInput = document.getElementById("hoEditPrimary");
      const bInput = document.getElementById("hoEditBackup");
      pInput?.removeAttribute("aria-invalid");
      bInput?.removeAttribute("aria-invalid");
      if (!pVal || pVal === "미지정" || pVal === "미측정") {
        const msg = i18nText("주 담당자 이름은 필수 입력 항목입니다.");
        if (errEl) { errEl.textContent = msg; errEl.hidden = false; }
        pInput?.setAttribute("aria-invalid", "true");
        pInput?.focus();
        window.fdaiAnnounce?.(msg, "assertive");
        return;
      }
      if (pVal.length < 2) {
        const msg = i18nText("주 담당자 이름은 최소 2자 이상 입력해 주세요.");
        if (errEl) { errEl.textContent = msg; errEl.hidden = false; }
        pInput?.setAttribute("aria-invalid", "true");
        pInput?.focus();
        window.fdaiAnnounce?.(msg, "assertive");
        return;
      }
      if (bVal && pVal.toLowerCase() === bVal.toLowerCase()) {
        const msg = i18nText("주 담당자와 백업 담당자는 서로 다른 사람이어야 합니다.");
        if (errEl) { errEl.textContent = msg; errEl.hidden = false; }
        bInput?.setAttribute("aria-invalid", "true");
        bInput?.focus();
        window.fdaiAnnounce?.(msg, "assertive");
        return;
      }
      let persistedServer = false;
      if (isLiveModeNow()) {
        const applyBtn = document.getElementById("hoEditApply");
        if (applyBtn) applyBtn.disabled = true;
        try {
          const resp = await fetch("/api/v1/agents/handover/stewards", {
            method: "POST",
            headers: { "Content-Type": "application/json", Accept: "application/json" },
            body: JSON.stringify({ agent: a.name, primary: pVal, backup: bVal, sla: sVal }),
          });
          const body = await resp.json().catch(() => ({}));
          if (resp.ok && body.persisted) {
            persistedServer = true;
            delete hoState.overrides[a.name];
            saveHoPersistedState();
            a.stewardMeasured = true;
            a.isPlaceholderSteward = false;
            a.primary = pVal;
            a.backup = bVal;
            a.sla = sVal;
            a.proposal = !bVal;
            hoState.checksByAgent[a.name] = buildDefaultChecksForAgent(a.name);
            hoState.editing = null;
            const box = document.getElementById("hoEditBox");
            if (box) box.hidden = true;
            if (body.data && typeof applyLiveHandover === "function") {
              applyLiveHandover({ data: body.data }, { fromPulse: false });
            } else {
              renderHandoverTable();
              renderHandoverChecklist();
              renderOrgInspector(orgState.selected);
            }
            const okMsg = `${a.name} 담당자 배정이 운영 DB에 영속 저장되었습니다 (실행 권한 미변경).`;
            showLocalToast(okMsg);
            window.fdaiAnnounce?.(okMsg);
          } else {
            const msg = body.message || `담당자 저장 실패 (HTTP ${resp.status})`;
            if (errEl) { errEl.textContent = msg; errEl.hidden = false; }
          }
        } catch (_err) {
          const msg = "담당자 저장 요청 중 네트워크 오류가 발생했습니다.";
          if (errEl) { errEl.textContent = msg; errEl.hidden = false; }
        } finally {
          if (applyBtn) applyBtn.disabled = false;
        }
        if (persistedServer) return;
      }
      a.stewardMeasured = true;
      a.isPlaceholderSteward = false;
      a.primary = pVal;
      a.backup = bVal;
      a.sla = sVal;
      a.proposal = true;
      hoState.overrides[a.name] = { primary: pVal, backup: bVal, sla: sVal };
      hoState.checksByAgent[a.name] = buildDefaultChecksForAgent(a.name);
      hoState.editing = null;
      const box = document.getElementById("hoEditBox");
      if (box) box.hidden = true;
      const saved = saveHoPersistedState();
      renderHandoverTable();
      renderHandoverChecklist();
      renderOrgInspector(orgState.selected);
      if (saved) {
        const okMsg = `${a.name} 담당자 변경안을 이 브라우저에 저장했습니다. 서버 설정과 실행 권한은 변경하지 않았습니다.`;
        showLocalToast(okMsg);
        window.fdaiAnnounce?.(okMsg);
      }
    });
    document.getElementById("hoEditBox")?.addEventListener("keydown", (e) => {
      if (e.key === "Escape") {
        e.preventDefault();
        const prevTarget = hoState.editing;
        hoState.editing = null;
        const box = document.getElementById("hoEditBox");
        if (box) box.hidden = true;
        renderHandoverTable();
        if (prevTarget) {
          document.querySelector(`[data-ho-edit="${CSS.escape(prevTarget)}"]`)?.focus();
        }
      }
    });
    document.getElementById("hoCopyYamlBtn")?.addEventListener("click", (ev) => {
      const previewEl = document.getElementById("hoYamlPreview");
      const text = (previewEl && previewEl.dataset && previewEl.dataset.rawYaml)
        || document.querySelector("#hoYamlPreview code")?.textContent
        || "";
      if (text) copyText(text, "담당자 변경안", ev.currentTarget);
      else showLocalToast("복사할 담당자 변경안이 없습니다.");
    });
    let hoResetArmTimer = null;
    document.getElementById("hoResetAllBtn")?.addEventListener("click", (ev) => {
      const btn = ev.currentTarget;
      if (btn.getAttribute("data-armed") !== "true") {
        btn.setAttribute("data-armed", "true");
        btn.textContent = i18nText("정말 되돌리기? (다시 클릭)");
        if (hoResetArmTimer) window.clearTimeout(hoResetArmTimer);
        hoResetArmTimer = window.setTimeout(() => {
          btn.removeAttribute("data-armed");
          btn.textContent = i18nText("전체 되돌리기");
          hoResetArmTimer = null;
        }, 4000);
        return;
      }
      if (hoResetArmTimer) { window.clearTimeout(hoResetArmTimer); hoResetArmTimer = null; }
      btn.removeAttribute("data-armed");
      btn.textContent = i18nText("전체 되돌리기");
      Object.entries(hoState.baseStewards || {}).forEach(([nm, base]) => {
        const a = AGENT_MAP[nm];
        if (!a || !base) return;
        a.primary = base.primary;
        a.backup = base.backup;
        a.sla = base.sla;
        a.proposal = base.proposal;
        if (typeof base.isPlaceholderSteward === "boolean") {
          a.isPlaceholderSteward = base.isPlaceholderSteward;
        }
        if (typeof base.stewardMeasured === "boolean") {
          a.stewardMeasured = base.stewardMeasured;
        }
      });
      hoState.overrides = {};
      hoState.checksByAgent = {};
      const saved = saveHoPersistedState();
      renderHandoverTable();
      renderHandoverChecklist();
      renderOrgInspector(orgState.selected);
      if (saved) {
        const resetMsg = "브라우저의 임시 수정 내역을 원래 상태로 되돌렸습니다. 서버 설정은 변경하지 않았습니다.";
        showLocalToast(resetMsg);
        window.fdaiAnnounce?.(resetMsg);
      }
    });
    document.getElementById("hoTargetSelect")?.addEventListener("change", (e) => {
      hoState.target = e.target.value || "Heimdall";
      const ag = AGENT_MAP[hoState.target];
      if (ag) Sel.syncIfActive("handover", ag.id);
      renderHandoverTable();
      renderHandoverChecklist();
    });
    document.getElementById("hoMemoInput")?.addEventListener("input", (e) => {
      hoState.memos[hoState.target] = e.target.value;
      const saved = saveHoPersistedState();
      const stEl = document.getElementById("hoMemoStatus");
      if (stEl) {
        const len = e.target.value.length;
        stEl.textContent = saved ? `브라우저에 저장됨 · ${H.localClock(Date.now())} (${len}자)` : "브라우저 저장 실패 · 현재 화면에만 유지";
      }
    });
    document.getElementById("hoSaveBtn")?.addEventListener("click", (ev) => {
      const previous = { revision: hoState.revision, revisionLabel: hoState.revisionLabel, lastSaved: hoState.lastSaved };
      if (typeof hoState.revision === "number") {
        hoState.revision += 1;
        hoState.revisionLabel = `버전 ${hoState.revision}`;
      } else {
        hoState.revision = 1;
        hoState.revisionLabel = `로컬 확인 ${hoState.revision}`;
      }
      hoState.lastSaved = `${H.localClock(Date.now())} (${getLocalTzLabel()})`;
      if (!saveHoPersistedState()) {
        Object.assign(hoState, previous);
        renderHandoverChecklist();
        return;
      }
      renderHandoverChecklist();
      flashButtonFeedback(ev.currentTarget, "저장됨 ✓", 1800);
      showLocalToast(`${hoState.target} 교대 확인을 이 브라우저에 저장했습니다. 서버 운영 이력과 실행 권한은 변경하지 않았습니다.`);
    });

    /* =======================================================================
       4. AGENT ACTIVITY PANEL (Swimlane / Live Log / Heatmap + Payload)
       ======================================================================= */
    const TRAJECTORIES = [
      {
        id: "corr-8a91f", title: "prod-aks-02 CPU 포화 사전 대응", status: "승인 대기", tone: "human", totalMs: 1820,
        phases: [
          { label: "1. 수집", state: "done", note: "Huginn · 120ms" },
          { label: "2. 근거", state: "done", note: "Heimdall · Freyr" },
          { label: "3. 판단", state: "done", note: "Forseti · A3 판정" },
          { label: "4. 승인", state: "attention", note: "Var · HIL-8841 대기" },
          { label: "5. 실행", state: "pending", note: "Thor · 승인 대기" },
          { label: "6. 감사", state: "done", note: "Saga · 중간 봉인" }
        ],
        steps: [
          {
            id: "s1", agent: "Huginn", lane: "ingest", left: 2, width: 15, time: "19:40:58.110", offset: "+0ms", dur: "120ms",
            topic: "fdai.event.normalized", tier: "T0", result: "정규화 완료", tone: "live", target: "prod-aks-02",
            summary: "노드풀 CPU 92.4% 급증 메트릭 이벤트 정규화 후 버스 발행",
            hash: "sha256:81f0c4a2e19b773d09a4",
            payload: { event_type: "metric.threshold", resource: "prod-aks-02", cpu_pct: 92.4, window: "5m" }
          },
          {
            id: "s2", agent: "Heimdall", lane: "ingest", left: 17, width: 18, time: "19:40:58.230", offset: "+120ms", dur: "240ms",
            topic: "fdai.anomaly.detected", tier: "T0", result: "이상 감지", tone: "sre", target: "prod-aks-02",
            summary: "단기 스파이크 및 pg-orders-kr 연결 풀 포화 상관 이상 탐지",
            hash: "sha256:93b1a770fe214c991d0e",
            payload: { anomaly_id: "anom-441", correlated: ["prod-aks-02", "pg-orders-kr"], severity: "high" }
          },
          {
            id: "s3", agent: "Freyr", lane: "ingest", left: 28, width: 16, time: "19:40:58.470", offset: "+360ms", dur: "260ms",
            topic: "fdai.forecast.updated", tier: "T1", result: "+5분 포화 예측", tone: "sre", target: "prod-aks-02",
            summary: "EWMA + 14일 주기 모델 기준 +5분 내 노드풀 98% 포화 예측 자문",
            hash: "sha256:4d77e201ca8b3100fa12",
            payload: { horizon_min: 5, predicted_cpu_pct: 98.1, model: "ewma-14d", confidence: 0.91 }
          },
          {
            id: "s4", agent: "Forseti", lane: "judge", left: 46, width: 22, time: "19:40:58.730", offset: "+620ms", dur: "410ms",
            topic: "fdai.verdict.issued", tier: "T1", result: "고위험(A3) · HIL", tone: "sre", target: "prod-aks-02",
            summary: "영향 반경 1개 초과로 자동 실행 차단, 담당자 승인 판정 발행",
            hash: "sha256:9f4a7c2e10b8551cc10e",
            payload: { verdict: "hil", risk_class: "A3", rule_id: "rule-aks-scale-01", mode: "shadow", bypass_count: 0 }
          },
          {
            id: "s5", agent: "Var", lane: "judge", left: 70, width: 18, time: "19:40:59.140", offset: "+1,030ms", dur: "520ms",
            topic: "fdai.approval.requested", tier: "T0", result: "HIL-8841 대기", tone: "human", target: "HIL-8841",
            summary: "승인자≠실행자 검증 후 HIL-8841 등록 (15분 무응답 시 자동 거부)",
            hash: "sha256:b290c11e88a34f671e90",
            payload: { approval_id: "HIL-8841", expires_in_sec: 900, executor_separated: true, silent_default: "deny" }
          },
          {
            id: "s6", agent: "Saga", lane: "audit", left: 88, width: 11, time: "19:40:59.930", offset: "+1,820ms", dur: "90ms",
            topic: "fdai.audit.recorded", tier: "T0", result: "원장 #86641 봉인", tone: "live", target: "ledger#86641",
            summary: "상관 작업 중간 상태 해시 사슬 원장 기록 완료",
            hash: "sha256:c10e7721aa098d44f812",
            payload: { ledger_seq: 86641, prev_hash_verified: true, append_only: true }
          }
        ]
      },
      {
        id: "corr-8a90c", title: "kv-prod-kr 임시 IP 예외 만료 검토", status: "승인 대기", tone: "human", totalMs: 1140,
        phases: [
          { label: "1. 수집", state: "done", note: "Huginn · 95ms" },
          { label: "2. 근거", state: "done", note: "Heimdall · Mimir" },
          { label: "3. 판단", state: "done", note: "Forseti · 회수 권고" },
          { label: "4. 승인", state: "attention", note: "Var · HIL-8839 대기" },
          { label: "5. 실행", state: "pending", note: "Thor · 잠금" },
          { label: "6. 감사", state: "done", note: "Saga · 기록" }
        ],
        steps: [
          {
            id: "k1", agent: "Heimdall", lane: "ingest", left: 4, width: 22, time: "19:39:18.040", offset: "+0ms", dur: "180ms",
            topic: "fdai.drift.detected", tier: "T0", result: "예외 만료 감지", tone: "sre", target: "kv-prod-kr",
            summary: "임시 허용 IP 2건 만료 시점 경과 감지",
            hash: "sha256:22aa10f891cd004e2a11",
            payload: { resource: "kv-prod-kr", expired_rules: 2, drift_type: "firewall_exception" }
          },
          {
            id: "k2", agent: "Mimir", lane: "ingest", left: 26, width: 18, time: "19:39:18.220", offset: "+180ms", dur: "140ms",
            topic: "fdai.rule.grounded", tier: "T0", result: "정책 대조 완료", tone: "live", target: "sec-kv-04",
            summary: "Key Vault 네트워크 격리 기준 규칙(sec-kv-04) 근거 연결",
            hash: "sha256:61bd9402e7a130b8921c",
            payload: { rule_id: "sec-kv-04", policy_version: "2026.11.2" }
          },
          {
            id: "k3", agent: "Forseti", lane: "judge", left: 45, width: 24, time: "19:39:18.360", offset: "+320ms", dur: "380ms",
            topic: "fdai.verdict.issued", tier: "T1", result: "회수 승인 요청", tone: "sre", target: "kv-prod-kr",
            summary: "만료 예외 제거를 위한 담당자 승인 판정(A3) 발행",
            hash: "sha256:77ce1901b3d9f120ab44",
            payload: { verdict: "hil", risk_class: "A3", action: "revoke_temp_ip" }
          },
          {
            id: "k4", agent: "Var", lane: "judge", left: 70, width: 26, time: "19:39:19.180", offset: "+1,140ms", dur: "290ms",
            topic: "fdai.approval.requested", tier: "T0", result: "HIL-8839 대기", tone: "human", target: "HIL-8839",
            summary: "보안 운영팀 승인 카드 생성 및 Bragi 알림 연동",
            hash: "sha256:e49a01b298cf4410d712",
            payload: { approval_id: "HIL-8839", reviewer_group: "sec-ops" }
          }
        ]
      },
      {
        id: "corr-8a89a", title: "kr-central-redis 지연 회복 독립 검증", status: "완료", tone: "live", totalMs: 920,
        phases: [
          { label: "1. 수집", state: "done", note: "Huginn · 80ms" },
          { label: "2. 근거", state: "done", note: "Heimdall · 회복 감지" },
          { label: "3. 판단", state: "done", note: "Odin · 종결 조정" },
          { label: "4. 승인", state: "done", note: "불필요 (관측 전용)" },
          { label: "5. 실행", state: "done", note: "Vidar · 독립 검증" },
          { label: "6. 감사", state: "done", note: "Saga · #86639 봉인" }
        ],
        steps: [
          {
            id: "r1", agent: "Heimdall", lane: "ingest", left: 4, width: 24, time: "19:39:11.100", offset: "+0ms", dur: "160ms",
            topic: "fdai.anomaly.resolved", tier: "T0", result: "지연 정상화", tone: "live", target: "kr-central-redis",
            summary: "p99 응답 지연 142ms → 4.2ms 정상 범위 복귀 관측",
            hash: "sha256:10fe89aa310bc4417d9a",
            payload: { resource: "kr-central-redis", p99_ms: 4.2, threshold_ms: 20 }
          },
          {
            id: "r2", agent: "Vidar", lane: "audit", left: 32, width: 32, time: "19:39:11.420", offset: "+320ms", dur: "340ms",
            topic: "fdai.effect.verified", tier: "T0", result: "독립 검증 통과", tone: "live", target: "kr-central-redis",
            summary: "별도 관측 채널에서 3연속 정상 헬스 체크 검증 완료",
            hash: "sha256:58dc11e9a40bc2271f08",
            payload: { independent_probes: 3, passed: 3, verified: true }
          },
          {
            id: "r3", agent: "Saga", lane: "audit", left: 68, width: 28, time: "19:39:12.020", offset: "+920ms", dur: "110ms",
            topic: "fdai.audit.recorded", tier: "T0", result: "원장 #86639 봉인", tone: "live", target: "ledger#86639",
            summary: "회복 검증 증적 원장 해시 사슬 최종 봉인",
            hash: "sha256:90ab4412f0c812a9e331",
            payload: { ledger_seq: 86639, hash_chain: "verified" }
          }
        ]
      },
      {
        id: "corr-8a82d", title: "월간 유휴 디스크 비용 이상 자문", status: "완료", tone: "live", totalMs: 680,
        phases: [
          { label: "1. 수집", state: "done", note: "Muninn · 스냅샷" },
          { label: "2. 근거", state: "done", note: "Njord · 비용 분석" },
          { label: "3. 판단", state: "done", note: "Forseti · 자문 채택" },
          { label: "4. 승인", state: "pending", note: "사용자 검토 대기" },
          { label: "5. 실행", state: "pending", note: "미실행 (조회 전용)" },
          { label: "6. 감사", state: "done", note: "Saga · 기록" }
        ],
        steps: [
          {
            id: "c1", agent: "Muninn", lane: "ingest", left: 5, width: 26, time: "19:35:01.000", offset: "+0ms", dur: "190ms",
            topic: "fdai.context.indexed", tier: "T0", result: "스냅샷 갱신", tone: "live", target: "prod-data-platform",
            summary: "미연결 관리 디스크 14개 인벤토리 스냅샷 색인 완료",
            hash: "sha256:33aa7711bc904ef21a88",
            payload: { unattached_disks: 14, freshness_pct: 99.2 }
          },
          {
            id: "c2", agent: "Njord", lane: "ingest", left: 34, width: 32, time: "19:35:01.340", offset: "+340ms", dur: "220ms",
            topic: "fdai.domain.advisory", tier: "T0", result: "$4,820 절감 자문", tone: "live", target: "cost-gov",
            summary: "유휴 디스크 및 과할당 SKU 월간 $4,820 절감 근거 자문 발행",
            hash: "sha256:72fe11aa40bc9812dd04",
            payload: { monthly_savings_usd: 4820, items: 14, mode: "advisory_only" }
          },
          {
            id: "c3", agent: "Bragi", lane: "audit", left: 68, width: 28, time: "19:35:01.680", offset: "+680ms", dur: "120ms",
            topic: "fdai.chat.summary", tier: "T1", result: "리포트 요약", tone: "live", target: "cost-gov",
            summary: "운영자용 비용 절감 근거 브리핑 생성",
            hash: "sha256:88cc3210fa110de94c22",
            payload: { locale: "ko", citations: 3 }
          }
        ]
      }
    ];

    const actState = {
      view: "swimlane",
      stepMode: "all",
      quickFilter: "all",
      hmSlotFilter: null,
      agent: "all",
      corrFilter: "all",
      status: "all",
      selectedCorr: "corr-8a91f",
      q: "",
      selectedStepId: "s4",
      logLane: "all",
      includeScans: true,
      logPaused: false,
      visibleLimit: 12,
      logVisibleLimit: 40,
      activityMeasured: false,
      heatmapMeasured: false,
      liveHeatmap: null,
      liveHeatmapTz: null,
      fetchLimit: 120,
      totalRecordCount: null,
      recordMax: null,
      firstRecordMs: null,
      selectedLogRow: null
    };

    function renderPayloadInspector(step, traj) {
      const inspEl = document.getElementById("actPayloadInspector");
      if (!inspEl) return;
      const logRow = actState.selectedLogRow;
      if (!step || !traj) {
        inspEl.removeAttribute("data-inspected-item");
        const msg = isLiveModeNow() && !actState.activityMeasured
          ? "수집된 에이전트 작업 이력 데이터가 없습니다 (미측정)."
          : "왼쪽 목록에서 작업을 선택하면 무엇을 했고 결과가 어땠는지 보여 줍니다.";
        nameInspector(inspEl, "작업 상세");
        setInspectorContent(inspEl, createEl("div", { className: "insp-card" },
          createSummaryCallout(msg)
        ));
        return;
      }

      const activeLogRow = (logRow && logRow.corrId === traj.id && logRow.id === step.id) ? logRow : null;
      const stepItemId = activeLogRow
        ? `log-${activeLogRow.rowIndex}::${traj.id}::${step.id}`
        : `${traj.id}::${step.id}`;
      inspEl.setAttribute("data-inspected-item", stepItemId);
      const rawAction = (activeLogRow && activeLogRow.headline) || step.actionLabel || "";
      const actionKo = (rawAction && /[가-힣]/.test(rawAction)) ? rawAction : H.action(step.topic || rawAction);
      const targetKo = (activeLogRow && activeLogRow.target) || step.targetLabel || "특정 리소스 미지정";
      const modeKo = step.modeShortLabel || H.modeShort(step.dur);
      const ruleKo = step.ruleLabel || "기록 없음";
      const sevKo = step.severityLabel || "미기록";
      const rawStepResult = String(step.result || "").trim();
      const distinctResult = (!rawStepResult || rawStepResult === rawAction || rawStepResult === step.topic || rawStepResult === actionKo)
        ? H.stage(step.stage || step.dur || "recorded")
        : rawStepResult;
      const summarySentence = (activeLogRow && activeLogRow.summary && /[가-힣]/.test(activeLogRow.summary) && !activeLogRow.summary.includes("'live_"))
        ? activeLogRow.summary
        : /위반 탐지$/.test(actionKo) && ruleKo !== "기록 없음"
        ? `${targetKo} 점검에서 규칙 위반을 찾았습니다. 어긴 규칙: ${ruleKo}.`
        : `${step.agent} 에이전트가 ${targetKo} 대상으로 '${actionKo}' 작업을 처리했습니다 (${distinctResult}).`;
      const effTime = (activeLogRow && activeLogRow.time) || step.time;
      const stepConstraint = String(step.dur || "").toLowerCase().includes("enforce")
        ? `${modeKo} · 실행 결과를 반영함`
        : `${modeKo} · 리소스는 변경하지 않음`;

      const cardHead = createEl("div", { className: "insp-card" },
        createEl("div", { className: "ag-insp-head" },
          createEl("span", { className: "ag-avatar" }, createIconEl(step.agent)),
          createEl("div", null,
            createEl("h4", { text: `${step.agent} · ${actionKo}` }),
            createEl("p", { text: effTime })
          )
        ),
        createEl("div", { className: "insp-title", text: "요약" }),
        createSummaryCallout(summarySentence),
        createKvGridEl([
          ["대상", targetKo],
          ["한 일", stepConstraint],
          ["결과", distinctResult],
          ...(ruleKo !== "기록 없음" ? [["적용한 규칙", ruleKo]] : []),
          ...(sevKo !== "미기록" ? [["심각도", sevKo]] : []),
          ...(traj.steps.length > 1 ? [["같은 사건의 작업", `${traj.steps.length}건`]] : [])
        ])
      );

      // Collapsible JSON payload via shared window.FdaiCodeBlock (no redundant metadata dump)
      const payloadJson = JSON.stringify(step.payload || {}, null, 2);
      const codeMod = window.FdaiCodeBlock || window.fdaiCodeHighlight;
      const payloadBlock = codeMod && typeof codeMod.createBlock === "function"
        ? codeMod.createBlock(payloadJson, "json", { title: "이벤트 페이로드", maxHeight: "260px", compact: true, copyable: true })
        : createAgentCodeBlock(payloadJson, "json", "이벤트 페이로드");
      const payloadDetails = document.createElement("details");
      payloadDetails.className = "drawer-tech-details";
      payloadDetails.appendChild(createEl("summary", null,
        createEl("span", { text: "추적 정보 · 원본 기록(JSON)" }),
        createEl("span", { className: "drawer-tech-hint", text: "펼쳐서 확인" })
      ));
      const payloadList = createEl("div", { className: "drawer-tech-list" });
      if (step.hash) {
        const shortHash = String(step.hash).length > 20 ? `${String(step.hash).slice(0, 16)}…` : String(step.hash);
        payloadList.appendChild(createEl("div", { style: "display:flex;align-items:center;justify-content:space-between;gap:8px" },
          createEl("code", { className: "cell-mono", style: "font-size:12px;color:var(--cs-text-soft)", attrs: { "data-ut-tip": step.hash }, text: `감사 해시: ${shortHash}` }),
          createEl("button", {
            type: "button", className: "cs-btn cs-btn-sm", id: "actCopyHashBtn", attrs: { "data-action-surface": "copy" }, text: "해시 복사",
            onClick: (ev) => copyText(step.hash, "감사 해시", ev.currentTarget)
          })
        ));
      }
      payloadList.appendChild(payloadBlock);
      payloadDetails.appendChild(payloadList);

      // Core immediate actions: 1 primary + 2 secondary
      const primaryAskBtn = createEl("button", {
        type: "button", className: "cs-btn cs-btn-accent cs-btn-sm", id: "actAskStepBtn",
        attrs: { "data-action-surface": "chat" }, text: "근거 질문하기",
        onClick: () => askInChat(`${step.agent} 에이전트의 '${actionKo}'(${targetKo}) 판단 근거와 다음 안전 절차를 설명해 줘.`)
      });
      const secTraceLink = createEl("a", {
        className: "cs-btn cs-btn-sm",
        attrs: { "data-action-surface": "navigate" },
        href: Sel.buildUrl("trace", traj.baseCorrelationId || traj.id),
        text: "단계별 실행 흐름 보기"
      });
      const isHilEvent = step.agent === "Var" || String(step.topic || "").includes("hil") || String(step.topic || "").includes("approval");
      const secAuditOrHilLink = isHilEvent
        ? createEl("a", {
            className: "cs-btn cs-btn-sm",
            attrs: { "data-action-surface": "navigate" },
            href: Sel.buildUrl("hil-queue", traj.id),
            text: "승인 요청 대기열"
          })
        : createEl("a", {
            className: "cs-btn cs-btn-sm",
            attrs: { "data-action-surface": "navigate" },
            href: Sel.buildUrl("audit", step.seq != null ? String(step.seq) : step.id),
            text: "운영 이력에서 보기"
          });
      const cardLinks = createEl("div", { className: "insp-card cs-subpanel" },
        createEl("div", { className: "insp-title", text: "더 확인할 곳" }),
        createEl("div", { className: "ag-insp-action-bar" }, primaryAskBtn, secTraceLink, secAuditOrHilLink)
      );

      nameInspector(inspEl, `${step.agent} · ${actionKo}`);
      setInspectorContent(inspEl, [cardHead, cardLinks, payloadDetails]);
    }

    const REASON_KO = {
      no_rule_matches_resource_and_signal_type: "해당 리소스·신호 유형에 일치하는 운영 규칙 없음",
      no_rule_denied: "차단 정책 위반 없음 (준수 확인)",
      dispatch_unavailable: "외부 승인 알림 채널 미구성 (콘솔 대기열 유지)",
      abstain: "증거 보수 판단 (실행 유보)",
      hil_required: "고위험 또는 변경 수반 작업으로 담당자 승인 필요",
      policy_denied: "보안·거버넌스 정책에 의해 차단됨",
      shadow_only: "관찰 전용 모드 (실제 변경 미실행)",
      api_server_public: "AKS API 서버가 공용 인터넷에 노출됨",
      no_private_endpoint: "프라이빗 엔드포인트가 구성되지 않음",
      purge_protection_disabled: "영구 삭제 보호(Purge Protection)가 비활성화됨",
      ha_disabled: "고가용성(HA) 구성이 비활성화됨",
      high_availability_disabled: "고가용성(HA) 구성이 비활성화됨",
      ha_not_zone_redundant: "영역 중복 고가용성(Zone-Redundant HA) 미구성",
      no_managed_identity: "관리 ID(Managed Identity)가 할당되지 않음",
      managed_identity_missing: "관리 ID(Managed Identity)가 할당되지 않음",
      "missing_required_tag:owner": "필수 소유자(owner) 태그 누락",
      "missing_required_tag:cost_center": "필수 비용센터(cost_center) 태그 누락",
      "missing_required_tag:environment": "필수 환경(environment) 태그 누락"
    };

    function humanizeReason(raw) {
      const s = String(raw || "").trim();
      if (!s) return "";
      const low = s.toLowerCase();
      if (REASON_KO[low]) return REASON_KO[low];
      if (low.startsWith("missing_required_tag:")) {
        const tag = s.slice("missing_required_tag:".length).trim();
        return tag ? `필수 태그(${tag}) 누락` : "필수 태그 누락";
      }
      return s.replace(/[_-]+/g, " ");
    }

    function stepCategoryInfo(step) {
      const ak = String(step.topic || "").toLowerCase();
      if (ak.startsWith("observation_campaign.")) {
        if (ak === "observation_campaign.rules") return { id: "decision", label: "정책 판정", glyph: "◆" };
        return { id: "intake", label: "수집 · 점검", glyph: "●" };
      }
      if (ak.includes("hil") || ak.includes("approval")) return { id: "approval", label: "승인 중재", glyph: "◎" };
      if (ak.includes("risk_gate")) return { id: "risk", label: "위험 평가", glyph: "▲" };
      if (ak.includes("rca") || ak.includes("hypothesis") || ak.startsWith("ontology.resource")) return { id: "evidence", label: "조회 · 분석", glyph: "⌕" };
      if (
        ak.includes("t0_evaluate") || ak.includes("t1_evaluate") || ak.includes("t2_reason")
        || ak.includes("analyzer.finding") || ak.includes("ontology.finding") || ak.includes("rule_evaluator")
        || ak.includes("abstain") || ak.includes("compliant") || ak.includes("verdict")
      ) return { id: "decision", label: "정책 판정", glyph: "◆" };
      if (ak.includes("rollback") || ak.includes("recovery") || ak.includes("aks_observer.bundle") || ak.includes("aks_observer.job")) return { id: "recovery", label: "실행 · 복구", glyph: "↺" };
      if (ak.includes("effect.verified") || ak.includes("image.verify")) return { id: "verification", label: "효과 · 서명 검증", glyph: "✓" };
      if (ak.includes("audit") || ak.startsWith("settings.")) return { id: "record", label: "이력 기록", glyph: "§" };
      if (
        ak.includes("measurement") || ak.includes("event") || ak.includes("anomaly")
        || ak.includes("drift") || ak.includes("forecast") || ak.startsWith("observation_campaign")
        || ak.startsWith("azure.") || ak.startsWith("inventory.") || ak.startsWith("microsoft.")
      ) return { id: "intake", label: "수집 · 점검", glyph: "●" };
      return { id: "activity", label: "운영 활동", glyph: "•" };
    }

    function severityOrderRank(label) {
      const s = String(label || "").trim().toLowerCase();
      if (s === "긴급" || s === "critical") return 0;
      if (s === "높음" || s === "high") return 1;
      if (s === "보통" || s === "medium") return 2;
      if (s === "낮음" || s === "low") return 3;
      return 4;
    }

    function isBatchTrajectory(tr) {
      if (!tr || !Array.isArray(tr.steps) || tr.steps.length < 6) return false;
      const cid = String(tr.id || "").toLowerCase();
      if (
        cid.startsWith("analyzer-t0:") || cid.startsWith("ontology-findings:")
        || cid.startsWith("ontology-sync:") || cid.startsWith("inventory-observer:")
        || cid.startsWith("azure-arg-") || cid.startsWith("azure-arm-") || cid === "live"
      ) return true;
      const uniqAgents = new Set(tr.steps.map((s) => s.agent)).size;
      return uniqAgents === 1 && tr.steps.length >= 8;
    }

    function summarizeBatchTrajectory(tr) {
      const steps = Array.isArray(tr && tr.steps) ? tr.steps : [];
      const groupMap = new Map();
      const sevCounts = { critical: 0, high: 0, medium: 0, low: 0, other: 0 };
      const allResources = new Set();
      steps.forEach((s) => {
        const resKey = s.targetLabel && s.targetLabel !== "특정 리소스 미지정" ? s.targetLabel : (s.target || "");
        if (resKey) allResources.add(resKey);
        const sev = String(s.severityLabel || "").trim();
        if (sev === "긴급") sevCounts.critical += 1;
        else if (sev === "높음") sevCounts.high += 1;
        else if (sev === "보통") sevCounts.medium += 1;
        else if (sev === "낮음") sevCounts.low += 1;
        else sevCounts.other += 1;

        const key = s.rawRuleId || s.ruleLabel || s.topic || "operation";
        const title = s.ruleLabel || s.actionLabel || H.action(s.topic);
        let rec = groupMap.get(key);
        if (!rec) {
          rec = {
            key,
            title,
            rawKey: s.rawRuleId || s.topic || "",
            severityLabel: sev || "",
            sevRank: severityOrderRank(sev),
            tone: sev === "긴급" || sev === "높음" ? "sre" : (sev === "보통" ? "human" : "live"),
            count: 0,
            resources: new Set(),
            sampleReason: "",
            sampleSteps: []
          };
          groupMap.set(key, rec);
        }
        rec.count += 1;
        if (resKey) rec.resources.add(resKey);
        const rk = severityOrderRank(sev);
        if (rk < rec.sevRank) {
          rec.sevRank = rk;
          rec.severityLabel = sev;
          rec.tone = sev === "긴급" || sev === "높음" ? "sre" : (sev === "보통" ? "human" : "live");
        }
        if (!rec.sampleReason && s.reason) {
          rec.sampleReason = humanizeReason(s.reason);
        }
        if (rec.sampleSteps.length < 3) rec.sampleSteps.push(s);
      });
      const groups = [...groupMap.values()].sort((a, b) => (a.sevRank - b.sevRank) || (b.count - a.count));
      return {
        groups,
        sevCounts,
        uniqueResourceCount: allResources.size,
        totalSteps: steps.length
      };
    }

    function trajectoryGroupKey(tr) {
      const agents = [...new Set((tr.steps || []).map((s) => s.agent))].join(",");
      const kinds = (tr.steps || []).map((s) => s.topic || "").join("|");
      const baseTitle = String(tr.baseTitle || tr.title || "").replace(/\s*\(\d+단계\)\s*$/, "");
      return `${baseTitle}::${agents}::${kinds}::${tr.status || ""}`;
    }

    function groupTrajectoriesForDisplay(trajs) {
      const groups = [];
      const byKey = new Map();
      (trajs || []).forEach((tr) => {
        const key = trajectoryGroupKey(tr);
        let grp = byKey.get(key);
        if (!grp) {
          grp = { key, primary: tr, members: [tr] };
          byKey.set(key, grp);
          groups.push(grp);
        } else {
          grp.members.push(tr);
        }
      });
      return groups;
    }

    function computeTrajectoryMetrics(tr) {
      const steps = Array.isArray(tr.steps) ? tr.steps : [];
      const uniqueAgents = [];
      steps.forEach((s) => {
        if (s.agent && !uniqueAgents.includes(s.agent)) uniqueAgents.push(s.agent);
      });
      let handoffs = 0;
      let flagged = 0;
      let highRisk = 0;
      const tiers = new Set();
      const modes = new Set();
      steps.forEach((s, idx) => {
        if (idx > 0 && steps[idx - 1].agent !== s.agent) handoffs += 1;
        const low = `${s.topic || ""} ${s.result || ""} ${s.outcome || ""} ${s.decision || ""}`.toLowerCase();
        const isHighSev = s.severityLabel === "긴급" || s.severityLabel === "높음";
        if (isHighSev) highRisk += 1;
        if (isHighSev || s.tone === "human" || low.includes("abstain") || low.includes("hil") || low.includes("deny") || low.includes("fail") || low.includes("unavailable") || low.includes("대기") || low.includes("유보")) {
          flagged += 1;
        }
        if (s.tier && /^T[012]$/i.test(String(s.tier).trim())) tiers.add(String(s.tier).trim().toUpperCase());
        if (s.modeShortLabel) modes.add(s.modeShortLabel);
        else if (s.dur && ["shadow", "enforce", "dry_run", "advisory"].includes(String(s.dur).toLowerCase())) {
          modes.add(H.modeShort(s.dur));
        }
      });
      return {
        agents: uniqueAgents,
        handoffs,
        flagged,
        highRisk,
        started: steps[0] ? (steps[0].time || "") : "",
        tiers: [...tiers],
        modes: [...modes]
      };
    }

    function createTjDataBlock(heading, pairs, mono) {
      const valid = (pairs || []).filter((p) => p && p[1] != null && String(p[1]).trim() !== "");
      if (valid.length === 0) return null;
      const dl = createEl("dl", { className: `ag-tj-dl${mono ? " is-mono" : ""}` });
      valid.forEach(([k, v]) => {
        dl.appendChild(createEl("div", null,
          createEl("dt", { text: String(k) }),
          createEl("dd", { text: String(v) })
        ));
      });
      return createEl("section", { className: "ag-tj-block" },
        createEl("h5", { text: heading }),
        dl
      );
    }

