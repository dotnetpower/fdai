    // Runtime autonomy profile risk checklist & safety boundary guide (C100-108)
    const autonomySel = document.getElementById("slAutonomyProfile");
    const riskBox = document.getElementById("slRuntimeRiskChecklist");
    const riskBadge = document.getElementById("slRuntimeRiskBadge");
    const riskDesc = document.getElementById("slRuntimeRiskDesc");
    const AUTONOMY_RISK_META = {
      "multi-operator-shadow": {
        tone: "live",
        badge: "표준 안전 (시범 관찰)",
        desc: "신규 자동화는 제안만 기록하며 실제 변경 전 다중 운영자 승인과 7대 안전장치를 강제합니다.",
      },
      "single-operator-prod": {
        tone: "sre",
        badge: "고영향 · 단일 운영자 승인",
        desc: "단일 지정 운영자가 승인 요건을 충족할 수 있으나 A4 비승인 차단, 승인자≠실행자 분리, 7대 안전장치는 그대로 유지됩니다.",
      },
      "strict-readonly": {
        tone: "neutral",
        badge: "엄격 조회 전용",
        desc: "모든 인프라 변경 실행이 차단되며 관측·분석·제안 기능만 동작합니다.",
      },
    };
    function syncRuntimeRiskChecklist() {
      if (!autonomySel || !riskBox) return;
      const val = autonomySel.value || "multi-operator-shadow";
      const initVal = autonomySel.getAttribute("data-initial-value") || "multi-operator-shadow";
      const changed = val !== initVal;
      riskBox.hidden = !changed && val === "multi-operator-shadow";
      const meta = AUTONOMY_RISK_META[val] || AUTONOMY_RISK_META["multi-operator-shadow"];
      if (riskBadge) {
        riskBadge.className = `cs-badge tone-${meta.tone}`;
        riskBadge.replaceChildren(el("span", "cs-dot"), document.createTextNode(meta.badge));
      }
      if (riskDesc) riskDesc.textContent = meta.desc;
      const diffBox = document.getElementById("slRuntimeAutonomyDiff");
      const diffBefore = document.getElementById("slRuntimeDiffBefore");
      const diffAfter = document.getElementById("slRuntimeDiffAfter");
      if (diffBox && diffBefore && diffAfter) {
        diffBox.hidden = !changed;
        diffBefore.textContent = initVal;
        diffAfter.textContent = val;
      }
    }
    autonomySel?.addEventListener("change", syncRuntimeRiskChecklist);
    syncRuntimeRiskChecklist();

    // W2-099: General settings display/account JSON safe copy
    document.getElementById("slGeneralCopyJsonBtn")?.addEventListener("click", () => {
      const payload = {
        panel: "settings-general",
        mode: isLiveMode() ? "live" : "sample",
        theme: document.documentElement.getAttribute("data-theme") === "dark" ? "dark" : "light",
        locale: document.getElementById("slLocaleSelect")?.value || "ko",
        reduced_motion: document.getElementById("slReducedMotionSwitch")?.getAttribute("aria-checked") === "true",
        collapse_chat_trace: document.getElementById("slCollapseTraceSwitch")?.getAttribute("aria-checked") === "true",
        show_token_usage: document.getElementById("slShowTokenSwitch")?.getAttribute("aria-checked") === "true",
        capture_model_trace: document.getElementById("slCaptureTraceSwitch")?.getAttribute("aria-checked") === "true",
        timezone: (document.getElementById("slTzInput")?.value || "Asia/Seoul").trim(),
        briefing_hour: Number(document.getElementById("slBriefingHour")?.value ?? 9),
        copied_at: new Date().toISOString(),
      };
      safeCopyJson(payload, "현재 표시 환경설정 JSON을 클립보드에 복사했습니다.");
    });

    // W2-100: Environment collector toolbar reset button
    document.getElementById("slCollectorToolbarResetBtn")?.addEventListener("click", () => {
      const resetBtn = document.getElementById("slCollectorResetBtn");
      if (resetBtn) {
        resetBtn.click();
        return;
      }
      const s = document.getElementById("slCollectorSearch");
      const f = document.getElementById("slCollectorFilter");
      if (s) { s.value = ""; s.dispatchEvent(new Event("input", { bubbles: true })); }
      if (f) { f.value = "all"; f.dispatchEvent(new Event("change", { bubbles: true })); }
      showToast("수집기 필터를 초기화했습니다.");
    });

    // W2-101: Provision summary JSON copy & Onboarding incomplete-only filter toggle
    document.getElementById("slProvCopyJsonBtn")?.addEventListener("click", () => {
      const selectedPath = document.querySelector("#slProvPathGrid [data-prov-path].is-selected")?.getAttribute("data-prov-path") || "hub";
      const rows = isLiveMode() ? (liveProvTabRows[provTab] || []) : (SAMPLE_PROV_TABS[provTab] || []);
      const payload = {
        panel: "settings-provision",
        mode: isLiveMode() ? "live" : "sample",
        section: provSection,
        deployment_path: selectedPath,
        run_id: document.getElementById("slProvRunId")?.textContent?.trim() || "-",
        progress: document.getElementById("slProvProgressSummary")?.textContent?.trim() || "미측정",
        active_tab: provTab,
        stages: rows.map((r) => ({ id: r.id, label: r.label, tone: r.tone, badge: r.badge })),
        copied_at: new Date().toISOString(),
      };
      safeCopyJson(payload, "배포 단계 요약 JSON을 클립보드에 복사했습니다.");
    });

    document.getElementById("slOnbIncompleteToggleBtn")?.addEventListener("click", (ev) => {
      onbIncompleteOnly = !onbIncompleteOnly;
      const btn = ev.currentTarget;
      btn.setAttribute("aria-pressed", String(onbIncompleteOnly));
      btn.classList.toggle("is-active", onbIncompleteOnly);
      renderOnboardingChecklist();
    });

    // W2-104: IAM 3-Tier group table CSV export & IAM search Esc clear
    document.getElementById("slIamAzureExportCsvBtn")?.addEventListener("click", () => {
      const table = document.getElementById("slIamAzureGroupsTable");
      if (!table) return;
      if (typeof window.fdaiExportTableCsv === "function") {
        window.fdaiExportTableCsv(table, "fdai-iam-azure-groups.csv");
        showToast("Azure 권한 그룹 비교 표를 CSV로 내보냈습니다.");
        return;
      }
      const headerCells = Array.from(table.querySelectorAll("thead th")).map((th) => th.textContent?.trim() || "");
      const bodyRows = Array.from(table.querySelectorAll("tbody tr")).map((tr) =>
        Array.from(tr.children).map((td) => td.textContent?.trim() || "")
      );
      downloadCsvFile("fdai-iam-azure-groups.csv", headerCells, bodyRows);
      showToast("Azure 권한 그룹 비교 표를 CSV로 내보냈습니다.");
    });

    const iamSearchEl = document.getElementById("slIamUserSearch");
    iamSearchEl?.addEventListener("keydown", (ev) => {
      if (ev.key === "Escape" && iamSearchEl.value) {
        ev.preventDefault();
        ev.stopPropagation();
        iamSearchEl.value = "";
        iamSearchEl.dispatchEvent(new Event("input", { bubbles: true }));
      }
    });

    // W2-105: Delivery history JSON safe copy
    document.getElementById("slDelivCopyJsonBtn")?.addEventListener("click", () => {
      const allRows = isLiveMode() ? (liveDelivRows || []) : SAMPLE_DELIV_ROWS;
      const filtered = delivChannelFilter === "all"
        ? allRows
        : delivChannelFilter === "DLQ"
          ? allRows.filter((r) => r.tone === "sec" || r.tone === "sre" || Boolean(r.isDlq))
          : allRows.filter((r) => String(r.ch || "").toLowerCase() === delivChannelFilter.toLowerCase());
      const payload = {
        panel: "settings-integrations-delivery",
        mode: isLiveMode() ? "live" : "sample",
        filter: delivChannelFilter,
        total_count: allRows.length,
        filtered_count: filtered.length,
        items: filtered,
        copied_at: new Date().toISOString(),
      };
      safeCopyJson(payload, `알림 전송 이력 ${filtered.length}건 JSON을 클립보드에 복사했습니다.`);
    });

    // W2-106: Diagnostics 6-service report JSON safe copy
    document.getElementById("slDiagCopyReportJsonBtn")?.addEventListener("click", () => {
      const rows = Array.from(document.querySelectorAll("#slDiagServiceTbody tr")).map((tr) => {
        const cells = Array.from(tr.children).map((td) => td.textContent?.trim() || "");
        return {
          service_id: tr.getAttribute("data-diag-service") || "",
          name: cells[0] || "",
          port: cells[1] || "",
          http_status: cells[2] || "",
          p95_latency: cells[3] || "",
          memory_rss: cells[4] || "",
          uptime: cells[5] || "",
          status: cells[6] || "",
        };
      });
      const payload = {
        panel: "settings-diagnostics",
        mode: isLiveMode() ? "live" : "sample",
        healthy_summary: document.getElementById("slDiagHealthyCount")?.textContent?.trim() || "미측정",
        checked_at: document.getElementById("slDiagTimestamp")?.textContent?.trim() || "미측정",
        services: rows,
        redacted: true,
        secrets_included: false,
        copied_at: new Date().toISOString(),
      };
      safeCopyJson(payload, `6대 서비스 진단 리포트 JSON(${rows.length}건)을 클립보드에 복사했습니다.`);
    });

    // W3-101: Collector search safe highlight + collector field column picker
    const colSearchEl = document.getElementById("slCollectorSearch");
    function applyCollectorHighlight() {
      const q = (colSearchEl?.value || "").trim();
      document.querySelectorAll("#slCollectorList [data-collector-row]").forEach((row) => {
        row.querySelectorAll("strong, .wb-item-sub").forEach((n) => safeHighlightNode(n, q));
      });
    }
    colSearchEl?.addEventListener("input", applyCollectorHighlight);
    document.getElementById("slCollectorToolbarResetBtn")?.addEventListener("click", () => {
      window.setTimeout(applyCollectorHighlight, 20);
    });
    const colPickerBtn = document.getElementById("slCollectorColPickerBtn");
    const colPickerMenu = document.getElementById("slCollectorColPickerMenu");
    if (colPickerBtn && colPickerMenu) {
      const fields = [
        { key: "sub", label: "세부 설명", selector: ".wb-item-sub" },
        { key: "status", label: "상태 배지", selector: ".cs-status-inline" },
        { key: "reason", label: "차단 사유", selector: ".cs-disclosure" },
      ];
      const hiddenFields = new Set();
      const frag = document.createDocumentFragment();
      fields.forEach((f) => {
        const lbl = document.createElement("label");
        lbl.className = "sl-col-picker-item";
        const cb = document.createElement("input");
        cb.type = "checkbox";
        cb.checked = true;
        cb.addEventListener("change", () => {
          if (cb.checked) hiddenFields.delete(f.key);
          else hiddenFields.add(f.key);
          document.querySelectorAll(`#slCollectorList [data-collector-row] ${f.selector}`).forEach((node) => {
            node.hidden = hiddenFields.has(f.key);
          });
        });
        lbl.appendChild(cb);
        lbl.appendChild(el("span", "", f.label));
        frag.appendChild(lbl);
      });
      colPickerMenu.replaceChildren(frag);
      colPickerBtn.addEventListener("click", (ev) => {
        ev.stopPropagation();
        const nextHidden = !colPickerMenu.hidden;
        colPickerMenu.hidden = nextHidden;
        colPickerBtn.setAttribute("aria-expanded", String(!nextHidden));
      });
      document.addEventListener("click", (ev) => {
        if (!colPickerMenu.hidden && !colPickerMenu.contains(ev.target) && ev.target !== colPickerBtn) {
          colPickerMenu.hidden = true;
          colPickerBtn.setAttribute("aria-expanded", "false");
        }
      });
    }

    // W3-102: Onboarding checklist Markdown summary copy
    document.getElementById("slOnbCopyMdBtn")?.addEventListener("click", () => {
      const items = isLiveMode() ? (liveOnbItems || []) : SAMPLE_ONBOARDING_ITEMS;
      const doneCnt = items.filter((it) => it.done).length;
      const pct = items.length ? Math.round((doneCnt / items.length) * 100) : 0;
      const lines = [
        `# FDAI 초기 설정 체크리스트 (${doneCnt} / ${items.length} 완료 · ${pct}%)`,
        "",
        ...items.map((it) => `- [${it.done ? "x" : " "}] **${it.title}**${it.detail ? ` - ${it.detail}` : ""}`),
      ];
      safeCopyText(lines.join("\n"), "초기 설정 체크리스트 마크다운 요약을 복사했습니다.");
    });

    // W3-103: T1 latency table column picker
    attachTableColumnPicker("slT1ColPickerBtn", "slT1ColPickerMenu", "slT1LatencyTable");

    // W3-104: Runtime policy Markdown summary copy + fdaiPushActivity log
    document.getElementById("slRuntimeCopyMdBtn")?.addEventListener("click", () => {
      const profile = document.getElementById("slAutonomyProfile")?.value || "multi-operator-shadow";
      const expiry = document.getElementById("slApprovalExpiry")?.value || "15";
      const turnBudget = document.getElementById("slTurnBudget")?.value || "60";
      const batchConc = document.getElementById("slBatchConcurrency")?.value || "2";
      const rev = document.getElementById("slRuntimeRevBadge")?.textContent?.trim() || "rev";
      const md = [
        `# FDAI 운영 정책 요약 (${rev})`,
        "",
        `- 자율성 프로필: \`${profile}\``,
        `- 승인 요청 만료 시간: ${expiry}분`,
        `- 조사 턴 최대 예산: ${turnBudget}초`,
        `- 배치 동시 실행 상한: ${batchConc}`,
        "- 고정 보호: Shadow 시작 · 7대 안전장치 · 승인자≠실행자 · 침묵 자동 거부",
      ].join("\n");
      safeCopyText(md, "운영 정책 마크다운 요약을 복사했습니다.");
      pushSettingsActivity("운영 정책 요약 복사", `프로필 ${profile} · 만료 ${expiry}분`);
    });
    autonomySel?.addEventListener("change", () => {
      pushSettingsActivity("자율성 프로필 선택 변경", `선택값: ${autonomySel.value}`);
    });

    // W3-105: IAM 3-Tier permission group search safe highlight + column picker
    const iamGroupSearchEl = document.getElementById("slIamGroupSearch");
    iamGroupSearchEl?.addEventListener("input", () => {
      const q = (iamGroupSearchEl.value || "").trim();
      const qLow = q.toLowerCase();
      document.querySelectorAll("#slIamAzureGroupsTbody tr").forEach((tr) => {
        const text = (tr.textContent || "").toLowerCase();
        tr.hidden = Boolean(qLow) && !text.includes(qLow);
        tr.querySelectorAll("td").forEach((td) => safeHighlightNode(td, q));
      });
    });
    iamGroupSearchEl?.addEventListener("keydown", (ev) => {
      if (ev.key === "Escape" && iamGroupSearchEl.value) {
        ev.preventDefault();
        ev.stopPropagation();
        iamGroupSearchEl.value = "";
        iamGroupSearchEl.dispatchEvent(new Event("input", { bubbles: true }));
      }
    });
    attachTableColumnPicker("slIamGroupColPickerBtn", "slIamGroupColPickerMenu", "slIamAzureGroupsTable");

    // W3-106: Delivery history search safe highlight + Saved Views (fdaiSavedViews)
    const delivSearchEl = document.getElementById("slDelivSearchInput");
    delivSearchEl?.addEventListener("input", () => {
      delivSearchQuery = delivSearchEl.value || "";
      renderDeliveryTab();
    });
    delivSearchEl?.addEventListener("keydown", (ev) => {
      if (ev.key === "Escape" && delivSearchEl.value) {
        ev.preventDefault();
        ev.stopPropagation();
        delivSearchEl.value = "";
        delivSearchQuery = "";
        renderDeliveryTab();
      }
    });

    // W4-099: Font scale (100%/110%/120%, fdaiFontScale) & Auto-refresh interval (15s/30s/60s/pause, fdaiRefreshControl)
    const fontScaleBtns = Array.from(document.querySelectorAll("[data-sl-font-scale]"));
    function applyFontScale(pct) {
      const val = ["100", "110", "120"].includes(String(pct)) ? String(pct) : "100";
      fontScaleBtns.forEach((b) => b.classList.toggle("is-active", b.getAttribute("data-sl-font-scale") === val));
      if (window.fdaiFontScale && typeof window.fdaiFontScale.set === "function") {
        window.fdaiFontScale.set(Number(val));
      } else {
        document.documentElement.setAttribute("data-font-scale", val);
        document.documentElement.style.fontSize = val === "100" ? "" : `${val}%`;
        try { localStorage.setItem("fdai-font-scale", val); } catch (_e) { window.__fdaiReportDiag?.("settings", _e); }
      }
    }
    fontScaleBtns.forEach((btn) => {
      btn.addEventListener("click", () => {
        const val = btn.getAttribute("data-sl-font-scale") || "100";
        applyFontScale(val);
        const msg = `폰트 스케일이 ${val}%로 즉시 적용되었습니다.`;
        const hint = document.getElementById("slBrowserSavedHint");
        if (hint) { hint.textContent = msg; hint.hidden = false; }
        window.fdaiAnnounce?.(msg);
        showToast(msg);
      });
    });

    const refreshBtns = Array.from(document.querySelectorAll("[data-sl-refresh-sec]"));
    function applyRefreshSec(secRaw) {
      const sec = Number(secRaw);
      const val = [0, 15, 30, 60].includes(sec) ? sec : 30;
      refreshBtns.forEach((b) => b.classList.toggle("is-active", Number(b.getAttribute("data-sl-refresh-sec")) === val));
      if (window.fdaiRefreshControl) {
        if (val === 0 && typeof window.fdaiRefreshControl.pause === "function") {
          window.fdaiRefreshControl.pause();
        } else if (typeof window.fdaiRefreshControl.setIntervalSec === "function") {
          window.fdaiRefreshControl.setIntervalSec(val);
        } else if (typeof window.fdaiRefreshControl.set === "function") {
          window.fdaiRefreshControl.set(val);
        }
      } else {
        document.documentElement.setAttribute("data-refresh-sec", String(val));
        try { localStorage.setItem("fdai-refresh-sec", String(val)); } catch (_e) { window.__fdaiReportDiag?.("settings", _e); }
      }
    }
    refreshBtns.forEach((btn) => {
      btn.addEventListener("click", () => {
        const sec = Number(btn.getAttribute("data-sl-refresh-sec") || 30);
        applyRefreshSec(sec);
        showToast(sec === 0 ? "자동 새로고침을 일시정지했습니다." : `자동 새로고침 주기를 ${sec}초로 설정했습니다.`);
      });
    });

    // W4-100: Collector status list JSONL export
    document.getElementById("slCollectorExportJsonlBtn")?.addEventListener("click", () => {
      const items = Array.from(document.querySelectorAll("#slCollectorList [data-collector-row]"))
        .filter((r) => !r.hidden)
        .map((row) => ({
          id: row.getAttribute("data-sl-item-id") || "",
          status: row.getAttribute("data-collector-status") || "",
          name: row.querySelector("strong")?.textContent?.trim() || "",
          summary: row.querySelector(".wb-item-sub")?.textContent?.trim() || "",
          block_reason: row.querySelector(".disc-body")?.textContent?.replace(/\s+/g, " ").trim() || "",
        }));
      safeExportJsonl("fdai-collectors.jsonl", items, `수집기 상태 ${items.length}건을 JSONL로 내보냈습니다.`);
    });

    // W4-101: Provision / Onboarding checklist JSONL export
    document.getElementById("slProvExportJsonlBtn")?.addEventListener("click", () => {
      const stageRows = (isLiveMode() ? (liveProvTabRows[provTab] || []) : (SAMPLE_PROV_TABS[provTab] || []))
        .map((r) => ({ kind: `provision:${provTab}`, id: r.id, label: r.label, tone: r.tone, badge: r.badge, detail: r.detail || "" }));
      const onbRows = (isLiveMode() ? (liveOnbItems || []) : SAMPLE_ONBOARDING_ITEMS)
        .map((it) => ({ kind: "onboarding", id: it.id, done: Boolean(it.done), title: it.title, detail: it.detail || "" }));
      const items = [...stageRows, ...onbRows];
      safeExportJsonl("fdai-provision-onboarding.jsonl", items, `배포·초기설정 항목 ${items.length}건을 JSONL로 내보냈습니다.`);
    });

    // W4-104: IAM 3-Tier permission group list JSONL export
    document.getElementById("slIamAzureExportJsonlBtn")?.addEventListener("click", () => {
      const items = Array.from(document.querySelectorAll("#slIamAzureGroupsTbody tr"))
        .filter((tr) => !tr.hidden)
        .map((tr) => {
          const cells = Array.from(tr.children).map((td) => td.textContent?.trim() || "");
          return {
            permission_group: cells[0] || "",
            allowed_operations: cells[1] || "",
            assigned_agents: cells[2] || "",
            default_scope: cells[3] || "",
          };
        });
      safeExportJsonl("fdai-iam-azure-groups.jsonl", items, `Azure 권한 그룹 ${items.length}건을 JSONL로 내보냈습니다.`);
    });

    // W4-105: Delivery history JSONL export
    document.getElementById("slDelivExportJsonlBtn")?.addEventListener("click", () => {
      const allRows = isLiveMode() ? (liveDelivRows || []) : SAMPLE_DELIV_ROWS;
      const chFiltered = delivChannelFilter === "all"
        ? allRows
        : delivChannelFilter === "DLQ"
          ? allRows.filter((r) => r.tone === "sec" || r.tone === "sre" || Boolean(r.isDlq))
          : allRows.filter((r) => String(r.ch || "").toLowerCase() === delivChannelFilter.toLowerCase());
      const qLow = delivSearchQuery.trim().toLowerCase();
      const items = qLow
        ? chFiltered.filter((r) => `${r.id || ""} ${r.ch || ""} ${r.ref || ""} ${r.status || ""}`.toLowerCase().includes(qLow))
        : chFiltered;
      safeExportJsonl(`fdai-delivery-history-${delivChannelFilter.toLowerCase()}.jsonl`, items, `알림 전송 이력 ${items.length}건을 JSONL로 내보냈습니다.`);
    });

    // W4-106: Diagnostics & Memory JSONL export
    document.getElementById("slDiagExportJsonlBtn")?.addEventListener("click", () => {
      const items = Array.from(document.querySelectorAll("#slDiagServiceTbody tr")).map((tr) => {
        const cells = Array.from(tr.children).map((td) => td.textContent?.trim() || "");
        return {
          service_id: tr.getAttribute("data-diag-service") || "",
          name: cells[0] || "",
          port: cells[1] || "",
          http_status: cells[2] || "",
          p95_latency: cells[3] || "",
          memory_rss: cells[4] || "",
          uptime: cells[5] || "",
          status: cells[6] || "",
        };
      });
      safeExportJsonl("fdai-diagnostics-services.jsonl", items, `서비스 진단 ${items.length}건을 JSONL로 내보냈습니다.`);
    });

    document.getElementById("slMemoryExportJsonlBtn")?.addEventListener("click", () => {
      const memRows = Array.from(document.querySelectorAll("#slMemoryList [data-mem-row], #slMemoryList [data-mem-ref-row]"))
        .filter((row) => !row.hidden);
      const items = memRows.map((row) => ({
        id: row.getAttribute("data-mem-id") || row.getAttribute("data-sl-item-id") || "",
        scope: row.getAttribute("data-mem-scope") || "",
        days_remaining: row.getAttribute("data-mem-days") || "",
        title: row.querySelector("strong")?.textContent?.trim() || "",
        summary: row.querySelector(".wb-item-sub")?.textContent?.trim() || "",
      }));
      safeExportJsonl("fdai-operational-memory.jsonl", items, `운영 메모 ${items.length}건을 JSONL로 내보냈습니다.`);
    });

    // W5-099: Workspace profile backup (.json) & import (fdaiWorkspaceProfile + fallback)
    document.getElementById("slGeneralExportProfileBtn")?.addEventListener("click", () => {
      if (window.fdaiWorkspaceProfile && typeof window.fdaiWorkspaceProfile.exportProfile === "function") {
        try {
          window.fdaiWorkspaceProfile.exportProfile();
          showToast("워크스페이스 환경설정 프로파일(.json)을 백업했습니다.");
          return;
        } catch (_e) {
          window.__fdaiReportDiag?.("settings", _e);
        }
      }
      const profile = {
        schema: "fdai.workspace.profile.v1",
        exported_at: new Date().toISOString(),
        theme: document.documentElement.getAttribute("data-theme") === "dark" ? "dark" : "light",
        density: (document.getElementById("fdaiShellRoot") || document.querySelector(".console-app"))?.getAttribute("data-density") || "comfortable",
        font_scale: document.documentElement.getAttribute("data-font-scale") || "100",
        refresh_sec: Number(document.documentElement.getAttribute("data-refresh-sec") || 30),
        locale: document.getElementById("slLocaleSelect")?.value || "ko",
      };
      const blob = new Blob([JSON.stringify(profile, null, 2)], { type: "application/json;charset=utf-8;" });
      const url = URL.createObjectURL(blob);
      const a = document.createElement("a");
      a.href = url;
      a.download = "fdai-workspace-profile.json";
      a.style.display = "none";
      document.body.appendChild(a);
      a.click();
      window.setTimeout(() => { URL.revokeObjectURL(url); a.remove(); }, 1000);
      showToast("워크스페이스 환경설정 프로파일(.json)을 백업했습니다.");
    });

    const importFileEl = document.getElementById("slGeneralImportProfileFile");
    document.getElementById("slGeneralImportProfileBtn")?.addEventListener("click", () => {
      if (window.fdaiWorkspaceProfile && typeof window.fdaiWorkspaceProfile.promptImport === "function") {
        try {
          window.fdaiWorkspaceProfile.promptImport();
          return;
        } catch (_e) {
          window.__fdaiReportDiag?.("settings", _e);
        }
      }
      importFileEl?.click();
    });
    importFileEl?.addEventListener("change", async () => {
      const file = importFileEl.files?.[0];
      if (!file) return;
      try {
        const text = await file.text();
        const parsed = JSON.parse(text);
        if (!parsed || typeof parsed !== "object") throw new Error("invalid_profile");
        if (parsed.font_scale) applyFontScale(parsed.font_scale);
        if (parsed.refresh_sec != null) applyRefreshSec(parsed.refresh_sec);
        if (parsed.theme === "dark" || parsed.theme === "light" || parsed.theme === "system") {
          document.querySelector(`[data-sl-theme="${parsed.theme}"]`)?.click();
        }
        if (parsed.density === "compact" || parsed.density === "comfortable") {
          document.querySelector(`[data-sl-density="${parsed.density}"]`)?.click();
        }
        showToast("워크스페이스 환경설정 프로파일을 가져와 적용했습니다.");
      } catch (_e) {
        window.__fdaiReportDiag?.("settings", _e);
        showToast("유효한 환경설정 JSON 파일이 아닙니다.");
      } finally {
        importFileEl.value = "";
      }
    });

    // W5-101: Provision print support
    document.getElementById("slProvPrintBtn")?.addEventListener("click", () => {
      printCurrentView("FDAI 배포 · 초기 설정 현황");
    });

    // W5-104: IAM summary print support
    document.getElementById("slIamPrintBtn")?.addEventListener("click", () => {
      printCurrentView("FDAI 사용자 · 권한 요약");
    });

    // W5-106: Memory size fdaiFormatBytes
    function updateMemorySizeBadge() {
      const badge = document.getElementById("slMemorySizeBadge");
      if (!badge) return;
      const rows = Array.from(document.querySelectorAll("#slMemoryList [data-mem-row], #slMemoryList [data-mem-ref-row]"));
      const totalBytes = rows.reduce((acc, row) => acc + new TextEncoder().encode(row.textContent || "").length, 0);
      badge.textContent = `크기: ${fmtBytes(totalBytes)} (${fmtNumber(rows.length)}건)`;
    }
    updateMemorySizeBadge();

    // W6-098..106: High contrast mode (fdaiContrast) & Display timezone (fdaiTimezone + fdai:timezone-change)
    const contrastBtns = Array.from(document.querySelectorAll("[data-sl-contrast]"));
    function applyContrastMode(modeRaw) {
      const mode = modeRaw === "high" ? "high" : "standard";
      contrastBtns.forEach((b) => b.classList.toggle("is-active", b.getAttribute("data-sl-contrast") === mode));
      if (window.fdaiContrast && typeof window.fdaiContrast.set === "function") {
        window.fdaiContrast.set(mode);
      } else {
        if (mode === "high") document.documentElement.setAttribute("data-contrast", "high");
        else document.documentElement.removeAttribute("data-contrast");
        try { localStorage.setItem("fdai-contrast", mode); } catch (_e) { window.__fdaiReportDiag?.("settings", _e); }
      }
    }
    contrastBtns.forEach((btn) => {
      btn.addEventListener("click", () => {
        const mode = btn.getAttribute("data-sl-contrast") || "standard";
        applyContrastMode(mode);
        const msg = mode === "high" ? "고대비 모드가 즉시 적용되었습니다." : "표준 대비 모드로 전환되었습니다.";
        const hint = document.getElementById("slBrowserSavedHint");
        if (hint) { hint.textContent = msg; hint.hidden = false; }
        window.fdaiAnnounce?.(msg);
        showToast(msg);
      });
    });

    const tzBtns = Array.from(document.querySelectorAll("[data-sl-tz-mode]"));
    function syncTzButtons(tzRaw) {
      const tz = tzRaw === "UTC" ? "UTC" : "Asia/Seoul";
      tzBtns.forEach((b) => b.classList.toggle("is-active", b.getAttribute("data-sl-tz-mode") === tz));
    }
    tzBtns.forEach((btn) => {
      btn.addEventListener("click", () => {
        const tz = btn.getAttribute("data-sl-tz-mode") === "UTC" ? "UTC" : "Asia/Seoul";
        syncTzButtons(tz);
        document.documentElement.setAttribute("data-display-tz", tz);
        if (window.fdaiTimezone && typeof window.fdaiTimezone.set === "function") {
          window.fdaiTimezone.set(tz);
        } else {
          try { localStorage.setItem("fdai-display-tz", tz); } catch (_e) { window.__fdaiReportDiag?.("settings", _e); }
          window.dispatchEvent(new CustomEvent("fdai:timezone-change", { detail: { timezone: tz } }));
        }
        const tzLabel = tz === "UTC" ? "UTC" : "KST (Asia/Seoul)";
        const msg = `표시 시간대가 ${tzLabel} 기준으로 즉시 적용되었습니다.`;
        const hint = document.getElementById("slBrowserSavedHint");
        if (hint) { hint.textContent = msg; hint.hidden = false; }
        const envTzLegend = document.getElementById("slEnvTzLegend");
        if (envTzLegend) envTzLegend.textContent = tz === "UTC" ? "· 표시 기준 시각: UTC (협정 세계시)" : "· 표시 기준 시각: KST (한국 표준시)";
        window.fdaiAnnounce?.(msg);
        showToast(msg);
      });
    });

    window.addEventListener("fdai:timezone-change", (ev) => {
      const nextTz = ev?.detail?.timezone
        || (window.fdaiTimezone && typeof window.fdaiTimezone.get === "function" ? window.fdaiTimezone.get() : "")
        || document.documentElement.getAttribute("data-display-tz")
        || "Asia/Seoul";
      document.documentElement.setAttribute("data-display-tz", nextTz);
      syncTzButtons(nextTz);
      const envTzLegend = document.getElementById("slEnvTzLegend");
      if (envTzLegend) envTzLegend.textContent = nextTz === "UTC" ? "· 표시 기준 시각: UTC (협정 세계시)" : "· 표시 기준 시각: KST (한국 표준시)";
      renderProvisionTab();
      renderDeliveryTab();
    });

    // W8-116: Provision run ID & model deployment ID one-click copy chips (DOM API / textContent only)
    document.querySelectorAll(".fdai-copy-chip[data-copy-target], .fdai-copy-chip[data-copy-value]").forEach((chip) => {
      chip.addEventListener("click", () => {
        const targetId = chip.getAttribute("data-copy-target");
        const rawVal = targetId
          ? (document.getElementById(targetId)?.textContent || "").trim()
          : (chip.getAttribute("data-copy-value") || "").trim();
        if (!rawVal || rawVal === "-" || rawVal === "미측정") {
          const emptyMsg = "복사할 식별자가 아직 수집되지 않았습니다.";
          window.fdaiAnnounce?.(emptyMsg);
          showToast(emptyMsg);
          return;
        }
        const origLabel = chip.textContent;
        const done = () => {
          chip.textContent = "복사됨";
          const okMsg = `식별자 ${rawVal}을(를) 클립보드에 복사했습니다.`;
          window.fdaiAnnounce?.(okMsg);
          showToast(okMsg);
          window.setTimeout(() => { chip.textContent = origLabel; }, 1400);
        };
        if (navigator.clipboard && typeof navigator.clipboard.writeText === "function") {
          navigator.clipboard.writeText(rawVal).then(done).catch(done);
        } else {
          done();
        }
      });
    });

    // W7-099: Browser storage doctor (fdaiStorageDoctor) summary + temp cache cleanup
    function renderStorageDoctorSummary() {
      const elSum = document.getElementById("slStorageDoctorSummary");
      if (!elSum) return;
      if (window.fdaiStorageDoctor && typeof window.fdaiStorageDoctor.inspect === "function") {
        try {
          const info = window.fdaiStorageDoctor.inspect();
          if (info && typeof info === "object") {
            elSum.textContent = `로컬 스토리지 ${fmtNumber(info.localKeys ?? 0)}개 키 (${fmtBytes(info.localBytes ?? 0)}) · 세션 ${fmtNumber(info.sessionKeys ?? 0)}개 키`;
            return;
          }
        } catch (_e) {
          window.__fdaiReportDiag?.("settings", _e);
        }
      }
      try {
        let localBytes = 0;
        for (let i = 0; i < localStorage.length; i++) {
          const k = localStorage.key(i) || "";
          const v = localStorage.getItem(k) || "";
          localBytes += new TextEncoder().encode(k + v).length;
        }
        elSum.textContent = `로컬 스토리지 ${fmtNumber(localStorage.length)}개 키 (${fmtBytes(localBytes)}) · 세션 ${fmtNumber(sessionStorage.length)}개 키`;
      } catch (_e) {
        window.__fdaiReportDiag?.("settings", _e);
        elSum.textContent = "브라우저 스토리지 상태를 읽을 수 없습니다.";
      }
    }
    renderStorageDoctorSummary();
    document.getElementById("slStorageDoctorScanBtn")?.addEventListener("click", () => {
      renderStorageDoctorSummary();
      showToast("브라우저 스토리지 진단을 완료했습니다.");
    });
    document.getElementById("slStorageDoctorCleanBtn")?.addEventListener("click", () => {
      let removed = 0;
      if (window.fdaiStorageDoctor && typeof window.fdaiStorageDoctor.cleanTemp === "function") {
        try {
          const res = window.fdaiStorageDoctor.cleanTemp();
          removed = typeof res === "number" ? res : Number(res?.removed || 0);
        } catch (_e) {
          window.__fdaiReportDiag?.("settings", _e);
        }
      } else {
        try {
          const toRemove = [];
          for (let i = 0; i < localStorage.length; i++) {
            const k = localStorage.key(i) || "";
            if (/^(fdai-tmp-|fdai-cache-|fdai_cache_)/i.test(k)) toRemove.push(k);
          }
          toRemove.forEach((k) => { localStorage.removeItem(k); removed += 1; });
        } catch (_e) {
          window.__fdaiReportDiag?.("settings", _e);
        }
      }
      renderStorageDoctorSummary();
      showToast(`임시 캐시 ${fmtNumber(removed)}건을 정리했습니다.`);
    });

    // W7-100: Environment unmeasured collector recovery checklist
    document.getElementById("slEnvAddChecklistBtn")?.addEventListener("click", () => {
      const unmeasured = Array.from(document.querySelectorAll('#slCollectorList [data-collector-row][data-collector-status="unmeasured"]'))
        .map((row) => ({
          title: `[수집기 복구] ${row.querySelector("strong")?.textContent?.trim() || "미수집 수집기"}`,
          detail: row.querySelector(".disc-body")?.textContent?.replace(/\s+/g, " ").trim() || "",
        }));
      const items = unmeasured.length ? unmeasured : [{ title: "[수집기 점검] 전체 수집기 상태 재확인" }];
      const cnt = addRunbookChecklistItems("settings-environment", items);
      showToast(`운영 체크리스트에 수집기 복구 항목 ${fmtNumber(cnt)}건을 추가했습니다.`);
    });

    // W7-101: Provision batch send incomplete onboarding items to runbook checklist
    document.getElementById("slOnbSendChecklistBtn")?.addEventListener("click", () => {
      const items = (isLiveMode() ? (liveOnbItems || []) : SAMPLE_ONBOARDING_ITEMS)
        .filter((it) => !it.done)
        .map((it) => ({ title: `[초기 설정] ${it.title}`, detail: it.detail || "" }));
      if (!items.length) {
        showToast("전송할 미완료 초기 설정 항목이 없습니다.");
        return;
      }
      const cnt = addRunbookChecklistItems("settings-scope", items);
      showToast(`미완료 초기 설정 ${fmtNumber(cnt)}건을 운영 체크리스트로 일괄 전송했습니다.`);
    });

    // W7-103: Runtime safety policy review checklist
    document.getElementById("slRuntimeAddChecklistBtn")?.addEventListener("click", () => {
      const profile = document.getElementById("slAutonomyProfile")?.value || "multi-operator-shadow";
      const expiry = document.getElementById("slApprovalExpiry")?.value || "15";
      const cnt = addRunbookChecklistItems("settings-runtime", [
        { title: `[운영 정책 검토] 자율성 프로필(${profile}) 및 승인 만료(${expiry}분) 안전 경계 검증` },
      ]);
      showToast(`운영 체크리스트에 안전 정책 검토 항목 ${fmtNumber(cnt)}건을 추가했습니다.`);
    });

    // W7-104: IAM missing RBAC permission request checklist
    document.getElementById("slIamAddChecklistBtn")?.addEventListener("click", () => {
      const pending = Array.from(document.querySelectorAll("#slIamInboxList [data-iam-req-badge]"))
        .map((b) => b.closest(".sl-flat-item")?.querySelector("strong")?.textContent?.trim())
        .filter(Boolean)
        .map((name) => ({ title: `[IAM 검토] ${name}` }));
      const items = pending.length ? pending : [{ title: "[IAM 점검] 누락 RBAC 권한 요청 및 3-Tier 권한 그룹 검토" }];
      const cnt = addRunbookChecklistItems("settings-iam", items);
      showToast(`운영 체크리스트에 RBAC 점검 항목 ${fmtNumber(cnt)}건을 추가했습니다.`);
    });

    // W7-105: Integrations DLQ failed item recovery checklist
    document.getElementById("slDelivAddChecklistBtn")?.addEventListener("click", () => {
      const allRows = isLiveMode() ? (liveDelivRows || []) : SAMPLE_DELIV_ROWS;
      const dlqRows = allRows
        .filter((r) => r.tone === "sec" || r.tone === "sre" || Boolean(r.isDlq))
        .map((r) => ({ title: `[DLQ 복구] ${r.ch} · ${r.id} (${r.status})`, detail: r.ref || "" }));
      const items = dlqRows.length ? dlqRows : [{ title: "[알림 전송 점검] 서킷 브레이커 및 DLQ 보관함 상태 확인" }];
      const cnt = addRunbookChecklistItems("settings-integrations", items);
      showToast(`운영 체크리스트에 DLQ 복구 항목 ${fmtNumber(cnt)}건을 추가했습니다.`);
    });

    // W7-106: Diagnostics unhealthy service inspection checklist
    document.getElementById("slDiagAddChecklistBtn")?.addEventListener("click", () => {
      const badRows = Array.from(document.querySelectorAll("#slDiagServiceTbody tr"))
        .filter((tr) => !tr.querySelector(".tone-live"))
        .map((tr) => {
          const name = tr.children[0]?.textContent?.trim() || tr.getAttribute("data-diag-service") || "서비스";
          const port = tr.children[1]?.textContent?.trim() || "";
          return { title: `[서비스 점검] ${name} (${port}) 응답 상태 확인` };
        });
      const items = badRows.length ? badRows : [{ title: "[진단 점검] 6대 핵심 서비스 및 4종 인프라 헬스 상태 재확인" }];
      const cnt = addRunbookChecklistItems("settings-diagnostics", items);
      showToast(`운영 체크리스트에 서비스 점검 항목 ${fmtNumber(cnt)}건을 추가했습니다.`);
    });

    // React to Live/Sample mode toggles
    window.addEventListener("fdai:data-mode-change", () => {
      if (isLiveMode()) {
        liveDelivRows = null;
        const activePanel = document.querySelector(".panel-view[data-panel-id]:not([hidden])")?.getAttribute("data-panel-id");
        if (activePanel === "settings-provision" || activePanel === "settings-scope") {
          hydrateProvisionAndOnboarding().catch(() => {});
          if (activePanel === "settings-scope") {
            window.fdaiSettingsAzureScope?.hydrate?.();
          }
        } else if (activePanel === "settings-integrations") {
          hydrateDeliveryTab().catch(() => {});
        }
      } else {
        applySampleProvisionView();
        renderDeliveryTab();
      }
    });

    // Sync URL state on popstate / fdai:urlstatechange
    const syncFromLocation = () => {
      const path = location.pathname.replace(/\/+$/, "");
      if (path === "/settings/provision") syncProvisionFromUrl();
      if (path === "/settings/integrations") syncIntegrationsTabFromUrl();
    };
    window.addEventListener("popstate", syncFromLocation);
    window.addEventListener("fdai:urlstatechange", syncFromLocation);
  }

  window.fdaiSettingsProvision = {
    hydrate: hydrateProvisionAndOnboarding,
    setSection: setProvSection,
    syncFromUrl: syncProvisionFromUrl,
    applySample: applySampleProvisionView,
  };

  window.fdaiSettingsDelivery = {
    hydrate: hydrateDeliveryTab,
    setTab: setIntegrationsTab,
    syncFromUrl: syncIntegrationsTabFromUrl,
    render: renderDeliveryTab,
  };

  if (document.readyState === "loading") {
    document.addEventListener("DOMContentLoaded", () => {
      bindEvents();
      syncProvisionFromUrl();
      syncIntegrationsTabFromUrl();
      if (!isLiveMode()) {
        applySampleProvisionView();
        renderDeliveryTab();
      }
    });
  } else {
    bindEvents();
    syncProvisionFromUrl();
    syncIntegrationsTabFromUrl();
    if (!isLiveMode()) {
      applySampleProvisionView();
      renderDeliveryTab();
    }
  }
})();
