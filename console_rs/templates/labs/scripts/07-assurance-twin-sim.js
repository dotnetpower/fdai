// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

    /* =====================================================================
       PANEL 3 WORKBENCH: Palantir-style What-If Multi-Branch CoW Simulator
       Zero innerHTML, AbortController + seq guard, execution_authority=false
       ===================================================================== */
    const TWIN_SIM_PRESETS = {
      scale_capacity: {
        actionTypeId: "action.capacity.scale_pool",
        branches: [
          { branch_id: "noop", label: "그대로 두기", do_value: 0.0, cost_delta_hint: "0% (현행 유지)" },
          { branch_id: "conservative", label: "조금 늘리기 (+1배)", do_value: 1.0, cost_delta_hint: "미측정 (단가 미수집)" },
          { branch_id: "balanced", label: "중간으로 늘리기 (+2배)", do_value: 2.0, cost_delta_hint: "미측정 (단가 미수집)" },
          { branch_id: "aggressive", label: "많이 늘리기 (+3배)", do_value: 3.0, cost_delta_hint: "미측정 (단가 미수집)" }
        ]
      },
      network_policy: {
        actionTypeId: "action.network.policy_change",
        branches: [
          { branch_id: "noop", label: "지금 정책 유지", do_value: 0.0, cost_delta_hint: "0% (네트워크 정책)" },
          { branch_id: "private-cidr", label: "사설 주소만 허용", do_value: 0.3, cost_delta_hint: "0% (네트워크 정책)" },
          { branch_id: "partner-egress", label: "지정한 외부 주소 허용", do_value: 0.8, cost_delta_hint: "0% (네트워크 정책)" },
          { branch_id: "wildcard-egress", label: "나가는 연결 모두 허용 (위험)", do_value: 2.0, cost_delta_hint: "0% (네트워크 정책)" }
        ]
      },
      region_failover: {
        actionTypeId: "action.dr.region_failover_rehearsal",
        branches: [
          { branch_id: "noop", label: "꺼 둔 예비 환경 (현재)", do_value: 0.0, cost_delta_hint: "0% (현행 유지)" },
          { branch_id: "warm-standby", label: "작게 켜 둔 예비 환경 (+1.5배)", do_value: 1.5, cost_delta_hint: "미측정 (DR 단가 미수집)" },
          { branch_id: "active-passive", label: "켜 둔 예비 환경 (+2.5배)", do_value: 2.5, cost_delta_hint: "미측정 (DR 단가 미수집)" },
          { branch_id: "active-active", label: "양쪽 모두 사용 (+4배)", do_value: 4.0, cost_delta_hint: "미측정 (DR 단가 미수집)" }
        ]
      },
      cost_sku_rightsize: {
        actionTypeId: "action.cost.rightsize_sku",
        branches: [
          { branch_id: "noop", label: "지금 사양 유지", do_value: 0.0, cost_delta_hint: "0% (현행 유지)" },
          { branch_id: "trim-1tier", label: "한 단계 줄이기", do_value: 0.8, cost_delta_hint: "미측정 (SKU 단가 미수집)" },
          { branch_id: "trim-2tier", label: "두 단계 줄이기", do_value: 1.6, cost_delta_hint: "미측정 (SKU 단가 미수집)" },
          { branch_id: "trim-3tier", label: "크게 줄이기 (용량 부족 위험)", do_value: 2.8, cost_delta_hint: "미측정 (SKU 단가 미수집)" }
        ]
      }
    };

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

    const SIM_GUID = /^[0-9a-f]{8}-[0-9a-f-]{27}$/i;

    /** "rg-app (리소스 그룹)": the resource kind read from the id, because the saved type is only "Resource". */
    function simTargetLabel(t) {
      const known = String(t.resource_type || "").includes("/") ? t.resource_type : "";
      const parts = String(t.id || "").split("/providers/").pop().split("/");
      const type = known ? known : String(t.id || "").includes("/providers/") && parts.length >= 3 ? `${parts[0]}/${parts[1]}` : (/\/resource-group\//.test(t.id || "") ? "microsoft.resources/resourcegroups" : "");
      const kind = type && typeof window.fdaiHumanizeAzureType === "function" ? window.fdaiHumanizeAzureType(type) : "";
      const name = SIM_GUID.test(t.label || "") ? `${String(t.label).slice(0, 8)}…` : (t.label || t.id);
      return kind && !kind.includes("/") ? `${name} (${kind})` : name;
    }

    const SIM_LINK_KO = { contains: "포함", depends_on: "의존", attached_to: "연결", peered_with: "네트워크 연결", routes_to: "경로", emits_to: "신호 전송" };
    function simLinkLabel(via) {
      const raw = String(via || "").trim();
      return SIM_LINK_KO[raw.toLowerCase()] || (raw ? raw.replace(/_/g, " ") : "연결");
    }

    function syncTwinSimulatorTargets(targets) {
      const sel = document.getElementById("slSimTargetSelect");
      if (!sel) return;
      const urlTarget = typeof labUrlParam === "function" ? labUrlParam("target") : "";
      const prevVal = urlTarget || sel.value;
      const list = Array.isArray(targets) && targets.length > 0
        ? targets
        : [{ id: "", label: "수집된 리소스가 없어 고를 수 없습니다" }];
      const frag = document.createDocumentFragment();
      // Entries that only have a generated id (role definitions, assignments) go last.
      list.slice().sort((a, b) => Number(SIM_GUID.test(a.label || "")) - Number(SIM_GUID.test(b.label || ""))).forEach((t) => {
        const opt = document.createElement("option");
        opt.value = t.id || "";
        const linksSuffix = typeof t.link_count === "number" && t.link_count > 0 ? ` · 연결 ${t.link_count}` : "";
        opt.textContent = `${simTargetLabel(t)}${linksSuffix}`;
        frag.appendChild(opt);
      });
      sel.replaceChildren(frag);
      if (prevVal && Array.from(sel.options).some((o) => o.value === prevVal)) {
        sel.value = prevVal;
      }
      restoreSimControlsFromUrl();
    }

    function formatSimSafetyBadge(status) {
      if (status === "recommended") return ["tone-live", "모형이 고른 안"];
      if (status === "needs_review") return ["tone-sre", "확인 필요"];
      if (status === "unstable") return ["tone-sec", "계산이 불안정함"];
      return ["tone-neutral", "계산함"];
    }

    function simScenarioLabel(kind) {
      const opt = document.querySelector(`#slSimScenarioSelect option[value="${CSS.escape(String(kind || ""))}"]`);
      return opt ? opt.textContent.trim() : String(kind || "-");
    }

    function openSimBranchDrawer(branch, report, triggerEl) {
      if (!branch || !report) return;
      const [tone, label] = formatSimSafetyBadge(branch.safety_status);
      const unit = branch.outcome_unit || report.outcome_unit || "";
      const intervalTxt = `${branch.conformal_lower} ~ ${branch.conformal_upper} ${unit}`;
      openUpgradedDrawer({
        triggerEl,
        itemId: branch.branch_id,
        skipUrl: true,
        title: branch.label || branch.branch_id,
        badge: label,
        tone,
        meta: `실험 · 모형 계산값 · ${report.target?.label || report.target?.id || "-"}`,
        summary: `모형이 계산한 예상 결과는 ${branch.predicted_outcome} ${unit}입니다. 실제로 재 본 값이 아니며 운영 환경은 바뀌지 않습니다.`,
        primaryFacts: [
          ["예상 범위", intervalTxt],
          ["맞을 확률", "", "실제 결과와 맞춰 본 적이 없어 알 수 없습니다."],
          ["계산 상태", branch.converged ? "안정적으로 계산됨" : "계산이 불안정해 믿기 어려움"],
          ["불확실한 연결", `${branch.uncertain_edges}개`],
          ["영향이 막힌 연결", `${branch.inhibited_edges}개`],
          ["비용 변화", branch.cost_delta || ""]
        ],
        nextStep: branch.safety_status === "recommended"
          ? "모형의 의견일 뿐입니다. 적용 조건을 확인하고 사람이 결정하세요."
          : "이 결과만으로 변경하지 마세요. 불확실한 연결의 근거를 먼저 확인하세요.",
        techFacts: [
          ["작업 유형", branch.action_type_id || report.action_type_id || ""],
          ["변경한 변수", `${report.treatment_node} = ${branch.do_value}`],
          ["예측한 변수", report.outcome_node || ""],
          ["계산 횟수", `${branch.steps_executed}`],
          ["안 식별 값", branch.scenario_digest || ""],
          ["비교 식별 값", report.comparison_digest || ""],
          ["기준 자료 번호", report.ontology_revision || ""]
        ],
        href: Sel.buildUrl("rules", report.action_type_id || ""),
        hrefLabel: "정책 규칙 보기"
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
          const prevLbl = prevRec ? `${prevRec.label || prevRec.branch_id} (${prevRec.predicted_outcome ?? "-"})` : "보류";
          const curLbl = curRec ? `${curRec.label || curRec.branch_id} (${curRec.predicted_outcome ?? "-"})` : "보류";
          const sameDigest = prevSimReport.comparison_digest && prevSimReport.comparison_digest === report.comparison_digest;
          setBadge(document.getElementById("slSimSnapBadge"), "tone-neutral", sameDigest ? "직전 계산과 같음" : "직전 계산과 다름");
          setTxt("slSimSnapDiffText", `직전: ${simScenarioLabel(prevSimReport.scenario_kind)}, ${prevLbl} / 이번: ${simScenarioLabel(report.scenario_kind)}, ${curLbl}`);
          diffBar.hidden = false;
        } else {
          diffBar.hidden = true;
        }
      }

      const simRunIso = report.simulated_at || report.recorded_at || new Date().toISOString();
      const measuredGraph = report.ontology_grounding === "measured_postgres_ontology";
      const groundingTxt = measuredGraph ? "수집한 리소스 연결 기록과 모형" : "모형만 사용 (리소스 연결 기록 없음)";
      const grEl = document.getElementById("slSimGrounding");
      if (grEl) {
        labStampTzEl(grEl, simRunIso, `${groundingTxt} · `, "");
      } else {
        setTxt("slSimGrounding", groundingTxt);
      }

      const branches = Array.isArray(report.branches) ? report.branches : [];
      const recBranch = branches.find((b) => b.branch_id === report.recommended_branch_id);
      setTxt(
        "slSimRecBranch",
        recBranch ? `${recBranch.label || recBranch.branch_id} (${recBranch.predicted_outcome} ${recBranch.outcome_unit || ""})` : "고르지 않음 (확인 필요)"
      );
      const copyJsonBtn = document.getElementById("slSimCopyJsonBtn");
      const checklistBtn = document.getElementById("slSimChecklistBtn");
      const copyBtn = document.getElementById("slSimCopyProposalBtn");
      const chatBtn = document.getElementById("slSimAskChatBtn");
      if (copyJsonBtn) copyJsonBtn.disabled = branches.length === 0;
      if (checklistBtn) checklistBtn.disabled = branches.length === 0;
      if (copyBtn) copyBtn.disabled = branches.length === 0;
      if (chatBtn) chatBtn.disabled = branches.length === 0;

      const tbody = document.querySelector("#slSimBranchTable tbody");
      if (tbody) {
        if (branches.length === 0) {
          renderEmptyTableRow(tbody, 6, "계산 결과가 없습니다.");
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
              `${b.predicted_outcome} ${unit} (${b.conformal_lower} ~ ${b.conformal_upper})`,
              "cell-mono sl-table-num"
            );
            const tdConv = makeCell(
              [b.converged ? "안정" : "불안정", b.uncertain_edges ? `불확실한 연결 ${b.uncertain_edges}개` : ""].filter(Boolean).join(" · "),
              ""
            );
            const tdCost = makeCell(b.cost_delta || "미측정", "");
            const tdStatus = document.createElement("td");
            tdStatus.appendChild(makeInlineStatusSpan(tone, stLabel));
            tr.append(tdName, tdDo, tdPred, tdConv, tdCost, tdStatus);
            frag.appendChild(tr);
          });
          tbody.replaceChildren(frag);
        }
      }

      const blastNodes = Array.isArray(report.blast_radius_nodes) ? report.blast_radius_nodes : [];
      // The server lists at most 16 resources but counts all of them.
      const blastTotal = Math.max(blastNodes.length, Number(report.target?.blast_radius_count) || 0);
      setTxt(
        "slSimBlastTitle",
        blastTotal > blastNodes.length
          ? `함께 영향을 받을 수 있는 리소스 ${blastTotal}개 중 ${blastNodes.length}개`
          : `함께 영향을 받을 수 있는 리소스 ${blastTotal}개`
      );
      setTxt(
        "slSimBlastMeta",
        report.target && typeof report.target.direct_links === "number"
          ? `대상: ${report.target.label || report.target.id} · 직접 연결 ${report.target.direct_links}개`
          : `대상: ${report.target?.label || report.target?.id || "-"} · 연결 기록 없음`
      );
      const blastList = document.getElementById("slSimBlastList");
      if (blastList) {
        if (blastNodes.length === 0) {
          const note = document.createElement("div");
          note.className = "sl-unmeasured-note";
          note.textContent = report.ontology_grounding === "measured_postgres_ontology"
            ? "이 리소스에 연결된 다른 리소스가 없습니다."
            : "연결 기록에서 이 리소스를 찾지 못해 모형만으로 계산했습니다.";
          blastList.replaceChildren(note);
        } else {
          const frag = document.createDocumentFragment();
          blastNodes.forEach((n) => {
            const chip = document.createElement("button");
            chip.type = "button";
            chip.className = "sl-sim-blast-chip";
            const hopSpan = document.createElement("span");
            hopSpan.className = "cell-mono";
            hopSpan.textContent = n.hop === 1 ? "직접" : `${n.hop}단계`;
            const lblSpan = document.createElement("strong");
            lblSpan.textContent = n.label || n.id;
            const viaSpan = document.createElement("span");
            viaSpan.className = "cell-muted";
            viaSpan.textContent = simLinkLabel(n.via_link);
            chip.append(hopSpan, lblSpan, viaSpan);
            chip.addEventListener("click", () => {
              openUpgradedDrawer({
                triggerEl: chip,
                itemId: n.id,
                skipUrl: true,
                title: n.label || n.id,
                badge: n.hop === 1 ? "직접 연결" : `${n.hop}단계 연결`,
                tone: n.hop === 1 ? "tone-sre" : "tone-neutral",
                meta: "실험 · 리소스 연결 기록",
                summary: `계산 대상 '${report.target?.label || report.target?.id || "-"}'에 연결된 리소스입니다. 대상을 바꾸면 함께 영향을 받을 수 있습니다.`,
                primaryFacts: [
                  ["리소스 유형", typeof window.fdaiHumanizeAzureType === "function" ? window.fdaiHumanizeAzureType(n.resource_type || "") : (n.resource_type || "")],
                  ["관계", simLinkLabel(n.via_link)]
                ],
                techFacts: [
                  ["원본 리소스 ID", n.id || ""],
                  ["원본 유형", n.resource_type || ""],
                  ["원본 관계 이름", n.via_link || ""],
                  ["기준 자료 번호", report.ontology_revision || ""]
                ],
                href: Sel.buildUrl("ontology", n.id || ""),
                hrefLabel: "온톨로지 보기"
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
        setTwinSimValidation("바꿀 리소스를 고르세요.", false);
        return false;
      }
      if (!TWIN_SIM_PRESETS[scenarioKind]) {
        if (scEl) scEl.setAttribute("aria-invalid", "true");
        setTwinSimValidation("변경 방법을 고르세요.", false);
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
      const target = document.getElementById("slSimTargetSelect")?.value || "";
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
        btn.textContent = "계산하는 중입니다.";
      }
      try {
        const res = await fetch("/api/v1/labs/assurance-twin/simulate", {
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
          setTwinSimValidation("계산하지 못했습니다. 조건을 다시 확인하세요.", false);
          labPushActivity("assurance-twin-sim-rejected", `${target} · ${scenarioKind} (HTTP ${res.status})`, "assurance-twin");
          labNotify("변경 계산을 하지 못함", `${target} · ${scenarioKind} (HTTP ${res.status})`, "sre", "/labs/assurance-twin");
          toast("계산하지 못했습니다. 조건을 확인하세요.");
          return;
        }
        renderTwinSimReport(env.data);
        setTwinSimValidation("계산을 마쳤습니다. 운영 환경은 바뀌지 않았습니다.", true);
        const recBr = (env.data.branches || []).find((b) => b.branch_id === env.data.recommended_branch_id);
        const recSummary = recBr ? `${recBr.label || recBr.branch_id} (${recBr.predicted_outcome ?? "-"})` : "보류";
        labPushActivity("assurance-twin-simulate", `${target} · ${scenarioKind} → ${env.data.recommended_branch_id || "hold"}`, "assurance-twin");
        labNotify("변경 계산 완료", `${target} · ${scenarioKind} · 모형이 고른 안: ${recSummary}`, "live", `${location.pathname}${location.search}`);
        toast("계산을 마쳤습니다. 운영 환경은 바뀌지 않았습니다.");
      } catch (err) {
        if ((err && err.name === "AbortError") || seq !== simReqSeq) return;
        window.__fdaiReportDiag?.("labs", err);
        setTwinSimValidation("서버에 연결하지 못했습니다. 잠시 후 다시 시도해 주세요.", false);
        labPushActivity("assurance-twin-sim-error", `${target} · ${scenarioKind}`, "assurance-twin");
        labNotify("변경 계산 연결 오류", `${target} · ${scenarioKind} · 응답 없음`, "sre", "/labs/assurance-twin");
        toast("서버에 연결하지 못했습니다.");
      } finally {
        if (simAbortCtrl === ctrl) simAbortCtrl = null;
        labSetBusy(simCard, false);
        if (btn && seq === simReqSeq) {
          btn.disabled = false;
          labSetBusy(btn, false);
          btn.textContent = "계산하기";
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
      toast("계산 조건을 기본값으로 되돌렸습니다.");
    });

    document.getElementById("slSimCopyJsonBtn")?.addEventListener("click", (ev) => {
      if (!lastSimReport) return;
      labCopyJson(lastSimReport, ev.currentTarget, "계산 결과를 복사했습니다.");
    });

    document.getElementById("slSimChecklistBtn")?.addEventListener("click", (ev) => {
      if (!lastSimReport) return;
      const branches = Array.isArray(lastSimReport.branches) ? lastSimReport.branches : [];
      const risky = branches.filter((b) => b.safety_status === "needs_review" || b.safety_status === "unstable");
      const detail = risky.length > 0
        ? `${lastSimReport.target?.label || lastSimReport.target?.id || "대상"} · ${lastSimReport.scenario_kind || "-"} · 확인이 필요한 안 ${risky.length}개`
        : `${lastSimReport.target?.label || lastSimReport.target?.id || "대상"} · ${lastSimReport.scenario_kind || "-"} · 모형이 고른 안 ${lastSimReport.recommended_branch_id || "-"} 확인`;
      labAddChecklistItem("[변경 계산] 확인이 필요한 안 점검", detail, ev.currentTarget, "assurance-twin");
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
      copyLabText(draft, ev.currentTarget, "승인 초안을 복사했습니다.");
    });

    document.getElementById("slSimAskChatBtn")?.addEventListener("click", () => {
      if (!lastSimReport) return;
      if (typeof window.fdaiOpenChatWithPrompt !== "function") {
        toast("채팅 연동이 아직 준비되지 않았습니다. 잠시 후 다시 시도해 주세요.");
        return;
      }
      const targetName = lastSimReport.target?.label || lastSimReport.target?.id || "대상 리소스";
      const rec = lastSimReport.recommended_branch_id || "없음(검토 보류)";
      const prompt = labSay(`변경 영향 시뮬레이션(${lastSimReport.scenario_kind}) 결과를 해석해 주세요.\n대상: ${targetName} · 모형이 고른 안: ${rec} · 비교 해시: ${lastSimReport.comparison_digest || "-"}\n실제 결과로 검증하지 않은 모형의 계산값입니다. 실행하지 말고 안별 차이와 위험만 설명해 주세요.`,
        `Explain the result of this change simulation (${lastSimReport.scenario_kind}).\nTarget: ${targetName} · Option chosen by the model: ${labSay(rec)} · Comparison ID: ${lastSimReport.comparison_digest || "-"}\nThe values come from a model that was never checked against real results. Do not run anything. Explain only the differences and the risks of the options.`);
      window.fdaiOpenChatWithPrompt(prompt);
    });
