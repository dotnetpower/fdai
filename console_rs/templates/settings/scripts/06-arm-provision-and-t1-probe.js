// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

(() => {
  "use strict";

  const t = (ko, en) => (window.fdaiV1I18n?.t ? window.fdaiV1I18n.t(ko, en) : ko);

  let lastCatalogData = null;
  let pendingPlan = null;
  let activeJobPollTimer = null;
  let activeJobId = null;
  let lastT1ProbeData = null;
  let t1SortKey = "priority";
  let t1SortDir = "asc";
  let t1ShowAll = false;
  const T1_FOLD = 6;

  function formatPolicyReason(raw) {
    const r = String(raw || "").replace(/^policy:/, "");
    switch (r) {
      case "primary_slo_ok":
        return t("첫 번째 모델이 기준 안에서 응답", "First model within the limit");
      case "hysteresis_hold":
        return t("앞 모델이 안정될 때까지 유지", "Kept until the first model is stable");
      case "hysteresis_recovered":
        return t("첫 번째 모델로 복귀", "Back to the first model");
      case "http_429":
        return t("앞 모델의 호출량 초과", "Too many requests to the previous model");
      case "passive_circuit_open":
        return t("앞 모델의 연속 오류", "Repeated errors of the previous model");
      case "slo_breach":
        return t("앞 모델의 응답이 느림", "The previous model was too slow");
      case "probe_failure":
        return t("앞 모델이 응답하지 않음", "The previous model did not reply");
      case "priority_fallback":
        return t("다음 순서 모델 사용", "Next model in order");
      case "degraded_fallback":
        return t("임시로 사용", "Used for now");
      case "all_candidates_unavailable":
        return t("쓸 수 있는 모델 없음", "No model available");
      default:
        return t("정해진 순서", "Set order");
    }
  }

  function sortT1Candidates(list) {
    const arr = Array.isArray(list) ? list.slice() : [];
    const dir = t1SortDir === "desc" ? -1 : 1;
    arr.sort((a, b) => {
      if (t1SortKey === "priority") {
        const av = a.priority_rank != null ? Number(a.priority_rank) : Number.POSITIVE_INFINITY;
        const bv = b.priority_rank != null ? Number(b.priority_rank) : Number.POSITIVE_INFINITY;
        return (av - bv) * dir;
      }
      if (t1SortKey === "deployment") {
        return String(a.deployment || "").localeCompare(String(b.deployment || "")) * dir;
      }
      if (t1SortKey === "family") {
        return String(a.family || "").localeCompare(String(b.family || "")) * dir;
      }
      if (t1SortKey === "total") {
        const av = a.total_p50_ms != null ? Number(a.total_p50_ms) : Number.POSITIVE_INFINITY;
        const bv = b.total_p50_ms != null ? Number(b.total_p50_ms) : Number.POSITIVE_INFINITY;
        return (av - bv) * dir;
      }
      if (t1SortKey === "samples") {
        return (Number(a.samples || 0) - Number(b.samples || 0)) * dir;
      }
      const av = a.ttft_p50_ms != null ? Number(a.ttft_p50_ms) : Number.POSITIVE_INFINITY;
      const bv = b.ttft_p50_ms != null ? Number(b.ttft_p50_ms) : Number.POSITIVE_INFINITY;
      return (av - bv) * dir;
    });
    return arr;
  }

  // The current model, its pool and the switching rule go to the figures and the detail drawer (00f-people-panels.js).
  function shareT1(payload) {
    const active = window.fdaiSettingsFacts.activeT1Model(payload);
    document.getElementById("slModelsDeploymentCopyBtn")?.setAttribute("data-copy-value", active.deployment || "");
    window.fdaiPeoplePanels.set("t1", payload);
  }

  function formatTzClock(src) {
    const input = src == null ? Date.now() : src;
    if (window.fdaiTimezone && typeof window.fdaiTimezone.format === "function") {
      try {
        const out = window.fdaiTimezone.format(input, { timeOnly: true });
        if (out) return String(out);
      } catch (_e) {
        window.__fdaiReportDiag?.("settings", _e);
      }
    }
    const d = typeof input === "number" ? new Date(input) : new Date(String(input));
    if (Number.isNaN(d.getTime())) return "--:--:--";
    const tzPref = document.documentElement.getAttribute("data-display-tz") || "Asia/Seoul";
    try {
      return new Intl.DateTimeFormat("en-GB", {
        timeZone: tzPref,
        hour: "2-digit",
        minute: "2-digit",
        second: "2-digit",
        hour12: false
      }).format(d);
    } catch (_e) {
      window.__fdaiReportDiag?.("settings", _e);
      return d.toTimeString().slice(0, 8);
    }
  }

  let lastT1MeasuredAt = null;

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
    if (n >= 1000000) return `${(n / 1000000).toFixed(1)}M`;
    return `${Math.round(n / 1000)}K`;
  }

  const tierText = (tier) => (tier === "T1" ? t("빠른 모델", "Fast") : tier === "T2" ? t("심층 모델", "Deep") : String(tier || "-"));
  const JOB_TEXT = { pending: ["기다리는 중", "waiting"], provisioning: ["만드는 중", "creating"], running: ["진행 중", "running"], succeeded: ["완료", "done"], completed: ["완료", "done"], failed: ["실패", "failed"], cancelled: ["취소됨", "cancelled"], interrupted: ["중단됨", "interrupted"], partial_success: ["일부 실패", "partly failed"], completed_with_skips: ["일부만 만듦", "partly created"], skipped: ["만들지 못함", "nothing created"] };
  // Why Azure did not create a model, and what helps.
  const REASON_TEXT = {
    skipped_quota_exceeded: ["남은 할당량이 없습니다. Azure에서 할당량을 늘리거나 다른 모델을 고르세요.", "No quota is left. Ask Azure for more quota, or choose another model."],
    skipped_deprecated: ["Azure에서 지원이 끝나는 모델입니다. 다른 모델을 고르세요.", "Azure is retiring this model. Choose another one."],
    skipped_model_unavailable: ["이 리전이나 구독에서 쓸 수 없는 모델입니다. 다른 모델을 고르세요.", "This model is not available in this region or subscription. Choose another one."],
    skipped_unsupported: ["이 계정에서 지원하지 않는 모델입니다.", "This account does not support the model."],
    skipped_already_exists: ["같은 이름의 배포가 이미 있습니다. '이미 만든 모델 등록'에서 등록하세요.", "A deployment with this name exists. Register it under 'Register a model you already created'."],
    permission_denied: ["모델을 만들 권한이 없습니다. 위의 명령을 Azure 관리자에게 전달하세요.", "The right to create models is missing. Give the command above to an Azure administrator."],
    policy_denied: ["회사의 Azure Policy가 막았습니다. 정책 담당자에게 문의하세요.", "An Azure Policy of your organization blocked it. Ask the person in charge of the policy."],
  };
  const { said, azureNote } = window.fdaiPeoplePanels;
  const jobText = (status) => (JOB_TEXT[status] ? t(...JOB_TEXT[status]) : String(status || "-"));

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
    try {
      const resp = await fetch(url, opts);
      let data = null;
      try {
        data = await resp.json();
      } catch {
        data = null;
      }
      return { ok: resp.ok, status: resp.status, data };
    } catch (_err) {
      return { ok: false, status: 0, data: null };
    }
  }

  // ---- 1. T1 Priority & Periodic Latency Auto-Routing ----
  function renderT1Transitions(list) {
    const details = document.getElementById("slT1TransitionsDetails");
    const summary = document.getElementById("slT1TransitionsSummary");
    const tbody = document.getElementById("slT1TransitionsTbody");
    if (!details || !tbody) return;
    const rows = Array.isArray(list) ? list.slice().reverse().slice(0, 10) : [];
    if (rows.length === 0) {
      details.hidden = true;
      return;
    }
    details.hidden = false;
    if (summary) {
      summary.textContent = t(
        `최근 자동 모델 전환 이력 (${rows.length}건)`,
        `Recent auto-switch history (${rows.length})`
      );
    }
    tbody.textContent = "";
    rows.forEach((trItem) => {
      const tr = document.createElement("tr");
      const tdTime = document.createElement("td");
      tdTime.className = "cell-muted";
      tdTime.textContent = trItem.timestamp_epoch_secs ? formatTzClock(trItem.timestamp_epoch_secs * 1000) : "-";

      const tdFlow = document.createElement("td");
      tdFlow.className = "cell-strong";
      tdFlow.textContent = `${trItem.from_deployment || "-"} → ${trItem.to_deployment || t("없음", "None")}`;

      const tdReason = document.createElement("td");
      tdReason.textContent = formatPolicyReason(trItem.reason);

      const tdLat = document.createElement("td");
      tdLat.className = "cell-num";
      tdLat.textContent = trItem.p50_ms != null ? `${trItem.p50_ms} ms` : "-";

      tr.append(tdTime, tdFlow, tdReason, tdLat);
      tbody.appendChild(tr);
    });
  }

  function moveT1Priority(deployment, delta) {
    const rawList = Array.isArray(lastT1ProbeData?.routing?.candidates)
      ? lastT1ProbeData.routing.candidates.slice()
      : [];
    rawList.sort((a, b) => Number(a.priority_rank || 999) - Number(b.priority_rank || 999));
    const order = rawList.map((c) => c.deployment).filter(Boolean);
    const idx = order.indexOf(deployment);
    const target = idx + delta;
    if (idx < 0 || target < 0 || target >= order.length) return;
    const tmp = order[idx];
    order[idx] = order[target];
    order[target] = tmp;
    saveT1ProbeConfig({ priority_order: order });
  }

  function renderT1ProbeState(payload) {
    const cfg = payload?.config || lastT1ProbeData?.config || null;
    const routing = payload?.routing || null;
    const transitions = Array.isArray(payload?.transitions)
      ? payload.transitions
      : (Array.isArray(routing?.recent_transitions) ? routing.recent_transitions : []);
    const sw = document.getElementById("slT1ProbeEnabledSwitch");
    const ivSel = document.getElementById("slT1ProbeInterval");
    const latSel = document.getElementById("slT1MaxLatencySelect");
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
    if (cfg && latSel && cfg.max_total_p50_ms) {
      const val = String(cfg.max_total_p50_ms);
      if (Array.from(latSel.options).some((o) => o.value === val)) {
        latSel.value = val;
      }
    }

    const active = window.fdaiSettingsFacts.activeT1Model(payload);
    renderT1Transitions(transitions);

    const rawCandidates = Array.isArray(routing?.candidates) ? routing.candidates : [];
    const maxLatMs = Number(cfg?.max_total_p50_ms || 2500);
    const fmtDurShort = (ms) => {
      if (ms == null) return "-";
      const n = Number(ms);
      if (n >= 1000) return `${(n / 1000).toFixed(2)}s`;
      return `${Math.round(n)}ms`;
    };

    if (!tbody) return;
    lastT1ProbeData = Object.assign({}, payload, { config: cfg, routing, transitions });
    shareT1(lastT1ProbeData);
    tbody.textContent = "";
    const candidates = sortT1Candidates(rawCandidates);
    const poolCount = document.getElementById("slT1MetricPool");
    if (poolCount) poolCount.textContent = t(`${candidates.length}개`, String(candidates.length));
    const moreBtn = document.getElementById("slT1MoreBtn");
    if (moreBtn) {
      moreBtn.hidden = candidates.length <= T1_FOLD;
      moreBtn.textContent = t1ShowAll ? t("접기", "Show fewer") : t(`모두 보기 (${candidates.length}개)`, `Show all (${candidates.length})`);
      moreBtn.setAttribute("aria-expanded", String(t1ShowAll));
    }
    if (candidates.length === 0) {
      const tr = document.createElement("tr");
      const td = document.createElement("td");
      td.colSpan = 6;
      td.className = "wb-item-sub";
      td.appendChild(window.FdaiParts.state("empty", {
        title: t("빠른 모델이 없습니다", "There is no fast model"),
        text: t("아래 'Azure에 새 모델 만들기'에서 모델을 만들면 여기에 나옵니다.", "Create one under 'Create new models in Azure' below and it appears here.")
      }));
      tr.appendChild(td);
      tbody.appendChild(tr);
      return;
    }

    const createChevronSvg = (dir) => {
      const svg = document.createElementNS("http://www.w3.org/2000/svg", "svg");
      svg.setAttribute("width", "12");
      svg.setAttribute("height", "12");
      svg.setAttribute("viewBox", "0 0 12 12");
      svg.setAttribute("fill", "none");
      svg.setAttribute("aria-hidden", "true");
      const path = document.createElementNS("http://www.w3.org/2000/svg", "path");
      path.setAttribute("d", dir === "up" ? "M3 7.5L6 4.5L9 7.5" : "M3 4.5L6 7.5L9 4.5");
      path.setAttribute("stroke", "currentColor");
      path.setAttribute("stroke-width", "1.5");
      path.setAttribute("stroke-linecap", "round");
      path.setAttribute("stroke-linejoin", "round");
      svg.appendChild(path);
      return svg;
    };

    const totalCount = rawCandidates.length;
    candidates.slice(0, t1ShowAll ? undefined : T1_FOLD).forEach((c) => {
      const tr = document.createElement("tr");
      const isActive = c.deployment === active.deployment;
      if (isActive) {
        tr.className = "cs-table-row-active";
      }
      const rank = c.priority_rank != null ? Number(c.priority_rank) : null;

      const tdRank = document.createElement("td");
      const stepper = document.createElement("span");
      stepper.className = "cs-rank-stepper";
      const badge = document.createElement("span");
      badge.className = `cs-rank-badge${rank === 1 ? " is-primary" : ""}`;
      badge.textContent = rank != null ? String(rank) : "-";
      const btnGroup = document.createElement("span");
      btnGroup.className = "cs-rank-btns";

      const upBtn = document.createElement("button");
      upBtn.type = "button";
      upBtn.className = "cs-rank-btn";
      upBtn.disabled = !rank || rank <= 1;
      upBtn.setAttribute("data-rank-move", "up");
      upBtn.setAttribute("data-action-risk", "write");
      upBtn.setAttribute("data-no-float-open", "true");
      upBtn.setAttribute("aria-label", t(`${c.deployment} 순서 올리기`, `Move ${c.deployment} up`));
      upBtn.title = upBtn.disabled ? t("이미 맨 위입니다", "Already first") : t("순서 올리기", "Move up");
      upBtn.appendChild(createChevronSvg("up"));
      upBtn.addEventListener("click", (ev) => { ev.stopPropagation(); moveT1Priority(c.deployment, -1); });

      const dnBtn = document.createElement("button");
      dnBtn.type = "button";
      dnBtn.className = "cs-rank-btn";
      dnBtn.disabled = !rank || rank >= totalCount;
      dnBtn.setAttribute("data-rank-move", "down");
      dnBtn.setAttribute("data-action-risk", "write");
      dnBtn.setAttribute("data-no-float-open", "true");
      dnBtn.setAttribute("aria-label", t(`${c.deployment} 순서 내리기`, `Move ${c.deployment} down`));
      dnBtn.title = dnBtn.disabled ? t("이미 맨 아래입니다", "Already last") : t("순서 내리기", "Move down");
      dnBtn.appendChild(createChevronSvg("down"));
      dnBtn.addEventListener("click", (ev) => { ev.stopPropagation(); moveT1Priority(c.deployment, 1); });

      btnGroup.append(upBtn, dnBtn);
      stepper.append(badge, btnGroup);
      tdRank.appendChild(stepper);

      const tdDep = document.createElement("td");
      const modelCell = document.createElement("div");
      modelCell.className = "sl-t1-model-cell";
      const modelHead = document.createElement("div");
      modelHead.className = "sl-t1-model-head";
      const depMain = document.createElement("span");
      depMain.className = "sl-t1-model-name";
      depMain.textContent = c.deployment || "-";
      modelHead.appendChild(depMain);
      if (isActive) {
        const pill = document.createElement("span");
        pill.className = "sl-t1-active-pill";
        pill.textContent = t("사용 중", "In use");
        modelHead.appendChild(pill);
      }
      const depSub = document.createElement("div");
      depSub.className = "sl-t1-model-sub";
      depSub.textContent = [c.publisher, c.family].filter(Boolean).join(" · ") || "-";
      modelCell.append(modelHead, depSub);
      tdDep.appendChild(modelCell);

      const tdTtft = document.createElement("td");
      tdTtft.className = "col-num";
      tdTtft.textContent = c.ttft_p50_ms != null ? fmtDurShort(c.ttft_p50_ms) : "-";

      const tdTot = document.createElement("td");
      tdTot.className = "col-num";
      const meter = document.createElement("span");
      meter.className = "cs-lat-meter";
      const valSpan = document.createElement("span");
      valSpan.className = "cs-lat-val";
      if (c.total_p50_ms != null) {
        valSpan.appendChild(document.createTextNode(fmtDurShort(c.total_p50_ms)));
        if (c.total_p95_ms != null && Math.abs(Number(c.total_p95_ms) - Number(c.total_p50_ms)) >= 50) {
          const p95Sub = document.createElement("span");
          p95Sub.className = "cs-lat-sub";
          p95Sub.textContent = ` / ${fmtDurShort(c.total_p95_ms)}`;
          valSpan.appendChild(p95Sub);
        }
      } else {
        valSpan.textContent = "-";
      }
      const track = document.createElement("span");
      track.className = "cs-lat-track";
      const fill = document.createElement("span");
      const ratio = c.total_p50_ms != null ? Math.min(100, Math.max(6, Math.round((Number(c.total_p50_ms) / maxLatMs) * 100))) : 0;
      const fillTone = c.total_p50_ms == null
        ? " is-muted"
        : Number(c.total_p50_ms) > maxLatMs
          ? " is-over"
          : Number(c.total_p50_ms) > maxLatMs * 0.75
            ? " is-warn"
            : "";
      fill.className = `cs-lat-fill${fillTone}`;
      fill.style.width = `${ratio}%`;
      track.appendChild(fill);
      meter.append(valSpan);
      if (c.total_p50_ms != null) meter.append(track);
      tdTot.appendChild(meter);

      const fmtNum = (n) => (typeof window.fdaiFormatNumber === "function" ? window.fdaiFormatNumber(n) : Number(n || 0).toLocaleString());
      const tdSamples = document.createElement("td");
      tdSamples.className = "col-num";
      tdSamples.textContent = `${fmtNum(c.samples || 0)}/${fmtNum(8)}`;

      const tdStatus = document.createElement("td");
      const state = window.fdaiPeoplePanels.t1State(c, routing);
      const st = window.FdaiParts.badge(state.text, state.tone);
      tdStatus.appendChild(st);

      const depKey = String(c.deployment || `rank-${rank ?? 0}`);
      tr.classList.add("sl-selectable");
      tr.tabIndex = 0;
      tr.setAttribute("data-sl-item-id", `model:t1-probe:${depKey}`);
      tr.setAttribute("data-t1-deployment", depKey);
      tr.append(tdRank, tdDep, tdTtft, tdTot, tdSamples, tdStatus);
      tbody.appendChild(tr);
    });

  }

  // Without an answer the table must not look as if it were still loading, or as if no model existed.
  function failT1(res) {
    window.fdaiPeoplePanels.fail("t1", res);
    const tbody = document.getElementById("slT1LatencyTbody");
    if (!tbody) return;
    const td = document.createElement("td");
    td.colSpan = 6;
    td.appendChild(window.FdaiParts.failure(res, () => loadT1ProbeStatus(true)));
    const tr = document.createElement("tr");
    tr.appendChild(td);
    tbody.replaceChildren(tr);
  }

  let t1ProbeInflight = null;
  let t1ProbeLastAt = 0;
  function isModelsPanelVisible() {
    const pv = document.querySelector('.panel-view[data-panel-id="settings-models"]');
    if (pv && !pv.hidden) return true;
    const path = String(location.pathname || "").replace(/\/+$/, "");
    return path === "/settings/models";
  }
  async function loadT1ProbeStatus(force) {
    const isForced = force === true;
    if (!isForced && !isModelsPanelVisible()) return;
    const now = Date.now();
    const globalLast = Number(window.__fdaiT1ProbeLastAt || 0);
    if (!isForced && (t1ProbeInflight || window.__fdaiT1ProbeInflight)) {
      return t1ProbeInflight || window.__fdaiT1ProbeInflight;
    }
    if (!isForced && (now - Math.max(t1ProbeLastAt, globalLast) < 15000)) return;
    t1ProbeLastAt = now;
    window.__fdaiT1ProbeLastAt = now;
    const req = apiJson("/api/v1/settings/models/t1-probe", "GET")
      .then((res) => {
        t1ProbeLastAt = Date.now();
        window.__fdaiT1ProbeLastAt = t1ProbeLastAt;
        if (res.ok && res.data) renderT1ProbeState(res.data);
        else if (!lastT1ProbeData) failT1(res);
      })
      .finally(() => {
        t1ProbeInflight = null;
        window.__fdaiT1ProbeInflight = null;
      });
    t1ProbeInflight = req;
    window.__fdaiT1ProbeInflight = req;
    return req;
  }

  async function saveT1ProbeConfig(patch) {
    const res = await apiJson("/api/v1/settings/models/t1-probe", "PATCH", patch);
    if (res.ok && res.data) {
      if (res.data.routing) {
        renderT1ProbeState(res.data);
      } else {
        const sw = document.getElementById("slT1ProbeEnabledSwitch");
        if (sw && res.data.config) {
          sw.setAttribute("aria-checked", res.data.config.enabled ? "true" : "false");
        }
      }
      if (patch.priority_order) {
        showToast(t("모델 순서를 저장했습니다.", "Saved the model order."));
      } else if (patch.max_total_p50_ms) {
        showToast(
          t(
            `응답이 ${(patch.max_total_p50_ms / 1000).toFixed(1)}초를 넘으면 다음 모델로 바꿉니다.`,
            `Switches to the next model after ${(patch.max_total_p50_ms / 1000).toFixed(1)} s.`
          )
        );
      } else {
        showToast(
          res.data.config?.enabled
            ? t(`정기 속도 측정을 켰습니다 (${Math.round(res.data.config.interval_seconds / 60)}분마다).`, `Regular speed check is on (every ${Math.round(res.data.config.interval_seconds / 60)} min).`)
            : t("정기 속도 측정을 껐습니다.", "Regular speed check is off.")
        );
      }
    } else {
      showToast(res.data?.message || t("설정을 저장하지 못했습니다.", "Could not save the setting."));
      if (lastT1ProbeData) renderT1ProbeState(lastT1ProbeData); // back to the saved values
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
          t(`연결됨${who}`, `Connected${who}`)
        );
      } else {
        setStatusChip(badge, "tone-alert", t("Azure 권한을 확인하지 못함", "Azure access not confirmed"));
      }
    }
    const note = data?.notice || (data?.error ? data : null);
    azureNote("slCreateNote", note);
    if (preSummary && pf?.subscription_name) {
      preSummary.textContent = t(
        `'${pf.subscription_name}' 구독에서 조회했습니다.`,
        `Read from the subscription '${pf.subscription_name}'.`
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
        opt.textContent = t("쓸 수 있는 Azure AI 계정 없음", "No Azure AI account found");
        accSelect.appendChild(opt);
      } else {
        accounts.forEach((a) => {
          const opt = document.createElement("option");
          opt.value = a.name;
          const kindTag = a.supports_partner_models ? t("모든 공급사", "all providers") : t("OpenAI만", "OpenAI only");
          opt.textContent = `${a.name} (${a.location} · ${kindTag})`;
          if (a.name === prevVal) opt.selected = true;
          accSelect.appendChild(opt);
        });
      }
    }

    if (partnerHint && selectedAcc) {
      partnerHint.textContent = selectedAcc.supports_partner_models
        ? t("이 계정은 다른 회사 모델도 만들 수 있습니다.", "This account can also host models of other providers.")
        : t("이 계정은 OpenAI 모델만 만들 수 있습니다.", "This account can host OpenAI models only.");
    }

    const s = data?.summary || {};
    if (sumEl) {
      sumEl.textContent = t(
        `빠른 모델 ${s.t1_deployed || 0}개 사용 중, ${s.t1_provisionable || 0}개 더 만들 수 있음 · 심층 모델 ${s.t2_deployed || 0}개 사용 중, ${s.t2_provisionable || 0}개 더 만들 수 있음`,
        `Fast models: ${s.t1_deployed || 0} deployed, ${s.t1_provisionable || 0} more can be created · Deep models: ${s.t2_deployed || 0} deployed, ${s.t2_provisionable || 0} more can be created`
      );
    }

    const catalog = Array.isArray(data?.catalog) ? data.catalog : [];
    if (detTitle) {
      detTitle.textContent = t(
        `이 리전에서 쓸 수 있는 모델 ${catalog.length}개 (${selectedAcc?.location || "-"})`,
        `${catalog.length} models available in this region (${selectedAcc?.location || "-"})`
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
      td.textContent = t("조회된 모델이 없습니다.", "No models were found.");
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
      tdTier.textContent = tierText(m.tier);

      const tdVer = document.createElement("td");
      tdVer.className = "cell-muted";
      tdVer.textContent = m.version || "-";

      const tdQuota = document.createElement("td");
      tdQuota.className = "cell-num";
      tdQuota.textContent = `${m.recommended_sku || "-"} · ${m.status === "quota-unknown" ? t("확인 못 함", "not known") : fmtTpm(m.available_tpm)}`;

      const tdSt = document.createElement("td");
      const chip = document.createElement("span");
      const dot = document.createElement("span");
      dot.className = "cs-dot";
      if (m.status === "deployed") {
        chip.className = "cs-status-inline tone-live";
        chip.append(dot, document.createTextNode(t(`배포됨 (${(m.deployments || []).join(", ")})`, `Deployed (${(m.deployments || []).join(", ")})`)));
      } else if (m.status === "provisionable") {
        chip.className = "cs-status-inline tone-human";
        chip.append(dot, document.createTextNode(t("만들 수 있음", "Can be created")));
      } else if (m.status === "quota-unknown") {
        chip.className = "cs-status-inline tone-human";
        chip.append(dot, document.createTextNode(t("만들어 볼 수 있음", "Can be tried")));
      } else if (m.status === "inference-expiring") {
        chip.className = "cs-status-inline tone-neutral";
        chip.append(dot, document.createTextNode(t("곧 지원 종료", "Support ends soon")));
      } else if (m.status === "account-kind-mismatch") {
        chip.className = "cs-status-inline tone-neutral";
        chip.append(dot, document.createTextNode(t("다른 계정 필요", "Needs another account")));
      } else {
        chip.className = "cs-status-inline tone-neutral";
        chip.append(dot, document.createTextNode(t("할당량 부족", "Not enough quota")));
      }
      tdSt.appendChild(chip);

      const tdAct = document.createElement("td");
      if (m.provisionable) {
        const btn = document.createElement("button");
        btn.type = "button";
        btn.className = "cs-btn cs-btn-sm";
        btn.textContent = t("계획", "Plan");
        btn.setAttribute("data-arm-plan-family", `${m.publisher}:${m.family}`);
        btn.setAttribute("data-action-surface", "modal");
        tdAct.appendChild(btn);
      } else {
        tdAct.className = "cell-muted";
        tdAct.textContent = "-";
      }

      tr.append(tdModel, tdTier, tdVer, tdQuota, tdSt, tdAct);
      tbody.appendChild(tr);
    });
  }

  async function refreshArmCatalog() {
    const btn = document.getElementById("slArmCatalogRefreshBtn");
    const orig = btn?.textContent || "";
    if (btn) {
      btn.disabled = true;
      btn.textContent = t("조회하는 중", "Looking up");
    }
    try {
      const qs = new URLSearchParams({ auth_mode: getSelectedAuthMode() });
      const acc = getSelectedAccountName();
      if (acc) qs.set("account", acc);
      const res = await apiJson(`/api/v1/settings/models/arm-catalog?${qs.toString()}`, "GET");
      if (res.ok && res.data) {
        renderArmCatalog(res.data);
      } else {
        azureNote("slCreateNote", { message_ko: "모델 목록을 불러오지 못했습니다. 다시 조회하세요.", message_en: "The model list could not be loaded. Look it up again.", ...res.data });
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
        `만들 모델 ${s.total_count || 0}개 (빠른 모델 ${s.t1_count || 0}, 심층 모델 ${s.t2_count || 0})`,
        `${s.total_count || 0} models to create (${s.t1_count || 0} fast, ${s.t2_count || 0} deep)`
      );
    }
    if (metaEl) {
      metaEl.textContent = t(
        `계정 ${plan.account?.name || "-"} (${plan.account?.location || "-"}) · 분당 토큰 합계 ${fmtTpm(s.total_capacity_tpm || 0)}`,
        `Account ${plan.account?.name || "-"} (${plan.account?.location || "-"}) · ${fmtTpm(s.total_capacity_tpm || 0)} tokens per minute in total`
      );
    }
    if (warnEl) {
      const ws = Array.isArray(plan.warnings) ? plan.warnings : [];
      warnEl.textContent = ws.map((w) => t(w.ko, w.en)).join(" ");
      warnEl.hidden = ws.length === 0;
    }

    tbody.textContent = "";
    const specs = Array.isArray(plan.specs) ? plan.specs : [];
    if (applyBtn) {
      applyBtn.disabled = specs.length === 0;
      applyBtn.dataset.confirmedStep = "0";
      applyBtn.textContent = t("승인하고 만들기", "Approve and create");
    }
    if (specs.length === 0) {
      const tr = document.createElement("tr");
      const td = document.createElement("td");
      td.colSpan = 5;
      td.className = "wb-item-sub";
      td.textContent = t("더 만들 수 있는 모델이 없습니다.", "No more models can be created.");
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
      c2.textContent = `${sp.publisher} · ${sp.family}${""}`;
      const c3 = document.createElement("td");
      c3.className = "cell-muted";
      c3.textContent = tierText(sp.tier);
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
    azureNote("slCreateNote", null);
    const res = await apiJson("/api/v1/settings/models/provision/plan", "POST", {
      auth_mode: getSelectedAuthMode(),
      account: getSelectedAccountName() || undefined,
      tier_scope: tierScope,
      include_partners: getIncludePartners(),
      selected_families: selectedFamilies || undefined
    });
    if (!res.ok || !res.data) {
      azureNote("slCreateNote", { message_ko: "계획을 만들지 못했습니다. 다시 시도하세요.", message_en: "Could not build the plan. Try again.", ...res.data });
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
        `모델 만들기 · ${jobText(job.status)}`,
        `Creating models · ${jobText(job.status)}`
      );
    }
    if (metaEl) {
      metaEl.textContent = [
        t(`전체 ${job.total_count || 0}개 중 ${job.succeeded_count || 0}개 만듦`, `${job.succeeded_count || 0} of ${job.total_count || 0} created`),
        job.chat_model ? t(`채팅에 ${job.chat_model} 모델을 연결했습니다`, `Chat now uses ${job.chat_model}`) : "",
      ].filter(Boolean).join(" · ");
    }
    azureNote("slProvisionJobNote", job.grant_command ? {
      message_ko: "이 콘솔에는 모델을 만들 권한이 없습니다. Azure 관리자가 아래 명령을 한 번 실행하고 몇 분 뒤 다시 만드세요.",
      message_en: "This Console may not create models. An Azure administrator runs the command below once. Create the model again a few minutes later.",
      grant_command: job.grant_command
    } : job.status === "interrupted" ? {
      message_ko: "작업하던 콘솔이 멈춰 결과를 알 수 없습니다. '이미 만든 모델 등록'에서 만들어졌는지 확인한 뒤 다시 만드세요.",
      message_en: "The Console that did this stopped, so the result is unknown. Check under 'Register a model you already created' before you create it again."
    } : null);

    tbody.textContent = "";
    (job.items || []).forEach((it) => {
      const tr = document.createElement("tr");
      const c1 = document.createElement("td");
      c1.className = "cell-strong";
      c1.textContent = it.deployment_name;
      const c2 = document.createElement("td");
      c2.textContent = `${it.publisher} · ${tierText(it.tier)}`;
      const c3 = document.createElement("td");
      c3.className = "cell-muted";
      c3.textContent = jobText(it.status);
      const c4 = document.createElement("td");
      c4.className = "cell-num";
      c4.textContent =
        it.probe_ok === true
          ? t(`응답함 (${it.probe_total_ms ?? "-"}ms)`, `Replied (${it.probe_total_ms ?? "-"} ms)`)
          : it.probe_ok === false
            ? t("준비 중", "Starting up")
            : "-";
      const c5 = document.createElement("td");
      c5.className = "wb-item-sub";
      c5.textContent = REASON_TEXT[it.reason_code] ? t(...REASON_TEXT[it.reason_code])
        : it.status === "succeeded" ? t("만들었습니다", "Created") : it.status === "failed" ? it.message || "" : "";
      if (it.reason_code) c5.title = it.message || "";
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
      const res = await apiJson("/api/v1/settings/models/provision/jobs", "GET");
      if (!res.ok || !Array.isArray(res.data?.jobs)) return;
      const found = res.data.jobs.find((j) => j.job_id === jobId) || res.data.jobs[0];
      if (!found) return;
      renderProvisionJob(found);
      if (found.status !== "running") {
        stopJobPolling();
        showToast(t(`모델 만들기 · ${jobText(found.status)}`, `Creating models · ${jobText(found.status)}`));
        window.fdaiReloadModels?.();
        refreshArmCatalog();
        loadT1ProbeStatus();
      }
    }, 3000);
  }

  function bindEvents() {
    const t1Sw = document.getElementById("slT1ProbeEnabledSwitch");
    const t1Iv = document.getElementById("slT1ProbeInterval");
    const t1LatSel = document.getElementById("slT1MaxLatencySelect");
    const t1RunBtn = document.getElementById("slT1ProbeRunNowBtn");

    t1LatSel?.addEventListener("change", () => {
      saveT1ProbeConfig({
        max_total_p50_ms: Number(t1LatSel.value || 2500)
      });
    });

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
      const orig = t1RunBtn.textContent || "";
      const fb = document.getElementById("slT1ProbeFeedback");
      const t1Table = document.getElementById("slT1LatencyTable");
      const t1Group = t1Table?.closest(".fp-card");
      t1RunBtn.disabled = true;
      t1RunBtn.textContent = t("재는 중", "Measuring");
      if (t1Table) t1Table.setAttribute("aria-busy", "true");
      if (t1Group) t1Group.setAttribute("aria-busy", "true");
      if (fb) fb.textContent = t("모든 빠른 모델의 응답 속도를 재고 있습니다. 1분 정도 걸릴 수 있습니다.", "Measuring every fast model. This can take about a minute.");
      try {
        const res = await apiJson("/api/v1/settings/models/t1-probe/run", "POST", {
          auth_mode: getSelectedAuthMode()
        });
        if (res.ok && res.data?.routing) {
          lastT1MeasuredAt = Date.now();
          renderT1ProbeState({ routing: res.data.routing });
          const sel = res.data.routing.selected_deployment;
          const clock = formatTzClock(lastT1MeasuredAt);
          if (fb) {
            fb.textContent = sel
              ? t(`${clock}에 측정했습니다. 선택된 모델: ${sel}`, `Measured at ${clock}. Selected model: ${sel}`)
              : t(`${clock}에 측정했습니다.`, `Measured at ${clock}.`);
          }
          showToast(
            sel
              ? t(`속도를 다시 쟀습니다. 선택된 모델: ${sel}`, `Speed measured. Selected model: ${sel}`)
              : t("속도를 다시 쟀습니다.", "Speed measured.")
          );
        } else {
          if (fb) fb.textContent = res.data?.message || t("속도를 재지 못했습니다.", "Could not measure the speed.");
          showToast(res.data?.message || t("속도를 재지 못했습니다.", "Could not measure the speed."));
        }
      } finally {
        t1RunBtn.disabled = false;
        t1RunBtn.textContent = orig;
        if (t1Table) t1Table.setAttribute("aria-busy", "false");
        if (t1Group) t1Group.setAttribute("aria-busy", "false");
      }
    });

    document.getElementById("slT1MoreBtn")?.addEventListener("click", () => {
      t1ShowAll = !t1ShowAll;
      if (lastT1ProbeData) renderT1ProbeState(lastT1ProbeData);
    });
    ["fdai:locale-change", "fdai:i18n-ready", "fdai:timezone-change"].forEach((name) => window.addEventListener(name, () => {
      if (lastT1ProbeData) renderT1ProbeState(lastT1ProbeData);
      if (lastCatalogData) renderArmCatalog(lastCatalogData);
    }));

    document.querySelectorAll("#slT1LatencyTable th[data-t1-sort]").forEach((th) => {
      const btn = th.querySelector(".sl-sort-btn") || th;
      btn.addEventListener("click", () => {
        const key = th.getAttribute("data-t1-sort") || "ttft";
        if (t1SortKey === key) {
          t1SortDir = t1SortDir === "asc" ? "desc" : "asc";
        } else {
          t1SortKey = key;
          t1SortDir = "asc";
        }
        document.querySelectorAll("#slT1LatencyTable th[data-t1-sort]").forEach((h) => {
          const isCur = h.getAttribute("data-t1-sort") === t1SortKey;
          h.setAttribute("aria-sort", isCur ? (t1SortDir === "asc" ? "ascending" : "descending") : "none");
        });
        if (lastT1ProbeData) {
          renderT1ProbeState(lastT1ProbeData);
        }
      });
    });

    document.getElementById("slT1ExportCsvBtn")?.addEventListener("click", () => {
      const table = document.getElementById("slT1LatencyTable");
      if (typeof window.fdaiExportTableCsv === "function" && table) {
        const folded = !t1ShowAll && Boolean(lastT1ProbeData);
        if (folded) { t1ShowAll = true; renderT1ProbeState(lastT1ProbeData); } // the file holds every model, not only the rows shown
        window.fdaiExportTableCsv(table, "fdai-t1-latency.csv");
        if (folded) { t1ShowAll = false; renderT1ProbeState(lastT1ProbeData); }
        showToast(t("속도 표를 CSV로 저장했습니다.", "Saved the speed table as CSV."));
        return;
      }
      if (!table) return;
      const escapeCell = (raw) => {
        let s = String(raw ?? "").replace(/\r?\n/g, " ").trim();
        if (/^[=+\-@\t\r]/.test(s)) s = `'${s}`;
        return /[",]/.test(s) ? `"${s.replace(/"/g, '""')}"` : s;
      };
      const lines = Array.from(table.querySelectorAll("tr")).map((tr) =>
        Array.from(tr.children).map((cell) => escapeCell(cell.textContent || "")).join(",")
      );
      const blob = new Blob([`\uFEFF${lines.join("\r\n")}`], { type: "text/csv;charset=utf-8;" });
      const url = URL.createObjectURL(blob);
      const a = document.createElement("a");
      a.href = url;
      a.download = "fdai-t1-latency.csv";
      a.style.display = "none";
      document.body.appendChild(a);
      a.click();
      window.setTimeout(() => { URL.revokeObjectURL(url); a.remove(); }, 1000);
      showToast(t("속도 표를 CSV로 저장했습니다.", "Saved the speed table as CSV."));
    });

    document.getElementById("slT1ExportJsonlBtn")?.addEventListener("click", () => {
      const candidates = Array.isArray(lastT1ProbeData?.routing?.candidates)
        ? sortT1Candidates(lastT1ProbeData.routing.candidates)
        : [];
      if (!candidates.length) {
        showToast(t("저장할 속도 기록이 없습니다.", "No speed records to save."));
        return;
      }
      if (typeof window.fdaiExportJsonl === "function") {
        window.fdaiExportJsonl("fdai-t1-latency.jsonl", candidates);
        showToast(t("속도 표를 JSONL로 저장했습니다.", "Saved the speed table as JSONL."));
        return;
      }
      const lines = candidates.map((item) => JSON.stringify(item)).join("\n");
      const blob = new Blob([lines], { type: "application/x-ndjson;charset=utf-8;" });
      const url = URL.createObjectURL(blob);
      const a = document.createElement("a");
      a.href = url;
      a.download = "fdai-t1-latency.jsonl";
      a.style.display = "none";
      document.body.appendChild(a);
      a.click();
      window.setTimeout(() => { URL.revokeObjectURL(url); a.remove(); }, 1000);
      showToast(t("속도 표를 JSONL로 저장했습니다.", "Saved the speed table as JSONL."));
    });

    // W7-102: Add slow/unhealthy T1 model inspection items to runbook checklist
    document.getElementById("slT1AddChecklistBtn")?.addEventListener("click", () => {
      const candidates = Array.isArray(lastT1ProbeData?.routing?.candidates)
        ? lastT1ProbeData.routing.candidates
        : [];
      const slowOrBad = candidates.filter((c) => c.status === "unhealthy" || (c.ttft_p50_ms != null && Number(c.ttft_p50_ms) > 1000));
      const targets = slowOrBad.length ? slowOrBad : [{ deployment: t("빠른 모델 전체", "all fast models"), ttft_p50_ms: null, status: "check" }];
      let added = 0;
      targets.forEach((c) => {
        const title = c.status === "unhealthy"
          ? t(`AI 모델 오류 확인: ${c.deployment || "-"}`, `Check the failing AI model: ${c.deployment || "-"}`)
          : t(`AI 모델 응답 속도 확인: ${c.deployment || "-"}`, `Check the speed of the AI model: ${c.deployment || "-"}`);
        if (window.fdaiRunbookChecklist && typeof window.fdaiRunbookChecklist.add === "function") {
          window.fdaiRunbookChecklist.add({ domain: "settings-models", title });
        }
        added += 1;
      });
      showToast(t(`점검 목록에 ${added}건을 추가했습니다.`, `Added ${added} item(s) to the checklist.`));
    });

    ["slNarratorSelect", "slT2Primary", "slT2Secondary"].forEach((id) => document.getElementById(id)?.addEventListener("change", () => window.fdaiPeoplePanels.redraw("settings-models")));
    window.addEventListener("fdai:timezone-change", () => {
      if (lastT1MeasuredAt) {
        const fb = document.getElementById("slT1ProbeFeedback");
        const sel = lastT1ProbeData?.routing?.selected_deployment;
        const clock = formatTzClock(lastT1MeasuredAt);
        if (fb && sel) {
          fb.textContent = t(`${clock}에 측정했습니다. 선택된 모델: ${sel}`, `Measured at ${clock}. Selected model: ${sel}`);
        }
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

    document.getElementById("slProvisionChatBtn")?.addEventListener("click", () => requestProvisionPlan("chat_one"));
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
          `한 번 더 누르면 모델 ${pendingPlan.specs.length}개를 만듭니다`,
          `Press again to create ${pendingPlan.specs.length} models`
        );
        return;
      }
      applyBtn.disabled = true;
      applyBtn.dataset.confirmedStep = "0";
      applyBtn.textContent = t("시작하는 중", "Starting");
      try {
        const res = await apiJson("/api/v1/settings/models/provision/apply", "POST", {
          auth_mode: pendingPlan.auth_mode || getSelectedAuthMode(),
          subscription_id: pendingPlan.subscription_id,
          account: pendingPlan.account?.name,
          specs: pendingPlan.specs,
          confirmed: true
        });
        if (!res.ok || !res.data?.job) {
          azureNote("slCreateNote", { message_ko: "모델 만들기를 시작하지 못했습니다. 다시 시도하세요.", message_en: "Could not start creating the models. Try again.", ...res.data });
          return;
        }
        renderProvisionJob(res.data.job);
        startJobPolling(res.data.job.job_id);
        showToast(t(`모델 ${pendingPlan.specs.length}개를 만들기 시작했습니다.`, `Started creating ${pendingPlan.specs.length} models.`));
      } finally {
        applyBtn.disabled = false;
        applyBtn.textContent = t("승인하고 만들기", "Approve and create");
      }
    });

    document.getElementById("slProvisionJobCancelBtn")?.addEventListener("click", async () => {
      if (!activeJobId) return;
      await apiJson("/api/v1/settings/models/provision/cancel", "POST", { job_id: activeJobId });
      showToast(t("취소를 요청했습니다.", "Asked to cancel."));
    });

    window.addEventListener("pagehide", stopJobPolling);
  }

  function initWhenModelsVisible() {
    if (window.__fdaiT1ProbeInitDone) return;
    window.__fdaiT1ProbeInitDone = true;
    bindEvents();
    if (isModelsPanelVisible()) {
      loadT1ProbeStatus(false);
    }
    // Re-load when user switches to settings-models panel via unified nav
    document.getElementById("slUnifiedNav")?.addEventListener("click", (ev) => {
      const btn = ev.target?.closest?.('[data-sl-nav="settings-models"]');
      if (btn) setTimeout(() => loadT1ProbeStatus(false), 150);
    });
  }

  if (document.readyState === "loading") {
    document.addEventListener("DOMContentLoaded", initWhenModelsVisible);
  } else {
    initWhenModelsVisible();
  }
})();
