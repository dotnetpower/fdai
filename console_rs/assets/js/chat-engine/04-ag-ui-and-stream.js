  function buildConstitutionalCard(constData) {
    if (!constData || typeof constData !== "object") return null;
    if (constData.constitutional_scope_skipped) return null;
    const isEn = !!(window.fdaiV4I18n && typeof window.fdaiV4I18n.isEn === "function" && window.fdaiV4I18n.isEn());
    const t = (ko, en) => (isEn ? en : ko);

    const ledger = constData.epistemic_ledger && typeof constData.epistemic_ledger === "object" ? constData.epistemic_ledger : null;
    const hotMon = constData.hot_monitor && typeof constData.hot_monitor === "object" ? constData.hot_monitor : null;
    const hotBind = hotMon && hotMon.binding && typeof hotMon.binding === "object" ? hotMon.binding : null;
    const hotDelib = hotMon && hotMon.deliberation && typeof hotMon.deliberation === "object" ? hotMon.deliberation : null;
    const accounting = constData.accounting && typeof constData.accounting === "object" ? constData.accounting : null;
    const causal = constData.causal_twin && typeof constData.causal_twin === "object" ? constData.causal_twin : null;
    const delib = constData.pantheon_deliberation && typeof constData.pantheon_deliberation === "object" ? constData.pantheon_deliberation : null;
    const proposal = constData.action_proposal && typeof constData.action_proposal === "object" ? constData.action_proposal : null;
    const norns = constData.norns_distill_candidate && typeof constData.norns_distill_candidate === "object" ? constData.norns_distill_candidate : null;
    const multihop = constData.multihop_graph && typeof constData.multihop_graph === "object" ? constData.multihop_graph : null;
    const bitemp = constData.bitemporal_diff && typeof constData.bitemporal_diff === "object" ? constData.bitemporal_diff : null;

    const summaryPieces = [];
    if (constData.t0_fast_path_used) summaryPieces.push(t("T0 규칙 기반 0ms", "T0 Deterministic 0ms"));
    if (ledger && typeof ledger.folded_confidence === "number") {
      summaryPieces.push(`${t("하향보정 신뢰도", "Folded Confidence")} ${Math.round(ledger.folded_confidence * 100)}%`);
    }
    if (delib && Array.isArray(delib.agents)) {
      summaryPieces.push(`${t("판테온 심의", "Pantheon")} ${delib.agents.length}`);
    }
    if (proposal && proposal.risk_class) {
      summaryPieces.push(`${t("안전장치 7/7", "7/7 Safeguards")} · ${proposal.risk_class}`);
    }
    const headline = summaryPieces.join(" · ") || t("FDAI 헌법 제어평면 검증", "FDAI Constitutional Control Plane");

    const sections = [];

    // 1. Epistemic 7-Category + Subtractive Rubric + Exhaustive Accounting + Graph/Bitemporal
    if (ledger || accounting || multihop || bitemp) {
      const chipNodes = [];
      if (ledger && Array.isArray(ledger.claims)) {
        ledger.claims.forEach((c) => {
          const lbl = isEn ? (c.label_en || c.category_slug) : (c.label_ko || c.category_slug);
          chipNodes.push(
            el("span", { className: "cs-badge tone-neutral ed-const-chip" }, `R${c.authority_rank || 1} · ${lbl}`)
          );
        });
      }
      if (accounting) {
        const covTxt = accounting.exhaustive
          ? t(`전수 회계 ${accounting.processed_count}/${accounting.total_count} (누락 0)`, `Exhaustive ${accounting.processed_count}/${accounting.total_count}`)
          : t(`회계 ${accounting.processed_count}/${accounting.total_count} (잔여 ${accounting.omitted_count})`, `Accounted ${accounting.processed_count}/${accounting.total_count} (${accounting.omitted_count} remaining)`);
        chipNodes.push(el("span", { className: "cs-badge tone-neutral ed-const-chip" }, covTxt));
      }
      if (multihop && multihop.available) {
        chipNodes.push(
          el("span", { className: "cs-badge tone-neutral ed-const-chip" }, t(`3-hop 그래프 노드 ${multihop.node_count || 0} · 에지 ${multihop.edge_count || 0}`, `3-hop Graph ${multihop.node_count || 0} nodes · ${multihop.edge_count || 0} edges`))
        );
      }
      if (bitemp && bitemp.available) {
        chipNodes.push(
          el("span", { className: "cs-badge tone-neutral ed-const-chip" }, t(`이중시간 24h 변경 ${bitemp.changed_resource_count || 0}건`, `Bitemporal 24h Diff: ${bitemp.changed_resource_count || 0}`))
        );
      }
      const safeHotPct = (raw) => {
        const n = Number(raw);
        return Number.isFinite(n) ? Math.round(Math.max(0, Math.min(1, n)) * 100) : 0;
      };
      const safeHotFixed2 = (raw) => {
        const n = Number(raw);
        return Number.isFinite(n) ? n.toFixed(2) : "0.00";
      };
      if (hotBind) {
        const hotStateTxt = hotBind.misrepresentation_blocked
          ? t("HOT 오표상 차단", "HOT Misrep Blocked")
          : hotBind.tot_active
            ? t(`HOT ToT 스윕 ${Number.isFinite(Number(hotBind.recommended_sweeps)) ? Number(hotBind.recommended_sweeps) : 2}x`, `HOT ToT ${Number.isFinite(Number(hotBind.recommended_sweeps)) ? Number(hotBind.recommended_sweeps) : 2}x`)
            : t(`HOT S1-H2 드리프트 ${safeHotFixed2(hotBind.live_state_drift_linf)}`, `HOT S1-H2 Drift ${safeHotFixed2(hotBind.live_state_drift_linf)}`);
        chipNodes.push(
          el("span", { className: "cs-badge tone-neutral ed-const-chip" }, hotStateTxt)
        );
      }
      if (hotDelib && (hotDelib.hot_zombie_habit_veto || hotDelib.paradigm_shift_required)) {
        const delibBadgeTxt = hotDelib.hot_zombie_habit_veto
          ? t("HOT 숙의 좀비루프 차단", "HOT Zombie-Habit Veto")
          : t("HOT 대안 가설 전환 권고", "HOT Paradigm Shift");
        chipNodes.push(
          el("span", { className: "cs-badge tone-neutral ed-const-chip" }, delibBadgeTxt)
        );
      }
      const rubricLine = ledger
        ? t(
            `독립 판정기(${ledger.judge_publisher || "judge"}) Subtractive Rubric: 판정 ${ledger.rubric_decision || "allow"} · 원시 ${safeHotPct(ledger.aggregate_confidence)}% → 보정 ${safeHotPct(ledger.folded_confidence)}% (중복제거 ${ledger.suppressed_echo_duplicates || 0}건)`,
            `Independent Judge (${ledger.judge_publisher || "judge"}) Subtractive Rubric: ${ledger.rubric_decision || "allow"} · raw ${safeHotPct(ledger.aggregate_confidence)}% -> folded ${safeHotPct(ledger.folded_confidence)}%`
          )
        : "";
      const hotLine = hotBind
        ? t(
            `고차표상(HOT) 모니터: FoK ${safeHotPct(hotBind.fok_score)}% · 수렴도 ${safeHotPct(hotBind.recurrent_convergence)}% · 보정 신뢰도 ${safeHotPct(hotBind.calibrated_confidence)}% · 상태 ${hotBind.misrepresentation_blocked ? "차단(기권)" : hotBind.awareness_ignited ? "점화 완료" : "미점화"}`,
            `HOT Monitor: FoK ${safeHotPct(hotBind.fok_score)}% · Convergence ${safeHotPct(hotBind.recurrent_convergence)}% · Calibrated ${safeHotPct(hotBind.calibrated_confidence)}% · ${hotBind.misrepresentation_blocked ? "Blocked" : hotBind.awareness_ignited ? "Ignited" : "Unignited"}`
          )
        : "";
      const rawDetailLines = [rubricLine, hotLine].filter(Boolean);
      sections.push(
        el("div", { className: "ed-const-section" }, [
          el("div", { className: "ed-const-sec-title" }, t("1. 근거 등급 · 신뢰도 검증 · 관측 회계", "1. Evidence Grades · Confidence · Accounting")),
          el("div", { className: "ed-const-chips" }, chipNodes),
          rawDetailLines.length
            ? el("details", { className: "ed-verify-tech" }, [
                el("summary", { className: "ed-eyebrow" }, t("세부 검증 지표", "Detailed verification metrics")),
                ...rawDetailLines.map((ln) => el("p", { className: "ed-insight-note" }, ln)),
              ])
            : null,
        ])
      );
    }

    // 2. Pearl Rung 2/3 Causal SCM + Copy-on-Write Digital Twin
    if (causal) {
      const twin = causal.twin_simulation && typeof causal.twin_simulation === "object" ? causal.twin_simulation : null;
      const twinRows = [];
      if (twin && Array.isArray(twin.branches)) {
        twin.branches.forEach((b) => {
          const rec = twin.recommended_branch_id && b.branch_id === twin.recommended_branch_id;
          twinRows.push(
            el("div", { className: "ed-const-row" }, [
              el("span", { className: "ed-const-row-key" }, `${b.branch_id}${rec ? t(" (권장)", " (Recommended)") : ""}`),
              el("span", { className: "ed-const-row-val" }, `${t("예측 위험", "Risk")} ${b.predicted_outcome} [90%: ${b.conformal_lower}..${b.conformal_upper}]`),
            ])
          );
        });
      }
      const twinUncertain =
        twin &&
        Array.isArray(twin.branches) &&
        twin.branches.some((b) => Number(b.uncertain_edges || 0) > 0) &&
        !twin.recommended_branch_id;
      const causalTechSummary = t(
        `개입 대상 ${causal.treatment_node} → 결과 ${causal.outcome_node} · 절제 에지 ${causal.rung2_severed_edges}건 · 반사실 ${causal.rung3_factual_outcome} → ${causal.rung3_counterfactual_outcome} (ITE ${causal.rung3_individual_treatment_effect}, PN ${causal.probability_of_necessity_est}, PS ${causal.probability_of_sufficiency_est}) · 조회 전용`,
        `Treatment ${causal.treatment_node} -> ${causal.outcome_node} · Severed ${causal.rung2_severed_edges} · Counterfactual ${causal.rung3_factual_outcome} -> ${causal.rung3_counterfactual_outcome} (ITE ${causal.rung3_individual_treatment_effect}, PN ${causal.probability_of_necessity_est}, PS ${causal.probability_of_sufficiency_est}) · Read-only`
      );
      sections.push(
        el("div", { className: "ed-const-section" }, [
          el("div", { className: "ed-const-sec-title" }, t("2. 영향 시뮬레이션 · 시나리오 비교", "2. Causal & Scenario Simulation")),
          twinUncertain
            ? el(
                "p",
                { className: "ed-insight-note" },
                t(
                  "불확실한 보호 경계가 감지되어 자동 시나리오 추천을 보류했습니다.",
                  "Uncertain safeguard detected: automatic scenario recommendation abstained."
                )
              )
            : null,
          twinRows.length ? el("div", { className: "ed-const-list" }, twinRows) : null,
          el("details", { className: "ed-verify-tech" }, [
            el("summary", { className: "ed-eyebrow" }, t("인과 모델 세부 수치", "Causal model details")),
            el("p", { className: "ed-insight-note" }, causalTechSummary),
          ]),
        ])
      );
    }

    // 3. Real 6-Agent Pantheon Deliberation Matrix
    if (delib && Array.isArray(delib.agents) && delib.agents.length) {
      const voteCards = delib.agents.map((a) =>
        el("div", { className: "ed-const-vote" }, [
          el("div", { className: "ed-const-vote-head" }, [
            el("strong", {}, a.agent || "Agent"),
            el("span", { className: "cs-badge tone-neutral" }, `${a.stance || "review"} · ${a.confidence_pct || 0}%`),
          ]),
          el("p", { className: "ed-const-vote-desc" }, isEn ? (a.rationale_en || "") : (a.rationale_ko || "")),
        ])
      );
      const conflictTxt = isEn ? delib.conflict_summary_en : delib.conflict_summary_ko;
      sections.push(
        el("div", { className: "ed-const-section" }, [
          el("div", { className: "ed-const-sec-title" }, t("3. 15-판테온 6대 도메인 실엔진 병렬 심의", "3. Pantheon 6-Domain Engine Deliberation")),
          conflictTxt ? el("p", { className: "ed-insight-note" }, conflictTxt) : null,
          el("div", { className: "ed-const-vote-grid" }, voteCards),
        ])
      );
    }

    // 4. 7-Safeguard ActionProposal (execution_authority = false)
    if (proposal && proposal.safeguards) {
      const sg = proposal.safeguards;
      const sgItems = [
        [t("중단 조건", "Stop Condition"), sg.stop_condition],
        [t("검증 롤백", "Tested Rollback"), sg.tested_rollback],
        [t("영향 반경 제한", "Blast Radius Limit"), sg.blast_radius_limit],
        [t("드라이런 영수증", "Dry-Run Receipt"), sg.dry_run_receipt],
        [t("논리 타깃 잠금", "Logical Target Lock"), sg.logical_target_lock],
        [t("멱등성 키", "Idempotency Key"), sg.idempotency_key],
        [t("2단계 감사", "Two-Phase Audit"), sg.two_phase_audit],
      ];
      const localizeConstText = (raw) => {
        const s = String(raw || "").trim();
        if (!s || isEn) return s;
        if (/Maintain continuous observation/i.test(s)) return "상시 관측 유지 및 T0 모의 검증(Shadow) 보호 규칙 연결";
        if (/Verified inverse IaC\/ARM patch snapshot/i.test(s)) return "검증된 역방향 IaC/ARM 스냅샷으로 이전 상태 자동 복구 가능";
        if (/Bounded to <=\s*(\d+)\s*resource/i.test(s)) {
          const m = s.match(/Bounded to <=\s*(\d+)\s*resource/i);
          return `명시된 대상 범위 내 리소스 최대 ${m ? m[1] : "1"}개로 영향 반경 제한`;
        }
        if (/Abort immediately on/i.test(s)) return "오류율 증가 또는 정책 위반 감지 시 즉시 중단";
        if (/Dry-run/i.test(s) && /passed|verified/i.test(s)) return "사전 모의 검증(Dry-Run) 영수증 확인됨 (변경 미실행)";
        if (/Two-phase|append-only/i.test(s)) return "실행 전·후 2단계 변경 불가 운영 이력 기록";
        return s;
      };
      const sgRows = sgItems.map(([k, v]) => {
        const valEl = el("span", { className: "ed-const-row-val" });
        const rawVal = localizeConstText(v);
        if (typeof window.fdaiRenderInlineCodeText === "function") {
          window.fdaiRenderInlineCodeText(valEl, rawVal);
        } else {
          valEl.textContent = rawVal.replace(/`([^`\n]+)`/g, "$1");
        }
        return el("div", { className: "ed-const-row" }, [
          el("span", { className: "ed-const-row-key" }, k),
          valEl,
        ]);
      });
      const pipe = Array.isArray(proposal.closed_loop_pipeline) ? proposal.closed_loop_pipeline.join(" → ") : "";
      const deniedTag = proposal.constitutional_denied
        ? t("A4 헌법적 거부(자동 차단)", "A4 Constitutional Deny")
        : t(`${proposal.risk_class || "A2"} · 담당자 승인`, `${proposal.risk_class || "A2"} · Approval Required`);
      const summaryText = localizeConstText(proposal.action_summary || "");
      sections.push(
        el("div", { className: "ed-const-section" }, [
          el("div", { className: "ed-const-sec-title" }, `${t("4. 7대 안전장치 조치 제안", "4. 7-Safeguard Action Proposal")} (${deniedTag} · ${t("조회 전용", "Read-only")})`),
          el("p", { className: "ed-insight-note" }, `${summaryText}${pipe ? ` · ${pipe}` : ""}`),
          el("div", { className: "ed-const-list" }, sgRows),
        ])
      );
    }

    // 5. Norns T2->T0 OPA Rego Shadow Distillation (one-click persist with race & timeout guard)
    if (norns && norns.rego_source) {
      const saveBtn = el(
        "button",
        { type: "button", className: "ed-btn ed-const-distill-btn" },
        t("Norns T0 Shadow Rego 규칙으로 저장", "Save as Norns T0 Shadow Rego Rule")
      );
      const statusMsg = el("span", { className: "ed-insight-note" }, "");
      let nornsSaving = false;
      saveBtn.addEventListener("click", async () => {
        if (nornsSaving || saveBtn.dataset.saved === "1") return;
        nornsSaving = true;
        saveBtn.disabled = true;
        const liveEn = !!(window.fdaiV4I18n && typeof window.fdaiV4I18n.isEn === "function" && window.fdaiV4I18n.isEn());
        const lt = (ko, en) => (liveEn ? en : ko);
        statusMsg.textContent = lt("Shadow Rego 저장 중…", "Saving Shadow Rego…");
        const ctrl = typeof AbortController === "function" ? new AbortController() : null;
        const timer = ctrl ? window.setTimeout(() => ctrl.abort(), 10000) : null;
        try {
          const resp = await fetch("/api/v4/chat/distill-rule", {
            method: "POST",
            headers: { "Content-Type": "application/json", Accept: "application/json" },
            signal: ctrl ? ctrl.signal : undefined,
            body: JSON.stringify({
              rule_slug: norns.rule_id || "ops_guard",
              finding_title: norns.finding_title || "Verified Finding",
              resource_kind: norns.resource_kind || "network-resource",
              condition_summary: norns.finding_title || "verified finding > 0",
              promotion_mode: "shadow",
              persist: true,
            }),
          });
          const data = await resp.json().catch(() => ({}));
          if (resp.ok && data.distilled) {
            saveBtn.dataset.saved = "1";
            statusMsg.textContent = data.saved
              ? lt(`Shadow 저장 완료 (${data.rule?.rule_id || norns.rule_id} · promotion_mode=shadow)`, `Saved in shadow mode (${data.rule?.rule_id || norns.rule_id})`)
              : lt(`Shadow Rego 합성 완료 (${data.rule?.rule_id || norns.rule_id})`, `Distilled (${data.rule?.rule_id || norns.rule_id})`);
            saveBtn.textContent = lt("Shadow 규칙 저장됨", "Saved in Shadow");
          } else {
            const errReason = data.error || data.reason || `HTTP ${resp.status}`;
            statusMsg.textContent = lt(`저장 거부 (${errReason})`, `Save rejected (${errReason})`);
            saveBtn.disabled = false;
          }
        } catch {
          statusMsg.textContent = lt("요청 시간 초과 또는 네트워크 오류", "Request timed out or network error");
          saveBtn.disabled = false;
        } finally {
          if (timer) window.clearTimeout(timer);
          nornsSaving = false;
        }
      });

      const codePre = window.fdaiCodeHighlight && typeof window.fdaiCodeHighlight.createBlock === "function"
        ? window.fdaiCodeHighlight.createBlock(norns.rego_source, "rego", { title: `${norns.rule_id || "norns-t0"}.rego`, compact: true })
        : el("pre", { className: "ed-insight-code cs-code-block" }, norns.rego_source);
      sections.push(
        el("div", { className: "ed-const-section" }, [
          el("div", { className: "ed-const-sec-title" }, `${t("5. Norns T2→T0 OPA Rego Shadow 자동 증류", "5. Norns T2->T0 OPA Rego Shadow Distillation")} (${norns.rule_id || "norns-t0"} · shadow)`),
          codePre,
          el("div", { className: "ed-const-actions" }, [saveBtn, statusMsg]),
        ])
      );
    }

    if (!sections.length) return null;
    return el("details", { className: "ed-constitutional-card", "data-constitutional-card": "1" }, [
      el("summary", { className: "ed-session-insight-head" }, [
        createStateGlyph("done"),
        el("span", { className: "ed-eyebrow" }, t("거버넌스 검증", "Governance Verification")),
        el("span", { className: "ed-session-insight-title" }, headline),
        el("span", { className: "ed-chev", "aria-hidden": "true" }),
      ]),
      el("div", { className: "ed-session-insight-body" }, sections),
    ]);
  }

  /* 6b. Zero-Dependency Declarative AG-UI Visuals Preference (Sidebar default OFF, Fullscreen default ON) + Pure-SVG/DOM Surface Renderer */
  const VISUALS_KEY_FULL = "fdai-chat-visuals-fullscreen";
  const VISUALS_KEY_SIDEBAR = "fdai-chat-visuals-sidebar";
  function detectVisualSurfaceMode() {
    try {
      const sidebar = document.getElementById("fdaiChatSidebar");
      if (sidebar && !sidebar.classList.contains("is-fullscreen")) {
        return "sidebar";
      }
    } catch (_e) { if (window.__fdaiReportDiag) window.__fdaiReportDiag("fdai-chat-engine", _e); }
    return "fullscreen";
  }
  function readVisualsEnabled(explicitMode) {
    const mode = explicitMode || detectVisualSurfaceMode();
    const key = mode === "sidebar" ? VISUALS_KEY_SIDEBAR : VISUALS_KEY_FULL;
    const defaultVal = mode !== "sidebar";
    try {
      const v = window.localStorage.getItem(key);
      if (v === "0" || v === "false") return false;
      if (v === "1" || v === "true") return true;
      return defaultVal;
    } catch {
      return defaultVal;
    }
  }
  function syncVisualToggleButtons(enabled) {
    const isEn = !!(window.fdaiV4I18n && typeof window.fdaiV4I18n.isEn === "function" && window.fdaiV4I18n.isEn());
    document.querySelectorAll("[data-chat-visuals-toggle]").forEach((btn) => {
      btn.setAttribute("aria-checked", enabled ? "true" : "false");
      btn.classList.toggle("is-on", enabled);
      const lbl = btn.querySelector(".ed-visuals-toggle-lbl");
      if (lbl) lbl.textContent = enabled ? (isEn ? "On" : "켜짐") : (isEn ? "Off" : "꺼짐");
    });
  }
  function syncVisualsDomState(enabled) {
    try {
      document.documentElement.setAttribute("data-chat-visuals", enabled ? "on" : "off");
      syncVisualToggleButtons(enabled);
    } catch (_e) { if (window.__fdaiReportDiag) window.__fdaiReportDiag("fdai-chat-engine", _e); }
  }
  function setVisualsEnabled(enabled, explicitMode) {
    const mode = explicitMode || detectVisualSurfaceMode();
    const key = mode === "sidebar" ? VISUALS_KEY_SIDEBAR : VISUALS_KEY_FULL;
    const flag = !!enabled;
    try {
      window.localStorage.setItem(key, flag ? "1" : "0");
    } catch (_e) { if (window.__fdaiReportDiag) window.__fdaiReportDiag("fdai-chat-engine", _e); }
    syncVisualsDomState(flag);
    try {
      window.dispatchEvent(new CustomEvent("fdai:chat-visuals-change", { detail: { enabled: flag, mode } }));
    } catch (_e) { if (window.__fdaiReportDiag) window.__fdaiReportDiag("fdai-chat-engine", _e); }
    return flag;
  }
  syncVisualsDomState(readVisualsEnabled());
  document.addEventListener("click", (ev) => {
    const btn = ev.target && typeof ev.target.closest === "function"
      ? ev.target.closest("[data-chat-visuals-toggle]")
      : null;
    if (!btn) return;
    ev.preventDefault();
    const mode = detectVisualSurfaceMode();
    setVisualsEnabled(!readVisualsEnabled(mode), mode);
  });
  window.addEventListener("fdai:locale-change", () => syncVisualToggleButtons(readVisualsEnabled()));
  window.fdaiChatVisuals = {
    detectMode: detectVisualSurfaceMode,
    isEnabled: readVisualsEnabled,
    setEnabled: setVisualsEnabled,
    sync: (explicitMode) => syncVisualsDomState(readVisualsEnabled(explicitMode)),
  };

  function safeAzureIconPath(rawIcon, kind) {
    const s = String(rawIcon || "").trim();
    if (s.startsWith("/azure-icons/") && s.endsWith(".svg") && !s.includes("..")) {
      return s;
    }
    const map = {
      vnet: "/azure-icons/virtual-network.svg",
      subnet: "/azure-icons/subnet.svg",
      nsg: "/azure-icons/network-security-group.svg",
      pe: "/azure-icons/private-endpoint.svg",
      firewall: "/azure-icons/firewall.svg",
      aks: "/azure-icons/kubernetes-services.svg",
      pod: "/azure-icons/kubernetes-services.svg",
      vm: "/azure-icons/virtual-machine.svg",
      vmss: "/azure-icons/vm-scale-sets.svg",
      nic: "/azure-icons/network-interface.svg",
      lb: "/azure-icons/load-balancer.svg",
      pip: "/azure-icons/public-ip.svg",
      rg: "/azure-icons/resource-groups.svg",
      keyvault: "/azure-icons/key-vault.svg",
      postgres: "/azure-icons/postgresql.svg",
      database: "/azure-icons/postgresql.svg",
      disk: "/azure-icons/storage-account.svg",
      run_command: "/azure-icons/resource-graph.svg",
      container_app: "/azure-icons/container-apps.svg",
      acr: "/azure-icons/container-registry.svg",
      identity: "/azure-icons/managed-identity.svg",
      dns: "/azure-icons/dns-zones.svg",
      apim: "/azure-icons/api-management-services.svg",
      openai: "/azure-icons/azure-openai.svg",
      storage: "/azure-icons/storage-account.svg",
      monitor: "/azure-icons/monitor.svg",
      policy: "/azure-icons/alerts.svg",
    };
    return map[String(kind || "").toLowerCase()] || "/azure-icons/resource-graph.svg";
  }

  function createAgUiSurfaceCard(surface, opts) {
    if (!surface || typeof surface !== "object" || !surface.kind) return null;
    const o = opts || {};
    const isEn = !!(window.fdaiV4I18n && typeof window.fdaiV4I18n.isEn === "function" && window.fdaiV4I18n.isEn());
    const t = (ko, en) => (isEn ? en : ko);
    const title = isEn ? (surface.title_en || surface.title_ko || surface.kind) : (surface.title_ko || surface.title_en || surface.kind);
    const subtitle = isEn ? (surface.subtitle_en || surface.subtitle_ko || "") : (surface.subtitle_ko || surface.subtitle_en || "");
    const payload = surface.payload && typeof surface.payload === "object" ? surface.payload : {};

    const toolsWrap = el("div", { className: "ed-agui-tools" });
    if (surface.epistemic_rank) {
      toolsWrap.appendChild(el("span", { className: "cs-badge tone-neutral" }, `R${surface.epistemic_rank}`));
    }
    const bodyWrap = el("div", { className: "ed-agui-body" });
    const card = el(
      "section",
      {
        className: "ed-agui-card",
        "data-agui-surface": String(surface.surface_id || ""),
        "data-agui-kind": String(surface.kind || ""),
        "aria-label": title,
      },
      [
        el("div", { className: "ed-agui-head" }, [
          el("div", { className: "ed-agui-head-text" }, [
            el("span", { className: "ed-agui-title" }, title),
            subtitle ? el("span", { className: "ed-agui-sub" }, subtitle) : null,
          ]),
          toolsWrap,
        ]),
        bodyWrap,
      ]
    );

    const dispatchUiAction = async (actionId, params) => {
      const ctrl = typeof AbortController === "function" ? new AbortController() : null;
      const timer = ctrl ? window.setTimeout(() => ctrl.abort(), 10000) : null;
      try {
        const resp = await fetch("/api/v4/chat/ui-action", {
          method: "POST",
          headers: { "Content-Type": "application/json", Accept: "application/json" },
          signal: ctrl ? ctrl.signal : undefined,
          body: JSON.stringify({ action_id: actionId, params: params || {} }),
        });
        const data = await resp.json().catch(() => ({}));
        return { ok: resp.ok, status: resp.status, data };
      } catch {
        return { ok: false, status: 0, data: { error: "network_or_timeout" } };
      } finally {
        if (timer) window.clearTimeout(timer);
      }
    };

    if (surface.kind === "topology_graph") {
      let graphCleanupCtrl = null;
      let activeGraphRo = null;
      const renderGraphContent = (graphPayload) => {
        if (graphCleanupCtrl) {
          try { graphCleanupCtrl.abort(); } catch (_e) { if (window.__fdaiReportDiag) window.__fdaiReportDiag("fdai-chat-engine", _e); }
        }
        if (activeGraphRo) {
          try { activeGraphRo.disconnect(); } catch (_e) { if (window.__fdaiReportDiag) window.__fdaiReportDiag("fdai-chat-engine", _e); }
          activeGraphRo = null;
        }
        graphCleanupCtrl = typeof AbortController === "function" ? new AbortController() : null;
        const graphSig = graphCleanupCtrl ? graphCleanupCtrl.signal : undefined;
        bodyWrap.replaceChildren();
        const nodes = Array.isArray(graphPayload.nodes) ? graphPayload.nodes : [];
        const edges = Array.isArray(graphPayload.edges) ? graphPayload.edges : [];
        const columns = Array.isArray(graphPayload.columns) ? graphPayload.columns : [];
        const vb = graphPayload.view_box || { width: 760, height: 280 };
        const vbW = Math.max(360, Number(vb.width) || 760);
        const vbH = Math.max(200, Number(vb.height) || 280);
        let zoom = 1.0;

        const svg = svgNode("svg", "ed-agui-svg", {
          viewBox: `0 0 ${vbW} ${vbH}`,
          role: "img",
          "aria-label": title,
        });
        const defs = svgNode("defs", "");
        const markerId = `agui-arrow-${String(surface.surface_id || "g").replace(/[^a-zA-Z0-9_-]/g, "")}-${Math.floor(Math.random() * 10000)}`;
        const marker = svgNode("marker", "", {
          id: markerId,
          viewBox: "0 0 10 10",
          refX: "8",
          refY: "5",
          markerWidth: "6",
          markerHeight: "6",
          orient: "auto-start-reverse",
        });
        marker.appendChild(svgNode("path", "", { d: "M 0 1 L 10 5 L 0 9 z", fill: "currentColor" }));
        defs.appendChild(marker);
        svg.appendChild(defs);

        const laneLayer = svgNode("g", "ed-agui-lane-layer");
        const edgeLayer = svgNode("g", "ed-agui-edge-layer");
        const nodeLayer = svgNode("g", "ed-agui-node-layer");
        svg.append(laneLayer, edgeLayer, nodeLayer);

        // Structured hop column lane guides & headers
        columns.forEach((col) => {
          const cx = Number(col.x) || 0;
          const cw = Number(col.w) || 216;
          laneLayer.appendChild(
            svgNode("rect", "ed-agui-lane-bg", {
              x: String(cx - 8),
              y: "8",
              width: String(cw + 16),
              height: String(Math.max(120, vbH - 16)),
              rx: "6",
            })
          );
          const hdrTxt = svgNode("text", "ed-agui-lane-hdr", {
            x: String(cx + 4),
            y: "28",
          });
          const lbl = isEn ? (col.label_en || `Hop ${col.hop}`) : (col.label_ko || `Hop ${col.hop}`);
          hdrTxt.textContent = `${lbl} · ${col.count || 0}`;
          laneLayer.appendChild(hdrTxt);
        });

        const edgeDomRefs = [];
        edges.forEach((e) => {
          const safeD = safeSvgPathD(e.path_d);
          if (!safeD) return;
          const path = svgNode("path", "ed-agui-edge", {
            d: safeD,
            "marker-end": `url(#${markerId})`,
          });
          edgeLayer.appendChild(path);
          if ((e.label_ko || e.label_en || e.link_type) && Number.isFinite(e.mid_x) && Number.isFinite(e.mid_y)) {
            const rawLbl = String(isEn ? (e.label_en || e.link_type || "") : (e.label_ko || e.link_type || "")).slice(0, 18);
            const hasCjk = /[\u3130-\uD7AF]/.test(rawLbl);
            const pillW = Math.max(46, Math.round(rawLbl.length * (hasCjk ? 11.2 : 6.8) + 16));
            const pill = svgNode("rect", "ed-agui-edge-pill", {
              x: String(Number(e.mid_x) - pillW / 2),
              y: String(Number(e.mid_y) - 11),
              width: String(pillW),
              height: "18",
              rx: "9",
            });
            const lbl = svgNode("text", "ed-agui-edge-lbl", {
              x: String(e.mid_x),
              y: String(Number(e.mid_y) + 2),
              "text-anchor": "middle",
            });
            lbl.textContent = rawLbl;
            edgeLayer.append(pill, lbl);
          }
          edgeDomRefs.push({ edge: e, el: path });
        });

        const selLabel = el("span", {}, t("노드를 클릭해 3-hop 확장 또는 심층 질문을 실행하세요.", "Click any node to re-center 3-hop graph or ask a follow-up."));
        const expandBtn = el("button", { type: "button", className: "ed-agui-tool-btn", hidden: true }, t("3-hop 재탐색", "Re-center 3-hop"));
        const askBtn = el("button", { type: "button", className: "ed-agui-tool-btn", hidden: true }, t("이 리소스 질문", "Ask about node"));
        const selBar = el("div", { className: "ed-agui-selbar" }, [selLabel, el("div", { className: "ed-agui-tools" }, [expandBtn, askBtn])]);
        let selectedNode = null;
        const nodeDomMap = new Map();

        const selectNode = (n) => {
          selectedNode = n;
          nodeDomMap.forEach((g, id) => g.classList.toggle("is-selected", id === n.id));
          edgeDomRefs.forEach((ref) => {
            const linked = ref.edge.from === n.id || ref.edge.to === n.id;
            ref.el.classList.toggle("is-highlight", linked);
          });
          const kLbl = isEn ? (n.kind_label_en || n.kind) : (n.kind_label_ko || n.kind);
          const zLbl = isEn ? (n.zone_label_en || `Hop ${n.hop}`) : (n.zone_label_ko || `Hop ${n.hop}`);
          selLabel.textContent = `${n.label} (${kLbl} · ${zLbl})`;
          expandBtn.hidden = false;
          askBtn.hidden = typeof o.onQuickAsk !== "function";
        };

        nodes.forEach((n) => {
          const g = svgNode("g", `ed-agui-node${n.is_seed ? " is-seed" : ""}`, {
            transform: `translate(${Number(n.x) || 0}, ${Number(n.y) || 0})`,
            tabindex: "0",
            role: "button",
            "aria-label": `${n.label} (${n.kind}, Hop ${n.hop})`,
          });
          const w = Number(n.w) || 216;
          const h = Number(n.h) || 52;
          const titleTag = svgNode("title", "");
          titleTag.textContent = `${n.label}\n${n.id}`;
          g.appendChild(titleTag);
          g.appendChild(svgNode("rect", "", { width: String(w), height: String(h) }));
          // Official local Azure SVG icon
          const iconHref = safeAzureIconPath(n.icon, n.kind);
          const iconImg = svgNode("image", "ed-agui-node-icon", {
            href: iconHref,
            x: "10",
            y: String(Math.round((h - 24) / 2)),
            width: "24",
            height: "24",
          });
          g.appendChild(iconImg);
          const tMain = svgNode("text", "ed-agui-node-title", { x: "42", y: "22" });
          const rawName = String(n.label || "");
          tMain.textContent = rawName.length > 24 ? `${rawName.slice(0, 23)}…` : rawName;
          const tSub = svgNode("text", "ed-agui-node-sub", { x: "42", y: "39" });
          const kLbl = isEn ? (n.kind_label_en || n.kind || "Resource") : (n.kind_label_ko || n.kind || "리소스");
          const zLbl = isEn ? (n.zone_label_en || `Hop ${Number(n.hop) || 0}`) : (n.zone_label_ko || `Hop ${Number(n.hop) || 0}`);
          tSub.textContent = `${kLbl} · ${zLbl}`;
          g.append(tMain, tSub);
          g.addEventListener("click", () => selectNode(n));
          g.addEventListener("keydown", (ev) => {
            if (ev.key === "Enter" || ev.key === " ") {
              ev.preventDefault();
              selectNode(n);
            }
          });
          nodeLayer.appendChild(g);
          nodeDomMap.set(n.id, g);
        });

        expandBtn.addEventListener("click", async () => {
          if (!selectedNode) return;
          expandBtn.disabled = true;
          selLabel.textContent = t(`${selectedNode.label} 기준 3-hop 재탐색 중…`, `Re-centering 3-hop on ${selectedNode.label}…`);
          const res = await dispatchUiAction("expand_hop", { node_id: selectedNode.id, max_hops: 3 });
          expandBtn.disabled = false;
          if (res.ok && res.data && res.data.surface && res.data.surface.payload) {
            renderGraphContent(res.data.surface.payload);
          } else {
            selLabel.textContent = t("연결된 추가 3-hop 에지가 없거나 조회할 수 없습니다.", "No additional 3-hop edges found.");
          }
        });
        askBtn.addEventListener("click", () => {
          if (!selectedNode || typeof o.onQuickAsk !== "function") return;
          o.onQuickAsk(
            isEn
              ? `Analyze the dependencies, posture risks, and recent changes for ${selectedNode.label}`
              : `${selectedNode.label} 리소스의 연결 관계, 보안/운영 위험 및 최근 변경 이력을 심층 분석해줘`
          );
        });

        // Responsive narrow-viewport (<=480px) tree-list fallback with icons
        const treeFallback = el(
          "div",
          { className: "ed-agui-tree", hidden: true },
          nodes.map((n) => {
            const kLbl = isEn ? (n.kind_label_en || n.kind) : (n.kind_label_ko || n.kind);
            const rowBtn = el("button", { type: "button", className: "ed-agui-tree-row" }, [
              el("span", { className: "ed-agui-tree-name" }, [
                el("img", { src: safeAzureIconPath(n.icon, n.kind), alt: "", width: "16", height: "16" }),
                el("strong", {}, String(n.label || "")),
              ]),
              el("span", { className: "cs-badge tone-neutral" }, `${kLbl} · Hop ${n.hop || 0}`),
            ]);
            rowBtn.addEventListener("click", () => selectNode(n));
            return rowBtn;
          })
        );

        // Canvas stage with Ctrl+Scroll zoom, drag pan, and translucent canvas-covering guidance overlay
        const svgWrap = el("div", { className: "ed-agui-svg-wrap ed-agui-canvas-scroll" }, svg);
        const zoomOverlay = el(
          "div",
          { className: "ed-agui-zoom-overlay", "aria-hidden": "true" },
          el("span", { className: "ed-agui-zoom-overlay-pill" }, t("Ctrl + 스크롤로 확대/축소 · 드래그로 이동", "Hold Ctrl + Scroll to zoom · Drag to pan"))
        );
        const cornerHint = el(
          "div",
          { className: "ed-agui-canvas-hint", "aria-hidden": "true" },
          t("Ctrl + 스크롤 확대/축소 · 드래그 이동", "Ctrl + Scroll zoom · Drag pan")
        );
        const canvasStage = el("div", { className: "ed-agui-canvas-stage" }, [svgWrap, zoomOverlay, cornerHint]);

        const zoomInBtn = el("button", { type: "button", className: "ed-agui-tool-btn", "aria-label": t("확대", "Zoom in") }, "+");
        const zoomOutBtn = el("button", { type: "button", className: "ed-agui-tool-btn", "aria-label": t("축소", "Zoom out") }, "−");
        const resetBtn = el("button", { type: "button", className: "ed-agui-tool-btn" }, "100%");
        const fsBtn = el("button", { type: "button", className: "ed-agui-tool-btn" }, t("전체화면", "Fullscreen"));
        const exportBtn = el("button", { type: "button", className: "ed-agui-tool-btn" }, "SVG");

        // True-pixel zoom: NEVER stretch viewBox > 1:1 on initial fit (keeps SVG fonts crisp 12px),
        // and apply explicit px width/height so global `svg { max-width: 100% }` can NEVER block zoom!
        const computeFitZoom = (containerEl) => {
          const cw = (containerEl && containerEl.clientWidth) ? containerEl.clientWidth - 20 : 720;
          if (cw <= 0) return 0.9;
          return Math.max(0.55, Math.min(1.0, cw / vbW));
        };
        const applyZoom = (anchorEvent) => {
          const prevW = parseFloat(svg.style.width) || (vbW * zoom);
          const prevH = parseFloat(svg.style.height) || (vbH * zoom);
          zoom = Math.max(0.45, Math.min(2.8, Math.round(zoom * 100) / 100));
          const nextW = Math.round(vbW * zoom);
          const nextH = Math.round(vbH * zoom);
          svg.setAttribute("width", String(nextW));
          svg.setAttribute("height", String(nextH));
          svg.style.width = `${nextW}px`;
          svg.style.height = `${nextH}px`;
          resetBtn.textContent = `${Math.round(zoom * 100)}%`;
          if (anchorEvent && prevW > 0 && prevH > 0) {
            const rect = svgWrap.getBoundingClientRect();
            const relX = (svgWrap.scrollLeft + (anchorEvent.clientX - rect.left)) / prevW;
            const relY = (svgWrap.scrollTop + (anchorEvent.clientY - rect.top)) / prevH;
            svgWrap.scrollLeft = Math.max(0, relX * nextW - (anchorEvent.clientX - rect.left));
            svgWrap.scrollTop = Math.max(0, relY * nextH - (anchorEvent.clientY - rect.top));
          }
        };

        let overlayTimer = null;
        const flashZoomOverlay = () => {
          zoomOverlay.classList.add("is-visible");
          if (overlayTimer) window.clearTimeout(overlayTimer);
          overlayTimer = window.setTimeout(() => zoomOverlay.classList.remove("is-visible"), 1800);
        };
        svgWrap.addEventListener(
          "wheel",
          (ev) => {
            if (ev.ctrlKey || ev.metaKey) {
              ev.preventDefault();
              ev.stopPropagation();
              zoom += ev.deltaY < 0 ? 0.18 : -0.18;
              applyZoom(ev);
            } else {
              flashZoomOverlay();
            }
          },
          { passive: false }
        );

        let dragState = null;
        svgWrap.addEventListener("mousedown", (ev) => {
          if (ev.button !== 0 || ev.target.closest(".ed-agui-node")) return;
          dragState = { x: ev.clientX, y: ev.clientY, sl: svgWrap.scrollLeft, st: svgWrap.scrollTop };
          svgWrap.classList.add("is-dragging");
        });
        window.addEventListener("mousemove", (ev) => {
          if (!dragState) return;
          svgWrap.scrollLeft = dragState.sl - (ev.clientX - dragState.x);
          svgWrap.scrollTop = dragState.st - (ev.clientY - dragState.y);
        }, graphSig ? { signal: graphSig } : undefined);
        window.addEventListener("mouseup", () => {
          if (!dragState) return;
          dragState = null;
          svgWrap.classList.remove("is-dragging");
        }, graphSig ? { signal: graphSig } : undefined);

        zoomInBtn.addEventListener("click", () => { zoom += 0.25; applyZoom(); });
        zoomOutBtn.addEventListener("click", () => { zoom -= 0.25; applyZoom(); });
        resetBtn.addEventListener("click", () => { zoom = computeFitZoom(svgWrap); applyZoom(); });
        exportBtn.addEventListener("click", () => {
          try {
            const xml = new XMLSerializer().serializeToString(svg);
            const blob = new Blob([xml], { type: "image/svg+xml;charset=utf-8" });
            const url = URL.createObjectURL(blob);
            const a = document.createElement("a");
            a.href = url;
            a.download = `${String(surface.surface_id || "fdai-topology").replace(/[^a-zA-Z0-9_-]/g, "_")}.svg`;
            a.click();
            window.setTimeout(() => URL.revokeObjectURL(url), 1500);
          } catch (_e) { if (window.__fdaiReportDiag) window.__fdaiReportDiag("fdai-chat-engine", _e); }
        });

        // Fullscreen Lightbox Modal for comfortable full-viewport graph exploration
        fsBtn.addEventListener("click", () => {
          const prevZoom = zoom;
          const fsZoomOut = el("button", { type: "button", className: "ed-agui-tool-btn" }, "−");
          const fsZoomFit = el("button", { type: "button", className: "ed-agui-tool-btn" }, t("화면 맞춤", "Fit"));
          const fsZoomIn = el("button", { type: "button", className: "ed-agui-tool-btn" }, "+");
          const fsCloseBtn = el("button", { type: "button", className: "ed-agui-tool-btn" }, t("닫기 (Esc)", "Close (Esc)"));
          const fsBody = el("div", { className: "ed-agui-fs-body" });
          const modal = el("div", { className: "ed-agui-fs-modal", role: "dialog", "aria-modal": "true", "aria-label": title }, [
            el("div", { className: "ed-agui-fs-head" }, [
              el("div", { className: "ed-agui-head-text" }, [
                el("span", { className: "ed-agui-title" }, title),
                subtitle ? el("span", { className: "ed-agui-sub" }, subtitle) : null,
              ]),
              el("div", { className: "ed-agui-tools" }, [fsZoomOut, fsZoomFit, fsZoomIn, fsCloseBtn]),
            ]),
            fsBody,
          ]);
          const backdrop = el("div", { className: "ed-agui-fs-backdrop" }, modal);
          const closeFs = () => {
            document.removeEventListener("keydown", onEsc);
            canvasStage.classList.remove("is-fullscreen-stage");
            canvasStage.hidden = false;
            bodyWrap.prepend(canvasStage);
            bodyWrap.appendChild(selBar);
            zoom = prevZoom;
            applyZoom();
            backdrop.remove();
          };
          const onEsc = (ev) => {
            if (ev.key === "Escape") {
              ev.preventDefault();
              closeFs();
            }
          };
          fsCloseBtn.addEventListener("click", closeFs);
          backdrop.addEventListener("click", (ev) => {
            if (ev.target === backdrop) closeFs();
          });
          fsZoomIn.addEventListener("click", () => { zoom += 0.25; applyZoom(); });
          fsZoomOut.addEventListener("click", () => { zoom -= 0.25; applyZoom(); });
          fsZoomFit.addEventListener("click", () => { zoom = computeFitZoom(svgWrap); applyZoom(); });
          document.addEventListener("keydown", onEsc);
          canvasStage.hidden = false;
          canvasStage.classList.add("is-fullscreen-stage");
          fsBody.append(canvasStage, selBar);
          document.body.appendChild(backdrop);
          window.requestAnimationFrame(() => {
            zoom = Math.min(1.15, Math.max(0.85, computeFitZoom(svgWrap)));
            applyZoom();
          });
        });

        toolsWrap.querySelectorAll("[data-agui-zoom-ctl]").forEach((n) => n.remove());
        [zoomOutBtn, resetBtn, zoomInBtn, fsBtn, exportBtn].forEach((b) => {
          b.setAttribute("data-agui-zoom-ctl", "1");
          toolsWrap.appendChild(b);
        });

        bodyWrap.append(canvasStage, treeFallback, selBar);
        window.requestAnimationFrame(() => {
          zoom = computeFitZoom(svgWrap);
          applyZoom();
        });

        if (typeof ResizeObserver === "function") {
          activeGraphRo = new ResizeObserver((entries) => {
            if (canvasStage.classList.contains("is-fullscreen-stage")) return;
            const w = entries[0]?.contentRect?.width || 600;
            const narrow = w > 0 && w <= 440;
            canvasStage.hidden = narrow;
            treeFallback.hidden = !narrow;
          });
          activeGraphRo.observe(card);
        }
      };
      renderGraphContent(payload);
    } else if (surface.kind === "cidr_overlap_map") {
      const tracks = Array.isArray(payload.tracks) ? payload.tracks : [];
      // Clear Legend bar so users immediately understand Track A, Track B, and Collision Zone
      const legend = el("div", { className: "ed-agui-cidr-legend" }, [
        el("span", { className: "ed-agui-legend-item" }, [el("span", { className: "ed-agui-swatch seg-a" }), el("span", {}, t("VNet A 주소 대역", "VNet A CIDR"))]),
        el("span", { className: "ed-agui-legend-item" }, [el("span", { className: "ed-agui-swatch seg-b" }), el("span", {}, t("VNet B 주소 대역", "VNet B CIDR"))]),
        el("span", { className: "ed-agui-legend-item" }, [el("span", { className: "ed-agui-swatch seg-ov" }), el("span", {}, t("겹침(충돌) IP 구간", "Overlapping IP Range"))]),
      ]);
      bodyWrap.appendChild(legend);

      const listWrap = el("div", { className: "ed-agui-cidr-list" });
      const INITIAL_SHOW = 5;
      const hiddenCards = [];

      tracks.forEach((tr, idx) => {
        const relLabel = isEn
          ? (tr.relation_en || tr.relation || "Overlap")
          : (tr.relation_ko || (tr.relation === "identical" ? "완전 동일 대역" : tr.relation === "contains" ? "A가 B 포함" : tr.relation === "contained_by" ? "B가 A 포함" : "부분 대역 충돌"));
        const ovLeft = Number(tr.overlap_left_pct) || 0;
        const ovWidth = Number(tr.overlap_width_pct) || 0;

        const buildLane = (vnetName, cidrText, ipCountFmt, leftPct, widthPct, segClass) =>
          el("div", { className: "ed-agui-cidr-lane" }, [
            el("div", { className: "ed-agui-cidr-lane-lbl" }, [
              el("img", { src: "/azure-icons/virtual-network.svg", alt: "", width: "14", height: "14" }),
              el("span", { className: "ed-agui-cidr-vnet" }, String(vnetName || "")),
              el("code", { className: "cs-inline-code" }, String(cidrText || "")),
              ipCountFmt ? el("span", { className: "ed-agui-cidr-ips" }, `${ipCountFmt} IPs`) : null,
            ]),
            el("div", { className: "ed-agui-cidr-rail" }, [
              el("div", { className: `ed-agui-cidr-seg ${segClass}`, style: `left:${Number(leftPct) || 0}%;width:${Math.max(4, Number(widthPct) || 4)}%` }),
              ovWidth > 0
                ? el("div", { className: "ed-agui-cidr-ov-band", style: `left:${ovLeft}%;width:${Math.max(4, ovWidth)}%`, "aria-hidden": "true" })
                : null,
            ]),
          ]);

        const ovCaption = tr.overlap_range
          ? t(
              `충돌 구간: ${tr.overlap_range} (${tr.overlap_ip_count_fmt || tr.overlap_ip_count || ""} IPs) — VNet 피어링 시 라우팅 충돌 발생`,
              `Overlap: ${tr.overlap_range} (${tr.overlap_ip_count_fmt || tr.overlap_ip_count || ""} IPs) — blocks direct VNet peering`
            )
          : t("동일/중첩 IPv4 대역으로 직접 VNet 피어링 불가", "Overlapping IPv4 address space blocks direct peering");

        const pairCard = el("div", { className: "ed-agui-cidr-track", hidden: idx >= INITIAL_SHOW }, [
          el("div", { className: "ed-agui-cidr-pair-head" }, [
            el("span", { className: "ed-agui-cidr-idx" }, `#${idx + 1}`),
            el("span", { className: "cs-badge tone-neutral" }, relLabel),
          ]),
          buildLane(tr.vnet_a, tr.cidr_a, tr.a_ip_count_fmt, tr.a_left_pct, tr.a_width_pct, "seg-a"),
          buildLane(tr.vnet_b, tr.cidr_b, tr.b_ip_count_fmt, tr.b_left_pct, tr.b_width_pct, "seg-b"),
          el("div", { className: "ed-agui-cidr-foot" }, ovCaption),
        ]);
        if (idx >= INITIAL_SHOW) hiddenCards.push(pairCard);
        listWrap.appendChild(pairCard);
      });
      bodyWrap.appendChild(listWrap);

      if (hiddenCards.length > 0) {
        let expanded = false;
        const moreBtn = el(
          "button",
          { type: "button", className: "ed-agui-tool-btn ed-agui-more-btn" },
          t(`나머지 ${hiddenCards.length}쌍 모두 펼치기`, `Show ${hiddenCards.length} more pairs`)
        );
        moreBtn.addEventListener("click", () => {
          expanded = !expanded;
          hiddenCards.forEach((c) => { c.hidden = !expanded; });
          moreBtn.textContent = expanded
            ? t("상위 5쌍만 접기", "Collapse to top 5")
            : t(`나머지 ${hiddenCards.length}쌍 모두 펼치기`, `Show ${hiddenCards.length} more pairs`);
        });
        bodyWrap.appendChild(moreBtn);
      }
    } else if (surface.kind === "twin_conformal_chart") {
      const branches = Array.isArray(payload.branches) ? payload.branches : [];
      if (payload.abstained_unknown) {
        bodyWrap.appendChild(
          el("p", { className: "ed-insight-note" }, t("3-valued 불확실 억제자(Unknown) 감지: 자동 추천을 안전 기권했습니다.", "3-valued Unknown inhibitor detected: automatic recommendation abstained safely."))
        );
      }
      const rowH = 38;
      const svgH = Math.max(84, branches.length * rowH + 28);
      const svg = svgNode("svg", "ed-agui-svg", { viewBox: `0 0 600 ${svgH}`, role: "img", "aria-label": title });
      const plotL = 185;
      const plotR = 560;
      const plotW = plotR - plotL;
      [0, 0.5, 1.0].forEach((tk) => {
        const x = plotL + tk * plotW;
        svg.appendChild(svgNode("line", "ed-agui-edge", { x1: String(x), y1: "8", x2: String(x), y2: String(svgH - 18) }));
        const tx = svgNode("text", "ed-agui-edge-lbl", { x: String(x), y: String(svgH - 4), "text-anchor": "middle" });
        tx.textContent = `${Math.round(tk * 100)}%`;
        svg.appendChild(tx);
      });
      branches.forEach((b, idx) => {
        const cy = 22 + idx * rowH;
        const lbl = svgNode("text", "", { x: "8", y: String(cy + 4), fill: "currentColor", "font-size": "12" });
        lbl.textContent = `${String(b.branch_id || "").slice(0, 22)}${b.recommended ? " ★" : ""}`;
        svg.appendChild(lbl);
        const xLow = plotL + Math.max(0, Math.min(1, Number(b.lower) || 0)) * plotW;
        const xPt = plotL + Math.max(0, Math.min(1, Number(b.point) || 0)) * plotW;
        const xHi = plotL + Math.max(0, Math.min(1, Number(b.upper) || 0)) * plotW;
        svg.appendChild(svgNode("line", "ed-agui-edge is-highlight", { x1: String(xLow), y1: String(cy), x2: String(xHi), y2: String(cy) }));
        svg.appendChild(svgNode("circle", "", { cx: String(xPt), cy: String(cy), r: b.recommended ? "5.5" : "4", fill: b.recommended ? "#2f7d57" : "#4b6f96" }));
        const valT = svgNode("text", "ed-agui-edge-lbl", { x: String(Math.min(592, xHi + 6)), y: String(cy + 4) });
        valT.textContent = `${Number(b.point).toFixed(2)}`;
        svg.appendChild(valT);
      });
      bodyWrap.appendChild(el("div", { className: "ed-agui-svg-wrap" }, svg));
    } else if (surface.kind === "metric_bar_chart") {
      const items = Array.isArray(payload.items) ? payload.items : [];
      const barsWrap = el("div", { className: "ed-agui-bars" });
      items.forEach((it) => {
        const isMeasured = it.measured === true && typeof it.value === "number";
        const valText = isMeasured
          ? `${it.value}${it.unit || ""}${it.detail ? ` · ${it.detail}` : ""}`
          : t("미측정 (0 대체 금지)", "Not measured");
        const fillNode = isMeasured
          ? el("div", { className: `ed-agui-bar-fill tone-${it.tone || "neutral"}`, style: `width:${Math.max(2, Math.min(100, Number(it.pct) || 0))}%` })
          : el("div", { className: "ed-agui-bar-unmeasured", "aria-label": t("미측정", "Not measured") });
        barsWrap.appendChild(
          el("div", { className: "ed-agui-bar-row" }, [
            el("div", { className: "ed-agui-bar-meta" }, [
              el("span", {}, String(it.label || "")),
              el("strong", {}, valText),
            ]),
            el("div", { className: "ed-agui-bar-track" }, fillNode),
          ])
        );
      });
      bodyWrap.appendChild(barsWrap);
    } else if (surface.kind === "bitemporal_timeline") {
      const buckets = Array.isArray(payload.buckets) ? payload.buckets : [];
      if (buckets.length) {
        const bw = Math.max(18, Math.floor(540 / Math.max(1, buckets.length)) - 6);
        const svg = svgNode("svg", "ed-agui-svg", { viewBox: "0 0 580 110", role: "img", "aria-label": title });
        buckets.forEach((bk, i) => {
          const x = 16 + i * (bw + 6);
          const h = Math.max(8, Math.round(((Number(bk.pct) || 10) / 100) * 68));
          const y = 82 - h;
          svg.appendChild(svgNode("rect", "", { x: String(x), y: String(y), width: String(bw), height: String(h), rx: "2", fill: "#4b6f96", opacity: "0.85" }));
          const lbl = svgNode("text", "ed-agui-edge-lbl", { x: String(x + bw / 2), y: "98", "text-anchor": "middle" });
          lbl.textContent = String(bk.label || "").slice(0, 5);
          svg.appendChild(lbl);
        });
        bodyWrap.appendChild(el("div", { className: "ed-agui-svg-wrap" }, svg));
      }
      const evs = Array.isArray(payload.events) ? payload.events.slice(0, 6) : [];
      if (evs.length) {
        bodyWrap.appendChild(
          el(
            "div",
            { className: "ed-agui-tree" },
            evs.map((ev) =>
              el("div", { className: "ed-agui-tree-row" }, [
                el("span", {}, `${ev.name} (${ev.resource_type})`),
                el("span", { className: "cs-badge tone-neutral" }, `${ev.change_kind} · rev ${ev.revision || 1}`),
              ])
            )
          )
        );
      }
    } else if (surface.kind === "pantheon_tradeoff_matrix") {
      const agents = Array.isArray(payload.agents) ? payload.agents : [];
      const barsWrap = el("div", { className: "ed-agui-bars" });
      agents.forEach((a) => {
        barsWrap.appendChild(
          el("div", { className: "ed-agui-bar-row" }, [
            el("div", { className: "ed-agui-bar-meta" }, [
              el("strong", {}, `${a.agent} (${a.stance})`),
              el("span", {}, `${Number(a.confidence_pct) || 0}%`),
            ]),
            el("div", { className: "ed-agui-bar-track" }, el("div", { className: "ed-agui-bar-fill", style: `width:${Math.max(4, Math.min(100, Number(a.confidence_pct) || 0))}%` })),
          ])
        );
      });
      bodyWrap.appendChild(barsWrap);
    } else if (surface.kind === "hil_proposal_surface") {
      const prop = payload.proposal && typeof payload.proposal === "object" ? payload.proposal : {};
      const steps = Array.isArray(prop.closed_loop_pipeline) ? prop.closed_loop_pipeline : [];
      bodyWrap.appendChild(
        el(
          "div",
          { className: "ed-agui-stepper" },
          steps.map((st, idx) => el("span", { className: "ed-agui-step-pill" }, `${idx + 1}. ${st}`))
        )
      );
    } else {
      return null;
    }

    return card;
  }

  function renderAgUiSurfaceDock(surfaces, opts) {
    if (!Array.isArray(surfaces) || !surfaces.length) return null;
    const dock = el("div", { className: "ed-agui-dock", "data-agui-dock": "1" });
    let count = 0;
    surfaces.forEach((s) => {
      const node = createAgUiSurfaceCard(s, opts);
      if (node) {
        dock.appendChild(node);
        count += 1;
      }
    });
    return count > 0 ? dock : null;
  }

  function mountInlineSurfaceAnchors(proseEl, surfaces, opts) {
    if (!proseEl || !Array.isArray(surfaces) || !surfaces.length) return surfaces || [];
    const byId = new Map();
    surfaces.forEach((s) => {
      if (s && s.surface_id) byId.set(String(s.surface_id), s);
    });
    const mounted = new Set();
    proseEl.querySelectorAll("p").forEach((pEl) => {
      const m = String(pEl.textContent || "").trim().match(/^\[\[surface:([a-zA-Z0-9_-]+)\]\]$/);
      if (!m) return;
      const spec = byId.get(m[1]);
      if (!spec) return;
      const card = createAgUiSurfaceCard(spec, opts);
      if (card) {
        pEl.replaceWith(card);
        mounted.add(m[1]);
      }
    });
    return surfaces.filter((s) => s && !mounted.has(String(s.surface_id || "")));
  }

  window.fdaiAgUiRenderer = {
    version: "fdai-ag-ui-v1",
    zeroExternalDeps: true,
    renderSurface: createAgUiSurfaceCard,
    renderDock: renderAgUiSurfaceDock,
    mountInlineAnchors: mountInlineSurfaceAnchors,
  };

  function focusHashedTurnIfPresent(container) {
    const m = String(window.location.hash || "").match(/^#turn-(\d+)$/);
    if (!m || !container) return;
    const node = document.getElementById("turn-" + m[1]);
    if (!node || !container.contains(node) || node.dataset.hashFocused === "1") return;
    node.dataset.hashFocused = "1";
    window.requestAnimationFrame(() => {
      node.scrollIntoView({ behavior: preferReducedMotion() ? "auto" : "smooth", block: "center" });
      node.classList.add("ed-turn-highlight");
      window.setTimeout(() => node.classList.remove("ed-turn-highlight"), 2200);
    });
  }

  /* 6. Turn scaffolding shared by stored and live turns. */
  function buildUserTurn(text, timeLabel, attachments, entering) {
    const kids = [
      el("div", { className: "chat-turn-meta ed-user-meta" }, [
        el("span", null, "운영자"),
        el("span", { className: "ed-time" }, `${timeLabel} KST`),
      ]),
    ];
    if (Array.isArray(attachments) && attachments.length) {
      kids.push(el("div", { className: "chat-turn-meta ed-attach" }, `첨부: ${attachments.join(", ")}`));
    }
    kids.push(el("div", { className: "chat-bubble-user" }, text));
    return el(
      "div",
      {
        className: `chat-turn-user ed-user${entering ? " is-entering" : ""}`,
        "data-sse-turn": "1",
        "data-fx-done": entering ? null : "true",
      },
      kids
    );
  }

