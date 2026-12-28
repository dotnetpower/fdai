    // Runtime autonomy profile risk checklist & safety boundary guide (C100-108)
    const autonomySel = document.getElementById("slAutonomyProfile");
    const riskBox = document.getElementById("slRuntimeRiskChecklist");
    const riskBadge = document.getElementById("slRuntimeRiskBadge");
    const riskDesc = document.getElementById("slRuntimeRiskDesc");
    const AUTONOMY_RISK_META = {
      "multi-operator-shadow": { tone: "live", badge: ["기본값", "Default"], desc: ["승인자 한 명이 승인한 조치만 실행합니다.", "Only actions approved by one approver are carried out."] },
      "single-operator-prod": { tone: "sre", badge: ["확인 필요", "Please confirm"], desc: ["승인 절차는 기본값과 같습니다. 운영자가 한 명인 환경이라고 표시할 때 고르세요.", "Approvals work as in the default. Choose this to mark an environment with a single operator."] },
      "strict-readonly": { tone: "sre", badge: ["확인 필요", "Please confirm"], desc: ["승인한 조치도 실행하지 않습니다. 조회, 분석, 제안만 합니다.", "Even approved actions are not carried out. FDAI only views, analyzes and suggests."] },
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
        riskBadge.replaceChildren(el("span", "cs-dot"), document.createTextNode(dt(...meta.badge)));
      }
      if (riskDesc) riskDesc.textContent = dt(...meta.desc);
      const diffBox = document.getElementById("slRuntimeAutonomyDiff");
      const diffBefore = document.getElementById("slRuntimeDiffBefore");
      const diffAfter = document.getElementById("slRuntimeDiffAfter");
      if (diffBox && diffBefore && diffAfter) {
        diffBox.hidden = !changed;
        const label = (value) => Array.from(autonomySel.options).find((o) => o.value === value)?.textContent.trim() || value;
        diffBefore.textContent = label(initVal);
        diffAfter.textContent = label(val);
      }
    }
    autonomySel?.addEventListener("change", syncRuntimeRiskChecklist);
    ["fdai:locale-change", "fdai:i18n-ready"].forEach((name) => window.addEventListener(name, syncRuntimeRiskChecklist));
    syncRuntimeRiskChecklist();

    // W2-099: General settings display/account JSON safe copy
    document.getElementById("slGeneralCopyJsonBtn")?.addEventListener("click", () => {
      const payload = {
        panel: "settings-general",
        mode: "live",
        theme: document.documentElement.getAttribute("data-theme") === "dark" ? "dark" : "light",
        locale: document.getElementById("slLocaleSelect")?.value || "ko",
        reduced_motion: document.getElementById("slReducedMotionSwitch")?.getAttribute("aria-checked") === "true",
        collapse_chat_trace: document.getElementById("slCollapseTraceSwitch")?.getAttribute("aria-checked") === "true",
        show_token_usage: document.getElementById("slShowTokenSwitch")?.getAttribute("aria-checked") === "true",
        capture_model_trace: document.getElementById("slCaptureTraceSwitch")?.getAttribute("aria-checked") === "true",
        timezone: (document.getElementById("slTzInput")?.value || "Asia/Seoul").trim(),
        copied_at: new Date().toISOString(),
      };
      safeCopyJson(payload, "현재 표시 환경설정 JSON을 클립보드에 복사했습니다.");
    });

    // W2-101: Provision summary JSON copy
    document.getElementById("slProvCopyJsonBtn")?.addEventListener("click", () => {
      const { path, tab, provision } = setup();
      const rows = provision?.[tab] || [];
      const payload = {
        panel: "settings-provision",
        mode: "live",
        section: "provision",
        deployment_path: path,
        run_id: provision?.run?.id || "-",
        progress: provision ? `${provision.confirmed} / ${provision.stages.length}` : "미측정",
        active_tab: tab,
        stages: rows.map((r) => ({ id: r.id, label: r.title, tone: r.badge.tone, badge: r.badge.text })),
        copied_at: new Date().toISOString(),
      };
      safeCopyJson(payload, "배포 단계 요약 JSON을 클립보드에 복사했습니다.");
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
      const filtered = visibleDeliveries();
      const payload = {
        panel: "settings-integrations-delivery",
        mode: "live",
        filter: delivChannelFilter,
        total_count: (liveDelivRows || []).length,
        filtered_count: filtered.length,
        items: filtered,
        copied_at: new Date().toISOString(),
      };
      safeCopyJson(payload, `알림 전송 이력 ${filtered.length}건 JSON을 클립보드에 복사했습니다.`);
    });

    // W2-106: Diagnostics 6-service report JSON safe copy
    document.getElementById("slDiagCopyReportJsonBtn")?.addEventListener("click", () => {
      const rows = Array.from(document.querySelectorAll("#slDiagServiceTbody tr[data-diag-service]")).map((tr) => {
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
        mode: "live",
        healthy_summary: setup().services ? `${setup().services.ok} / ${setup().services.expected}` : "미측정",
        checked_at: window.fdaiSetupPanels.checkedAt("diagnostics") || "미측정",
        services: rows,
        redacted: true,
        secrets_included: false,
        copied_at: new Date().toISOString(),
      };
      safeCopyJson(payload, `서비스 진단 리포트 JSON(${rows.length}건)을 클립보드에 복사했습니다.`);
    });

    // W3-101: Collector field column picker (00e-setup-panels.js marks the search word)
    const colPickerBtn = document.getElementById("slCollectorColPickerBtn");
    const colPickerMenu = document.getElementById("slCollectorColPickerMenu");
    if (colPickerBtn && colPickerMenu) {
      const fields = [
        { key: "sub", label: "세부 설명" },
        { key: "status", label: "상태 배지" },
        { key: "reason", label: "차단 사유" },
      ];
      const frag = document.createDocumentFragment();
      fields.forEach((f) => {
        const lbl = document.createElement("label");
        lbl.className = "sl-col-picker-item";
        const cb = document.createElement("input");
        cb.type = "checkbox";
        cb.checked = true;
        cb.addEventListener("change", () => window.fdaiSetupPanels.toggleField(f.key, cb.checked));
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
      const items = setup().onboarding?.rows || [];
      const doneCnt = items.filter((it) => it.state === "ok").length;
      const pct = items.length ? Math.round((doneCnt / items.length) * 100) : 0;
      const lines = [
        `# FDAI 초기 설정 체크리스트 (${doneCnt} / ${items.length} 완료 · ${pct}%)`,
        "",
        ...items.map((it) => `- [${it.state === "ok" ? "x" : " "}] **${it.title}** - ${it.badge.text}${it.sub ? `, ${it.sub}` : ""}`),
      ];
      safeCopyText(lines.join("\n"), "초기 설정 체크리스트 마크다운 요약을 복사했습니다.");
    });

    // W3-103: T1 latency table column picker
    attachTableColumnPicker("slT1ColPickerBtn", "slT1ColPickerMenu", "slT1LatencyTable");

    // W3-104: Runtime policy Markdown summary copy + fdaiPushActivity log
    document.getElementById("slRuntimeCopyMdBtn")?.addEventListener("click", () => {
      const label = (id) => document.getElementById(id)?.selectedOptions?.[0]?.textContent?.trim() || "";
      const on = document.getElementById("slOutageAlertSwitch")?.getAttribute("aria-checked") !== "false";
      const md = [
        `# ${dt("FDAI 운영 정책 요약", "FDAI operations policy")}`,
        "",
        `- ${dt("자동화 실행 범위", "How far automation goes")}: ${label("slAutonomyProfile")}`,
        `- ${dt("승인 요청의 유효 시간", "Time to answer an approval request")}: ${label("slApprovalExpiry")}`,
        `- ${dt("리소스 장애 알림", "Alerts for resource outages")}: ${on ? dt("켜짐", "On") : dt("꺼짐", "Off")}`,
        `- ${dt("에이전트 토론 한 차례의 시간 제한", "Time limit for one round of agent discussion")}: ${document.getElementById("slTurnBudget")?.value || "35"} ${dt("초", "seconds")}`,
        `- ${dt("동시에 하는 에이전트 토론", "Agent discussions at the same time")}: ${document.getElementById("slBatchConcurrency")?.value || "1"}`,
        `- ${dt("항상 켜짐: 새 자동화는 관찰만 하면서 시작, 답이 없으면 거부", "Always on: new automation only watches at first, no answer means no")}`,
      ].join("\n");
      safeCopyText(md, dt("운영 정책 요약을 복사했습니다.", "The policy summary was copied."));
      pushSettingsActivity(dt("운영 정책 요약 복사", "Copied the policy summary"), label("slAutonomyProfile"));
    });
    autonomySel?.addEventListener("change", () => {
      pushSettingsActivity(dt("자동화 실행 범위 선택", "Chose how far automation goes"), autonomySel.selectedOptions?.[0]?.textContent?.trim() || autonomySel.value);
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
      delivShown = DELIV_PAGE;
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
      const items = window.fdaiSetupPanels.visibleCollectors().map((r) => ({
        id: r.id,
        status: r.raw.state,
        name: r.title,
        summary: r.raw.about,
        block_reason: r.raw.reason,
        latency: r.raw.latency,
        observed_at: r.raw.at,
      }));
      safeExportJsonl("fdai-collectors.jsonl", items, `수집기 상태 ${items.length}건을 JSONL로 내보냈습니다.`);
    });

    // W4-101: Provision / Onboarding checklist JSONL export
    document.getElementById("slProvExportJsonlBtn")?.addEventListener("click", () => {
      const { tab, provision, onboarding } = setup();
      const stageRows = (provision?.[tab] || [])
        .map((r) => ({ kind: `provision:${tab}`, id: r.id, label: r.title, tone: r.badge.tone, badge: r.badge.text, detail: r.sub || "" }));
      const onbRows = (onboarding?.rows || [])
        .map((it) => ({ kind: "onboarding", id: it.id, done: it.state === "ok", title: it.title, detail: it.sub || "" }));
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
      const items = visibleDeliveries();
      safeExportJsonl(`fdai-delivery-history-${delivChannelFilter.toLowerCase()}.jsonl`, items, dt(`보낸 알림 ${items.length}건을 JSONL로 내보냈습니다.`, `Exported ${items.length} alerts as JSONL.`));
    });

    // W4-106: Diagnostics & Memory JSONL export
    document.getElementById("slDiagExportJsonlBtn")?.addEventListener("click", () => {
      const items = Array.from(document.querySelectorAll("#slDiagServiceTbody tr[data-diag-service]")).map((tr) => {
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
      const items = window.fdaiMemoryScreen.exportRows();
      safeExportJsonl("fdai-operational-memory.jsonl", items, dt(`메모 ${items.length}건을 저장했습니다.`, `Saved ${items.length} notes.`));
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
        if (envTzLegend) envTzLegend.textContent = tz === "UTC" ? "표시 기준 시각: UTC (협정 세계시)" : "표시 기준 시각: KST (한국 표준시)";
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
      if (envTzLegend) envTzLegend.textContent = nextTz === "UTC" ? "표시 기준 시각: UTC (협정 세계시)" : "표시 기준 시각: KST (한국 표준시)";
      renderDeliveryTab();
    });

    // W8-116: Provision run ID & model deployment ID one-click copy chips (DOM API / textContent only)
    document.querySelectorAll(".fdai-copy-chip[data-copy-target], .fdai-copy-chip[data-copy-value]").forEach((chip) => {
      chip.addEventListener("click", () => {
        const targetId = chip.getAttribute("data-copy-target");
        const rawVal = targetId
          ? (document.getElementById(targetId)?.textContent || "").trim()
          : (chip.getAttribute("data-copy-value") || "").trim();
        if (!rawVal || ["-", "미측정", "기록 없음"].includes(rawVal)) {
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
        const failed = () => {
          const failMsg = "클립보드 복사에 실패했습니다. 브라우저 권한을 확인하세요.";
          window.fdaiAnnounce?.(failMsg);
          showToast(failMsg);
        };
        if (navigator.clipboard && typeof navigator.clipboard.writeText === "function") {
          navigator.clipboard.writeText(rawVal).then(done, failed);
        } else {
          failed();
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
            elSum.textContent = window.fdaiPeoplePanels.t(`${fmtBytes(info.local.bytes)} 사용 중`, `${fmtBytes(info.local.bytes)} in use`);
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
        elSum.textContent = window.fdaiPeoplePanels.t(`${fmtBytes(localBytes)} 사용 중`, `${fmtBytes(localBytes)} in use`);
      } catch (_e) {
        window.__fdaiReportDiag?.("settings", _e);
        elSum.textContent = window.fdaiPeoplePanels.t("저장 공간을 읽을 수 없습니다.", "The storage cannot be read.");
      }
    }
    renderStorageDoctorSummary();
    document.getElementById("slStorageDoctorScanBtn")?.addEventListener("click", () => {
      renderStorageDoctorSummary();
      showToast(window.fdaiPeoplePanels.t("저장 공간을 다시 확인했습니다.", "Checked the storage again."));
    });
    document.getElementById("slStorageDoctorCleanBtn")?.addEventListener("click", () => {
      let removed = 0;
      if (window.fdaiStorageDoctor && typeof window.fdaiStorageDoctor.clearTransientCaches === "function") {
        try {
          removed = Number(window.fdaiStorageDoctor.clearTransientCaches() || 0);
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
      if (!setup().collectors) return showToast(window.FdaiParts.tx("수집기 상태를 아직 불러오지 못했습니다.", "The collectors are not loaded yet."));
      const items = setup().collectors.rows
        .filter((r) => r.state !== "ok")
        .map((r) => ({ title: `[수집기 복구] ${r.title}`, detail: r.raw.reason }));
      if (!items.length) return showToast(window.FdaiParts.tx("복구할 수집기가 없습니다.", "No collector needs recovery."));
      const cnt = addRunbookChecklistItems("settings-environment", items);
      showToast(`운영 체크리스트에 수집기 복구 항목 ${fmtNumber(cnt)}건을 추가했습니다.`);
    });

    // W7-101: Provision batch send incomplete onboarding items to runbook checklist
    document.getElementById("slOnbSendChecklistBtn")?.addEventListener("click", () => {
      const items = (setup().onboarding?.rows || [])
        .filter((it) => it.state !== "ok")
        .map((it) => ({ title: `[초기 설정] ${it.title}`, detail: it.sub || "" }));
      if (!items.length) {
        showToast("전송할 미완료 초기 설정 항목이 없습니다.");
        return;
      }
      const cnt = addRunbookChecklistItems("settings-scope", items);
      showToast(`미완료 초기 설정 ${fmtNumber(cnt)}건을 운영 체크리스트로 일괄 전송했습니다.`);
    });

    // W7-103: Runtime safety policy review checklist
    document.getElementById("slRuntimeAddChecklistBtn")?.addEventListener("click", () => {
      const label = (id) => document.getElementById(id)?.selectedOptions?.[0]?.textContent?.trim() || "";
      const cnt = addRunbookChecklistItems("settings-runtime", [
        { title: dt(`[운영 정책 검토] 실행 범위 "${label("slAutonomyProfile")}", 승인 유효 시간 "${label("slApprovalExpiry")}"이 맞는지 확인`, `[Policy review] Check the scope "${label("slAutonomyProfile")}" and the approval time "${label("slApprovalExpiry")}"`) },
      ]);
      showToast(dt(`점검 목록에 ${fmtNumber(cnt)}건을 추가했습니다.`, `Added ${fmtNumber(cnt)} items to the checklist.`));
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

    // W7-105: checklist of the alerts that did not arrive
    document.getElementById("slDelivAddChecklistBtn")?.addEventListener("click", () => {
      const failed = (liveDelivRows || []).filter((r) => !r.sent)
        .map((r) => ({ title: dt(`[알림 전송] ${r.channel} ${r.name}: ${r.status}`, `[Sent alerts] ${r.channel} ${r.name}: ${r.status}`), detail: [r.reason, r.id].filter(Boolean).join(" · ") }));
      const items = failed.length ? failed : [{ title: dt("[알림 전송] 채널마다 알림이 잘 도착하는지 확인", "[Sent alerts] Check that alerts arrive in each channel") }];
      const cnt = addRunbookChecklistItems("settings-integrations", items);
      showToast(dt(`운영 체크리스트에 ${fmtNumber(cnt)}건을 추가했습니다.`, `Added ${fmtNumber(cnt)} items to the runbook checklist.`));
    });

    // W7-106: Diagnostics unhealthy service inspection checklist
    document.getElementById("slDiagAddChecklistBtn")?.addEventListener("click", () => {
      const { services, components } = setup();
      if (!services) return showToast(window.FdaiParts.tx("진단 결과를 아직 불러오지 못했습니다.", "The check result is not loaded yet."));
      // A service this installation does not use is not a fault.
      const items = services.bad.concat(components.rows.filter((r) => r.state === "check"))
        .map((r) => ({ title: `[서비스 점검] ${r.title}${r.port ? ` (${r.port})` : ""}`, detail: r.sub || r.badge.text }));
      if (!items.length) return showToast(window.FdaiParts.tx("점검이 필요한 서비스가 없습니다.", "No service needs a check."));
      const cnt = addRunbookChecklistItems("settings-diagnostics", items);
      showToast(`운영 체크리스트에 서비스 점검 항목 ${fmtNumber(cnt)}건을 추가했습니다.`);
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
    });
  } else {
    bindEvents();
    syncProvisionFromUrl();
    syncIntegrationsTabFromUrl();
  }
})();
