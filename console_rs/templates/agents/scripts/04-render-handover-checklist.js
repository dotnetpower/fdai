// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

    /* =======================================================================
       4. AGENT ACTIVITY PANEL (Swimlane / Live Log / Heatmap + Payload)
       ======================================================================= */
    const TRAJECTORIES = [];

    const actState = {
      view: "swimlane",
      stepMode: "all",
      quickFilter: "all",
      hmSlotFilter: null,
      agent: "all",
      corrFilter: "all",
      status: "all",
      selectedCorr: "",
      q: "",
      selectedStepId: "",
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

    /** Reason in plain words; "" when the reason has no plain wording yet. */
    function humanizeReason(raw) {
      return reasonText(raw);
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
        const resKey = s.targetLabel || "";
        if (resKey) allResources.add(resKey);
        const sev = String(s.severityLabel || "").trim();
        if (sev === "긴급") sevCounts.critical += 1;
        else if (sev === "높음") sevCounts.high += 1;
        else if (sev === "보통") sevCounts.medium += 1;
        else if (sev === "낮음") sevCounts.low += 1;
        else sevCounts.other += 1;

        const key = s.rawRuleId || s.ruleLabel || s.topic || "operation";
        const title = (s.view && (s.view.rule || s.view.title)) || s.actionLabel;
        let rec = groupMap.get(key);
        if (!rec) {
          rec = {
            key,
            title,
                        severityLabel: sev || "",
            sevRank: severityOrderRank(sev),
            tone: sev === "긴급" ? "critical" : (sev === "높음" ? "sre" : "neutral"),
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
          rec.tone = sev === "긴급" ? "critical" : (sev === "높음" ? "sre" : "neutral");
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
      const tiers = new Set();
      const modes = new Set();
      steps.forEach((s, idx) => {
        if (idx > 0 && steps[idx - 1].agent !== s.agent) handoffs += 1;
        if (s.tier && /^T[012]$/i.test(String(s.tier).trim())) tiers.add(String(s.tier).trim().toUpperCase());
        if (s.modeShortLabel) modes.add(s.modeShortLabel);
        else if (s.dur && ["shadow", "enforce", "dry_run", "advisory"].includes(String(s.dur).toLowerCase())) {
          modes.add(H.modeShort(s.dur));
        }
      });
      return {
        agents: uniqueAgents,
        handoffs,
        flagged: openChecks(steps).length,
        started: steps[0] ? (steps[0].time || "") : "",
        tiers: [...tiers],
        modes: [...modes]
      };
    }

