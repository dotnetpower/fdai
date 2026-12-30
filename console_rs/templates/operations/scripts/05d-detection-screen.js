// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

    /* ---------------- 8. DETECTION COVERAGE: DATA COLLECTORS ---------------- */
    // The mandatory monitoring is in 15-mandatory-readiness.js, the threats are in 12-threat-coverage-matrix.js.
    const DET_ROWS = [];
    const DET_PAGE_SIZE = 15;
    let detQuery = "";
    let detFilter = "all";
    let detPage = 1;
    let detUnreadReason = "";
    let detKubernetes = 0;
    /** The state of mandatory monitoring, read by 15-mandatory-readiness.js: null while loading, `{ live: false }` when unknown. */
    let detWatch = null;

    /** Words that mean something else in the shared word list. */
    const DET_WORD_EN = { "연결 불가": "No connection", 지연: "Late", "지연·성능 저하": "Late or slow", "부분 관측": "Partly observed", "일부만 관측": "Partly observed", "세션 부분 관측": "Only sessions observed", 미수집: "Not collected" };
    const detWord = (ko) => opsTx(ko, DET_WORD_EN[ko] || opsEnOf(ko));
    const detIsRead = () => hydratedPanels.has("detection-readiness") && !detUnreadReason;
    const detNeedsCheck = (r) => r.stateTone !== "live" || /^partial/i.test(String(r.raw?.coverage || ""));
    const detName = (r) => {
      const name = opsTx(r.name, opsEnOf(r.name));
      return r.kind === "group" ? opsTx(`${name} 수집 기록`, `Records from ${name}`) : name;
    };
    const detLimits = (r) => (r.kind === "group"
      ? [r.limitationLabel && opsTx(r.limitationLabel, opsEnOf(r.limitationLabel))]
      : (r.raw?.reason_codes || []).map((code) => opsTx(opsReasonKo(code) || hRes(code), OPS_REASON_TEXT[code]?.[1] || opsEnOf(hRes(code))))).filter(Boolean).join(", ");
    const detCoverage = (r) => {
      const raw = r.raw || {};
      if (r.kind === "group") return opsTx(`${(Number(raw.complete) || 0).toLocaleString()} / ${(Number(raw.total) || 0).toLocaleString()}건`, `${(Number(raw.complete) || 0).toLocaleString()} of ${(Number(raw.total) || 0).toLocaleString()}`);
      return { ready: opsTx("전체", "Full"), complete: opsTx("전체", "Full") }[String(raw.coverage || "").toLowerCase()] || detWord(r.coverageLabel);
    };
    const detLatest = (r) => Date.parse(r.raw?.updated_at || r.raw?.last_recorded_at || "") || 0;

    function renderDetectionFigures() {
      const host = document.getElementById("detCoverageSummaryItems");
      if (!host || !window.FdaiParts) return;
      const ready = detIsRead();
      const sources = DET_ROWS.filter((r) => r.kind === "source");
      const bad = sources.filter(detNeedsCheck).length;
      const show = (id, act) => { act(); document.getElementById(id)?.scrollIntoView({ block: "start", behavior: "smooth" }); };
      const known = detWatch?.live;
      const watch = (label, value, note, id, filter, alert) => ({ label, value: known ? value : detWatch ? undefined : "…", note: known ? note : "", alert: Boolean(known && alert), onOpen: known ? () => show(id, () => detWatch.filter(filter)) : undefined });
      const own = (label, value, note, measured) => ({
        label,
        value: !ready && !detUnreadReason ? "…" : ready && measured ? value : undefined,
        note: ready && measured ? note : "",
        alert: ready && measured && value > 0,
        onOpen: ready && measured ? () => show("detCollectorCard", () => { detFilter = value ? "attention" : "all"; detPage = 1; renderDetectionMatrix(); }) : undefined,
      });
      const { all = 0, detects = 0, gap = 0, exact = 0, checking = 0 } = detWatch || {};
      host.replaceChildren(...window.FdaiParts.figures([
        watch(opsTx("탐지 중인 관제", "Controls that detect"), detects, checking ? opsTx(`전체 ${all}개, ${checking}개 확인 중`, `Of ${all}, ${checking} being checked`) : opsTx(`전체 ${all}개`, `Of ${all}`), "detControlsCard", "detects"),
        watch(opsTx("탐지 못 하는 관제", "Controls that detect nothing"), gap, gap ? opsTx("이유와 켜는 방법은 아래에", "Why, and what to turn on, below") : "", gap ? "mandatoryReadinessCard" : "detControlsCard", "gap", gap > 0),
        watch(opsTx("더 정확해질 관제", "Controls that can be more exact"), exact, opsTx("탐지는 하고 있음", "They already detect"), "detExactCard", "exact"),
        own(opsTx("점검할 수집기", "Collectors to check"), bad, opsTx(`전체 ${sources.length.toLocaleString()}개`, `Of ${sources.length.toLocaleString()}`), sources.length > 0),
      ]).childNodes);
    }

    function openDetectionItem(cur, trigger) {
      clearDeepLinkNotFound("detection-readiness");
      return window.FdaiParts.drawer.open({
        id: cur.rawId || cur.type,
        ...opsDetectionView(cur),
        context: { source_domain: "operations", source_panel: "detection-readiness", entity_kind: "observer_source", raw_reason: cur.rawLimitation },
      }, trigger);
    }

    function detRow(r) {
      const limits = detLimits(r);
      const at = detLatest(r);
      const label = (ko, en) => ({ attrs: { "data-label": opsTx(ko, en) } });
      const state = r.badgeLabel || r.stateLabel;
      const row = domEl("tr", { attrs: { "data-det-row-id": r.rawId || r.type } },
        domEl("td", { className: "ops-cell-main" }, domEl("div", { className: "ops-cell-res" }, mkIcon(r.icon, "ops-ico-sm"), domEl("strong", { text: detName(r) }))),
        domEl("td", label("수집 상태", "State"), window.FdaiParts.badge(detWord(state), detNeedsCheck(r) && r.stateTone === "live" ? "sre" : r.stateTone)),
        domEl("td", { ...label("수집 범위", "Coverage"), text: detCoverage(r) }),
        domEl("td", { ...label("최신 기록", "Latest record"), className: "ops-cell-time", text: at ? formatEventClockWithDate(at) : opsTx("기록 없음", "No record") }),
        domEl("td", { ...label("담당", "Owner"), text: r.raw?.owner_agent ? opsTx(hActor(r.raw.owner_agent), opsEnOf(hActor(r.raw.owner_agent))) : "-" }),
        domEl("td", { ...label("제한 사항", "Limits"), text: limits || opsTx("없음", "None") }));
      return window.FdaiParts.drawer.bindRow(row, (node) => openDetectionItem(r, node));
    }

    function renderDetectionMatrix() {
      if (!window.FdaiParts) {
        document.addEventListener("DOMContentLoaded", renderDetectionMatrix, { once: true });
        return;
      }
      renderDetectionFigures();
      const body = document.getElementById("detMatrixBody");
      const state = document.getElementById("detState");
      const wrap = document.getElementById("detTableWrap");
      const pager = document.getElementById("detPager");
      const count = document.getElementById("detCollectorCount");
      if (!body || !state || !wrap) return;
      const ready = detIsRead();
      opsPaintChips("data-det-filter", detFilter, { all: ["전체", "All"], attention: ["점검 필요", "To check"] }, ready ? { all: DET_ROWS.length, attention: DET_ROWS.filter(detNeedsCheck).length } : null);
      const reset = document.getElementById("detResetFilter");
      if (reset) reset.disabled = !detQuery && detFilter === "all";
      const blank = (node) => {
        wrap.hidden = true;
        body.replaceChildren();
        pager?.replaceChildren();
        state.replaceChildren(node);
      };
      if (count) count.textContent = ready && DET_ROWS.length ? opsTx(`수집기 ${DET_ROWS.filter((r) => r.kind === "source").length}개 · 쿠버네티스 수집기 ${detKubernetes}개`, `${DET_ROWS.filter((r) => r.kind === "source").length} collectors · ${detKubernetes} Kubernetes collectors`) : "";
      if (detUnreadReason) return blank(opsUnreadState("detection-readiness", opsTx("수집기 상태를 읽지 못했습니다", "The collectors could not be read")));
      if (!ready) return blank(window.FdaiParts.loading(5, opsTx("수집기 상태를 읽는 중", "Reading the collectors")));
      const q = detQuery.trim().toLowerCase();
      const rows = DET_ROWS.filter((r) => (detFilter === "all" || detNeedsCheck(r)) && (!q
        || [detName(r), r.type, r.rawId, r.rawLimitation, detLimits(r), r.raw?.owner_agent, r.raw?.owner_agent && hActor(r.raw.owner_agent), r.badgeLabel].join(" ").toLowerCase().includes(q)))
        .sort((x, y) => Number(detNeedsCheck(y)) - Number(detNeedsCheck(x)));
      if (!rows.length) {
        return blank(window.FdaiParts.state("empty", !DET_ROWS.length
          ? { title: opsTx("아직 수집된 기록이 없습니다", "Nothing has been collected yet"), text: opsTx("문제가 없다는 뜻이 아닙니다. 수집기가 연결되면 여기에 나옵니다.", "This does not mean that nothing is wrong. Collectors appear here once they are connected.") }
          : { title: detFilter === "attention" && !q ? opsTx("점검할 수집기가 없습니다", "No collector needs a check") : opsTx("조건에 맞는 수집기가 없습니다", "Nothing matches") }));
      }
      state.replaceChildren();
      wrap.hidden = false;
      detPage = Math.min(Math.max(1, detPage), Math.ceil(rows.length / DET_PAGE_SIZE));
      const start = (detPage - 1) * DET_PAGE_SIZE;
      body.replaceChildren(...rows.slice(start, start + DET_PAGE_SIZE).map(detRow));
      pager?.replaceChildren(...(rows.length > DET_PAGE_SIZE ? [buildTablePager(rows.length, DET_PAGE_SIZE, detPage, (next) => { detPage = next; renderDetectionMatrix(); })] : []));
    }

    function hydrateDetectionReadinessPanel(d) {
      const groups = Array.isArray(d?.coverage_groups) ? d.coverage_groups : [];
      detUnreadReason = "";
      detKubernetes = Array.isArray(d?.kubernetes_cursors) ? d.kubernetes_cursors.length : 0;
      const sources = Array.isArray(d?.observation_sources) ? d.observation_sources : [];
      const nextRows = [];
      const detSrcKoMap = {
        "guest-logs": "게스트 로그",
        "guest_logs": "게스트 로그",
        "guest logs": "게스트 로그",
        "logs": "진단 로그",
        "metrics": "성능 지표 수집기",
        "activity-log": "활동 로그 수집기",
        "azure-activity-log": "Azure 활동 로그",
        "azure-resource-health": "Azure 리소스 상태",
        "resource-health": "리소스 상태 수집기",
        "service-health": "서비스 상태 수집기",
        "network-config": "네트워크 설정 수집기",
        "recovery": "복구 · 백업 수집기",
        "rules": "정책 규칙 평가",
        "cost": "비용 데이터 수집기",
        "inventory": "리소스 목록 수집기",
        "inventory-provider": "리소스 목록 수집기",
        "pg-direct-access": "운영 데이터 저장소",
        "pg_direct_access": "운영 데이터 저장소",
        "airgapped-threat-signature-engine": "오프라인 위협 시그니처 엔진",
        "azure static web app default environment": "Azure Static Web App 기본 환경",
        "azure-static-web-app-default-environment": "Azure Static Web App 기본 환경",
      };
      const detStateKo = (val) => {
        const k = String(val || "").trim().toLowerCase();
        const m = {
          ready: "정상",
          fresh: "최신",
          live: "실시간",
          stale: "지연",
          expired: "만료",
          healthy: "정상",
          complete: "완료",
          partial: "부분 관측",
          partial_session_only: "세션 부분 관측",
          degraded: "지연·성능 저하",
          unreachable: "연결 불가",
          unavailable: "미수집",
        };
        return m[k] || hMode(val || "미측정");
      };
      const detNameKo = (raw) => {
        const k = String(raw || "").trim().toLowerCase();
        if (detSrcKoMap[k]) return detSrcKoMap[k];
        return hRes(raw || "관측 원천");
      };
      groups.forEach((g) => {
        const tot = Number(g.total) || 0;
        const comp = Number(g.complete) || 0;
        const pct = tot > 0 ? Math.round((comp / tot) * 100) : null;
        const hasLim = Boolean(g.limitation);
        const srcKo = detNameKo(g.source_identity || "관측 원천");
        const stKo = hRes(g.state_type || "상태");
        const limKo = hasLim ? hRes(g.limitation) : "";
        nextRows.push({
          rawId: `${g.source_identity || "source"}:${g.state_type || "state"}`,
          kind: "group",
          raw: g,
          name: srcKo,
          stateType: g.state_type === "resource.management_event" ? opsTx("리소스 관리 작업", "Resource management operations") : opsTx(stKo, opsEnOf(stKo)),
          badgeLabel: tot === 0 ? "미측정" : (comp === tot ? "정상" : "일부 누락"),
          rawLimitation: g.limitation || "",
          type: `${srcKo} · ${stKo}`,
          icon: iconForResourceType(g.source_identity),
          pct,
          stateTone: comp === tot && tot > 0 ? "live" : "sre",
          stateLabel: comp > 0 ? (comp === tot ? "완전" : "부분") : "미완료",
          limitationLabel: limKo,
        });
      });
      sources.forEach((s) => {
        const stLower = String(s.status || "").toLowerCase();
        const covLower = String(s.coverage || "").toLowerCase();
        const freshState = String(s.freshness_state || s.freshness || "").toLowerCase();
        const isExpired = freshState === "expired";
        const isStale = freshState === "stale";
        const ok = isLiveSourceHealthy(s);
        const stTone = ok ? "live" : (covLower === "unreachable" || isExpired ? "sec" : "sre");
        const srcKo = detNameKo(s.source_id || s.domain);
        const stKo = isExpired ? "만료됨" : (isStale ? "지연" : detStateKo(s.status));
        const covKo = detStateKo(s.coverage);
        const reasonCodes = Array.isArray(s.reason_codes) ? s.reason_codes : [];
        const reasonsKo = reasonCodes.map((code) => opsReasonKo(code) || hRes(code)).join(", ");
        nextRows.push({
          rawId: s.source_id || s.domain || "",
          kind: "source",
          raw: s,
          name: srcKo,
          coverageLabel: covKo,
          badgeLabel: covLower.startsWith("partial") && stKo === "정상" ? "일부만 관측" : stKo,
          rawLimitation: reasonCodes.join(", "),
          limitationLabel: reasonsKo,
          stateTone: stTone,
          stateLabel: stKo,
          type: srcKo,
          icon: iconForResourceType(s.domain),
          pct: null,
        });
      });
      replaceArray(DET_ROWS, nextRows);
      renderDetectionMatrix();
    }

    const detSearch = document.getElementById("detSearchInput");
    const detClear = document.getElementById("detSearchClear");
    const detSearchDebounced = opsDebounce(() => renderDetectionMatrix(), 180);
    function setDetectionQuery(value) {
      detQuery = value;
      detPage = 1;
      if (detSearch && detSearch.value !== value) detSearch.value = value;
      if (detClear) detClear.hidden = !value;
    }
    detSearch?.addEventListener("input", () => { setDetectionQuery(detSearch.value || ""); detSearchDebounced(); });
    detClear?.addEventListener("click", () => { setDetectionQuery(""); renderDetectionMatrix(); detSearch?.focus(); });
    document.querySelectorAll("[data-det-filter]").forEach((chip) => chip.addEventListener("click", () => {
      detFilter = chip.getAttribute("data-det-filter") || "all";
      detPage = 1;
      renderDetectionMatrix();
    }));
    document.getElementById("detResetFilter")?.addEventListener("click", () => {
      setDetectionQuery("");
      detFilter = "all";
      renderDetectionMatrix();
    });
    opsArrowRows(document.getElementById("detMatrixBody"));
