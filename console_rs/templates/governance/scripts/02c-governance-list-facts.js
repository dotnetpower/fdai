    // Pure rules of the governance lists: page merging, status filters and what an empty or
    // unmeasured value may say. Kept free of the DOM so tests/governance_list_facts.test.cjs runs
    // this file as shipped.
    const GOV_FW_PAGE_LIMIT = 500;
    const GOV_FW_MAX_PAGES = 12;

    // Rows the server holds for one framework, from its first page.
    function govFrameworkTotal(page, apiKey) {
      const csaTotal = page?.csa_summary?.filtered_total;
      if (typeof csaTotal === "number") return csaTotal;
      const counted = page?.counts?.[String(apiKey || "").replace(/-/g, "_")];
      return typeof counted === "number" ? counted : null;
    }

    // Offsets still to read after a first page of `loaded` rows.
    function govFrameworkOffsets(total, loaded) {
      const out = [];
      if (loaded < GOV_FW_PAGE_LIMIT) return out;
      for (let at = GOV_FW_PAGE_LIMIT; at < total && out.length < GOV_FW_MAX_PAGES - 1; at += GOV_FW_PAGE_LIMIT) out.push(at);
      return out;
    }

    // Joins the pages of one framework. A page that failed is left out, and `total` still says how
    // many rows exist, so the screen can tell a short list from a complete one.
    function govMergeFrameworkPages(pages, apiKey) {
      const ok = pages.filter((p) => p && typeof p === "object");
      if (!ok.length) return null;
      const seen = new Set();
      const controls = [];
      ok.forEach((page) => (Array.isArray(page.controls) ? page.controls : []).forEach((ctrl) => {
        const id = String(ctrl.control_id || ctrl.id || "");
        if (id && seen.has(id)) return;
        if (id) seen.add(id);
        controls.push(ctrl);
      }));
      const merged = { ...ok[0], controls };
      if (ok.length > 1 && ok[0].interview_queue_summary) {
        const sum = { ...ok[0].interview_queue_summary };
        ["open_high_impact_count", "answered_count", "auto_observed_count", "not_in_scope_count"].forEach((field) => {
          sum[field] = ok.reduce((acc, p) => acc + Number(p.interview_queue_summary?.[field] || 0), 0);
        });
        merged.interview_queue_summary = sum;
      }
      const total = govFrameworkTotal(ok[0], apiKey);
      const complete = ok.length === pages.length && (total == null || pages.length * GOV_FW_PAGE_LIMIT >= total);
      return { data: merged, loaded: controls.length, total: complete ? controls.length : Math.max(total || 0, controls.length), complete };
    }

    // One status or method filter of the framework list. The bars and the select use the same values.
    function govFrameworkTierMatches(tier, it) {
      const state = String(it.assessmentState || "");
      switch (tier) {
        case "all": return true;
        case "compliant": return state === "auto_compliant" || state === "operator_interviewed";
        case "awaiting_evidence": return !state || state === "awaiting_evidence";
        case "auto_violated":
        case "interview_required":
        case "operator_interviewed":
        case "not_in_scope": return state === tier;
        case "in_scope": return state !== "not_in_scope" && it.inScope !== false;
        case "automated":
        case "semi_automated":
        case "manual_evidence": return it.automationTier === tier;
        default: return true;
      }
    }

    // Violations of one rule in its latest evaluation. Null means the evaluation decided nothing,
    // which is not the same as zero violations.
    function govRuleViolations(raw, summaryCount) {
      const bo = raw?.baseline_outcomes || null;
      if (bo && bo.evaluated) {
        const violated = Number(bo.violated || 0);
        return violated > 0 || Number(bo.compliant || 0) > 0 ? violated : null;
      }
      if (typeof summaryCount === "number") return summaryCount;
      return typeof raw?.findings_24h === "number" ? raw.findings_24h : null;
    }

    // The framework that holds most rows of one state, so a shortcut opens a list that has them.
    function govBusiestFramework(frameworks, field) {
      return (Array.isArray(frameworks) ? frameworks : [])
        .filter((f) => Number(f?.[field] || 0) > 0)
        .sort((a, b) => Number(b[field]) - Number(a[field]))[0] || null;
    }

    // What the linked-rules cell says for a control no catalog rule is linked to.
    function govControlLinkNote(ctrl) {
      const state = String(ctrl?.assessmentState || "");
      if (state === "auto_violated" || state === "auto_compliant") return "자동 관측 (연결 규칙 없음)";
      if (state === "not_in_scope") return "대상 리소스 없음";
      return "수동 검토";
    }

    // A CVSS score, or that there is none. Feeds write 0 for a missing score.
    function govCvssText(score) {
      const n = Number(score);
      return score != null && n > 0 ? `CVSS ${n.toFixed(1)}` : "CVSS 미측정";
    }

    // How many controls the filters leave, and whether the list itself is complete.
    function govFrameworkCountText(shown, fw) {
      const num = (n) => Number(n).toLocaleString("ko-KR");
      const loaded = Array.isArray(fw?.items) ? fw.items.length : 0;
      const text = shown === loaded ? `기준 ${num(shown)}건` : `기준 ${num(shown)} / ${num(loaded)}건`;
      return fw?.partial ? `${text} · 전체 ${num(fw.availableTotal)}건 중 일부만 불러옴` : text;
    }
