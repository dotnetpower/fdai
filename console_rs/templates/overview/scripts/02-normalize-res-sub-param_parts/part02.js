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

      /* W3-025: Operating Outcomes Markdown summary copy */
      document.getElementById("ovOutCopyMdBtn")?.addEventListener("click", () => {
        const getTxt = (id) => (document.getElementById(id)?.textContent || "").trim() || "미측정";
        const md = [
          `## FDAI 운영 성과 요약 (${getTxt("ovOutKpiPeriodTag")})`,
          `- ${getTxt("ovOutKpiDetectLabel")}: **${getTxt("ovOutKpiDetected")}** (${getTxt("ovOutKpiBreakdown")})`,
          `- ${getTxt("ovOutKpiAlertLabel")}: **${getTxt("ovOutKpiAlerts")}** (${getTxt("ovOutKpiSuppress")})`,
          `- ${getTxt("ovOutKpiPrecLabel")}: **${getTxt("ovOutKpiPrecision")}** (${getTxt("ovOutKpiPrecMeta")})`,
          `- ${getTxt("ovOutKpiAutoLabel")}: **${getTxt("ovOutKpiAuto")}** (${getTxt("ovOutKpiAutoMeta")})`,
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

      /* W4-024: resources JSONL export */
      document.getElementById("ovResJsonlBtn")?.addEventListener("click", () => {
        const items = activeResourceList().map((r) => ({
          id: r.id || r.name || "",
          name: r.name || r.id || "",
          type: r.resource_type || r.type || "",
          category: r.category || "other",
          subscription: r.sub || "",
          resource_group: r.rg || "",
          location: r.location || "",
          tags: r.tags && typeof r.tags === "object" ? r.tags : {},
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

      /* W4-030: llm-cost table row keyboard accessibility */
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

      /* W7-023: resources anomalous resource one-click checklist add */
      document.getElementById("ovResChecklistBtn")?.addEventListener("click", () => {
        const inspName = (document.getElementById("ovInspName")?.textContent || "").trim();
        const inspBadge = (document.getElementById("ovInspBadge")?.textContent || "").trim();
        const anomaly = activeResourceList().find((r) => r.status === "sre" || r.status === "sec" || r.status === "delayed");
        const target = inspName || (anomaly && (anomaly.name || anomaly.id)) || "이상 리소스 점검";
        ovAddChecklistItem(`[리소스] ${target}${inspBadge ? " (" + inspBadge + ")" : ""}`, "/overview/resources");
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

      /* W7-026: verticals risk summary checklist */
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
        const safe = window.fdaiV1Table?.csvSafeCell || csvSafeCell;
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
      let liveCtrlData = null;
      let liveVertData = null;
      let liveVertDetails = null;
      let liveCostData = null;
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

      /* 7. Pure-Rust Live Hydration (/api/v1/overview/* with race guard, XSS-safe DOM & Sample restore) */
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

      // A count that could not be read is "not measured", never "-건" or 0.
      function fmtCount(v) {
        return typeof v === "number" && Number.isFinite(v) ? `${fmtNum(v)}건` : "미측정";
      }

      function fmtPct(v) {
        if (typeof v !== "number" || !Number.isFinite(v)) return "미측정";
        if (typeof window.fdaiFormatPercent === "function") return window.fdaiFormatPercent(v);
        return `${v.toFixed(1)}%`;
      }

