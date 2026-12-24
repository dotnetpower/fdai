(() => {
  "use strict";

  const t = (ko, en) => (window.fdaiV1I18n?.t ? window.fdaiV1I18n.t(ko, en) : ko);
  const isLive = () => {
    const mode = document.body?.getAttribute("data-console-mode") || window.fdaiConsoleMode || "live";
    return String(mode).toLowerCase() !== "sample";
  };

  let lastCatalogData = null;
  let pendingPlan = null;
  let activeJobPollTimer = null;
  let activeJobId = null;
  let lastT1ProbeData = null;
  let t1SortKey = "priority";
  let t1SortDir = "asc";

  function formatPolicyReason(raw) {
    const r = String(raw || "").replace(/^policy:/, "");
    switch (r) {
      case "primary_slo_ok":
        return t("1순위 고정 (기준 충족)", "Primary pinned (within SLO)");
      case "hysteresis_hold":
        return t("대체 유지 (안정화 대기)", "Fallback held (stabilizing)");
      case "hysteresis_recovered":
        return t("1순위 복귀", "Recovered to primary");
      case "http_429":
        return t("자동 전환 (호출량 제한 429)", "Auto-switched (HTTP 429)");
      case "passive_circuit_open":
        return t("자동 전환 (연속 오류 차단)", "Auto-switched (circuit open)");
      case "slo_breach":
        return t("자동 전환 (응답시간 초과)", "Auto-switched (latency exceeded)");
      case "probe_failure":
        return t("자동 전환 (응답 점검 실패)", "Auto-switched (probe failed)");
      case "priority_fallback":
        return t("다음 순위 대체 활성", "Next priority active");
      case "degraded_fallback":
        return t("임시 대체 활성", "Degraded fallback");
      case "all_candidates_unavailable":
        return t("사용 가능 모델 없음", "No candidate available");
      default:
        return t("기준 우선순위 활성", "Priority active");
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

  function boundT1Reason(active, routing) {
    if (!active.isProbePick) {
      return t("서버 설정으로 지정됨 (속도 점검의 선택과 다름)", "Set in the server configuration (differs from the speed check's pick)");
    }
    return active.measured
      ? formatPolicyReason(routing?.selection_reason)
      : t("우선순위로 선택됨 · 속도 미측정", "Picked by priority · Speed not measured");
  }

  function syncModelsRoutingChips(payload) {
    const chipT0 = document.getElementById("slModelsChipT0");
    const chipT1 = document.getElementById("slModelsChipT1");
    const chipT2 = document.getElementById("slModelsChipT2");
    if (chipT0) {
      const detOn = document.getElementById("slDeterministicFirstSwitch")?.getAttribute("aria-checked") !== "false";
      chipT0.className = `cs-badge ${detOn ? "tone-live" : "tone-sre"}`;
      chipT0.replaceChildren(
        Object.assign(document.createElement("span"), { className: "cs-dot" }),
        document.createTextNode(detOn ? t("T0 규칙 우선 활성", "T0 Deterministic Active") : t("T0 규칙 우선 해제", "T0 Deterministic Off"))
      );
    }
    const activeT1 = window.fdaiSettingsFacts.activeT1Model(payload).deployment;
    document.getElementById("slModelsDeploymentCopyBtn")?.setAttribute("data-copy-value", activeT1 || "");
    if (chipT1) {
      const sel = activeT1 || document.getElementById("slNarratorSelect")?.value || "auto";
      chipT1.className = `cs-badge ${activeT1 ? "tone-live" : "tone-neutral"}`;
      chipT1.replaceChildren(
        Object.assign(document.createElement("span"), { className: "cs-dot" }),
        document.createTextNode(sel === "auto" ? t("T1 자동 선택", "T1 Auto-Pick") : `T1 ${sel}`)
      );
    }
    if (chipT2) {
      const p1 = String(document.getElementById("slT2Primary")?.value || "").split(":")[0];
      const p2 = String(document.getElementById("slT2Secondary")?.value || "").split(":")[0];
      const separated = Boolean(p1 && p2 && p1 !== p2);
      chipT2.className = `cs-badge ${separated ? "tone-human" : "tone-sec"}`;
      chipT2.replaceChildren(
        Object.assign(document.createElement("span"), { className: "cs-dot" }),
        document.createTextNode(separated ? t(`T2 교차검증 (${p1} ≠ ${p2})`, `T2 Cross-Verify (${p1} ≠ ${p2})`) : t("T2 공급자 분리 필요", "T2 Provider Split Needed"))
      );
    }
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
    if (cfg && latSel && cfg.max_total_p50_ms) {
      const val = String(cfg.max_total_p50_ms);
      if (Array.from(latSel.options).some((o) => o.value === val)) {
        latSel.value = val;
      }
    }

    const active = window.fdaiSettingsFacts.activeT1Model(payload);
    const activeP50 = active.candidate?.total_p50_ms ?? null;
    const activeTtft = active.candidate?.ttft_p50_ms ?? null;
    if (active.deployment) {
      const p50Txt = activeP50 != null ? ` (${activeP50}ms)` : "";
      const reasonLabel = boundT1Reason(active, routing);
      setStatusChip(
        chip,
        active.measured ? "tone-live" : "tone-neutral",
        t(
          `활성: ${active.deployment}${p50Txt}`,
          `Active: ${active.deployment}${p50Txt}`
        )
      );
      if (summaryEl) {
        const ttftTxt = activeTtft != null ? ` · TTFT p50 ${activeTtft}ms` : "";
        summaryEl.textContent = t(
          `현재 활성 T1 모델: ${active.deployment}${p50Txt}${ttftTxt} · ${reasonLabel} · 배포된 후보 ${(routing?.candidates || []).length}개`,
          `Active T1 model: ${active.deployment}${p50Txt}${ttftTxt} · ${reasonLabel} · ${(routing?.candidates || []).length} deployed candidates`
        );
      }
    } else if (chip) {
      const candCnt = Number(payload?.candidate_count || (routing?.candidates || []).length || 0);
      setStatusChip(
        chip,
        routing?.selection_reason === "policy:all_candidates_unavailable" ? "tone-alert" : "tone-neutral",
        routing?.selection_reason === "policy:all_candidates_unavailable"
          ? t("사용 가능 모델 없음", "No model available")
          : candCnt > 0
            ? t(`후보 ${candCnt}개 · 측정 대기`, `${candCnt} candidates · Unmeasured`)
            : t("자동 선택: 미측정", "Auto-pick: Unmeasured")
      );
    }

    renderT1Transitions(transitions);

    const rawCandidates = Array.isArray(routing?.candidates) ? routing.candidates : [];
    const maxLatMs = Number(cfg?.max_total_p50_ms || 2500);
    const fmtDurShort = (ms) => {
      if (ms == null) return "-";
      const n = Number(ms);
      if (n >= 1000) return `${(n / 1000).toFixed(2)}s`;
      return `${Math.round(n)}ms`;
    };

    // Update refined 3-column metric strip
    const mActiveModel = document.getElementById("slT1MetricActiveModel");
    const mActiveReason = document.getElementById("slT1MetricActiveReason");
    const mLatency = document.getElementById("slT1MetricLatency");
    const mTtft = document.getElementById("slT1MetricTtft");
    const mPool = document.getElementById("slT1MetricPool");
    if (mActiveModel) {
      mActiveModel.textContent = active.deployment || t("미측정", "Unmeasured");
    }
    if (mActiveReason) {
      mActiveReason.textContent = active.deployment
        ? boundT1Reason(active, routing)
        : t("측정 대기", "Awaiting probe");
    }
    if (mLatency) {
      const selDur = activeP50 != null ? fmtDurShort(activeP50) : "-";
      mLatency.textContent = `${selDur} / ${(maxLatMs / 1000).toFixed(1)}s`;
    }
    if (mTtft) {
      if (activeTtft != null && activeP50 != null) {
        const headroom = Math.max(0, Math.round((1 - Number(activeP50) / maxLatMs) * 100));
        mTtft.textContent = t(
          `TTFT ${fmtDurShort(activeTtft)} · 기준 여유 ${headroom}%`,
          `TTFT ${fmtDurShort(activeTtft)} · ${headroom}% headroom`
        );
      } else {
        mTtft.textContent = t("TTFT 측정 대기", "TTFT unmeasured");
      }
    }
    if (mPool) {
      const pool = window.fdaiSettingsFacts.t1PoolCounts(rawCandidates);
      const waitKo = pool.unmeasured > 0 ? ` · 미측정 ${pool.unmeasured}` : "";
      const waitEn = pool.unmeasured > 0 ? ` · ${pool.unmeasured} unmeasured` : "";
      mPool.textContent = pool.total > 0
        ? t(`${pool.healthy} / ${pool.total} 정상${waitKo}`, `${pool.healthy} / ${pool.total} healthy${waitEn}`)
        : t("0개", "0");
    }

    if (!tbody) return;
    lastT1ProbeData = Object.assign({}, payload, { config: cfg, routing, transitions });
    syncModelsRoutingChips(lastT1ProbeData);
    tbody.textContent = "";
    const candidates = sortT1Candidates(rawCandidates);
    const fb = document.getElementById("slT1ProbeFeedback");
    if (fb) {
      if (candidates.length === 0) {
        fb.textContent = t("배포된 T1 경량 모델이 없습니다. 아래에서 경량 모델을 배포한 뒤 확인하세요.", "No deployed T1 lightweight models found.");
      } else {
        const sortNamesKo = { priority: "우선순위 순", deployment: "배포명 순", ttft: "TTFT 순", total: "총 지연 순", samples: "표본 순" };
        const sortNamesEn = { priority: "by priority", deployment: "by name", ttft: "by TTFT", total: "by total latency", samples: "by samples" };
        fb.textContent = t(
          `배포된 T1 모델 ${candidates.length}개 · ${sortNamesKo[t1SortKey] || "우선순위 순"}`,
          `${candidates.length} deployed T1 models · ${sortNamesEn[t1SortKey] || "by priority"}`
        );
      }
    }
    if (candidates.length === 0) {
      const fastChip = document.getElementById("slT1FastestChip");
      if (fastChip) fastChip.hidden = true;
      const tr = document.createElement("tr");
      const td = document.createElement("td");
      td.colSpan = 6;
      td.className = "wb-item-sub";
      td.textContent = t(
        "배포된 T1 경량 모델이 없습니다. 아래 카탈로그에서 경량 모델을 배포한 뒤 '지금 속도 점검'을 실행하세요.",
        "No deployed T1 lightweight models yet. Provision lightweight models below and run a speed check."
      );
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
    candidates.forEach((c) => {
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
      upBtn.setAttribute("aria-label", t(`${c.deployment} 우선순위 올리기`, `Move ${c.deployment} up`));
      upBtn.title = upBtn.disabled ? t("이미 최상위(1순위)입니다", "Already top priority (rank 1)") : t("우선순위 올리기", "Move up");
      upBtn.appendChild(createChevronSvg("up"));
      upBtn.addEventListener("click", (ev) => { ev.stopPropagation(); moveT1Priority(c.deployment, -1); });

      const dnBtn = document.createElement("button");
      dnBtn.type = "button";
      dnBtn.className = "cs-rank-btn";
      dnBtn.disabled = !rank || rank >= totalCount;
      dnBtn.setAttribute("data-rank-move", "down");
      dnBtn.setAttribute("data-action-risk", "write");
      dnBtn.setAttribute("data-no-float-open", "true");
      dnBtn.setAttribute("aria-label", t(`${c.deployment} 우선순위 내리기`, `Move ${c.deployment} down`));
      dnBtn.title = dnBtn.disabled ? t("이미 최하위 순위입니다", "Already lowest priority") : t("우선순위 내리기", "Move down");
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
        pill.textContent = t("활성", "Active");
        modelHead.appendChild(pill);
      }
      const depSub = document.createElement("div");
      depSub.className = "sl-t1-model-sub";
      depSub.textContent = `${c.family || "-"} · ${String(c.sub_class || "mini").toUpperCase()}`;
      modelCell.append(modelHead, depSub);
      tdDep.appendChild(modelCell);

      const tdTtft = document.createElement("td");
      tdTtft.className = "col-num";
      tdTtft.textContent = c.ttft_p50_ms != null ? fmtDurShort(c.ttft_p50_ms) : t("미측정", "N/A");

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
        valSpan.textContent = t("미측정", "N/A");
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
      meter.append(valSpan, track);
      tdTot.appendChild(meter);

      const fmtNum = (n) => (typeof window.fdaiFormatNumber === "function" ? window.fdaiFormatNumber(n) : Number(n || 0).toLocaleString());
      const tdSamples = document.createElement("td");
      tdSamples.className = "col-num";
      tdSamples.textContent = `${fmtNum(c.samples || 0)}/${fmtNum(8)}`;

      const tdStatus = document.createElement("td");
      const st = document.createElement("span");
      const circuitRem = Number(c.circuit_open_remaining_secs || 0);
      if (circuitRem > 0) {
        st.className = "cs-status-inline tone-alert";
        const d = document.createElement("span");
        d.className = "cs-dot";
        st.append(d, document.createTextNode(t(`일시 차단 (${circuitRem}초)`, `Blocked (${circuitRem}s)`)));
      } else if (c.selected) {
        const isFirst = rank === 1;
        const measuredPick = window.fdaiSettingsFacts.isMeasuredT1(c);
        st.className = `cs-status-inline ${!measuredPick ? "tone-neutral" : isFirst ? "tone-live" : "tone-human"}`;
        const d = document.createElement("span");
        d.className = "cs-dot";
        st.append(
          d,
          document.createTextNode(
            !measuredPick
              ? t("1순위 · 미측정", "First choice · Not measured")
              : isFirst
              ? t("1순위 고정", "Primary pinned")
              : formatPolicyReason(routing?.selection_reason)
          )
        );
      } else if (c.status === "unhealthy") {
        st.className = "cs-status-inline tone-alert";
        const d = document.createElement("span");
        d.className = "cs-dot";
        st.append(d, document.createTextNode(t(`제외 (${c.last_error || "오류"})`, `Excluded (${c.last_error || "error"})`)));
      } else if (c.status === "measured") {
        st.className = "cs-status-inline tone-neutral";
        const d = document.createElement("span");
        d.className = "cs-dot";
        st.append(d, document.createTextNode(t("정상 대기", "Standby")));
      } else {
        st.className = "cs-status-inline tone-neutral";
        const d = document.createElement("span");
        d.className = "cs-dot";
        st.append(d, document.createTextNode(c.status === "stale" ? t("오래된 표본", "Stale") : t("미측정", "Not measured")));
      }
      tdStatus.appendChild(st);

      const depKey = String(c.deployment || `rank-${rank ?? 0}`);
      tr.classList.add("sl-selectable");
      tr.tabIndex = 0;
      tr.setAttribute("data-sl-item-id", `model:t1-probe:${depKey}`);
      tr.setAttribute("data-t1-deployment", depKey);
      tr.setAttribute("data-t1-rank", rank != null ? String(rank) : "미배정");
      tr.setAttribute("data-t1-ttft", c.ttft_p50_ms != null ? fmtDurShort(c.ttft_p50_ms) : "미측정");
      tr.setAttribute("data-t1-p50", c.total_p50_ms != null ? fmtDurShort(c.total_p50_ms) : "미측정");
      tr.setAttribute("data-t1-samples", `${fmtNum(c.samples || 0)}/${fmtNum(8)}회`);
      tr.setAttribute("data-t1-status", st.textContent.trim() || "대기");
      tr.setAttribute("data-t1-max-ms", `${(maxLatMs / 1000).toFixed(1)}s`);
      if (circuitRem > 0) tr.setAttribute("data-t1-circuit", `${circuitRem}초`);

      tr.append(tdRank, tdDep, tdTtft, tdTot, tdSamples, tdStatus);
      tbody.appendChild(tr);
    });

    const fastChip = document.getElementById("slT1FastestChip");
    if (fastChip) {
      const measured = candidates.filter((c) => c.ttft_p50_ms != null && c.status !== "unhealthy");
      if (measured.length > 0) {
        const best = measured.reduce((a, b) => (Number(a.ttft_p50_ms) <= Number(b.ttft_p50_ms) ? a : b));
        fastChip.hidden = false;
        fastChip.className = "cs-badge tone-live";
        const bestDur = typeof window.fdaiFormatDurationMs === "function"
          ? window.fdaiFormatDurationMs(best.ttft_p50_ms)
          : `${best.ttft_p50_ms}ms`;
        fastChip.replaceChildren(
          Object.assign(document.createElement("span"), { className: "cs-dot" }),
          document.createTextNode(
            t(
              `최저 지연(p50): ${best.deployment || "-"} (${bestDur})`,
              `Fastest p50: ${best.deployment || "-"} (${bestDur})`
            )
          )
        );
      } else {
        fastChip.hidden = true;
      }
    }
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
    if (!isLive()) return;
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
        if (res.ok && res.data) {
          renderT1ProbeState(res.data);
        }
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
    if (!isLive()) {
      showToast(t("Sample 모드에서는 서버 프로브 설정을 변경하지 않습니다.", "Probe config is not saved in Sample mode."));
      return;
    }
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
        showToast(t("T1 모델 우선순위를 저장했습니다.", "Saved T1 model priority order."));
      } else if (patch.max_total_p50_ms) {
        showToast(
          t(
            `자동 전환 응답시간 기준을 ${(patch.max_total_p50_ms / 1000).toFixed(1)}초로 저장했습니다.`,
            `Saved auto-switch latency threshold (${(patch.max_total_p50_ms / 1000).toFixed(1)}s).`
          )
        );
      } else {
        showToast(
          res.data.config?.enabled
            ? t(`주기적 T1 속도 측정을 활성화했습니다 (${res.data.config.interval_seconds}초 주기).`, `Periodic T1 probe enabled (${res.data.config.interval_seconds}s).`)
            : t("주기적 T1 속도 측정을 비활성화했습니다.", "Periodic T1 probe disabled.")
        );
      }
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
      } else if (m.status === "inference-expiring") {
        chip.className = "cs-status-inline tone-neutral";
        chip.append(dot, document.createTextNode(t("추론 만료 임박", "Inference Expiring")));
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
      const res = await apiJson(`/api/v1/settings/models/arm-catalog?${qs.toString()}`, "GET");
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
    const res = await apiJson("/api/v1/settings/models/provision/plan", "POST", {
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
            : "-";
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
      const res = await apiJson("/api/v1/settings/models/provision/jobs", "GET");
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
      if (!isLive()) {
        showToast(t("Sample 모드에서는 실제 모델 속도 측정을 실행하지 않습니다.", "Live latency probe is disabled in Sample mode."));
        return;
      }
      const orig = t1RunBtn.textContent || "";
      const fb = document.getElementById("slT1ProbeFeedback");
      const t1Table = document.getElementById("slT1LatencyTable");
      const t1Group = t1Table?.closest(".settings-group");
      t1RunBtn.disabled = true;
      t1RunBtn.textContent = t("T1 속도 측정 중...", "Probing T1 models...");
      if (t1Table) t1Table.setAttribute("aria-busy", "true");
      if (t1Group) t1Group.setAttribute("aria-busy", "true");
      if (fb) fb.textContent = t("전체 T1 배포 모델의 실시간 TTFT 및 총 지연을 측정하고 있습니다...", "Measuring live TTFT and total latency across deployed T1 models...");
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
              ? t(`최근 측정 완료 (${clock}) · 최속 T1 선택됨: ${sel}`, `Latest probe complete (${clock}) · Fastest T1: ${sel}`)
              : t(`최근 T1 속도 측정을 완료했습니다 (${clock}).`, `Latest T1 latency probe completed (${clock}).`);
          }
          showToast(
            sel
              ? t(`속도 측정 완료 · 가장 빠른 T1 모델: ${sel}`, `Probe complete · Fastest T1: ${sel}`)
              : t("속도 측정을 완료했습니다.", "T1 probe complete.")
          );
        } else {
          if (fb) fb.textContent = res.data?.message || t("T1 속도 측정 실패", "T1 probe failed");
          showToast(res.data?.message || t("T1 속도 측정 실패", "T1 probe failed"));
        }
      } finally {
        t1RunBtn.disabled = false;
        t1RunBtn.textContent = orig;
        if (t1Table) t1Table.setAttribute("aria-busy", "false");
        if (t1Group) t1Group.setAttribute("aria-busy", "false");
      }
    });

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
        window.fdaiExportTableCsv(table, "fdai-t1-latency.csv");
        showToast(t("T1 속도 측정 결과를 CSV로 내보냈습니다.", "Exported T1 latency results to CSV."));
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
      showToast(t("T1 속도 측정 결과를 CSV로 내보냈습니다.", "Exported T1 latency results to CSV."));
    });

    document.getElementById("slT1ExportJsonlBtn")?.addEventListener("click", () => {
      const candidates = Array.isArray(lastT1ProbeData?.routing?.candidates)
        ? sortT1Candidates(lastT1ProbeData.routing.candidates)
        : [];
      if (!candidates.length) {
        showToast(t("내보낼 T1 속도 측정 결과가 없습니다.", "No T1 latency results to export."));
        return;
      }
      if (typeof window.fdaiExportJsonl === "function") {
        window.fdaiExportJsonl("fdai-t1-latency.jsonl", candidates);
        showToast(t("T1 속도 측정 결과를 JSONL로 내보냈습니다.", "Exported T1 latency results to JSONL."));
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
      showToast(t("T1 속도 측정 결과를 JSONL로 내보냈습니다.", "Exported T1 latency results to JSONL."));
    });

    // W7-102: Add slow/unhealthy T1 model inspection items to runbook checklist
    document.getElementById("slT1AddChecklistBtn")?.addEventListener("click", () => {
      const candidates = Array.isArray(lastT1ProbeData?.routing?.candidates)
        ? lastT1ProbeData.routing.candidates
        : [];
      const slowOrBad = candidates.filter((c) => c.status === "unhealthy" || (c.ttft_p50_ms != null && Number(c.ttft_p50_ms) > 1000));
      const targets = slowOrBad.length ? slowOrBad : [{ deployment: "T1 모델 전반", ttft_p50_ms: null, status: "check" }];
      let added = 0;
      targets.forEach((c) => {
        const title = c.status === "unhealthy"
          ? `[AI 모델] 비정상 T1 배포 점검: ${c.deployment || "-"}`
          : `[AI 모델] 지연 초과 T1 배포 점검: ${c.deployment || "-"}${c.ttft_p50_ms != null ? ` (TTFT ${c.ttft_p50_ms}ms)` : ""}`;
        if (window.fdaiRunbookChecklist && typeof window.fdaiRunbookChecklist.add === "function") {
          window.fdaiRunbookChecklist.add({ domain: "settings-models", title });
        }
        added += 1;
      });
      showToast(t(`운영 체크리스트에 모델 점검 항목 ${added}건을 추가했습니다.`, `Added ${added} model check item(s) to runbook checklist.`));
    });

    document.getElementById("slDeterministicFirstSwitch")?.addEventListener("click", () => {
      window.setTimeout(() => syncModelsRoutingChips(lastT1ProbeData), 20);
    });
    document.getElementById("slNarratorSelect")?.addEventListener("change", () => syncModelsRoutingChips(lastT1ProbeData));
    document.getElementById("slT2Primary")?.addEventListener("change", () => syncModelsRoutingChips(lastT1ProbeData));
    document.getElementById("slT2Secondary")?.addEventListener("change", () => syncModelsRoutingChips(lastT1ProbeData));
    window.addEventListener("fdai:timezone-change", () => {
      if (lastT1ProbeData) renderT1ProbeState(lastT1ProbeData);
      if (lastT1MeasuredAt) {
        const fb = document.getElementById("slT1ProbeFeedback");
        const sel = lastT1ProbeData?.routing?.selected_deployment;
        const clock = formatTzClock(lastT1MeasuredAt);
        if (fb && sel) {
          fb.textContent = t(`최근 측정 완료 (${clock}) · 최속 T1 선택됨: ${sel}`, `Latest probe complete (${clock}) · Fastest T1: ${sel}`);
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
        const res = await apiJson("/api/v1/settings/models/provision/apply", "POST", {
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
      await apiJson("/api/v1/settings/models/provision/cancel", "POST", { job_id: activeJobId });
      showToast(t("배포 작업 취소를 요청했습니다.", "Requested provisioning job cancellation."));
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
