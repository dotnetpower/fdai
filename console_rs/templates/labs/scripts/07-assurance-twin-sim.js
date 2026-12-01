    /* =====================================================================
       PANEL 3 WORKBENCH: Palantir-style What-If Multi-Branch CoW Simulator
       Zero innerHTML, AbortController + seq guard, execution_authority=false
       ===================================================================== */
    const TWIN_SIM_PRESETS = {
      scale_capacity: {
        actionTypeId: "action.capacity.scale_pool",
        branches: [
          { branch_id: "noop", label: "현상 유지 (No-Op)", do_value: 0.0, cost_delta_hint: "0% (현행 유지)" },
          { branch_id: "conservative", label: "보수안 (+1x 용량)", do_value: 1.0, cost_delta_hint: "미측정 (단가 미수집)" },
          { branch_id: "balanced", label: "균형안 (+2x 용량)", do_value: 2.0, cost_delta_hint: "미측정 (단가 미수집)" },
          { branch_id: "aggressive", label: "적극안 (+3x 용량)", do_value: 3.0, cost_delta_hint: "미측정 (단가 미수집)" }
        ]
      },
      network_policy: {
        actionTypeId: "action.network.policy_change",
        branches: [
          { branch_id: "noop", label: "현행 최소 권한 유지", do_value: 0.0, cost_delta_hint: "0% (네트워크 정책)" },
          { branch_id: "private-cidr", label: "사설 대역 한정 허용", do_value: 0.3, cost_delta_hint: "0% (네트워크 정책)" },
          { branch_id: "partner-egress", label: "지정 외부 엔드포인트 허용", do_value: 0.8, cost_delta_hint: "0% (네트워크 정책)" },
          { branch_id: "wildcard-egress", label: "전체 송신 개방 (위험안)", do_value: 2.0, cost_delta_hint: "0% (네트워크 정책)" }
        ]
      },
      region_failover: {
        actionTypeId: "action.dr.region_failover_rehearsal",
        branches: [
          { branch_id: "noop", label: "콜드 스탠바이 (현행)", do_value: 0.0, cost_delta_hint: "0% (현행 유지)" },
          { branch_id: "warm-standby", label: "웜 스탠바이 (+1.5x)", do_value: 1.5, cost_delta_hint: "미측정 (DR 단가 미수집)" },
          { branch_id: "active-passive", label: "액티브-패시브 (+2.5x)", do_value: 2.5, cost_delta_hint: "미측정 (DR 단가 미수집)" },
          { branch_id: "active-active", label: "액티브-액티브 (+4.0x)", do_value: 4.0, cost_delta_hint: "미측정 (DR 단가 미수집)" }
        ]
      },
      cost_sku_rightsize: {
        actionTypeId: "action.cost.rightsize_sku",
        branches: [
          { branch_id: "noop", label: "현행 SKU 유지", do_value: 0.0, cost_delta_hint: "0% (현행 유지)" },
          { branch_id: "trim-1tier", label: "1단계 SKU 축소", do_value: 0.8, cost_delta_hint: "미측정 (SKU 단가 미수집)" },
          { branch_id: "trim-2tier", label: "2단계 SKU 축소", do_value: 1.6, cost_delta_hint: "미측정 (SKU 단가 미수집)" },
          { branch_id: "trim-3tier", label: "과도 축소 (포화 위험)", do_value: 2.8, cost_delta_hint: "미측정 (SKU 단가 미수집)" }
        ]
      }
    };

    const SAMPLE_SIM_TARGETS = [
      { id: "orders-api", label: "orders-api (AKS Workload · Sample)", resource_type: "ContainerApp", link_count: 4 },
      { id: "pg-orders-prod", label: "pg-orders-prod (PostgreSQL · Sample)", resource_type: "PostgreSQL", link_count: 3 },
      { id: "kv-prod-kr", label: "kv-prod-kr (Key Vault · Sample)", resource_type: "KeyVault", link_count: 3 },
      { id: "aks-prod-kr-01", label: "aks-prod-kr-01 (AKS Cluster · Sample)", resource_type: "AKSCluster", link_count: 5 }
    ];

    let simReqSeq = 0;
    let simAbortCtrl = null;
    let prevSimReport = null;
    let lastSimReport = null;
    let activeSimBranchMap = {};

    function parseGuardVal(v) {
      if (v === "true") return true;
      if (v === "false") return false;
      return null;
    }

    function restoreSimControlsFromUrl() {
      if (typeof labUrlParam !== "function") return;
      const scenario = labUrlParam("scenario");
      const scEl = document.getElementById("slSimScenarioSelect");
      if (scEl && scenario && Array.from(scEl.options).some((o) => o.value === scenario)) {
        scEl.value = scenario;
      }
      const target = labUrlParam("target");
      const tgEl = document.getElementById("slSimTargetSelect");
      if (tgEl && target && Array.from(tgEl.options).some((o) => o.value === target)) {
        tgEl.value = target;
      }
      const breaker = labUrlParam("breaker");
      const brEl = document.getElementById("slSimGuardBreaker");
      if (brEl && ["false", "true", "unknown"].includes(breaker)) {
        brEl.value = breaker;
      }
      const guard = labUrlParam("guard");
      const gdEl = document.getElementById("slSimGuardPolicy");
      if (gdEl && ["false", "true", "unknown"].includes(guard)) {
        gdEl.value = guard;
      }
    }

    function syncSimControlsToUrl() {
      if (getActivePanelId() !== "assurance-twin") return;
      const sc = document.getElementById("slSimScenarioSelect")?.value || "scale_capacity";
      const tg = document.getElementById("slSimTargetSelect")?.value || "";
      const br = document.getElementById("slSimGuardBreaker")?.value || "false";
      const gd = document.getElementById("slSimGuardPolicy")?.value || "false";
      setLabUrlParams({
        scenario: sc === "scale_capacity" ? null : sc,
        target: tg || null,
        breaker: br === "false" ? null : br,
        guard: gd === "false" ? null : gd
      });
    }

    function syncTwinSimulatorTargets(targets, isLive) {
      const sel = document.getElementById("slSimTargetSelect");
      if (!sel) return;
      const urlTarget = typeof labUrlParam === "function" ? labUrlParam("target") : "";
      const prevVal = urlTarget || sel.value;
      const list = Array.isArray(targets) && targets.length > 0
        ? targets
        : (isLive ? [{ id: "orders-api", label: "orders-api (온톨로지 리소스 미수집 · 기본 대상)", resource_type: "SandboxTarget", link_count: 0 }] : SAMPLE_SIM_TARGETS);
      const frag = document.createDocumentFragment();
      list.forEach((t) => {
        const opt = document.createElement("option");
        opt.value = t.id || "orders-api";
        const linksSuffix = typeof t.link_count === "number" && t.link_count > 0 ? ` · 연결 ${t.link_count}` : "";
        opt.textContent = `${t.label || t.id}${linksSuffix}`;
        frag.appendChild(opt);
      });
      sel.replaceChildren(frag);
      if (prevVal && Array.from(sel.options).some((o) => o.value === prevVal)) {
        sel.value = prevVal;
      }
      restoreSimControlsFromUrl();
    }

    function formatSimSafetyBadge(status) {
      if (status === "recommended") return ["tone-live", "최적 추천"];
      if (status === "needs_review") return ["tone-sre", "불확실 · 검토 필요"];
      if (status === "unstable") return ["tone-sec", "비수렴 · 위험"];
      return ["tone-neutral", "평가 완료"];
    }

    function openSimBranchDrawer(branch, report, triggerEl) {
      if (!branch || !report) return;
      const [tone, label] = formatSimSafetyBadge(branch.safety_status);
      const unit = branch.outcome_unit || report.outcome_unit || "";
      const intervalTxt = `${branch.conformal_lower} ~ ${branch.conformal_upper} ${unit} (${Math.round((branch.target_coverage || 0.9) * 100)}%)`;
      openUpgradedDrawer({
        triggerEl,
        itemId: branch.branch_id,
        skipUrl: true,
        title: `${branch.label || branch.branch_id} · What-If 분기`,
        badge: label,
        tone,
        meta: `${report.target?.label || report.target?.id || "—"} · 실행 권한 없음`,
        summary: `개입 do(${report.treatment_node}=${branch.do_value}) 적용 시 '${report.outcome_node}' 예측값은 ${branch.predicted_outcome} ${unit}이며 Conformal 신뢰구간은 ${intervalTxt}입니다. 시뮬레이션은 운영 변경 권한을 부여하지 않습니다.`,
        primaryFacts: [
          ["예측 결과", `${branch.predicted_outcome} ${unit}`],
          ["Conformal 구간", intervalTxt],
          ["수렴 / 스텝", `${branch.converged ? "수렴" : "비수렴"} (${branch.steps_executed}회)`],
          ["억제 / 불확실 엣지", `억제 ${branch.inhibited_edges} · 불확실 ${branch.uncertain_edges}`]
        ],
        techFacts: [
          ["ActionType", branch.action_type_id || report.action_type_id || "—"],
          ["Scenario Digest", branch.scenario_digest || "—"],
          ["Comparison Digest", report.comparison_digest || "—"],
          ["Ontology Grounding", `${report.ontology_grounding || "—"} (${report.ontology_revision || "—"})`],
          ["Execution Authority", "false (lab-sandbox · 운영 변이 0건)"]
        ],
        href: Sel.buildUrl("rules", report.action_type_id || ""),
        hrefLabel: "정책 규칙 보기 →"
      });
    }

    function renderTwinSimReport(report) {
      if (!report || typeof report !== "object") return;
      if (lastSimReport && lastSimReport.comparison_digest !== report.comparison_digest) {
        prevSimReport = lastSimReport;
      }
      lastSimReport = report;
      activeSimBranchMap = {};

      const diffBar = document.getElementById("slSimSnapshotDiffBar");
      if (diffBar) {
        if (prevSimReport) {
          const prevRec = (prevSimReport.branches || []).find((b) => b.branch_id === prevSimReport.recommended_branch_id);
          const curRec = (report.branches || []).find((b) => b.branch_id === report.recommended_branch_id);
          const prevLbl = prevRec ? `${prevRec.label || prevRec.branch_id} (${prevRec.predicted_outcome ?? "—"})` : "보류";
          const curLbl = curRec ? `${curRec.label || curRec.branch_id} (${curRec.predicted_outcome ?? "—"})` : "보류";
          const sameDigest = prevSimReport.comparison_digest && prevSimReport.comparison_digest === report.comparison_digest;
          setBadge(document.getElementById("slSimSnapBadge"), sameDigest ? "tone-neutral" : "tone-live", sameDigest ? "직전 스냅샷과 동일" : "직전 스냅샷 대비 변경");
          setTxt("slSimSnapDiffText", `직전 [${prevSimReport.scenario_kind || "—"}: ${prevLbl}] → 현재 [${report.scenario_kind || "—"}: ${curLbl}]`);
          diffBar.hidden = false;
        } else {
          diffBar.hidden = true;
        }
      }

      const simRunIso = report.simulated_at || report.recorded_at || new Date().toISOString();
      const groundingTxt = report.ontology_grounding === "measured_postgres_ontology"
        ? `실측 온톨로지 (${report.ontology_revision || "—"}) · Pure-Rust CoW 엔진`
        : "구조 인과 모델 (온톨로지 미연결) · Pure-Rust CoW 엔진";
      const grEl = document.getElementById("slSimGrounding");
      if (grEl) {
        labStampTzEl(grEl, simRunIso, `${groundingTxt} · 실행 `, "");
      } else {
        setTxt("slSimGrounding", groundingTxt);
      }

      const branches = Array.isArray(report.branches) ? report.branches : [];
      const recBranch = branches.find((b) => b.branch_id === report.recommended_branch_id);
      setTxt(
        "slSimRecBranch",
        recBranch ? `${recBranch.label || recBranch.branch_id} (${recBranch.predicted_outcome} ${recBranch.outcome_unit || ""})` : "보류 (불확실·비수렴)"
      );
      setTxt("slSimCompDigest", report.comparison_digest ? `${String(report.comparison_digest).slice(0, 18)}…` : "—");
      setBadge(
        document.getElementById("slSimFidelityBadge"),
        report.ontology_grounding === "measured_postgres_ontology" ? "tone-sre" : "tone-neutral",
        report.ontology_grounding === "measured_postgres_ontology" ? "Shadow (실측 그래프 · 미보정)" : "Shadow 미보정"
      );

      const copyJsonBtn = document.getElementById("slSimCopyJsonBtn");
      const scratchBtn = document.getElementById("slSimScratchpadBtn");
      const checklistBtn = document.getElementById("slSimChecklistBtn");
      const copyBtn = document.getElementById("slSimCopyProposalBtn");
      const chatBtn = document.getElementById("slSimAskChatBtn");
      if (copyJsonBtn) copyJsonBtn.disabled = branches.length === 0;
      if (scratchBtn) scratchBtn.disabled = branches.length === 0;
      if (checklistBtn) checklistBtn.disabled = branches.length === 0;
      if (copyBtn) copyBtn.disabled = branches.length === 0;
      if (chatBtn) chatBtn.disabled = branches.length === 0;

      const tbody = document.querySelector("#slSimBranchTable tbody");
      if (tbody) {
        if (branches.length === 0) {
          renderEmptyTableRow(tbody, 7, "시뮬레이션 분기 결과가 없습니다.");
        } else {
          const frag = document.createDocumentFragment();
          branches.forEach((b) => {
            activeSimBranchMap[b.branch_id] = b;
            const tr = document.createElement("tr");
            tr.tabIndex = 0;
            tr.style.cursor = "pointer";
            tr.setAttribute("data-sim-branch", b.branch_id);
            if (b.branch_id === report.recommended_branch_id) tr.classList.add("sl-row-selected");

            const unit = b.outcome_unit || report.outcome_unit || "";
            const [tone, stLabel] = formatSimSafetyBadge(b.safety_status);
            const tdName = makeCell(b.label || b.branch_id, "cell-strong");
            const tdDo = makeCell(String(b.do_value), "cell-mono sl-table-num");
            const tdPred = makeCell(
              `${b.predicted_outcome} ${unit} [${b.conformal_lower}–${b.conformal_upper}]`,
              "cell-mono sl-table-num"
            );
            const tdConv = makeCell(
              `${b.converged ? "수렴" : "비수렴"} · 억제 ${b.inhibited_edges} · 불확실 ${b.uncertain_edges}`,
              "cell-mono sl-table-num"
            );
            const tdCost = makeCell(b.cost_delta || "미측정 (단가 미수집)", "");
            const tdStatus = document.createElement("td");
            tdStatus.appendChild(makeInlineStatusSpan(tone, stLabel));
            const tdHash = makeCell(b.scenario_digest ? `${String(b.scenario_digest).slice(0, 12)}…` : "—", "cell-mono");
            tr.append(tdName, tdDo, tdPred, tdConv, tdCost, tdStatus, tdHash);
            frag.appendChild(tr);
          });
          tbody.replaceChildren(frag);
        }
      }

      const blastNodes = Array.isArray(report.blast_radius_nodes) ? report.blast_radius_nodes : [];
      setTxt(
        "slSimBlastTitle",
        `온톨로지 1~2-Hop 영향 범위 (${blastNodes.length}개 연결 리소스)`
      );
      setTxt(
        "slSimBlastMeta",
        report.target && typeof report.target.direct_links === "number"
          ? `대상: ${report.target.label || report.target.id} · 직접 링크 ${report.target.direct_links}건`
          : `대상: ${report.target?.label || report.target?.id || "—"} · 온톨로지 링크 미수집`
      );
      const blastList = document.getElementById("slSimBlastList");
      if (blastList) {
        if (blastNodes.length === 0) {
          const note = document.createElement("div");
          note.className = "sl-unmeasured-note";
          note.textContent = report.ontology_grounding === "measured_postgres_ontology"
            ? "해당 리소스에 연결된 1~2-Hop 온톨로지 링크가 없습니다 (고립 노드)."
            : "로컬 온톨로지 그래프와 매칭된 연결 리소스가 없어 구조 모델만으로 시뮬레이션했습니다 (미수집 0 대체 금지).";
          blastList.replaceChildren(note);
        } else {
          const frag = document.createDocumentFragment();
          blastNodes.forEach((n) => {
            const chip = document.createElement("button");
            chip.type = "button";
            chip.className = "sl-sim-blast-chip";
            const hopSpan = document.createElement("span");
            hopSpan.className = "cell-mono";
            hopSpan.textContent = `${n.hop}H`;
            const lblSpan = document.createElement("strong");
            lblSpan.textContent = n.label || n.id;
            const viaSpan = document.createElement("span");
            viaSpan.className = "cell-muted";
            viaSpan.textContent = n.via_link || "link";
            chip.append(hopSpan, lblSpan, viaSpan);
            chip.addEventListener("click", () => {
              openUpgradedDrawer({
                triggerEl: chip,
                itemId: n.id,
                skipUrl: true,
                title: n.label || n.id,
                badge: `${n.hop}-Hop 영향`,
                tone: n.hop === 1 ? "tone-sre" : "tone-neutral",
                meta: `연결 유형: ${n.via_link || "—"} · ${report.ontology_revision || "—"}`,
                summary: `시뮬레이션 대상 '${report.target?.label || report.target?.id || "—"}'에서 ${n.hop}-Hop('${n.via_link}')으로 연결된 실제 온톨로지 리소스입니다.`,
                primaryFacts: [
                  ["리소스 유형", n.resource_type || "—"],
                  ["전파 거리", `${n.hop}-Hop`],
                  ["관계 유형", n.via_link || "—"],
                  ["격리 범위", "lab-sandbox (운영 변이 0건)"]
                ],
                techFacts: [["원본 리소스 ID", n.id || "—"]],
                href: Sel.buildUrl("ontology", n.id || ""),
                hrefLabel: "온톨로지 보기 →"
              });
            });
            frag.appendChild(chip);
          });
          blastList.replaceChildren(frag);
        }
      }
      if (typeof syncLabsLocaleAwareElements === "function") {
        syncLabsLocaleAwareElements(document.getElementById("slTwinSimCard"));
      }
    }

    function setTwinSimValidation(msg, isOk) {
      const el = document.getElementById("slSimValidationMsg");
      if (!el) return;
      if (!msg) {
        el.hidden = true;
        el.textContent = "";
        el.classList.remove("is-ok");
        return;
      }
      el.hidden = false;
      el.textContent = msg;
      el.classList.toggle("is-ok", Boolean(isOk));
    }

    function validateTwinSimInputs() {
      const tgEl = document.getElementById("slSimTargetSelect");
      const scEl = document.getElementById("slSimScenarioSelect");
      const target = (tgEl?.value || "").trim();
      const scenarioKind = (scEl?.value || "").trim();
      if (tgEl) tgEl.removeAttribute("aria-invalid");
      if (scEl) scEl.removeAttribute("aria-invalid");
      if (!target) {
        if (tgEl) tgEl.setAttribute("aria-invalid", "true");
        setTwinSimValidation("시뮬레이션 대상 온톨로지 리소스를 선택하세요.", false);
        return false;
      }
      if (!TWIN_SIM_PRESETS[scenarioKind]) {
        if (scEl) scEl.setAttribute("aria-invalid", "true");
        setTwinSimValidation("유효한 변경 시나리오 유형을 선택하세요.", false);
        return false;
      }
      setTwinSimValidation("", true);
      return true;
    }

    function abortTwinSimPending() {
      if (simAbortCtrl) {
        try { simAbortCtrl.abort(); } catch (_e) { window.__fdaiReportDiag?.("labs", _e); }
        simAbortCtrl = null;
      }
    }
    if (typeof registerLabPanelAbort === "function") {
      registerLabPanelAbort(abortTwinSimPending);
    }

    async function runTwinWhatIfSimulation() {
      if (!validateTwinSimInputs()) return;
      const btn = document.getElementById("slSimRunBtn");
      const target = document.getElementById("slSimTargetSelect")?.value || "orders-api";
      const scenarioKind = document.getElementById("slSimScenarioSelect")?.value || "scale_capacity";
      const preset = TWIN_SIM_PRESETS[scenarioKind] || TWIN_SIM_PRESETS.scale_capacity;
      const breaker = parseGuardVal(document.getElementById("slSimGuardBreaker")?.value || "false");
      const policy = parseGuardVal(document.getElementById("slSimGuardPolicy")?.value || "false");

      const seq = ++simReqSeq;
      abortTwinSimPending();
      const ctrl = typeof AbortController === "function" ? new AbortController() : null;
      simAbortCtrl = ctrl;

      const simCard = document.getElementById("slTwinSimCard");
      labSetBusy(simCard, true);
      if (btn) {
        btn.disabled = true;
        labSetBusy(btn, true);
        btn.textContent = "시뮬레이션 실행 중...";
      }
      try {
        const res = await fetch("/api/v4/labs/assurance-twin/simulate", {
          method: "POST",
          headers: { "Content-Type": "application/json", Accept: "application/json" },
          signal: ctrl ? ctrl.signal : undefined,
          body: JSON.stringify({
            target_resource: target,
            scenario_kind: scenarioKind,
            steps: 24,
            damping: 0.6,
            inhibitors: {
              circuit_breaker: breaker,
              policy_guard: policy,
              autoscaler_cap: policy
            },
            branches: preset.branches.map((b) => ({
              branch_id: b.branch_id,
              label: b.label,
              action_type_id: preset.actionTypeId,
              do_value: b.do_value,
              cost_delta_hint: b.cost_delta_hint
            }))
          })
        });
        if (seq !== simReqSeq) return;
        const env = await res.json().catch(() => null);
        if (seq !== simReqSeq) return;
        if (!res.ok || !env || !env.data) {
          setTwinSimValidation("시뮬레이션 실행이 거부되었습니다. 입력 조건을 다시 확인하세요.", false);
          labPushActivity("assurance-twin-sim-rejected", `${target} · ${scenarioKind} (HTTP ${res.status})`, "assurance-twin");
          labNotify("사전 검증 시뮬레이션 거부", `${target} · ${scenarioKind} (HTTP ${res.status})`, "sre", "/labs/assurance-twin");
          toast("What-If 시뮬레이션 실행에 실패했습니다. 입력 조건을 확인하세요.");
          return;
        }
        renderTwinSimReport(env.data);
        setTwinSimValidation("입력 검증 통과 · CoW 시뮬레이션 완료 (운영 변이 0건)", true);
        const recBr = (env.data.branches || []).find((b) => b.branch_id === env.data.recommended_branch_id);
        const recSummary = recBr ? `${recBr.label || recBr.branch_id} (${recBr.predicted_outcome ?? "—"})` : "보류";
        labPushActivity("assurance-twin-simulate", `${target} · ${scenarioKind} → ${env.data.recommended_branch_id || "hold"}`, "assurance-twin");
        labNotify("사전 검증 시뮬레이션 완료", `${target} · ${scenarioKind} · 추천 분기: ${recSummary} (운영 변이 0건)`, "live", `${location.pathname}${location.search}`);
        toast("What-If 다중 분기 시뮬레이션이 완료되었습니다 (운영 변이 0건).");
      } catch (err) {
        if ((err && err.name === "AbortError") || seq !== simReqSeq) return;
        window.__fdaiReportDiag?.("labs", err);
        setTwinSimValidation("시뮬레이션 API 연결에 실패했습니다. 잠시 후 다시 시도하세요.", false);
        labPushActivity("assurance-twin-sim-error", `${target} · ${scenarioKind}`, "assurance-twin");
        labNotify("사전 검증 시뮬레이션 연결 오류", `${target} · ${scenarioKind} API 응답 없음`, "sre", "/labs/assurance-twin");
        toast("What-If 시뮬레이션 API 연결에 실패했습니다.");
      } finally {
        if (simAbortCtrl === ctrl) simAbortCtrl = null;
        labSetBusy(simCard, false);
        if (btn && seq === simReqSeq) {
          btn.disabled = false;
          labSetBusy(btn, false);
          btn.textContent = "다중 분기 실행 ▶";
        }
      }
    }

    delegateTableRows("slSimBranchTable", "data-sim-branch", (tr, bid) => {
      const b = activeSimBranchMap[bid];
      if (b && lastSimReport) openSimBranchDrawer(b, lastSimReport, tr);
    });

    ["slSimTargetSelect", "slSimScenarioSelect", "slSimGuardBreaker", "slSimGuardPolicy"].forEach((id) => {
      document.getElementById(id)?.addEventListener("change", () => {
        validateTwinSimInputs();
        syncSimControlsToUrl();
      });
    });

    document.getElementById("slSimRunBtn")?.addEventListener("click", () => {
      syncSimControlsToUrl();
      runTwinWhatIfSimulation();
    });

    document.getElementById("slSimResetDefaultsBtn")?.addEventListener("click", (ev) => {
      const tgEl = document.getElementById("slSimTargetSelect");
      const scEl = document.getElementById("slSimScenarioSelect");
      const brEl = document.getElementById("slSimGuardBreaker");
      const gdEl = document.getElementById("slSimGuardPolicy");
      if (tgEl && tgEl.options.length > 0) tgEl.selectedIndex = 0;
      if (scEl) scEl.value = "scale_capacity";
      if (brEl) brEl.value = "false";
      if (gdEl) gdEl.value = "false";
      setTwinSimValidation("", true);
      if (getActivePanelId() === "assurance-twin") {
        setLabUrlParams({ scenario: null, target: null, breaker: null, guard: null });
      }
      flashButtonMicroFeedback(ev.currentTarget, "초기화됨 ✓", 1200);
      toast("시뮬레이션 입력 조건을 기본값으로 초기화했습니다.");
    });

    document.getElementById("slSimCopyJsonBtn")?.addEventListener("click", (ev) => {
      if (!lastSimReport) return;
      labCopyJson(lastSimReport, ev.currentTarget, "시뮬레이션 결과 JSON을 클립보드에 복사했습니다.");
    });

    document.getElementById("slSimChecklistBtn")?.addEventListener("click", (ev) => {
      if (!lastSimReport) return;
      const branches = Array.isArray(lastSimReport.branches) ? lastSimReport.branches : [];
      const risky = branches.filter((b) => b.verdict !== "safe" && b.verdict !== "recommended");
      const detail = risky.length > 0
        ? `${lastSimReport.target?.label || lastSimReport.target?.id || "대상"} · ${lastSimReport.scenario_kind || "—"} · 주의/실패 분기 ${risky.length}건 검토`
        : `${lastSimReport.target?.label || lastSimReport.target?.id || "대상"} · ${lastSimReport.scenario_kind || "—"} · 추천 분기 ${lastSimReport.recommended_branch_id || "—"} 승인 전 점검`;
      labAddChecklistItem("[사전 검증] 시뮬레이션 실패·검토 분기 점검", detail, ev.currentTarget, "assurance-twin");
    });

    document.getElementById("slSimScratchpadBtn")?.addEventListener("click", (ev) => {
      if (!lastSimReport) return;
      const rec = (lastSimReport.branches || []).find((b) => b.branch_id === lastSimReport.recommended_branch_id);
      const recTxt = rec ? `${rec.label || rec.branch_id} (${rec.predicted_outcome ?? "—"} ${rec.outcome_unit || ""})` : "보류";
      labAppendScratchpadSnapshot(
        `변경 영향 시뮬레이션 · ${lastSimReport.target?.label || lastSimReport.target?.id || "대상"}`,
        `시나리오: ${lastSimReport.scenario_kind || "—"} | 추천 분기: ${recTxt} | 다이제스트: ${String(lastSimReport.comparison_digest || "—").slice(0, 16)} | 운영 변이 0건`,
        ev.currentTarget
      );
    });

    window.addEventListener("pagehide", () => {
      abortTwinSimPending();
    });

    document.getElementById("slSimCopyProposalBtn")?.addEventListener("click", (ev) => {
      if (!lastSimReport) return;
      const rec = (lastSimReport.branches || []).find((b) => b.branch_id === lastSimReport.recommended_branch_id) || lastSimReport.branches?.[0];
      const draft = JSON.stringify({
        draft_kind: "assurance_twin_proposal_handoff",
        execution_authority: false,
        sandbox_scope: "lab-sandbox",
        target_resource: lastSimReport.target?.id,
        scenario_kind: lastSimReport.scenario_kind,
        action_type_id: lastSimReport.action_type_id,
        recommended_branch_id: lastSimReport.recommended_branch_id,
        recommended_outcome: rec ? {
          predicted: rec.predicted_outcome,
          conformal_interval: [rec.conformal_lower, rec.conformal_upper],
          unit: rec.outcome_unit,
          scenario_digest: rec.scenario_digest
        } : null,
        comparison_digest: lastSimReport.comparison_digest,
        ontology_revision: lastSimReport.ontology_revision,
        blast_radius_count: lastSimReport.target?.blast_radius_count ?? 0
      }, null, 2);
      copyLabText(draft, ev.currentTarget, "승인 초안(Draft Proposal) 증적 JSON을 복사했습니다.");
    });

    document.getElementById("slSimAskChatBtn")?.addEventListener("click", () => {
      if (!lastSimReport) return;
      if (typeof window.fdaiOpenChatWithPrompt !== "function") {
        toast("채팅 연동이 아직 준비되지 않았습니다. 잠시 후 다시 시도하세요.");
        return;
      }
      const targetName = lastSimReport.target?.label || lastSimReport.target?.id || "대상 리소스";
      const rec = lastSimReport.recommended_branch_id || "없음(검토 보류)";
      const prompt = `변경 영향 시뮬레이션(${lastSimReport.scenario_kind}) 결과를 해석해 주세요.\n대상: ${targetName} · 추천 분기: ${rec} · 비교 해시: ${lastSimReport.comparison_digest || "—"}\n운영 리소스 무영향 · 샌드박스 전용. 실행이 아닌 근거와 리스크 비교 설명만 요청합니다.`;
      window.fdaiOpenChatWithPrompt(prompt);
    });
