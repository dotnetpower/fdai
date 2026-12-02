      function normalizeResSubParam(raw) {
        const trimmed = String(raw || "").trim();
        if (!trimmed || trimmed.toLowerCase() === "all") return "all";
        const low = trimmed.toLowerCase();
        const rSel = document.getElementById("ovResSubFilter");
        if (rSel) {
          const hit = Array.from(rSel.options).find((o) => String(o.value || "").toLowerCase() === low);
          if (hit) return hit.value;
        }
        const gSel = document.getElementById("ovGlobalSubFilter");
        if (gSel) {
          const hit = Array.from(gSel.options).find((o) => String(o.value || "").toLowerCase() === low);
          if (hit) return hit.value;
        }
        return trimmed;
      }

      function ensureSelectValue(selEl, val, labelPrefix) {
        if (!selEl) return;
        const target = String(val || "all");
        const exists = Array.from(selEl.options).some((o) => o.value === target);
        if (!exists && target !== "all") {
          const opt = document.createElement("option");
          opt.value = target;
          opt.textContent = labelPrefix ? `${labelPrefix}: ${target}` : target;
          selEl.appendChild(opt);
        }
        if (Array.from(selEl.options).some((o) => o.value === target)) {
          selEl.value = target;
        }
      }

      function syncQuickStatusButtons() {
        document.querySelectorAll("[data-res-quick]").forEach((b) => {
          b.setAttribute("aria-pressed", String(b.getAttribute("data-res-quick") === resState.status));
        });
        const sel = document.getElementById("ovResStatusFilter");
        if (sel) sel.value = resState.status;
      }

      function syncResFiltersToUrl() {
        if (!window.FdaiUrlState || typeof window.FdaiUrlState.set !== "function") return;
        const activePanel = resolveActivePanelId();
        const sp = new URLSearchParams(location.search || "");
        if (activePanel !== "dashboard-v2") {
          const patch = {
            sub: resState.sub && resState.sub !== "all" ? resState.sub : null,
            subscription: null,
            scope: null,
          };
          if (activePanel === "cost-governance") {
            patch.budget = activeCostBudget && activeCostBudget !== "all" ? activeCostBudget : null;
          }
          window.FdaiUrlState.set(patch);
          return;
        }
        const curPage = Math.floor(liveResState.offset / Math.max(1, liveResState.limit)) + 1;
        const patch = {
          status: resState.status && resState.status !== "all" ? resState.status : null,
          sub: resState.sub && resState.sub !== "all" ? resState.sub : null,
          type: resState.type && resState.type !== "all" ? resState.type : null,
          q: resState.query && resState.query.trim() ? resState.query.trim() : null,
          page: curPage > 1 ? String(curPage) : null,
        };
        if (sp.has("subscription")) patch.subscription = null;
        if (sp.has("scope")) patch.scope = null;
        if (sp.has("resource_type")) patch.resource_type = null;
        if (sp.has("search")) patch.search = null;
        window.FdaiUrlState.set(patch);
      }

      function syncResFiltersFromUrl(opts) {
        const o = opts || {};
        const resetMissing = Boolean(o.resetMissing);
        let sp;
        try {
          sp = new URLSearchParams(location.search || "");
        } catch (_e) {
          return { changed: false, hasUrlFilter: false };
        }

        const hasStatus = sp.has("status");
        const hasSub = sp.has("sub") || sp.has("subscription") || sp.has("scope");
        const hasType = sp.has("type") || sp.has("resource_type");
        const hasQ = sp.has("q") || sp.has("search");
        const hasUrlFilter = hasStatus || hasSub || hasType || hasQ;

        let changed = false;
        if (hasStatus) {
          const nextStatus = normalizeResStatusParam(sp.get("status"));
          if (resState.status !== nextStatus) {
            resState.status = nextStatus;
            changed = true;
          }
        } else if (resetMissing && resState.status !== "all") {
          resState.status = "all";
          changed = true;
        }

        if (hasSub) {
          const rawSub = sp.get("sub") || sp.get("subscription") || sp.get("scope") || "all";
          const nextSub = normalizeResSubParam(rawSub);
          if (resState.sub !== nextSub) {
            resState.sub = nextSub;
            changed = true;
          }
        } else if (resetMissing && resState.sub !== "all") {
          resState.sub = "all";
          changed = true;
        }

        if (hasType) {
          const rawType = sp.get("type") || sp.get("resource_type") || "all";
          const nextType = normalizeResTypeParam(rawType);
          if (resState.type !== nextType) {
            resState.type = nextType;
            changed = true;
          }
        } else if (resetMissing && resState.type !== "all") {
          resState.type = "all";
          changed = true;
        }

        if (hasQ) {
          const nextQ = String(sp.get("q") || sp.get("search") || "").trim();
          if (resState.query !== nextQ) {
            resState.query = nextQ;
            changed = true;
          }
        } else if (resetMissing && resState.query !== "") {
          resState.query = "";
          changed = true;
        }

        ensureSelectValue(document.getElementById("ovResSubFilter"), resState.sub, "스코프");
        const gSub = document.getElementById("ovGlobalSubFilter");
        if (gSub && Array.from(gSub.options).some((opt) => opt.value === resState.sub)) {
          gSub.value = resState.sub;
        }
        ensureSelectValue(document.getElementById("ovResTypeFilter"), resState.type, "유형");
        const sInp = document.getElementById("ovResSearch");
        if (sInp && sInp.value !== resState.query) sInp.value = resState.query;
        syncQuickStatusButtons();
        updateResActiveFilterChip();
        const hasPage = sp.has("page");
        if (hasPage) {
          const parsedPage = Math.max(1, parseInt(sp.get("page") || "1", 10) || 1);
          const nextOffset = (parsedPage - 1) * liveResState.limit;
          if (liveResState.offset !== nextOffset) {
            liveResState.offset = nextOffset;
            changed = true;
          }
        } else if (changed || (resetMissing && liveResState.offset !== 0)) {
          liveResState.offset = 0;
        }
        return { changed, hasUrlFilter: hasUrlFilter || hasPage };
      }

      document.querySelectorAll("[data-res-quick]").forEach((btn) => {
        btn.addEventListener("click", () => {
          const val = btn.getAttribute("data-res-quick") || "all";
          resState.status = resState.status === val && val !== "all" ? "all" : val;
          syncQuickStatusButtons();
          syncResFiltersToUrl();
          triggerLiveResourceRefresh(true);
        });
      });

      const globalSub = document.getElementById("ovGlobalSubFilter");
      const resSub = document.getElementById("ovResSubFilter");
      const costBudgetSel = document.getElementById("ovCostBudgetSelect");

      /* R058: Bidirectional global subscription/scope sync across all 7 overview panels */
      function applySubFilter(val, opts) {
        const nextVal = String(val || "all");
        if (globalSub && globalSub.value !== nextVal && Array.from(globalSub.options).some((o) => o.value === nextVal)) {
          globalSub.value = nextVal;
        }
        if (resSub && resSub.value !== nextVal && Array.from(resSub.options).some((o) => o.value === nextVal)) {
          resSub.value = nextVal;
        }
        if (costBudgetSel && !(opts && opts.fromCost) && Array.from(costBudgetSel.options).some((o) => o.value === nextVal)) {
          costBudgetSel.value = nextVal;
          activeCostBudget = nextVal;
        }
        resState.sub = nextVal;
        saveOvViewPrefs({ sub: nextVal });
        updateResActiveFilterChip();
        if (!(opts && opts.fromUrl)) syncResFiltersToUrl();
        if (!isLiveModeActive()) {
          const k = SUB_KPI[nextVal] || SUB_KPI.all;
          document.querySelectorAll("[data-ov-kpi]").forEach((el) => {
            const key = el.getAttribute("data-ov-kpi");
            if (key && k[key]) el.textContent = k[key];
          });
          renderResourceViews();
          if (typeof renderCostTrend === "function" && resolveActivePanelId() === "cost-governance") {
            renderCostTrend(activeCostBudget);
          }
          return;
        }
        liveResState.offset = 0;
        const active = resolveActivePanelId();
        hydrateActivePanel(active, { force: true });
      }
      globalSub?.addEventListener("change", () => applySubFilter(globalSub.value));
      resSub?.addEventListener("change", () => applySubFilter(resSub.value));

      function syncResTypeChips() {
        const cur = resState.type || "all";
        document.querySelectorAll("#ovResTypeChips [data-res-type-chip]").forEach((btn) => {
          const on = (btn.getAttribute("data-res-type-chip") || "all") === cur;
          btn.classList.toggle("is-active", on);
          btn.setAttribute("aria-pressed", String(on));
        });
      }
      document.getElementById("ovResTypeFilter")?.addEventListener("change", (ev) => {
        resState.type = ev.target.value;
        syncResTypeChips();
        syncResFiltersToUrl();
        triggerLiveResourceRefresh(true);
      });
      document.querySelectorAll("#ovResTypeChips [data-res-type-chip]").forEach((btn) => {
        btn.addEventListener("click", () => {
          const nextType = btn.getAttribute("data-res-type-chip") || "all";
          resState.type = nextType;
          const tSel = document.getElementById("ovResTypeFilter");
          if (tSel) ensureSelectValue(tSel, nextType, "유형");
          syncResTypeChips();
          updateResActiveFilterChip();
          syncResFiltersToUrl();
          triggerLiveResourceRefresh(true);
        });
      });
      document.getElementById("ovResStatusFilter")?.addEventListener("change", (ev) => {
        resState.status = normalizeResStatusParam(ev.target.value);
        syncQuickStatusButtons();
        syncResFiltersToUrl();
        triggerLiveResourceRefresh(true);
      });
      let prevResFilterSnap = null;
      let resUndoTimer = null;

      function updateResActiveFilterChip() {
        const chip = document.getElementById("ovResActiveFilterChip");
        const clr = document.getElementById("ovResSearchClear");
        if (clr) clr.hidden = !String(resState.query || "").trim();
        if (!chip) return;
        let cnt = 0;
        if (resState.sub && resState.sub !== "all") cnt += 1;
        if (resState.type && resState.type !== "all") cnt += 1;
        if (resState.status && resState.status !== "all") cnt += 1;
        if (String(resState.query || "").trim()) cnt += 1;
        chip.hidden = cnt === 0;
        if (cnt > 0) chip.textContent = `필터 ${cnt}개 적용 중 · 초기화 ×`;
      }

      function resetResourceFiltersWithUndo() {
        const hasAny = (resState.sub && resState.sub !== "all")
          || (resState.type && resState.type !== "all")
          || (resState.status && resState.status !== "all")
          || Boolean(String(resState.query || "").trim());
        if (hasAny) {
          prevResFilterSnap = {
            sub: resState.sub,
            type: resState.type,
            status: resState.status,
            query: resState.query,
          };
          const undoBtn = document.getElementById("ovResUndoResetBtn");
          if (undoBtn) {
            undoBtn.hidden = false;
            if (resUndoTimer) window.clearTimeout(resUndoTimer);
            resUndoTimer = window.setTimeout(() => { undoBtn.hidden = true; }, 8000);
          }
        }
        resState.sub = "all";
        resState.type = "all";
        resState.status = "all";
        resState.query = "";
        liveResState.offset = 0;
        if (globalSub) globalSub.value = "all";
        if (resSub) resSub.value = "all";
        const tSel = document.getElementById("ovResTypeFilter");
        if (tSel) tSel.value = "all";
        const sInp = document.getElementById("ovResSearch");
        if (sInp) sInp.value = "";
        syncQuickStatusButtons();
        updateResActiveFilterChip();
        syncResFiltersToUrl();
        triggerLiveResourceRefresh(true);
      }

      const debouncedResSearch = ovDebounce(() => {
        updateResActiveFilterChip();
        syncResFiltersToUrl();
        if (isLiveModeActive() && resolveActivePanelId() === "dashboard-v2") {
          triggerLiveResourceRefresh(true);
        } else {
          renderResourceViews();
        }
      }, 240);
      document.getElementById("ovResSearch")?.addEventListener("input", (ev) => {
        resState.query = ev.target.value;
        updateResActiveFilterChip();
        debouncedResSearch();
      });
      document.getElementById("ovResSearch")?.addEventListener("keydown", (ev) => {
        if (ev.key === "Escape" && ev.target.value) {
          ev.target.value = "";
          resState.query = "";
          updateResActiveFilterChip();
          syncResFiltersToUrl();
          triggerLiveResourceRefresh(true);
        }
      });
      document.getElementById("ovResSearchClear")?.addEventListener("click", () => {
        const sInp = document.getElementById("ovResSearch");
        if (sInp) { sInp.value = ""; sInp.focus(); }
        resState.query = "";
        updateResActiveFilterChip();
        syncResFiltersToUrl();
        triggerLiveResourceRefresh(true);
      });
      document.getElementById("ovResActiveFilterChip")?.addEventListener("click", resetResourceFiltersWithUndo);
      document.getElementById("ovResResetBtn")?.addEventListener("click", resetResourceFiltersWithUndo);
      document.getElementById("ovResUndoResetBtn")?.addEventListener("click", () => {
        if (!prevResFilterSnap) return;
        resState.sub = prevResFilterSnap.sub || "all";
        resState.type = prevResFilterSnap.type || "all";
        resState.status = prevResFilterSnap.status || "all";
        resState.query = prevResFilterSnap.query || "";
        if (globalSub) globalSub.value = resState.sub;
        if (resSub) ensureSelectValue(resSub, resState.sub, "스코프");
        const tSel = document.getElementById("ovResTypeFilter");
        if (tSel) ensureSelectValue(tSel, resState.type, "유형");
        const sInp = document.getElementById("ovResSearch");
        if (sInp) sInp.value = resState.query;
        const undoBtn = document.getElementById("ovResUndoResetBtn");
        if (undoBtn) undoBtn.hidden = true;
        prevResFilterSnap = null;
        syncQuickStatusButtons();
        updateResActiveFilterChip();
        syncResFiltersToUrl();
        triggerLiveResourceRefresh(true);
      });
      let resPagingBusy = false;
      document.getElementById("ovResPrevBtn")?.addEventListener("click", async () => {
        if (!isLiveModeActive() || resPagingBusy || liveResState.offset <= 0) return;
        resPagingBusy = true;
        liveResState.offset = Math.max(0, liveResState.offset - liveResState.limit);
        syncResFiltersToUrl();
        try { await hydrateActivePanel("dashboard-v2", { force: true }); } finally { resPagingBusy = false; }
      });
      document.getElementById("ovResNextBtn")?.addEventListener("click", async () => {
        if (!isLiveModeActive() || resPagingBusy) return;
        if (liveResState.offset + liveResState.limit >= liveResState.filteredCount) return;
        resPagingBusy = true;
        liveResState.offset += liveResState.limit;
        syncResFiltersToUrl();
        try { await hydrateActivePanel("dashboard-v2", { force: true }); } finally { resPagingBusy = false; }
      });
      document.getElementById("ovInspCopyLinkBtn")?.addEventListener("click", async (ev) => {
        if (!resState.selectedId) return;
        const btn = ev.currentTarget;
        const url = new URL(ovBuildItemUrl("dashboard-v2", resState.selectedId), window.location.origin).toString();
        try {
          if (navigator.clipboard && navigator.clipboard.writeText) {
            await navigator.clipboard.writeText(url);
          }
          flashBtnFeedback(btn, "복사됨 ✓", 1800);
          if (window.fdaiShowToast) window.fdaiShowToast("선택 리소스 고유 링크를 복사했습니다.");
        } catch (_e) {
          flashBtnFeedback(btn, "링크 준비됨 ✓", 1800);
          if (window.fdaiShowToast) window.fdaiShowToast(`고유 링크: ${url}`);
        }
      });
      document.getElementById("ovResExpandAllBtn")?.addEventListener("click", () => {
        activeResourceList().forEach((r) => {
          const k = r.sub || r.rg || "default";
          resBandOpenState.set(k, true);
        });
        renderResourceViews();
        if (window.fdaiShowToast) window.fdaiShowToast("모든 리소스 그룹을 펼쳤습니다.");
      });
      document.getElementById("ovResCollapseAllBtn")?.addEventListener("click", () => {
        activeResourceList().forEach((r) => {
          const k = r.sub || r.rg || "default";
          resBandOpenState.set(k, false);
        });
        renderResourceViews();
        if (window.fdaiShowToast) window.fdaiShowToast("모든 리소스 그룹을 접었습니다.");
      });
      function exportOverviewResourcesCsv() {
        const filename = `fdai-resources-${resState.lens || "resource"}.csv`;
        const tbl = document.getElementById("tbl-ov-resources");
        if (tbl && typeof window.fdaiExportTableCsv === "function") {
          window.fdaiExportTableCsv(tbl, filename);
          if (window.fdaiShowToast) window.fdaiShowToast("현재 리소스 목록을 CSV로 저장했습니다.");
          return;
        }
        if (tbl && window.fdaiV4Table?.exportCsv) {
          window.fdaiV4Table.exportCsv(tbl, filename);
          if (window.fdaiShowToast) window.fdaiShowToast("현재 리소스 목록을 CSV로 저장했습니다.");
          return;
        }
        const items = activeResourceList();
        const safe = window.fdaiV4Table?.csvSafeCell || csvSafeCell;
        const lines = [["리소스", "유형", "스코프", "리소스 그룹", LENS_NAMES[resState.lens] || "리소스 종합 상태", "상태"].map(safe).join(",")];
        items.forEach((r) => {
          lines.push([
            r.name || r.id || "",
            ovHumanize.resourceType(r.resource_type || r.type || ""),
            r.sub || "",
            r.rg || "",
            humanizeResourceAxis(resState.lens, r),
            r.statusLabel || "",
          ].map(safe).join(","));
        });
        const blob = new Blob(["\uFEFF" + lines.join("\n")], { type: "text/csv;charset=utf-8;" });
        const url = URL.createObjectURL(blob);
        const a = document.createElement("a");
        a.href = url;
        a.download = filename;
        document.body.appendChild(a);
        a.click();
        a.remove();
        window.setTimeout(() => URL.revokeObjectURL(url), 1000);
        if (window.fdaiShowToast) window.fdaiShowToast(`리소스 ${items.length}건을 CSV로 내보냈습니다.`);
      }
      document.getElementById("ovResCsvBtn")?.addEventListener("click", exportOverviewResourcesCsv);
      document.getElementById("ovResCsvQuickBtn")?.addEventListener("click", exportOverviewResourcesCsv);
      document.getElementById("ovResEmptyResetBtn")?.addEventListener("click", resetResourceFiltersWithUndo);

      /* Wave 2: Shared safe JSON copy helper (fdaiCopyJson preferred, clipboard fallback) */
      function ovCopyJsonSafe(payload, label) {
        if (typeof window.fdaiCopyJson === "function") {
          window.fdaiCopyJson(payload, label);
          return;
        }
        const text = JSON.stringify(payload, null, 2);
        if (typeof window.fdaiCopyText === "function") {
          window.fdaiCopyText(text, label);
          return;
        }
        if (navigator.clipboard && typeof navigator.clipboard.writeText === "function") {
          navigator.clipboard.writeText(text).then(() => {
            if (window.fdaiShowToast) window.fdaiShowToast(`${label} 복사 완료`);
          }).catch((_e) => { window.__fdaiReportDiag?.("overview", _e); });
        }
      }

      /* W2-023: dashboard-v2 summary JSON safe copy */
      document.getElementById("ovResCopyJsonBtn")?.addEventListener("click", () => {
        const items = activeResourceList();
        ovCopyJsonSafe({
          panel: "dashboard-v2",
          mode: isLiveModeActive() ? "live" : "sample",
          filters: { sub: resState.sub, type: resState.type, status: resState.status, lens: resState.lens, query: resState.query || "" },
          shown_count: items.length,
          total_count: isLiveModeActive() ? (liveResState.totalCount || 0) : 2213,
          sample_resources: items.slice(0, 10).map((r) => ({ name: r.name || r.id, type: r.resource_type || r.type, sub: r.sub, status: r.statusLabel })),
        }, "리소스 현황 요약 JSON");
      });

      /* W2-024: operating-outcomes snapshot JSON copy & period comparison badge */
      document.getElementById("ovOutCopyJsonBtn")?.addEventListener("click", () => {
        const getTxt = (id) => (document.getElementById(id)?.textContent || "").trim() || "미측정";
        ovCopyJsonSafe({
          panel: "operating-outcomes",
          mode: isLiveModeActive() ? "live" : "sample",
          period: getTxt("ovOutKpiPeriodTag"),
          detected: getTxt("ovOutKpiDetected"),
          key_alerts: getTxt("ovOutKpiAlerts"),
          noise_suppression: getTxt("ovOutKpiSuppress"),
          precision: getTxt("ovOutKpiPrecision"),
          autonomous_resolved: getTxt("ovOutKpiAuto"),
        }, "운영 성과 스냅샷 JSON");
      });
      document.querySelectorAll("#ovOutcomePeriodGroup [data-out-period]").forEach((btn) => {
        btn.addEventListener("click", () => {
          const p = btn.getAttribute("data-out-period") || "30d";
          const b = document.getElementById("ovOutPeriodCompareBadge");
          if (b) {
            const pKo = p === "1d" ? "1일" : p === "7d" ? "7일" : p === "90d" ? "90일" : "30일";
            setBadgeWithDot(b, "cs-badge tone-live", `${pKo} 기준 · 이전 기간 대비 추적`);
          }
        });
      });

      /* 3. Operating Outcomes: Detection & Core-Alert-First (1d / 7d / 30d / 90d) */
      const OUTCOME_AUTH_META = {
        observe: { label: "감시 전용", tone: "neutral", tip: "변경 권한 없음: 문제 탐지·기록·핵심 알림만 수행 (Shadow)" },
        approval: { label: "승인 후 조치", tone: "human", tip: "운영자의 명시적 승인 이후에만 조치 실행" },
        auto: { label: "자동 조치", tone: "live", tip: "7대 안전장치 검증 통과 범위에서 자동 복구·조치 (Enforce)" },
      };
      const OUTCOME_DOMAIN_META = {
        sre: { label: "SRE", tone: "sre" },
        sec: { label: "보안", tone: "sec" },
        cfg: { label: "설정·변경", tone: "neutral" },
        cost: { label: "비용", tone: "live" },
      };
      const OUTCOME_RULES_BASE = [
        { id: "rule.aks.cpu_saturation", name: "AKS CPU 포화 예측", domain: "sre", auth: "observe", resource: "prod-aks-02", icon: "/azure-icons/kubernetes-services.svg", d1: 2, d7: 11, d30: 42, d90: 124, a1: 1, a7: 2, a30: 5, a90: 14, auto30: null, ch: "Teams · 확인 완료 (3분)", href: "/operations/incidents", desc: "노드 풀 CPU 사용률이 5분 내 85% 임계치에 도달할 추세를 사전 포착했습니다. 감시 전용 권한이므로 변경 없이 핵심 알림만 발송합니다." },
        { id: "rule.oom.memory_pressure", name: "컨테이너 메모리 부족 위험", domain: "sre", auth: "observe", resource: "orders-api-pod", icon: "/azure-icons/kubernetes-services.svg", d1: 1, d7: 7, d30: 24, d90: 71, a1: 1, a7: 2, a30: 4, a90: 11, auto30: null, ch: "Teams · 메모리 한도 검토", href: "/operations/incidents", desc: "컨테이너 작업 세트 메모리가 OOM 한도의 88%를 지속 초과해 재시작 위험을 사전에 감지하고 운영자에게 알렸습니다." },
        { id: "rule.kv.temp_ip_expiry", name: "Key Vault 임시 예외 만료", domain: "sec", auth: "approval", resource: "kv-prod-kr", icon: "/azure-icons/key-vault.svg", d1: 1, d7: 8, d30: 31, d90: 88, a1: 1, a7: 2, a30: 6, a90: 16, auto30: 4, ch: "담당자 승인 요청 8841 대기", href: "/operations/hil-queue", desc: "임시 허용 IP 예외 규칙이 만료 시각을 경과해 보안 노출 위험을 감지하고 승인 후 회수 초안을 생성했습니다." },
        { id: "rule.pg.pool_exhaustion", name: "PostgreSQL 연결 풀 포화", domain: "sre", auth: "approval", resource: "pg-orders-kr", icon: "/azure-icons/postgresql.svg", d1: 1, d7: 6, d30: 28, d90: 79, a1: 0, a7: 1, a30: 4, a90: 10, auto30: 8, ch: "Pager · 읽기 복제본 분산", href: "/operations/hil-queue", desc: "연결 풀 점유율 92% 급증과 p95 지연 상승을 포착하고 읽기 복제본 분산 조치를 승인 관문으로 전달했습니다." },
        { id: "rule.redis.latency_spike", name: "Redis 응답 지연 급증", domain: "sre", auth: "auto", resource: "kr-central-redis", icon: "/azure-icons/cache-redis.svg", d1: 3, d7: 14, d30: 52, d90: 158, a1: 0, a7: 0, a30: 1, a90: 3, auto30: 51, ch: "자동 회복 · 알림 억제", href: "/evidence/audit", desc: "일시적 응답 지연 급증을 자동 조치 권한으로 즉시 완화하고 반복 알림 51건을 억제했습니다." },
        { id: "rule.nsg.open_port_drift", name: "방화벽 개방 포트 변경 감지", domain: "cfg", auth: "observe", resource: "nsg-prod-edge", icon: "/azure-icons/network-security-group.svg", d1: 1, d7: 5, d30: 19, d90: 54, a1: 0, a7: 1, a30: 3, a90: 8, auto30: null, ch: "Slack · 변경 담당자 확인", href: "/operations/configuration-baselines", desc: "기준선 외 포트 개방 변경을 즉시 감지해 보안·네트워크 담당자에게 변경 이력과 함께 알렸습니다." },
        { id: "rule.finops.idle_gpu", name: "유휴 GPU 장기 미사용", domain: "cost", auth: "observe", resource: "kr-batch-gpu01", icon: "/azure-icons/virtual-machine.svg", d1: 0, d7: 4, d30: 14, d90: 41, a1: 0, a7: 1, a30: 2, a90: 5, auto30: null, ch: "Slack · 월 $1,420 절감 후보", href: "/overview/cost-governance", desc: "14일 이상 사용률 5% 미만인 유휴 GPU 노드를 식별해 비용 절감 대상 알림을 전달했습니다." },
      ];
      const OUTCOME_PERIODS = {
        "1d": { label: "1일", scale: 0.05, samples: "58건", precision: "100%", validTxt: "유효 3 / 3건 · 오탐 0건", chChat: "2건 (평균 확인 2분)", chHil: "1건 (대기 1)", chPager: "0건", labels: ["00시", "04시", "08시", "12시", "16시", "20시", "현재"], detSeries: [1, 1, 2, 1, 2, 1, 1], alertSeries: [0, 0, 1, 0, 1, 0, 1], auto: { v: "75.0%", w: 75, d: "기준 대비 +27.0%p" }, human: { v: "3.4건", w: 14, d: "-81.1% 감소" }, mttr: { v: "5m 20s", w: 21, d: "-75.8% 단축" } },
        "7d": { label: "7일", scale: 0.28, samples: "312건", precision: "96.0%", validTxt: "유효 9 / 9건 · 오탐 0건", chChat: "5건 (평균 확인 3분)", chHil: "3건 (대기 1 · 승인 2)", chPager: "1건 (확인 완료)", labels: ["6일 전", "5일 전", "4일 전", "3일 전", "2일 전", "어제", "오늘"], detSeries: [6, 8, 7, 9, 8, 9, 8], alertSeries: [1, 1, 1, 2, 1, 2, 1], auto: { v: "73.1%", w: 73, d: "기준 대비 +25.1%p" }, human: { v: "3.8건", w: 15, d: "-78.9% 감소" }, mttr: { v: "5m 48s", w: 23, d: "-73.6% 단축" } },
        "30d": { label: "30일", scale: 1.0, samples: "1,280건", precision: "94.7%", validTxt: "유효 24 / 25건 · 오탐 1건", chChat: "13건 (평균 확인 3분)", chHil: "9건 (대기 2 · 승인 7)", chPager: "3건 (전원 확인 완료)", labels: ["30일 전", "25일 전", "20일 전", "15일 전", "10일 전", "5일 전", "오늘"], detSeries: [26, 30, 29, 34, 31, 32, 28], alertSeries: [3, 4, 3, 5, 4, 3, 3], auto: { v: "72.0%", w: 72, d: "기준 대비 +24.0%p" }, human: { v: "4.2건", w: 17, d: "-76.7% 감소" }, mttr: { v: "6m 12s", w: 25, d: "-71.8% 단축" } },
        "90d": { label: "90일", scale: 2.9, samples: "3,840건", precision: "93.8%", validTxt: "유효 63 / 67건 · 오탐 4건", chChat: "36건 (평균 확인 4분)", chHil: "22건 (승인 20 · 보류 2)", chPager: "9건 (전원 확인 완료)", labels: ["90일 전", "75일 전", "60일 전", "45일 전", "30일 전", "15일 전", "오늘"], detSeries: [82, 88, 91, 96, 85, 89, 84], alertSeries: [10, 11, 9, 12, 9, 8, 8], auto: { v: "69.0%", w: 69, d: "기준 대비 +21.0%p" }, human: { v: "5.1건", w: 21, d: "-71.7% 감소" }, mttr: { v: "7m 05s", w: 29, d: "-67.8% 단축" } },
      };
      let outPeriod = "30d";
      let outDomain = "all";
      let outSearch = "";

      function ruleCountsForPeriod(r, period) {
        const det = period === "1d" ? r.d1 : period === "7d" ? r.d7 : period === "90d" ? r.d90 : r.d30;
        const alt = period === "1d" ? r.a1 : period === "7d" ? r.a7 : period === "90d" ? r.a90 : r.a30;
        const autoN = r.auto30 === null ? null : Math.max(0, Math.round(r.auto30 * (OUTCOME_PERIODS[period]?.scale || 1)));
        const suppress = det > 0 ? Math.max(0, Math.round(((det - alt) / det) * 100)) : 100;
        return { det, alt, autoN, suppress };
      }

      function renderOutcomeTrend() {
        const p = OUTCOME_PERIODS[outPeriod] || OUTCOME_PERIODS["30d"];
        const set = (id, v) => { const el = document.getElementById(id); if (el) el.textContent = v; };
        const q = outSearch.trim().toLowerCase();
        const filtered = OUTCOME_RULES_BASE.filter((r) => {
          if (outDomain !== "all" && r.domain !== outDomain) return false;
          if (q && !(r.name.toLowerCase().includes(q) || r.id.toLowerCase().includes(q) || r.resource.toLowerCase().includes(q))) return false;
          return true;
        });

        let totDet = 0, totAlt = 0, totAuto = 0, totObsOnly = 0;
        const byDom = { sre: 0, sec: 0, cfg: 0, cost: 0 };
        filtered.forEach((r) => {
          const c = ruleCountsForPeriod(r, outPeriod);
          totDet += c.det;
          totAlt += c.alt;
          byDom[r.domain] = (byDom[r.domain] || 0) + c.det;
          if (c.autoN === null) totObsOnly += c.det;
          else totAuto += c.autoN;
        });
        const suppressPct = totDet > 0 ? (((totDet - totAlt) / totDet) * 100).toFixed(1) : "100.0";
        const obsShare = totDet > 0 ? ((totObsOnly / totDet) * 100).toFixed(1) : "0.0";

        set("ovOutKpiPeriodTag", p.label);
        set("ovOutKpiDetected", `${totDet.toLocaleString()}건`);
        set("ovOutKpiBreakdown", `SRE ${byDom.sre} · 보안 ${byDom.sec} · 설정 ${byDom.cfg} · 비용 ${byDom.cost}`);
        set("ovOutKpiAlerts", `${totAlt.toLocaleString()}건`);
        set("ovOutKpiSuppress", `노이즈 ${suppressPct}% 억제`);
        set("ovOutKpiAlertSplit", `중복·일시 알림 ${Math.max(0, totDet - totAlt)}건 자동 억제`);
        set("ovOutKpiPrecision", p.precision);
        set("ovOutKpiPrecMeta", p.validTxt);
        set("ovOutKpiAuto", totAuto > 0 ? `${totAuto.toLocaleString()}건` : "미실행");
        set("ovOutKpiAutoMeta", `감시 전용 ${totObsOnly}건은 변경 미실행`);
        set("ovOutRuleCountBadge", `${filtered.length}개 활성 규칙`);
        set("ovOutAlertSub", `${p.label} 동안 운영자에게 전달된 최우선 문제`);
        set("ovOutChChat", p.chChat);
        set("ovOutChHil", p.chHil);
        set("ovOutChPager", p.chPager);
        set("ovOutChShadow", `${obsShare}% (안전 관찰 우선)`);
        set("ovOutAutoTierMeta", `권한 부여 ${totAuto}건 기준 · 감시 전용 규칙 제외 · 정책 위반 0건`);
        set("ovOutcomeTrendTitle", `${p.label} 규칙 탐지 문제 vs 사람에게 보낸 핵심 알림`);

        set("ovCmpValAuto", p.auto.v);
        set("ovCmpDeltaAuto", p.auto.d);
        set("ovCmpValHuman", p.human.v);
        set("ovCmpDeltaHuman", p.human.d);
        set("ovCmpValMttr", p.mttr.v);
        set("ovCmpDeltaMttr", p.mttr.d);
        const barAuto = document.getElementById("ovCmpBarAuto");
        const barHuman = document.getElementById("ovCmpBarHuman");
        const barMttr = document.getElementById("ovCmpBarMttr");
        if (barAuto) barAuto.style.width = `${p.auto.w}%`;
        if (barHuman) barHuman.style.width = `${p.human.w}%`;
        if (barMttr) barMttr.style.width = `${p.mttr.w}%`;
        const metaEl = document.getElementById("ovOutcomeEvidenceMeta");
        if (metaEl) {
          const strongS = document.createElement("strong");
          strongS.textContent = String(p.samples || "");
          const monoS = document.createElement("span");
          monoS.className = "cell-mono";
          monoS.textContent = "실시간 감사 기록";
          metaEl.replaceChildren(
            document.createTextNode("표본 "),
            strongS,
            document.createTextNode(" · 출처 "),
            monoS,
            document.createTextNode(" · 감시 전용 + 승인 후 조치 우선")
          );
        }

        // Render Rule Outcomes Table (DOM API only)
        const tbody = document.getElementById("ovOutcomeRuleTbody");
        if (tbody) {
          const frag = document.createDocumentFragment();
          if (!filtered.length) {
            const tr = createEl("tr", "empty-row");
            const td = createEl("td", "", "선택한 영역·검색 조건에 해당하는 규칙 성과가 없습니다.");
            td.colSpan = 8;
            tr.appendChild(td);
            frag.appendChild(tr);
          } else {
            filtered.forEach((r) => {
              const c = ruleCountsForPeriod(r, outPeriod);
              const auth = OUTCOME_AUTH_META[r.auth];
              const dom = OUTCOME_DOMAIN_META[r.domain];
              const facts = `규칙명|${r.name};규칙 ID|${r.id};조치 권한|${auth.label};대표 리소스|${r.resource};${p.label} 탐지|${c.det}건;사람 핵심 알림|${c.alt}건 (노이즈 ${c.suppress}% 억제);자동 조치|${c.autoN === null ? "미실행 (감시 전용)" : `${c.autoN}건`}`;
              const tr = document.createElement("tr");
              tr.setAttribute("data-rule-id", r.id);
              tr.tabIndex = 0;

              const tdName = createEl("td", "cell-strong", r.name);
              tdName.setAttribute("data-tip", `규칙 ID: ${r.id} · 대표 리소스: ${r.resource}`);
              tr.appendChild(tdName);

              const tdDom = document.createElement("td");
              tdDom.appendChild(createEl("span", `cs-badge tone-${dom.tone}`, dom.label));
              tr.appendChild(tdDom);

              const tdAuth = document.createElement("td");
              const authBadge = createEl("span", `cs-badge tone-${auth.tone}`);
              authBadge.setAttribute("data-tip", auth.tip);
              authBadge.append(createEl("span", "cs-dot"), document.createTextNode(auth.label));
              tdAuth.appendChild(authBadge);
              tr.appendChild(tdAuth);

              tr.appendChild(createEl("td", "cell-mono", `${c.det}건`));
              tr.appendChild(createEl("td", "cell-mono cell-strong", `${c.alt}건`));
              tr.appendChild(createEl("td", "cell-mono", `${c.suppress}%`));

              const tdAuto = document.createElement("td");
              if (c.autoN === null) {
                const muted = createEl("span", "cell-muted", "-");
                muted.setAttribute("data-tip", "감시 전용 규칙: 변경 권한 없음");
                tdAuto.appendChild(muted);
              } else {
                tdAuto.appendChild(createEl("span", "cell-strong cell-mono", `${c.autoN}건`));
              }
              tr.appendChild(tdAuto);

              const tdAct = document.createElement("td");
              const btn = createEl("button", "cs-btn cs-btn-sm", "규칙 상세");
              btn.type = "button";
              setDrawerAttrs(btn, {
                itemId: `rule:${r.id}`,
                title: r.name,
                meta: `${dom.label} · ${auth.label} · ${p.label}`,
                facts,
                body: r.desc,
                href: safeRouteHref(r.href),
                hrefLabel: "관련 운영 화면 열기 →",
              });
              tdAct.appendChild(btn);
              tr.appendChild(tdAct);
              frag.appendChild(tr);
            });
          }
          tbody.replaceChildren(frag);
        }

        // Render Top 5 Core Human Escalations (DOM API only)
        const topBox = document.getElementById("ovOutcomeTopAlerts");
        if (topBox) {
          const topItems = [...filtered]
            .map((r) => ({ r, c: ruleCountsForPeriod(r, outPeriod) }))
            .filter((x) => x.c.alt > 0)
            .sort((a, b) => b.c.alt - a.c.alt)
            .slice(0, 5);
          set("ovOutTopAlertCount", `${topItems.length}건`);
          const topFrag = document.createDocumentFragment();
          if (!topItems.length) {
            const empty = createEl("div", "", "선택한 조건에서 사람에게 전송된 핵심 알림이 없습니다.");
            empty.style.fontSize = "12.5px";
            empty.style.color = "var(--cs-text-soft)";
            empty.style.padding = "8px 0";
            topFrag.appendChild(empty);
          } else {
            topItems.forEach(({ r, c }) => {
              const dom = OUTCOME_DOMAIN_META[r.domain];
              const auth = OUTCOME_AUTH_META[r.auth];
              const facts = `문제 유형|${r.name};대상 리소스|${r.resource};조치 권한|${auth.label};핵심 알림|${c.alt}건 (${p.label});전달 상태|${r.ch}`;
              const btn = createEl("button", "insp-action-item");
              btn.type = "button";
              btn.style.display = "grid";
              btn.style.gap = "4px";
              btn.style.textAlign = "left";
              btn.style.padding = "9px 10px";
              setDrawerAttrs(btn, {
                title: `${r.name} · ${r.resource}`,
                meta: `사람에게 보낸 핵심 알림 · ${p.label}`,
                facts,
                body: r.desc,
                href: safeRouteHref(r.href),
                hrefLabel: "관련 화면으로 이동 →",
              });
              const head = document.createElement("span");
              head.style.display = "flex";
              head.style.alignItems = "center";
              head.style.justifyContent = "space-between";
              head.style.gap = "6px";
              head.style.width = "100%";
              const iconRow = createEl("span", "ov-icon-row");
              const ico = createEl("img", "ov-az-ico");
              ico.src = safeRouteHref(r.icon, "/azure-icons/monitor.svg");
              ico.alt = "";
              ico.setAttribute("aria-hidden", "true");
              iconRow.append(ico, createEl("strong", "", r.name));
              head.append(iconRow, createEl("span", `cs-badge tone-${dom.tone}`, `${c.alt}건`));
              const sub = createEl("span", "", `${r.resource} · ${auth.label} · ${r.ch}`);
              sub.style.fontSize = "12px";
              sub.style.color = "var(--cs-text-soft)";
              btn.append(head, sub);
              topFrag.appendChild(btn);
            });
          }
          topBox.replaceChildren(topFrag);
        }

        // Render Combo SVG Chart: Bars = Detected Issues, Line + Dots = Core Human Alerts
        const svg = document.getElementById("ovOutcomeTrendSvg");
        if (!svg) return;
        svg.setAttribute("viewBox", "0 0 720 190");
        svg.setAttribute("data-orig-vb", "0 0 720 190");
        svg.setAttribute("data-orig-vbw", "720");
        svg.setAttribute("data-orig-vbh", "190");
        svg.style.height = "";
        svg.style.maxHeight = "";
        const ratio = OUTCOME_RULES_BASE.length ? Math.max(0.15, filtered.length / OUTCOME_RULES_BASE.length) : 1;
        const detS = p.detSeries.map((v) => Math.max(1, Math.round(v * ratio)));
        const altS = p.alertSeries.map((v) => Math.round(v * ratio));
        const maxY = Math.max(...detS, 6) * 1.18;
        const denomX = Math.max(1, detS.length - 1);
        const xs = detS.map((_, i) => 56 + (i / denomX) * 612);
        const barW = 34;
        const altCoords = altS.map((v, i) => ({ x: xs[i], y: 152 - (v / maxY) * 124, v }));
        const lineD = altCoords.map((c, i) => `${i === 0 ? "M" : "L"}${c.x.toFixed(1)} ${c.y.toFixed(1)}`).join(" ");
        const svgNs = "http://www.w3.org/2000/svg";
        const mkSvg = (tag, attrs, text) => {
          const el = document.createElementNS(svgNs, tag);
          if (attrs) Object.keys(attrs).forEach((k) => el.setAttribute(k, String(attrs[k])));
          if (text !== undefined) el.textContent = String(text);
          return el;
        };
        const frag = document.createDocumentFragment();
        frag.appendChild(mkSvg("line", { x1: 44, y1: 152, x2: 688, y2: 152, stroke: "var(--cs-hairline)" }));
        frag.appendChild(mkSvg("line", { x1: 44, y1: 90, x2: 688, y2: 90, stroke: "var(--cs-hairline-soft)", "stroke-dasharray": "3 4" }));
        frag.appendChild(mkSvg("line", { x1: 44, y1: 28, x2: 688, y2: 28, stroke: "var(--cs-hairline-soft)", "stroke-dasharray": "3 4" }));
        frag.appendChild(mkSvg("text", { x: 38, y: 156, "text-anchor": "end", fill: "var(--cs-text-soft)", "font-size": 12 }, "0"));
        frag.appendChild(mkSvg("text", { x: 38, y: 94, "text-anchor": "end", fill: "var(--cs-text-soft)", "font-size": 12 }, Math.round(maxY / 2)));
        frag.appendChild(mkSvg("text", { x: 38, y: 32, "text-anchor": "end", fill: "var(--cs-text-soft)", "font-size": 12 }, Math.round(maxY)));
        detS.forEach((v, i) => {
          const h = Math.max(4, (v / maxY) * 124);
          const y = 152 - h;
          frag.appendChild(mkSvg("rect", {
            x: (xs[i] - barW / 2).toFixed(1),
            y: y.toFixed(1),
            width: barW,
            height: h.toFixed(1),
            rx: 3,
            fill: "var(--sig-auto)",
            "fill-opacity": "0.38",
            "data-ut-title": `${p.labels[i]} · 규칙 탐지 문제`,
            "data-ut-val": `${v}건`,
            "data-ut-meta": `사람 핵심 알림 ${altS[i]}건 · 억제 ${Math.max(0, v - altS[i])}건`,
            "data-ut-tone": "live",
          }));
        });
        frag.appendChild(mkSvg("path", {
          d: lineD,
          fill: "none",
          stroke: "var(--sig-human)",
          "stroke-width": "2.2",
          "stroke-linecap": "round",
          "stroke-linejoin": "round",
        }));
        altCoords.forEach((c, i) => {
          frag.appendChild(mkSvg("circle", {
            cx: c.x.toFixed(1),
            cy: c.y.toFixed(1),
            r: "4.5",
            fill: "var(--sig-human)",
            stroke: "var(--cs-card)",
            "stroke-width": "1.5",
            "data-ut-title": `${p.labels[i]} · 사람에게 보낸 핵심 알림`,
            "data-ut-val": `${c.v}건`,
            "data-ut-meta": `규칙 탐지 ${detS[i]}건 중 선별 · 기간 ${p.label}`,
            "data-ut-tone": "human",
          }));
          frag.appendChild(mkSvg("text", {
            x: c.x.toFixed(1),
            y: 174,
            "text-anchor": "middle",
            fill: "var(--cs-text-soft)",
            "font-size": 12,
          }, p.labels[i]));
        });
        svg.replaceChildren(frag);
      }

      function syncOutcomeFiltersToUrl(usePush) {
        if (!window.FdaiUrlState || typeof window.FdaiUrlState.set !== "function") return;
        if (resolveActivePanelId() !== "operating-outcomes") return;
        window.FdaiUrlState.set({
          period: outPeriod && outPeriod !== "30d" ? outPeriod : null,
          domain: outDomain && outDomain !== "all" ? outDomain : null,
          q: String(outSearch || "").trim() || null,
        }, { push: Boolean(usePush) });
      }

      document.querySelectorAll("[data-out-period]").forEach((btn) => {
        btn.addEventListener("click", () => {
          const nextPeriod = btn.getAttribute("data-out-period") || "30d";
          const changed = outPeriod !== nextPeriod;
          outPeriod = nextPeriod;
          document.querySelectorAll("[data-out-period]").forEach((b) => {
            const on = b === btn;
            b.classList.toggle("is-active", on);
            b.setAttribute("aria-pressed", String(on));
          });
          syncOutcomeFiltersToUrl(changed);
          if (isLiveModeActive() && resolveActivePanelId() === "operating-outcomes") {
            hydrateActivePanel("operating-outcomes", { force: true });
          } else {
            renderOutcomeTrend();
          }
        });
      });
      let outDomainClickSeq = 0;
      const OUT_DOMAIN_LABELS = {
        all: "전체",
        sre: "SRE",
        sec: "보안",
        cfg: "설정·변경",
        cost: "비용",
      };

      document.querySelectorAll("[data-out-domain]").forEach((btn) => {
        btn.addEventListener("click", () => {
          const nextDom = btn.getAttribute("data-out-domain") || "all";
          const wasSameAll = nextDom === "all" && outDomain === "all";
          outDomain = nextDom;
          outDomainClickSeq += 1;
          if (nextDom === "all") {
            outSearch = "";
            const sInp = document.getElementById("ovOutcomeRuleSearch");
            if (sInp) sInp.value = "";
          }
          const domGroup = document.getElementById("ovOutcomeDomainGroup");
          if (domGroup) {
            domGroup.setAttribute("data-active-domain", outDomain);
            domGroup.setAttribute("data-filter-seq", String(outDomainClickSeq));
          }
          document.querySelectorAll("[data-out-domain]").forEach((b) => {
            const on = b === btn;
            b.classList.toggle("is-active", on);
            b.setAttribute("aria-pressed", String(on));
          });
          saveOvViewPrefs({ outDomain });
          syncOutcomeFiltersToUrl(!wasSameAll);
          updateOutcomeFilterChrome();
          if (isLiveModeActive()) {
            if (liveOutData) {
              applyLiveOutcomes(liveOutData);
              if (wasSameAll) hydrateActivePanel("operating-outcomes");
            } else {
              hydrateActivePanel("operating-outcomes");
            }
          } else {
            renderOutcomeTrend();
          }
        });
      });
      function updateOutcomeFilterChrome() {
        const hasSearch = Boolean(String(outSearch || "").trim());
        const clr = document.getElementById("ovOutSearchClear");
        if (clr) clr.hidden = !hasSearch;
        const rst = document.getElementById("ovOutResetFilterBtn");
        if (rst) {
          const count = (outDomain !== "all" ? 1 : 0) + (hasSearch ? 1 : 0);
          rst.hidden = count === 0;
          if (count > 0) {
            rst.textContent = `필터 ${count}개 · 필터 초기화 ×`;
          }
        }
      }
      const debouncedOutcomeSearch = ovDebounce(() => {
        updateOutcomeFilterChrome();
        syncOutcomeFiltersToUrl(false);
        if (isLiveModeActive()) {
          if (liveOutData) applyLiveOutcomes(liveOutData);
        } else {
          renderOutcomeTrend();
        }
      }, 240);
      document.getElementById("ovOutcomeRuleSearch")?.addEventListener("input", (e) => {
        outSearch = e.target.value || "";
        updateOutcomeFilterChrome();
        debouncedOutcomeSearch();
      });
      document.getElementById("ovOutcomeRuleSearch")?.addEventListener("keydown", (e) => {
        if (e.key === "Escape" && e.target.value) {
          e.target.value = "";
          outSearch = "";
          updateOutcomeFilterChrome();
          syncOutcomeFiltersToUrl(false);
          if (isLiveModeActive()) {
            if (liveOutData) applyLiveOutcomes(liveOutData);
          } else {
            renderOutcomeTrend();
          }
        }
      });
      document.getElementById("ovOutSearchClear")?.addEventListener("click", () => {
        const inp = document.getElementById("ovOutcomeRuleSearch");
        if (inp) { inp.value = ""; inp.focus(); }
        outSearch = "";
        updateOutcomeFilterChrome();
        syncOutcomeFiltersToUrl(false);
        if (isLiveModeActive()) {
          if (liveOutData) applyLiveOutcomes(liveOutData);
        } else {
          renderOutcomeTrend();
        }
      });
      document.getElementById("ovOutResetFilterBtn")?.addEventListener("click", () => {
        outDomain = "all";
        outSearch = "";
        saveOvViewPrefs({ outDomain: "all" });
        const inp = document.getElementById("ovOutcomeRuleSearch");
        if (inp) inp.value = "";
        document.querySelectorAll("[data-out-domain]").forEach((b) => {
          const on = b.getAttribute("data-out-domain") === "all";
          b.classList.toggle("is-active", on);
          b.setAttribute("aria-pressed", String(on));
        });
        updateOutcomeFilterChrome();
        syncOutcomeFiltersToUrl(false);
        if (typeof window.fdaiAnnounce === "function") {
          window.fdaiAnnounce("운영 성과 필터를 초기화했습니다.");
        }
        if (isLiveModeActive()) hydrateActivePanel("operating-outcomes", { force: true });
        else renderOutcomeTrend();
      });
      document.getElementById("ovOutcomeRuleTbody")?.addEventListener("click", (e) => {
        if (!(e.target instanceof Element)) return;
        if (e.target.closest("button")) return;
        const tr = e.target.closest("tr[data-rule-id]");
        tr?.querySelector("button[data-drawer-title]")?.click();
      });
      document.getElementById("ovOutcomeRuleTbody")?.addEventListener("keydown", (e) => {
        if (e.key !== "Enter" && e.key !== " ") return;
        if (!(e.target instanceof Element)) return;
        if (e.target.closest("button, a")) return;
        const tr = e.target.closest("tr[data-rule-id]");
        if (!tr) return;
        e.preventDefault();
        tr.querySelector("button[data-drawer-title]")?.click();
      });

      /* 4. Verticals: Interactive 3-Axis Scorecard Selection */
      const VERTICAL_DETAILS = {
        resilience: {
          title: "복원력 (Resilience) · 세부 성과 및 추이",
          desc: "SRE 장애 감지, 자동 복구, 카오스 롤백 검증 결과를 기준선과 대조합니다.",
          link: "/operations/incidents",
          linkText: "장애 대응 열기 →",
          metrics: [["관측 이벤트", "480건"], ["자동 해결", "358건 (74.6%)"], ["평균 복구(MTTR)", "5m 40s (-62%)"], ["미해결 리스크", "2건"]],
        },
        "change-safety": {
          title: "변경 안전 (Change Safety) · 세부 성과 및 추이",
          desc: "배포 변경 사전 모의검증, 안전 정책 위반 0건, 승인 기반 실행 결과를 비교합니다.",
          link: "/governance/promotion-gates",
          linkText: "자동화 적용 심사 열기 →",
          metrics: [["관측 이벤트", "510건"], ["자동 해결", "372건 (72.9%)"], ["변경 실패율", "0.8% (기준 4.5%)"], ["정책 위반", "0건"]],
        },
        "cost-governance": {
          title: "비용 거버넌스 (FinOps) · 세부 성과 및 추이",
          desc: "유휴 리소스 절감 후보($4,820/월)와 청구 검증 절감액($2,140/월)을 구분 추적합니다.",
          link: "/overview/cost-governance",
          linkText: "비용 거버넌스 열기 →",
          metrics: [["관측 이벤트", "254건"], ["절감 후보 (추정)", "$4,820 / 월"], ["청구 검증 (확정)", "$2,140 / 월"], ["유휴 리소스", "11개"]],
        },
      };
      let activeVerticalKey = "resilience";
      let vertSelectSeq = 0;
      const VERT_SHORT_LABELS = {
        resilience: "복원력",
        "change-safety": "변경 안전",
        "cost-governance": "비용 거버넌스",
      };

      function renderVerticalDetail(key, fromUserClick) {
        activeVerticalKey = key || "resilience";
        const shortLabel = VERT_SHORT_LABELS[activeVerticalKey] || activeVerticalKey;
        const d = isLiveModeActive()
          ? (liveVertDetails && liveVertDetails[activeVerticalKey]) || {
              title: `${shortLabel} · 실측 데이터 미측정`,
              desc: "Live 모드에서 아직 해당 영역의 실측 집계 응답을 받지 못했습니다. 예제 수치나 0으로 대체하지 않습니다.",
              link: "/overview/verticals",
              linkText: "실측 새로고침",
              metrics: [
                ["관측 이벤트", "미측정"],
                ["규칙 준수", "미측정"],
                ["기준선 위반", "미측정"],
                ["미해결 리스크", "미측정"],
              ],
            }
          : VERTICAL_DETAILS[activeVerticalKey];
        if (!d) return;
        const cardsWrap = document.getElementById("ovVerticalCards");
        if (cardsWrap) {
          cardsWrap.setAttribute("data-active-vertical", activeVerticalKey);
          cardsWrap.setAttribute("data-select-seq", String(vertSelectSeq));
        }
        const t = document.getElementById("ovVertDetailTitle");
        const desc = document.getElementById("ovVertDetailDesc");
        const lnk = document.getElementById("ovVertDetailLink");
        const strip = document.getElementById("ovVertMetricStrip");
        const badge = document.getElementById("ovVertSelectedBadge");
        const note = document.getElementById("ovVertFocusNote");
        if (t) t.textContent = d.title;
        if (desc) desc.textContent = d.desc;
        if (lnk) { lnk.setAttribute("href", safeRouteHref(d.link, "/overview")); lnk.textContent = d.linkText; }
        if (badge) {
          badge.textContent = fromUserClick ? `포커스: ${shortLabel} (#${vertSelectSeq})` : `선택: ${shortLabel}`;
        }
        if (note && fromUserClick) {
          const firstMetric = Array.isArray(d.metrics) && d.metrics[0] ? `${d.metrics[0][0]} ${d.metrics[0][1]}` : "";
          note.textContent = `선택된 영역: ${shortLabel}${firstMetric ? " · " + firstMetric : ""}: 하단 세부 지표 및 비교표 행이 강조되었습니다.`;
        }
        if (strip) {
          const frag = document.createDocumentFragment();
          (d.metrics || []).forEach(([k, v]) => {
            const box = createEl("div", "ov-fin-metric");
            box.appendChild(createEl("span", "", k));
            box.appendChild(createEl("strong", "", v));
            frag.appendChild(box);
          });
          strip.replaceChildren(frag);
        }
        const vertSec = document.querySelector('.panel-view[data-panel-id="verticals"]');
        if (vertSec) {
          const idxMap = { resilience: 0, "change-safety": 1, "cost-governance": 2 };
          const targetIdx = idxMap[activeVerticalKey];
          vertSec.querySelectorAll("table.cs-table tbody tr").forEach((tr, i) => {
            const matched = tr.getAttribute("data-vert-row")
              ? tr.getAttribute("data-vert-row") === activeVerticalKey
              : i === targetIdx;
            tr.classList.toggle("is-active", Boolean(matched));
          });
        }
      }
      document.querySelectorAll("[data-vert-key]").forEach((btn) => {
        btn.addEventListener("click", () => {
          const key = btn.getAttribute("data-vert-key") || "resilience";
          const changed = activeVerticalKey !== key;
          vertSelectSeq += 1;
          document.querySelectorAll("[data-vert-key]").forEach((b) => {
            const on = b === btn;
            b.classList.toggle("is-selected", on);
            b.setAttribute("aria-selected", String(on));
            b.setAttribute("aria-pressed", String(on));
          });
          if (window.FdaiUrlState && typeof window.FdaiUrlState.set === "function") {
            window.FdaiUrlState.set({ vertical: key !== "resilience" ? key : null, item: null }, { push: changed });
          } else {
            ovSetSelectedItem(`vertical:${key}`);
          }
          renderVerticalDetail(key, true);
        });
      });

      /* C100-031: Verticals card sort toggle (risk / name) & empty state sync */
      const VERT_RISK_ORDER = { resilience: 3, "change-safety": 2, "cost-governance": 1 };
      function sortVerticalCards(mode) {
        const wrap = document.getElementById("ovVerticalCards");
        if (!wrap) return;
        const cards = Array.from(wrap.querySelectorAll("[data-vert-key]"));
        cards.sort((a, b) => {
          if (mode === "name") {
            const na = (a.querySelector("strong")?.textContent || "").replace(/^\d+\.\s*/, "");
            const nb = (b.querySelector("strong")?.textContent || "").replace(/^\d+\.\s*/, "");
            return na.localeCompare(nb, "ko");
          }
          const ka = a.getAttribute("data-vert-key") || "";
          const kb = b.getAttribute("data-vert-key") || "";
          return (VERT_RISK_ORDER[kb] || 0) - (VERT_RISK_ORDER[ka] || 0);
        });
        const frag = document.createDocumentFragment();
        cards.forEach((c) => frag.appendChild(c));
        wrap.appendChild(frag);
        document.querySelectorAll("#ovVertSortGroup [data-vert-sort]").forEach((b) => {
          const on = (b.getAttribute("data-vert-sort") || "risk") === mode;
          b.classList.toggle("is-active", on);
          b.setAttribute("aria-pressed", String(on));
        });
        if (window.FdaiUrlState && typeof window.FdaiUrlState.set === "function") {
          window.FdaiUrlState.set({ vsort: mode !== "risk" ? mode : null });
        }
      }
      document.querySelectorAll("#ovVertSortGroup [data-vert-sort]").forEach((btn) => {
        btn.addEventListener("click", () => {
          sortVerticalCards(btn.getAttribute("data-vert-sort") || "risk");
        });
      });

      /* W2-026: Verticals domain filter chips (all/ops/security/cost) + FdaiUrlState sync */
      const VERT_DOMAIN_MAP = {
        all: ["resilience", "change-safety", "cost-governance"],
        ops: ["resilience"],
        security: ["change-safety"],
        cost: ["cost-governance"],
      };
      function applyVerticalDomainFilter(dom, opts) {
        const key = VERT_DOMAIN_MAP[dom] ? dom : "all";
        const allowed = VERT_DOMAIN_MAP[key];
        document.querySelectorAll("#ovVertDomainChips [data-vert-domain]").forEach((b) => {
          const on = (b.getAttribute("data-vert-domain") || "all") === key;
          b.classList.toggle("is-active", on);
          b.setAttribute("aria-pressed", String(on));
        });
        let visibleCards = 0;
        document.querySelectorAll("#ovVerticalCards [data-vert-key]").forEach((card) => {
          const vk = card.getAttribute("data-vert-key") || "";
          const show = allowed.includes(vk);
          card.hidden = !show;
          if (show) visibleCards += 1;
        });
        const emptyBox = document.getElementById("ovVertEmptyState");
        if (emptyBox) emptyBox.hidden = visibleCards > 0;
        if (!(opts && opts.fromUrl) && window.FdaiUrlState && typeof window.FdaiUrlState.set === "function") {
          window.FdaiUrlState.set({ vdom: key !== "all" ? key : null });
        }
      }
      document.querySelectorAll("#ovVertDomainChips [data-vert-domain]").forEach((btn) => {
        btn.addEventListener("click", () => {
          applyVerticalDomainFilter(btn.getAttribute("data-vert-domain") || "all");
        });
      });

      /* W2-027: Cost Governance Spend sort toggle (amount/name) + currency normalization */
      function sortCostSpendRows(mode) {
        const list = document.getElementById("ovSpendList");
        if (!list) return;
        const rows = Array.from(list.querySelectorAll(".ov-spend-row"));
        const parseNum = (txt) => {
          const m = String(txt || "").replace(/,/g, "").match(/-?\d+(?:\.\d+)?/);
          return m ? Number(m[0]) : -1;
        };
        rows.sort((a, b) => {
          if (mode === "name") {
            const na = (a.querySelector("span:first-child")?.textContent || "").trim();
            const nb = (b.querySelector("span:first-child")?.textContent || "").trim();
            return na.localeCompare(nb, "ko");
          }
          const va = parseNum(a.querySelector(".ov-bar-val")?.textContent);
          const vb = parseNum(b.querySelector(".ov-bar-val")?.textContent);
          return vb - va;
        });
        const frag = document.createDocumentFragment();
        rows.forEach((r) => {
          const valEl = r.querySelector(".ov-bar-val");
          if (valEl && !valEl.textContent.trim()) valEl.textContent = "미측정";
          frag.appendChild(r);
        });
        list.replaceChildren(frag);
        document.querySelectorAll("#ovCostSpendSortGroup [data-cost-sort]").forEach((b) => {
          const on = (b.getAttribute("data-cost-sort") || "amount") === mode;
          b.classList.toggle("is-active", on);
          b.setAttribute("aria-pressed", String(on));
        });
      }
      document.querySelectorAll("#ovCostSpendSortGroup [data-cost-sort]").forEach((btn) => {
        btn.addEventListener("click", () => {
          sortCostSpendRows(btn.getAttribute("data-cost-sort") || "amount");
        });
      });

      /* W2-028: LLM Cost summary JSON copy */
      document.getElementById("ovLlmCopyJsonBtn")?.addEventListener("click", () => {
        const getTxt = (id) => (document.getElementById(id)?.textContent || "").trim() || "미측정";
        ovCopyJsonSafe({
          panel: "llm-cost",
          mode: isLiveModeActive() ? "live" : "sample",
          range: activeLlmRange,
          t0_share: getTxt("ovLlmKpiT0"),
          daily_estimated_cost: getTxt("ovLlmKpiCost"),
          cache_hit_rate: getTxt("ovLlmKpiCache"),
          budget_status: getTxt("ovLlmBudgetWarnBadge"),
          tiers: {
            T0: getTxt("ovLlmTierT0"),
            T1: getTxt("ovLlmTierT1"),
            T2: getTxt("ovLlmTierT2"),
          },
        }, "AI 모델 비용 요약 JSON");
      });

      /* W3-022: Save current dashboard/overview view via fdaiSavedViews */
      document.getElementById("ovSaveViewBtn")?.addEventListener("click", () => {
        const panel = resolveActivePanelId();
        const sub = resState.sub && resState.sub !== "all" ? resState.sub : "전체 구독";
        const win = activeDashWindow || "15m";
        const defaultName = `${panel} · ${win} · ${sub}`;
        if (window.fdaiSavedViews && typeof window.fdaiSavedViews.save === "function") {
          window.fdaiSavedViews.save(defaultName);
        } else {
          try {
            const key = "fdai_overview_saved_views_v1";
            const list = JSON.parse(window.localStorage.getItem(key) || "[]");
            list.unshift({ name: defaultName, url: location.pathname + location.search, savedAt: new Date().toISOString() });
            window.localStorage.setItem(key, JSON.stringify(list.slice(0, 20)));
            if (window.fdaiShowToast) window.fdaiShowToast(`보기 저장 완료: ${defaultName}`);
          } catch (_e) { window.__fdaiReportDiag?.("overview", _e); }
        }
        if (typeof window.fdaiPushActivity === "function") {
          window.fdaiPushActivity("전체 현황 보기 저장", defaultName, location.pathname + location.search);
        }
      });

      /* W3-025: Operating Outcomes Markdown summary copy */
      document.getElementById("ovOutCopyMdBtn")?.addEventListener("click", () => {
        const getTxt = (id) => (document.getElementById(id)?.textContent || "").trim() || "미측정";
        const md = [
          `## FDAI 운영 성과 요약 (${getTxt("ovOutKpiPeriodTag")})`,
          `- 규칙 탐지 문제: **${getTxt("ovOutKpiDetected")}** (${getTxt("ovOutKpiBreakdown")})`,
          `- 사람에게 보낸 핵심 알림: **${getTxt("ovOutKpiAlerts")}** (${getTxt("ovOutKpiSuppress")})`,
          `- 핵심 알림 정밀도: **${getTxt("ovOutKpiPrecision")}** (${getTxt("ovOutKpiPrecMeta")})`,
          `- 자율 해결 (권한 부여 범위): **${getTxt("ovOutKpiAuto")}**`,
        ].join("\n");
        if (typeof window.fdaiCopyText === "function") {
          window.fdaiCopyText(md, "운영 성과 마크다운 요약");
        } else if (navigator.clipboard && typeof navigator.clipboard.writeText === "function") {
          navigator.clipboard.writeText(md).then(() => {
            if (window.fdaiShowToast) window.fdaiShowToast("운영 성과 마크다운 요약 복사 완료");
          }).catch((_e) => { window.__fdaiReportDiag?.("overview", _e); });
        }
      });

      /* W3-026: Control-Assurance guard search + Esc reset */
      const ctrlSearchInp = document.getElementById("ovCtrlGuardSearch");
      const ctrlSearchClr = document.getElementById("ovCtrlGuardSearchClear");
      const ctrlResetBtn = document.getElementById("ovCtrlResetFilterBtn");
      function updateCtrlFilterResetChrome() {
        if (!ctrlResetBtn) return;
        const hasQ = Boolean(String(ctrlSearchInp?.value || "").trim());
        const unmetOn = document.getElementById("ovCtrlUnmetChip")?.getAttribute("aria-pressed") === "true";
        const count = (hasQ ? 1 : 0) + (unmetOn ? 1 : 0);
        ctrlResetBtn.hidden = count === 0;
        if (count > 0) ctrlResetBtn.textContent = `필터 ${count}개 · 필터 초기화 ×`;
      }
      function filterControlGuards(rawQ) {
        const q = String(rawQ || "").trim().toLowerCase();
        if (ctrlSearchClr) ctrlSearchClr.hidden = !q;
        let visible = 0;
        document.querySelectorAll('.panel-view[data-panel-id="control-assurance"] .ov-guard-row').forEach((row) => {
          const txt = (row.textContent || "").toLowerCase();
          const code = (row.getAttribute("data-guard-code") || "").toLowerCase();
          const show = !q || txt.includes(q) || code.includes(q);
          row.hidden = !show;
          if (show) {
            visible += 1;
            if (q && typeof window.fdaiHighlightText === "function") window.fdaiHighlightText(row, q);
          }
        });
        updateCtrlFilterResetChrome();
        const meta = document.getElementById("ovCtrlGuardMeta");
        if (meta && q) {
          setInlineStatus(meta, visible > 0 ? "live" : "sre", `검색 결과 ${visible}건`);
          if (typeof window.fdaiAnnounce === "function") {
            window.fdaiAnnounce(`안전 통제 가드 검색 결과 ${visible}건`);
          }
        }
      }
      ctrlSearchInp?.addEventListener("input", (ev) => filterControlGuards(ev.target.value));
      ctrlSearchInp?.addEventListener("keydown", (ev) => {
        if (ev.key === "Escape") {
          ctrlSearchInp.value = "";
          filterControlGuards("");
        }
      });
      ctrlSearchClr?.addEventListener("click", () => {
        if (ctrlSearchInp) { ctrlSearchInp.value = ""; ctrlSearchInp.focus(); }
        filterControlGuards("");
      });
      ctrlResetBtn?.addEventListener("click", () => {
        if (ctrlSearchInp) ctrlSearchInp.value = "";
        const unmetBtn = document.getElementById("ovCtrlUnmetChip");
        if (unmetBtn && unmetBtn.getAttribute("aria-pressed") === "true") {
          unmetBtn.click();
        }
        filterControlGuards("");
        if (typeof window.fdaiAnnounce === "function") {
          window.fdaiAnnounce("안전 통제 필터를 초기화했습니다.");
        }
      });
      document.getElementById("ovCtrlUnmetChip")?.addEventListener("click", () => {
        window.requestAnimationFrame(updateCtrlFilterResetChrome);
      });

      /* W3-027: Verticals selected detail JSON safe copy + fdaiPushActivity */
      document.getElementById("ovVertCopyJsonBtn")?.addEventListener("click", () => {
        const title = (document.getElementById("ovVertDetailTitle")?.textContent || "").trim();
        const desc = (document.getElementById("ovVertDetailDesc")?.textContent || "").trim();
        const metrics = Array.from(document.querySelectorAll("#ovVertMetricStrip .ov-fin-metric")).map((el) => ({
          label: (el.querySelector("span")?.textContent || "").trim(),
          value: (el.querySelector("strong")?.textContent || "").trim() || "미측정",
        }));
        ovCopyJsonSafe({
          panel: "verticals",
          vertical: activeVerticalKey,
          title,
          description: desc,
          metrics,
        }, "영역별 성과 상세 JSON");
        if (typeof window.fdaiPushActivity === "function") {
          window.fdaiPushActivity("영역별 성과 상세 복사", `${activeVerticalKey} · ${title}`, location.pathname + location.search);
        }
      });

      /* W3-028: Cost Governance anomaly-only quick filter chip */
      let costAnomalyOnly = false;
      document.getElementById("ovCostAnomalyChip")?.addEventListener("click", (ev) => {
        const btn = ev.currentTarget;
        costAnomalyOnly = !costAnomalyOnly;
        btn.classList.toggle("is-active", costAnomalyOnly);
        btn.setAttribute("aria-pressed", String(costAnomalyOnly));
        document.querySelectorAll('.panel-view[data-panel-id="cost-governance"] .kanban-card').forEach((card) => {
          const isAnomaly = Boolean(card.querySelector(".tone-sre, .tone-human, .tone-sec"));
          card.hidden = costAnomalyOnly && !isAnomaly;
        });
        document.querySelectorAll("#tbl-cost-eff tbody tr:not(.empty-row)").forEach((tr) => {
          const tone = tr.getAttribute("data-row-tone") || "";
          const isAnomaly = tone === "sre" || tone === "human" || tone === "sec";
          tr.hidden = costAnomalyOnly && !isAnomaly;
        });
      });

      /* W3-029: LLM Cost table column picker + search highlight */
      const llmTblInit = document.getElementById("tbl-llm-models");
      if (llmTblInit && typeof window.fdaiAttachColumnPicker === "function") {
        window.fdaiAttachColumnPicker(llmTblInit, "overview:llm-models");
      }
      document.querySelector('[data-table-search="tbl-llm-models"]')?.addEventListener("input", (ev) => {
        const q = String(ev.target.value || "").trim();
        const tbody = document.querySelector("#tbl-llm-models tbody");
        if (tbody && q && typeof window.fdaiHighlightText === "function") {
          window.requestAnimationFrame(() => window.fdaiHighlightText(tbody, q));
        }
      });

      /* Wave 4: Shared JSONL export helper (fdaiExportJsonl preferred, Blob fallback) */
      function ovExportJsonlSafe(rows, filename) {
        const list = Array.isArray(rows) ? rows : [];
        if (typeof window.fdaiExportJsonl === "function") {
          window.fdaiExportJsonl(list, filename);
          return;
        }
        const text = list.map((r) => JSON.stringify(r)).join("\n") + (list.length ? "\n" : "");
        const blob = new Blob([text], { type: "application/x-ndjson;charset=utf-8;" });
        const url = URL.createObjectURL(blob);
        const a = document.createElement("a");
        a.href = url;
        a.download = filename;
        document.body.appendChild(a);
        a.click();
        a.remove();
        window.setTimeout(() => URL.revokeObjectURL(url), 1000);
        if (window.fdaiShowToast) window.fdaiShowToast(`${filename} (${list.length}건) 내보내기 완료`);
      }

      /* W4-023: Executive Brief export button */
      document.getElementById("ovExecBriefBtn")?.addEventListener("click", () => {
        if (typeof window.fdaiExportExecutiveBrief === "function") {
          window.fdaiExportExecutiveBrief();
          return;
        }
        const panel = resolveActivePanelId();
        const sub = resState.sub && resState.sub !== "all" ? resState.sub : "전체 구독";
        const brief = `# FDAI Executive Brief (${panel})\n- Scope: ${sub}\n- Mode: ${isLiveModeActive() ? "Live" : "Sample"}\n- Captured: ${new Date().toISOString()}`;
        if (typeof window.fdaiCopyText === "function") window.fdaiCopyText(brief, "Executive Brief");
      });

      /* W4-024: dashboard-v2 JSONL export */
      document.getElementById("ovResJsonlBtn")?.addEventListener("click", () => {
        const items = activeResourceList().map((r) => ({
          id: r.id || r.name || "",
          name: r.name || r.id || "",
          type: r.resource_type || r.type || "",
          subscription: r.sub || "",
          resource_group: r.rg || "",
          lens: resState.lens || "resource",
          axis_state: humanizeResourceAxis(resState.lens, r),
          status: r.statusLabel || r.status || "미측정",
        }));
        ovExportJsonlSafe(items, `fdai-resources-${resState.lens || "resource"}.jsonl`);
      });

      /* W4-027: control-assurance unmet-only quick filter chip */
      let ctrlUnmetOnly = false;
      document.getElementById("ovCtrlUnmetChip")?.addEventListener("click", (ev) => {
        const btn = ev.currentTarget;
        ctrlUnmetOnly = !ctrlUnmetOnly;
        btn.classList.toggle("is-active", ctrlUnmetOnly);
        btn.setAttribute("aria-pressed", String(ctrlUnmetOnly));
        let visible = 0;
        document.querySelectorAll('.panel-view[data-panel-id="control-assurance"] .ov-guard-row').forEach((row) => {
          const isUnmet = row.classList.contains("is-unmeasured") || Boolean(row.querySelector(".tone-sre, .tone-sec, .tone-human"));
          const show = !ctrlUnmetOnly || isUnmet;
          row.hidden = !show;
          if (show) visible += 1;
        });
        const meta = document.getElementById("ovCtrlGuardMeta");
        if (meta) {
          setInlineStatus(meta, ctrlUnmetOnly ? "sre" : "live", ctrlUnmetOnly ? `미충족·주의 ${visible}건` : "전체 가드 표시");
        }
      });

      /* W4-028: verticals comparison Markdown summary copy */
      document.getElementById("ovVertCopyMdBtn")?.addEventListener("click", () => {
        const rows = Array.from(document.querySelectorAll("#tbl-ov-verticals tbody tr:not(.empty-row)"));
        const mdLines = ["| 운영 영역 | 관측 이벤트 | 자동 해결 | 자동률 | 미해결 리스크 | 월간 절감 |", "|---|---:|---:|---:|---:|---:|"];
        rows.forEach((tr) => {
          const cells = Array.from(tr.querySelectorAll("td")).slice(0, 6).map((td) => (td.textContent || "").trim() || "미측정");
          if (cells.length) mdLines.push(`| ${cells.join(" | ")} |`);
        });
        const md = mdLines.join("\n");
        if (typeof window.fdaiCopyText === "function") {
          window.fdaiCopyText(md, "영역별 비교 마크다운");
        } else if (navigator.clipboard && typeof navigator.clipboard.writeText === "function") {
          navigator.clipboard.writeText(md).then(() => {
            if (window.fdaiShowToast) window.fdaiShowToast("영역별 비교 마크다운 복사 완료");
          }).catch((_e) => { window.__fdaiReportDiag?.("overview", _e); });
        }
      });

      /* W4-029: cost-governance subscription spend JSONL export */
      document.getElementById("ovCostSpendJsonlBtn")?.addEventListener("click", () => {
        const subScope = document.getElementById("ovCostBudgetSelect")?.value || resState.sub || "all";
        const rows = Array.from(document.querySelectorAll("#ovSpendList .ov-spend-row")).map((row) => ({
          subscription: subScope,
          service_group: (row.querySelector("span:first-child")?.textContent || "").trim() || "미분류",
          amount: (row.querySelector(".ov-bar-val")?.textContent || "").trim() || "미측정",
          mode: isLiveModeActive() ? "live" : "sample",
        }));
        ovExportJsonlSafe(rows.length ? rows : [{ subscription: subScope, service_group: "미수집", amount: "미측정" }], `fdai-cost-spend-${subScope}.jsonl`);
      });

      /* W4-030: llm-cost Executive Brief summary copy + table row keyboard accessibility */
      document.getElementById("ovLlmBriefBtn")?.addEventListener("click", () => {
        const getTxt = (id) => (document.getElementById(id)?.textContent || "").trim() || "미측정";
        const brief = [
          `## AI 모델 비용 Executive Brief (${activeLlmRange})`,
          `- T0 무토큰 처리율: **${getTxt("ovLlmKpiT0")}**`,
          `- 일평균 모델 비용: **${getTxt("ovLlmKpiCost")}** (${getTxt("ovLlmBudgetWarnBadge")})`,
          `- 프롬프트 캐시 적중률: **${getTxt("ovLlmKpiCache")}**`,
          `- 계층 분배: T0(${getTxt("ovLlmTierT0")}) · T1(${getTxt("ovLlmTierT1")}) · T2(${getTxt("ovLlmTierT2")})`,
        ].join("\n");
        if (typeof window.fdaiCopyText === "function") {
          window.fdaiCopyText(brief, "AI 모델 비용 Brief");
        } else if (navigator.clipboard && typeof navigator.clipboard.writeText === "function") {
          navigator.clipboard.writeText(brief).then(() => {
            if (window.fdaiShowToast) window.fdaiShowToast("AI 모델 비용 Brief 복사 완료");
          }).catch((_e) => { window.__fdaiReportDiag?.("overview", _e); });
        }
      });
      document.getElementById("tbl-llm-models")?.addEventListener("keydown", (ev) => {
        if (ev.key !== "Enter" && ev.key !== " ") return;
        const tr = ev.target && ev.target.closest ? ev.target.closest("tbody tr:not(.empty-row)") : null;
        if (!tr || ev.target.tagName === "BUTTON") return;
        const btn = tr.querySelector("button[data-drawer-title]");
        if (btn) {
          ev.preventDefault();
          btn.click();
        }
      });

      /* W5-022: Dashboard/Overview scratchpad snapshot button */
      function ovAppendScratchpad(title, summary) {
        if (window.fdaiScratchpad && typeof window.fdaiScratchpad.appendSnapshot === "function") {
          window.fdaiScratchpad.appendSnapshot(title, summary);
        } else {
          try {
            const key = "fdai_operator_scratchpad_fallback_v1";
            const prev = window.localStorage.getItem(key) || "";
            window.localStorage.setItem(key, `${prev}\n[${new Date().toISOString()}] ${title}\n${summary}\n`);
            if (window.fdaiShowToast) window.fdaiShowToast(`${title} 메모장 저장 완료`);
          } catch (_e) { window.__fdaiReportDiag?.("overview", _e); }
        }
        if (typeof window.fdaiPushActivity === "function") {
          window.fdaiPushActivity(title, summary.slice(0, 120), location.pathname + location.search);
        }
      }
      document.getElementById("ovScratchpadBtn")?.addEventListener("click", () => {
        const panel = resolveActivePanelId();
        const sub = resState.sub && resState.sub !== "all" ? resState.sub : "전체 구독";
        const kpis = Array.from(document.querySelectorAll('.panel-view[data-panel-id="dashboard"] .kpi-card')).map((c) => {
          const lbl = (c.querySelector(".kpi-label")?.textContent || "").trim();
          const val = (c.querySelector(".kpi-val")?.textContent || "").trim() || "미측정";
          return `${lbl}: ${val}`;
        }).join(" · ");
        ovAppendScratchpad(`전체 현황 스냅샷 (${panel})`, `스코프: ${sub} | ${kpis || "대시보드 요약"}`);
      });

      /* W5-024: Operating Outcomes print view + activity log */
      document.getElementById("ovOutPrintBtn")?.addEventListener("click", () => {
        if (typeof window.fdaiPushActivity === "function") {
          window.fdaiPushActivity("운영 성과 인쇄", (document.getElementById("ovOutKpiPeriodTag")?.textContent || "30일").trim(), location.pathname + location.search);
        }
        if (typeof window.fdaiPrintView === "function") {
          window.fdaiPrintView();
        } else if (typeof window.print === "function") {
          window.print();
        }
      });

      /* W5-025: Control-Assurance summary scratchpad snapshot */
      document.getElementById("ovCtrlScratchpadBtn")?.addEventListener("click", () => {
        const bannerTxt = (document.querySelector('.panel-view[data-panel-id="control-assurance"] .ov-banner strong')?.textContent || "").trim() || "안전 통제 현황";
        const guards = Array.from(document.querySelectorAll('.panel-view[data-panel-id="control-assurance"] .ov-guard-row')).map((r) => {
          const t = (r.querySelector(".ov-guard-title")?.textContent || "").trim();
          const b = (r.querySelector(".cs-badge")?.textContent || "").trim() || "미측정";
          return `${t}(${b})`;
        }).join(", ");
        ovAppendScratchpad("안전 통제 현황 요약", `${bannerTxt} | ${guards}`);
      });

      /* W5-026: Verticals card grid ArrowLeft/ArrowRight/Home/End keyboard focus navigation */
      document.getElementById("ovVerticalCards")?.addEventListener("keydown", (ev) => {
        if (ev.key !== "ArrowLeft" && ev.key !== "ArrowRight" && ev.key !== "Home" && ev.key !== "End") return;
        const cards = Array.from(document.querySelectorAll("#ovVerticalCards [data-vert-key]")).filter((c) => !c.hidden);
        const idx = cards.indexOf(document.activeElement);
        if (idx < 0 || !cards.length) return;
        ev.preventDefault();
        const nextIdx = ev.key === "Home" ? 0
          : ev.key === "End" ? cards.length - 1
            : ev.key === "ArrowRight" ? (idx + 1) % cards.length
              : (idx - 1 + cards.length) % cards.length;
        cards[nextIdx].focus();
      });

      /* W6-023: Dashboard Shift Handover (.md) download */
      document.getElementById("ovShiftHandoverBtn")?.addEventListener("click", () => {
        if (window.fdaiShiftHandover && typeof window.fdaiShiftHandover.download === "function") {
          window.fdaiShiftHandover.download();
        } else {
          const panel = resolveActivePanelId();
          const sub = resState.sub && resState.sub !== "all" ? resState.sub : "전체 구독";
          const md = `# FDAI Shift Handover (${panel})\n- Scope: ${sub}\n- Time: ${ovFormatTimestamp(new Date().toISOString())}\n`;
          const blob = new Blob([md], { type: "text/markdown;charset=utf-8;" });
          const url = URL.createObjectURL(blob);
          const a = document.createElement("a");
          a.href = url;
          a.download = `fdai-shift-handover-${panel}.md`;
          document.body.appendChild(a);
          a.click();
          a.remove();
          window.setTimeout(() => URL.revokeObjectURL(url), 1000);
          if (window.fdaiShowToast) window.fdaiShowToast("교대 핸드오버 (.md) 다운로드 완료");
        }
        if (typeof window.fdaiPushActivity === "function") {
          window.fdaiPushActivity("교대 핸드오버 내보내기", resolveActivePanelId(), location.pathname + location.search);
        }
      });

      /* W6-025: Operating Outcomes handover & scratchpad snapshot linkage */
      document.getElementById("ovOutHandoverSnapBtn")?.addEventListener("click", () => {
        const getTxt = (id) => (document.getElementById(id)?.textContent || "").trim() || "미측정";
        const summary = `기간 ${getTxt("ovOutKpiPeriodTag")} | 탐지 ${getTxt("ovOutKpiDetected")} · 핵심 알림 ${getTxt("ovOutKpiAlerts")} (${getTxt("ovOutKpiSuppress")}) · 정밀도 ${getTxt("ovOutKpiPrecision")} · 자율 해결 ${getTxt("ovOutKpiAuto")}`;
        ovAppendScratchpad("운영 성과 핸드오버 스냅샷", summary);
      });

      /* Wave 7: Shared Runbook Checklist helper (fdaiRunbookChecklist.add preferred, fdai_* fallback) */
      function ovAddChecklistItem(title, href) {
        const targetHref = href || (location.pathname + location.search);
        if (window.fdaiRunbookChecklist && typeof window.fdaiRunbookChecklist.add === "function") {
          window.fdaiRunbookChecklist.add(title, targetHref);
        } else {
          try {
            const key = "fdai_overview_checklist_fallback_v1";
            const items = JSON.parse(window.localStorage.getItem(key) || "[]");
            items.unshift({ title, href: targetHref, addedAt: new Date().toISOString() });
            window.localStorage.setItem(key, JSON.stringify(items.slice(0, 50)));
            if (window.fdaiShowToast) window.fdaiShowToast(`체크리스트 등록 완료: ${title}`);
          } catch (_e) { window.__fdaiReportDiag?.("overview", _e); }
        }
        if (typeof window.fdaiPushActivity === "function") {
          window.fdaiPushActivity("체크리스트 등록", title, targetHref);
        }
      }

      /* W7-022: Dashboard War Room bar toggle */
      document.getElementById("ovWarRoomBtn")?.addEventListener("click", (ev) => {
        const btn = ev.currentTarget;
        if (window.fdaiWarRoom && typeof window.fdaiWarRoom.toggle === "function") {
          window.fdaiWarRoom.toggle();
          const root = document.getElementById("fdaiShellRoot");
          const active = root ? root.getAttribute("data-war-room") === "1" : btn.getAttribute("aria-pressed") !== "true";
          btn.setAttribute("aria-pressed", String(active));
          btn.classList.toggle("is-active", active);
        } else {
          const root = document.getElementById("fdaiShellRoot");
          const next = !(root && root.getAttribute("data-war-room") === "1");
          if (root) root.setAttribute("data-war-room", next ? "1" : "0");
          btn.setAttribute("aria-pressed", String(next));
          btn.classList.toggle("is-active", next);
          if (window.fdaiShowToast) window.fdaiShowToast(next ? "워룸 바 활성화" : "워룸 바 해제");
        }
      });

      /* W7-023: dashboard-v2 anomalous resource one-click checklist add */
      document.getElementById("ovResChecklistBtn")?.addEventListener("click", () => {
        const inspName = (document.getElementById("ovInspName")?.textContent || "").trim();
        const inspBadge = (document.getElementById("ovInspBadge")?.textContent || "").trim();
        const anomaly = activeResourceList().find((r) => r.status === "sre" || r.status === "sec" || r.status === "delayed");
        const target = inspName || (anomaly && (anomaly.name || anomaly.id)) || "이상 리소스 점검";
        ovAddChecklistItem(`[리소스] ${target}${inspBadge ? " (" + inspBadge + ")" : ""}`, "/overview/dashboard-v2");
      });

      /* W7-024: operating-outcomes under-target metric checklist add */
      document.getElementById("ovOutChecklistBtn")?.addEventListener("click", () => {
        const period = (document.getElementById("ovOutKpiPeriodTag")?.textContent || "30일").trim();
        const prec = (document.getElementById("ovOutKpiPrecision")?.textContent || "미측정").trim();
        const alerts = (document.getElementById("ovOutKpiAlerts")?.textContent || "미측정").trim();
        ovAddChecklistItem(`[운영 성과] ${period} 핵심 알림 ${alerts} · 정밀도 ${prec} 점검`, "/overview/operating-outcomes");
      });

      /* W7-025: control-assurance unmet guard one-click checklist add */
      document.getElementById("ovCtrlChecklistBtn")?.addEventListener("click", () => {
        const unmetRows = Array.from(document.querySelectorAll('.panel-view[data-panel-id="control-assurance"] .ov-guard-row'))
          .filter((r) => r.classList.contains("is-unmeasured") || r.querySelector(".tone-sre, .tone-sec, .tone-human"));
        const firstTitle = unmetRows[0] ? (unmetRows[0].querySelector(".ov-guard-title")?.textContent || "").trim() : "안전 통제 가드 점검";
        const suffix = unmetRows.length > 1 ? ` 외 ${unmetRows.length - 1}건` : "";
        ovAddChecklistItem(`[안전 통제] ${firstTitle}${suffix}`, "/overview/control-assurance");
      });

      /* W7-026: verticals risk summary checklist & war-room linkage */
      document.getElementById("ovVertChecklistBtn")?.addEventListener("click", () => {
        const title = (document.getElementById("ovVertDetailTitle")?.textContent || activeVerticalKey).trim();
        ovAddChecklistItem(`[영역 리스크] ${title} 미해결 리스크 점검`, `/overview/verticals?vertical=${encodeURIComponent(activeVerticalKey)}`);
      });

      /* W7-027: cost-governance cost spike item checklist add */
      document.getElementById("ovCostChecklistBtn")?.addEventListener("click", () => {
        const subScope = document.getElementById("ovCostBudgetSelect")?.value || resState.sub || "all";
        const observed = (document.getElementById("ovCostObserved")?.textContent || "미측정").trim();
        ovAddChecklistItem(`[비용 급증] ${subScope} 관측 비용(${observed}) · 유휴 절감 검토`, "/overview/cost-governance");
      });
      document.querySelector('[data-table-search="tbl-ov-verticals"]')?.addEventListener("input", () => {
        window.requestAnimationFrame(() => {
          const emptyRow = document.querySelector('[data-empty-row="tbl-ov-verticals"]');
          const emptyBox = document.getElementById("ovVertEmptyState");
          if (emptyBox && emptyRow) emptyBox.hidden = emptyRow.hidden;
        });
      });

      /* C100-032: Cost Governance Spend CSV Export (with 미측정 explicit) */
      document.getElementById("ovCostSpendCsvBtn")?.addEventListener("click", () => {
        const rows = Array.from(document.querySelectorAll("#ovSpendList .ov-spend-row"));
        const safe = window.fdaiV4Table?.csvSafeCell || csvSafeCell;
        const subScope = document.getElementById("ovCostBudgetSelect")?.value || resState.sub || "all";
        const lines = [["구독 범위", "서비스 그룹", "금액 / 규모", "통화 · 측정 상태"].map(safe).join(",")];
        if (!rows.length) {
          lines.push([subScope, "미수집", "미측정", "미측정"].map(safe).join(","));
        } else {
          rows.forEach((row) => {
            const label = (row.querySelector("span:first-child")?.textContent || "").trim() || "미분류";
            const val = (row.querySelector(".ov-bar-val")?.textContent || "").trim() || "미측정";
            const hasCurrency = /[$₩€£]|USD|KRW/i.test(val);
            lines.push([subScope, label, val, hasCurrency ? "측정됨" : "통화 미측정"].map(safe).join(","));
          });
        }
        const blob = new Blob(["\uFEFF" + lines.join("\n")], { type: "text/csv;charset=utf-8;" });
        const url = URL.createObjectURL(blob);
        const a = document.createElement("a");
        a.href = url;
        a.download = `fdai-cost-spend-${subScope}.csv`;
        document.body.appendChild(a);
        a.click();
        a.remove();
        window.setTimeout(() => URL.revokeObjectURL(url), 1000);
        if (window.fdaiShowToast) window.fdaiShowToast("구독별 비용 내역을 CSV로 내보냈습니다.");
      });

      /* C100-033: LLM Cost T0/T1/T2 quick tier filter chips */
      function applyLlmTierFilter(tier) {
        const target = String(tier || "all").toUpperCase();
        document.querySelectorAll("#ovLlmTierFilterGroup [data-llm-tier]").forEach((b) => {
          const on = String(b.getAttribute("data-llm-tier") || "all").toUpperCase() === target;
          b.classList.toggle("is-active", on);
          b.setAttribute("aria-pressed", String(on));
        });
        const tbody = document.querySelector("#tbl-llm-models tbody");
        if (!tbody) return;
        let visible = 0;
        tbody.querySelectorAll("tr:not(.empty-row)").forEach((tr) => {
          const rowTier = String(tr.getAttribute("data-llm-tier") || "").toUpperCase();
          const show = target === "ALL" || rowTier === target;
          tr.hidden = !show;
          if (show) visible += 1;
        });
        const emptyRow = tbody.querySelector('[data-empty-row="tbl-llm-models"]');
        if (emptyRow) emptyRow.hidden = visible > 0;
      }
      document.querySelectorAll("#ovLlmTierFilterGroup [data-llm-tier]").forEach((btn) => {
        btn.addEventListener("click", () => {
          applyLlmTierFilter(btn.getAttribute("data-llm-tier") || "all");
        });
      });

      /* 5. Cost Governance: 4 Surfaces + Budget Selector + Trend SVG */
      const COST_BUDGETS = {
        all: { title: "전체 구독 · 30일 비용 추이 및 월말 예산 예측", observed: "$42,800", forecast: "$48,600 (81%)", cand: "$4,820/월", ver: "$2,140/월", budget: 60000, pts: [28400, 31200, 34100, 37600, 40200, 42800], fcast: 48600 },
        "prod-core-kr": { title: "prod-core-kr · 30일 비용 추이 및 월말 예산 예측", observed: "$24,900", forecast: "$28,200 (81%)", cand: "$2,960/월", ver: "$1,320/월", budget: 35000, pts: [16200, 17900, 19800, 21400, 23200, 24900], fcast: 28200 },
        "prod-data-platform": { title: "prod-data-platform · 30일 비용 추이 및 월말 예산 예측", observed: "$13,100", forecast: "$14,800 (82%)", cand: "$1,480/월", ver: "$620/월", budget: 18000, pts: [8600, 9400, 10200, 11100, 12100, 13100], fcast: 14800 },
      };

      function renderCostTrend(key) {
        const b = COST_BUDGETS[key] || COST_BUDGETS.all;
        const set = (id, v) => { const el = document.getElementById(id); if (el) el.textContent = v; };
        set("ovCostTrendTitle", b.title);
        set("ovCostObserved", b.observed);
        set("ovCostForecast", b.forecast);
        set("ovCostCandidate", b.cand);
        set("ovCostVerified", b.ver);
        set("ovSpendTotal", b.observed);
        const svg = document.getElementById("ovCostTrendSvg");
        if (!svg) return;
        const safeBudget = Math.max(1, Number(b.budget) || 1);
        const maxVal = safeBudget * 1.12;
        const yOf = (v) => 168 - (v / maxVal) * 136;
        const xs = [64, 152, 240, 328, 416, 504];
        const fX = 616;
        const budY = yOf(b.budget);
        const fY = yOf(b.fcast);
        const lineD = b.pts.map((v, i) => `${i === 0 ? "M" : "L"}${xs[i]} ${yOf(v).toFixed(1)}`).join(" ");
        const areaD = `M${xs[0]} 168 ${b.pts.map((v, i) => `L${xs[i]} ${yOf(v).toFixed(1)}`).join(" ")} L${xs[xs.length - 1]} 168 Z`;
        const labels = ["D-25", "D-20", "D-15", "D-10", "D-5", "오늘", "월말 예측"];
        const svgNs = "http://www.w3.org/2000/svg";
        const mkSvg = (tag, attrs, text) => {
          const el = document.createElementNS(svgNs, tag);
          if (attrs) Object.keys(attrs).forEach((k) => el.setAttribute(k, String(attrs[k])));
          if (text !== undefined) el.textContent = String(text);
          return el;
        };
        const frag = document.createDocumentFragment();
        frag.appendChild(mkSvg("line", { x1: 48, y1: 168, x2: 652, y2: 168, stroke: "var(--cs-hairline)" }));
        frag.appendChild(mkSvg("line", { x1: 48, y1: budY.toFixed(1), x2: 652, y2: budY.toFixed(1), stroke: "var(--sig-sec)", "stroke-width": "1.4", "stroke-dasharray": "5 4" }));
        frag.appendChild(mkSvg("text", { x: 648, y: (budY - 6).toFixed(1), "text-anchor": "end", fill: "var(--sig-sec-text)", "font-size": 12 }, `월 예산 $${b.budget.toLocaleString()}`));
        frag.appendChild(mkSvg("path", { d: areaD, fill: "var(--sig-live)", "fill-opacity": "0.12" }));
        frag.appendChild(mkSvg("path", { d: lineD, fill: "none", stroke: "var(--sig-live)", "stroke-width": "2.2", "stroke-linecap": "round", "stroke-linejoin": "round" }));
        frag.appendChild(mkSvg("line", { x1: xs[xs.length - 1], y1: yOf(b.pts[b.pts.length - 1]).toFixed(1), x2: fX, y2: fY.toFixed(1), stroke: "var(--sig-sre)", "stroke-width": "2", "stroke-dasharray": "4 3" }));
        b.pts.forEach((v, i) => {
          frag.appendChild(mkSvg("circle", {
            cx: xs[i],
            cy: yOf(v).toFixed(1),
            r: "4.5",
            fill: "var(--sig-live)",
            "data-ut-title": `${labels[i]} 누적 비용`,
            "data-ut-val": `$${v.toLocaleString()}`,
            "data-ut-meta": `월 예산 $${b.budget.toLocaleString()} 대비 ${Math.round((v / safeBudget) * 100)}%`,
            "data-ut-tone": "live",
          }));
          frag.appendChild(mkSvg("text", {
            x: xs[i],
            y: 190,
            "text-anchor": "middle",
            fill: "var(--cs-text-soft)",
            "font-size": 12,
          }, labels[i]));
        });
        frag.appendChild(mkSvg("circle", {
          cx: fX,
          cy: fY.toFixed(1),
          r: "5.5",
          fill: "var(--cs-card)",
          stroke: "var(--sig-sre)",
          "stroke-width": "2",
          "data-ut-title": "월말 예상 비용 (EWMA)",
          "data-ut-val": `$${b.fcast.toLocaleString()}`,
          "data-ut-meta": `월 예산 $${b.budget.toLocaleString()} 대비 ${Math.round((b.fcast / safeBudget) * 100)}%`,
          "data-ut-tone": "sre",
        }));
        frag.appendChild(mkSvg("text", {
          x: fX,
          y: 190,
          "text-anchor": "middle",
          fill: "var(--sig-sre-text)",
          "font-size": 12,
          "font-weight": "600",
        }, labels[6]));
        svg.replaceChildren(frag);
      }

      document.querySelectorAll("[data-cost-surface]").forEach((btn) => {
        btn.addEventListener("click", () => {
          const target = btn.getAttribute("data-cost-surface") || "overview";
          document.querySelectorAll("[data-cost-surface]").forEach((b) => {
            const on = b === btn;
            b.classList.toggle("is-active", on);
            b.setAttribute("aria-selected", String(on));
          });
          document.querySelectorAll("[data-cost-pane]").forEach((pane) => {
            pane.hidden = pane.getAttribute("data-cost-pane") !== target;
          });
        });
      });
      document.getElementById("ovCostBudgetSelect")?.addEventListener("change", (ev) => {
        if (!isLiveModeActive()) renderCostTrend(ev.target.value);
      });

      /* 6. LLM Cost: UTC Range (24h / 7d / 30d) + T1/T2 Stacked Token Chart + Safe CSV */
      const LLM_RANGES = {
        "24h": {
          window: "2026-11-25 04:00 ~ 2026-11-26 04:00 (UTC)",
          title: "24시간 T0/T1/T2 호출 절감 스택 & 모델 토큰 추이",
          badge: "합계 168k 토큰 · $14.60/일",
          t0: "95.8%", cost: "$14.60 / 일", cache: "83.1%",
          tierT0: "95.8% · 492회", tierT1: "3.9% · 20회", tierT2: "0.3% · 2회",
          bars: [
            { l: "04:00", t1: 12, t2: 18, c: "82%" }, { l: "08:00", t1: 16, t2: 24, c: "84%" },
            { l: "12:00", t1: 22, t2: 28, c: "81%" }, { l: "16:00", t1: 18, t2: 20, c: "85%" },
            { l: "20:00", t1: 14, t2: 16, c: "83%" }, { l: "00:00", t1: 10, t2: 12, c: "84%" },
          ],
        },
        "7d": {
          window: "2026-11-19 ~ 2026-11-26 (UTC)",
          title: "7일 T0/T1/T2 호출 절감 스택 & 모델 토큰 추이",
          badge: "합계 1.18M 토큰 · $14.20/일",
          t0: "95.4%", cost: "$14.20 / 일", cache: "82.0%",
          tierT0: "95.4% · 3,280회", tierT1: "4.3% · 148회", tierT2: "0.3% · 10회",
          bars: [
            { l: "11/20", t1: 42, t2: 96, c: "80%" }, { l: "11/21", t1: 48, t2: 112, c: "81%" },
            { l: "11/22", t1: 38, t2: 84, c: "83%" }, { l: "11/23", t1: 54, t2: 128, c: "82%" },
            { l: "11/24", t1: 46, t2: 108, c: "84%" }, { l: "11/25", t1: 50, t2: 118, c: "82%" },
          ],
        },
        "30d": {
          window: "2026-10-27 ~ 2026-11-26 (UTC)",
          title: "30일 T0/T1/T2 호출 절감 스택 & 모델 토큰 추이",
          badge: "합계 4.82M 토큰 · $14.60/일",
          t0: "95.2%", cost: "$14.60 / 일", cache: "81.4%",
          tierT0: "95.2% · 14,001회", tierT1: "4.5% · 684회", tierT2: "0.3% · 42회",
          bars: [
            { l: "10/30", t1: 210, t2: 490, c: "78%" }, { l: "11/04", t1: 240, t2: 560, c: "80%" },
            { l: "11/09", t1: 225, t2: 520, c: "81%" }, { l: "11/14", t1: 260, t2: 610, c: "82%" },
            { l: "11/19", t1: 245, t2: 580, c: "83%" }, { l: "11/25", t1: 240, t2: 640, c: "81%" },
          ],
        },
      };

      function renderLlmRange(key) {
        const d = LLM_RANGES[key] || LLM_RANGES["30d"];
        const set = (id, v) => { const el = document.getElementById(id); if (el) el.textContent = v; };
        const winEl = document.getElementById("ovLlmWindowText");
        if (winEl) {
          const st = document.createElement("strong");
          st.textContent = String(d.window || "");
          winEl.replaceChildren(document.createTextNode("기간: "), st);
        }
        set("ovLlmChartTitle", d.title);
        const badge = document.getElementById("ovLlmTotalBadge");
        if (badge) {
          const dot = document.createElement("span");
          dot.className = "cs-dot";
          badge.replaceChildren(dot, document.createTextNode(String(d.badge || "")));
        }
        set("ovLlmKpiT0", d.t0);
        set("ovLlmKpiCost", d.cost);
        set("ovLlmKpiCache", d.cache);
        set("ovLlmTierT0", d.tierT0);
        set("ovLlmTierT1", d.tierT1);
        set("ovLlmTierT2", d.tierT2);

        const svg = document.getElementById("ovLlmTrendSvg");
        const tip = document.getElementById("ovLlmTip");
        if (!svg) return;
        const maxSum = Math.max(...d.bars.map((b) => b.t1 + b.t2), 1) * 1.15;
        const barW = 56;
        const gap = 42;
        const startX = 72;
        const baseY = 172;
        const scaleH = 136;
        const svgNs = "http://www.w3.org/2000/svg";
        const mkSvg = (tag, attrs, text) => {
          const el = document.createElementNS(svgNs, tag);
          if (attrs) Object.keys(attrs).forEach((k) => el.setAttribute(k, String(attrs[k])));
          if (text !== undefined) el.textContent = String(text);
          return el;
        };
        const frag = document.createDocumentFragment();
        frag.appendChild(mkSvg("line", { x1: 48, y1: baseY, x2: 652, y2: baseY, stroke: "var(--cs-hairline)" }));
        frag.appendChild(mkSvg("line", { x1: 48, y1: 104, x2: 652, y2: 104, stroke: "var(--cs-hairline-soft)", "stroke-dasharray": "3 3" }));
        frag.appendChild(mkSvg("line", { x1: 48, y1: 36, x2: 652, y2: 36, stroke: "var(--cs-hairline-soft)", "stroke-dasharray": "3 3" }));
        frag.appendChild(mkSvg("text", { x: 648, y: 26, "text-anchor": "end", fill: "var(--cs-text-soft)", "font-size": 12 }, "■ T1 경량 (하단) · ■ T2 심층 추론 (상단) · 단위 k토큰"));
        d.bars.forEach((b, i) => {
          const x = startX + i * (barW + gap);
          const h1 = Math.max(8, (b.t1 / maxSum) * scaleH);
          const h2 = Math.max(8, (b.t2 / maxSum) * scaleH);
          const y1 = baseY - h1;
          const y2 = y1 - h2 - 2;
          const total = b.t1 + b.t2;
          const safeTotal = Math.max(1, total);
          const msg = `${b.l} (UTC) · T1 경량 ${b.t1}k · T2 심층 ${b.t2}k · 합계 ${total}k 토큰 · 캐시 적중 ${b.c}`;
          const g = mkSvg("g", {
            class: "ov-llm-bar",
            tabindex: "0",
            role: "button",
            "aria-label": msg,
            "data-llm-msg": msg,
            style: "cursor:pointer",
          });
          g.appendChild(mkSvg("rect", {
            x,
            y: y1.toFixed(1),
            width: barW,
            height: h1.toFixed(1),
            rx: 3,
            fill: "var(--sig-auto)",
            "data-ut-title": `${b.l} · T1 경량 모델`,
            "data-ut-val": `${b.t1}k 토큰`,
            "data-ut-body": `합계 ${total}k 중 ${Math.round((b.t1 / safeTotal) * 100)}% · T2 ${b.t2}k`,
            "data-ut-meta": `캐시 적중률 ${b.c}`,
            "data-ut-tone": "auto",
          }));
          g.appendChild(mkSvg("rect", {
            x,
            y: y2.toFixed(1),
            width: barW,
            height: h2.toFixed(1),
            rx: 3,
            fill: "var(--sig-human)",
            "data-ut-title": `${b.l} · T2 심층 추론`,
            "data-ut-val": `${b.t2}k 토큰`,
            "data-ut-body": `합계 ${total}k 중 ${Math.round((b.t2 / safeTotal) * 100)}% · T1 ${b.t1}k`,
            "data-ut-meta": `캐시 적중률 ${b.c}`,
            "data-ut-tone": "human",
          }));
          g.appendChild(mkSvg("text", {
            x: x + barW / 2,
            y: 194,
            "text-anchor": "middle",
            fill: "var(--cs-text-soft)",
            "font-size": 12,
          }, b.l));
          const show = () => { if (tip) tip.textContent = g.getAttribute("data-llm-msg") || ""; };
          g.addEventListener("mouseenter", show);
          g.addEventListener("focus", show);
          g.addEventListener("keydown", (ev) => {
            if (ev.key === "Enter" || ev.key === " ") {
              ev.preventDefault();
              show();
            }
          });
          frag.appendChild(g);
        });
        svg.replaceChildren(frag);
      }

      let activeLlmRange = "30d";
      document.querySelectorAll("[data-llm-range]").forEach((btn) => {
        btn.addEventListener("click", () => {
          const r = btn.getAttribute("data-llm-range") || "30d";
          const changed = activeLlmRange !== r;
          activeLlmRange = r;
          document.querySelectorAll("[data-llm-range]").forEach((b) => {
            const on = b === btn;
            b.classList.toggle("is-active", on);
            b.setAttribute("aria-pressed", String(on));
          });
          if (window.FdaiUrlState && typeof window.FdaiUrlState.set === "function") {
            window.FdaiUrlState.set({ range: r !== "30d" ? r : null }, { push: changed });
          }
          if (isLiveModeActive()) {
            hydrateActivePanel("llm-cost", { force: true });
          } else {
            renderLlmRange(r);
          }
        });
      });

      function csvSafeCell(raw) {
        const cleaned = String(raw == null ? "" : raw).replace(/[\u0000-\u0008\u000b\u000c\u000e-\u001f\u007f]/g, " ");
        const guarded = /^[=+\-@\t\r]/.test(cleaned) ? `'${cleaned}` : cleaned;
        return `"${guarded.replace(/"/g, '""')}"`;
      }

      let liveOutData = null;
      let liveVertDetails = null;
      let liveLlmData = null;

      document.getElementById("ovLlmCsvBtn")?.addEventListener("click", () => {
        const liveOn = isLiveModeActive();
        const useLive = liveOn && liveLlmData && Array.isArray(liveLlmData.models);
        if (liveOn && !useLive) {
          const notice = document.getElementById("ovLlmCsvNotice");
          if (notice) {
            notice.textContent = "실측 LLM 계량 데이터가 없어 CSV를 생성할 수 없습니다 (예제 대체 금지).";
            notice.hidden = false;
          }
          return;
        }
        let rows;
        if (useLive) {
          const winLabel = liveLlmData.window_utc || activeLlmRange;
          rows = [
            ["window_utc", "model_key", "tier", "capability_id", "invocations", "prompt_tokens", "completion_tokens", "cost_usd", "unit_price_policy"],
            ...liveLlmData.models.map((m) => [
              winLabel,
              m.model_key || "",
              m.tier || "",
              m.capability_id || "",
              m.invocations != null ? m.invocations : 0,
              m.prompt_tokens != null ? m.prompt_tokens : 0,
              m.completion_tokens != null ? m.completion_tokens : 0,
              m.cost_total_usd != null ? m.cost_total_usd : "",
              "internal_unit_prices_omitted",
            ]),
          ];
        } else {
          const d = LLM_RANGES[activeLlmRange] || LLM_RANGES["30d"];
          rows = [
            ["window_utc", "bucket", "t1_k_tokens", "t2_k_tokens", "cache_hit_rate", "unit_price_policy"],
            ...d.bars.map((b) => [d.window, b.l, b.t1, b.t2, b.c, "internal_unit_prices_omitted"]),
          ];
        }
        const csv = "\uFEFF" + rows.map((row) => row.map(csvSafeCell).join(",")).join("\n");
        const filename = `fdai-llm-invocations-${activeLlmRange}.csv`;
        if (typeof Blob === "function" && window.URL && typeof window.URL.createObjectURL === "function") {
          try {
            const blob = new Blob([csv], { type: "text/csv;charset=utf-8" });
            const objUrl = window.URL.createObjectURL(blob);
            const a = document.createElement("a");
            a.href = objUrl;
            a.download = filename;
            a.rel = "noopener noreferrer";
            a.style.display = "none";
            document.body.appendChild(a);
            a.click();
            a.remove();
            window.URL.revokeObjectURL(objUrl);
          } catch (_err) {
            /* Headless fallback: status notice still updated safely */
          }
        }
        const notice = document.getElementById("ovLlmCsvNotice");
        if (notice) {
          notice.textContent = `수식 주입 방어 CSV(${filename} · ${Math.max(0, rows.length - 1)}행 · 내부 단가 비노출) 준비 완료`;
          notice.setAttribute("data-csv-bytes", String(csv.length));
          notice.hidden = false;
        }
      });

      /* 7. Pure-Rust Live Hydration (/api/v4/overview/* with race guard, XSS-safe DOM & Sample restore) */
      let activeCostSurface = "overview";
      let activeCostBudget = "all";
      let activeDashWindow = "15m";
      let liveReqSeq = 0;
      let liveAbortCtrl = null;

      function fmtNum(v) {
        if (typeof v !== "number" || !Number.isFinite(v)) return "-";
        if (typeof window.fdaiFormatNumber === "function") return window.fdaiFormatNumber(v);
        return v.toLocaleString();
      }

      function fmtPct(v) {
        if (typeof v !== "number" || !Number.isFinite(v)) return "미측정";
        if (typeof window.fdaiFormatPercent === "function") return window.fdaiFormatPercent(v);
        return `${v.toFixed(1)}%`;
      }

