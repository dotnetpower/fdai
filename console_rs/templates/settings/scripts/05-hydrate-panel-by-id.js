    async function hydratePanelById(pid, opts) {
      if (!isLiveMode() || !pid || !SETTINGS_IDS.has(pid)) return;
      const force = Boolean(opts?.force);
      const fromPulse = Boolean(opts?.fromPulse);
      const lastAt = panelHydratedAt.get(pid) || 0;
      if (!force && lastAt > 0 && (Date.now() - lastAt) < PANEL_FRESH_TTL_MS) {
        if (!fromPulse && pendingDeepLinkItemId && pid === getActivePanelId() && applyDeepLinkSelection(pendingDeepLinkItemId, { fromPulse: false })) {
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
        try { prevCtrl.abort(); } catch (_e) { window.__fdaiReportDiag?.("settings", _e); }
      }
      const ctrl = new AbortController();
      panelAbortControllers.set(pid, ctrl);

      const job = (async () => {
        activePanelFetchSignal = ctrl.signal;
        const panelBody = document.querySelector(`.panel-view[data-panel-id="${pid}"] .settings-body`);
        if (panelBody && !fromPulse) panelBody.setAttribute("aria-busy", "true");
        try {
          if (pid === "settings-general") await hydrateGeneralPanel();
          else if (pid === "settings-environment") {
            await Promise.allSettled([
              hydrateEnvironmentPanel({ fromPulse }),
              window.fdaiSettingsEnvironmentVariables?.hydrate({ signal: ctrl.signal, fromPulse })
            ]);
          }
          else if (pid === "settings-provision") {
            if (window.fdaiSettingsProvision?.hydrate) {
              await window.fdaiSettingsProvision.hydrate({ signal: ctrl.signal, fromPulse });
            }
          }
          else if (pid === "settings-scope") {
            const scopeJobs = [];
            if (window.fdaiSettingsProvision?.hydrate) {
              scopeJobs.push(window.fdaiSettingsProvision.hydrate({ signal: ctrl.signal, fromPulse }));
            }
            if (window.fdaiSettingsAzureScope?.hydrate) {
              scopeJobs.push(window.fdaiSettingsAzureScope.hydrate());
            }
            if (scopeJobs.length) await Promise.allSettled(scopeJobs);
          }
          else if (pid === "settings-models") await hydrateModelsPanel();
          else if (pid === "settings-runtime") await hydrateRuntimePanel();
          else if (pid === "settings-iam") {
            const iamJobs = [hydrateIamPanel(), hydrateAzureIamGroups()];
            if (window.fdaiSettingsDeploymentIdentities?.hydrate) {
              iamJobs.push(window.fdaiSettingsDeploymentIdentities.hydrate({ signal: ctrl.signal }));
            }
            if (window.fdaiSettingsVmForensic?.hydrate) {
              iamJobs.push(window.fdaiSettingsVmForensic.hydrate({ signal: ctrl.signal }));
            }
            await Promise.allSettled(iamJobs);
          }
          else if (pid === "settings-integrations") {
            const jobs = [hydrateIntegrationsPanel()];
            if (window.fdaiSettingsDelivery?.hydrate) {
              jobs.push(window.fdaiSettingsDelivery.hydrate({ signal: ctrl.signal, fromPulse }));
            }
            await Promise.allSettled(jobs);
          }
          else if (pid === "settings-diagnostics") await refreshDiagnosticsProbe(true, ctrl.signal, { fromPulse });
          else if (pid === "settings-memory") await hydrateMemoryPanel({ fromPulse });
          if (!ctrl.signal.aborted) {
            panelHydratedAt.set(pid, Date.now());
            if (!fromPulse && pendingDeepLinkItemId && pid === getActivePanelId() && applyDeepLinkSelection(pendingDeepLinkItemId, { fromPulse: false })) {
              pendingDeepLinkItemId = null;
            }
            reapplySelectedHighlight();
          }
        } finally {
          if (!fromPulse) {
            enhanceSettingsCode();
            annotateSettingsActions();
          }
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
      } else if (panelId === "settings-provision") {
        sh.border(document.getElementById("slProvCoverageStrip"), 1150);
        sh.pulse(document.getElementById("slProvStageStatus"), 1150);
      } else if (panelId === "settings-scope") {
        sh.border(document.getElementById("slAzScopeCard"), 1150);
        sh.pulse(document.getElementById("slOnbStatusBadge"), 1150);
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
    let lastAppliedPulseSig = "";
    let lastAppliedPulseAt = 0;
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
      if (topPulse) {
        const pulseText = age ? `실시간 연결됨 · DB 응답 ${lat} · ${age}` : `실시간 연결됨 · DB 응답 ${lat}`;
        topPulse.textContent = pulseText;
        topPulse.setAttribute("data-ut-tip", pulseText);
        document.getElementById("slHeaderLiveChip")?.setAttribute("data-ut-tip", pulseText);
      }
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
      if (isSettingsChatOpen() || isAnySettingsOverlayOrDrawerOpen()) {
        return true;
      }
      if (document.querySelector(".sl-action-confirm, [data-mem-del-confirm]:not([hidden]), #slGeneralDefaultsConfirm:not([hidden]), #slUnsavedPrompt:not([hidden])")) {
        return true;
      }
      if (panelId && (isFormPanelDirty(panelId) || isPanelSaveInFlight(panelId))) {
        return true;
      }
      const activeEl = document.activeElement;
      if (activeEl && /^(INPUT|TEXTAREA|SELECT)$/.test(activeEl.tagName)) {
        return true;
      }
      if (panelId === "settings-iam") {
        const hasDraftReason = Array.from(document.querySelectorAll("#slIamInboxList [data-iam-reason]"))
          .some((el) => (el.value || "").trim().length > 0);
        if (hasDraftReason) return true;
        const hasUserDraft = ["slIamUserSubject", "slIamUserReason", "slIamStewardTarget", "slIamStewardReason", "slIamReqReason"]
          .some((id) => (document.getElementById(id)?.value || "").trim().length > 0);
        if (hasUserDraft) return true;
      }
      if (panelId === "settings-memory") {
        const hasMemDraft = (document.getElementById("slMemCreateBody")?.value || "").trim().length > 0;
        if (hasMemDraft) return true;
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
      if (relativeClockTimer) {
        window.clearInterval(relativeClockTimer);
        relativeClockTimer = null;
      }
      abortInactivePanelRequests(null);
      if (diagAbortController) {
        try { diagAbortController.abort(); } catch (_e) { window.__fdaiReportDiag?.("settings", _e); }
        diagAbortController = null;
      }
      document.querySelectorAll("[data-sl-form-panel]").forEach((p) => cancelPanelAutoSave(p));
      if (toastTimer) { window.clearTimeout(toastTimer); toastTimer = null; }
      if (browserSavedHintTimer) { window.clearTimeout(browserSavedHintTimer); browserSavedHintTimer = null; }
      hideRevealedWebhookUrls();
    }, { passive: true });

    function applyLivePulse(payload) {
      if (!payload || !isLiveMode() || document.hidden) return;
      const nowMs = Date.now();
      const pulseSig = payload.tick != null
        ? `t:${payload.tick}`
        : `e:${payload.observed_epoch_ms ?? ""}:${payload.audit_latest_seq ?? ""}:${payload.journal_watermark ?? ""}:${payload.delta_audit ?? 0}:${payload.delta_watermark ?? 0}`;
      if (payload.tick != null && payload.tick === lastAppliedPulseTick) return;
      if (pulseSig === lastAppliedPulseSig && (nowMs - lastAppliedPulseAt) < 1000) return;
      lastAppliedPulseTick = payload.tick ?? null;
      lastAppliedPulseSig = pulseSig;
      lastAppliedPulseAt = nowMs;
      lastLivePulsePayload = payload;
      lastLivePulseRxMs = nowMs;
      lastLiveClockStr = nowTime(lastLivePulseRxMs);
      ensureRelativeClockTicker();

      const measured = payload.measurement_status === "measured";
      syncStreamingMarks(measured);
      const lat = typeof payload.db_latency_ms === "number" ? `${payload.db_latency_ms}ms` : "미측정";
      const auditTotal = payload.audit_total != null ? Number(payload.audit_total).toLocaleString() : "-";
      const pulseLine = measured
        ? `실시간 연결됨 · DB 응답 ${lat}`
        : "실시간 미연결";

      const topPulse = document.getElementById("slLivePulseSummary");
      if (topPulse) {
        const pulseText = measured ? `${pulseLine} · 방금 전` : pulseLine;
        topPulse.textContent = pulseText;
        topPulse.setAttribute("data-ut-tip", pulseText);
        document.getElementById("slHeaderLiveChip")?.setAttribute("data-ut-tip", pulseText);
      }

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
      // P0: Never re-hydrate or shimmer settings panels when chat/drawer/modal is open or user is editing,
      // and never auto-rehydrate form/config panels on SSE ticks (60s cooldown for read-only telemetry only).
      if (!measured || !hasDelta || hasActiveUserInteraction(activePid)) {
        return;
      }
      if (!PULSE_REFRESHABLE_PANELS.has(activePid)) {
        return;
      }
      const lastPanelAt = panelHydratedAt.get(activePid) || 0;
      if ((nowMs - lastDeltaRefreshAt) < PANEL_PULSE_COOLDOWN_MS || (nowMs - lastPanelAt) < PANEL_PULSE_COOLDOWN_MS) {
        return;
      }
      lastDeltaRefreshAt = nowMs;
      hydratePanelById(activePid, { fromPulse: true }).catch(() => {});
    }

    window.addEventListener("fdai:live-pulse", (ev) => {
      applyLivePulse(ev?.detail);
    });

    async function syncLiveBoundaryBar() {
      const bar = document.getElementById("slLiveBoundaryBar");
      const retryBtn = document.getElementById("slBoundaryRetryBtn");
      const headChip = document.getElementById("slHeaderLiveChip");
      const headPulse = document.getElementById("slLivePulseSummary");
      if (!bar) return;
      if (!isLiveMode()) {
        syncStreamingMarks(false);
        if (retryBtn) retryBtn.hidden = true;
        if (headChip) headChip.hidden = true;
        bar.hidden = true;
        return;
      }
      const res = await callSettingsApi("/api/v1/settings/summary", "GET", undefined, { noPanelAbort: true });
      if (res?.aborted || !isLiveMode()) return;
      const badge = document.getElementById("slLiveBoundaryBadge");
      const text = document.getElementById("slLiveBoundaryText");
      if (!res.ok || !res.data) {
        // R080: Graceful degradation on DB/API outage - safe read-only mode + zero crash + retry button
        syncStreamingMarks(false);
        syncReadonlyPills(false);
        setBadgeElement(badge, "neutral", "실시간 미연결 · 안전 읽기 전용");
        if (text) {
          text.textContent = "설정 API 또는 PostgreSQL 연결이 일시 중단되어 안전한 읽기 전용 모드로 동작 중입니다.";
        }
        if (headChip) {
          headChip.hidden = false;
          headChip.classList.add("is-unmeasured");
        }
        if (headPulse) headPulse.textContent = "실시간 미연결";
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
        const latMeta = typeof res.data.db_latency_ms === "number" ? `DB 응답 ${res.data.db_latency_ms}ms` : "";
        const sizeMeta = res.data.db_size ? `${res.data.db_size}` : "";
        const dbMeta = [latMeta, sizeMeta].filter(Boolean).join(" · ");
        const prefix = dbMeta ? `실시간 연결됨 (${dbMeta})` : "실시간 연결됨";
        const detailSummary = `${prefix} · 보존 정책 ${res.data.retention_policy_count ?? 0}건 · AI 모델 호출 ${res.data.llm_invocation_count ?? 0}건 · 감사 기록 ${res.data.audit_log_count ?? 0}건`;
        if (text) text.textContent = detailSummary;
        if (headChip) {
          headChip.hidden = false;
          headChip.classList.remove("is-unmeasured");
          headChip.setAttribute("data-ut-body", detailSummary);
        }
        if (headPulse) headPulse.textContent = latMeta ? `실시간 연결됨 · ${latMeta}` : "실시간 연결됨";
        if (retryBtn) retryBtn.hidden = true;
        bar.hidden = true;
        syncStreamingMarks(true);
      } else if (measured) {
        if (headChip) {
          headChip.hidden = false;
          headChip.classList.remove("is-unmeasured");
        }
        if (headPulse) headPulse.textContent = "실시간 연결됨";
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
        if (headChip) {
          headChip.hidden = false;
          headChip.classList.add("is-unmeasured");
        }
        if (headPulse) headPulse.textContent = "실시간 미연결";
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
        try { diagAbortController.abort(); } catch (_e) { window.__fdaiReportDiag?.("settings", _e); }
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
        const lastP = window.fdaiV1Live?.getLastPulse?.();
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
      const res = await callSettingsApi("/api/v1/settings/iam/azure-groups", "GET");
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

    // Structured scope selector helper (prevents typos vs freeform text input)
    function bindScopeCustomToggle(selectId, wrapId, inputId) {
      const sel = document.getElementById(selectId);
      const wrap = document.getElementById(wrapId);
      const inp = document.getElementById(inputId);
      if (!sel || !wrap) return;
      const sync = () => {
        const isCustom = sel.value === "__custom__";
        wrap.hidden = !isCustom;
        if (!isCustom && inp) {
          inp.setAttribute("aria-invalid", "false");
          inp.classList.remove("sl-input-invalid");
        }
      };
      sel.addEventListener("change", sync);
      sync();
    }
    function resolveScopedSelectValue(selectId, customInputId) {
      const sel = document.getElementById(selectId);
      const val = (sel?.value || "subscription").trim();
      if (val !== "__custom__") return { ok: true, value: val || "subscription", inputEl: sel };
      const inp = document.getElementById(customInputId);
      const custom = (inp?.value || "").trim();
      const valid = Boolean(custom) && custom.length <= 128 && !custom.includes("..") && /^[a-zA-Z0-9._:/-]+$/.test(custom);
      if (inp) {
        inp.setAttribute("aria-invalid", String(!valid));
        inp.classList.toggle("sl-input-invalid", !valid);
      }
      return { ok: valid, value: custom, inputEl: inp };
    }
    bindScopeCustomToggle("slIamUserScope", "slIamUserScopeCustomWrap", "slIamUserScopeCustom");
    bindScopeCustomToggle("slIamReqScope", "slIamReqScopeCustomWrap", "slIamReqScopeCustom");

    // Live 10-char counters for IAM user & steward assignment reasons
    document.getElementById("slIamUserReason")?.addEventListener("input", (ev) => {
      const el = document.getElementById("slIamUserReasonChar");
      if (el) el.textContent = `${(ev.currentTarget?.value || "").trim().length} / 10자`;
    });
    document.getElementById("slIamStewardReason")?.addEventListener("input", (ev) => {
      const el = document.getElementById("slIamStewardReasonChar");
      if (el) el.textContent = `${(ev.currentTarget?.value || "").trim().length} / 10자`;
    });

    // AI Model Deployment Registration & Catalog Quick-Bind / Delete
    const MODEL_PUBLISHER_PRESETS = {
      OpenAI: ["gpt-5.4", "gpt-5.4-mini", "gpt-5.4-nano", "gpt-4.1-mini", "gpt-4.1-nano", "o3", "text-embedding-3-large"],
      Anthropic: ["claude-sonnet-4.5", "claude-opus-4.5"],
      Google: ["gemini-2.5-pro", "gemini-2.5-flash"],
      xAI: ["grok-4", "grok-3-mini"],
      Mistral: ["mistral-large-2", "mistral-small-latest"],
      "Azure-Foundry": ["phi-4-reasoning", "llama-4-maverick"]
    };
    const modelAddPubEl = document.getElementById("slModelAddPublisher");
    const modelAddFamEl = document.getElementById("slModelAddFamily");
    const modelAddFamWrap = document.getElementById("slModelAddFamilyCustomWrap");
    const modelAddFamCustom = document.getElementById("slModelAddFamilyCustom");
    const modelAddDepEl = document.getElementById("slModelAddDeploymentName");
    const modelAddTierEl = document.getElementById("slModelAddTier");
    const modelAddRoleEl = document.getElementById("slModelAddRole");

    function syncModelRegisterPreset() {
      const pub = modelAddPubEl?.value || "Anthropic";
      const presets = MODEL_PUBLISHER_PRESETS[pub] || ["custom-model"];
      if (modelAddFamEl) {
        const opts = presets.map((f) => ({ value: f, label: f }));
        opts.push({ value: "__custom__", label: "직접 입력..." });
        replaceSelectOptions(modelAddFamEl, opts, presets[0]);
      }
      if (modelAddFamWrap) modelAddFamWrap.hidden = true;
      if (modelAddDepEl) {
        const suffix = (modelAddRoleEl?.value || "").includes("verifier") ? "-verifier" : "";
        modelAddDepEl.value = `${presets[0]}${suffix}`;
      }
    }
    modelAddPubEl?.addEventListener("change", syncModelRegisterPreset);
    modelAddFamEl?.addEventListener("change", () => {
      const isCustom = modelAddFamEl.value === "__custom__";
      if (modelAddFamWrap) modelAddFamWrap.hidden = !isCustom;
      if (!isCustom && modelAddDepEl) {
        const suffix = (modelAddRoleEl?.value || "").includes("verifier") ? "-verifier" : "";
        modelAddDepEl.value = `${modelAddFamEl.value}${suffix}`;
      }
    });
    modelAddRoleEl?.addEventListener("change", () => {
      const r = modelAddRoleEl.value || "";
      if (modelAddTierEl) {
        modelAddTierEl.value = r.startsWith("t2.") ? "T2" : "T1";
      }
    });

    const modelAddBtn = document.getElementById("slModelAddBtn");
    modelAddBtn?.addEventListener("click", () => runWithSubmitLock(modelAddBtn, async () => {
      const fb = document.getElementById("slModelAddFeedback");
      const publisher = modelAddPubEl?.value || "Anthropic";
      const famSel = modelAddFamEl?.value || "";
      const family = (famSel === "__custom__" ? (modelAddFamCustom?.value || "") : famSel).trim();
      const deploymentName = (modelAddDepEl?.value || "").trim();
      const tier = modelAddTierEl?.value || "T2";
      const capabilityRole = modelAddRoleEl?.value || "t2.reasoner.verifier";
      const sku = document.getElementById("slModelAddSku")?.value || "GlobalStandard";
      const capacityTpm = Number(document.getElementById("slModelAddTpm")?.value || 100000);
      if (!family || !deploymentName || !/^[a-zA-Z0-9._:-]+$/.test(deploymentName)) {
        if (fb) {
          fb.classList.add("sl-hint-err");
          fb.textContent = "올바른 모델 패밀리와 배포 이름(영문·숫자·._:-)을 입력하세요.";
        }
        (family ? modelAddDepEl : modelAddFamCustom)?.focus();
        return;
      }
      if (/sk-|ghp_|bearer |api_key=|password=|secret=/i.test(`${family} ${deploymentName}`)) {
        if (fb) {
          fb.classList.add("sl-hint-err");
          fb.textContent = "비밀키·토큰 문자열은 모델 배포 정보에 입력할 수 없습니다.";
        }
        return;
      }
      const origLabel = modelAddBtn.textContent || "모델 배포 등록";
      modelAddBtn.textContent = "등록 중...";
      try {
        if (!isLiveMode()) {
          if (fb) {
            fb.classList.remove("sl-hint-err");
            fb.textContent = `Sample 모드: ${publisher} · ${family} (${deploymentName}) 배포를 화면 목록에 추가했습니다.`;
          }
          toast(`Sample 모드: ${publisher} · ${family} 모델 배포를 등록했습니다.`);
          return;
        }
        const res = await callSettingsApi("/api/v1/settings/models/deployments", "POST", {
          publisher,
          family,
          deployment_name: deploymentName,
          tier,
          capability_role: capabilityRole,
          sku,
          capacity_tpm: capacityTpm
        });
        if (!res.ok) {
          const msg = res.data?.message || `모델 배포 등록이 거부되었습니다 (${res.status}).`;
          if (fb) { fb.classList.add("sl-hint-err"); fb.textContent = msg; }
          toast(msg);
          return;
        }
        if (fb) {
          fb.classList.remove("sl-hint-err");
          fb.textContent = res.data?.persisted
            ? `${publisher} · ${family} (${deploymentName}) 배포가 감사 기록과 함께 등록되었습니다.`
            : "모델 배포 안전 규칙 검증 통과 (읽기 전용 보호 모드).";
        }
        if (res.data?.persisted) {
          panelHydratedAt.delete("settings-models");
          await hydrateModelsPanel();
        }
        toast(res.data?.persisted ? `${publisher} · ${family} 모델 배포를 등록했습니다.` : "모델 배포 검증 통과 (읽기 전용 모드)");
      } finally {
        modelAddBtn.textContent = origLabel;
      }
    }));

    document.getElementById("slModelsCatalogBody")?.addEventListener("click", (ev) => {
      const t1Btn = ev.target?.closest?.("[data-model-bind-t1]");
      if (t1Btn) {
        const dep = t1Btn.getAttribute("data-model-bind-t1") || "";
        const sel = document.getElementById("slNarratorSelect");
        const panel = document.querySelector('[data-sl-form-panel="settings-models"]');
        if (sel && dep) {
          if (!Array.from(sel.options).some((o) => o.value === dep)) {
            const opt = document.createElement("option");
            opt.value = dep;
            opt.textContent = dep;
            sel.appendChild(opt);
          }
          sel.value = dep;
          if (panel) {
            evaluateFormPanel(panel);
            schedulePanelAutoSave(panel, 120);
          }
          toast(`T1 대화 내레이터 모델에 '${dep}'을(를) 선택했습니다.`);
        }
        return;
      }
      const t2pBtn = ev.target?.closest?.("[data-model-bind-t2p]");
      if (t2pBtn) {
        const spec = t2pBtn.getAttribute("data-model-bind-t2p") || "";
        const sel = document.getElementById("slT2Primary");
        const panel = document.querySelector('[data-sl-form-panel="settings-models"]');
        if (sel && spec) {
          if (!Array.from(sel.options).some((o) => o.value === spec)) {
            const opt = document.createElement("option");
            opt.value = spec;
            opt.textContent = spec;
            sel.appendChild(opt);
          }
          sel.value = spec;
          if (panel) {
            evaluateFormPanel(panel);
            schedulePanelAutoSave(panel, 180);
          }
          toast(`T2 주 추론 모델에 '${spec}'을(를) 선택했습니다.`);
        }
        return;
      }
      const t2sBtn = ev.target?.closest?.("[data-model-bind-t2s]");
      if (t2sBtn) {
        const spec = t2sBtn.getAttribute("data-model-bind-t2s") || "";
        const sel = document.getElementById("slT2Secondary");
        const panel = document.querySelector('[data-sl-form-panel="settings-models"]');
        if (sel && spec) {
          if (!Array.from(sel.options).some((o) => o.value === spec)) {
            const opt = document.createElement("option");
            opt.value = spec;
            opt.textContent = spec;
            sel.appendChild(opt);
          }
          sel.value = spec;
          if (panel) {
            evaluateFormPanel(panel);
            schedulePanelAutoSave(panel, 180);
          }
          toast(`T2 독립 교차 검증 모델에 '${spec}'을(를) 선택했습니다.`);
        }
        return;
      }
      const delBtn = ev.target?.closest?.("[data-model-del]");
      if (delBtn) {
        runWithSubmitLock(delBtn, async () => {
          const depId = delBtn.getAttribute("data-model-del") || "";
          if (!depId) return;
          if (!isLiveMode()) {
            delBtn.closest("tr")?.remove();
            toast(`Sample 모드: ${depId} 모델 배포를 화면에서 제거했습니다.`);
            return;
          }
          const res = await callSettingsApi("/api/v1/settings/models/deployments/delete", "POST", {
            deployment_id: depId,
            confirmed: true
          });
          if (!res.ok) {
            toast(res.data?.message || `모델 배포 삭제 실패 (${res.status})`);
            return;
          }
          if (res.data?.persisted) {
            panelHydratedAt.delete("settings-models");
            await hydrateModelsPanel();
          }
          toast(res.data?.persisted ? "등록한 모델 배포를 삭제했습니다." : "모델 배포 삭제 검증 통과 (읽기 전용 모드)");
        });
      }
    });

    // Operational Memory Creation handler
    const memCreateBtn = document.getElementById("slMemCreateBtn");
    memCreateBtn?.addEventListener("click", () => runWithSubmitLock(memCreateBtn, async () => {
      const scEl = document.getElementById("slMemCreateScope");
      const refEl = document.getElementById("slMemCreateScopeRef");
      const ttlEl = document.getElementById("slMemCreateTtl");
      const bodyEl = document.getElementById("slMemCreateBody");
      const fb = document.getElementById("slMemCreateFeedback");
      const scope = scEl?.value || "subscription";
      const scopeRef = (refEl?.value || "subscription").trim();
      const ttlDays = Number(ttlEl?.value || 30);
      const body = (bodyEl?.value || "").trim();
      if (body.length < 10) {
        bodyEl?.setAttribute("aria-invalid", "true");
        bodyEl?.classList.add("sl-input-invalid");
        if (fb) { fb.classList.add("sl-hint-err"); fb.textContent = "운영 메모 내용은 최소 10자 이상 입력해야 합니다."; }
        bodyEl?.focus();
        return;
      }
      if (/sk-|ghp_|akia|bearer |api_key=|password=|secret=|-----begin /i.test(body)) {
        bodyEl?.setAttribute("aria-invalid", "true");
        bodyEl?.classList.add("sl-input-invalid");
        if (fb) { fb.classList.add("sl-hint-err"); fb.textContent = "비밀키·토큰·인증 정보는 운영 메모에 저장할 수 없습니다."; }
        bodyEl?.focus();
        return;
      }
      bodyEl?.setAttribute("aria-invalid", "false");
      bodyEl?.classList.remove("sl-input-invalid");
      const origLabel = memCreateBtn.textContent || "운영 메모 등록";
      memCreateBtn.textContent = "등록 중...";
      try {
        if (!isLiveMode()) {
          if (fb) { fb.classList.remove("sl-hint-err"); fb.textContent = "Sample 모드: 운영 메모를 화면에 반영했습니다 (서버 미저장)."; }
          if (bodyEl) bodyEl.value = "";
          toast("Sample 모드: 운영 참조 메모를 등록했습니다.");
          return;
        }
        const res = await callSettingsApi("/api/v1/settings/memory", "POST", {
          scope,
          scope_ref: scopeRef,
          body,
          ttl_days: ttlDays
        });
        if (!res.ok) {
          const msg = res.data?.message || `운영 메모 등록이 거부되었습니다 (${res.status}).`;
          if (fb) { fb.classList.add("sl-hint-err"); fb.textContent = msg; }
          toast(msg);
          return;
        }
        if (fb) {
          fb.classList.remove("sl-hint-err");
          fb.textContent = res.data?.persisted
            ? "운영 참조 메모가 감사 기록과 함께 저장되었습니다 (실행 권한 없음)."
            : "운영 메모 안전 규칙 검증 통과 (읽기 전용 보호 모드).";
        }
        if (res.data?.persisted) {
          if (bodyEl) bodyEl.value = "";
          panelHydratedAt.delete("settings-memory");
          await hydrateMemoryPanel();
        }
        toast(res.data?.persisted ? "운영 참조 메모를 저장했습니다." : "운영 메모 검증 통과 (읽기 전용 모드)");
      } finally {
        memCreateBtn.textContent = origLabel;
      }
    }));

    // B-Option IAM management handlers: user/group assignment, 15-agent stewardship, new access request
    const iamAssignUserCard = document.getElementById("slIamAssignUserCard");
    const iamToggleAssignUserBtn = document.getElementById("slIamToggleAssignUserBtn");
    const iamCloseAssignUserBtn = document.getElementById("slIamCloseAssignUserBtn");
    const setIamAssignUserOpen = (open) => {
      if (!iamAssignUserCard) return;
      iamAssignUserCard.hidden = !open;
      if (iamToggleAssignUserBtn) {
        iamToggleAssignUserBtn.setAttribute("aria-expanded", open ? "true" : "false");
        iamToggleAssignUserBtn.textContent = open ? "역할 할당 폼 닫기" : "+ 역할 할당";
      }
      if (open) {
        iamAssignUserCard.scrollIntoView?.({ behavior: isReducedMotionActive() ? "auto" : "smooth", block: "nearest" });
      }
    };
    iamToggleAssignUserBtn?.addEventListener("click", () => {
      setIamAssignUserOpen(Boolean(iamAssignUserCard?.hidden));
    });
    iamCloseAssignUserBtn?.addEventListener("click", () => setIamAssignUserOpen(false));
    iamAssignUserCard?.addEventListener("click", (ev) => {
      const chip = ev.target?.closest?.("[data-iam-user-chip]");
      const reasonEl = document.getElementById("slIamUserReason");
      if (!chip || !reasonEl) return;
      reasonEl.value = chip.getAttribute("data-iam-user-chip") || "";
      iamAssignUserCard.querySelectorAll("[data-iam-user-chip]").forEach((c) => {
        c.classList.toggle("is-selected", c === chip);
      });
      reasonEl.dispatchEvent(new Event("input", { bubbles: true }));
      reasonEl.focus();
    });
    function setIamRevokeUserOpen(open) {
      const card = document.getElementById("slIamRevokeUserCard");
      if (card) card.hidden = !open;
      if (open) setIamAssignUserOpen(false);
    }
    document.getElementById("slIamCloseRevokeUserBtn")?.addEventListener("click", () => setIamRevokeUserOpen(false));
    document.getElementById("slIamRevokeUserReason")?.addEventListener("input", (ev) => {
      const n = String(ev.target.value || "").trim().length;
      const cnt = document.getElementById("slIamRevokeUserReasonChar");
      if (cnt) cnt.textContent = `${n} / 10자`;
    });
    document.querySelectorAll("[data-iam-revoke-user-chip]").forEach((chip) => {
      chip.addEventListener("click", () => {
        const input = document.getElementById("slIamRevokeUserReason");
        if (!input) return;
        input.value = chip.getAttribute("data-iam-revoke-user-chip") || "";
        input.dispatchEvent(new Event("input", { bubbles: true }));
        input.focus();
      });
    });
    document.getElementById("slIamConfirmRevokeUserBtn")?.addEventListener("click", async () => {
      const subEl = document.getElementById("slIamRevokeUserSubject");
      const reasonEl = document.getElementById("slIamRevokeUserReason");
      const fb = document.getElementById("slIamRevokeUserFeedback");
      const btn = document.getElementById("slIamConfirmRevokeUserBtn");
      const subjectId = (subEl?.value || "").trim();
      const reason = (reasonEl?.value || "").trim();
      if (!subjectId) {
        if (fb) { fb.classList.add("sl-hint-err"); fb.textContent = "회수 대상 사용자를 먼저 선택하세요."; }
        return;
      }
      if (reason.length < 10) {
        if (fb) { fb.classList.add("sl-hint-err"); fb.textContent = "역할 회수 사유를 최소 10자 이상 입력하세요."; }
        reasonEl?.focus();
        return;
      }
      if (btn) btn.disabled = true;
      try {
        if (!isLiveMode()) {
          const row = document.querySelector(`#slIamUserTbody tr[data-sl-item-id="user:${CSS.escape(subjectId)}"]`);
          if (row) row.remove();
          setIamRevokeUserOpen(false);
          toast(`Sample 모드: ${subjectId} 역할을 화면에서 회수했습니다.`);
          return;
        }
        const res = await callSettingsApi("/api/v1/settings/iam/users/revoke", "POST", {
          subject_id: subjectId,
          reason,
          actor_subject_id: currentIamActorId || "console-v1-operator"
        });
        if (!res.ok) {
          const msg = res.data?.message || `역할 회수가 거부되었습니다 (${res.status}).`;
          if (fb) { fb.classList.add("sl-hint-err"); fb.textContent = msg; }
          toast(msg);
          return;
        }
        if (fb) {
          fb.classList.remove("sl-hint-err");
          fb.textContent = res.data?.persisted
            ? `${subjectId} 역할이 감사 기록과 함께 회수되었습니다.`
            : "안전 규칙 검증 통과 (읽기 전용 보호 모드).";
        }
        if (reasonEl) reasonEl.value = "";
        setIamRevokeUserOpen(false);
        toast(`${subjectId} 역할 회수 완료`);
        if (res.data?.persisted) await hydrateIamPanel();
      } finally {
        if (btn) btn.disabled = false;
      }
    });

    document.getElementById("slIamUserTable")?.addEventListener("click", (ev) => {
      const revBtn = ev.target?.closest?.("[data-iam-revoke-user]");
      if (revBtn) {
        ev.stopPropagation();
        const subId = revBtn.getAttribute("data-iam-revoke-user") || "";
        const disp = revBtn.getAttribute("data-iam-revoke-name") || subId;
        const role = revBtn.getAttribute("data-iam-revoke-role") || "";
        const subEl = document.getElementById("slIamRevokeUserSubject");
        const badgeEl = document.getElementById("slIamRevokeUserTargetBadge");
        const fb = document.getElementById("slIamRevokeUserFeedback");
        if (subEl) subEl.value = subId;
        if (badgeEl) badgeEl.textContent = `${disp} · ${role}`;
        if (fb) { fb.classList.remove("sl-hint-err"); fb.textContent = "회수 이력은 감사 로그에 영구 보존됩니다."; }
        setIamRevokeUserOpen(true);
        document.getElementById("slIamRevokeUserReason")?.focus();
        return;
      }
      const btn = ev.target?.closest?.("[data-iam-quick-assign-user]");
      if (!btn) return;
      ev.stopPropagation();
      setIamRevokeUserOpen(false);
      setIamAssignUserOpen(true);
      const subEl = document.getElementById("slIamUserSubject");
      const nameEl = document.getElementById("slIamUserDisplayName");
      const kindEl = document.getElementById("slIamUserKind");
      const roleEl = document.getElementById("slIamUserRole");
      if (subEl) subEl.value = btn.getAttribute("data-iam-quick-assign-user") || "";
      if (nameEl) nameEl.value = btn.getAttribute("data-iam-quick-name") || "";
      if (kindEl) {
        const k = btn.getAttribute("data-iam-quick-kind") || "user";
        if ([...kindEl.options].some((o) => o.value === k)) kindEl.value = k;
      }
      if (roleEl) {
        const r = btn.getAttribute("data-iam-quick-role") || "Approver";
        if ([...roleEl.options].some((o) => o.value === r)) roleEl.value = r;
      }
      document.getElementById("slIamUserReason")?.focus();
    });

    const iamAssignUserBtn = document.getElementById("slIamAssignUserBtn");
    iamAssignUserBtn?.addEventListener("click", () => runWithSubmitLock(iamAssignUserBtn, async () => {
      const subEl = document.getElementById("slIamUserSubject");
      const nameEl = document.getElementById("slIamUserDisplayName");
      const kindEl = document.getElementById("slIamUserKind");
      const roleEl = document.getElementById("slIamUserRole");
      const reasonEl = document.getElementById("slIamUserReason");
      const fb = document.getElementById("slIamAssignUserFeedback");
      const subjectId = (subEl?.value || "").trim();
      const displayName = (nameEl?.value || "").trim() || subjectId;
      const principalKind = kindEl?.value || "user";
      const role = roleEl?.value || "Reader";
      const scopeRes = resolveScopedSelectValue("slIamUserScope", "slIamUserScopeCustom");
      if (!scopeRes.ok) {
        if (fb) { fb.classList.add("sl-hint-err"); fb.textContent = "올바른 대상 범위(영문·숫자·._:/-)를 선택하거나 입력하세요."; }
        scopeRes.inputEl?.focus();
        return;
      }
      const scope = scopeRes.value;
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
            const td5 = document.createElement("td");
            const actBtn = document.createElement("button");
            actBtn.type = "button";
            actBtn.className = "cs-btn cs-btn-sm sl-iam-row-act";
            actBtn.setAttribute("data-iam-quick-assign-user", subjectId);
            actBtn.setAttribute("data-iam-quick-name", displayName);
            actBtn.setAttribute("data-iam-quick-kind", principalKind);
            actBtn.setAttribute("data-iam-quick-role", role);
            actBtn.textContent = "역할 변경";
            td5.appendChild(actBtn);
            tr.append(td1, td2, td3, td4, td5);
            tbody.prepend(tr);
            applyIamRoleFilter();
          }
          setIamAssignUserOpen(false);
          if (fb) { fb.classList.remove("sl-hint-err"); fb.textContent = `Sample 모드: ${displayName}에 ${slHumanize.role(role)} 역할을 반영했습니다.`; }
          toast(`Sample 모드: ${displayName} → ${slHumanize.role(role)} 할당 완료`);
          return;
        }
        const res = await callSettingsApi("/api/v1/settings/iam/users", "POST", {
          subject_id: subjectId,
          display_name: displayName,
          principal_kind: principalKind,
          role,
          scope,
          justification,
          actor_subject_id: currentIamActorId || "console-v1-operator"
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
            : `안전 규칙 검증 통과 (읽기 전용 보호 모드: DB 저장을 원하면 FDAI_CONSOLE_V1_ALLOW_DB_WRITES=1로 기동하세요).`;
        }
        if (res.data?.persisted) {
          if (subEl) subEl.value = "";
          if (nameEl) nameEl.value = "";
          if (reasonEl) reasonEl.value = "";
          setIamAssignUserOpen(false);
          panelHydratedAt.delete("settings-iam");
          await hydrateIamPanel();
        }
        toast(res.data?.persisted ? `${displayName} 역할 할당을 저장했습니다.` : "역할 할당 안전 검증 통과 (읽기 전용 모드)");
      } finally {
        iamAssignUserBtn.textContent = origLabel;
      }
    }));

    const iamAssignStewardCard = document.getElementById("slIamAssignStewardCard");
    const iamToggleAssignStewardBtn = document.getElementById("slIamToggleAssignStewardBtn");
    const iamCloseAssignStewardBtn = document.getElementById("slIamCloseAssignStewardBtn");
    const setIamAssignStewardOpen = (open) => {
      if (!iamAssignStewardCard) return;
      iamAssignStewardCard.hidden = !open;
      if (iamToggleAssignStewardBtn) {
        iamToggleAssignStewardBtn.setAttribute("aria-expanded", open ? "true" : "false");
        iamToggleAssignStewardBtn.textContent = open ? "담당자 배정 폼 닫기" : "+ 담당자 배정";
      }
      if (open) {
        iamAssignStewardCard.scrollIntoView?.({ behavior: isReducedMotionActive() ? "auto" : "smooth", block: "nearest" });
      }
    };
    iamToggleAssignStewardBtn?.addEventListener("click", () => {
      setIamAssignStewardOpen(Boolean(iamAssignStewardCard?.hidden));
    });
    iamCloseAssignStewardBtn?.addEventListener("click", () => setIamAssignStewardOpen(false));
    iamAssignStewardCard?.addEventListener("click", (ev) => {
      const chip = ev.target?.closest?.("[data-iam-steward-chip]");
      const reasonEl = document.getElementById("slIamStewardReason");
      if (!chip || !reasonEl) return;
      reasonEl.value = chip.getAttribute("data-iam-steward-chip") || "";
      iamAssignStewardCard.querySelectorAll("[data-iam-steward-chip]").forEach((c) => {
        c.classList.toggle("is-selected", c === chip);
      });
      reasonEl.dispatchEvent(new Event("input", { bubbles: true }));
      reasonEl.focus();
    });
    function setIamRevokeStewardOpen(open) {
      const card = document.getElementById("slIamRevokeStewardCard");
      if (card) card.hidden = !open;
      if (open) setIamAssignStewardOpen(false);
    }
    document.getElementById("slIamCloseRevokeStewardBtn")?.addEventListener("click", () => setIamRevokeStewardOpen(false));
    document.getElementById("slIamRevokeStewardReason")?.addEventListener("input", (ev) => {
      const n = String(ev.target.value || "").trim().length;
      const cnt = document.getElementById("slIamRevokeStewardReasonChar");
      if (cnt) cnt.textContent = `${n} / 10자`;
    });
    document.querySelectorAll("[data-iam-revoke-steward-chip]").forEach((chip) => {
      chip.addEventListener("click", () => {
        const input = document.getElementById("slIamRevokeStewardReason");
        if (!input) return;
        input.value = chip.getAttribute("data-iam-revoke-steward-chip") || "";
        input.dispatchEvent(new Event("input", { bubbles: true }));
        input.focus();
      });
    });
    document.getElementById("slIamConfirmRevokeStewardBtn")?.addEventListener("click", async () => {
      const agEl = document.getElementById("slIamRevokeStewardAgent");
      const dutyEl = document.getElementById("slIamRevokeStewardDuty");
      const reasonEl = document.getElementById("slIamRevokeStewardReason");
      const fb = document.getElementById("slIamRevokeStewardFeedback");
      const btn = document.getElementById("slIamConfirmRevokeStewardBtn");
      const agent = (agEl?.value || "").trim();
      const duty = (dutyEl?.value || "primary").trim();
      const reason = (reasonEl?.value || "").trim();
      if (!agent) {
        if (fb) { fb.classList.add("sl-hint-err"); fb.textContent = "해제할 에이전트를 먼저 선택하세요."; }
        return;
      }
      if (reason.length < 10) {
        if (fb) { fb.classList.add("sl-hint-err"); fb.textContent = "담당 배정 해제 사유를 최소 10자 이상 입력하세요."; }
        reasonEl?.focus();
        return;
      }
      if (btn) btn.disabled = true;
      try {
        if (!isLiveMode()) {
          setIamRevokeStewardOpen(false);
          toast(`Sample 모드: ${agent} (${duty}) 담당 배정을 해제했습니다.`);
          return;
        }
        const res = await callSettingsApi("/api/v1/settings/iam/assignments/revoke", "POST", {
          agent,
          duty,
          reason,
          actor_subject_id: currentIamActorId || "console-v1-operator"
        });
        if (!res.ok) {
          const msg = res.data?.message || `담당 배정 해제가 거부되었습니다 (${res.status}).`;
          if (fb) { fb.classList.add("sl-hint-err"); fb.textContent = msg; }
          toast(msg);
          return;
        }
        if (reasonEl) reasonEl.value = "";
        setIamRevokeStewardOpen(false);
        toast(`${agent} (${duty}) 담당 배정 해제 완료`);
        if (res.data?.persisted) await hydrateIamPanel();
      } finally {
        if (btn) btn.disabled = false;
      }
    });

    document.getElementById("slIamStewardTable")?.addEventListener("click", (ev) => {
      const revBtn = ev.target?.closest?.("[data-iam-revoke-steward]");
      if (revBtn) {
        ev.stopPropagation();
        const ag = revBtn.getAttribute("data-iam-revoke-steward") || "Odin";
        const duty = revBtn.getAttribute("data-iam-revoke-duty") || "primary";
        const agEl = document.getElementById("slIamRevokeStewardAgent");
        const dutyEl = document.getElementById("slIamRevokeStewardDuty");
        const badgeEl = document.getElementById("slIamRevokeStewardTargetBadge");
        if (agEl) agEl.value = ag;
        if (dutyEl && [...dutyEl.options].some((o) => o.value === duty)) dutyEl.value = duty;
        if (badgeEl) badgeEl.textContent = `${ag} · ${duty}`;
        setIamRevokeStewardOpen(true);
        document.getElementById("slIamRevokeStewardReason")?.focus();
        return;
      }
      const btn = ev.target?.closest?.("[data-iam-quick-assign-steward]");
      if (!btn) return;
      ev.stopPropagation();
      const ag = btn.getAttribute("data-iam-quick-assign-steward") || "Odin";
      setIamRevokeStewardOpen(false);
      setIamAssignStewardOpen(true);
      const agEl = document.getElementById("slIamStewardAgent");
      if (agEl && [...agEl.options].some((o) => o.value === ag)) agEl.value = ag;
      document.getElementById("slIamStewardId")?.focus();
    });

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
        const res = await callSettingsApi("/api/v1/settings/iam/assignments", "POST", {
          agent,
          duty,
          assignee_id: assigneeId,
          assignee_name: assigneeName,
          role,
          justification,
          actor_subject_id: currentIamActorId || "console-v1-operator"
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
          setIamAssignStewardOpen(false);
          panelHydratedAt.delete("settings-iam");
          await hydrateIamPanel();
        }
        toast(res.data?.persisted ? `${agent} 담당자 배정을 저장했습니다.` : "담당자 배정 검증 통과 (읽기 전용 모드)");
      } finally {
        iamAssignStewardBtn.textContent = origLabel;
      }
    }));

    const iamNewReqCard = document.getElementById("slIamNewReqCard");
    const iamToggleNewReqBtn = document.getElementById("slIamToggleNewReqBtn");
    const iamCloseNewReqBtn = document.getElementById("slIamCloseNewReqBtn");
    const setIamNewReqOpen = (open) => {
      if (!iamNewReqCard) return;
      iamNewReqCard.hidden = !open;
      if (iamToggleNewReqBtn) {
        iamToggleNewReqBtn.setAttribute("aria-expanded", open ? "true" : "false");
        iamToggleNewReqBtn.textContent = open ? "신규 요청 폼 닫기" : "+ 신규 권한 요청";
      }
      if (open) {
        const reqEl = document.getElementById("slIamReqRequester");
        if (reqEl && !reqEl.value.trim() && currentIamActorId && currentIamActorId !== "console-v1-operator") {
          reqEl.value = currentIamActorId;
        }
        iamNewReqCard.scrollIntoView?.({ behavior: isReducedMotionActive() ? "auto" : "smooth", block: "nearest" });
      }
    };
    iamToggleNewReqBtn?.addEventListener("click", () => {
      setIamNewReqOpen(Boolean(iamNewReqCard?.hidden));
    });
    iamCloseNewReqBtn?.addEventListener("click", () => setIamNewReqOpen(false));

    const iamReqReasonEl = document.getElementById("slIamReqReason");
    const iamReqCharEl = document.getElementById("slIamReqChar");
    const iamReqSubmitBtn = document.getElementById("slIamReqSubmitBtn");
    const syncNewIamReqBtn = () => {
      const len = (iamReqReasonEl?.value || "").trim().length;
      const ready = len >= 20;
      if (iamReqCharEl) {
        iamReqCharEl.classList.toggle("is-ready", ready);
        iamReqCharEl.textContent = ready ? `✓ 요청 사유 충족 (${len}자)` : `${len} / 20자 이상`;
      }
      if (iamReqSubmitBtn) iamReqSubmitBtn.disabled = !ready;
    };
    iamReqReasonEl?.addEventListener("input", syncNewIamReqBtn);
    iamNewReqCard?.addEventListener("click", (ev) => {
      const chip = ev.target?.closest?.("[data-iam-newreq-chip]");
      if (!chip || !iamReqReasonEl) return;
      iamReqReasonEl.value = chip.getAttribute("data-iam-newreq-chip") || "";
      iamNewReqCard.querySelectorAll("[data-iam-newreq-chip]").forEach((c) => {
        c.classList.toggle("is-selected", c === chip);
      });
      syncNewIamReqBtn();
      iamReqReasonEl.focus();
    });
    iamReqSubmitBtn?.addEventListener("click", () => runWithSubmitLock(iamReqSubmitBtn, async () => {
      const reqEl = document.getElementById("slIamReqRequester");
      const tgtEl = document.getElementById("slIamReqTarget");
      const roleEl = document.getElementById("slIamReqRole");
      const requester = (reqEl?.value || "").trim();
      const target = (tgtEl?.value || "").trim() || requester;
      const requestedRole = roleEl?.value || "Approver";
      const scopeRes = resolveScopedSelectValue("slIamReqScope", "slIamReqScopeCustom");
      if (!scopeRes.ok) {
        toast("올바른 요청 대상 범위(영문·숫자·._:/-)를 선택하거나 입력하세요.");
        scopeRes.inputEl?.focus();
        return;
      }
      const scope = scopeRes.value;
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
        const res = await callSettingsApi("/api/v1/settings/iam/requests", "POST", {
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
          setIamNewReqOpen(false);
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
        const res = await callSettingsApi("/api/v1/settings/iam/azure-groups", "PATCH", body);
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
      restorePanelViewStateFromUrl(resolved);
      window.setTimeout(() => {
        enhanceSettingsCode();
        annotateSettingsActions();
        syncScopeChrome();
        syncLiveBoundaryBar().catch(() => {});
        if (isLiveMode()) {
          // Lazy hydration: load only the active panel at boot to minimize initial TTI and API fan-out
          hydratePanelById(resolved, { force: true })
            .then(() => {
              restorePanelViewStateFromUrl(resolved);
              if (pendingDeepLinkItemId && !applyDeepLinkSelection(pendingDeepLinkItemId, { fromPulse: false })) {
                toast("현재 패널에서 딥링크 항목을 찾을 수 없거나 모호합니다.");
                pendingDeepLinkItemId = null;
              }
            })
            .catch(() => toast("딥링크 항목을 불러오지 못했습니다."));
        } else {
          restoreSampleSnapshots();
          restorePanelViewStateFromUrl(resolved);
          if (pendingDeepLinkItemId && !applyDeepLinkSelection(pendingDeepLinkItemId, { fromPulse: false })) {
            toast("현재 패널에서 딥링크 항목을 찾을 수 없거나 모호합니다.");
            pendingDeepLinkItemId = null;
          }
        }
        // Single SSE subscription via window "fdai:live-pulse" listener above (no duplicate onPulse binding).
        const bootPulse = window.fdaiV1Live?.getLastPulse?.();
        if (bootPulse) applyLivePulse(bootPulse);
        applyBrowserPrefsToControls();
        syncThemeButtonsFromDom();
      }, 20);
    });

    // Authoritative browser back/forward restoration (panel, subtab/filter query state, and ?item= deep-link)
    window.addEventListener("popstate", () => {
      const targetTab = getHashTab();
      const urlItem = new URLSearchParams(location.search).get("item") || "";
      const targetPanel = SETTINGS_IDS.has(targetTab) ? targetTab : (inferPanelFromItemId(urlItem) || "settings-general");
      const prevPanel = getActivePanelId();
      const resolved = activateLocalPanel(targetPanel);
      restorePanelViewStateFromUrl(resolved);
      if (!urlItem) {
        pendingDeepLinkItemId = null;
        markSelectedElement(null);
        closeOpenFloatDrawerSilently();
        syncSettingsChatContext(null);
      } else {
        appliedDeepLinkKeys.delete(`${resolved}::${urlItem.trim().toLowerCase()}`);
        pendingDeepLinkItemId = urlItem;
        if (resolved !== prevPanel) {
          markSelectedElement(null);
        }
      }
      if (isLiveMode()) {
        hydratePanelById(resolved)
          .then(() => {
            restorePanelViewStateFromUrl(resolved);
            if (urlItem) applyDeepLinkSelection(urlItem, { force: true, fromPulse: false });
          })
          .catch(() => {});
      } else if (urlItem) {
        applyDeepLinkSelection(urlItem, { force: true, fromPulse: false });
      }
    });

    window.addEventListener("fdai:timezone-change", () => {
      if (lastLivePulseRxMs) {
        lastLiveClockStr = nowTime(lastLivePulseRxMs);
        refreshRelativeClockLabels();
      } else {
        const ts = nowTime();
        const envChecked = document.getElementById("slEnvCheckedAt");
        if (envChecked) envChecked.textContent = ts;
        const diagTs = document.getElementById("slDiagTimestamp");
        if (diagTs) diagTs.textContent = ts;
      }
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
          el.textContent = window.fdaiV1I18n?.t
            ? window.fdaiV1I18n.t(el.dataset.slStatusKo)
            : el.dataset.slStatusKo;
        }
      });
      document.querySelectorAll("[data-sl-form-panel]").forEach((panel) => {
        evaluateFormPanel(panel);
      });
      if (nextLang === "en" && window.fdaiV1I18n?.apply) {
        window.fdaiV1I18n.apply("en", document.getElementById("fdaiMain") || document);
      }
    });
  })();
