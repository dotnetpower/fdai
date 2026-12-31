// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

      /* AI cost summary: the figures of the screen, or null when they were not measured */
      document.getElementById("ovLlmCopyJsonBtn")?.addEventListener("click", () => {
        const d = liveLlmData || {};
        const calls = Number(d.model_invocations ?? (Number(d.t1_invocations || 0) + Number(d.t2_invocations || 0) + Number(d.untiered_invocations || 0)));
        const cost = (total, priced, n) => (ovLlmCostState(total, priced, n) === "unknown" ? null : total);
        ovCopyJsonSafe({
          panel: "llm-cost",
          mode: "live",
          range: activeLlmRange,
          measured: Boolean(liveLlmData),
          ai_calls: liveLlmData ? calls : null,
          tokens: d.total_tokens ?? null,
          estimated_cost_usd: cost(d.total_cost_usd, d.priced_invocations, calls),
          daily_estimated_cost_usd: cost(d.daily_estimated_cost_usd, d.priced_invocations, calls),
          calls_without_price: typeof d.priced_invocations === "number" ? calls - d.priced_invocations : null,
          events_without_ai: d.t0_invocations ?? null,
          share_without_ai_pct: d.t0_share_pct ?? null,
          cache_hit_rate_pct: d.prompt_cache_hit_rate ?? null,
          daily_budget_usd: d.daily_budget_usd ?? null,
          tiers: { T0: d.t0_invocations ?? null, T1: d.t1_invocations ?? null, T2: d.t2_invocations ?? null, untiered: d.untiered_invocations ?? null },
        }, ovLlmTx("AI 모델 비용 요약", "AI model cost summary"));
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
        if (window.fdaiShowToast) window.fdaiShowToast(`${filename} 파일로 ${list.length}건을 내보냈습니다.`);
      }

      /* W5-024: Operating Outcomes print view + activity log */
      document.getElementById("ovOutPrintBtn")?.addEventListener("click", () => {
        if (typeof window.fdaiPushActivity === "function") {
          window.fdaiPushActivity("운영 성과 인쇄", ovOutPeriodText(), location.pathname + location.search);
        }
        if (typeof window.fdaiPrintView === "function") {
          window.fdaiPrintView();
        } else if (typeof window.print === "function") {
          window.print();
        }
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
          if (window.fdaiShowToast) window.fdaiShowToast("교대 핸드오버 (.md)를 내려받았습니다");
        }
        if (typeof window.fdaiPushActivity === "function") {
          window.fdaiPushActivity("교대 핸드오버 내보내기", resolveActivePanelId(), location.pathname + location.search);
        }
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
            if (window.fdaiShowToast) window.fdaiShowToast(`체크리스트에 추가했습니다: ${title}`);
          } catch (_e) { window.__fdaiReportDiag?.("overview", _e); }
        }
        if (typeof window.fdaiPushActivity === "function") {
          window.fdaiPushActivity("체크리스트 등록", title, targetHref);
        }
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
          hydrateActivePanel("llm-cost", { force: true });
        });
      });

      function csvSafeCell(raw) {
        const cleaned = String(raw == null ? "" : raw).replace(/[\u0000-\u0008\u000b\u000c\u000e-\u001f\u007f]/g, " ");
        const guarded = /^[=+\-@\t\r]/.test(cleaned) ? `'${cleaned}` : cleaned;
        return `"${guarded.replace(/"/g, '""')}"`;
      }

      let liveOutData = null;
      let liveCtrlData = null;
      let liveVertData = null;
      let liveCostData = null;
      let liveLlmData = null;

      document.getElementById("ovLlmCsvBtn")?.addEventListener("click", () => {
        const useLive = liveLlmData && Array.isArray(liveLlmData.models);
        if (!useLive) {
          const notice = document.getElementById("ovLlmCsvNotice");
          if (notice) {
            notice.textContent = ovLlmTx("내보낼 AI 호출 기록이 없습니다.", "There is no AI call record to export.");
            notice.hidden = false;
          }
          return;
        }
        const winLabel = liveLlmData.window_utc || activeLlmRange;
        const rows = [
          ["window_utc", "model_key", "tier", "capability_id", "invocations", "prompt_tokens", "completion_tokens", "cost_usd", "unit_price_policy"],
          ...liveLlmData.models.map((m) => [
            winLabel,
            m.model_key || "",
            m.tier || "",
            m.capability_id || "",
            m.invocations != null ? m.invocations : 0,
            m.prompt_tokens != null ? m.prompt_tokens : 0,
            m.completion_tokens != null ? m.completion_tokens : 0,
            ovLlmCostState(m.cost_total_usd, m.priced_invocations, m.invocations) === "unknown" ? "" : m.cost_total_usd,
            "internal_unit_prices_omitted",
          ]),
        ];
        const csv = ovSaveCsv(rows, `fdai-llm-invocations-${activeLlmRange}.csv`);
        const notice = document.getElementById("ovLlmCsvNotice");
        if (notice) {
          notice.textContent = ovLlmTx(`CSV로 ${rows.length - 1}행을 내보냈습니다.`, `Exported ${rows.length - 1} rows as CSV.`);
          notice.setAttribute("data-csv-bytes", String(csv.length));
          notice.hidden = false;
        }
      });

      /* 7. Pure-Rust Live Hydration (/api/v1/overview/* with race guard, XSS-safe DOM) */
      let activeCostSurface = "overview";
      let activeCostBudget = "all";
      // A day holds enough points to read the scatter; shorter windows are often empty.
      const DASH_DEFAULT_WINDOW = "24h";
      let activeDashWindow = DASH_DEFAULT_WINDOW;
      let liveReqSeq = 0;
      let liveAbortCtrl = null;

      function fmtNum(v) {
        if (typeof v !== "number" || !Number.isFinite(v)) return "-";
        if (typeof window.fdaiFormatNumber === "function") return window.fdaiFormatNumber(v);
        return v.toLocaleString();
      }

      // A count that could not be read is "not measured", never "-건" or 0.
      function fmtCount(v) {
        return typeof v === "number" && Number.isFinite(v) ? `${fmtNum(v)}건` : "미측정";
      }

      function fmtPct(v) {
        if (typeof v !== "number" || !Number.isFinite(v)) return "미측정";
        if (typeof window.fdaiFormatPercent === "function") return window.fdaiFormatPercent(v);
        return `${v.toFixed(1)}%`;
      }

