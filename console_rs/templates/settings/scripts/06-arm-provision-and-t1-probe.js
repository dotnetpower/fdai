(() => {
  "use strict";

  const t = (ko, en) => (window.fdaiV4I18n?.t ? window.fdaiV4I18n.t(ko, en) : ko);
  const isLive = () => {
    const mode = document.body?.getAttribute("data-console-mode") || window.fdaiConsoleMode || "live";
    return String(mode).toLowerCase() !== "sample";
  };

  let lastCatalogData = null;
  let pendingPlan = null;
  let activeJobPollTimer = null;
  let activeJobId = null;

  function setStatusChip(el, tone, text) {
    if (!el) return;
    el.className = `cs-status-inline ${tone}`;
    el.textContent = "";
    const dot = document.createElement("span");
    dot.className = "cs-dot";
    el.append(dot, document.createTextNode(text));
  }

  function fmtTpm(tpm) {
    const n = Number(tpm || 0);
    if (!Number.isFinite(n) || n <= 0) return t("할당량 없음", "No quota");
    if (n >= 1000000) return `${(n / 1000000).toFixed(1)}M TPM`;
    return `${Math.round(n / 1000)}K TPM`;
  }

  function showToast(msg) {
    if (typeof window.fdaiToast === "function") {
      window.fdaiToast(msg);
      return;
    }
    const existing = document.getElementById("fdaiToast");
    if (existing) {
      existing.textContent = msg;
      existing.classList.add("show");
      setTimeout(() => existing.classList.remove("show"), 3200);
    }
  }

  async function apiJson(url, method, body) {
    const opts = { method: method || "GET", headers: { Accept: "application/json" } };
    if (body !== undefined) {
      opts.headers["Content-Type"] = "application/json";
      opts.body = JSON.stringify(body);
    }
    const resp = await fetch(url, opts);
    let data = null;
    try {
      data = await resp.json();
    } catch {
      data = null;
    }
    return { ok: resp.ok, status: resp.status, data };
  }

  // ---- 1. T1 Periodic Latency / TTFT Auto-Routing ----
  function renderT1ProbeState(payload) {
    const cfg = payload?.config || null;
    const routing = payload?.routing || null;
    const sw = document.getElementById("slT1ProbeEnabledSwitch");
    const ivSel = document.getElementById("slT1ProbeInterval");
    const chip = document.getElementById("slT1SelectedChip");
    const summaryEl = document.getElementById("slT1ProbeSummary");
    const tbody = document.getElementById("slT1LatencyTbody");

    if (cfg && sw) {
      sw.setAttribute("aria-checked", cfg.enabled ? "true" : "false");
    }
    if (cfg && ivSel && cfg.interval_seconds) {
      const val = String(cfg.interval_seconds);
      if (Array.from(ivSel.options).some((o) => o.value === val)) {
        ivSel.value = val;
      }
    }

    if (routing && routing.selected_deployment) {
      const p50Txt = routing.selected_p50_ms != null ? ` (${routing.selected_p50_ms}ms)` : "";
      setStatusChip(
        chip,
        routing.selection_reason === "latency" ? "tone-live" : "tone-neutral",
        t(
          `자동 선택: ${routing.selected_deployment}${p50Txt}`,
          `Auto-selected: ${routing.selected_deployment}${p50Txt}`
        )
      );
      if (summaryEl) {
        const ttftTxt = routing.selected_ttft_p50_ms != null ? ` · TTFT p50 ${routing.selected_ttft_p50_ms}ms` : "";
        summaryEl.textContent = t(
          `현재 채팅 자동 선택 모델: ${routing.selected_deployment}${p50Txt}${ttftTxt} · 후보 ${(routing.candidates || []).length}개 (최근 8회 슬라이딩 윈도우)`,
          `Active chat auto-pick: ${routing.selected_deployment}${p50Txt}${ttftTxt} · ${(routing.candidates || []).length} candidates (8-sample sliding window)`
        );
      }
    } else if (chip) {
      const candCnt = Number(payload?.candidate_count || 0);
      setStatusChip(
        chip,
        "tone-neutral",
        candCnt > 0
          ? t(`후보 ${candCnt}개 · 측정 대기`, `${candCnt} candidates · Unmeasured`)
          : t("자동 선택: 미측정", "Auto-pick: Unmeasured")
      );
    }

    if (!tbody) return;
    tbody.textContent = "";
    const candidates = Array.isArray(routing?.candidates) ? routing.candidates : [];
    if (candidates.length === 0) {
      const tr = document.createElement("tr");
      const td = document.createElement("td");
      td.colSpan = 6;
      td.className = "wb-item-sub";
      td.textContent = t(
        "속도 측정 기록이 아직 없습니다. 상단의 '지금 전체 T1 속도 측정'을 눌러 배포된 nano · mini 모델의 실측 속도를 비교하세요.",
        "No latency measurements yet. Click 'Measure All T1 Speeds Now' to benchmark deployed nano & mini models."
      );
      tr.appendChild(td);
      tbody.appendChild(tr);
      return;
    }

    candidates.forEach((c) => {
      const tr = document.createElement("tr");
      const tdDep = document.createElement("td");
      tdDep.className = "cell-strong";
      tdDep.textContent = c.deployment || "-";

      const tdFam = document.createElement("td");
      tdFam.className = "cell-muted";
      tdFam.textContent = `${c.family || "-"} · ${String(c.sub_class || "mini").toUpperCase()}`;

      const tdTtft = document.createElement("td");
      tdTtft.className = "cell-num";
      tdTtft.textContent = c.ttft_p50_ms != null ? `${c.ttft_p50_ms} ms` : t("미측정", "N/A");

      const tdTot = document.createElement("td");
      tdTot.className = "cell-num";
      tdTot.textContent =
        c.total_p50_ms != null
          ? `${c.total_p50_ms} ms / ${c.total_p95_ms ?? c.total_p50_ms} ms`
          : t("미측정", "N/A");

      const tdSamples = document.createElement("td");
      tdSamples.className = "cell-num";
      tdSamples.textContent = `${c.samples || 0} / 8`;

      const tdStatus = document.createElement("td");
      const st = document.createElement("span");
      if (c.selected) {
        st.className = "cs-status-inline tone-live";
        const d = document.createElement("span");
        d.className = "cs-dot";
        st.append(d, document.createTextNode(t("자동 선택됨 (최속)", "Auto-selected (Fastest)")));
      } else if (c.status === "unhealthy") {
        st.className = "cs-status-inline tone-alert";
        const d = document.createElement("span");
        d.className = "cs-dot";
        st.append(d, document.createTextNode(t(`제외됨 (${c.last_error || "오류"})`, `Excluded (${c.last_error || "error"})`)));
      } else if (c.status === "measured") {
        st.className = "cs-status-inline tone-neutral";
        const d = document.createElement("span");
        d.className = "cs-dot";
        st.append(d, document.createTextNode(t("정상 대기", "Healthy standby")));
      } else {
        st.className = "cs-status-inline tone-neutral";
        const d = document.createElement("span");
        d.className = "cs-dot";
        st.append(d, document.createTextNode(c.status === "stale" ? t("오래된 표본", "Stale") : t("미측정", "Unmeasured")));
      }
      tdStatus.appendChild(st);

      tr.append(tdDep, tdFam, tdTtft, tdTot, tdSamples, tdStatus);
      tbody.appendChild(tr);
    });
  }

  async function loadT1ProbeStatus() {
    if (!isLive()) return;
    const res = await apiJson("/api/v4/settings/models/t1-probe", "GET");
    if (res.ok && res.data) {
      renderT1ProbeState(res.data);
    }
  }

  async function saveT1ProbeConfig(patch) {
    if (!isLive()) {
      showToast(t("Sample 모드에서는 서버 프로브 설정을 변경하지 않습니다.", "Probe config is not saved in Sample mode."));
      return;
    }
    const res = await apiJson("/api/v4/settings/models/t1-probe", "PATCH", patch);
    if (res.ok && res.data) {
      const sw = document.getElementById("slT1ProbeEnabledSwitch");
      if (sw && res.data.config) {
        sw.setAttribute("aria-checked", res.data.config.enabled ? "true" : "false");
      }
      showToast(
        res.data.config?.enabled
          ? t(`주기적 T1 속도 측정을 활성화했습니다 (${res.data.config.interval_seconds}초 주기).`, `Periodic T1 probe enabled (${res.data.config.interval_seconds}s).`)
          : t("주기적 T1 속도 측정을 비활성화했습니다.", "Periodic T1 probe disabled.")
      );
    } else {
      showToast(res.data?.message || t("T1 프로브 설정 저장 실패", "Failed to save T1 probe config"));
    }
  }

  // ---- 2. Live Azure ARM Catalog & Dual-Identity Batch Provisioning ----
  function getSelectedAuthMode() {
    return document.getElementById("slArmAuthMode")?.value || "signed_in_user";
  }

  function getSelectedAccountName() {
    return document.getElementById("slArmAccountSelect")?.value || "";
  }

  function getIncludePartners() {
    return document.getElementById("slProvisionIncludePartners")?.getAttribute("aria-checked") !== "false";
  }

  function renderArmCatalog(data) {
    lastCatalogData = data;
    const badge = document.getElementById("slArmAuthBadge");
    const preSummary = document.getElementById("slArmPreflightSummary");
    const accSelect = document.getElementById("slArmAccountSelect");
    const sumEl = document.getElementById("slArmSummaryText");
    const detTitle = document.getElementById("slArmCatalogDetailsTitle");
    const tbody = document.getElementById("slArmCatalogBody");
    const partnerHint = document.getElementById("slPartnerHint");

    const pf = data?.preflight || null;
    if (pf && badge) {
      if (pf.management_token_ok) {
        const who = pf.principal_label ? ` · ${pf.principal_label}` : "";
        setStatusChip(
          badge,
          "tone-live",
          t(`인증 확인 (${pf.resolved_via}${who})`, `Auth OK (${pf.resolved_via}${who})`)
        );
      } else {
        setStatusChip(badge, "tone-alert", t("Azure 관리 권한 미확인", "ARM Auth Unavailable"));
      }
    }
    if (preSummary && data?.message && data?.error) {
      preSummary.textContent = data.message;
    } else if (preSummary && pf?.subscription_name) {
      preSummary.textContent = t(
        `구독 '${pf.subscription_name}' 연결됨 · 실행 주체: ${pf.resolved_via}. 리전 할당량 기준으로 T1(nano·mini 전부) · T2(비-mini 고성능 + 파트너)를 자동 분류했습니다.`,
        `Connected to '${pf.subscription_name}' via ${pf.resolved_via}. Classified live regional quota into T1 (all nano/mini) and T2 (frontier + partner).`
      );
    }

    const accounts = Array.isArray(data?.accounts) ? data.accounts : [];
    const selectedAcc = data?.selected_account || null;
    if (accSelect) {
      const prevVal = selectedAcc?.name || accSelect.value;
      accSelect.textContent = "";
      if (accounts.length === 0) {
        const opt = document.createElement("option");
        opt.value = "";
        opt.textContent = t("사용 가능한 Azure AI / OpenAI 계정 없음", "No Azure AI / OpenAI account found");
        accSelect.appendChild(opt);
      } else {
        accounts.forEach((a) => {
          const opt = document.createElement("option");
          opt.value = a.name;
          const kindTag = a.supports_partner_models ? "AIServices · 파트너 지원" : "OpenAI 전용";
          opt.textContent = `${a.name} (${a.location} · ${kindTag})`;
          if (a.name === prevVal) opt.selected = true;
          accSelect.appendChild(opt);
        });
      }
    }

    if (partnerHint && selectedAcc) {
      partnerHint.textContent = selectedAcc.supports_partner_models
        ? t("선택 계정이 AIServices(Foundry)이므로 Anthropic · Mistral · Cohere 파트너 모델 생성 가능", "AIServices (Foundry) account supports Anthropic, Mistral & Cohere partner deployments.")
        : t("현재 계정은 OpenAI 전용입니다. 파트너 모델 생성을 위해서는 AIServices 계정을 선택하세요.", "OpenAI-only account; select an AIServices (Foundry) account to deploy partner models.");
    }

    const s = data?.summary || {};
    if (sumEl) {
      sumEl.textContent = t(
        `실측 카탈로그: T1 배포됨 ${s.t1_deployed || 0} · 생성 가능 ${s.t1_provisionable || 0} | T2 배포됨 ${s.t2_deployed || 0} · 생성 가능 ${s.t2_provisionable || 0} (파트너 ${s.partner_provisionable || 0})`,
        `Live catalog: T1 deployed ${s.t1_deployed || 0} · provisionable ${s.t1_provisionable || 0} | T2 deployed ${s.t2_deployed || 0} · provisionable ${s.t2_provisionable || 0} (partner ${s.partner_provisionable || 0})`
      );
    }

    const catalog = Array.isArray(data?.catalog) ? data.catalog : [];
    if (detTitle) {
      detTitle.textContent = t(
        `리전 가용 모델 · 할당량 목록 (${catalog.length}종 · ${selectedAcc?.location || "-"})`,
        `Regional Available Models & Quota (${catalog.length} models · ${selectedAcc?.location || "-"})`
      );
    }

    if (data?.t1_routing || data?.t1_probe_config) {
      renderT1ProbeState({ config: data.t1_probe_config, routing: data.t1_routing });
    }

    if (!tbody) return;
    tbody.textContent = "";
    if (catalog.length === 0) {
      const tr = document.createElement("tr");
      const td = document.createElement("td");
      td.colSpan = 6;
      td.className = "wb-item-sub";
      td.textContent = data?.message || t("조회된 리전 모델이 없습니다.", "No regional models discovered.");
      tr.appendChild(td);
      tbody.appendChild(tr);
      return;
    }

    catalog.forEach((m) => {
      const tr = document.createElement("tr");
      const tdModel = document.createElement("td");
      tdModel.className = "cell-strong";
      tdModel.textContent = `${m.publisher} · ${m.family}`;

      const tdTier = document.createElement("td");
      tdTier.className = "cell-muted";
      tdTier.textContent = `${m.tier} (${m.sub_class})`;

      const tdVer = document.createElement("td");
      tdVer.className = "cell-muted";
      tdVer.textContent = m.version || "-";

      const tdQuota = document.createElement("td");
      tdQuota.className = "cell-num";
      tdQuota.textContent = `${m.recommended_sku || "-"} · ${fmtTpm(m.available_tpm)}`;

      const tdSt = document.createElement("td");
      const chip = document.createElement("span");
      const dot = document.createElement("span");
      dot.className = "cs-dot";
      if (m.status === "deployed") {
        chip.className = "cs-status-inline tone-live";
        chip.append(dot, document.createTextNode(t(`배포됨 (${(m.deployments || []).join(", ")})`, `Deployed (${(m.deployments || []).join(", ")})`)));
      } else if (m.status === "provisionable") {
        chip.className = "cs-status-inline tone-human";
        chip.append(dot, document.createTextNode(t("생성 가능", "Provisionable")));
      } else if (m.status === "account-kind-mismatch") {
        chip.className = "cs-status-inline tone-neutral";
        chip.append(dot, document.createTextNode(t("AIServices 계정 필요", "Needs AIServices")));
      } else {
        chip.className = "cs-status-inline tone-neutral";
        chip.append(dot, document.createTextNode(t("할당량 부족", "Quota Unavailable")));
      }
      tdSt.appendChild(chip);

      const tdAct = document.createElement("td");
      if (m.provisionable) {
        const btn = document.createElement("button");
        btn.type = "button";
        btn.className = "cs-btn cs-btn-sm";
        btn.textContent = t("단건 계획", "Plan");
        btn.setAttribute("data-arm-plan-family", `${m.publisher}:${m.family}`);
        tdAct.appendChild(btn);
      } else {
        tdAct.className = "cell-muted";
        tdAct.textContent = "—";
      }

      tr.append(tdModel, tdTier, tdVer, tdQuota, tdSt, tdAct);
      tbody.appendChild(tr);
    });
  }

  async function refreshArmCatalog() {
    if (!isLive()) {
      showToast(t("Sample 모드에서는 실제 Azure ARM 카탈로그를 호출하지 않습니다.", "Azure ARM discovery is disabled in Sample mode."));
      return;
    }
    const btn = document.getElementById("slArmCatalogRefreshBtn");
    const orig = btn?.textContent || "";
    if (btn) {
      btn.disabled = true;
      btn.textContent = t("리전 조회 중...", "Querying Azure...");
    }
    try {
      const qs = new URLSearchParams({ auth_mode: getSelectedAuthMode() });
      const acc = getSelectedAccountName();
      if (acc) qs.set("account", acc);
      const res = await apiJson(`/api/v4/settings/models/arm-catalog?${qs.toString()}`, "GET");
      if (res.ok && res.data) {
        renderArmCatalog(res.data);
      } else {
        showToast(res.data?.message || t("ARM 카탈로그 조회 실패", "ARM catalog discovery failed"));
      }
    } finally {
      if (btn) {
        btn.disabled = false;
        btn.textContent = orig;
      }
    }
  }

  function renderProvisionPlan(plan) {
    pendingPlan = plan;
    const box = document.getElementById("slProvisionPlanBox");
    const titleEl = document.getElementById("slProvisionPlanTitle");
    const metaEl = document.getElementById("slProvisionPlanMeta");
    const warnEl = document.getElementById("slProvisionPlanWarnings");
    const tbody = document.getElementById("slProvisionPlanTbody");
    const applyBtn = document.getElementById("slProvisionApplyBtn");
    if (!box || !tbody) return;

    box.hidden = false;
    const s = plan.summary || {};
    if (titleEl) {
      titleEl.textContent = t(
        `배포 생성 사전 검증 (Dry-Run) 계획 (${s.total_count || 0}개 · T1 ${s.t1_count || 0} / T2 ${s.t2_count || 0} · 파트너 ${s.partner_count || 0})`,
        `Provisioning Dry-Run Plan (${s.total_count || 0} total · T1 ${s.t1_count || 0} / T2 ${s.t2_count || 0} · Partner ${s.partner_count || 0})`
      );
    }
    if (metaEl) {
      metaEl.textContent = t(
        `계정: ${plan.account?.name || "-"} (${plan.account?.kind || "-"}, ${plan.account?.location || "-"}) · 총 요청 할당량 ${fmtTpm(s.total_capacity_tpm || 0)} · 권한: ${plan.auth_mode}`,
        `Account: ${plan.account?.name || "-"} (${plan.account?.kind || "-"}, ${plan.account?.location || "-"}) · Total TPM ${fmtTpm(s.total_capacity_tpm || 0)} · Auth: ${plan.auth_mode}`
      );
    }
    if (warnEl) {
      const ws = Array.isArray(plan.warnings) ? plan.warnings : [];
      warnEl.textContent = ws.join(" / ");
      warnEl.hidden = ws.length === 0;
    }

    tbody.textContent = "";
    const specs = Array.isArray(plan.specs) ? plan.specs : [];
    if (applyBtn) {
      applyBtn.disabled = specs.length === 0;
      applyBtn.dataset.confirmedStep = "0";
      applyBtn.textContent = t("승인 후 Azure 배포 생성 실행", "Approve & Create Deployments");
    }
    if (specs.length === 0) {
      const tr = document.createElement("tr");
      const td = document.createElement("td");
      td.colSpan = 5;
      td.className = "wb-item-sub";
      td.textContent = t("추가로 생성할 수 있는 대상 모델이 없습니다.", "No additional models available to provision.");
      tr.appendChild(td);
      tbody.appendChild(tr);
      return;
    }

    specs.forEach((sp) => {
      const tr = document.createElement("tr");
      const c1 = document.createElement("td");
      c1.className = "cell-strong";
      c1.textContent = sp.deployment_name;
      const c2 = document.createElement("td");
      c2.textContent = `${sp.publisher} · ${sp.family}${sp.is_partner ? " (Partner)" : ""}`;
      const c3 = document.createElement("td");
      c3.className = "cell-muted";
      c3.textContent = sp.tier;
      const c4 = document.createElement("td");
      c4.className = "cell-muted";
      c4.textContent = sp.version || "-";
      const c5 = document.createElement("td");
      c5.className = "cell-num";
      c5.textContent = `${sp.sku_name} · ${fmtTpm(sp.capacity_tpm)}`;
      tr.append(c1, c2, c3, c4, c5);
      tbody.appendChild(tr);
    });
  }

  async function requestProvisionPlan(tierScope, selectedFamilies) {
    if (!isLive()) {
      showToast(t("Sample 모드에서는 Azure 배포 계획을 생성할 수 없습니다.", "Provisioning plans require Live mode."));
      return;
    }
    const res = await apiJson("/api/v4/settings/models/provision/plan", "POST", {
      auth_mode: getSelectedAuthMode(),
      account: getSelectedAccountName() || undefined,
      tier_scope: tierScope,
      include_partners: getIncludePartners(),
      selected_families: selectedFamilies || undefined
    });
    if (!res.ok || !res.data) {
      showToast(res.data?.message || t("배포 계획 생성 실패", "Failed to build provisioning plan"));
      return;
    }
    renderProvisionPlan(res.data);
  }

  function renderProvisionJob(job) {
    const box = document.getElementById("slProvisionJobBox");
    const titleEl = document.getElementById("slProvisionJobTitle");
    const metaEl = document.getElementById("slProvisionJobMeta");
    const cancelBtn = document.getElementById("slProvisionJobCancelBtn");
    const tbody = document.getElementById("slProvisionJobTbody");
    if (!box || !tbody || !job) return;

    box.hidden = false;
    activeJobId = job.job_id;
    const isRunning = job.status === "running";
    if (cancelBtn) cancelBtn.hidden = !isRunning;
    if (titleEl) {
      titleEl.textContent = t(
        `배포 생성 작업 (${job.job_id}) · ${job.status}`,
        `Provisioning Job (${job.job_id}) · ${job.status}`
      );
    }
    if (metaEl) {
      metaEl.textContent = `${job.summary || ""} · ${t("승인자", "Approver")}: ${job.approved_by} · ${t("실행기", "Executor")}: ${job.executor_identity}`;
    }

    tbody.textContent = "";
    (job.items || []).forEach((it) => {
      const tr = document.createElement("tr");
      const c1 = document.createElement("td");
      c1.className = "cell-strong";
      c1.textContent = it.deployment_name;
      const c2 = document.createElement("td");
      c2.textContent = `${it.publisher} · ${it.tier}`;
      const c3 = document.createElement("td");
      c3.className = "cell-muted";
      c3.textContent = it.provisioning_state || it.status;
      const c4 = document.createElement("td");
      c4.className = "cell-num";
      c4.textContent =
        it.probe_ok === true
          ? `OK (${it.probe_total_ms ?? "-"}ms / TTFT ${it.probe_ttft_ms ?? "-"}ms)`
          : it.probe_ok === false
            ? t("대기/워밍업", "Warmup")
            : "—";
      const c5 = document.createElement("td");
      c5.className = "wb-item-sub";
      c5.textContent = it.message || "";
      tr.append(c1, c2, c3, c4, c5);
      tbody.appendChild(tr);
    });
  }

  function stopJobPolling() {
    if (activeJobPollTimer) {
      clearInterval(activeJobPollTimer);
      activeJobPollTimer = null;
    }
  }

  function startJobPolling(jobId) {
    stopJobPolling();
    activeJobPollTimer = setInterval(async () => {
      if (document.hidden) return;
      const res = await apiJson("/api/v4/settings/models/provision/jobs", "GET");
      if (!res.ok || !Array.isArray(res.data?.jobs)) return;
      const found = res.data.jobs.find((j) => j.job_id === jobId) || res.data.jobs[0];
      if (!found) return;
      renderProvisionJob(found);
      if (found.status !== "running") {
        stopJobPolling();
        showToast(found.summary || t("모델 배포 작업이 완료되었습니다.", "Model provisioning job completed."));
        refreshArmCatalog();
        loadT1ProbeStatus();
      }
    }, 3000);
  }

  function bindEvents() {
    const t1Sw = document.getElementById("slT1ProbeEnabledSwitch");
    const t1Iv = document.getElementById("slT1ProbeInterval");
    const t1RunBtn = document.getElementById("slT1ProbeRunNowBtn");

    t1Sw?.addEventListener("click", () => {
      const next = t1Sw.getAttribute("aria-checked") !== "true";
      t1Sw.setAttribute("aria-checked", next ? "true" : "false");
      saveT1ProbeConfig({
        enabled: next,
        interval_seconds: Number(t1Iv?.value || 300),
        auth_mode: getSelectedAuthMode()
      });
    });

    t1Iv?.addEventListener("change", () => {
      const enabled = t1Sw?.getAttribute("aria-checked") === "true";
      saveT1ProbeConfig({
        enabled,
        interval_seconds: Number(t1Iv.value || 300),
        auth_mode: getSelectedAuthMode()
      });
    });

    t1RunBtn?.addEventListener("click", async () => {
      if (!isLive()) {
        showToast(t("Sample 모드에서는 실제 모델 속도 측정을 실행하지 않습니다.", "Live latency probe is disabled in Sample mode."));
        return;
      }
      const orig = t1RunBtn.textContent || "";
      t1RunBtn.disabled = true;
      t1RunBtn.textContent = t("T1 속도 측정 중...", "Probing T1 models...");
      try {
        const res = await apiJson("/api/v4/settings/models/t1-probe/run", "POST", {
          auth_mode: getSelectedAuthMode()
        });
        if (res.ok && res.data?.routing) {
          renderT1ProbeState({ routing: res.data.routing });
          const sel = res.data.routing.selected_deployment;
          showToast(
            sel
              ? t(`속도 측정 완료 · 가장 빠른 T1 모델: ${sel}`, `Probe complete · Fastest T1: ${sel}`)
              : t("속도 측정을 완료했습니다.", "T1 probe complete.")
          );
        } else {
          showToast(res.data?.message || t("T1 속도 측정 실패", "T1 probe failed"));
        }
      } finally {
        t1RunBtn.disabled = false;
        t1RunBtn.textContent = orig;
      }
    });

    document.getElementById("slArmCatalogRefreshBtn")?.addEventListener("click", () => refreshArmCatalog());
    document.getElementById("slArmAuthMode")?.addEventListener("change", () => {
      const mode = getSelectedAuthMode();
      if (location.pathname.replace(/\/+$/, "") === "/settings/models") {
        const params = new URLSearchParams(location.search);
        if (!mode || mode === "signed_in_user") params.delete("auth");
        else params.set("auth", mode);
        const qs = params.toString();
        history.replaceState({ panelId: "settings-models" }, "", `${location.pathname}${qs ? `?${qs}` : ""}`);
      }
      if (lastCatalogData) refreshArmCatalog();
    });
    document.getElementById("slArmAccountSelect")?.addEventListener("change", () => {
      if (lastCatalogData) refreshArmCatalog();
    });

    const partnerSw = document.getElementById("slProvisionIncludePartners");
    partnerSw?.addEventListener("click", () => {
      const next = partnerSw.getAttribute("aria-checked") !== "true";
      partnerSw.setAttribute("aria-checked", next ? "true" : "false");
    });

    document.getElementById("slProvisionT1AllBtn")?.addEventListener("click", () => requestProvisionPlan("t1_all"));
    document.getElementById("slProvisionT2AllBtn")?.addEventListener("click", () => requestProvisionPlan("t2_all"));
    document.getElementById("slProvisionBothBtn")?.addEventListener("click", () => requestProvisionPlan("both"));

    document.getElementById("slArmCatalogBody")?.addEventListener("click", (ev) => {
      const btn = ev.target?.closest?.("[data-arm-plan-family]");
      if (!btn) return;
      const fam = btn.getAttribute("data-arm-plan-family");
      if (fam) requestProvisionPlan("selected", [fam]);
    });

    document.getElementById("slProvisionPlanCloseBtn")?.addEventListener("click", () => {
      const box = document.getElementById("slProvisionPlanBox");
      if (box) box.hidden = true;
      pendingPlan = null;
    });

    const applyBtn = document.getElementById("slProvisionApplyBtn");
    applyBtn?.addEventListener("click", async () => {
      if (!pendingPlan || !Array.isArray(pendingPlan.specs) || pendingPlan.specs.length === 0) return;
      if (applyBtn.dataset.confirmedStep !== "1") {
        applyBtn.dataset.confirmedStep = "1";
        applyBtn.textContent = t(
          `정말 ${pendingPlan.specs.length}개 Azure 배포를 생성할까요? (다시 클릭해 승인 실행)`,
          `Confirm creating ${pendingPlan.specs.length} Azure deployments? (Click again)`
        );
        return;
      }
      applyBtn.disabled = true;
      applyBtn.dataset.confirmedStep = "0";
      applyBtn.textContent = t("Azure 배포 시작 중...", "Starting Azure provisioning...");
      try {
        const res = await apiJson("/api/v4/settings/models/provision/apply", "POST", {
          auth_mode: pendingPlan.auth_mode || getSelectedAuthMode(),
          subscription_id: pendingPlan.subscription_id,
          account: pendingPlan.account?.name,
          specs: pendingPlan.specs,
          confirmed: true
        });
        if (!res.ok || !res.data?.job) {
          showToast(res.data?.message || t("배포 생성 시작 거부됨", "Provisioning start rejected"));
          return;
        }
        renderProvisionJob(res.data.job);
        startJobPolling(res.data.job.job_id);
        showToast(t(`${pendingPlan.specs.length}개 모델 배포 생성을 시작했습니다.`, `Started provisioning ${pendingPlan.specs.length} deployments.`));
      } finally {
        applyBtn.disabled = false;
        applyBtn.textContent = t("승인 후 Azure 배포 생성 실행", "Approve & Create Deployments");
      }
    });

    document.getElementById("slProvisionJobCancelBtn")?.addEventListener("click", async () => {
      if (!activeJobId) return;
      await apiJson("/api/v4/settings/models/provision/cancel", "POST", { job_id: activeJobId });
      showToast(t("배포 작업 취소를 요청했습니다.", "Requested provisioning job cancellation."));
    });

    window.addEventListener("pagehide", stopJobPolling);
  }

  function initWhenModelsVisible() {
    bindEvents();
    loadT1ProbeStatus();
    // Re-load when user switches to settings-models panel via unified nav
    document.getElementById("slUnifiedNav")?.addEventListener("click", (ev) => {
      const btn = ev.target?.closest?.('[data-sl-nav="settings-models"]');
      if (btn) setTimeout(loadT1ProbeStatus, 150);
    });
  }

  if (document.readyState === "loading") {
    document.addEventListener("DOMContentLoaded", initWhenModelsVisible);
  } else {
    initWhenModelsVisible();
  }
})();
