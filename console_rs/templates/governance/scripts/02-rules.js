    /* ── 1. Rules & Framework Controls Data (14 Rules + 5 Frameworks) ─────── */
    const RULES = [];

    const FRAMEWORKS = {};

    let activeRail = "rules-all";
    let selectedRuleId = "";
    let rulesLiveTotal = null;
    let rulesLiveActive = null;
    let rulesLiveCollected = null;
    let rulesLiveSecurity = null;
    let rulesLiveSubShield = null;
    let rulesLiveLockedMandatory = null;
    let rulesLiveSeverityFacets = null;
    let rulesLiveMandatoryTotal = null;
    let rulesLiveEnabledTotal = null;
    let rulesLiveDisabledTotal = null;
    let rulesLiveNoEvaluatorTotal = null;
    let rulesLiveEvaluatedTotal = null;
    let rulesLiveDetectedTotal = null;
    let rulesLiveDetectedSeverity = null;
    let rulesLiveWithResultTotal = null;
    let rulesLoadedRail = "rules-all";
    let rulesRequestedQuery = "";
    let rulesLoadedQuery = "";
    let rulesLiveStatusText = "";
    // True once the rule list has answered or failed. Until then nothing may read as "not measured".
    let rulesLiveSettled = false;
    const rulesListPending = () => rulesInfLoading || !rulesLiveSettled;

    function clearRuleInspector(titleText, summaryText) {
      const set = (id, text) => { const el = document.getElementById(id); if (el) el.textContent = text; };
      set("inspRuleId", "-");
      set("inspRuleTitle", titleText || "선택된 규칙 없음");
      setRuleDrawerHead(titleText || "선택된 규칙 없음", "");
      const titleEnEl = document.getElementById("inspRuleTitleEn");
      if (titleEnEl) { titleEnEl.textContent = ""; titleEnEl.hidden = true; }
      const copyBtn = document.getElementById("inspRuleCopyBtn");
      if (copyBtn) copyBtn.setAttribute("data-copy-text", "");
      clearEl(document.getElementById("inspRuleBadges"));
      // The identifiers and the result line belong to the rule that was shown before.
      document.querySelectorAll("#govRuleInspector details[data-gov-tech]").forEach((el) => el.remove());
      set("inspRuleSummary", summaryText || "실측 규칙이 로드되면 상세 평가 조건과 권장 구성이 표시됩니다.");
      set("inspRuleObjType", "-");
      set("inspRuleResource", "-");
      set("inspRuleBeforeAfter", "-");
      const srcRow = document.getElementById("inspRuleSourceRow");
      if (srcRow) srcRow.hidden = true;
      set("inspRuleCurrentState", "-");
      set("inspRuleRecommended", "-");
      set("inspRuleBenefit", "-");
      set("inspRuleVerify", "-");
      setBadgeEl(document.getElementById("inspRuleBaselineBadge"), "neutral", "미측정", false);
      const remRef = document.getElementById("inspRuleRemediationRef");
      if (remRef) remRef.hidden = true;
      const evalProps = document.getElementById("inspRuleEvalProps");
      if (evalProps) evalProps.hidden = true;
      renderGovCodeHost("inspRuleCondition", "# 선택된 규칙 없음", "auto", "규칙 기반 평가 조건");
      set("inspActState", "-");
      set("inspActPolicy", "-");
      set("inspActActors", "-");
      set("inspActAt", "-");
      clearEl(document.getElementById("inspActHistory"));
      clearEl(document.getElementById("inspRuleCitations"));
      clearEl(document.getElementById("inspRuleFindings"));
      const qBtn = document.getElementById("inspQuickToggleBtn");
      if (qBtn) qBtn.disabled = true;
    }

    function isMandatorySeverity(sev) {
      const s = String(sev || "").trim().toLowerCase();
      return s === "critical" || s === "high" || s === "sev1" || s === "sev2" || s === "p0" || s === "p1" || s === "긴급" || s === "높음";
    }
    function normalizeSeverityLabel(sev) {
      const s = String(sev || "").trim().toLowerCase();
      if (s === "critical" || s === "sev1" || s === "p0" || s === "긴급") return "긴급";
      if (s === "high" || s === "sev2" || s === "p1" || s === "높음") return "높음";
      if (s === "low" || s === "info" || s === "낮음") return "낮음";
      return "보통";
    }
    function normalizeRuleActivation(rule) {
      rule.severity = normalizeSeverityLabel(rule.severity);
      // Only Azure evaluates some collected rules. Here they are never active, whatever their severity.
      const noEvaluator = rule.evaluatorAvailable === false;
      rule.mandatoryActive = !noEvaluator && isMandatorySeverity(rule.severity);
      if (noEvaluator) {
        rule.enabled = false;
        rule.origin = "collected";
        rule.mode = "Disabled";
        rule.actState = "FDAI가 평가하지 않음 (Azure Policy에 할당해 확인)";
      } else if (rule.mandatoryActive) {
        rule.enabled = true;
        rule.origin = "active";
        if (!rule.mode || rule.mode === "Disabled" || rule.mode === "Advise") {
          rule.mode = "Enforce";
        }
        rule.actState = rule.inputNotCollected
          ? "입력을 수집하지 않아 판정하지 못함"
          : `필수 활성화 (${rule.severity} 잠금 · 비활성화 불가)`;
      } else {
        if (typeof rule.enabled !== "boolean") {
          rule.enabled = rule.origin === "active" && rule.mode !== "Disabled";
        }
        rule.origin = rule.enabled ? "active" : "collected";
        if (!rule.enabled) {
          rule.mode = "Disabled";
          rule.actState = "비활성화 (OFF · 관리자가 즉시 활성화 가능)";
        } else {
          if (!rule.mode || rule.mode === "Disabled") rule.mode = "Enforce";
          rule.actState = rule.inputNotCollected
            ? "입력을 수집하지 않아 판정하지 못함"
            : `활성화됨 (ON · ${govRuleModeKo(rule, hMode(rule.mode))} · 관리자 전환 가능)`;
        }
      }
      return rule;
    }
    RULES.forEach(normalizeRuleActivation);

    function toneForSev(sev) {
      return sev === "긴급" ? "sec" : sev === "높음" ? "sre" : "neutral";
    }
    function toneForMode(mode) {
      return mode === "Enforce" ? "live" : mode === "Shadow" ? "human" : mode === "Disabled" ? "neutral" : "neutral";
    }
    function showRuleToggleToast(message, tone, undoAction) {
      const box = document.getElementById("govRuleToggleToast");
      if (!box) return;
      clearEl(box);
      box.appendChild(mkEl("span", null, String(message || "")));
      const right = mkEl("div", { className: "toolbar-inline", style: "gap:8px" });
      if (typeof undoAction === "function") {
        const undoBtn = mkEl("button", { type: "button", className: "cs-btn cs-btn-sm" }, "되돌리기");
        undoBtn.addEventListener("click", () => {
          undoBtn.disabled = true;
          Promise.resolve(undoAction()).finally(() => { undoBtn.disabled = false; });
        });
        right.appendChild(undoBtn);
      }
      right.appendChild(mkStatusInline(tone || "live", tone === "sec" ? "정책 잠금" : tone === "sre" ? "안내" : "적용됨"));
      box.appendChild(right);
      box.hidden = false;
    }
    function updateRuleSummaryBadges() {
      const mandatoryCnt = RULES.filter((r) => r.mandatoryActive).length;
      const enabledCnt = RULES.filter((r) => r.enabled).length;
      const disabledCnt = RULES.length - enabledCnt;
      const badge = document.getElementById("govRulePolicySummaryBadge");
      const tabRules = document.getElementById("govTabCountRules");
      const railAll = document.getElementById("govRailCountAll");
      const cntDetected = document.getElementById("govCountDetected");
      const detectedText = rulesLiveDetectedTotal == null ? "-" : Number(rulesLiveDetectedTotal).toLocaleString("ko-KR");
      if (cntDetected) cntDetected.textContent = detectedText;
      const cntMand = document.getElementById("govCountMandatory");
      const cntOptOn = document.getElementById("govCountOptionalEnabled");
      const cntDis = document.getElementById("govCountDisabled");
      const railSec = document.getElementById("govRailCountSecurity");
      const railSubShield = document.getElementById("govRailCountSubShield");
      const subShieldLoadedCnt = RULES.filter((r) => r.source === "Subscription Shield" || String(r.id || "").startsWith("sub-shield.")).length;
      if (rulesLiveTotal == null) {
        setBadgeEl(badge, "neutral", rulesLiveStatusText || "운영 규칙 확인 중...", true);
        if (tabRules) tabRules.textContent = "-";
        if (railAll) railAll.textContent = "-";
        if (cntMand) cntMand.textContent = "-";
        if (cntOptOn) cntOptOn.textContent = "-";
        if (cntDis) cntDis.textContent = "-";
        if (railSec) railSec.textContent = "-";
        if (railSubShield) railSubShield.textContent = subShieldLoadedCnt > 0 ? String(subShieldLoadedCnt) : "-";
        window.__renderGovRulesVisualSummary?.();
        return;
      }
      const useLiveCounts = rulesLiveTotal != null && rulesLiveMandatoryTotal != null;
      const dispTotal = useLiveCounts ? rulesLiveTotal : RULES.length;
      const dispMand = useLiveCounts ? rulesLiveMandatoryTotal : mandatoryCnt;
      const dispEn = useLiveCounts && rulesLiveEnabledTotal != null ? rulesLiveEnabledTotal : enabledCnt;
      const dispOptOn = Math.max(0, dispEn - dispMand);
      const dispDis = useLiveCounts && rulesLiveDisabledTotal != null
        ? rulesLiveDisabledTotal
        : Math.max(0, dispTotal - dispEn);
      setBadgeEl(
        badge,
        "live",
        `필수 잠금 ${Number(dispMand).toLocaleString("ko-KR")} · 선택 활성 ${Number(dispOptOn).toLocaleString("ko-KR")} · 비활성 ${Number(dispDis).toLocaleString("ko-KR")}`,
        true
      );
      const fmtCount = (n) => Number(n).toLocaleString("ko-KR");
      // The tab counts what was found. The size of the catalog would read as a number of problems.
      if (tabRules) tabRules.textContent = rulesLiveDetectedTotal == null ? "-" : `탐지 ${detectedText}`;
      if (railAll) railAll.textContent = fmtCount(dispTotal);
      if (cntMand) cntMand.textContent = fmtCount(dispMand);
      if (cntOptOn) cntOptOn.textContent = fmtCount(dispOptOn);
      if (cntDis) cntDis.textContent = fmtCount(dispDis);
      if (rulesLiveTotal != null) {
        if (railSec && rulesLiveSecurity != null) railSec.textContent = fmtCount(rulesLiveSecurity);
        if (railSubShield) railSubShield.textContent = String(rulesLiveSubShield != null ? rulesLiveSubShield : (subShieldLoadedCnt > 0 ? subShieldLoadedCnt : "-"));
      } else {
        if (railSec) railSec.textContent = fmtCount(RULES.filter((r) => r.category === "보안").length);
        if (railSubShield) railSubShield.textContent = String(subShieldLoadedCnt > 0 ? subShieldLoadedCnt : 35);
      }
      if (typeof window.__renderGovRulesVisualSummary === "function") {
        window.__renderGovRulesVisualSummary();
      }
      if (typeof window.__renderGovRulesSideRail === "function") {
        window.__renderGovRulesSideRail();
      }
    }

    const inFlightRuleToggles = new Set();
    async function toggleRuleActivation(ruleId, desiredEnabled, customReason, trigger) {
      const rule = RULES.find((r) => r.id === ruleId);
      if (!rule || rule.evaluatorAvailable === false || inFlightRuleToggles.has(ruleId)) return;
      if (rule.mandatoryActive && !desiredEnabled) {
        const msg = (rule.lockedMandatory || rule.activationPolicy === "locked_constitutional_floor")
          ? `${rule.id} 규칙은 헌법적 절대 잠금(locked_constitutional_floor) 대상으로 비활성화 및 예외 생성이 영구 차단됩니다.`
          : `${rule.id} (${rule.severity}) 규칙은 Critical/High 필수 활성화 정책에 따라 비활성화할 수 없습니다.`;
        showRuleToggleToast(msg, "sec");
        const fb = document.getElementById("inspActFeedback");
        if (fb) {
          fb.style.color = "var(--sig-sec-text)";
          fb.textContent = msg;
          fb.hidden = false;
        }
        return;
      }
      inFlightRuleToggles.add(ruleId);
      const epoch = governanceDataEpoch;
      const prevEnabled = Boolean(rule.enabled);
      const nextMode = desiredEnabled ? (rule.mode === "Shadow" ? "Shadow" : "Enforce") : "Disabled";
      const reasonText = (customReason || "").trim() || (desiredEnabled ? "관리자 확인 후 활성화" : "관리자 확인 후 비활성화");
      try {
        const accepted = await confirmGovernanceAction(
          trigger || document.getElementById("inspQuickToggleBtn"),
          `${rule.id} · ${desiredEnabled ? "활성화" : "비활성화"} 검토`,
          `탐지 정책의 활성 상태를 ${desiredEnabled ? "ON" : "OFF"}으로 저장합니다. 비활성화하면 이 규칙의 탐지가 중단될 수 있습니다. 서버 권한 검증과 독립 재조회가 필요합니다. ${reasonText}`,
          () => {
            const current = RULES.find((r) => r.id === ruleId);
            return epoch === governanceDataEpoch && current && Boolean(current.enabled) === prevEnabled
              && (trigger?.id !== "inspQuickToggleBtn" || selectedRuleId === ruleId);
          }
        );
        if (!accepted) return;
        let persistMsg = "";
        {
          const resp = await fetch(`/api/v1/governance/rules/${encodeURIComponent(rule.id)}/activation`, {
            method: "PATCH",
            headers: { "Content-Type": "application/json", Accept: "application/json" },
            body: JSON.stringify({ enabled: desiredEnabled, mode: nextMode, severity: rule.severity, reason: reasonText })
          });
          const payload = await resp.json();
          if (!resp.ok || !governanceMutationPersisted(payload)) {
            throw new Error(`Rule activation persistence was not confirmed (HTTP ${resp.status}).`);
          }
          const detailRb = await fetch(`/api/v1/governance/rules/${encodeURIComponent(rule.id)}`, { cache: "no-store", headers: { Accept: "application/json" } });
          const detailObs = detailRb.ok ? await detailRb.json().catch(() => null) : null;
          let current = detailObs?.measurement_state === "measured" && detailObs?.data?.rule ? detailObs.data.rule : null;
          if (!current || current.enabled !== desiredEnabled) {
            const readback = await fetch(`/api/v1/governance/rules?limit=200&view=summary&search=${encodeURIComponent(rule.id)}`, { cache: "no-store", headers: { Accept: "application/json" } });
            const observed = await readback.json();
            const rows = observed?.data?.rules || observed?.data?.items || [];
            current = (readback.ok && observed.measurement_state === "measured" && Array.isArray(rows))
              ? rows.find((r) => (r.id || r.rule_id) === rule.id)
              : null;
          }
          if (!current || current.enabled !== desiredEnabled) {
            throw new Error("Rule activation readback is unavailable or mismatched.");
          }
          window.__govRulesPageCache?.clear();
          persistMsg = "운영 원장 저장 · 독립 재조회 일치";
        }
        if (epoch !== governanceDataEpoch) return;
        const currentRule = RULES.find((r) => r.id === ruleId);
        if (!currentRule) {
          showRuleToggleToast("변경 대상이 현재 목록에 없습니다. 원장을 새로 조회하세요.", "sre");
          return;
        }
        currentRule.enabled = desiredEnabled;
        currentRule.mode = nextMode;
        normalizeRuleActivation(currentRule);
        currentRule.actAt = "방금 전";
        renderRulesTable();
        const summaryMsg = `${rule.id} → ${desiredEnabled ? "활성화(ON)" : "비활성화(OFF)"} 확인 · ${persistMsg}`;
        showRuleToggleToast(summaryMsg, "live", !desiredEnabled && prevEnabled ? () => toggleRuleActivation(rule.id, true, "비활성화 되돌리기 확인") : null);
        const fb = document.getElementById("inspActFeedback");
        if (fb) { fb.textContent = summaryMsg; fb.hidden = false; }
      } catch (error) {
        console.error("Governance rule activation could not be verified.", error);
        if (epoch !== governanceDataEpoch) return;
        const message = "변경 완료를 확인하지 못했습니다. 현재 화면 상태를 유지합니다. 원장을 새로 조회해 저장 여부를 확인하세요.";
        showRuleToggleToast(message, "sec");
        const fb = document.getElementById("inspActFeedback");
        if (fb) { fb.textContent = message; fb.hidden = false; }
      } finally {
        inFlightRuleToggles.delete(ruleId);
      }
    }

    function safeExternalHttpsUrl(raw) {
      const s = String(raw || "").trim();
      return /^https:\/\/[^\s"'<>]+$/i.test(s) ? s : "";
    }

    function renderObservationEvidenceList(findEl, obsEv, opts) {
      if (!findEl) return false;
      if (!obsEv || typeof obsEv !== "object") return false;
      const tier = String(obsEv.observability_tier || "");
      const agent = hActor(obsEv.observed_by_agent || "fdai.pantheon.huginn");
      const sum = obsEv.summary || {};
      const matched = Array.isArray(obsEv.matched_resources) ? obsEv.matched_resources : [];
      const tierLabelMap = {
        auto_observed: "에이전트 자동 관측 완료",
        partially_observed: "리소스 식별 · 일부 속성 관측 대기",
        unobservable_manual: "자동 관측 불가 · 최소 확인 인터뷰 대상",
        not_in_scope: "구독 내 해당 리소스 없음"
      };
      const tierToneMap = {
        auto_observed: Number(sum.violated_count || 0) > 0 ? "sec" : "live",
        partially_observed: "human",
        unobservable_manual: "human",
        not_in_scope: "neutral"
      };
      const headerLi = mkEl("li", { className: "gov-timeline-item" });
      const headRow = mkEl("div", { style: "display:flex;align-items:center;justify-content:space-between;gap:8px;flex-wrap:wrap" });
      headRow.appendChild(mkEl("strong", null, `${agent} · ${tierLabelMap[tier] || "관측 결과"}`));
      headRow.appendChild(mkStatusInline(tierToneMap[tier] || "neutral", `대상 ${Number(sum.matched_total || matched.length)}개`));
      headerLi.appendChild(headRow);
      const checkedTxt = obsEv.last_checked_at ? `최근 확인 ${hTimestamp(obsEv.last_checked_at)}` : "인벤토리 스냅샷 기준";
      headerLi.appendChild(mkEl(
        "span",
        { className: "cell-muted" },
        [["위반", sum.violated_count], ["준수", sum.compliant_count], ["보류", sum.abstained_count]]
          .filter(([, n]) => n !== undefined && n !== null)
          .map(([label, n]) => `${label} ${Number(n)}건`)
          .concat(checkedTxt)
          .join(" · ")
      ));
      const scopeReason = String(obsEv.scope_reason_ko || "").trim();
      if (scopeReason) {
        headerLi.appendChild(mkEl(
          "span",
          { className: "cell-muted", style: "display:block;margin-top:4px;color:var(--cs-text)" },
          scopeReason
        ));
      }
      if (opts && opts.ruleId) {
        const verifyBtn = mkEl("button", {
          type: "button",
          className: "cs-btn cs-btn-sm",
          style: "margin-top:6px;align-self:flex-start"
        }, "에이전트 재확인 요청");
        const verifyFb = mkEl("span", { className: "cell-muted", style: "font-size:12px;margin-top:4px", hidden: true });
        verifyBtn.addEventListener("click", async () => {
          verifyBtn.disabled = true;
          verifyFb.hidden = false;
          verifyFb.textContent = "에이전트 관측 재확인 요청을 기록하는 중...";
          try {
            const headers = { "Idempotency-Key": `gov-rule-verify-${Date.now()}` };
            if (window.fdaiV1Live && typeof window.fdaiV1Live.getAuthHeaders === "function") {
              Object.assign(headers, window.fdaiV1Live.getAuthHeaders() || {});
            }
            const resp = await fetch(`/api/v1/governance/rules/${encodeURIComponent(opts.ruleId)}/request-verify`, {
              method: "POST",
              credentials: "same-origin",
              headers
            });
            const body = await resp.json().catch(() => ({}));
            if (resp.status === 401) {
              verifyFb.textContent = "인증이 필요합니다. 운영자 토큰 또는 로그인 세션을 확인하세요.";
            } else if (resp.ok && body.persisted) {
              verifyFb.textContent = `${hActor(body.data?.request?.assigned_agent || obsEv.observed_by_agent)} 관측 재확인 큐에 등록되었습니다 (조회 전용).`;
            } else {
              verifyFb.textContent = String(body?.error?.message || "에이전트 재확인 요청 기록에 실패했습니다.");
            }
          } catch (_err) {
            verifyFb.textContent = "네트워크 오류로 재확인 요청을 보내지 못했습니다.";
          } finally {
            verifyBtn.disabled = false;
          }
        });
        headerLi.appendChild(verifyBtn);
        headerLi.appendChild(verifyFb);
      }
      findEl.appendChild(headerLi);

      if (matched.length) {
        const verdictLabel = {
          violated: ["sec", "위반"],
          compliant: ["live", "준수"],
          abstained: ["sre", "보류"],
          observed: ["neutral", "관측됨"],
          candidate: ["human", "확인 후보"]
        };
        matched.forEach((m) => {
          const li = mkEl("li", { className: "gov-timeline-item" });
          const top = mkEl("div", { style: "display:flex;align-items:center;justify-content:space-between;gap:8px;flex-wrap:wrap" });
          const link = mkEl("a", {
            href: m.ontology_link || `/governance/ontology?item=${encodeURIComponent(m.resource_id || "")}`,
            className: "gov-source-link",
            style: "font-weight:600;font-size:12.5px"
          }, String(m.name || m.resource_id || "-"));
          top.appendChild(link);
          const vMeta = verdictLabel[m.verdict] || ["neutral", String(m.verdict || "관측")];
          top.appendChild(mkStatusInline(vMeta[0], vMeta[1]));
          li.appendChild(top);
          const sameName = String(m.resource_group || "").toLowerCase() === String(m.name || "").toLowerCase();
          // The badge already says the verdict.
          const reason = /^에이전트 실측 (기준 준수|위반 감지)$/.test(String(m.reason_ko || "").trim()) ? "" : m.reason_ko;
          const metaParts = [hResourceType(m.resource_type || ""), sameName ? "" : m.resource_group || "", reason || ""].filter(Boolean);
          li.appendChild(mkEl("span", { className: "cell-muted" }, metaParts.join(" · ")));
          findEl.appendChild(li);
        });
        if (obsEv.truncated) {
          const moreLi = mkEl("li", { className: "gov-timeline-item" });
          moreLi.appendChild(mkEl("span", { className: "cell-muted" }, `외 추가 관련 리소스 ${Math.max(0, Number(sum.matched_total || 0) - matched.length)}개는 온톨로지 그래프에서 전체 확인할 수 있습니다.`));
          findEl.appendChild(moreLi);
        }
      } else if (tier === "not_in_scope") {
        const li = mkEl("li", { className: "gov-timeline-item" });
        li.appendChild(mkEl("strong", null, "구독 인벤토리 매칭 리소스 0개"));
        li.appendChild(mkEl("span", { className: "cell-muted" }, "현재 연결된 구독에 해당 리소스 유형이 없어 별도 조치·인터뷰가 필요하지 않습니다."));
        findEl.appendChild(li);
      }
      return true;
    }

    /* <fdai-inspector-rule> */
    // The rule the detail pane shows, or "" while it shows a CVE, control or policy document.
    let inspectorRuleId = "";
    function setInspectorRule(id) {
      inspectorRuleId = id || "";
      ["inspRuleCopyJsonBtn", "inspRuleChecklistBtn"].forEach((btnId) => {
        const btn = document.getElementById(btnId);
        if (btn) btn.hidden = !inspectorRuleId;
      });
    }
    // The rule list also reloads behind other tabs. Then the detail pane belongs to the open tab.
    function ruleListOwnsInspector() {
      return !document.getElementById("govRulesCatalogPane")?.hidden;
    }
    /* </fdai-inspector-rule> */

    // Action IDs inside a sentence become the action's name; the ID stays in the tracking section.
    function govNamedRemediations(text) {
      const src = String(text || "");
      if (!isGovEnglishLocale()) {
        return src.replace(/remediate\.[a-z0-9-]+/g, (id) => `'${hRemediation(id).replace(/ 조치$/, "")}'`);
      }
      return src.replace(/`?(remediate\.[a-z0-9-]+)`?/g, (whole, id) => {
        const name = window.fdaiV1I18n?.translate?.(hRemediation(id)) || "";
        return !name || /[가-힣]/.test(name) || name === id ? whole : `'${name}'`;
      });
    }

    // A Korean catalog sentence on the English screen: the catalog's English, a translation, or `fallback`.
    // The catalog ends some sentences with an evaluation snapshot of raw resource paths. The results card
    // already lists those resources by name, so the snapshot is left out.
    function govRuleTextFor(ko, fallback, catalogEn) {
      const plain = (raw) => String(raw || "").replace(/\s*\[(?:실제 운영 평가 현황|Live evaluation):[\s\S]*$/, "");
      const src = plain(ko);
      if (!isGovEnglishLocale()) return src;
      if (catalogEn) return plain(catalogEn);
      if (!/[가-힣]/.test(src)) return src;
      const en = window.fdaiV1I18n?.translate?.(src) || src;
      return /[가-힣]/.test(en) ? fallback : src;
    }

    // What the agents measured, as one sentence. Empty when nothing was judged.
    function govObservedResultKo(ev) {
      const sum = ev?.summary || {};
      const bad = Number(sum.violated_count || 0);
      const ok = Number(sum.compliant_count || 0);
      if (bad > 0) return `지금 리소스 ${bad}개가 이 기준을 어기고 있습니다.`;
      if (ok > 0) return `확인한 리소스 ${ok}개가 모두 이 기준을 지킵니다.`;
      if (ev?.observability_tier === "unobservable_manual") return "자동으로 확인할 수 없어 담당자 확인이 필요합니다.";
      if (ev?.observability_tier === "not_in_scope") return "연결된 구독에 해당하는 리소스가 없습니다.";
      return "";
    }

    // The drawer is named after the item it shows; `result` is what the last evaluation found.
    function setRuleDrawerHead(title, result) {
      const aside = document.getElementById("govRuleInspector");
      if (aside && title) aside.setAttribute("aria-label", title);
      setGovInspectorTitle(aside, title);
      const el = document.getElementById("inspRuleResult");
      if (el) {
        el.textContent = result || "";
        el.hidden = !result;
      }
    }

    function renderInspectorRule(rule) {
      if (!rule) return;
      selectedRuleId = rule.id;
      setInspectorRule(rule.id);
      const set = (id, text) => { const el = document.getElementById(id); if (el) el.textContent = text; };
      const setRich = (id, text) => {
        const el = document.getElementById(id);
        if (!el) return;
        const val = String(text ?? "");
        if (typeof window.fdaiRenderInlineCodeText === "function") {
          window.fdaiRenderInlineCodeText(el, val);
        } else {
          el.textContent = val;
        }
      };
      set("inspRuleId", rule.id);
      const isEn = isGovEnglishLocale();
      const primaryTitle = isEn ? (rule.titleEn || rule.title || rule.id) : (rule.titleKo || rule.title || rule.id);
      set("inspRuleTitle", primaryTitle);
      const ruleBo = rule.baselineOutcomes;
      setRuleDrawerHead(primaryTitle, rule.inputNotCollected
        ? "이 규칙이 판정에 쓰는 값을 아직 수집하지 않아 결과를 낼 수 없습니다."
        : ruleBo?.evaluated
        ? (ruleBo.violated > 0
          ? `지금 리소스 ${ruleBo.violated}개가 이 규칙을 어기고 있습니다.`
          : (ruleBo.compliant > 0 ? "마지막 평가에서 어긴 리소스가 없었습니다." : "판단할 근거가 부족해 평가를 보류했습니다."))
        : (govObservedResultKo(rule.observationEvidence) || "아직 평가 결과가 없습니다."));
      const enEl = document.getElementById("inspRuleTitleEn");
      if (enEl) {
        const rawEn = String(rule.titleEn || "").trim();
        if (!isEn && rawEn && rawEn !== primaryTitle && rawEn !== rule.id) {
          enEl.textContent = rawEn;
          enEl.hidden = false;
        } else {
          enEl.textContent = "";
          enEl.hidden = true;
        }
      }
      const copyBtn = document.getElementById("inspRuleCopyBtn");
      if (copyBtn) copyBtn.setAttribute("data-copy-text", rule.id);
      const badgesEl = document.getElementById("inspRuleBadges");
      if (badgesEl) {
        clearEl(badgesEl);
        if (rule.inputNotCollected) {
          badgesEl.appendChild(mkStatusInline("neutral", "입력을 수집하지 않음"));
        } else if (rule.lockedMandatory || rule.activationPolicy === "locked_constitutional_floor") {
          badgesEl.appendChild(mkStatusInline("sec", "절대 잠금 (비활성화·예외 불가)"));
        } else if (rule.source === "Subscription Shield" && rule.exemptionAllowed) {
          badgesEl.appendChild(mkStatusInline("live", "필수 활성 (기한부 담당자 승인 예외 허용)"));
        } else {
          badgesEl.appendChild(mkStatusInline(rule.enabled ? "live" : "neutral", rule.enabled ? (rule.mandatoryActive ? "필수 활성 (ON)" : "활성 (ON)") : (rule.evaluatorAvailable === false ? "FDAI 평가기 없음" : "비활성 (OFF)")));
        }
        if (rule.detectOnly && !rule.inputNotCollected) {
          badgesEl.appendChild(mkStatusInline("human", "탐지만 함: 조치는 사람이 합니다"));
        } else {
          badgesEl.appendChild(mkStatusInline(rule.inputNotCollected ? "neutral" : toneForMode(rule.mode), govRuleModeKo(rule, hMode(rule.mode))));
        }
        badgesEl.appendChild(mkStatusInline(toneForSev(rule.severity), rule.severity));
        badgesEl.appendChild(mkEl("span", { className: "cell-muted", style: "font-size:12px" }, `${rule.category} · ${rule.source === "Subscription Shield" ? "구독 보안 가드" : rule.source}`));
      }
      setRich("inspRuleSummary", govRuleTextFor(rule.descriptionKo || rule.summary, rule.descriptionEn || rule.descriptionKo));
      const resKoLabel = hResourceType(rule.resLabel);
      // The category is in the badge line above and the resource type in the next row.
      set("inspRuleObjType", resKoLabel);
      const objTypeRow = document.getElementById("inspRuleObjTypeRow");
      if (objTypeRow) objTypeRow.hidden = true;
      const resEl = document.getElementById("inspRuleResource");
      if (resEl) {
        clearEl(resEl);
        resEl.appendChild(mkEl("img", { src: safeAssetPath(rule.icon), width: "16", height: "16", alt: "" }));
        resEl.appendChild(document.createTextNode(resKoLabel));
      }
      set("inspRuleBeforeAfter", hRemediation(rule.remediationAction || rule.beforeAfter));
      const inspCard1 = document.getElementById("inspRuleSummary")?.closest(".insp-card");
      renderInspectorTechDetails(inspCard1, [
        ["규칙 ID", rule.id],
        ["원본 ObjectType", rule.objType],
        ["원본 리소스 유형", rule.resLabel],
        ["원본 교정 액션", rule.remediationAction || ""],
        ["교정 템플릿 참조", rule.remediationTemplateRef || ""],
        ["평가 속성", rule.evaluatedProperties || ""],
        ["관련 신호", rule.triggerSignals || ""],
        ["원본 변경 주체", rule.actActors || ""]
      ], "inspRuleTechDetails");
      // An open drawer sits under <body>, outside the panel.
      const rulePanel = document.getElementById("govRuleInspector");
      const ruleOntoLink = rulePanel?.querySelector('a[href*="/governance/ontology"]');
      if (ruleOntoLink) ruleOntoLink.setAttribute("href", selBuildUrl("ontology", rule.resLabel || rule.id));
      const ruleBlastLink = rulePanel?.querySelector('a[href*="/governance/blast-radius"]');
      if (ruleBlastLink) ruleBlastLink.setAttribute("href", selBuildUrl("blast-radius", rule.resLabel || rule.id));

      const srcRow = document.getElementById("inspRuleSourceRow");
      const srcLink = document.getElementById("inspRuleSourceLink");
      const safeUrl = safeExternalHttpsUrl(rule.sourceUrl);
      if (srcRow && srcLink) {
        srcRow.hidden = !safeUrl;
        if (safeUrl) srcLink.setAttribute("href", safeUrl);
      }

      const guideCard = document.getElementById("inspRuleGuidanceCard");
      const benCard = document.getElementById("inspRuleBenefitCard");
      if (guideCard) guideCard.hidden = false;
      if (benCard) benCard.hidden = false;
      const activationTitle = document.querySelector("#inspActivationBlock > .insp-title");
      if (activationTitle) activationTitle.textContent = "규칙 켜기 · 끄기";
      set("inspRuleGuidanceTitle", "위반 조건과 권장 설정");
      set("inspRuleCurrentStateLabel", "위반으로 보는 조건");
      set("inspRuleRecommendedLabel", "권장 설정");

      const bo = rule.baselineOutcomes || null;
      const baseBadge = document.getElementById("inspRuleBaselineBadge");
      if (baseBadge) {
        let tone = "neutral";
        let label = "기준선 미평가";
        if (bo && bo.evaluated) {
          if (bo.violated > 0) {
            tone = "sec";
            label = `운영 위반 ${bo.violated}건 · 준수 ${bo.compliant}건`;
          } else if (bo.compliant > 0) {
            tone = "live";
            label = `운영 준수 ${bo.compliant}건 · 위반 0건`;
          } else {
            tone = "sre";
            label = `운영 보류 ${bo.abstained}건`;
          }
        }
        baseBadge.title = bo?.not_evaluated_reason_ko || "";
        baseBadge.className = `cs-badge tone-${tone}`;
        const dot = document.createElement("span");
        dot.className = "cs-dot";
        baseBadge.replaceChildren(dot, document.createTextNode(label));
      }
      const notEvaluated = bo && !bo.evaluated && bo.not_evaluated_reason_ko ? `미평가: ${bo.not_evaluated_reason_ko}` : "";
      setRich("inspRuleCurrentState", govRuleTextFor(
        notEvaluated || rule.currentStateKo || `${rule.resLabel} 리소스가 '${rule.titleKo || rule.title}' 기준을 충족하지 못할 때 위반으로 탐지됩니다.`,
        notEvaluated ? "FDAI does not evaluate this rule yet." : `A resource counts as a violation when it does not meet '${rule.titleEn || rule.id}'.`,
        notEvaluated ? "" : rule.currentStateEn
      ));
      setRich("inspRuleRecommended", govRuleTextFor(
        govNamedRemediations(rule.recommendedConfigKo || rule.beforeAfter),
        `${hRemediation(rule.remediationAction || rule.beforeAfter)}`,
        govNamedRemediations(rule.recommendedConfigEn)
      ));
      const remRefEl = document.getElementById("inspRuleRemediationRef");
      if (remRefEl) {
        remRefEl.textContent = "";
        remRefEl.hidden = true;
      }
      const verifyDefault = "다음 인벤토리 스냅샷 재평가에서 준수(Compliant) 전환 여부를 확인합니다.";
      const benefitText = govRuleTextFor(rule.benefitKo, "", rule.benefitEn);
      setRich("inspRuleBenefit", benefitText);
      const benefitBox = document.getElementById("inspRuleBenefit")?.closest(".gov-guide-box");
      if (benefitBox) benefitBox.hidden = !benefitText;
      setRich("inspRuleVerify", govRuleTextFor(rule.verifyKo || verifyDefault, verifyDefault, rule.verifyEn));
      const evalEl = document.getElementById("inspRuleEvalProps");
      if (evalEl) {
        evalEl.textContent = "";
        evalEl.hidden = true;
      }

      const codeCard = document.getElementById("inspRuleCondition")?.closest(".insp-card");
      if (codeCard) codeCard.hidden = false;
      set("inspCodeTitle", "평가 조건 원문");
      renderGovCodeHost("inspRuleCondition", rule.condition || "# 정의된 평가 조건 없음", "auto", "규칙 기반 평가 조건");

      const actBlock = document.getElementById("inspActivationBlock");
      if (actBlock) actBlock.hidden = false;
      const ivCard = document.getElementById("inspAssessmentInterviewCard");
      if (ivCard) ivCard.hidden = true;
      set("inspActState", rule.actState);
      // An always-on rule says so once, in the state row.
      const policyRow = document.getElementById("inspActPolicyRow");
      if (policyRow) policyRow.hidden = Boolean(rule.mandatoryActive);
      set("inspActPolicy", rule.mandatoryActive ? "필수 활성화 (긴급·높음: 비활성화 불가)" : "선택 관리 (보통·낮음: 관리자 ON/OFF 전환 가능)");
      const actorRaw = String(rule.actActors || "").trim();
      const actorDisplay = ["mandatory-policy", "subscription-security-policy"].includes(actorRaw)
        ? "필수 보호 정책"
        : (actorRaw === "catalog-projection" || actorRaw === "system-policy" ? "기본 운영 정책" : actorRaw);
      set("inspActActors", actorDisplay);
      set("inspActAt", rule.actAt);

      if (rule.detailLoaded === false && typeof fetchLazyRuleDetail === "function") {
        fetchLazyRuleDetail(rule);
      }

      const quickBtn = document.getElementById("inspQuickToggleBtn");
      const quickHint = document.getElementById("inspQuickToggleHint");
      if (quickBtn) {
        if (rule.origin === "candidate" || String(rule.id || "").startsWith("rc-")) {
          quickBtn.disabled = false;
          quickBtn.setAttribute("data-action-id", "govCandidatePromoteBtn");
          quickBtn.textContent = "실제 적용 심사 열기 (담당자 승인 필요)";
          quickBtn.className = "cs-btn cs-btn-sm cs-btn-accent";
        } else if (rule.lockedMandatory || rule.activationPolicy === "locked_constitutional_floor") {
          quickBtn.disabled = true;
          quickBtn.removeAttribute("data-action-id");
          quickBtn.textContent = "항상 켜짐 (끌 수 없음)";
          quickBtn.className = "cs-btn cs-btn-sm";
        } else if (rule.evaluatorAvailable === false) {
          quickBtn.disabled = true;
          quickBtn.removeAttribute("data-action-id");
          quickBtn.textContent = "켤 수 없음 (FDAI 평가기 없음)";
          quickBtn.className = "cs-btn cs-btn-sm";
        } else if (rule.mandatoryActive) {
          quickBtn.disabled = true;
          quickBtn.removeAttribute("data-action-id");
          quickBtn.textContent = "필수 활성 잠금 (기한부 담당자 승인 예외만 허용)";
          quickBtn.className = "cs-btn cs-btn-sm";
        } else if (rule.enabled) {
          quickBtn.disabled = false;
          quickBtn.removeAttribute("data-action-id");
          quickBtn.textContent = "규칙 끄기";
          quickBtn.className = "cs-btn cs-btn-sm";
        } else {
          quickBtn.disabled = false;
          quickBtn.removeAttribute("data-action-id");
          quickBtn.textContent = "규칙 켜기";
          quickBtn.className = "cs-btn cs-btn-sm cs-btn-accent";
        }
      }
      if (quickHint) {
        quickHint.textContent = rule.mandatoryActive || rule.evaluatorAvailable === false ? "" : "영향 검토 → 별도 확인 → 저장 상태 재조회";
      }

      const histEl = document.getElementById("inspActHistory");
      if (histEl) {
        clearEl(histEl);
        (rule.history || []).forEach((h) => {
          const li = mkEl("li", { className: "gov-timeline-item" });
          li.appendChild(mkEl("strong", null, String(h.title || "")));
          li.appendChild(mkEl("span", { className: "cell-muted" }, String(h.meta || "")));
          histEl.appendChild(li);
        });
      }
      const fb = document.getElementById("inspActFeedback");
      if (fb) fb.hidden = true;

      set("inspCiteTitle", "평가 결과와 해당 리소스");
      const citeEl = document.getElementById("inspRuleCitations");
      if (citeEl) {
        clearEl(citeEl);
        if (rule.citations && rule.citations.length) {
          rule.citations.forEach((c) => {
            citeEl.appendChild(mkEl("button", { type: "button", className: "gov-chip-btn", "data-jump-fw": String(c.fw || "") }, String(c.id || "")));
          });
        }
        citeEl.hidden = !citeEl.childElementCount;
      }

      const findEl = document.getElementById("inspRuleFindings");
      if (findEl) {
        clearEl(findEl);
        if (rule.findings && rule.findings.length) {
          rule.findings.forEach((f) => {
            const li = mkEl("li", { className: "gov-timeline-item" });
            li.appendChild(mkEl("strong", null, String(f.res || "")));
            li.appendChild(mkEl("span", { className: "cell-muted" }, String(f.meta || "")));
            findEl.appendChild(li);
          });
        } else if (rule.observationEvidence && renderObservationEvidenceList(findEl, rule.observationEvidence, { ruleId: rule.id })) {
          // Rendered real agent observation & matched ontology resources
        } else if (bo && bo.evaluated) {
          const li0 = mkEl("li", { className: "gov-timeline-item" });
          li0.appendChild(mkEl("strong", null, `운영 기준선 평가 집계 (${bo.total_evaluated}건)`));
          li0.appendChild(mkEl("span", { className: "cell-muted" }, `위반 ${bo.violated}건 · 준수 ${bo.compliant}건 · 보류 ${bo.abstained}건`));
          findEl.appendChild(li0);
          const samples = Array.isArray(bo.sample_violated_resources) ? bo.sample_violated_resources : [];
          samples.forEach((s) => {
            const resRef = String(s || "").trim();
            if (!resRef) return;
            const li = mkEl("li", { className: "gov-timeline-item" });
            const link = mkEl("a", {
              href: `/governance/ontology?item=${encodeURIComponent(resRef)}&tab=instances`,
              className: "insp-action-item",
              style: "padding:4px 8px;min-height:28px"
            });
            link.appendChild(mkEl("span", { style: "min-width:0;overflow-wrap:anywhere" }, shortRefName(resRef)));
            link.appendChild(mkEl("span", { className: "cell-muted", style: "flex:0 0 auto;font-size:12px" }, "위반 · 열기"));
            li.appendChild(link);
            findEl.appendChild(li);
          });
        } else {
          const li = mkEl("li", { className: "gov-timeline-item" });
          li.appendChild(mkEl("strong", null, "기준선 평가 결과 대기 중"));
          li.appendChild(mkEl("span", { className: "cell-muted" }, "다음 인벤토리 수집 주기에서 규칙 기반 평가가 수행됩니다."));
          findEl.appendChild(li);
        }
      }
    }

    function renderInspectorControl(fwKey, ctrl) {
      setInspectorRule("");
      govFwShownKey = `${fwKey}:${ctrl.id}`;
      const set = (id, text) => { const el = document.getElementById(id); if (el) el.textContent = text; };
      const isEn = isGovEnglishLocale();
      const dispTitle = isEn ? (ctrl.titleEn || ctrl.title || ctrl.id) : (ctrl.titleKo || ctrl.title || ctrl.id);
      const dispDomain = isEn ? (ctrl.domainEn || ctrl.domain || "General") : (ctrl.domainKo || ctrl.domain || "일반 기준");
      const dispGuidance = isEn ? (ctrl.guidanceEn || ctrl.guidance || "") : (ctrl.guidanceKo || ctrl.guidance || "");
      set("inspRuleId", ctrl.id);
      set("inspRuleTitle", dispTitle);
      setRuleDrawerHead(dispTitle, govObservedResultKo(ctrl.observationEvidence) || "아직 평가 결과가 없습니다.");
      const enEl = document.getElementById("inspRuleTitleEn");
      if (enEl) {
        enEl.textContent = "";
        enEl.hidden = true;
      }
      const copyBtn = document.getElementById("inspRuleCopyBtn");
      if (copyBtn) copyBtn.setAttribute("data-copy-text", ctrl.id);
      const badgesEl = document.getElementById("inspRuleBadges");
      if (badgesEl) {
        clearEl(badgesEl);
        badgesEl.appendChild(mkStatusInline(ctrl.tone || "neutral", ctrl.status));
        badgesEl.appendChild(mkEl("span", { className: "cell-muted", style: "font-size:12px" }, `${dispDomain} · ${ctrl.cov}`));
      }
      set("inspRuleSummary", dispGuidance);
      set("inspRuleObjType", "프레임워크 통제 기준 · " + fwKey.replace("fw-", "").toUpperCase());
      const ctrlTypeRow = document.getElementById("inspRuleObjTypeRow");
      if (ctrlTypeRow) ctrlTypeRow.hidden = false;
      const cveDet = ctrl.cveDetail || null;
      const obsMatched = Array.isArray(ctrl.observationEvidence?.matched_resources)
        ? ctrl.observationEvidence.matched_resources
        : [];
      const obsMatchedTotal = Number(ctrl.observationEvidence?.summary?.matched_total || obsMatched.length || 0);
      const resEl = document.getElementById("inspRuleResource");
      if (resEl) {
        if (cveDet) {
          const prodName = String(cveDet.primary_product_name || dispDomain);
          resEl.textContent = cveDet.runtime_detected
            ? (isEn ? `${prodName} · Runtime scanner detected` : `${prodName} · 런타임 스캐너 실측 탐지`)
            : (obsMatchedTotal > 0
              ? (isEn ? `${prodName} · ${obsMatchedTotal} ontology candidates` : `${prodName} · 구독 온톨로지 후보 ${obsMatchedTotal}개`)
              : (ctrl.assessmentState === "not_in_scope"
                ? (isEn ? `${prodName} · 0 matching resources in subscription` : `${prodName} · 구독 내 해당 리소스 0개`)
                : (isEn ? `${prodName} · No auto-mapped resources` : `${prodName} · 자동 매핑 리소스 없음`)));
        } else {
          resEl.textContent = obsMatchedTotal > 0
            ? (isEn ? `${dispDomain} · ${obsMatchedTotal} observed resources` : `${dispDomain} · 관측 리소스 ${obsMatchedTotal}개`)
            : (isEn ? `All resources in ${dispDomain}` : `${dispDomain} 영역 전체 리소스`);
        }
      }
      if (cveDet) {
        const cvssVal = Number(cveDet.cvss_base_score || 0);
        const cvssTxt = cvssVal > 0 ? `CVSS ${cvssVal.toFixed(1)}` : (isEn ? "CVSS N/A" : "CVSS 미기재");
        const slaTxt = isEn
          ? String(cveDet.kev_sla_tier || "standard").replace(/_/g, " ")
          : String(cveDet.kev_sla_ko || "표준 조치");
        const sampleNames = obsMatched.slice(0, 3).map((r) => String(r.name || r.resource_id || "")).filter(Boolean);
        const sampleLabel = cveDet.runtime_detected
          ? (isEn ? "Target" : "탐지 대상")
          : (isEn ? "Candidates" : "후보");
        set(
          "inspRuleBeforeAfter",
          sampleNames.length
            ? `${cvssTxt} · ${slaTxt} · ${sampleLabel}: ${sampleNames.join(", ")}`
            : `${cvssTxt} · ${slaTxt}`
        );
      } else {
        set("inspRuleBeforeAfter", ctrl.citing.length
          ? (isEn ? `Check the ${ctrl.citing.length} linked rule${ctrl.citing.length === 1 ? "" : "s"} below` : `아래 연결된 탐지 규칙 ${ctrl.citing.length}건 확인`)
          : (isEn ? "See the official document for the fix" : "공식 문서에서 조치 방법 확인"));
      }
      const srcRow = document.getElementById("inspRuleSourceRow");
      const srcLink = document.getElementById("inspRuleSourceLink");
      const safeUrl = safeExternalHttpsUrl(ctrl.sourceUrl);
      const rawOps = cveDet && typeof cveDet.operations_link === "string" ? cveDet.operations_link : "";
      const safeOpsLink = rawOps.length > 1 && rawOps.charAt(0) === "/" && !/^\/[\t\r\n]*[\\/]/.test(rawOps) ? rawOps : "";
      const targetHref = safeUrl || (cveDet?.runtime_detected ? safeOpsLink : "");
      if (srcRow && srcLink) {
        srcRow.hidden = !targetHref;
        if (targetHref) {
          srcLink.setAttribute("href", targetHref);
          if (!safeUrl && safeOpsLink) {
            srcLink.removeAttribute("target");
          } else {
            srcLink.setAttribute("target", "_blank");
          }
        }
      }
      renderInspectorTechDetails(document.getElementById("inspRuleSummary")?.closest(".insp-card"), [
        ["기준 ID", ctrl.id],
        ["연결된 규칙 ID", (ctrl.citing || []).join(", ")]
      ], "inspRuleTechDetails");
      // The status is in the badge and the guidance is the summary, so this card has nothing to add.
      const guideCard = document.getElementById("inspRuleGuidanceCard");
      const benCard = document.getElementById("inspRuleBenefitCard");
      if (guideCard) guideCard.hidden = true;
      if (benCard) benCard.hidden = true;
      const codeCard = document.getElementById("inspRuleCondition")?.closest(".insp-card");
      if (codeCard) codeCard.hidden = true;

      const actBlock = document.getElementById("inspActivationBlock");
      if (actBlock) actBlock.hidden = true;

      const ivCard = document.getElementById("inspAssessmentInterviewCard");
      if (ivCard) {
        const ivReq = ctrl.interviewRequest || null;
        const effectiveChoices = (Array.isArray(ctrl.choices) && ctrl.choices.length)
          ? ctrl.choices
          : (Array.isArray(ivReq?.choices) ? ivReq.choices : []);
        const showInterview = Boolean((ctrl.isCsaAssessment || ivReq || ctrl.interview) && effectiveChoices.length);
        ivCard.hidden = !showInterview;
        const ivTitle = ivCard.querySelector(".insp-title");
        if (ivTitle) ivTitle.textContent = "담당자 확인이 필요한 항목";
        if (showInterview) {
          const ivBadge = document.getElementById("inspInterviewStatusBadge");
          const ivGuide = document.getElementById("inspInterviewGuide");
          const ivChoicesEl = document.getElementById("inspInterviewChoices");
          const ivNote = document.getElementById("inspInterviewNote");
          const ivSaveBtn = document.getElementById("inspInterviewSaveBtn");
          const ivAskBtn = document.getElementById("inspInterviewAskAgentBtn");
          const ivFb = document.getElementById("inspInterviewFeedback");
          const savedChoices = new Set(Array.isArray(ctrl.interview?.selected_choices) ? ctrl.interview.selected_choices : []);
          setBadgeEl(
            ivBadge,
            ctrl.interview ? "live" : (ctrl.assessmentState === "auto_violated" ? "sec" : "human"),
            ctrl.interview ? "인터뷰 응답 저장됨" : "최소 확인 인터뷰 요청",
            true
          );
          if (ivGuide) {
            const reasonPrefix = ivReq?.reason_unobservable_ko ? `${ivReq.reason_unobservable_ko} ` : "";
            ivGuide.textContent = `${reasonPrefix}${dispGuidance || "관측 불가 항목을 확인해 선택하세요."} (담당: ${ctrl.ownerSlot || "governance-owner"} · 주기 ${ctrl.cadenceDays || 90}일)`;
          }
          if (ivChoicesEl) {
            clearEl(ivChoicesEl);
            const inputType = ctrl.questionType === "singleSelect" ? "radio" : "checkbox";
            const groupName = `csa_iv_${ctrl.id.replace(/[^a-zA-Z0-9_-]/g, "_")}`;
            effectiveChoices.forEach((ch) => {
              const lbl = mkEl("label", {
                style: "display:flex;align-items:flex-start;gap:8px;padding:6px 8px;border:1px solid var(--cs-hairline);border-radius:3px;background:var(--cs-bg);font-size:12.5px;line-height:1.45;cursor:pointer"
              });
              const choiceLabel = isEn ? (ch.title_en || ch.title_ko || ch.code) : (ch.title_ko || ch.title_en || ch.code);
              const inp = mkEl("input", {
                type: inputType,
                name: groupName,
                value: String(ch.code || ""),
                "aria-label": String(choiceLabel || ch.code || ""),
                style: "margin-top:3px;flex:0 0 auto"
              });
              if (savedChoices.has(String(ch.code || ""))) inp.checked = true;
              lbl.appendChild(inp);
              lbl.appendChild(mkEl("span", null, choiceLabel));
              ivChoicesEl.appendChild(lbl);
            });
          }
          if (ivNote) ivNote.value = String(ctrl.interview?.note || "");
          if (ivFb) { ivFb.hidden = true; ivFb.textContent = ""; }
          if (ivSaveBtn) {
            if (ivSaveBtn.__fdaiClickHandler) ivSaveBtn.removeEventListener("click", ivSaveBtn.__fdaiClickHandler);
            ivSaveBtn.__fdaiClickHandler = async () => {
              const selected = [];
              ivChoicesEl?.querySelectorAll("input:checked").forEach((el) => {
                if (el.value) selected.push(el.value);
              });
              const noteVal = (ivNote?.value || "").trim();
              if (!selected.length && !noteVal) {
                if (ivFb) {
                  ivFb.style.color = "var(--sig-sec-text)";
                  ivFb.textContent = "최소 1개 선택지를 체크하거나 인터뷰 메모를 입력해 주세요.";
                  ivFb.hidden = false;
                }
                return;
              }
              ivSaveBtn.disabled = true;
              try {
                const idemKey = `gov-iv-${String(ctrl.assessmentKey || fwKey).replace(/[^a-zA-Z0-9_-]/g, "")}-${String(ctrl.id || "").replace(/[^a-zA-Z0-9:_-]/g, "")}-${Date.now()}`;
                const headers = {
                  "Content-Type": "application/json",
                  "Idempotency-Key": idemKey
                };
                if (window.fdaiV1Live && typeof window.fdaiV1Live.getAuthHeaders === "function") {
                  Object.assign(headers, window.fdaiV1Live.getAuthHeaders() || {});
                }
                const resp = await fetch("/api/v1/governance/assessments/interviews", {
                  method: "POST",
                  credentials: "same-origin",
                  headers,
                  body: JSON.stringify({
                    assessment_key: ctrl.assessmentKey || fwKey.replace(/^fw-/, ""),
                    control_id: ctrl.id,
                    selected_choices: selected,
                    note: noteVal
                  })
                });
                const body = await resp.json().catch(() => ({}));
                if (resp.ok && body.persisted) {
                  ctrl.interview = body.data?.response || { selected_choices: selected, note: noteVal };
                  if (ctrl.interviewRequest) ctrl.interviewRequest.status = "answered";
                  // What was measured stays; an answer changes only a control nothing measured.
                  if (!["auto_violated", "auto_compliant", "not_in_scope"].includes(ctrl.assessmentState)) {
                    ctrl.assessmentState = "operator_interviewed";
                    ctrl.satisfaction = body.data?.satisfaction || "unknown";
                    if (ctrl.satisfaction === "not_applicable") ctrl.inScope = false;
                    Object.assign(ctrl, govInterviewVerdict(ctrl.satisfaction, ctrl.assessmentKey === "msrc"));
                  }
                  // The answer can move the control out of the filtered list, so show it again.
                  renderFrameworkMatrix(fwKey);
                  renderInspectorControl(fwKey, ctrl);
                  setBadgeEl(ivBadge, "live", "인터뷰 응답 저장됨", true);
                  if (ivFb) {
                    ivFb.style.color = "var(--sig-live-text)";
                    ivFb.textContent = `운영 이력에 저장되었습니다 (선택 ${selected.length}건 · 실행 권한 부여 없음).`;
                    ivFb.hidden = false;
                  }
                } else {
                  if (ivFb) {
                    ivFb.style.color = "var(--sig-sec-text)";
                    ivFb.textContent = body?.error?.message || "인터뷰 응답을 저장하지 못했습니다.";
                    ivFb.hidden = false;
                  }
                }
              } catch (_err) {
                if (ivFb) {
                  ivFb.style.color = "var(--sig-sec-text)";
                  ivFb.textContent = "네트워크 오류로 저장하지 못했습니다.";
                  ivFb.hidden = false;
                }
              } finally {
                ivSaveBtn.disabled = false;
              }
            };
            ivSaveBtn.addEventListener("click", ivSaveBtn.__fdaiClickHandler);
          }
          if (ivAskBtn) {
            if (ivAskBtn.__fdaiClickHandler) ivAskBtn.removeEventListener("click", ivAskBtn.__fdaiClickHandler);
            ivAskBtn.__fdaiClickHandler = () => {
              const optLines = effectiveChoices.map((ch, idx) => `${idx + 1}. [${ch.code}] ${ch.title_ko || ch.title_en}`);
              const prompt = [
                `[평가 문항 에이전트 인터뷰: ${ctrl.id}]`,
                `평가: ${fwKey.replace(/^fw-/, "").toUpperCase()} / 영역: ${dispDomain}`,
                `질문: ${dispTitle}`,
                `현재 FDAI 상태: ${ctrl.status} (${ctrl.cov})`,
                ``,
                `공식 선택지 (${optLines.length}개):`,
                ...optLines,
                ``,
                `이 문항에서 FDAI가 Azure 인벤토리·규칙으로 이미 확인한 사실과 아직 미식별된 정보를 구분해 설명하고, 제가 어떤 선택지에 해당하는지 판단할 수 있도록 핵심 질문 2~3개를 먼저 물어봐 주세요.`
              ].join("\n");
              if (typeof window.fdaiOpenChatWithPrompt === "function") {
                window.fdaiOpenChatWithPrompt(prompt);
              }
            };
            ivAskBtn.addEventListener("click", ivAskBtn.__fdaiClickHandler);
          }
        }
      }

      set("inspCiteTitle", "연결된 탐지 규칙과 관측 리소스");
      const citeEl = document.getElementById("inspRuleCitations");
      if (citeEl) {
        clearEl(citeEl);
        citeEl.hidden = false;
        if (ctrl.citing && ctrl.citing.length) {
          ctrl.citing.forEach((rid) => {
            citeEl.appendChild(mkEl("button", { type: "button", className: "gov-chip-btn", "data-jump-rule": String(rid) }, String(rid)));
          });
        } else {
          citeEl.appendChild(mkEl("span", { className: "cell-muted", style: "font-size:12.5px" }, govControlLinkNote(ctrl)));
        }
      }
      const findEl = document.getElementById("inspRuleFindings");
      if (findEl) {
        clearEl(findEl);
        if (!ctrl.observationEvidence || !renderObservationEvidenceList(findEl, ctrl.observationEvidence, null)) {
          const li = mkEl("li", { className: "gov-timeline-item" });
          li.appendChild(mkEl("strong", null, "기준 평가 결과"));
          li.appendChild(mkEl("span", { className: "cell-muted" }, `${ctrl.status} · 미측정 항목은 0으로 대체하지 않습니다.`));
          findEl.appendChild(li);
        }
      }
    }

    function renderRulesTable() {
      const tbody = document.getElementById("govRulesTbody");
      if (!tbody) return;
      updateRuleSummaryBadges();
      const q = (document.getElementById("govRuleSearch")?.value || "").trim().toLowerCase();
      const cat = document.getElementById("govRuleCat")?.value || "all";
      const sev = document.getElementById("govRuleSev")?.value || "all";
      const src = document.getElementById("govRuleSrc")?.value || "all";
      const mode = document.getElementById("govRuleMode")?.value || "all";
      const actState = document.getElementById("govRuleActState")?.value || "all";

      // The server already applied these filters over the full list, on more fields than a row holds.
      const servedFiltered = rulesLoadedQuery === buildLiveRulesQuery().toString();
      const filtered = RULES.filter((r) => {
        if (rulesLoadedRail !== activeRail) {
          if (activeRail === "rules-active" && !r.enabled) return false;
          if (activeRail === "rules-collected" && r.enabled) return false;
        }
        if (activeRail === "rules-subscription-shield" && r.source !== "Subscription Shield" && !String(r.id || "").startsWith("sub-shield.")) return false;
        const shieldFam = activeRail === "rules-subscription-shield" ? String(window.__govShieldFamilyFilter || "all") : "all";
        if (shieldFam !== "all") {
          const ridLow = String(r.id || "").toLowerCase();
          const famPrefixMap = {
            attack_path: ["sub-shield.ap-", "sub-shield.attack-path", "sub-shield.edge-", "sub-shield.lateral-"],
            entra_user_defense: ["sub-shield.entra-", "sub-shield.id-", "sub-shield.iam-"],
            unknown_vuln_invariant: ["sub-shield.uv-", "sub-shield.0day-", "sub-shield.inv-"],
            supply_chain: ["sub-shield.sc-", "sub-shield.supply-"],
            ai_mcp_defense: ["sub-shield.ai-", "sub-shield.mcp-"]
          };
          const prefixes = famPrefixMap[shieldFam] || [];
          const famField = String(r.family || r.subFamily || r.ruleFamily || "").toLowerCase();
          if (famField !== shieldFam && !prefixes.some((p) => ridLow.startsWith(p)) && !ridLow.includes(shieldFam.replace(/_/g, "-"))) {
            return false;
          }
        }
        if (actState === "detected" && !(Number(r.baselineOutcomes?.violated) > 0)) return false;
        if (servedFiltered) return true;
        if (cat !== "all" && r.category !== cat) return false;
        if (sev !== "all" && r.severity !== sev) return false;
        if (src !== "all" && r.source !== src) return false;
        if (mode !== "all" && r.mode !== mode) return false;
        if (actState === "enabled" && !r.enabled) return false;
        if (actState === "disabled" && r.enabled) return false;
        if (actState === "mandatory" && !r.mandatoryActive) return false;
        if (actState === "optional|enabled" && (r.mandatoryActive || !r.enabled)) return false;
        if (actState === "optional" && r.mandatoryActive) return false;
        if (actState === "locked_constitutional_floor" && !r.lockedMandatory && r.activationPolicy !== "locked_constitutional_floor") return false;
        if (q && !(r.id + " " + r.title + " " + r.resLabel + " " + hResourceType(r.resLabel) + " " + r.category + " " + r.source).toLowerCase().includes(q)) return false;
        return true;
      });
      if (typeof syncRuleQuickChipsAndFilterBadge === "function") {
        syncRuleQuickChipsAndFilterBadge();
      }
      const sevSelEl = document.getElementById("govRuleSev");
      if (sevSelEl && sevSelEl.options.length >= 5) {
        const sevFacets = actState === "detected" && rulesLiveDetectedSeverity ? rulesLiveDetectedSeverity : rulesLiveSeverityFacets;
        const useServerSev = sevFacets != null;
        const hasLoadedRules = RULES.length > 0 || false;
        if (useServerSev) {
          const c = Number(sevFacets.critical || 0);
          const h = Number(sevFacets.high || 0);
          const m = Number(sevFacets.medium || 0);
          const l = Number(sevFacets.low || 0);
          sevSelEl.options[0].textContent = "심각도: 전체";
          sevSelEl.options[1].textContent = `긴급 (${c.toLocaleString("ko-KR")})`;
          sevSelEl.options[2].textContent = `높음 (${h.toLocaleString("ko-KR")})`;
          sevSelEl.options[3].textContent = `보통 (${m.toLocaleString("ko-KR")})`;
          sevSelEl.options[4].textContent = `낮음 (${l.toLocaleString("ko-KR")})`;
        } else if (hasLoadedRules) {
          const sevCounts = { "긴급": 0, "높음": 0, "보통": 0, "낮음": 0 };
          RULES.forEach((r) => {
            if (Object.prototype.hasOwnProperty.call(sevCounts, r.severity)) sevCounts[r.severity] += 1;
          });
          sevSelEl.options[0].textContent = "심각도: 전체";
          sevSelEl.options[1].textContent = `긴급 (${sevCounts["긴급"]})`;
          sevSelEl.options[2].textContent = `높음 (${sevCounts["높음"]})`;
          sevSelEl.options[3].textContent = `보통 (${sevCounts["보통"]})`;
          sevSelEl.options[4].textContent = `낮음 (${sevCounts["낮음"]})`;
        } else {
          sevSelEl.options[0].textContent = "심각도: 전체";
          sevSelEl.options[1].textContent = "긴급";
          sevSelEl.options[2].textContent = "높음";
          sevSelEl.options[3].textContent = "보통";
          sevSelEl.options[4].textContent = "낮음";
        }
      }
      const copyJsonBtn = document.getElementById("inspRuleCopyJsonBtn");
      if (copyJsonBtn && !copyJsonBtn.dataset.govJsonWired) {
        copyJsonBtn.dataset.govJsonWired = "1";
        copyJsonBtn.addEventListener("click", () => {
          const curRule = RULES.find((r) => r.id === inspectorRuleId) || null;
          if (!curRule) return;
          govCopyJsonSafe({
            rule_id: curRule.id,
            title: curRule.title,
            category: curRule.category,
            severity: curRule.severity,
            source: curRule.source,
            resource_type: curRule.resLabel,
            enabled: curRule.enabled,
            mode: curRule.mode,
            mandatory_active: Boolean(curRule.mandatoryActive),
            summary: curRule.summary || ""
          }, "규칙 정책 JSON", copyJsonBtn);
        });
      }
      const ruleChkBtn = document.getElementById("inspRuleChecklistBtn");
      if (ruleChkBtn && !ruleChkBtn.dataset.govChkWired) {
        ruleChkBtn.dataset.govChkWired = "1";
        ruleChkBtn.addEventListener("click", () => {
          const curRule = RULES.find((r) => r.id === inspectorRuleId) || null;
          if (!curRule) return;
          govAddChecklistItem(
            `[규칙 점검] ${curRule.id} · ${curRule.titleKo || curRule.title}`,
            { rule_id: curRule.id, severity: curRule.severity, mode: curRule.mode, findings_24h: curRule.findings24h ?? null },
            ruleChkBtn
          );
        });
      }
      govAttachColumnPicker("tbl-rules", "govRulesColPickerHost", "fdai:gov:cols:rules");
      const rulesJsonlBtn = document.getElementById("govRulesJsonlBtn");
      if (rulesJsonlBtn && !rulesJsonlBtn.dataset.govJsonlWired) {
        rulesJsonlBtn.dataset.govJsonlWired = "1";
        rulesJsonlBtn.addEventListener("click", () => {
          const recs = RULES.map((r) => ({
            rule_id: r.id,
            title: r.titleKo || r.title,
            category: r.category,
            severity: r.severity,
            source: r.source,
            resource_type: r.resLabel,
            enabled: Boolean(r.enabled),
            mode: r.mode,
            mandatory_active: Boolean(r.mandatoryActive),
            findings_24h: r.findings24h ?? null
          }));
          govExportJsonlSafe(recs, "governance-rules.jsonl", rulesJsonlBtn);
        });
      }
      const rulesBriefBtn = document.getElementById("govRulesBriefBtn");
      if (rulesBriefBtn && !rulesBriefBtn.dataset.govBriefWired) {
        rulesBriefBtn.dataset.govBriefWired = "1";
        rulesBriefBtn.addEventListener("click", () => {
          const enabledCnt = RULES.filter((r) => r.enabled).length;
          const activeRate = RULES.length > 0 ? govFormatPercent((enabledCnt / RULES.length) * 100, 1) : "미측정";
          const critCnt = RULES.filter((r) => r.severity === "긴급").length;
          const highCnt = RULES.filter((r) => r.severity === "높음").length;
          const md = [
            `## 운영 규칙 요약 브리핑 (${document.getElementById("govRulesCenterTitle")?.textContent || "전체 규칙"})`,
            `- 로드된 규칙: ${govFormatNumber(RULES.length)}건 (활성 ${govFormatNumber(enabledCnt)}건 · 활성/준수율 ${activeRate})`,
            `- 심각도 분포: 긴급(Critical) ${govFormatNumber(critCnt)}건 · 높음(High) ${govFormatNumber(highCnt)}건`,
            "- 자료: 운영 원장의 실제 기록"
          ].join("\n");
          govCopyMarkdownSafe(md, "운영 규칙 요약 브리핑", rulesBriefBtn);
        });
      }

      const totalDisplay = rulesLiveTotal != null ? rulesLiveTotal : RULES.length;
      const hasActiveRuleFilters = Boolean(
        q || cat !== "all" || sev !== "all" || src !== "all" || mode !== "all" || actState !== "all"
      );
      const scopeTotalDisplay = activeRail !== "rules-all" || hasActiveRuleFilters
        && typeof rulesLiveFilteredTotal === "number"
        ? rulesLiveFilteredTotal
        : totalDisplay;
      const activeRailCount = activeRail === "rules-active" && typeof rulesLiveFilteredTotal === "number" ? rulesLiveFilteredTotal : (rulesLiveActive != null ? rulesLiveActive : filtered.length);
      const collectedRailCount = activeRail === "rules-collected" && typeof rulesLiveFilteredTotal === "number" ? rulesLiveFilteredTotal : (rulesLiveCollected != null ? rulesLiveCollected : filtered.length);
      const securityRailCount = activeRail === "rules-security" && typeof rulesLiveFilteredTotal === "number" ? rulesLiveFilteredTotal : (rulesLiveSecurity != null ? rulesLiveSecurity : filtered.length);
      const subShieldRailCount = rulesLiveSubShield != null ? rulesLiveSubShield : filtered.length;
      const lockedFloorCnt = rulesLiveLockedMandatory != null ? rulesLiveLockedMandatory : (null);
      const rulesAllLabel = actState === "detected"
        ? `탐지된 규칙 (${Number(scopeTotalDisplay).toLocaleString("ko-KR")}건)`
        : actState === "mandatory"
        ? `필수 잠금 (${Number(scopeTotalDisplay).toLocaleString("ko-KR")}건)`
        : actState === "optional|enabled"
          ? `선택 활성 (${Number(scopeTotalDisplay).toLocaleString("ko-KR")}건)`
          : actState === "disabled"
            ? `비활성 규칙 (${Number(scopeTotalDisplay).toLocaleString("ko-KR")}건)`
            : actState === "enabled"
              ? `활성화됨 (${Number(scopeTotalDisplay).toLocaleString("ko-KR")}건)`
              : `전체 규칙 (${Number(totalDisplay).toLocaleString("ko-KR")}건)`;
      const titleMap = {
        "rules-all": rulesLiveTotal == null
          ? "탐지 규칙 카탈로그 · 전체 규칙 (미측정)"
          : `탐지 규칙 카탈로그 · ${rulesAllLabel}`,
        "rules-active": rulesLiveEnabledTotal == null && rulesLiveTotal == null
          ? "탐지 규칙 카탈로그 · 활성화됨 (미측정)"
          : `탐지 규칙 카탈로그 · 활성화됨 (${Number(scopeTotalDisplay).toLocaleString("ko-KR")}건)`,
        "rules-collected": rulesLiveDisabledTotal == null && rulesLiveTotal == null
          ? "탐지 규칙 카탈로그 · 비활성 규칙 (미측정)"
          : `탐지 규칙 카탈로그 · 비활성 규칙 (${Number(scopeTotalDisplay).toLocaleString("ko-KR")}건)`,
        "rules-security": rulesLiveTotal == null
          ? "탐지 규칙 카탈로그 · 보안 규칙 (미측정)"
          : `탐지 규칙 카탈로그 · 보안 규칙 (${Number(securityRailCount).toLocaleString("ko-KR")}건)`,
        "rules-subscription-shield": `탐지 규칙 카탈로그 · 구독 보안 가드 (${Number(subShieldRailCount).toLocaleString("ko-KR")}건 · 절대 잠금 ${lockedFloorCnt == null ? "수 미측정" : `${Number(lockedFloorCnt).toLocaleString("ko-KR")}종`})`
      };
      const titleEl = document.getElementById("govRulesCenterTitle");
      if (titleEl && titleMap[activeRail]) titleEl.textContent = titleMap[activeRail];
      const countEl = document.getElementById("govRulesResultCount");
      if (countEl) {
        if (rulesLiveTotal == null) {
          countEl.textContent = rulesLiveStatusText || "미측정";
        } else {
          countEl.textContent = `표시 ${filtered.length} / ${Number(scopeTotalDisplay).toLocaleString("ko-KR")}건`;
        }
      }

      {
        const chips = [];
        const qVal = (document.getElementById("govRuleSearch")?.value || "").trim();
        const cVal = document.getElementById("govRuleCat")?.value || "all";
        const sVal = document.getElementById("govRuleSev")?.value || "all";
        const rVal = document.getElementById("govRuleSrc")?.value || "all";
        const mVal = document.getElementById("govRuleMode")?.value || "all";
        const aVal = document.getElementById("govRuleActState")?.value || "all";
        const triggerRefetchOrRender = () => {
          syncRulesFacetUrl();
          if (typeof fetchLiveRulesPage === "function") {
            fetchLiveRulesPage({ reset: true });
          } else {
            renderRulesTable();
          }
        };
        if (qVal) chips.push({ label: `검색: ${qVal}`, onRemove: () => { const el = document.getElementById("govRuleSearch"); if (el) el.value = ""; triggerRefetchOrRender(); } });
        if (cVal !== "all") chips.push({ label: `분류: ${cVal}`, onRemove: () => { const el = document.getElementById("govRuleCat"); if (el) el.value = "all"; triggerRefetchOrRender(); } });
        if (sVal !== "all") chips.push({ label: `심각도: ${sVal}`, onRemove: () => { const el = document.getElementById("govRuleSev"); if (el) el.value = "all"; triggerRefetchOrRender(); } });
        if (rVal !== "all") chips.push({ label: `출처: ${rVal}`, onRemove: () => { const el = document.getElementById("govRuleSrc"); if (el) el.value = "all"; triggerRefetchOrRender(); } });
        if (mVal !== "all") chips.push({ label: `모드: ${mVal}`, onRemove: () => { const el = document.getElementById("govRuleMode"); if (el) el.value = "all"; triggerRefetchOrRender(); } });
        // The first chip above the list already shows this one, and it is on by default.
        if (aVal !== "all" && aVal !== "detected") {
          const actLabelMap = {
            enabled: "활성화됨 (ON 전체)",
            disabled: "비활성화됨 (OFF)",
            mandatory: "필수 잠금 (긴급·높음)",
            "optional|enabled": "선택 활성 (보통·낮음 ON)",
            optional: "선택 제어 가능 (보통·낮음 전체)",
            locked_constitutional_floor: "절대 잠금 (예외 불가)"
          };
          chips.push({ label: `활성: ${actLabelMap[aVal] || aVal}`, onRemove: () => { const el = document.getElementById("govRuleActState"); if (el) el.value = "all"; triggerRefetchOrRender(); } });
        }
        renderActiveFilterBar("govRuleActiveFilters", chips, () => document.getElementById("govRuleReset")?.click());
      }

      const listPending = !filtered.length && rulesListPending();
      tbody.setAttribute("aria-busy", String(listPending));
      if (listPending) {
        govFillSkeletonRows(tbody, 7);
        if (!RULES.length && ruleListOwnsInspector()) {
          clearRuleInspector("선택된 규칙 없음", rulesLiveStatusText);
        }
        return;
      }
      if (!filtered.length) {
        clearEl(tbody);
        const tr = mkEl("tr");
        const isUnloaded = !RULES.length && (rulesLiveTotal == null || !hasActiveRuleFilters);
        const onlyDetected = actState === "detected" && !isUnloaded;
        const noOtherFilter = !q && cat === "all" && sev === "all" && src === "all" && mode === "all";
        const msg = onlyDetected && noOtherFilter
          ? govNoDetectedText(rulesLiveWithResultTotal, isGovEnglishLocale())
          : onlyDetected
          ? "탐지된 규칙 중에는 조건에 맞는 규칙이 없습니다."
          : isUnloaded
          ? (rulesLiveStatusText || "수집된 운영 규칙이 없습니다.")
          : "검색 · 필터 조건에 일치하는 탐지 규칙이 없습니다.";
        const searchAllRules = () => {
          const act = document.getElementById("govRuleActState");
          if (!act) return;
          act.value = "all";
          act.dispatchEvent(new Event("change"));
        };
        const resetRules = isUnloaded ? null : onlyDetected ? searchAllRules : () => {
          document.getElementById("govRuleReset")?.click();
          window.fdaiAnnounce?.("규칙 검색 필터가 초기화되었습니다.");
        };
        tr.appendChild(mkFilterEmptyTd(7, msg, resetRules, onlyDetected ? "전체 규칙에서 찾기" : "필터 초기화"));
        tbody.appendChild(tr);
        if (!RULES.length && ruleListOwnsInspector()) {
          clearRuleInspector("선택된 규칙 없음", msg);
        }
        return;
      }
      if (!filtered.some((r) => r.id === selectedRuleId)) selectedRuleId = filtered[0].id;
      clearEl(tbody);
      const frag = document.createDocumentFragment();
      filtered.forEach((r) => {
        const tr = mkEl("tr", {
          className: `gov-rule-row${r.id === selectedRuleId ? " is-selected" : ""}`,
          "data-select-rule": r.id,
          "data-fdai-nav-row": "1",
          "aria-selected": String(r.id === selectedRuleId),
          tabindex: "0"
        });
        const tdTitle = mkEl("td");
        const primaryTitleText = govRuleTextFor(r.titleKo || r.title, r.titleEn || r.titleKo || r.title);
        const titleSpan = mkEl("span", { className: "gov-rule-title" });
        govHighlightInto(titleSpan, primaryTitleText, q);
        tdTitle.appendChild(titleSpan);
        const enHint = String(r.titleEn || "").trim();
        if (enHint && enHint !== primaryTitleText && enHint !== r.id && !primaryTitleText.includes(enHint.slice(0, 24))) {
          const enSpan = mkEl("span", { className: "gov-rule-en-sub" });
          govHighlightInto(enSpan, enHint, q);
          tdTitle.appendChild(enSpan);
        }
        const subId = mkEl("span", { className: "gov-rule-id", title: String(r.id || "") });
        const humanRuleSub = (rawId, rawRes) => {
          const s = String(rawId || "").trim();
          const resCandidate = hResourceType(rawRes || "");
          if (resCandidate && /[\uAC00-\uD7A3]/.test(resCandidate)) {
            return `${resCandidate} 기준`;
          }
          if (!s) return "운영 규칙";
          const parts = s.split(".").filter(Boolean);
          if (parts.length >= 2) {
            const pairHit = hResourceType(`${parts[0]}.${parts[1]}`);
            if (pairHit && /[\uAC00-\uD7A3]/.test(pairHit)) return `${pairHit} 기준`;
            const part1Hit = hResourceType(parts[1]);
            if (part1Hit && /[\uAC00-\uD7A3]/.test(part1Hit)) return `${part1Hit} 기준`;
          }
          if (s.includes("snapshot")) return "디스크 스냅샷 정책";
          if (s.includes("policy")) return "필수 정책 기준";
          const fallbackHit = hResourceType(s);
          if (fallbackHit && /[\uAC00-\uD7A3]/.test(fallbackHit)) return `${fallbackHit} 기준`;
          return "운영 규칙";
        };
        subId.appendChild(document.createTextNode(`${humanRuleSub(r.id, r.resLabel)} · ${r.source}`));
        const bo = r.baselineOutcomes || null;
        const oe = r.observationEvidence || null;
        if (bo && bo.evaluated) {
          subId.appendChild(document.createTextNode(" · "));
          if (bo.violated > 0) {
            subId.appendChild(mkEl("span", { style: "color:var(--sig-sec-text);font-weight:600" }, `위반 ${bo.violated}`));
          } else if (bo.compliant > 0) {
            subId.appendChild(mkEl("span", { style: "color:var(--sig-live-text);font-weight:600" }, `준수 ${bo.compliant}`));
          } else {
            subId.appendChild(mkEl("span", { style: "color:var(--sig-sre-text);font-weight:600" }, `보류 ${bo.abstained}`));
          }
        } else if (bo && bo.not_evaluated_reason_ko) {
          subId.appendChild(document.createTextNode(" · "));
          subId.appendChild(mkEl("span", { style: "color:var(--sig-sre-text);font-weight:600", title: bo.not_evaluated_reason_ko }, "미평가"));
        } else if (oe && oe.summary && Number(oe.summary.matched_total || 0) > 0) {
          subId.appendChild(document.createTextNode(" · "));
          subId.appendChild(mkEl("span", { style: "color:var(--sig-sre-text);font-weight:600" }, `확인 리소스 ${oe.summary.matched_total}개`));
        }
        tdTitle.appendChild(subId);
        tr.appendChild(tdTitle);

        const tdRes = mkEl("td");
        const resCell = mkEl("span", { className: "gov-res-cell" });
        resCell.appendChild(mkEl("img", { src: safeAssetPath(r.icon), width: "16", height: "16", alt: "" }));
        resCell.appendChild(document.createTextNode(hResourceType(r.resLabel)));
        tdRes.appendChild(resCell);
        tr.appendChild(tdRes);

        tr.appendChild(mkEl("td", { className: "cell-muted" }, r.category));

        const tdSev = mkEl("td");
        tdSev.appendChild(mkStatusInline(toneForSev(r.severity), r.severity));
        tr.appendChild(tdSev);

        const tdSw = mkEl("td");
        const swWrap = mkEl("div", {
          className: "gov-switch-wrap",
          "data-ut-tip": r.inputNotCollected
            ? "이 규칙이 판정에 쓰는 값을 아직 수집하지 않아 결과를 낼 수 없습니다."
            : r.mandatoryActive
            ? "심각도 긴급·높음 규칙은 필수 활성화 대상입니다 (비활성화 불가)"
            : r.evaluatorAvailable === false
              ? "FDAI에 이 규칙을 판정하는 평가기가 없습니다. Azure Policy에 할당해 확인하세요."
              : (r.enabled ? "클릭하여 이 규칙을 비활성화(OFF)합니다" : "클릭하여 이 규칙을 활성화(ON)합니다")
        });
        const swBtn = mkEl("button", {
          type: "button",
          className: r.mandatoryActive ? "gov-switch is-mandatory" : "gov-switch",
          role: "switch",
          "aria-checked": r.mandatoryActive || r.enabled ? "true" : "false",
          "aria-disabled": r.mandatoryActive || r.evaluatorAvailable === false ? "true" : null,
          "data-toggle-rule": r.id,
          "data-ut-title": r.mandatoryActive ? "필수 규칙 · 비활성화 불가" : "탐지 정책 변경 · 별도 확인 필요",
          "data-ut-body": "확인 전에는 저장 요청을 보내지 않습니다. 서버 승인·저장·독립 재조회 후 표시를 바꿉니다.",
          "aria-label": r.mandatoryActive ? `${r.id} 필수 활성화 잠금` : `${r.id} 활성화 토글`
        });
        const swLbl = mkEl(
          "span",
          { className: `gov-switch-label${r.inputNotCollected ? "" : r.mandatoryActive ? " is-mandatory" : (r.enabled ? " is-on" : "")}` },
          r.inputNotCollected
            ? "입력 미수집"
            : (r.lockedMandatory || r.activationPolicy === "locked_constitutional_floor")
            ? "절대 잠금"
            : (r.mandatoryActive ? "필수 ON" : (r.enabled ? "활성" : (r.evaluatorAvailable === false ? "평가기 없음" : "비활성")))
        );
        swWrap.appendChild(swBtn);
        swWrap.appendChild(swLbl);
        tdSw.appendChild(swWrap);
        tr.appendChild(tdSw);

        const tdMode = mkEl("td", { className: "cell-muted" }, govRuleModeKo(r, hMode(r.mode)));
        if (r.detectOnly && !r.inputNotCollected) tdMode.title = "탐지만 함: 조치는 사람이 합니다";
        tr.appendChild(tdMode);

        const findingsText = r.findings24h == null ? "미측정" : `${Number(r.findings24h).toLocaleString("ko-KR")}건`;
        tr.appendChild(mkEl("td", { className: r.findings24h == null ? "cell-muted" : "", style: "font-variant-numeric:tabular-nums" }, findingsText));
        frag.appendChild(tr);
      });
      tbody.appendChild(frag);
      const currentRule = filtered.find((r) => r.id === selectedRuleId) || filtered[0];
      if (ruleListOwnsInspector()) renderInspectorRule(currentRule);
    }

