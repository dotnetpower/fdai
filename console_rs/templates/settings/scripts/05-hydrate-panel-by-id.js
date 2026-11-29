    async function hydratePanelById(pid, opts) {
      if (!isLiveMode() || !pid || !SETTINGS_IDS.has(pid)) return;
      const force = Boolean(opts?.force);
      const lastAt = panelHydratedAt.get(pid) || 0;
      if (!force && lastAt > 0 && (Date.now() - lastAt) < PANEL_FRESH_TTL_MS) {
        if (pendingDeepLinkItemId && pid === getActivePanelId() && applyDeepLinkSelection(pendingDeepLinkItemId)) {
          pendingDeepLinkItemId = null;
        }
        reapplySelectedHighlight();
        return;
      }
      if (!force && panelHydrateInflight.has(pid)) {
        return panelHydrateInflight.get(pid);
      }
      captureSampleSnapshots();
      abortInactivePanelRequests(pid);
      const prevCtrl = panelAbortControllers.get(pid);
      if (prevCtrl) {
        try { prevCtrl.abort(); } catch (_e) {}
      }
      const ctrl = new AbortController();
      panelAbortControllers.set(pid, ctrl);

      const job = (async () => {
        activePanelFetchSignal = ctrl.signal;
        const panelBody = document.querySelector(`.panel-view[data-panel-id="${pid}"] .settings-body`);
        if (panelBody) panelBody.setAttribute("aria-busy", "true");
        try {
          if (pid === "settings-general") await hydrateGeneralPanel();
          else if (pid === "settings-environment") await hydrateEnvironmentPanel();
          else if (pid === "settings-models") await hydrateModelsPanel();
          else if (pid === "settings-runtime") await hydrateRuntimePanel();
          else if (pid === "settings-iam") {
            await Promise.allSettled([hydrateIamPanel(), hydrateAzureIamGroups()]);
          }
          else if (pid === "settings-integrations") await hydrateIntegrationsPanel();
          else if (pid === "settings-diagnostics") await refreshDiagnosticsProbe(true, ctrl.signal);
          else if (pid === "settings-memory") await hydrateMemoryPanel();
          if (!ctrl.signal.aborted) {
            panelHydratedAt.set(pid, Date.now());
            if (pendingDeepLinkItemId && pid === getActivePanelId() && applyDeepLinkSelection(pendingDeepLinkItemId)) {
              pendingDeepLinkItemId = null;
            }
            reapplySelectedHighlight();
          }
        } finally {
          enhanceSettingsCode();
          annotateSettingsActions();
          if (activePanelFetchSignal === ctrl.signal) {
            activePanelFetchSignal = null;
          }
          if (panelAbortControllers.get(pid) === ctrl) {
            if (panelBody) panelBody.setAttribute("aria-busy", "false");
            panelAbortControllers.delete(pid);
          }
          if (panelHydrateInflight.get(pid) === job) panelHydrateInflight.delete(pid);
        }
      })();
      panelHydrateInflight.set(pid, job);
      return job;
    }

    function shimmerActivePanel(panelId, isDelta) {
      if (isReducedMotionActive()) return;
      const sh = shimmerApi();
      if (!sh) return;
      const topBar = document.getElementById("slLiveBoundaryBar");
      const topPulse = document.getElementById("slLivePulseSummary");
      if (topBar && !topBar.hidden) sh.border(topBar, 1150);
      if (topPulse) sh.pulse(topPulse, 1150);

      if (panelId === "settings-environment") {
        sh.border(document.getElementById("slEnvVenueStrip"), 1150);
        sh.pulse(document.getElementById("slEnvLivePulse"), 1150);
        const liveCards = document.querySelectorAll('#slCollectorList [data-collector-status="live"]');
        const cap = isDelta ? liveCards.length : Math.min(liveCards.length, 3);
        for (let i = 0; i < cap; i++) sh.bg(liveCards[i], 1100);
      } else if (panelId === "settings-diagnostics") {
        sh.border(document.getElementById("slDiagVenueStrip"), 1150);
        sh.pulse(document.getElementById("slDiagLivePulse"), 1150);
        const pgCard = document.querySelector('#slDiagInfraGrid [data-infra-id="postgres"]');
        if (pgCard) {
          sh.border(pgCard, 1200);
          sh.bg(pgCard, 1200);
        }
        if (isDelta) {
          document.querySelectorAll("#slDiagServiceTbody tr").forEach((tr) => sh.bg(tr, 1050));
          document.querySelectorAll("#slDiagInfraGrid .sl-infra-card:not(.is-unmeasured)").forEach((c) => sh.bg(c, 1050));
        }
      } else if (panelId === "settings-models") {
        sh.pulse(document.getElementById("slModelsStatusBadge"), 1150);
        const catGroup = document.getElementById("slModelsCatalogTitle")?.closest(".settings-group");
        if (catGroup) sh.border(catGroup, 1150);
        if (isDelta) {
          document.querySelectorAll("#slModelsCatalogBody tr").forEach((tr) => sh.bg(tr, 1050));
        }
      } else if (panelId === "settings-iam") {
        sh.pulse(document.getElementById("slIamBadge"), 1150);
        if (isDelta) {
          document.querySelectorAll("#slIamUserTbody tr").forEach((tr) => sh.bg(tr, 1050));
        }
      } else if (panelId === "settings-integrations") {
        sh.pulse(document.getElementById("slIntegrationsBadge"), 1150);
        sh.border(document.getElementById("slIntegrationsDbSummary"), 1150);
      } else if (panelId === "settings-general") {
        sh.pulse(document.getElementById("slGeneralStatusBadge"), 1150);
      } else if (panelId === "settings-runtime") {
        sh.pulse(document.getElementById("slRuntimeRevBadge"), 1150);
      } else if (panelId === "settings-memory") {
        sh.pulse(document.getElementById("slMemoryStatusBadge"), 1150);
        if (isDelta) sh.border(document.getElementById("slRetentionPolicyGroup"), 1100);
      }
    }

    let lastAppliedPulseTick = null;
    let lastDeltaRefreshAt = 0;
    let lastLivePulseRxMs = 0;
    let lastLiveClockStr = "";
    let relativeClockTimer = null;

    function refreshRelativeClockLabels() {
      if (document.hidden) return;
      if (!isLiveMode() || !lastLivePulseRxMs || !lastLivePulsePayload) return;
      if (lastLivePulsePayload.measurement_status !== "measured") return;
      const age = formatRelativeAgeKo(lastLivePulseRxMs);
      const clockWithAge = age ? `${lastLiveClockStr} · ${age}` : lastLiveClockStr;
      const lat = typeof lastLivePulsePayload.db_latency_ms === "number" ? `${lastLivePulsePayload.db_latency_ms}ms` : "미측정";
      const topPulse = document.getElementById("slLivePulseSummary");
      if (topPulse) topPulse.textContent = age ? `실시간 연결됨 · DB 응답 ${lat} · ${age}` : `실시간 연결됨 · DB 응답 ${lat}`;
      const envChecked = document.getElementById("slEnvCheckedAt");
      if (envChecked && lastLiveClockStr) envChecked.textContent = clockWithAge;
      const diagTs = document.getElementById("slDiagTimestamp");
      if (diagTs && lastLiveClockStr) diagTs.textContent = clockWithAge;
    }

    function ensureRelativeClockTicker() {
      if (relativeClockTimer || document.hidden || !isLiveMode()) return;
      relativeClockTimer = window.setInterval(refreshRelativeClockLabels, 5000);
    }

    function stopRelativeClockTicker() {
      if (relativeClockTimer) {
        window.clearInterval(relativeClockTimer);
        relativeClockTimer = null;
      }
    }

    function hasActiveUserInteraction(panelId) {
      if (document.querySelector(".sl-action-confirm, [data-mem-del-confirm]:not([hidden]), #slGeneralDefaultsConfirm:not([hidden]), #slUnsavedPrompt:not([hidden])")) {
        return true;
      }
      if (panelId && (isFormPanelDirty(panelId) || isPanelSaveInFlight(panelId))) {
        return true;
      }
      const panelEl = panelId ? document.querySelector(`.panel-view[data-panel-id="${panelId}"]`) : null;
      const activeEl = document.activeElement;
      if (panelEl && activeEl && panelEl.contains(activeEl) && /^(INPUT|TEXTAREA|SELECT)$/.test(activeEl.tagName)) {
        return true;
      }
      if (panelId === "settings-iam") {
        const hasDraftReason = Array.from(document.querySelectorAll("#slIamInboxList [data-iam-reason]"))
          .some((el) => (el.value || "").trim().length > 0);
        if (hasDraftReason) return true;
      }
      return false;
    }

    document.addEventListener("visibilitychange", () => {
      if (document.hidden) {
        stopRelativeClockTicker();
      } else if (isLiveMode()) {
        refreshRelativeClockLabels();
        if (lastLivePulseRxMs) ensureRelativeClockTicker();
      }
    }, { passive: true });

    window.addEventListener("pagehide", () => {
      stopRelativeClockTicker();
      abortInactivePanelRequests(null);
      if (diagAbortController) {
        try { diagAbortController.abort(); } catch (_e) {}
        diagAbortController = null;
      }
      document.querySelectorAll("[data-sl-form-panel]").forEach((p) => cancelPanelAutoSave(p));
      if (toastTimer) { window.clearTimeout(toastTimer); toastTimer = null; }
      if (browserSavedHintTimer) { window.clearTimeout(browserSavedHintTimer); browserSavedHintTimer = null; }
      hideRevealedWebhookUrls();
    }, { passive: true });

    function applyLivePulse(payload) {
      if (!payload || !isLiveMode() || document.hidden) return;
      if (payload.tick != null && payload.tick === lastAppliedPulseTick) return;
      lastAppliedPulseTick = payload.tick ?? null;
      lastLivePulsePayload = payload;
      lastLivePulseRxMs = Date.now();
      lastLiveClockStr = nowTime(lastLivePulseRxMs);
      ensureRelativeClockTicker();

      const measured = payload.measurement_status === "measured";
      syncStreamingMarks(measured);
      const lat = typeof payload.db_latency_ms === "number" ? `${payload.db_latency_ms}ms` : "미측정";
      const auditTotal = payload.audit_total != null ? Number(payload.audit_total).toLocaleString() : "—";
      const pulseLine = measured
        ? `실시간 연결됨 · DB 응답 ${lat}`
        : "실시간 미연결";

      const topPulse = document.getElementById("slLivePulseSummary");
      if (topPulse) topPulse.textContent = measured ? `${pulseLine} · 방금 전` : pulseLine;

      const envPulse = document.getElementById("slEnvLivePulse");
      if (envPulse) envPulse.textContent = pulseLine;
      const envChecked = document.getElementById("slEnvCheckedAt");
      if (envChecked && measured) envChecked.textContent = `${lastLiveClockStr} · 방금 전`;

      const diagPulse = document.getElementById("slDiagLivePulse");
      const pgInfo = lastDiagnosticsPayload?.infrastructure?.postgres;
      const dbSizePart = pgInfo?.database_size ? ` · ${pgInfo.database_size}` : "";
      if (diagPulse) diagPulse.textContent = measured
        ? `실시간 연결됨 · DB 응답 ${lat}${dbSizePart}`
        : "실시간 미연결";
      const diagTs = document.getElementById("slDiagTimestamp");
      if (diagTs && measured) diagTs.textContent = `${lastLiveClockStr} · 방금 전`;

      const pgSub = document.querySelector('#slDiagInfraGrid [data-infra-id="postgres"] .wb-item-sub');
      if (pgSub && measured) {
        pgSub.textContent = `실시간 연결됨 · DB 응답 ${lat}${dbSizePart} · 감사 기록 ${auditTotal}건`;
      }

      const activePid = getActivePanelId();
      const hasDelta = Boolean((payload.delta_audit || 0) > 0 || (payload.delta_watermark || 0) > 0);
      if (measured) {
        shimmerActivePanel(activePid, hasDelta);
      }
      if (measured && hasDelta && (Date.now() - lastDeltaRefreshAt) > 4000 && !hasActiveUserInteraction(activePid)) {
        lastDeltaRefreshAt = Date.now();
        hydratePanelById(activePid)
          .then(() => {
            if (isLiveMode()) shimmerActivePanel(activePid, true);
          })
          .catch(() => {});
      }
    }

    window.addEventListener("fdai:live-pulse", (ev) => {
      applyLivePulse(ev?.detail);
    });

    async function syncLiveBoundaryBar() {
      const bar = document.getElementById("slLiveBoundaryBar");
      const retryBtn = document.getElementById("slBoundaryRetryBtn");
      if (!bar) return;
      if (!isLiveMode()) {
        syncStreamingMarks(false);
        if (retryBtn) retryBtn.hidden = true;
        bar.hidden = true;
        return;
      }
      const res = await callSettingsApi("/api/v4/settings/summary", "GET", undefined, { noPanelAbort: true });
      if (res?.aborted || !isLiveMode()) return;
      const badge = document.getElementById("slLiveBoundaryBadge");
      const text = document.getElementById("slLiveBoundaryText");
      if (!res.ok || !res.data) {
        // R080: Graceful degradation on DB/API outage — safe read-only mode + zero crash + retry button
        syncStreamingMarks(false);
        syncReadonlyPills(false);
        setBadgeElement(badge, "neutral", "실시간 미연결 · 안전 읽기 전용");
        if (text) {
          text.textContent = "설정 API 또는 PostgreSQL 연결이 일시 중단되어 안전한 읽기 전용 모드로 동작 중입니다.";
        }
        if (retryBtn) retryBtn.hidden = false;
        bar.hidden = false;
        return;
      }
      if (typeof res.data.db_writes_allowed === "boolean") {
        syncReadonlyPills(res.data.db_writes_allowed);
      }
      const measured = res.data.measurement_status === "measured" || res.data.measurement_state === "measured";
      if (measured && res.data.source === "postgres-direct") {
        setBadgeElement(badge, "live", "실시간 연결됨 · 실측 데이터");
        if (text) {
          const latMeta = typeof res.data.db_latency_ms === "number" ? `DB 응답 ${res.data.db_latency_ms}ms` : "";
          const sizeMeta = res.data.db_size ? `${res.data.db_size}` : "";
          const dbMeta = [latMeta, sizeMeta].filter(Boolean).join(" · ");
          const prefix = dbMeta ? `실시간 연결됨 (${dbMeta})` : "실시간 연결됨";
          text.textContent = `${prefix} · 보존 정책 ${res.data.retention_policy_count ?? 0}건 · AI 모델 호출 ${res.data.llm_invocation_count ?? 0}건 · 감사 기록 ${res.data.audit_log_count ?? 0}건`;
        }
        if (retryBtn) retryBtn.hidden = true;
        bar.hidden = false;
        syncStreamingMarks(true);
        shimmerApi()?.border(bar, 1150);
      } else if (measured) {
        if (retryBtn) retryBtn.hidden = true;
        syncStreamingMarks(true);
        bar.hidden = true;
      } else {
        syncStreamingMarks(false);
        syncReadonlyPills(false);
        setBadgeElement(badge, "neutral", "실시간 미연결 · 미수집");
        if (text) {
          text.textContent = "상위 서비스 및 PostgreSQL 미연결 상태입니다. 측정되지 않은 값을 0으로 대체하지 않습니다.";
        }
        if (retryBtn) retryBtn.hidden = false;
        bar.hidden = false;
      }
    }

    const boundaryRetryBtn = document.getElementById("slBoundaryRetryBtn");
    boundaryRetryBtn?.addEventListener("click", () => runWithSubmitLock(boundaryRetryBtn, async () => {
      await syncLiveBoundaryBar();
      if (isLiveMode()) {
        await hydratePanelById(getActivePanelId(), { force: true });
      }
    }));

    document.addEventListener("click", (ev) => {
      if (ev.target?.closest?.("[data-sl-memory-reset]")) {
        document.getElementById("slMemoryResetBtn")?.click();
      }
    });

    function handleDataModeTransition() {
      panelHydratedAt.clear();
      panelHydrateInflight.clear();
      lastDiagnosticsPayload = null;
      currentIamActorId = "";
      if (!isLiveMode()) stopRelativeClockTicker();
      abortInactivePanelRequests(null);
      if (diagAbortController) {
        try { diagAbortController.abort(); } catch (_e) {}
        diagAbortController = null;
      }
      cancelSettingsConfirmation?.();
      closeOpenFloatDrawerSilently();
      // R075: Isolate dirty states, nav dots & inline recovery banners completely across Live <-> Sample switch
      const unsaved = document.getElementById("slUnsavedPrompt");
      if (unsaved) unsaved.hidden = true;
      pendingNavTarget = null;
      const riskAck = document.getElementById("slRuntimeRiskAck");
      if (riskAck) riskAck.checked = false;
      document.querySelectorAll(".settings-body").forEach((b) => clearPanelRecoveryError(b));
      document.querySelectorAll("[data-sl-form-panel]").forEach((p) => {
        cancelPanelAutoSave(p);
        const key = p.getAttribute("data-sl-form-panel");
        const bar = p.querySelector("[data-sl-dirty-bar]");
        if (bar) bar.hidden = true;
        syncNavDirtyIndicator(key, false);
        setPanelAutoSaveStatus(p, "idle", "변경 시 자동 저장");
      });
      syncLiveBoundaryBar().catch(() => {});
      if (isLiveMode()) {
        applyLiveUnmeasuredBaseline();
        hydratePanelById(getActivePanelId(), { force: true }).catch(() => {});
        const lastP = window.fdaiV4Live?.getLastPulse?.();
        if (lastP) {
          lastAppliedPulseTick = null;
          applyLivePulse(lastP);
        }
      } else {
        restoreSampleSnapshots();
      }
      // Browser-scoped preferences remain preserved regardless of Live/Sample data mode
      applyBrowserPrefsToControls();
      syncReadonlyPills();
      syncSettingsChatContext(null);
    }

    window.addEventListener("fdai:data-mode-change", () => {
      handleDataModeTransition();
    });

    window.addEventListener("fdai:panelchange", (ev) => {
      const pid = ev?.detail?.panelId;
      if (pid && SETTINGS_IDS.has(pid)) {
        hydratePanelById(pid).catch(() => {});
      }
    });

    // R060: Accurate browser back/forward restoration for panel, IAM subtab, ?item= deep-link & drawer
    window.addEventListener("popstate", () => {
      const tab = getHashTab();
      const selItem = new URLSearchParams(location.search).get("item") || "";
      const targetTab = SETTINGS_IDS.has(tab) ? tab : (inferPanelFromItemId(selItem) || "settings-general");
      pendingDeepLinkItemId = selItem || null;
      activateLocalPanel(targetTab);
      normalizeSettingsPanelUrl(targetTab, true, true);
      const subtab = getIamSubtabFromUrl();
      if (targetTab === "settings-iam") activateIamSubtab(subtab || "iam-actors", { skipPersist: true });
      if (selItem) {
        pendingDeepLinkItemId = selItem;
        if (!applyDeepLinkSelection(selItem) && isLiveMode()) {
          hydratePanelById(targetTab).then(() => {
            if (!applyDeepLinkSelection(selItem)) toast("현재 패널에서 딥링크 항목을 찾을 수 없거나 모호합니다.");
          }).catch(() => toast("딥링크 항목을 불러오지 못했습니다."));
        }
      } else {
        pendingDeepLinkItemId = null;
        closeOpenFloatDrawerSilently();
        markSelectedElement(null);
        syncSettingsChatContext(null);
      }
    });

    document.addEventListener("click", (ev) => {
      if (ev.target?.closest?.("[data-data-mode]")) {
        window.setTimeout(handleDataModeTransition, 30);
      }
    });

    function updateAzureIamTfPreview() {
      const wg = document.getElementById("slIamAzureWorkloadGroup")?.value || "reader";
      const bm = document.getElementById("slIamAzureBindingMode")?.value || "direct";
      const rs = document.getElementById("slIamAzureRoleScope")?.value || "subscription";
      const dg = document.getElementById("slIamAzureDevgwGroup")?.value || "operator";
      const preview = document.getElementById("slIamAzureTfPreview");
      if (!preview) return;
      const scopeLine = rs === "management_group"
        ? 'fdai_iam_role_definition_scope = "/providers/Microsoft.Management/managementGroups/<mg-id>"'
        : "# fdai_iam_role_definition_scope omitted -> defaults to current subscription";
      preview.textContent = [
        "enable_fdai_iam_permission_groups = true",
        `# selected workload tier: ${wg} (PIM not required)`,
        `fdai_iam_binding_mode = "${bm}"`,
        `dev_gateway_executor_iam_group = "${dg}"`,
        scopeLine,
      ].join("\n");
      enhanceSettingsCode(preview.closest(".disc-body") || document);
    }

    async function hydrateAzureIamGroups() {
      const res = await callSettingsApi("/api/v4/settings/iam/azure-groups", "GET");
      if (res?.aborted || !isLiveMode()) return null;
      const payload = res?.data?.azure_iam_groups;
      if (!payload || !payload.catalog_valid) return;
      const badge = document.getElementById("slIamAzureGroupBadge");
      const count = Array.isArray(payload.groups) ? payload.groups.length : 3;
      const pimLabel = payload.defaults?.pim_required ? "PIM 필요" : "PIM 미필수";
      const scopeLabel = payload.defaults?.custom_role_scope === "management_group" ? "관리 그룹" : "구독 기본";
      setBadgeElement(badge, "live", `${count}개 역할 · ${pimLabel} · ${scopeLabel}`);
      const sel = payload.active_selection || {};
      const setVal = (id, v) => { const el = document.getElementById(id); if (el && v) el.value = String(v); };
      setVal("slIamAzureWorkloadGroup", sel.workload_group);
      setVal("slIamAzureBindingMode", sel.binding_mode);
      setVal("slIamAzureRoleScope", sel.custom_role_scope);
      setVal("slIamAzureDevgwGroup", sel.dev_gateway_executor_group);
      setVal("slIamAzureEnv", sel.environment);
      if (payload.tfvars_preview) {
        const prev = document.getElementById("slIamAzureTfPreview");
        if (prev) {
          prev.textContent = String(payload.tfvars_preview);
          enhanceSettingsCode(prev.closest(".disc-body") || document);
        }
      } else {
        updateAzureIamTfPreview();
      }
    }

    ["slIamAzureWorkloadGroup", "slIamAzureBindingMode", "slIamAzureRoleScope", "slIamAzureDevgwGroup", "slIamAzureEnv"].forEach((id) => {
      document.getElementById(id)?.addEventListener("change", updateAzureIamTfPreview);
    });

    // B-Option IAM management handlers: user/group assignment, 15-agent stewardship, new access request
    const iamAssignUserBtn = document.getElementById("slIamAssignUserBtn");
    iamAssignUserBtn?.addEventListener("click", () => runWithSubmitLock(iamAssignUserBtn, async () => {
      const subEl = document.getElementById("slIamUserSubject");
      const nameEl = document.getElementById("slIamUserDisplayName");
      const kindEl = document.getElementById("slIamUserKind");
      const roleEl = document.getElementById("slIamUserRole");
      const scopeEl = document.getElementById("slIamUserScope");
      const reasonEl = document.getElementById("slIamUserReason");
      const fb = document.getElementById("slIamAssignUserFeedback");
      const subjectId = (subEl?.value || "").trim();
      const displayName = (nameEl?.value || "").trim() || subjectId;
      const principalKind = kindEl?.value || "user";
      const role = roleEl?.value || "Reader";
      const scope = (scopeEl?.value || "subscription").trim() || "subscription";
      const justification = (reasonEl?.value || "").trim();
      if (!subjectId) {
        subEl?.setAttribute("aria-invalid", "true");
        subEl?.classList.add("sl-input-invalid");
        if (fb) { fb.classList.add("sl-hint-err"); fb.textContent = "사용자 이메일 또는 Entra 그룹 ID를 입력하세요."; }
        subEl?.focus();
        return;
      }
      subEl?.setAttribute("aria-invalid", "false");
      subEl?.classList.remove("sl-input-invalid");
      if (justification.length < 10) {
        reasonEl?.setAttribute("aria-invalid", "true");
        reasonEl?.classList.add("sl-input-invalid");
        if (fb) { fb.classList.add("sl-hint-err"); fb.textContent = "할당 사유는 최소 10자 이상 입력해야 합니다."; }
        reasonEl?.focus();
        return;
      }
      reasonEl?.setAttribute("aria-invalid", "false");
      reasonEl?.classList.remove("sl-input-invalid");
      const origLabel = iamAssignUserBtn.textContent || "역할 할당 저장";
      iamAssignUserBtn.textContent = "저장 중...";
      try {
        if (!isLiveMode()) {
          const tbody = document.getElementById("slIamUserTbody");
          if (tbody) {
            const tr = document.createElement("tr");
            tr.className = "sl-selectable";
            tr.setAttribute("data-iam-role", role);
            tr.setAttribute("data-sl-item-id", `user:${subjectId}`);
            tr.tabIndex = 0;
            const td1 = document.createElement("td");
            td1.className = "cell-strong";
            td1.textContent = displayName !== subjectId ? `${displayName} (${subjectId})` : subjectId;
            const td2 = document.createElement("td");
            td2.className = "cell-muted";
            td2.textContent = `${slHumanize.role(role)} (${role})`;
            const td3 = document.createElement("td");
            td3.className = "cell-muted";
            td3.textContent = `범위: ${scope}`;
            const td4 = document.createElement("td");
            const sp = document.createElement("span");
            sp.className = "cs-status-inline tone-live";
            const dt = document.createElement("span");
            dt.className = "cs-dot";
            sp.append(dt, document.createTextNode(principalKind === "group" ? "Entra 그룹" : "등록 사용자"));
            td4.appendChild(sp);
            tr.append(td1, td2, td3, td4);
            tbody.prepend(tr);
            applyIamRoleFilter();
          }
          if (fb) { fb.classList.remove("sl-hint-err"); fb.textContent = `Sample 모드: ${displayName}에 ${slHumanize.role(role)} 역할을 반영했습니다.`; }
          toast(`Sample 모드: ${displayName} → ${slHumanize.role(role)} 할당 완료`);
          return;
        }
        const res = await callSettingsApi("/api/v4/settings/iam/users", "POST", {
          subject_id: subjectId,
          display_name: displayName,
          principal_kind: principalKind,
          role,
          scope,
          justification,
          actor_subject_id: currentIamActorId || "console-v4-operator"
        });
        if (!res.ok) {
          const msg = res.data?.message || `역할 할당이 거부되었습니다 (${res.status}).`;
          if (fb) { fb.classList.add("sl-hint-err"); fb.textContent = msg; }
          toast(msg);
          return;
        }
        if (fb) {
          fb.classList.remove("sl-hint-err");
          fb.textContent = res.data?.persisted
            ? `${displayName}에 ${slHumanize.role(role)}(${role}) 역할이 감사 기록과 함께 저장되었습니다.`
            : `안전 규칙 검증 통과 (읽기 전용 보호 모드: DB 저장을 원하면 FDAI_CONSOLE_V4_ALLOW_DB_WRITES=1로 기동하세요).`;
        }
        if (res.data?.persisted) {
          if (subEl) subEl.value = "";
          if (nameEl) nameEl.value = "";
          if (reasonEl) reasonEl.value = "";
          panelHydratedAt.delete("settings-iam");
          await hydrateIamPanel();
        }
        toast(res.data?.persisted ? `${displayName} 역할 할당을 저장했습니다.` : "역할 할당 안전 검증 통과 (읽기 전용 모드)");
      } finally {
        iamAssignUserBtn.textContent = origLabel;
      }
    }));

    const iamAssignStewardBtn = document.getElementById("slIamAssignStewardBtn");
    iamAssignStewardBtn?.addEventListener("click", () => runWithSubmitLock(iamAssignStewardBtn, async () => {
      const agEl = document.getElementById("slIamStewardAgent");
      const dutyEl = document.getElementById("slIamStewardDuty");
      const idEl = document.getElementById("slIamStewardId");
      const nameEl = document.getElementById("slIamStewardName");
      const roleEl = document.getElementById("slIamStewardRole");
      const reasonEl = document.getElementById("slIamStewardReason");
      const fb = document.getElementById("slIamStewardFeedback");
      const agent = agEl?.value || "Odin";
      const duty = dutyEl?.value || "primary";
      const assigneeId = (idEl?.value || "").trim();
      const assigneeName = (nameEl?.value || "").trim() || assigneeId;
      const role = roleEl?.value || "Approver";
      const justification = (reasonEl?.value || "").trim();
      if (!assigneeId) {
        idEl?.setAttribute("aria-invalid", "true");
        idEl?.classList.add("sl-input-invalid");
        if (fb) { fb.classList.add("sl-hint-err"); fb.textContent = "담당자 이메일 또는 계정 ID를 입력하세요."; }
        idEl?.focus();
        return;
      }
      idEl?.setAttribute("aria-invalid", "false");
      idEl?.classList.remove("sl-input-invalid");
      if (justification.length < 10) {
        reasonEl?.setAttribute("aria-invalid", "true");
        reasonEl?.classList.add("sl-input-invalid");
        if (fb) { fb.classList.add("sl-hint-err"); fb.textContent = "배정 사유는 최소 10자 이상 입력해야 합니다."; }
        reasonEl?.focus();
        return;
      }
      reasonEl?.setAttribute("aria-invalid", "false");
      reasonEl?.classList.remove("sl-input-invalid");
      const origLabel = iamAssignStewardBtn.textContent || "담당자 배정 저장";
      iamAssignStewardBtn.textContent = "저장 중...";
      try {
        if (!isLiveMode()) {
          if (fb) { fb.classList.remove("sl-hint-err"); fb.textContent = `Sample 모드: ${agent} (${duty}) 담당자를 ${assigneeName}로 반영했습니다.`; }
          toast(`Sample 모드: ${agent} 담당자 배정 완료`);
          return;
        }
        const res = await callSettingsApi("/api/v4/settings/iam/assignments", "POST", {
          agent,
          duty,
          assignee_id: assigneeId,
          assignee_name: assigneeName,
          role,
          justification,
          actor_subject_id: currentIamActorId || "console-v4-operator"
        });
        if (!res.ok) {
          const msg = res.data?.message || `담당자 배정이 거부되었습니다 (${res.status}).`;
          if (fb) { fb.classList.add("sl-hint-err"); fb.textContent = msg; }
          toast(msg);
          return;
        }
        if (fb) {
          fb.classList.remove("sl-hint-err");
          fb.textContent = res.data?.persisted
            ? `${agent} 에이전트의 ${duty} 담당자가 ${assigneeName}로 저장되었습니다.`
            : `안전 규칙 검증 통과 (읽기 전용 보호 모드: DB 영속 저장 비활성).`;
        }
        if (res.data?.persisted) {
          if (idEl) idEl.value = "";
          if (nameEl) nameEl.value = "";
          if (reasonEl) reasonEl.value = "";
          panelHydratedAt.delete("settings-iam");
          await hydrateIamPanel();
        }
        toast(res.data?.persisted ? `${agent} 담당자 배정을 저장했습니다.` : "담당자 배정 검증 통과 (읽기 전용 모드)");
      } finally {
        iamAssignStewardBtn.textContent = origLabel;
      }
    }));

    const iamReqReasonEl = document.getElementById("slIamReqReason");
    const iamReqCharEl = document.getElementById("slIamReqChar");
    const iamReqSubmitBtn = document.getElementById("slIamReqSubmitBtn");
    const syncNewIamReqBtn = () => {
      const len = (iamReqReasonEl?.value || "").trim().length;
      if (iamReqCharEl) iamReqCharEl.textContent = `${len} / 20자 이상`;
      if (iamReqSubmitBtn) iamReqSubmitBtn.disabled = len < 20;
    };
    iamReqReasonEl?.addEventListener("input", syncNewIamReqBtn);
    iamReqSubmitBtn?.addEventListener("click", () => runWithSubmitLock(iamReqSubmitBtn, async () => {
      const reqEl = document.getElementById("slIamReqRequester");
      const tgtEl = document.getElementById("slIamReqTarget");
      const roleEl = document.getElementById("slIamReqRole");
      const scopeEl = document.getElementById("slIamReqScope");
      const requester = (reqEl?.value || "").trim();
      const target = (tgtEl?.value || "").trim() || requester;
      const requestedRole = roleEl?.value || "Approver";
      const scope = (scopeEl?.value || "subscription").trim() || "subscription";
      const reason = (iamReqReasonEl?.value || "").trim();
      if (!requester) {
        toast("요청자 이메일 또는 계정 ID를 입력하세요.");
        reqEl?.focus();
        return;
      }
      if (reason.length < 20) {
        toast("요청 사유는 최소 20자 이상 입력해야 합니다.");
        iamReqReasonEl?.focus();
        return;
      }
      const origLabel = iamReqSubmitBtn.textContent || "권한 요청 제출";
      iamReqSubmitBtn.textContent = "제출 중...";
      try {
        if (!isLiveMode()) {
          toast(`Sample 모드: ${target} 대상 ${slHumanize.role(requestedRole)} 권한 요청을 등록했습니다.`);
          return;
        }
        const res = await callSettingsApi("/api/v4/settings/iam/requests", "POST", {
          requester_subject_id: requester,
          target_subject_id: target,
          requested_role: requestedRole,
          scope,
          reason
        });
        if (!res.ok) {
          toast(res.data?.message || `권한 요청 제출 실패 (${res.status})`);
          return;
        }
        if (res.data?.persisted) {
          if (reqEl) reqEl.value = "";
          if (tgtEl) tgtEl.value = "";
          if (iamReqReasonEl) iamReqReasonEl.value = "";
          syncNewIamReqBtn();
          panelHydratedAt.delete("settings-iam");
          await hydrateIamPanel();
        }
        toast(res.data?.persisted
          ? `권한 요청(${res.data?.request?.request_id || ""})을 제출했습니다. 다른 소유자의 승인이 필요합니다.`
          : "권한 요청 안전 규칙 검증 통과 (읽기 전용 보호 모드)");
      } finally {
        iamReqSubmitBtn.textContent = origLabel;
      }
    }));

    const iamAzureSaveBtn = document.getElementById("slIamAzureSaveBtn");
    iamAzureSaveBtn?.addEventListener("click", () => runWithSubmitLock(iamAzureSaveBtn, async () => {
      const fb = document.getElementById("slIamAzureFeedback");
      const st = document.getElementById("slIamAzureDraftState");
      const origLabel = iamAzureSaveBtn.textContent || "초안 검사 후 저장";
      iamAzureSaveBtn.textContent = "검사·저장 중...";
      try {
        const body = {
          workload_group: document.getElementById("slIamAzureWorkloadGroup")?.value || "reader",
          binding_mode: document.getElementById("slIamAzureBindingMode")?.value || "direct",
          custom_role_scope: document.getElementById("slIamAzureRoleScope")?.value || "subscription",
          dev_gateway_executor_group: document.getElementById("slIamAzureDevgwGroup")?.value || "operator",
          environment: document.getElementById("slIamAzureEnv")?.value || "dev",
        };
        if (!isLiveMode()) {
          const prodBlocked = body.environment === "production"
            && (body.workload_group === "contributor" || body.dev_gateway_executor_group === "contributor");
          if (prodBlocked) {
            setBadgeElement(st, "sec", "규칙 위반 차단");
            const errMsg = "운영 환경에서는 FDAI Contributor 선택이 자동 차단됩니다.";
            if (fb) {
              fb.classList.add("sl-hint-err");
              fb.textContent = errMsg;
            }
            toast(`저장 차단: ${errMsg}`);
            return;
          }
          updateAzureIamTfPreview();
          setBadgeElement(st, "live", "Sample · 초안 검증됨");
          if (fb) {
            fb.classList.remove("sl-hint-err");
            fb.textContent = "Sample 모드: 안전 규칙 검사를 통과했습니다 (화면 표시 전용 · 서버 미저장).";
          }
          toast("Sample 모드: Azure 권한 그룹 초안 검증을 통과했습니다.");
          return;
        }
        const res = await callSettingsApi("/api/v4/settings/iam/azure-groups", "PATCH", body);
        if (res.ok && res.data?.validated) {
          if (res.data.tfvars_preview) {
            const prev = document.getElementById("slIamAzureTfPreview");
            if (prev) {
              prev.textContent = String(res.data.tfvars_preview);
              enhanceSettingsCode(prev.closest(".disc-body") || document);
            }
          }
          setBadgeElement(st, "live", res.data.persisted ? "검증 · 초안 저장됨" : "검증 통과 · 초안 전용");
          if (fb) {
            fb.classList.remove("sl-hint-err");
            fb.textContent = res.data.persisted
              ? "권한 그룹 초안이 감사 이력과 함께 저장되었습니다 (Azure 직접 변경 없음)."
              : "안전 규칙 검증 통과 (읽기 전용 모드: Azure 직접 변경 없음).";
          }
          toast(res.data.persisted ? "Azure 권한 그룹 초안을 저장했습니다." : "안전 규칙 검사를 통과했습니다 (읽기 전용 초안).");
        } else {
          setBadgeElement(st, "sec", "규칙 위반 차단");
          const errMsg = res.data?.message || "선택한 권한 그룹 조합이 안전 규칙에 위배됩니다.";
          if (fb) {
            fb.classList.add("sl-hint-err");
            fb.textContent = errMsg;
          }
          toast(`저장 차단: ${errMsg}`);
        }
      } finally {
        iamAzureSaveBtn.textContent = origLabel;
      }
    }));

    // Capture return target before normalizing /settings -> /settings/general.
    recordSettingsReturnUrl();

    // Resolve the entry route before the deferred shared shell normalizes /settings to general.
    if (location.pathname.replace(/\/+$/, "") === "/settings") {
      const entryTab = getHashTab();
      if (!LAB_IDS.has(entryTab)) {
        normalizeSettingsPanelUrl(SETTINGS_IDS.has(entryTab) ? entryTab : "settings-general", true, true);
      }
    }

    window.addEventListener("DOMContentLoaded", () => {
      captureSampleSnapshots();
      applyBrowserPrefsToControls();
      syncThemeButtonsFromDom();
      syncEmailRecipientPreview();
      // R049: Restore persisted IAM subtab selection across reloads (deep-link overrides below)
      try {
        const savedSubtab = sessionStorage.getItem(IAM_SUBTAB_STORAGE_KEY);
        if (savedSubtab) activateIamSubtab(savedSubtab, { skipPersist: true });
      } catch (_e) {}
      if (isLiveMode()) {
        applyLiveUnmeasuredBaseline();
      }
      const initialItem = new URLSearchParams(location.search).get("item") || "";
      if (initialItem) pendingDeepLinkItemId = initialItem;
      const initialTab = getHashTab();
      if (LAB_IDS.has(initialTab)) {
        window.location.replace(buildCrossPanelUrl(initialTab, initialItem || null));
        return;
      }
      const inferredFromItem = inferPanelFromItemId(initialItem);
      const startTab = SETTINGS_IDS.has(initialTab)
        ? initialTab
        : (inferredFromItem || "settings-general");
      const resolved = activateLocalPanel(startTab);
      normalizeSettingsPanelUrl(resolved, true, true);
      const initialSubtab = getIamSubtabFromUrl();
      if (resolved === "settings-iam" && initialSubtab) activateIamSubtab(initialSubtab, { skipPersist: true });
      window.setTimeout(() => {
        enhanceSettingsCode();
        annotateSettingsActions();
        syncScopeChrome();
        syncLiveBoundaryBar().catch(() => {});
        if (isLiveMode()) {
          // Lazy hydration: load only the active panel at boot to minimize initial TTI and API fan-out
          hydratePanelById(resolved, { force: true })
            .then(() => {
              if (pendingDeepLinkItemId && !applyDeepLinkSelection(pendingDeepLinkItemId)) {
                toast("현재 패널에서 딥링크 항목을 찾을 수 없거나 모호합니다.");
              }
            })
            .catch(() => toast("딥링크 항목을 불러오지 못했습니다."));
        } else {
          restoreSampleSnapshots();
          if (pendingDeepLinkItemId && !applyDeepLinkSelection(pendingDeepLinkItemId)) {
            toast("현재 패널에서 딥링크 항목을 찾을 수 없거나 모호합니다.");
          }
        }
        if (window.fdaiV4Live && typeof window.fdaiV4Live.onPulse === "function") {
          window.fdaiV4Live.onPulse(applyLivePulse);
        }
        applyBrowserPrefsToControls();
        syncThemeButtonsFromDom();
      }, 20);
    });

    window.addEventListener("fdai:locale-change", (ev) => {
      const nextLang = ev?.detail?.lang === "en" ? "en" : "ko";
      cancelSettingsConfirmation?.();
      applyBrowserPrefsToControls();
      const pid = getActivePanelId();
      const activePanel = document.querySelector(`.panel-view[data-panel-id="${pid}"]`);
      const metaKo = getPanelMetaKo(pid, activePanel);
      const titleEl = document.getElementById("activePanelTitle");
      const subEl = document.getElementById("activePanelSubtitle");
      if (titleEl) titleEl.textContent = metaKo.title;
      if (subEl && metaKo.summary) subEl.textContent = metaKo.summary;
      syncScopeChrome();
      syncSettingsChatContext(null);
      syncEmailRecipientPreview();
      enhanceSettingsCode(document, { forceRebuild: true });
      annotateSettingsActions();
      const unsaved = document.getElementById("slUnsavedPrompt");
      if (unsaved && !unsaved.hidden) {
        showUnsavedPrompt(pendingNavTarget === "__close_settings__" ? "close" : "navigate");
      }
      document.querySelectorAll("[data-sl-autosave-status]").forEach((el) => {
        if (el.dataset.slStatusKo) {
          el.textContent = window.fdaiV4I18n?.t
            ? window.fdaiV4I18n.t(el.dataset.slStatusKo)
            : el.dataset.slStatusKo;
        }
      });
      document.querySelectorAll("[data-sl-form-panel]").forEach((panel) => {
        evaluateFormPanel(panel);
      });
      if (nextLang === "en" && window.fdaiV4I18n?.apply) {
        window.fdaiV4I18n.apply("en", document.getElementById("fdaiMain") || document);
      }
    });
  })();
