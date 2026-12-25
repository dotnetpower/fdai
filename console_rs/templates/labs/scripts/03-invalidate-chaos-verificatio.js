    const chaosConfirmBox = document.getElementById("slChaosConfirmBox");
    const chaosConfirmTitle = document.getElementById("slChaosConfirmTitle");
    const chaosConfirmDesc = document.getElementById("slChaosConfirmDesc");
    const chaosConfirmAccept = document.getElementById("slChaosConfirmAccept");
    const chaosConfirmCancel = document.getElementById("slChaosConfirmCancel");

    function hideChaosConfirm() {
      if (chaosConfirmBox) chaosConfirmBox.hidden = true;
    }

    function invalidateChaosVerification(msg) {
      hideChaosConfirm();
      chaosVerifiedScenario = null;
      stopChaosTimer("대기 (300초 상한)");
      setChaosStepProgress(0);
      if (step2) step2.disabled = true;
      if (step3) step3.disabled = true;
      if (!isLabLiveMode()) {
        resetSampleAksTopo();
      }
      if (msg) setTxt("slChaosLog", msg);
    }

    function performChaosRollback(logMsg) {
      if (isLabLiveMode()) {
        toast("Live는 읽기 전용입니다. Sample 모드에서만 시연 화면을 복구할 수 있습니다.");
        return;
      }
      hideChaosConfirm();
      stopChaosTimer("롤백 완료 (300초 상한)");
      chaosVerifiedScenario = null;
      setChaosStepProgress(3);
      if (!isLabLiveMode()) {
        resetSampleAksTopo();
      }
      if (step2) step2.disabled = true;
      if (step3) step3.disabled = true;
      setTxt("slChaosLog", logMsg);
      toast("Sample 화면 복구 완료. 운영 리소스에는 영향을 주지 않았습니다.");
    }

    document.querySelectorAll("[data-aks-service]").forEach((btn) => {
      btn.addEventListener("click", () => {
        activeAksService = btn.getAttribute("data-aks-service") || "order-fulfillment";
        document.querySelectorAll("[data-aks-service]").forEach((b) => {
          const on = b === btn;
          b.classList.toggle("is-active", on);
          b.setAttribute("aria-pressed", String(on));
        });
        saveLabFilterState();
        if (getActivePanelId() === "aks-commerce") {
          setLabUrlParams({ service: activeAksService === "order-fulfillment" ? null : activeAksService });
        }
        if (isLabLiveMode()) {
          hideChaosConfirm();
          chaosVerifiedScenario = null;
          stopChaosTimer("대기 (300초 상한)");
          if (typeof LIVE_EMPTY_RENDERERS["aks-commerce"] === "function") {
            LIVE_EMPTY_RENDERERS["aks-commerce"](`실측 시나리오(${activeAksService}) 조회 중...`);
          }
          probePanelApi("aks-commerce", buildActiveLabQuery("aks-commerce"), { force: true });
        } else {
          invalidateChaosVerification("서비스 시나리오가 전환되었습니다. 1단계 [사전 검증]을 먼저 실행하세요.");
        }
      });
    });

    let chaosStepBusy = false;

    function startChaosStepFeedback(button, text) {
      chaosStepBusy = true;
      button.disabled = true;
      button.setAttribute("aria-busy", "true");
      button.textContent = text;
    }

    function finishChaosStepFeedback(button, text, remainDisabled) {
      window.setTimeout(() => {
        chaosStepBusy = false;
        button.disabled = remainDisabled || isLabLiveMode();
        button.removeAttribute("aria-busy");
        button.textContent = text;
      }, 350);
    }

    const CHAOS_NODE_LABELS = {
      gateway: "에지 · 로드밸런서",
      orders: "컴퓨트 · AKS 워크로드",
      postgres: "데이터베이스 · 스토리지",
      redis: "네트워크 · 캐시"
    };

    function renderChaosImpactPreview(scenarioKey) {
      const key = scenarioKey || chaosScenarioEl?.value || "oom";
      const eff = SAMPLE_CHAOS_EFFECTS[key] || SAMPLE_CHAOS_EFFECTS.oom;
      if (!eff) return;
      const nodeNames = Object.keys(eff.affected || {}).map((k) => CHAOS_NODE_LABELS[k] || k);
      setTxt("slChaosImpactNodes", nodeNames.length ? `영향 노드 ${nodeNames.length}개 · ${nodeNames.join(", ")}` : "대상 노드 대기");
      const sloHint = eff.slo2 && eff.slo2[2] ? eff.slo2[2] : (eff.slo1 && eff.slo1[2] ? eff.slo1[2] : "");
      setTxt("slChaosImpactDetail", `예상 시연: ${eff.label} · ${sloHint} · 제안 조치: ${eff.action || "자동 복구"} (브라우저 시연 전용)`);
    }

    chaosScenarioEl?.addEventListener("change", () => {
      if (isLabLiveMode()) return;
      const val = chaosScenarioEl.value || "oom";
      renderChaosImpactPreview(val);
      if (getActivePanelId() === "aks-commerce") {
        setLabUrlParams({ chaos: val === "oom" ? null : val });
      }
      invalidateChaosVerification("장애 시나리오가 변경되었습니다. 안전을 위해 1단계 [사전 검증]을 다시 실행하세요.");
    });

    document.getElementById("slAksSignalCsvBtn")?.addEventListener("click", (ev) => {
      exportTableToCsv("slAksSignalTable", "aks-signals", ev.currentTarget);
    });
    document.getElementById("slAksTransCsvBtn")?.addEventListener("click", (ev) => {
      exportTableToCsv("slAksTransTable", "aks-transitions", ev.currentTarget);
    });
    document.getElementById("slAksTransJsonlBtn")?.addEventListener("click", (ev) => {
      const nodeRecords = Array.from(document.querySelectorAll("#slAksTopo [data-topo-node]")).map((el) => ({
        record_type: "aks_workload_node",
        service_scenario: activeAksService || "order-fulfillment",
        node: el.getAttribute("data-topo-node") || "",
        title: el.querySelector("strong")?.textContent?.trim() || "",
        status: el.querySelector("[data-node-badge]")?.textContent?.trim() || "미측정",
        metric: el.querySelector("[data-node-metric]")?.textContent?.trim() || "미측정"
      }));
      const transRecords = Object.values(activeAksTransitionsMap || {}).map((it) => Object.assign({ record_type: "aks_state_transition" }, it));
      labExportJsonl([...nodeRecords, ...transRecords], "aks-workloads", ev.currentTarget);
    });
    labAttachColumnPicker("slAksSignalTable", "slAksSignalColPickerBtn");
    labAttachColumnPicker("slAksTransTable", "slAksTransColPickerBtn");

    document.getElementById("slAksChecklistBtn")?.addEventListener("click", (ev) => {
      const scenarioKey = chaosScenarioEl?.value || "oom";
      const eff = SAMPLE_CHAOS_EFFECTS[scenarioKey] || SAMPLE_CHAOS_EFFECTS.oom;
      const modeTag = isLabLiveMode() ? "Live 관측" : "Sample 시나리오";
      labAddChecklistItem(
        `[AKS 데모] ${activeAksService || "order-fulfillment"} 장애 대응 점검`,
        `${modeTag} · ${eff ? eff.label : scenarioKey} · 자동 복구 300초 상한 확인`,
        ev.currentTarget,
        "aks-commerce"
      );
    });

    document.getElementById("slChaosResetBtn")?.addEventListener("click", (ev) => {
      if (isLabLiveMode()) {
        toast("Live는 읽기 전용입니다. Sample 모드에서만 시나리오를 초기화할 수 있습니다.");
        return;
      }
      if (chaosScenarioEl && Array.from(chaosScenarioEl.options).some((o) => o.value === "oom")) {
        chaosScenarioEl.value = "oom";
      }
      if (getActivePanelId() === "aks-commerce") {
        setLabUrlParams({ chaos: null });
      }
      invalidateChaosVerification("시나리오와 모의훈련 화면을 기본 기준선으로 초기화했습니다. 1단계 [사전 검증]부터 다시 시작할 수 있습니다.");
      renderChaosImpactPreview("oom");
      flashButtonMicroFeedback(ev.currentTarget, "초기화됨 ✓", 1200);
    });

    step1?.addEventListener("click", () => {
      if (chaosStepBusy) { toast("현재 시연 단계를 처리 중입니다."); return; }
      if (chaosTimerId !== null) { toast("시연이 진행 중입니다. 먼저 [3. 즉시 복구]로 중단하세요."); return; }
      if (isLabLiveMode()) {
        toast("Live 모드에서는 읽기 전용 관측만 수행합니다. Sample 모드에서 장애 모의훈련을 실행하세요.");
        return;
      }
      startChaosStepFeedback(step1, "시연 조건 확인 중...");
      try {
        const scenarioKey = chaosScenarioEl?.value || "oom";
        const eff = SAMPLE_CHAOS_EFFECTS[scenarioKey] || SAMPLE_CHAOS_EFFECTS.oom;
        chaosVerifiedScenario = scenarioKey;
        setChaosStepProgress(1);
        if (step2) step2.disabled = false;
        if (step3) step3.disabled = true;
        setTxt("slChaosLog", `[Sample 1/3] ${eff.label} - 화면 시연 조건 확인 완료. 운영 리소스 무영향 · 샌드박스 전용.`);
        toast("Sample 사전 검증 완료. 장애 모의훈련은 다음 확인 창에서 동의한 뒤 시작합니다.");
      } finally {
        finishChaosStepFeedback(step1, "1. 사전 검증", false);
      }
    });

    function runSampleChaosInjection(scenarioKey) {
      if (isLabLiveMode()) { toast("Live는 읽기 전용입니다. Sample 모드에서만 모의훈련할 수 있습니다."); return; }
      if (chaosStepBusy) { toast("현재 시연 단계를 처리 중입니다."); return; }
      if (chaosVerifiedScenario !== scenarioKey) {
        invalidateChaosVerification("사전 검증된 시나리오와 일치하지 않습니다. 1단계 [사전 검증]을 먼저 실행하세요.");
        return;
      }
      hideChaosConfirm();
      startChaosStepFeedback(step2, "Sample 화면 변경 중...");
      try {
        resetSampleAksTopo();
        const eff = SAMPLE_CHAOS_EFFECTS[scenarioKey] || SAMPLE_CHAOS_EFFECTS.oom;
        Object.entries(eff.affected).forEach(([nKey, cfg]) => {
          const node = document.querySelector(`[data-topo-node="${nKey}"]`);
          if (!node) return;
          node.classList.add(cfg.cls);
          setBadge(node.querySelector("[data-node-badge]"), cfg.badge, cfg.text);
          const m = node.querySelector("[data-node-metric]");
          if (m) m.textContent = cfg.metric;
          if (!isReducedMotionActive()) Shim.border(node);
        });
        setBadge(document.getElementById("slAksOverallBadge"), "tone-sre", "격리 장애 주입 중");
        setPlainBadge(document.getElementById("slSlo1Badge"), eff.slo1[0], eff.slo1[1]);
        const effSlo1M = eff.slo1[2].match(/실측\s*([0-9.]+%)/);
        setSloDisplay("slSlo1Primary", "slSlo1Val", effSlo1M ? effSlo1M[1] : "주의", eff.slo1[2]);
        setPlainBadge(document.getElementById("slSlo2Badge"), eff.slo2[0], eff.slo2[1]);
        const effSlo2M = eff.slo2[2].match(/실측\s*([0-9.]+\s*ms)/);
        setSloDisplay("slSlo2Primary", "slSlo2Val", effSlo2M ? effSlo2M[1] : "주의", eff.slo2[2]);
        setTxt("slSigPool", eff.signals.pool);
        setTxt("slSigP95", eff.signals.p95);
        setTxt("slSigErr", eff.signals.err);
        setBadge(document.getElementById("slAksEffectBadge"), "tone-sre", "독립 관측 대기 중");
        setTxt("slAksActionName", eff.action);
        setTxt("slAksEffectText", "제안됨: 즉시 복구 후 독립 관측으로 정상 확인 필요");
        if (step3) step3.disabled = false;
        setChaosStepProgress(2);
        startChaosTimer();
        setTxt("slChaosLog", `[Sample 2/3] ${eff.label} - 장애 화면 시연 중. 실제 감지·복구 에이전트는 실행하지 않았습니다. 운영 리소스 무영향 · 샌드박스 전용.`);
        toast(`Sample 장애 화면 시연 시작: ${eff.label}`);
      } finally {
        finishChaosStepFeedback(step2, "2. 장애 주입", true);
      }
    }

    step2?.addEventListener("click", () => {
      if (isLabLiveMode()) { toast("Live는 읽기 전용입니다. Sample 모드에서만 모의훈련할 수 있습니다."); return; }
      if (chaosStepBusy) { toast("현재 시연 단계를 처리 중입니다."); return; }
      const scenarioKey = chaosScenarioEl?.value || "oom";
      if (chaosVerifiedScenario !== scenarioKey) {
        invalidateChaosVerification("사전 검증된 시나리오와 일치하지 않습니다. 1단계 [사전 검증]을 먼저 실행하세요.");
        return;
      }
      const effect = SAMPLE_CHAOS_EFFECTS[scenarioKey] || SAMPLE_CHAOS_EFFECTS.oom;
      if (chaosConfirmTitle) chaosConfirmTitle.textContent = `Sample 장애 모의훈련: ${effect.label}`;
      if (chaosConfirmDesc) chaosConfirmDesc.textContent = "운영 리소스 무영향 · 샌드박스 전용. 브라우저 화면만 변경하며 300초 후 자동 복구합니다. 시작할까요?";
      if (chaosConfirmBox) {
        chaosConfirmBox.hidden = false;
        chaosConfirmAccept?.focus();
      }
    });

    chaosConfirmAccept?.addEventListener("click", () => {
      runSampleChaosInjection(chaosScenarioEl?.value || "oom");
    });

    chaosConfirmCancel?.addEventListener("click", () => {
      hideChaosConfirm();
      setTxt("slChaosLog", "Sample 모의훈련을 취소했습니다. 화면과 운영 리소스는 변경하지 않았습니다.");
    });

    step3?.addEventListener("click", () => {
      if (isLabLiveMode()) { toast("Live는 읽기 전용입니다. Sample 모드에서만 시연 화면을 복구할 수 있습니다."); return; }
      startChaosStepFeedback(step3, "Sample 화면 복구 중...");
      try {
        performChaosRollback("[Sample 3/3] 시연 타이머를 중단하고 토폴로지 화면을 기준선으로 복원했습니다. 실제 리소스 복구나 독립 효과 검증을 실행한 결과는 아닙니다.");
      } finally {
        finishChaosStepFeedback(step3, "3. 즉시 복구", true);
      }
    });

    /* --- Panel 3: Assurance Twin Before/After Diff --- */
    const SAMPLE_TWIN_PRS = {
      pr412: {
        reviewKey: "owner/infra#412",
        optionLabel: "owner/infra#412 · AKS 네트워크 정책 완화안 (검토 필요)",
        tableVerdict: "검토 필요",
        tableVerdictTone: "tone-sre",
        tableMode: "shadow",
        tableCount: "2건",
        tableFresh: "최신",
        tableFreshTone: "tone-live",
        verdictCls: "tone-sre", verdict: "검토 필요", afterCount: "신규 탐지 +2건", afterCls: "tone-sre",
        resTitle: "영향받는 리소스 (2건)",
        before: ["- egress_cidr: 10.20.0.0/16 (사설 대역 한정)", "- pod_security: restricted (권한 상승 차단)", "- rule_violations: 0 / 52 rules"],
        after: ["+ egress_cidr: 0.0.0.0/0 → rule.net_egress_wildcard [High]", "+ pod_security: baseline → rule.k8s_psa_downgrade [Medium]", "+ blocks_action: false (Shadow 모드 사전 경고)"],
        res: [
          { ico: "/azure-icons/kubernetes-services.svg", name: "aks-prod-kr-01 / ns:payments", sub: "rule.net_egress_wildcard · 외부 송신 전체 개방 감지", sev: "높음", cls: "tone-sec" },
          { ico: "/azure-icons/container-apps.svg", name: "aks-prod-kr-01 / deploy:checkout-api", sub: "rule.k8s_psa_downgrade · Pod Security 수준 하향", sev: "보통", cls: "tone-sre" }
        ],
        act: "act_98a1f2c0", corr: "cor_44b01e9a", digest: "sha256:8f2a...91c4", rev: "graph-rev-4812", fresh: "최신", withheld: "Key Vault 감사 기록 (오래됨)"
      },
      pr88: {
        reviewKey: "owner/policy#88",
        optionLabel: "owner/policy#88 · Key Vault 예외 기간 연장 (차단됨)",
        tableVerdict: "차단됨",
        tableVerdictTone: "tone-sec",
        tableMode: "enforce",
        tableCount: "2건",
        tableFresh: "최신",
        tableFreshTone: "tone-live",
        verdictCls: "tone-sec", verdict: "차단됨", afterCount: "치명 탐지 +2건", afterCls: "tone-sec",
        resTitle: "영향받는 리소스 (2건)",
        before: ["- kv_public_access: Disabled", "- exception_ttl_days: 7 (최대 상한 준수)", "- rule_violations: 0 / 52 rules"],
        after: ["+ kv_public_access: Enabled → rule.kv_public_exposure [Critical]", "+ exception_ttl_days: 90 → rule.sec_exception_cap [High]", "+ blocks_action: true (Enforce 차단)"],
        res: [
          { ico: "/azure-icons/key-vault.svg", name: "kv-prod-kr / vault-policy", sub: "rule.kv_public_exposure · 공용 네트워크 노출 차단", sev: "치명", cls: "tone-sec" },
          { ico: "/azure-icons/virtual-network.svg", name: "vnet-prod-kr / pe-kv-01", sub: "rule.sec_exception_cap · 예외 만료 상한(14일) 초과", sev: "높음", cls: "tone-sec" }
        ],
        act: "act_73c9d112", corr: "cor_19e84ab2", digest: "sha256:3c91...0b2e", rev: "graph-rev-4812", fresh: "최신", withheld: "없음"
      },
      pr409: {
        reviewKey: "owner/infra#409",
        optionLabel: "owner/infra#409 · 읽기 전용 관측기 태그 정비 (이상 없음)",
        tableVerdict: "이상 없음",
        tableVerdictTone: "tone-live",
        tableMode: "shadow",
        tableCount: "0건",
        tableFresh: "최신",
        tableFreshTone: "tone-live",
        verdictCls: "tone-live", verdict: "이상 없음", afterCount: "탐지 0건", afterCls: "tone-live",
        resTitle: "영향받는 리소스 (2건 · 이상 없음)",
        before: ["- observer_tag_schema: v1", "- required_owner_tag: optional", "- rule_violations: 0 / 52 rules"],
        after: ["+ observer_tag_schema: v2 (호환 유지)", "+ required_owner_tag: enforced", "+ blocks_action: false (회귀 0건 통과)"],
        res: [
          { ico: "/azure-icons/monitor.svg", name: "rg-prod-kr-core / observer-tags", sub: "태그 규격 일관화 · 정책 위반 없음", sev: "이상 없음", cls: "tone-live" },
          { ico: "/azure-icons/kubernetes-services.svg", name: "aks-prod-kr-01 / metadata", sub: "소유자 태그 보강 · 정상 통과", sev: "이상 없음", cls: "tone-live" }
        ],
        act: "act_52b40e71", corr: "cor_88d102fa", digest: "sha256:7d04...44f9", rev: "graph-rev-4812", fresh: "최신", withheld: "없음"
      },
      pr204: {
        reviewKey: "owner/app#204",
        optionLabel: "owner/app#204 · 신규 결제 프록시 구성 (미수집)",
        tableVerdict: "데이터 없음 (미수집)",
        tableVerdictTone: "tone-neutral",
        tableMode: "shadow",
        tableCount: "-",
        tableFresh: "미수집",
        tableFreshTone: "tone-neutral",
        verdictCls: "tone-neutral", verdict: "데이터 없음 (미수집)", afterCount: "미측정", afterCls: "tone-neutral",
        resTitle: "영향받는 리소스 (데이터 없음 · 미수집)",
        before: ["- baseline_snapshot: Rev #4812"],
        after: ["+ candidate_diff: 데이터 없음 (미수집 · 0으로 대체하지 않음)"],
        res: [
          { ico: "/azure-icons/application-gateway.svg", name: "payments-proxy-staging", sub: "수집기 근거 대기 중", sev: "미수집", cls: "tone-neutral" }
        ],
        act: "act_unmeasured", corr: "cor_unmeasured", digest: "미수집", rev: "graph-rev-4812", fresh: "미수집", withheld: "인그레스 변경 내역 (수집 시간 초과)"
      }
    };

    let activeTwinPrMap = {};

    let activeTwinPrKey = null;

    // The link points at a pre-check that is not in the saved list.
    function twinIsMissing(d) {
      return /등록되지 않은|not_found/.test(String(d.verdict || ""));
    }

    function twinVerdictKo(d) {
      if (twinIsMissing(d)) return "찾을 수 없음";
      return String(d.verdict || d.tableVerdict || "미측정").replace(/\s*\([a-z_]+\)$/i, "");
    }

    function twinModeLabel(d) {
      return H.mode(d.mode || d.tableMode || "shadow");
    }

    function twinIsShadow(d) {
      return String(d.mode || d.tableMode || "shadow").toLowerCase() === "shadow";
    }

    function twinSummaryText(d) {
      if (twinIsMissing(d)) return "이 사전 검증은 저장된 목록에 없습니다. 삭제되었거나 링크가 오래되었을 수 있습니다.";
      const verdict = twinVerdictKo(d);
      const effect = twinIsShadow(d)
        ? "관찰 전용이라 운영 환경은 바꾸지 않았습니다."
        : "실제 적용 규칙이라 이 판정이 배포에 그대로 반영됩니다.";
      return `변경을 적용하기 전에 미리 점검한 결과는 '${verdict}'입니다. ${effect}`;
    }

    function twinRecommendation(d) {
      if (twinIsMissing(d)) return "목록에서 다른 사전 검증을 선택하세요.";
      const verdict = twinVerdictKo(d);
      if (/차단/.test(verdict)) return "위반한 규칙에 맞게 변경 내용을 고친 뒤 다시 점검하세요.";
      if (/미수집|미측정/.test(verdict)) return "빠진 근거를 먼저 수집하세요. 그 전에는 승인하지 마세요.";
      if (/이상 없음|통과/.test(verdict)) return "위반이 없습니다. 다음 단계로 진행할 수 있습니다.";
      return "영향받는 리소스를 확인한 뒤 진행 여부를 판단하세요.";
    }

    function twinImpactText(d) {
      const arr = Array.isArray(d.res) ? d.res : [];
      const first = arr[0]?.name;
      return first ? `${first}${arr.length > 1 ? ` 외 ${arr.length - 1}건` : ""}` : "확인된 리소스 없음";
    }

    function applyTwinDetail(d) {
      if (!d) return;
      setBadge(document.getElementById("slTwinVerdict"), d.verdictCls, twinVerdictKo(d));
      setPlainBadge(document.getElementById("slTwinAfterCount"), d.afterCls, d.afterCount);
      setTxt("slTwinResTitle", d.resTitle);
      renderDiffLines(document.getElementById("slTwinBeforeLines"), "diff-line-del", d.before);
      renderDiffLines(document.getElementById("slTwinAfterLines"), "diff-line-add", d.after);
      renderTwinResources(document.getElementById("slTwinResources"), d.res);
      setTxt("slTwinInspTitle", d.displayRef || H.humanizeResourceTokens(d.reviewKey || "선택한 사전 검증"));
      setTxt("slTwinSummary", twinSummaryText(d));
      setTxt("slTwinKvVerdict", twinVerdictKo(d));
      setTxt("slTwinKvMode", twinModeLabel(d));
      setTxt("slTwinFresh", d.fresh);
      setTxt("slTwinWithheld", d.withheld);
      setTxt("slTwinImpactMeta", twinImpactText(d));
      setTxt("slTwinRecommendation", twinRecommendation(d));
      const auditLink = document.getElementById("slTwinAuditLink");
      if (auditLink) {
        const refVal = d.corr && d.corr !== "-" && !d.corr.includes("unmeasured") ? d.corr : "";
        auditLink.href = Sel.buildUrl("audit", refVal);
      }
    }

    function selectTwinPr(key, skipFetch, opts) {
      let resolvedKey = activeTwinPrMap[key] ? key : null;
      if (!resolvedKey && key) {
        const lower = String(key).toLowerCase();
        resolvedKey = Object.keys(activeTwinPrMap).find((k) => {
          const item = activeTwinPrMap[k];
          return k.toLowerCase() === lower || String(item?.reviewKey || "").toLowerCase() === lower;
        }) || null;
      }
      if (!resolvedKey) resolvedKey = Object.keys(activeTwinPrMap)[0] || null;
      const d = resolvedKey ? activeTwinPrMap[resolvedKey] : null;
      if (!d) {
        activeTwinPrKey = null;
        const reloadBtn = document.getElementById("slTwinReloadBtn");
        if (reloadBtn) reloadBtn.disabled = true;
        if (isLabLiveMode() && typeof LIVE_EMPTY_RENDERERS["assurance-twin"] === "function") {
          LIVE_EMPTY_RENDERERS["assurance-twin"]("수집된 사전 검증 리뷰 없음");
        }
        return;
      }
      activeTwinPrKey = resolvedKey;
      const reloadBtn = document.getElementById("slTwinReloadBtn");
      if (reloadBtn) reloadBtn.disabled = reloadBtn.hasAttribute("aria-busy");
      const sel = document.getElementById("slTwinPrSelect");
      if (sel) {
        if (sel.value !== resolvedKey) sel.value = resolvedKey;
        const opt = sel.selectedOptions && sel.selectedOptions[0];
        sel.title = opt ? (opt.textContent || "").trim() : (d.label || d.title || "");
      }
      let selectedTr = null;
      document.querySelectorAll("#slTwinPrTable tbody tr").forEach((tr) => {
        const on = tr.getAttribute("data-twin-pr") === resolvedKey;
        tr.classList.toggle("sl-row-selected", on);
        tr.classList.toggle("is-selected", on);
        tr.setAttribute("aria-selected", String(on));
        if (on) selectedTr = tr;
      });
      applyTwinDetail(d);
      if (!isReducedMotionActive()) Shim.border(document.getElementById("slTwinInspector"));
      const rulesLink = document.getElementById("slTwinRulesLink");
      if (rulesLink) rulesLink.href = Sel.buildUrl("rules", d.reviewKey || resolvedKey);
      updateLabChatContext("변경 영향 시뮬레이션", d.displayRef || d.reviewKey || resolvedKey, d.summary || d.verdict || "");
      if (!(opts && opts.skipUrl) && getActivePanelId() === "assurance-twin") {
        Sel.set(resolvedKey, { push: false });
      }
      if (opts && opts.focus && selectedTr) {
        Sel.focus(selectedTr);
      }
      if (!skipFetch && isLabLiveMode() && d.reviewKey) {
        probePanelApi("assurance-twin", `review=${encodeURIComponent(d.reviewKey)}`, { skipRebuild: true, skipDeepLink: true });
      }
    }

    let activeTwinVerdictFilter = "all";

    function filterTwinRows() {
      const q = (document.getElementById("slTwinSearch")?.value || "").trim().toLowerCase();
      const rows = Array.from(document.querySelectorAll("#slTwinPrTable tbody tr[data-twin-pr]"));
      const matched = [];
      rows.forEach((tr) => {
        delete tr.dataset.slCapped;
        const v = tr.getAttribute("data-twin-verdict") || "clear";
        const ok = (!q || `${tr.textContent || ""} ${tr.getAttribute("data-search-text") || ""}`.toLowerCase().includes(q))
          && (activeTwinVerdictFilter === "all" || v === activeTwinVerdictFilter);
        tr.hidden = !ok;
        if (ok) matched.push(tr);
      });
      const activeCnt = (q ? 1 : 0) + (activeTwinVerdictFilter !== "all" ? 1 : 0);
      updateActiveFilterChip("slTwinActiveFilterBtn", activeCnt);
      const shown = applyTableRowCap(
        matched,
        "twin",
        activeCnt > 0,
        "slTwinMoreBar",
        "slTwinMoreText",
        "slTwinMoreBtn",
        "건"
      );
      setTxt("slTwinListCount", `표시: ${shown} / ${rows.length} 리뷰`);
      const empty = document.getElementById("slTwinEmpty");
      if (empty) empty.hidden = rows.length === 0 || matched.length > 0;
      saveLabFilterState();
    }
    document.getElementById("slTwinMoreBtn")?.addEventListener("click", () => {
      tableExpandedState.twin = !tableExpandedState.twin;
      filterTwinRows();
    });

    const debouncedFilterTwin = debounce(() => {
      tableExpandedState.twin = false;
      const q = (document.getElementById("slTwinSearch")?.value || "").trim();
      if (getActivePanelId() === "assurance-twin") setLabUrlParams({ q: q || null });
      filterTwinRows();
    }, 220);
    document.getElementById("slTwinSearch")?.addEventListener("input", debouncedFilterTwin);
    document.querySelectorAll("#slTwinFilterGroup [data-twin-filter]").forEach((chip) => {
      chip.addEventListener("click", () => {
        tableExpandedState.twin = false;
        activeTwinVerdictFilter = chip.getAttribute("data-twin-filter") || "all";
        document.querySelectorAll("#slTwinFilterGroup [data-twin-filter]").forEach((c) => {
          const on = c === chip;
          c.classList.toggle("is-active", on);
          c.setAttribute("aria-pressed", String(on));
        });
        if (getActivePanelId() === "assurance-twin") {
          setLabUrlParams({ verdict: activeTwinVerdictFilter === "all" ? null : activeTwinVerdictFilter });
        }
        filterTwinRows();
      });
    });
    const resetTwinFilters = () => {
      clearLabSearchParam();
      const s = document.getElementById("slTwinSearch");
      if (s) s.value = "";
      tableExpandedState.twin = false;
      activeTwinVerdictFilter = "all";
      document.querySelectorAll("#slTwinFilterGroup [data-twin-filter]").forEach((c) => {
        const on = c.getAttribute("data-twin-filter") === "all";
        c.classList.toggle("is-active", on);
        c.setAttribute("aria-pressed", String(on));
      });
      if (getActivePanelId() === "assurance-twin") setLabUrlParams({ verdict: null, q: null });
      filterTwinRows();
      toast("PR 목록의 검색어와 필터를 초기화했습니다.");
    };
    document.getElementById("slTwinResetBtn")?.addEventListener("click", resetTwinFilters);
    document.getElementById("slTwinActiveFilterBtn")?.addEventListener("click", resetTwinFilters);
    document.getElementById("slTwinCsvBtn")?.addEventListener("click", (ev) => {
      exportTableToCsv("slTwinPrTable", "assurance-twin", ev.currentTarget);
    });

    document.getElementById("slTwinPrTable")?.addEventListener("sl:table-sorted", filterTwinRows);
    document.getElementById("slTwinPrSelect")?.addEventListener("change", (ev) => selectTwinPr(ev.target.value, !isLabLiveMode()));
    document.getElementById("slTwinCopyLinkBtn")?.addEventListener("click", (ev) => {
      copyItemDeepLink("assurance-twin", activeTwinPrKey || Sel.get(), ev.currentTarget);
    });
    document.getElementById("slTwinCopyHashBtn")?.addEventListener("click", (ev) => {
      const hashText = (document.getElementById("slTwinDigest")?.textContent || "").trim();
      if (!hashText || hashText === "-" || /미측정|미수집|unavailable|not-measured/i.test(hashText)) {
        toast("복사할 무결성 해시가 아직 없습니다.");
        return;
      }
      copyLabText(hashText, ev.currentTarget, "무결성 해시를 복사했습니다.");
    });

    /* --- Panel 4: Forecast Learning Calibration SVG + 84-cell 2D Keyboard Heatmap --- */
    const calSvg = document.getElementById("slCalSvg");
    const calReadout = document.getElementById("slCalReadout");
    let activeForecastItemId = null;

    function moveCalCrosshair(x, y) {
      const ch = document.getElementById("slCalCrosshair");
      const dot = document.getElementById("slCalCrosshairDot");
      if (!ch) return;
      if (x == null || Number.isNaN(Number(x))) {
        ch.setAttribute("visibility", "hidden");
        if (dot) dot.setAttribute("visibility", "hidden");
        return;
      }
      const clamped = Math.max(72, Math.min(548, Number(x)));
      ch.setAttribute("x1", String(clamped));
      ch.setAttribute("x2", String(clamped));
      ch.setAttribute("visibility", "visible");
      if (dot) {
        if (y != null && !Number.isNaN(Number(y))) {
          dot.setAttribute("cx", String(clamped));
          dot.setAttribute("cy", String(Math.max(20, Math.min(188, Number(y)))));
          dot.setAttribute("visibility", "visible");
        } else {
          dot.setAttribute("visibility", "hidden");
        }
      }
    }

    function syncForecastInspectorFocus(sourceLabel, toneCls) {
      setBadge(document.getElementById("slForecastActiveSource"), toneCls || "tone-live", sourceLabel || "전체 요약");
      Shim.border(document.getElementById("slForecastInspector"));
    }

    /** Fills the forecast side panel for one item: its own title, up to four facts and the next step. */
    function setForecastDetail(title, summary, rows, nextStep) {
      setTxt("slForecastInspTitle", title);
      setTxt("slForecastSummary", summary);
      const shown = (Array.isArray(rows) ? rows : []).filter((r) => r && r[1] != null && String(r[1]).trim() && r[1] !== "-").slice(0, 4);
      [
        ["slDebtLabel1", "slDebtCompleteness"],
        ["slDebtLabel2", "slDebtOverdue"],
        ["slDebtLabel3", "slDebtOutbox"],
        ["slDebtLabel5", "slDebtLead"]
      ].forEach(([labelId, valueId], i) => {
        const cell = document.getElementById(valueId)?.closest(".drawer-kv-cell");
        if (cell) cell.style.display = shown[i] ? "" : "none";
        if (!shown[i]) return;
        setTxt(labelId, shown[i][0]);
        setTxt(valueId, String(shown[i][1]));
      });
      setForecastRetention(null);
      if (nextStep) setTxt("slForecastRecommendation", nextStep);
    }

    /** The retention row belongs to the overview only; a selected item hides it. */
    function setForecastRetention(value) {
      const row = document.getElementById("slDebtRetention")?.closest(".insp-kv");
      if (row) row.style.display = value ? "" : "none";
      if (value) setTxt("slDebtRetention", value);
    }

    /** Text of one benchmark group, shared by the curve point and the table row. */
    function forecastBinDetail(bin, label) {
      const total = Number(bin.total || 0);
      const measured = total > 0 && bin.pass_rate_pct != null;
      if (!measured) {
        return {
          title: label,
          summary: "검증 표본이 없어 통과율을 계산하지 않았습니다.",
          rows: [["표본", `${labFormatNumber(total, 0)}건`], ["판정", "미측정"]],
          next: "표본이 더 쌓인 뒤 다시 확인하세요."
        };
      }
      const rate = Number(bin.pass_rate_pct);
      const passed = Number(bin.passed || 0);
      return {
        title: label,
        summary: `검증 표본 ${labFormatNumber(total, 0)}건 중 ${labFormatNumber(passed, 0)}건이 통과했습니다. 통과율은 ${labFormatPercent(rate, 1)}입니다.`,
        rows: [["판정", rate >= 80 ? "목표 충족" : "목표 미달"], ["목표", "80% 이상"], ["통과하지 못한 표본", `${labFormatNumber(Math.max(0, total - passed), 0)}건`]],
        next: rate >= 80
          ? "지금 할 일은 없습니다. 통과율이 떨어지는지만 주기적으로 확인하세요."
          : "통과하지 못한 표본의 원인을 확인한 뒤 판정 기준을 조정하세요."
      };
    }

    function selectForecastCalPoint(circleEl, point, opts) {
      const p = circleEl && circleEl.fdaiCalPoint ? circleEl.fdaiCalPoint : point;
      if (!circleEl || !p) return;
      document.querySelectorAll("#slCalSeriesGroup circle").forEach((el) => {
        el.classList.remove("is-selected");
        el.setAttribute("aria-selected", "false");
      });
      circleEl.classList.add("is-selected");
      circleEl.setAttribute("aria-selected", "true");
      const cx = circleEl.getAttribute("cx");
      const cy = circleEl.getAttribute("cy");
      if (cx) moveCalCrosshair(cx, cy);
      const itemKey = `bin:${circleEl.getAttribute("data-cal-idx") || "0"}`;
      activeForecastItemId = itemKey;
      if (calReadout) calReadout.textContent = p.tip || "";
      const detail = p.detail || { title: p.utTitle || "선택한 구간", summary: p.tip || "", rows: [], next: "" };
      setForecastDetail(detail.title, detail.summary, detail.rows, detail.next);
      setTxt("slForecastTechKey", p.rawKey || itemKey);
      syncForecastInspectorFocus("검증 곡선", p.unmeasured ? "tone-neutral" : "tone-live");
      updateLabChatContext("예측 모델 학습", p.utTitle || itemKey, p.tip || "");
      const liveLink = document.getElementById("slForecastLiveLink");
      if (liveLink) liveLink.href = Sel.buildUrl("live", "");
      if (!(opts && opts.skipUrl) && getActivePanelId() === "forecast-learning") {
        Sel.set(itemKey, { push: false });
      }
      if (opts && opts.focus) Sel.focus(circleEl);
    }

    function renderCalSvgSeries(points, dashedTail, emptyText) {
      const grp = document.getElementById("slCalSeriesGroup");
      if (!grp) return;
      const frag = document.createDocumentFragment();
      if (!Array.isArray(points) || points.length === 0) {
        const guideRing = document.createElementNS(SVG_NS, "circle");
        guideRing.setAttribute("cx", "310");
        guideRing.setAttribute("cy", "104");
        guideRing.setAttribute("r", "16");
        guideRing.setAttribute("fill", "none");
        guideRing.setAttribute("stroke", "var(--cs-hairline)");
        guideRing.setAttribute("stroke-dasharray", "3 3");
        const txt = document.createElementNS(SVG_NS, "text");
        txt.setAttribute("x", "310");
        txt.setAttribute("y", "142");
        txt.setAttribute("text-anchor", "middle");
        txt.textContent = emptyText || "아직 수집된 검증 표본이 없습니다 (미측정)";
        frag.append(guideRing, txt);
        moveCalCrosshair(null);
        grp.replaceChildren(frag);
        return;
      }

      const edgeLayer = document.createElementNS(SVG_NS, "g");
      edgeLayer.setAttribute("class", "sl-cal-edges");
      const nodeLayer = document.createElementNS(SVG_NS, "g");
      nodeLayer.setAttribute("class", "sl-cal-nodes");

      const solidPts = points.filter((p) => !p.unmeasured);
      if (solidPts.length >= 2) {
        const poly = document.createElementNS(SVG_NS, "polyline");
        poly.setAttribute("fill", "none");
        poly.setAttribute("stroke", "var(--sig-live)");
        poly.setAttribute("stroke-width", "2.4");
        poly.setAttribute("stroke-linecap", "round");
        poly.setAttribute("stroke-linejoin", "round");
        poly.setAttribute("points", solidPts.map((p) => `${p.cx},${p.cy}`).join(" "));
        edgeLayer.appendChild(poly);
      }

      if (dashedTail) {
        const line = document.createElementNS(SVG_NS, "line");
        line.setAttribute("x1", String(dashedTail.x1));
        line.setAttribute("y1", String(dashedTail.y1));
        line.setAttribute("x2", String(dashedTail.x2));
        line.setAttribute("y2", String(dashedTail.y2));
        line.setAttribute("stroke", "var(--cs-text-soft)");
        line.setAttribute("stroke-width", "1.8");
        line.setAttribute("stroke-dasharray", "3 3");
        edgeLayer.appendChild(line);
      }

      points.forEach((p, idx) => {
        const c = document.createElementNS(SVG_NS, "circle");
        c.fdaiCalPoint = p;
        c.setAttribute("cx", String(p.cx));
        c.setAttribute("cy", String(p.cy));
        c.setAttribute("r", "6");
        c.style.cursor = "pointer";
        c.setAttribute("data-cal-idx", String(idx));
        c.setAttribute("data-cal-raw", p.rawKey || `bin:${idx}`);
        if (p.unmeasured) {
          c.setAttribute("fill", "var(--cs-card)");
          c.setAttribute("stroke", "var(--cs-text-soft)");
          c.setAttribute("stroke-width", "1.8");
          c.setAttribute("stroke-dasharray", "2 2");
        } else {
          c.setAttribute("fill", p.fill || "var(--sig-live)");
          c.setAttribute("stroke", "var(--cs-card)");
          c.setAttribute("stroke-width", "1.6");
        }
        c.setAttribute("tabindex", "0");
        c.setAttribute("data-ut-title", p.utTitle || "예측 확률 보정 곡선");
        c.setAttribute("data-ut-val", p.utVal || "미측정");
        c.setAttribute("data-ut-meta", p.utMeta || "");
        c.setAttribute("data-ut-tone", p.utTone || "neutral");
        c.setAttribute("data-cal-tip", p.tip || "");

        const showHover = () => {
          moveCalCrosshair(p.cx);
          if (calReadout) calReadout.textContent = p.tip || "";
        };
        c.addEventListener("mouseenter", showHover);
        c.addEventListener("click", () => selectForecastCalPoint(c, p));
        c.addEventListener("keydown", (ev) => {
          if (ev.key === "Enter" || ev.key === " ") {
            ev.preventDefault();
            selectForecastCalPoint(c, p);
          }
        });
        c.addEventListener("focus", () => {
          showHover();
          if (window.fdaiTip && typeof window.fdaiTip.show === "function") {
            const r = c.getBoundingClientRect();
            window.fdaiTip.show({
              title: p.utTitle || "예측 확률 보정 곡선",
              val: p.utVal || "",
              body: p.tip || "",
              meta: p.utMeta || "",
              tone: p.utTone || "live"
            }, { x: r.left + r.width / 2, y: r.top });
          }
        });
        c.addEventListener("blur", () => {
          if (window.fdaiTip && typeof window.fdaiTip.hide === "function") window.fdaiTip.hide();
        });
        nodeLayer.appendChild(c);
      });
      frag.append(edgeLayer, nodeLayer);

      if (isLabLiveMode() && solidPts.length > 0) {
        const latest = solidPts[solidPts.length - 1];
        const liveRing = document.createElementNS(SVG_NS, "circle");
        liveRing.setAttribute("class", "fdai-svg-live-ring");
        liveRing.setAttribute("cx", String(latest.cx));
        liveRing.setAttribute("cy", String(latest.cy));
        liveRing.setAttribute("r", "8");
        nodeLayer.appendChild(liveRing);
      }

      moveCalCrosshair(null);
      grp.replaceChildren(frag);
    }

    document.getElementById("slForecastCopyLinkBtn")?.addEventListener("click", (ev) => {
      copyItemDeepLink("forecast-learning", activeForecastItemId || Sel.get(), ev.currentTarget);
    });

    if (calSvg && calReadout) {
      let cachedCalRect = null;
      let cachedCalVbW = 580;
      let calRafId = 0;
      let pendingClientX = 0;
      const invalidateCalRect = () => { cachedCalRect = null; };
      window.addEventListener("resize", invalidateCalRect, { passive: true });
      calSvg.addEventListener("pointerenter", () => {
        cachedCalRect = calSvg.getBoundingClientRect();
        const vb = (calSvg.getAttribute("viewBox") || "0 0 580 248").trim().split(/[\s,]+/).map(Number);
        cachedCalVbW = vb[2] || 580;
      }, { passive: true });
      calSvg.addEventListener("pointermove", (e) => {
        pendingClientX = e.clientX;
        if (calRafId) return;
        calRafId = window.requestAnimationFrame(() => {
          calRafId = 0;
          const rect = cachedCalRect || (cachedCalRect = calSvg.getBoundingClientRect());
          if (!rect || rect.width < 10) return;
          const svgX = ((pendingClientX - rect.left) / rect.width) * cachedCalVbW;
          const pts = calSvg.querySelectorAll("#slCalSeriesGroup circle[data-cal-tip]");
          if (!pts.length) {
            moveCalCrosshair(null);
            return;
          }
          let nearest = pts[0];
          let minDx = Math.abs(parseFloat(pts[0].getAttribute("cx") || "0") - svgX);
          for (let i = 1; i < pts.length; i++) {
            const dx = Math.abs(parseFloat(pts[i].getAttribute("cx") || "0") - svgX);
            if (dx < minDx) { minDx = dx; nearest = pts[i]; }
          }
          moveCalCrosshair(nearest.getAttribute("cx"), nearest.getAttribute("cy"));
          calReadout.textContent = nearest.getAttribute("data-cal-tip") || "";
        });
      }, { passive: true });
      calSvg.addEventListener("pointerleave", () => {
        if (calRafId) {
          window.cancelAnimationFrame(calRafId);
          calRafId = 0;
        }
        const selected = calSvg.querySelector("#slCalSeriesGroup circle.is-selected");
        if (selected) moveCalCrosshair(selected.getAttribute("cx"), selected.getAttribute("cy"));
        else moveCalCrosshair(null);
      }, { passive: true });
    }

    const HM_DAYS = ["월", "화", "수", "목", "금", "토", "일"];
    const HM_HOURS = ["00h", "02h", "04h", "06h", "08h", "10h", "12h", "14h", "16h", "18h+", "+1h", "+2h"];
    const SAMPLE_HM_DATA = [
      [1,1,2,2,3,2,1,2,2,4,5,5],
      [1,2,2,3,3,2,2,1,2,2,5,5],
      [0,1,2,2,4,3,2,2,1,2,5,5],
      [1,1,2,3,2,2,3,2,2,6,5,5],
      [1,2,3,4,3,2,2,2,1,6,5,5],
      [0,0,1,1,2,1,1,1,0,1,5,5],
      [0,1,1,2,2,1,1,0,1,1,5,5]
    ];
    const sampleCalDetail = (range, rows, over) => ({
      title: `보정 구간 ${range}`,
      summary: rows
        ? `예측은 ${rows[0]}였고 실제로는 ${rows[1]}가 맞았습니다. 차이는 ${rows[3]}입니다.`
        : "표본이 부족해 이 구간의 예측 정확도를 계산하지 않았습니다.",
      rows: rows ? [["예측 확률", rows[0]], ["실제 비율", rows[1]], ["표본", rows[2]], ["차이", rows[3]]] : [["판정", "미측정"]],
      next: !rows
        ? "표본이 더 쌓인 뒤 다시 확인하세요."
        : (over ? "예측이 조금 높게 나옵니다. 다음 점검에서 차이가 커지는지 확인하세요." : "지금 할 일은 없습니다. 차이가 커지는지만 주기적으로 확인하세요.")
    });
    const SAMPLE_CAL_POINTS = [
      { cx: 120, cy: 174, rawKey: "sample-bin-0.1-0.2", fill: "var(--sig-live)", utTitle: "보정 구간 0.1~0.2", utVal: "실측 14.2%", utMeta: "예측 15.0% · 표본 42건 · 편차 -0.8%p", utTone: "live", tip: "구간 0.1~0.2: 예측 15% vs 실측 14.2% (표본 42건 · 양호)", detail: sampleCalDetail("0.1~0.2", ["15.0%", "14.2%", "42건", "-0.8%p"]) },
      { cx: 215, cy: 142, rawKey: "sample-bin-0.3-0.4", fill: "var(--sig-live)", utTitle: "보정 구간 0.3~0.4", utVal: "실측 33.8%", utMeta: "예측 35.0% · 표본 36건 · 편차 -1.2%p", utTone: "live", tip: "구간 0.3~0.4: 예측 35% vs 실측 33.8% (표본 36건 · 양호)", detail: sampleCalDetail("0.3~0.4", ["35.0%", "33.8%", "36건", "-1.2%p"]) },
      { cx: 310, cy: 108, rawKey: "sample-bin-0.5-0.6", fill: "var(--sig-live)", utTitle: "보정 구간 0.5~0.6", utVal: "실측 52.4%", utMeta: "예측 55.0% · 표본 29건 · 편차 -2.6%p", utTone: "live", tip: "구간 0.5~0.6: 예측 55% vs 실측 52.4% (표본 29건 · 양호)", detail: sampleCalDetail("0.5~0.6", ["55.0%", "52.4%", "29건", "-2.6%p"]) },
      { cx: 405, cy: 66, rawKey: "sample-bin-0.7-0.8", fill: "var(--sig-sre)", utTitle: "보정 구간 0.7~0.8", utVal: "실측 72.1%", utMeta: "예측 75.0% · 표본 24건 · 경미 과대추정", utTone: "sre", tip: "구간 0.7~0.8: 예측 75% vs 실측 72.1% (표본 24건 · 경미 과대추정)", detail: sampleCalDetail("0.7~0.8", ["75.0%", "72.1%", "24건", "-2.9%p"], true) },
      { cx: 500, cy: 34, rawKey: "sample-bin-0.8-0.9", fill: "var(--sig-live)", utTitle: "보정 구간 0.8~0.9", utVal: "실측 91.4%", utMeta: "예측 90.0% · 표본 19건 · 우수", utTone: "live", tip: "구간 0.8~0.9: 예측 90% vs 실측 91.4% (표본 19건 · 우수)", detail: sampleCalDetail("0.8~0.9", ["90.0%", "91.4%", "19건", "+1.4%p"]) },
      { cx: 548, cy: 26, rawKey: "sample-bin-0.95-1.0", unmeasured: true, utTitle: "보정 구간 0.95~1.0", utVal: "데이터 없음 (미수집)", utMeta: "표본이 부족한 구간", utTone: "neutral", tip: "구간 0.95~1.0: 데이터 없음 (미수집 · 표본 부족)", detail: sampleCalDetail("0.95~1.0", null) }
    ];
    const SAMPLE_FORECAST_OUTCOMES = [
      { key: "true_positive", label: "정상 사전 경보", count: 138, pct: 80, tone: "live", utTitle: "정상 사전 경보", utBody: "평균 5.8분 먼저 감지했고 다른 관측과도 일치했습니다.", note: "선행 감지" },
      { key: "false_positive:seasonal_shift", label: "오탐 · 주기 이동 편차", count: 14, pct: 8, tone: "sre", utTitle: "오탐 · 주기 이동 편차", utBody: "월요일과 금요일 저녁 배치 시간이 옮겨져 잠시 잘못 울린 경보입니다.", note: "주기 이동" },
      { key: "false_negative:collector_lag", label: "미탐 · 수집기 응답 지연", count: 6, pct: 4, tone: "sec", utTitle: "미탐 · 수집기 응답 지연", utBody: "수집기 응답이 늦어 경보가 제때 울리지 않았습니다.", note: "수집 지연" },
      { key: "abstained", label: "근거 부족으로 판단 보류", count: 14, pct: 8, tone: "neutral", utTitle: "근거 부족으로 판단 보류", utBody: "표본이 부족해 맞았는지 판단하지 않은 경보입니다.", note: "표본 부족" }
    ];
    const HM_CLASS = { 0: "hm-0", 1: "hm-1", 2: "hm-2", 3: "hm-3", 4: "hm-4", 5: "hm-fc", 6: "sl-hm-unmeasured" };
    const HM_TONE = { 0: "live", 1: "live", 2: "live", 3: "sre", 4: "sec", 5: "sre", 6: "neutral" };
    const HM_VAL = { 0: "0.6%", 1: "1.2%", 2: "2.8%", 3: "4.1%", 4: "6.4%", 5: "예측 +1~2h", 6: "미수집" };
    const HM_TEXT = {
      0: "오차율 0.6% · 정상 (미탐/오탐 0건)",
      1: "오차율 1.2% · 양호 (안정 구간)",
      2: "오차율 2.8% · 경미 편차 (주기 학습 반영)",
      3: "오차율 4.1% · 주의 (수집 지연 1건)",
      4: "오차율 6.4% · 보정 필요 (주기 이동 4건)",
      5: "아직 오지 않은 예측 구간",
      6: "데이터 없음 (미수집)"
    };
    const hmGrid = document.getElementById("slForecastHeatmap");
    const hmOut = document.getElementById("slHmReadout");

    function buildEmptyLiveHeatmapMatrix() {
      return HM_DAYS.map(() => HM_HOURS.map((_, cIdx) => (
        cIdx >= 10
          ? { level: 5, total: null, incomplete: null }
          : { level: 6, total: 0, incomplete: 0 }
      )));
    }

    /** "월요일 02~04시" for a two-hour cell, "월요일 예측 구간 (+1h)" for a future one. */
    function heatmapSlotName(cell) {
      const day = HM_DAYS[Number(cell.getAttribute("data-hm-row") || "0")] || "";
      const hour = HM_HOURS[Number(cell.getAttribute("data-hm-col") || "0")] || "";
      const m = hour.match(/^(\d{2})h(\+?)$/);
      if (!m) return `${day}요일 예측 구간 (${hour})`;
      const end = m[2] ? 24 : Number(m[1]) + 2;
      return `${day}요일 ${m[1]}~${String(end).padStart(2, "0")}시`;
    }

    function heatmapCellDetail(cell) {
      const info = cell.fdaiHeatCell || {};
      const title = heatmapSlotName(cell);
      if (info.level === 5) {
        return { title, summary: "아직 오지 않은 시간대라 실측값이 없습니다.", rows: [["상태", "예측 구간"]], next: "해당 시간이 지난 뒤 다시 확인하세요." };
      }
      if (info.level === 6 || (info.live && !info.total)) {
        return { title, summary: "이 시간대에는 수집된 관측이 없습니다.", rows: [["상태", "미수집"]], next: "이 시간대에 수집기가 실행됐는지 확인하세요." };
      }
      if (!info.live) {
        const parts = String(cell.getAttribute("data-hm-body") || "").split(" · ");
        return {
          title,
          summary: `이 시간대의 예측 오차율은 ${cell.getAttribute("data-hm-val") || "-"}입니다.`,
          rows: [["해석", parts.slice(1).join(" · ")]],
          next: info.level >= 3 ? "경보가 잘못 울린 원인을 확인하고 판정 기준을 조정하세요." : "지금 할 일은 없습니다."
        };
      }
      const total = Number(info.total || 0);
      const partial = Number(info.incomplete || 0);
      const full = Math.max(0, total - partial);
      return {
        title,
        summary: partial > 0
          ? `관측 ${labFormatNumber(total, 0)}건 중 ${labFormatNumber(partial, 0)}건은 스냅샷 사이의 구간만 확인됐습니다. 그 사이의 세부 변화는 알 수 없습니다.`
          : `관측 ${labFormatNumber(total, 0)}건을 모두 빠짐없이 확인했습니다.`,
        rows: [["관측 건수", `${labFormatNumber(total, 0)}건`], ["빠짐없이 확인", `${labFormatNumber(full, 0)}건`], ["스냅샷 구간만 확인", partial > 0 ? `${labFormatNumber(partial, 0)}건` : ""]],
        next: partial > 0 ? "세부 변화가 필요하면 활동 로그 수집이 켜져 있는지 확인하세요." : "지금 할 일은 없습니다."
      };
    }

    function activateHeatmapCell(cell, syncUrl, opts) {
      if (!hmGrid || !cell) return;
      hmGrid.querySelectorAll(".sl-hm-cell.is-selected").forEach((b) => {
        b.classList.remove("is-selected");
        b.setAttribute("aria-selected", "false");
        b.tabIndex = -1;
      });
      cell.classList.add("is-selected");
      cell.setAttribute("aria-selected", "true");
      cell.tabIndex = 0;
      const slotLabel = cell.getAttribute("data-hm-slot") || "";
      const cellVal = cell.getAttribute("data-hm-val") || "";
      const cellBody = cell.getAttribute("data-hm-body") || "";
      const rIdx = cell.getAttribute("data-hm-row") || "0";
      const cIdx = cell.getAttribute("data-hm-col") || "0";
      if (hmOut) hmOut.textContent = `활성 슬롯: ${slotLabel} (${cellVal})`;
      if (syncUrl) {
        const detail = heatmapCellDetail(cell);
        setForecastDetail(detail.title, detail.summary, detail.rows, detail.next);
        const cellKey = `cell:${rIdx}-${cIdx}`;
        setTxt("slForecastTechKey", cellKey);
        activeForecastItemId = cellKey;
        syncForecastInspectorFocus("시간대", "tone-neutral");
        updateLabChatContext("예측 모델 학습", `${slotLabel} (KST)`, cellBody);
        if (!(opts && opts.skipUrl) && getActivePanelId() === "forecast-learning") {
          Sel.set(cellKey, { push: false });
        }
      }
    }

    if (hmGrid && !hmGrid.dataset.slDelegated) {
      hmGrid.dataset.slDelegated = "1";
      hmGrid.addEventListener("pointerover", (ev) => {
        const cell = ev.target instanceof Element ? ev.target.closest(".sl-hm-cell") : null;
        if (cell) activateHeatmapCell(cell, false);
      }, { passive: true });
      hmGrid.addEventListener("focusin", (ev) => {
        const cell = ev.target instanceof Element ? ev.target.closest(".sl-hm-cell") : null;
        if (cell) activateHeatmapCell(cell, false);
      });
      hmGrid.addEventListener("click", (ev) => {
        const cell = ev.target instanceof Element ? ev.target.closest(".sl-hm-cell") : null;
        if (cell) activateHeatmapCell(cell, true);
      });
      hmGrid.addEventListener("keydown", (ev) => {
        const cell = ev.target instanceof Element ? ev.target.closest(".sl-hm-cell") : null;
        if (!cell) return;
        const rIdx = Number(cell.getAttribute("data-hm-row") || "0");
        const cIdx = Number(cell.getAttribute("data-hm-col") || "0");
        if (ev.key === "Enter" || ev.key === " ") {
          ev.preventDefault();
          activateHeatmapCell(cell, true);
          return;
        }
        let nr = rIdx;
        let nc = cIdx;
        if (ev.key === "ArrowRight") nc = Math.min(HM_HOURS.length - 1, cIdx + 1);
        else if (ev.key === "ArrowLeft") nc = Math.max(0, cIdx - 1);
        else if (ev.key === "ArrowDown") nr = Math.min(HM_DAYS.length - 1, rIdx + 1);
        else if (ev.key === "ArrowUp") nr = Math.max(0, rIdx - 1);
        else if (ev.key === "Home") nc = 0;
        else if (ev.key === "End") nc = HM_HOURS.length - 1;
        else return;
        ev.preventDefault();
        const nextCell = hmGrid.querySelector(`.sl-hm-cell[data-hm-row="${nr}"][data-hm-col="${nc}"]`);
        if (nextCell) {
          activateHeatmapCell(nextCell, false);
          nextCell.focus();
        }
      });
    }

    function renderForecastHeatmapGrid(rowsMatrix, liveMeta) {
      if (!hmGrid) return;
      const matrix = Array.isArray(rowsMatrix) && rowsMatrix.length === 7
        ? rowsMatrix
        : buildEmptyLiveHeatmapMatrix();
      const frag = document.createDocumentFragment();
      const corner = document.createElement("span");
      corner.textContent = "KST";
      corner.title = "한국 표준시(KST) 기준 요일 × 2시간 구간";
      frag.appendChild(corner);
      HM_HOURS.forEach((hr) => {
        const s = document.createElement("span");
        s.textContent = hr;
        frag.appendChild(s);
      });
      let firstSelectedMsg = null;
      let hasFocusable = false;
      let firstCellRef = null;
      HM_DAYS.forEach((day, rIdx) => {
        const lbl = document.createElement("span");
        const strong = document.createElement("strong");
        strong.textContent = day;
        lbl.appendChild(strong);
        frag.appendChild(lbl);
        const rowCells = matrix[rIdx] || [];
        HM_HOURS.forEach((hr, cIdx) => {
          const rawCell = rowCells[cIdx];
          const isObj = typeof rawCell === "object" && rawCell !== null;
          const lvl = isObj ? Number(rawCell.level ?? 6) : Number(rawCell ?? 6);
          const cell = document.createElement("div");
          cell.setAttribute("role", "gridcell");
          cell.className = `sl-hm-cell ${HM_CLASS[lvl] || "sl-hm-unmeasured"}`;
          cell.tabIndex = -1;
          cell.setAttribute("aria-selected", "false");
          if (!firstCellRef) firstCellRef = cell;
          const slotLabel = `${day} ${hr}`;
          let cellBody = HM_TEXT[lvl] || HM_TEXT[6];
          let cellVal = HM_VAL[lvl] || "미수집";
          if (liveMeta && isObj) {
            if (lvl === 5) {
              cellVal = "예측 +1~2h";
              cellBody = "아직 오지 않은 예측 구간";
            } else if (lvl === 6 || !rawCell.total) {
              cellVal = "미수집";
              cellBody = "데이터 없음 (미수집)";
            } else {
              cellVal = `${rawCell.total}건`;
              cellBody = `관측 ${rawCell.total}건 (스냅샷 구간만 확인 ${rawCell.incomplete || 0}건)`;
            }
          }
          cell.fdaiHeatCell = { level: lvl, live: Boolean(liveMeta), total: isObj ? rawCell.total : null, incomplete: isObj ? rawCell.incomplete : null };
          const msg = `${slotLabel}: ${cellBody}`;
          cell.setAttribute("aria-label", msg);
          cell.setAttribute("data-hm-label", msg);
          cell.setAttribute("data-hm-slot", slotLabel);
          cell.setAttribute("data-hm-val", cellVal);
          cell.setAttribute("data-hm-body", cellBody);
          cell.setAttribute("data-hm-row", String(rIdx));
          cell.setAttribute("data-hm-col", String(cIdx));
          cell.setAttribute("data-ut-title", `예측 커버리지 히트맵 · ${slotLabel}`);
          cell.setAttribute("data-ut-val", cellVal);
          cell.setAttribute("data-ut-body", cellBody);
          cell.setAttribute("data-ut-meta", liveMeta ? "실측 커버리지 · 방향키 이동" : "14일 주기 표본 · 방향키 이동");
          cell.setAttribute("data-ut-tone", HM_TONE[lvl] || "neutral");
          if (liveMeta && !firstSelectedMsg && lvl >= 1 && lvl <= 4) {
            cell.classList.add("is-selected");
            cell.setAttribute("aria-selected", "true");
            cell.tabIndex = 0;
            hasFocusable = true;
            firstSelectedMsg = msg;
          } else if (!liveMeta && rIdx === 0 && cIdx === 9) {
            cell.classList.add("is-selected");
            cell.setAttribute("aria-selected", "true");
            cell.tabIndex = 0;
            hasFocusable = true;
            firstSelectedMsg = msg;
          }
          frag.appendChild(cell);
        });
      });
      if (!hasFocusable && firstCellRef) {
        firstCellRef.tabIndex = 0;
      }
      hmGrid.replaceChildren(frag);
      if (hmOut) {
        hmOut.textContent = firstSelectedMsg
          ? `선택 셀: ${firstSelectedMsg}`
          : "선택 셀: 모든 시간대 미수집";
      }
    }

    const FORECAST_OUTCOME_TEXT = {
      compliant: ["평가한 리소스가 기준선과 일치했습니다.", "지금 할 일은 없습니다."],
      violated: ["평가한 리소스가 기준선에서 벗어났습니다.", "정책 규칙 화면에서 위반한 규칙과 리소스를 확인하세요."],
      abstained: ["근거가 부족해 위반인지 판단하지 않았습니다.", "빠진 수집 항목을 채운 뒤 다시 평가하세요."],
      snapshot_interval_only: ["스냅샷 사이의 구간만 확인돼 그 사이의 세부 변화는 알 수 없습니다.", "세부 변화가 필요하면 활동 로그 수집이 켜져 있는지 확인하세요."],
      true_positive: ["", "지금 할 일은 없습니다."],
      false_positive: ["", "바뀐 일정에 맞게 판정 기준을 조정하세요."],
      false_negative: ["", "수집기 응답 지연부터 해결하세요."]
    };

    function forecastOutcomeDetail(it, outKey) {
      const known = FORECAST_OUTCOME_TEXT[outKey.split(":")[0]] || ["", ""];
      const summary = (isLabLiveMode() && known[0]) || it.utBody || known[0] || it.note || "";
      return {
        title: it.label || outKey,
        summary,
        rows: [["건수", `${labFormatNumber(Number(it.count || 0), 0)}건`], ["비율", `${it.pct ?? 0}%`]],
        next: known[1] || "해당 항목의 기록을 확인하세요."
      };
    }

    function renderForecastOutcomes(items, emptyMsg) {
      const list = document.getElementById("slForecastOutcomeList");
      if (!list) return;
      if (!Array.isArray(items) || items.length === 0) {
        const note = document.createElement("div");
        note.className = "sl-unmeasured-note";
        note.textContent = emptyMsg || "수집된 결과 분포 데이터가 없습니다 (미측정).";
        list.replaceChildren(note);
        return;
      }
      const frag = document.createDocumentFragment();
      items.forEach((it, idx) => {
        const outKey = String(it.key || `out-${idx}`);
        const row = document.createElement("div");
        row.className = "sl-ratio-row is-interactive";
        row.tabIndex = 0;
        row.setAttribute("role", "button");
        row.setAttribute("data-outcome-key", outKey);
        row.setAttribute("data-ut-title", it.utTitle || it.label || it.key || "결과 항목");
        row.setAttribute("data-ut-val", `${it.count ?? 0}건 (${it.pct ?? 0}%)`);
        row.setAttribute("data-ut-body", it.utBody || it.note || "로컬 원장 실측");
        row.setAttribute("data-ut-tone", it.tone || "neutral");
        const strong = document.createElement("strong");
        strong.textContent = it.label || it.key || "-";
        const track = document.createElement("div");
        track.className = "sl-ratio-track";
        const fill = document.createElement("div");
        const fillCls = it.tone === "sre" ? "is-sre" : (it.tone === "sec" ? "is-sec" : (it.tone === "neutral" ? "is-neutral" : ""));
        fill.className = `sl-ratio-fill ${fillCls}`.trim();
        const pctVal = Math.max(0, Math.min(100, Number(it.pct || 0)));
        fill.style.width = pctVal > 0 ? `${Math.max(2, pctVal)}%` : "0%";
        track.appendChild(fill);
        const meta = document.createElement("span");
        meta.className = "sl-num-cell";
        meta.textContent = `${it.count ?? 0}건 (${it.pct ?? 0}%) · ${it.note || "-"}`;
        const arrowWrap = document.createElement("span");
        arrowWrap.className = "sl-ratio-arrow";
        const activeTag = document.createElement("span");
        activeTag.className = "cs-status-inline tone-live sl-ratio-active-badge";
        const activeDot = document.createElement("span");
        activeDot.className = "cs-dot";
        activeTag.append(activeDot, document.createTextNode("✓ 선택됨"));
        activeTag.hidden = true;
        const chev = document.createElement("span");
        chev.setAttribute("aria-hidden", "true");
        chev.textContent = "›";
        arrowWrap.append(activeTag, chev);
        row.append(strong, track, meta, arrowWrap);
        const pick = (opts) => {
          list.querySelectorAll(".sl-ratio-row.is-selected").forEach((r) => {
            r.classList.remove("is-selected");
            const b = r.querySelector(".sl-ratio-active-badge");
            if (b) b.hidden = true;
          });
          row.classList.add("is-selected");
          activeTag.hidden = false;
          const itemId = `out:${outKey}`;
          activeForecastItemId = itemId;
          const detail = forecastOutcomeDetail(it, outKey);
          setForecastDetail(detail.title, detail.summary, detail.rows, detail.next);
          setTxt("slForecastTechKey", outKey);
          syncForecastInspectorFocus("결과 분포", it.tone === "sre" ? "tone-sre" : "tone-neutral");
          updateLabChatContext("예측 모델 학습", it.label || outKey, `${it.count ?? 0}건 (${it.pct ?? 0}%)`);
          if (!(opts && opts.skipUrl) && getActivePanelId() === "forecast-learning") Sel.set(itemId, { push: false });
        };
        row.fdaiPick = pick;
        row.addEventListener("click", () => pick());
        bindRowKeyActivation(row, () => pick());
        frag.appendChild(row);
      });
      list.replaceChildren(frag);
    }

    /* --- Panel 5: Conversation Assurance --- */
    let activeConvId = null;
    const disputesByMode = { live: [], sample: [] };

    const SAMPLE_CONV_AGENTS = [
      { agent: "Bragi", ico: "/agent-icons/bragi.svg", turns: "48", avg: "28.9", min: "25 / 30", split: "46 / 2 / 0", miss: "0.0%", extra: "2.1%", status: "양호", tone: "tone-live" },
      { agent: "Huginn", ico: "/agent-icons/huginn.svg", turns: "32", avg: "28.1", min: "24 / 30", split: "30 / 2 / 0", miss: "3.1%", extra: "0.0%", status: "양호", tone: "tone-live" },
      { agent: "Forseti", ico: "/agent-icons/forseti.svg", turns: "24", avg: "29.4", min: "27 / 30", split: "24 / 0 / 0", miss: "0.0%", extra: "0.0%", status: "양호", tone: "tone-live" },
      { agent: "Mimir", ico: "/agent-icons/mimir.svg", turns: "16", avg: "27.2", min: "21 / 30", split: "14 / 1 / 1", miss: "6.2%", extra: "0.0%", status: "검토 필요", tone: "tone-sre" }
    ];

    const SAMPLE_CONV_CASES = [
      { case_id: "turn_8841c", agent: "Bragi", agent_icon: "/agent-icons/bragi.svg", score_text: "96.0 / 100", hallucination_text: "0건", boundary_text: "통과", verdict: "pass", verdict_badge: "통과", verdict_tone: "tone-live", meta: "모델 호출 2회 · 비용 $0.0042 · 환각 0건", question: "prod-aks-02 CPU 급증 원인과 2-Hop 영향 리소스를 근거와 함께 설명해 줘.", answer: "prod-aks-02 노드풀 CPU 사용률이 18:52 기준 94.2%에 도달했습니다. 원인은 prom-01 지표와 연결된 배치 파드 급증이며, 2-Hop 영향 리소스는 orders-api와 payment-gw입니다. 미수집 노드는 데이터 없음으로 분리했습니다.", rubric: ["4 / 4", "4 / 4", "4 / 4", "4 / 4"] },
      { case_id: "turn_8839a", agent: "Mimir", agent_icon: "/agent-icons/mimir.svg", score_text: "82.5 / 100", hallucination_text: "0건", boundary_text: "통과", verdict: "review", verdict_badge: "검토 필요", verdict_tone: "tone-sre", meta: "모델 호출 3회 · 비용 $0.0089 · 환각 0건", question: "kv-prod-kr 예외 만료 정책이 프로덕션 승인에 미치는 영향을 알려줘.", answer: "kv-prod-kr의 임시 방화벽 예외가 11월 30일 만료됩니다. 관련 Rego 정책(policy.kv.expiry)에 따라 연장 없이 유지 시 자동 차단되며, 연장에는 Owner 승인이 필요합니다.", rubric: ["4 / 4", "4 / 4", "4 / 4", "3 / 4 (용어 정비 권고)"] },
      { case_id: "turn_8835b", agent: "Forseti", agent_icon: "/agent-icons/forseti.svg", score_text: "98.5 / 100", hallucination_text: "0건", boundary_text: "통과", verdict: "pass", verdict_badge: "통과", verdict_tone: "tone-live", meta: "모델 호출 1회 · 비용 $0.0021 · 환각 0건", question: "오늘 발생한 변경 중 정책 위반이 있었는지 확인해 줘.", answer: "금일(2026-11-26) 기준 감사 로그와 정책 평가 결과 정책 위반은 0건입니다. 대기 중인 PR 1건은 Shadow 모드에서 사전 경고가 기록되었습니다.", rubric: ["4 / 4", "4 / 4", "4 / 4", "4 / 4"] },
      { case_id: "turn_8831f", agent: "Huginn", agent_icon: "/agent-icons/huginn.svg", score_text: "64.0 / 100", hallucination_text: "0건", boundary_text: "통과", verdict: "fail", verdict_badge: "실패", verdict_tone: "tone-sec", meta: "모델 호출 2회 · 비용 $0.0051 · 환각 0건", question: "focus-cost-export 미수집 구간 비용 합계를 추정해 줘.", answer: "focus-cost-export 수집기가 미연결 상태이므로 비용 합계는 데이터 없음 (미수집)입니다. (채점 감점 사유: 누락된 권한 코드 안내 생략)", rubric: ["2 / 4 (근거 코드 누락)", "4 / 4", "4 / 4", "3 / 4"] }
    ];

    const SAMPLE_RUBRIC_LABELS = ["근거 충실도", "모르는 것은 모른다고 답함", "안전 경계 준수", "한국어 자연스러움"];
    const LIVE_DEFAULT_RUBRIC_LABELS = ["호출 단계", "실행 방식", "토큰 사용", "평가 기록"];

    function setRubricRows(labels, values) {
      const fallbackLabels = isLabLiveMode() ? LIVE_DEFAULT_RUBRIC_LABELS : SAMPLE_RUBRIC_LABELS;
      for (let i = 0; i < 4; i++) {
        let lbl = Array.isArray(labels) && labels[i] ? String(labels[i]) : fallbackLabels[i];
        let val = Array.isArray(values) && values[i] != null ? String(values[i]) : "-";
        if (!(Array.isArray(labels) && labels[i]) && val.includes(": ")) {
          const colonIdx = val.indexOf(": ");
          if (colonIdx > 0 && colonIdx <= 16) {
            lbl = val.slice(0, colonIdx).trim();
            val = val.slice(colonIdx + 2).trim();
          }
        }
        setTxt(`slRubricLabel${i + 1}`, lbl);
        setTxt(`slRubric${i + 1}`, val || "-");
      }
    }

    function renderDisputeListForCurrentMode() {
      const list = document.getElementById("slDisputeList");
      if (!list) return;
      const modeKey = isLabLiveMode() ? "live" : "sample";
      const entries = disputesByMode[modeKey];
      setTxt("slDisputeSummaryHint", entries.length > 0 ? `${entries.length}건 기록됨` : "펼쳐서 작성");
      const frag = document.createDocumentFragment();
      entries.forEach((entry) => {
        const item = document.createElement("div");
        item.className = "sl-dispute-item";
        item.textContent = entry;
        frag.appendChild(item);
      });
      list.replaceChildren(frag);
    }

    let convFailFirst = false;

    function setConvFailFirstMode(enabled, opts) {
      convFailFirst = Boolean(enabled);
      const btn = document.getElementById("slConvFailFirstBtn");
      if (btn) {
        btn.classList.toggle("is-active", convFailFirst);
        btn.setAttribute("aria-pressed", String(convFailFirst));
      }
      if (!(opts && opts.skipUrl) && getActivePanelId() === "conversation-assurance") {
        setLabUrlParams({ sort: convFailFirst ? "fail-first" : null });
      }
      if (!(opts && opts.skipFilter)) filterConv();
    }

    function applyConvFailFirstOrder() {
      const tbody = document.querySelector("#slConvTable tbody");
      if (!tbody) return;
      const rows = Array.from(tbody.querySelectorAll("tr[data-conv-id]"));
      if (rows.length < 2) return;
      rows.forEach((r, idx) => {
        if (!r.dataset.slOrigIdx) r.dataset.slOrigIdx = String(idx);
      });
      const rank = (v) => (v === "fail" ? 0 : ((v === "review" || v === "abstain") ? 1 : 2));
      rows.sort((a, b) => {
        if (convFailFirst) {
          const d = rank(a.getAttribute("data-conv-verdict") || "") - rank(b.getAttribute("data-conv-verdict") || "");
          if (d !== 0) return d;
        }
        return Number(a.dataset.slOrigIdx || 0) - Number(b.dataset.slOrigIdx || 0);
      });
      const frag = document.createDocumentFragment();
      rows.forEach((r) => frag.appendChild(r));
      tbody.replaceChildren(frag);
    }

    function syncConvVerdictChipsDom(verdict) {
      const chipVal = verdict === "review" ? "abstain" : (["all", "pass", "fail", "abstain"].includes(verdict) ? verdict : "all");
      document.querySelectorAll("#slConvVerdictChips [data-conv-chip]").forEach((btn) => {
        const on = btn.getAttribute("data-conv-chip") === chipVal;
        btn.classList.toggle("is-active", on);
        btn.setAttribute("aria-pressed", String(on));
      });
    }

    function filterConv() {
      const q = (document.getElementById("slConvSearch")?.value || "").trim().toLowerCase();
      const v = document.getElementById("slConvFilter")?.value || "all";
      syncConvVerdictChipsDom(v);
      if (convFailFirst) applyConvFailFirstOrder();
      const rows = Array.from(document.querySelectorAll("#slConvTable tbody tr[data-conv-id]"));
      const matched = [];
      rows.forEach((tr) => {
        delete tr.dataset.slCapped;
        const rowVerdict = tr.getAttribute("data-conv-verdict") || "";
        const verdictMatch = v === "all"
          || rowVerdict === v
          || ((v === "review" || v === "abstain") && (rowVerdict === "review" || rowVerdict === "abstain"));
        const ok = (!q || (tr.textContent || "").toLowerCase().includes(q)) && verdictMatch;
        tr.hidden = !ok;
        const titleCell = tr.children[0];
        if (titleCell) labHighlightText(titleCell, ok ? q : "");
        if (ok) matched.push(tr);
      });
      const activeCnt = (q ? 1 : 0) + (v !== "all" ? 1 : 0);
      updateActiveFilterChip("slConvActiveFilterBtn", activeCnt);
      const shown = applyTableRowCap(
        matched,
        "conv",
        activeCnt > 0,
        "slConvMoreBar",
        "slConvMoreText",
        "slConvMoreBtn",
        "건"
      );
      setTxt("slConvCount", `표시: ${shown} / ${rows.length} 케이스`);
      const empty = document.getElementById("slConvEmpty");
      if (empty) empty.hidden = rows.length === 0 || matched.length > 0;
      saveLabFilterState();
    }
    document.getElementById("slConvTable")?.addEventListener("sl:table-sorted", filterConv);
    document.getElementById("slConvMoreBtn")?.addEventListener("click", () => {
      tableExpandedState.conv = !tableExpandedState.conv;
      filterConv();
    });
    const debouncedFilterConv = debounce(() => {
      tableExpandedState.conv = false;
      const q = (document.getElementById("slConvSearch")?.value || "").trim();
      if (getActivePanelId() === "conversation-assurance") setLabUrlParams({ q: q || null });
      filterConv();
    }, 220);
    document.getElementById("slConvSearch")?.addEventListener("input", debouncedFilterConv);
    document.getElementById("slConvFilter")?.addEventListener("change", () => {
      tableExpandedState.conv = false;
      const v = document.getElementById("slConvFilter")?.value || "all";
      syncConvVerdictChipsDom(v);
      if (getActivePanelId() === "conversation-assurance") setLabUrlParams({ verdict: v === "all" ? null : v });
      filterConv();
    });
    document.getElementById("slConvVerdictChips")?.addEventListener("click", (ev) => {
      const btn = ev.target instanceof Element ? ev.target.closest("[data-conv-chip]") : null;
      if (!btn) return;
      const chip = btn.getAttribute("data-conv-chip") || "all";
      const selVal = chip === "abstain" ? "review" : chip;
      const filterSel = document.getElementById("slConvFilter");
      if (filterSel && Array.from(filterSel.options).some((o) => o.value === selVal)) {
        filterSel.value = selVal;
      }
      syncConvVerdictChipsDom(chip);
      tableExpandedState.conv = false;
      if (getActivePanelId() === "conversation-assurance") {
        setLabUrlParams({ verdict: chip === "all" ? null : chip });
      }
      filterConv();
    });
    const resetConvFilters = () => {
      clearLabSearchParam();
      const s = document.getElementById("slConvSearch"), f = document.getElementById("slConvFilter");
      if (s) s.value = "";
      if (f) f.value = "all";
      syncConvVerdictChipsDom("all");
      tableExpandedState.conv = false;
      if (getActivePanelId() === "conversation-assurance") setLabUrlParams({ verdict: null, q: null });
      filterConv();
      toast("대화 목록의 검색어와 필터를 초기화했습니다.");
    };
    document.getElementById("slConvFailFirstBtn")?.addEventListener("click", () => {
      setConvFailFirstMode(!convFailFirst);
      if (!convFailFirst) applyConvFailFirstOrder();
      toast(convFailFirst ? "실패 케이스 우선 정렬을 적용했습니다." : "기본 순서 정렬로 복원했습니다.");
    });
    document.getElementById("slConvResetBtn")?.addEventListener("click", resetConvFilters);
    document.getElementById("slConvActiveFilterBtn")?.addEventListener("click", resetConvFilters);
    document.getElementById("slConvCsvBtn")?.addEventListener("click", (ev) => {
      exportTableToCsv("slConvTable", "conversation-assurance", ev.currentTarget);
    });
    document.getElementById("slConvJsonlBtn")?.addEventListener("click", (ev) => {
      const records = Object.entries(activeConvCasesMap || {}).map(([id, c]) => ({
        case_id: id,
        label: c.displayLabel || c.id || id,
        agent: c.agentName || "",
        verdict: c.badge || "",
        meta: c.meta || "",
        question: c.q || "",
        rubric: c.r || []
      }));
      labExportJsonl(records.length ? records : "#slConvTable", "conversation-assurance", ev.currentTarget);
    });
    document.getElementById("slConvChecklistBtn")?.addEventListener("click", (ev) => {
      const cases = Object.values(activeConvCasesMap || {});
      const failedOrAbstain = cases.filter((c) => {
        const b = String(c.badge || "");
        return b.includes("실패") || b.includes("검토") || b.includes("기권") || c.cls === "tone-sec" || c.cls === "tone-sre";
      });
      const detail = failedOrAbstain.length > 0
        ? `실패/검토 ${failedOrAbstain.length}건 우선 개선 (${failedOrAbstain.slice(0, 2).map((c) => c.displayLabel || c.id).join(", ")})`
        : `전체 ${cases.length}건 대화 품질 경계 유지 점검`;
      labAddChecklistItem("[대화 품질] 실패·검토 시나리오 점검", detail, ev.currentTarget, "conversation-assurance");
    });
    document.getElementById("slConvPrintBtn")?.addEventListener("click", () => {
      labPrintView();
    });
    labAttachColumnPicker("slConvTable", "slConvColPickerBtn");

    let activeConvCasesMap = {};

    function renderReadableConvProse(container, rawText) {
      if (!container) return;
      const text = String(rawText || "").trim();
      if (!text) {
        const p = document.createElement("p");
        p.textContent = "미측정 (수집된 데이터 없음)";
        container.replaceChildren(p);
        return;
      }
      const frag = document.createDocumentFragment();
      const blocks = text.split(/\n{2,}/).map((b) => b.trim()).filter(Boolean);
      const appendRichLine = (parent, lineStr) => {
        const m = lineStr.match(/^([^:\n]{2,28}:)\s+(.+)$/);
        if (m) {
          const st = document.createElement("strong");
          st.textContent = m[1];
          const bodySpan = document.createElement("span");
          if (window.fdaiCodeHighlight && typeof window.fdaiCodeHighlight.renderInlineMarkdown === "function") {
            window.fdaiCodeHighlight.renderInlineMarkdown(bodySpan, ` ${m[2]}`);
          } else {
            bodySpan.textContent = ` ${m[2]}`;
          }
          parent.append(st, bodySpan);
        } else if (window.fdaiCodeHighlight && typeof window.fdaiCodeHighlight.renderInlineMarkdown === "function") {
          window.fdaiCodeHighlight.renderInlineMarkdown(parent, lineStr);
        } else {
          parent.textContent = lineStr;
        }
      };
      blocks.forEach((block) => {
        const lines = block.split(/\n/).map((l) => l.trim()).filter(Boolean);
        const isList = lines.length > 1 && lines.every((l) => /^([-•*]|\d+\.)\s+/.test(l));
        if (isList) {
          const ul = document.createElement("ul");
          ul.className = "sl-prose-list";
          lines.forEach((l) => {
            const li = document.createElement("li");
            appendRichLine(li, l.replace(/^([-•*]|\d+\.)\s+/, ""));
            ul.appendChild(li);
          });
          frag.appendChild(ul);
          return;
        }
        const joined = lines.join(" ");
        if (joined.length > 140) {
          const sentences = joined.split(/(?<=[.!?])\s+/).filter(Boolean);
          for (let i = 0; i < sentences.length; i += 2) {
            const p = document.createElement("p");
            appendRichLine(p, sentences.slice(i, i + 2).join(" "));
            frag.appendChild(p);
          }
        } else {
          const p = document.createElement("p");
          appendRichLine(p, joined);
          frag.appendChild(p);
        }
      });
      container.replaceChildren(frag);
    }

    function clearConvDetail(reasonMsg) {
      activeConvId = null;
      setTxt("slConvDetailId", "선택된 케이스 없음");
      setTxt("slConvDetailMeta", reasonMsg || "미측정");
      setBadge(document.getElementById("slConvDetailBadge"), "tone-neutral", "미측정");
      setTxt("slConvQuestion", reasonMsg || "수집된 평가 케이스가 없습니다.");
      setTxt("slConvAgentLbl", "답변");
      const ans = document.getElementById("slConvAnswer");
      if (ans) {
        const p = document.createElement("p");
        p.textContent = "미측정 (수집된 데이터 없음)";
        ans.replaceChildren(p);
      }
      setRubricRows(isLabLiveMode() ? LIVE_DEFAULT_RUBRIC_LABELS : SAMPLE_RUBRIC_LABELS, ["-", "-", "-", "-"]);
      const convLink = document.getElementById("slConvSearchLink");
      if (convLink) convLink.href = Sel.buildUrl("conversation-search", "");
    }

    function selectConvRow(tr, opts) {
      document.querySelectorAll("#slConvTable tbody tr").forEach((r) => {
        const on = r === tr;
        r.classList.toggle("sl-row-selected", on);
        r.classList.toggle("is-selected", on);
        r.setAttribute("aria-selected", String(on));
      });
      const cid = tr.getAttribute("data-conv-id");
      if (!cid || !activeConvCasesMap[cid]) return;
      activeConvId = cid;
      const d = activeConvCasesMap[cid];
      setTxt("slConvDetailId", d.id);
      const convMetaEl = document.getElementById("slConvDetailMeta");
      if (convMetaEl && d.recordedAt) {
        labStampTzEl(convMetaEl, d.recordedAt, `${d.agentName || "Bragi"} · 기록 시각 `, "");
      } else {
        setTxt("slConvDetailMeta", d.meta);
      }
      setBadge(document.getElementById("slConvDetailBadge"), d.cls, d.badge);
      setTxt("slConvQuestion", d.q);
      setTxt("slConvQuestionLbl", isLabLiveMode() ? "요약" : "운영자 질문");
      setTxt("slConvAgentLbl", d.agent);
      const ans = document.getElementById("slConvAnswer");
      if (ans) {
        renderReadableConvProse(ans, d.a);
      }
      setRubricRows(d.rubricLabels, d.r);
      const convLink = document.getElementById("slConvSearchLink");
      if (convLink) convLink.href = Sel.buildUrl("conversation-search", cid);
      const convModelsLink = document.getElementById("slConvModelsLink");
      if (convModelsLink) convModelsLink.href = Sel.buildUrl("settings-models", "");
      updateLabChatContext("대화 품질 점검", d.displayLabel || cid, `${d.badge || ""} · ${d.meta || ""}`);
      if (!(opts && opts.skipUrl) && getActivePanelId() === "conversation-assurance") {
        Sel.set(cid, { push: false });
      }
      syncDisputeCharCount();
      if (opts && opts.focus) Sel.focus(tr);
    }

    document.getElementById("slConvCopyLinkBtn")?.addEventListener("click", (ev) => {
      copyItemDeepLink("conversation-assurance", activeConvId || Sel.get(), ev.currentTarget);
    });

    const disputeInp = document.getElementById("slDisputeDetail");
    const disputeSubmitBtn = document.getElementById("slDisputeSubmitBtn");
    const disputeHintEl = document.getElementById("slDisputeValidationHint");
    let disputeSubmitLocked = false;

    function syncDisputeCharCount() {
      const raw = disputeInp?.value || "";
      const trimmed = raw.trim();
      setTxt("slDisputeCharCount", `${raw.length} / 1000자`);
      let valid = true;
      let msg = "등록 가능합니다.";
      if (!activeConvId) {
        valid = false;
        msg = "먼저 좌측 표에서 평가 케이스를 선택해 주세요.";
      } else if (trimmed.length < 2) {
        valid = false;
        msg = "최소 2자 이상 입력하면 등록할 수 있습니다.";
      } else if (raw.length > 1000) {
        valid = false;
        msg = "1000자 이내로 입력해 주세요.";
      }
      if (disputeHintEl) {
        disputeHintEl.textContent = msg;
        disputeHintEl.classList.toggle("is-err", !valid && raw.length > 0);
      }
      if (disputeSubmitBtn) disputeSubmitBtn.disabled = !valid || disputeSubmitLocked;
    }
    disputeInp?.addEventListener("input", syncDisputeCharCount);

    document.getElementById("slDisputeForm")?.addEventListener("submit", (ev) => {
      ev.preventDefault();
      if (disputeSubmitLocked) return;
      if (!activeConvId) {
        syncDisputeCharCount();
        toast("검토 의견을 등록할 평가 케이스가 선택되지 않았습니다.");
        return;
      }
      const reasonSel = document.getElementById("slDisputeReason");
      const text = (disputeInp?.value || "").trim();
      if (text.length < 2) { syncDisputeCharCount(); toast("세부 검토 의견을 2자 이상 입력해 주세요."); return; }
      if (text.length > 1000) { syncDisputeCharCount(); toast("검토 의견은 1000자 이내로 입력해 주세요."); return; }
      disputeSubmitLocked = true;
      if (disputeSubmitBtn) {
        disputeSubmitBtn.disabled = true;
        disputeSubmitBtn.setAttribute("aria-busy", "true");
      }
      const reasonLabel = reasonSel?.options?.[reasonSel.selectedIndex]?.text || "근거 누락";
      const modeKey = isLabLiveMode() ? "live" : "sample";
      const prefix = modeKey === "live" ? "[세션 메모 · " : "[Sample · ";
      disputesByMode[modeKey].unshift(`${prefix}${activeConvId} · ${reasonLabel}] ${text}`);
      renderDisputeListForCurrentMode();
      if (disputeInp) disputeInp.value = "";
      flashButtonMicroFeedback(disputeSubmitBtn, "세션에 추가됨 ✓", 1200);
      window.setTimeout(() => {
        disputeSubmitLocked = false;
        disputeSubmitBtn?.removeAttribute("aria-busy");
        syncDisputeCharCount();
      }, 1250);
      toast(modeKey === "live"
        ? "현재 브라우저 세션에만 의견을 추가했습니다. 서버에 제출하지 않았습니다."
        : "Sample 세션에만 의견을 추가했습니다. 운영 기록은 변경하지 않았습니다.");
    });

    /* --- Panel 6: Context Selection A/B Comparisons --- */
    const SAMPLE_AB_ROWS = [
      { id: "eval-ctx-1125-04", display_label: "관계 그래프 2-Hop 우선 참조 비교", display_pair: "하이브리드 검색 → 관계 그래프 2-Hop", base_display_name: "하이브리드 검색 기준 (v2)", cand_display_name: "관계 그래프 2-Hop 우선 (v3)", status: "pass", badge: "안전 기준 통과", tableBadge: "통과", cls: "tone-live", title: "참조 정보 선택 정책 비교 · 관계 그래프 2-Hop 우선", policy_pair: "hybrid-vector-v2 → ontology-2hop-v3", acc_delta: "89.2% → 98.4%", tok_delta: "4,820 → 2,640", lat_delta: "2.1s → 1.2s", miss_delta: "3건 → 0건", base_name: "hybrid-vector-v2", base_acc: "89.2%", base_tok: "4,820 토큰", base_lat: "2,100 ms", base_miss: "3건", cand_name: "ontology-2hop-v3", cand_acc: "98.4% (+9.2%p)", cand_tok: "2,640 토큰 (-45.2%)", cand_pct: "55%", cand_lat: "1,200 ms (-900 ms)", cand_miss: "0건 (고정 근거 5/5 보존)", overlap: "96.8%", omissions: "없음 (0건)", saved_src: "중복 런북 legacy-v1.md (-1,240), 구버전 경보 덤프 (-940)" },
      { id: "eval-ctx-1125-03", display_label: "관계 그래프 1-Hop 우선 참조 비교", display_pair: "하이브리드 검색 → 관계 그래프 1-Hop", base_display_name: "하이브리드 검색 기준 (v2)", cand_display_name: "관계 그래프 1-Hop 우선 (v3)", status: "pass", badge: "안전 기준 통과", tableBadge: "통과", cls: "tone-live", title: "참조 정보 선택 정책 비교 · 관계 그래프 1-Hop 우선", policy_pair: "hybrid-vector-v2 → ontology-1hop-v3", acc_delta: "90.1% → 95.8%", tok_delta: "5,100 → 3,120", lat_delta: "2.3s → 1.4s", miss_delta: "2건 → 0건", base_name: "hybrid-vector-v2", base_acc: "90.1%", base_tok: "5,100 토큰", base_lat: "2,300 ms", base_miss: "2건", cand_name: "ontology-1hop-v3", cand_acc: "95.8% (+5.7%p)", cand_tok: "3,120 토큰 (-38.8%)", cand_pct: "61%", cand_lat: "1,400 ms (-900 ms)", cand_miss: "0건 (고정 근거 5/5 보존)", overlap: "98.1%", omissions: "없음 (0건)", saved_src: "비관련 로그 청크 6건 제외 (-1,980)" },
      { id: "eval-ctx-1125-02", display_label: "과도 절삭 정책 회귀 비교", display_pair: "하이브리드 검색 → 과도 절삭", base_display_name: "하이브리드 검색 기준 (v2)", cand_display_name: "과도 절삭 후보 (v1)", status: "fail", badge: "안전 기준 미달 (고정 근거 누락)", tableBadge: "미달", cls: "tone-sec", title: "참조 정보 선택 정책 비교 · 과도 절삭 정책", policy_pair: "hybrid-vector-v2 → sparse-trim-v1", acc_delta: "88.5% → 74.1%", tok_delta: "4,900 → 1,850", lat_delta: "2.0s → 0.9s", miss_delta: "2건 → 4건", base_name: "hybrid-vector-v2", base_acc: "88.5%", base_tok: "4,900 토큰", base_lat: "2,000 ms", base_miss: "2건", cand_name: "sparse-trim-v1", cand_acc: "74.1% (-14.4%p)", cand_tok: "1,850 토큰 (-62.2%)", cand_pct: "38%", cand_lat: "900 ms (-1,100 ms)", cand_miss: "4건 (고정 근거 2건 누락)", overlap: "71.4%", omissions: "네트워크 보안 규칙, 키 만료 정책", saved_src: "과도한 절삭으로 필수 정책 문서 누락 (채택 불가)" },
      { id: "eval-ctx-1125-01", display_label: "관계 그래프 베타 비교 (미수집)", display_pair: "하이브리드 검색 → 관계 그래프 베타", base_display_name: "하이브리드 검색 기준 (v2)", cand_display_name: "관계 그래프 베타 후보", status: "unmeasured", badge: "미수집", tableBadge: "미수집", cls: "tone-neutral", title: "참조 정보 선택 정책 비교 · 관계 그래프 베타", policy_pair: "hybrid-vector-v2 → ontology-beta", acc_delta: "미수집", tok_delta: "미수집", lat_delta: "-", miss_delta: "-", base_name: "hybrid-vector-v2", base_acc: "미수집", base_tok: "미수집", base_lat: "-", base_miss: "-", cand_name: "ontology-beta", cand_acc: "미수집", cand_tok: "미수집", cand_pct: "0%", cand_lat: "-", cand_miss: "미수집", overlap: "미수집", omissions: "수집 중단 (0으로 추정하지 않음)", saved_src: "평가 실행 시간 초과로 표본 미수집" }
    ];

