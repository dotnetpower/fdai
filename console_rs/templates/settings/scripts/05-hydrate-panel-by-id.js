    async function hydratePanelById(pid, opts) {
      if (!pid || !SETTINGS_IDS.has(pid)) return;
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
        const liveCards = document.querySelectorAll('#slCollectorList [data-collector-status="live"]');
        const cap = isDelta ? liveCards.length : Math.min(liveCards.length, 3);
        for (let i = 0; i < cap; i++) sh.bg(liveCards[i], 1100);
      } else if (panelId === "settings-provision") {
        sh.pulse(document.getElementById("slProvStageStatus"), 1150);
      } else if (panelId === "settings-scope") {
        sh.border(document.getElementById("slAzScopeCard"), 1150);
        sh.pulse(document.getElementById("slOnbStatusBadge"), 1150);
      } else if (panelId === "settings-diagnostics") {
        const pgCard = document.querySelector('#slDiagInfraGrid [data-infra-id="postgres"]');
        if (pgCard) {
          sh.border(pgCard, 1200);
          sh.bg(pgCard, 1200);
        }
        if (isDelta) {
          document.querySelectorAll("#slDiagServiceTbody tr").forEach((tr) => sh.bg(tr, 1050));
          document.querySelectorAll("#slDiagInfraGrid [data-infra-id]").forEach((c) => sh.bg(c, 1050));
        }
      } else if (panelId === "settings-models") {
        const catGroup = document.getElementById("slModelsCatalogTitle")?.closest(".fp-card");
        if (catGroup) sh.border(catGroup, 1150);
        if (isDelta) {
          document.querySelectorAll("#slModelsCatalogBody tr").forEach((tr) => sh.bg(tr, 1050));
        }
      } else if (panelId === "settings-iam") {
        if (isDelta) {
          document.querySelectorAll("#slIamUserTbody tr").forEach((tr) => sh.bg(tr, 1050));
        }
      } else if (panelId === "settings-integrations") {
        sh.border(document.getElementById("slIntStatusCard"), 1150);
      } else if (panelId === "settings-runtime") {
        sh.pulse(document.getElementById("slRuntimeRevBadge"), 1150);
      } else if (panelId === "settings-memory") {
        sh.pulse(document.getElementById("slMemoryCount"), 1150);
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
      if (!lastLivePulseRxMs || !lastLivePulsePayload) return;
      if (lastLivePulsePayload.measurement_status !== "measured") return;
      const age = formatRelativeAgeKo(lastLivePulseRxMs);
      const lat = typeof lastLivePulsePayload.db_latency_ms === "number" ? `${lastLivePulsePayload.db_latency_ms}ms` : "미측정";
      const topPulse = document.getElementById("slLivePulseSummary");
      if (topPulse) {
        const pulseText = age ? `실시간 연결됨 · DB 응답 ${lat} · ${age}` : `실시간 연결됨 · DB 응답 ${lat}`;
        topPulse.textContent = pulseText;
        topPulse.setAttribute("data-ut-tip", pulseText);
        document.getElementById("slHeaderLiveChip")?.setAttribute("data-ut-tip", pulseText);
      }
    }

    function ensureRelativeClockTicker() {
      if (relativeClockTimer || document.hidden) return;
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
      } else {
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
      if (!payload || document.hidden) return;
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
      const res = await callSettingsApi("/api/v1/settings/summary", "GET", undefined, { noPanelAbort: true });
      if (res?.aborted) return;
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
      await hydratePanelById(getActivePanelId(), { force: true });
    }));

    document.addEventListener("click", (ev) => {
      if (ev.target?.closest?.("[data-sl-memory-reset]")) {
        document.getElementById("slMemoryResetBtn")?.click();
      }
    });

    window.addEventListener("fdai:panelchange", (ev) => {
      const pid = ev?.detail?.panelId;
      if (pid && SETTINGS_IDS.has(pid)) {
        hydratePanelById(pid).catch(() => {});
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
      if (res?.aborted) return null;
      const payload = res?.data?.azure_iam_groups;
      if (!payload || !payload.catalog_valid) return;
      const badge = document.getElementById("slIamAzureGroupBadge");
      const count = Array.isArray(payload.groups) ? payload.groups.length : 3;
      if (badge) badge.textContent = window.fdaiPeoplePanels.count(count);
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
      if (el) el.textContent = tx(`${(ev.currentTarget?.value || "").trim().length} / 10자`, `${(ev.currentTarget?.value || "").trim().length} / 10`);
    });
    document.getElementById("slIamStewardReason")?.addEventListener("input", (ev) => {
      const el = document.getElementById("slIamStewardReasonChar");
      if (el) el.textContent = tx(`${(ev.currentTarget?.value || "").trim().length} / 10자`, `${(ev.currentTarget?.value || "").trim().length} / 10`);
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
          fb.textContent = tx("모델과 배포 이름을 입력하세요. 영문, 숫자와 . _ : - 만 쓸 수 있습니다.", "Enter the model and the deployment name. Use letters, digits and . _ : - only.");
        }
        (family ? modelAddDepEl : modelAddFamCustom)?.focus();
        return;
      }
      if (/sk-|ghp_|bearer |api_key=|password=|secret=/i.test(`${family} ${deploymentName}`)) {
        if (fb) {
          fb.classList.add("sl-hint-err");
          fb.textContent = tx("키나 토큰은 입력하지 마세요.", "Do not enter a key or a token.");
        }
        return;
      }
      const origLabel = modelAddBtn.textContent;
      modelAddBtn.textContent = tx("등록하는 중", "Registering");
      try {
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
          const msg = res.data?.message || tx(`등록하지 못했습니다 (오류 ${res.status}).`, `Could not register it (error ${res.status}).`);
          if (fb) { fb.classList.add("sl-hint-err"); fb.textContent = msg; }
          toast(msg);
          return;
        }
        if (fb) {
          fb.classList.remove("sl-hint-err");
          fb.textContent = res.data?.persisted
            ? tx(`${family} (${deploymentName})을 등록했습니다.`, `Registered ${family} (${deploymentName}).`)
            : tx("입력한 내용은 올바르지만, 읽기 전용이라 저장하지 않았습니다.", "The entry is valid, but nothing was saved because the console is read-only.");
        }
        if (res.data?.persisted) {
          panelHydratedAt.delete("settings-models");
          await hydrateModelsPanel();
        }
        if (fb) toast(fb.textContent);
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
          toast(tx(`채팅 답변에 ${dep} 모델을 골랐습니다.`, `Chose ${dep} for chat replies.`));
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
          toast(tx(`분석 모델로 ${spec.split(":").pop()}을 골랐습니다.`, `Chose ${spec.split(":").pop()} for analysis.`));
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
          toast(tx(`검증 모델로 ${spec.split(":").pop()}을 골랐습니다.`, `Chose ${spec.split(":").pop()} for checking.`));
        }
        return;
      }
      const delBtn = ev.target?.closest?.("[data-model-del]");
      if (delBtn) {
        runWithSubmitLock(delBtn, async () => {
          const depId = delBtn.getAttribute("data-model-del") || "";
          if (!depId) return;
          const res = await callSettingsApi("/api/v1/settings/models/deployments/delete", "POST", {
            deployment_id: depId,
            confirmed: true
          });
          if (!res.ok) {
            toast(res.data?.message || tx(`삭제하지 못했습니다 (오류 ${res.status}).`, `Could not delete it (error ${res.status}).`));
            return;
          }
          if (res.data?.persisted) {
            panelHydratedAt.delete("settings-models");
            await hydrateModelsPanel();
          }
          toast(res.data?.persisted ? tx("등록한 모델을 삭제했습니다.", "Deleted the registered model.") : tx("읽기 전용이라 삭제하지 않았습니다.", "Nothing was deleted because the console is read-only."));
        });
      }
    });

    // Operational Memory Creation handler
    const memCreateBtn = document.getElementById("slMemCreateBtn");
    memCreateBtn?.addEventListener("click", () => runWithSubmitLock(memCreateBtn, async () => {
      const ttlEl = document.getElementById("slMemCreateTtl");
      const bodyEl = document.getElementById("slMemCreateBody");
      const fb = document.getElementById("slMemCreateFeedback");
      const target = window.fdaiMemoryScreen.target();
      if (!target.scope_ref || /\s/.test(target.scope_ref)) {
        if (fb) { fb.classList.add("sl-hint-err"); fb.textContent = tx("메모를 남길 대상을 고르거나 이름을 적어 주세요.", "Choose or type what the note is about."); }
        return;
      }
      const ttlDays = Number(ttlEl?.value || 30);
      const body = (bodyEl?.value || "").trim();
      if (body.length < 10) {
        bodyEl?.setAttribute("aria-invalid", "true");
        bodyEl?.classList.add("sl-input-invalid");
        if (fb) { fb.classList.add("sl-hint-err"); fb.textContent = tx("메모는 10자 이상 적어 주세요.", "Write at least 10 characters."); }
        bodyEl?.focus();
        return;
      }
      if (/sk-|ghp_|akia|bearer |api_key=|password=|secret=|-----begin /i.test(body)) {
        bodyEl?.setAttribute("aria-invalid", "true");
        bodyEl?.classList.add("sl-input-invalid");
        if (fb) { fb.classList.add("sl-hint-err"); fb.textContent = tx("비밀번호, 키, 토큰은 메모에 저장할 수 없습니다.", "Passwords, keys and tokens cannot be saved in a note."); }
        bodyEl?.focus();
        return;
      }
      bodyEl?.setAttribute("aria-invalid", "false");
      bodyEl?.classList.remove("sl-input-invalid");
      const origLabel = memCreateBtn.textContent;
      memCreateBtn.textContent = tx("저장하는 중", "Saving");
      try {
        const res = await callSettingsApi("/api/v1/settings/memory", "POST", {
          ...target,
          body,
          ttl_days: ttlDays
        });
        if (!res.ok) {
          const msg = tx("메모를 저장하지 못했습니다. 내용은 그대로 두었습니다. 잠시 후 다시 시도해 주세요.", "The note was not saved. Your text is still here. Please try again in a moment.");
          if (fb) { fb.classList.add("sl-hint-err"); fb.textContent = msg; }
          toast(msg);
          return;
        }
        if (fb) {
          fb.classList.remove("sl-hint-err");
          fb.textContent = res.data?.persisted
            ? tx("메모를 저장했습니다.", "The note was saved.")
            : tx("읽기 전용이라 저장하지 않았습니다.", "Nothing was saved because the console is read-only.");
        }
        if (res.data?.persisted) {
          if (bodyEl) bodyEl.value = "";
          panelHydratedAt.delete("settings-memory");
          await hydrateMemoryPanel();
        }
        toast(res.data?.persisted ? tx("메모를 저장했습니다.", "The note was saved.") : tx("읽기 전용이라 저장하지 않았습니다.", "Nothing was saved because the console is read-only."));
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
        iamToggleAssignUserBtn.textContent = open ? tx("입력 닫기", "Close the form") : tx("역할 부여", "Give a role");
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
      reasonEl.value = tx(chip.getAttribute("data-iam-user-chip"), chip.getAttribute("data-reason-en")) || "";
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
      if (cnt) cnt.textContent = tx(`${n} / 10자`, `${n} / 10`);
    });
    document.querySelectorAll("[data-iam-revoke-user-chip]").forEach((chip) => {
      chip.addEventListener("click", () => {
        const input = document.getElementById("slIamRevokeUserReason");
        if (!input) return;
        input.value = tx(chip.getAttribute("data-iam-revoke-user-chip"), chip.getAttribute("data-reason-en")) || "";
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
        if (fb) { fb.classList.add("sl-hint-err"); fb.textContent = tx("역할을 회수할 사람을 목록에서 먼저 고르세요.", "Choose the person in the list first."); }
        return;
      }
      if (reason.length < 10) {
        if (fb) { fb.classList.add("sl-hint-err"); fb.textContent = tx("회수 이유를 10자 이상 쓰세요.", "Write a reason of 10 characters or more."); }
        reasonEl?.focus();
        return;
      }
      if (btn) btn.disabled = true;
      try {
        const res = await callSettingsApi("/api/v1/settings/iam/users/revoke", "POST", {
          subject_id: subjectId,
          reason,
          actor_subject_id: currentIamActorId || "console-v1-operator"
        });
        if (!res.ok) {
          const msg = res.data?.message || tx("역할을 회수하지 못했습니다. 권한이 있는지 확인하고 다시 시도하세요.", "The role was not removed. Check your permission and try again.");
          if (fb) { fb.classList.add("sl-hint-err"); fb.textContent = msg; }
          toast(msg);
          return;
        }
        if (fb) {
          fb.classList.remove("sl-hint-err");
          fb.textContent = res.data?.persisted
            ? tx(`${subjectId}의 역할을 회수했습니다.`, `Removed the role of ${subjectId}.`)
            : tx("입력은 올바르지만 읽기 전용이라 저장하지 않았습니다.", "The entry is valid, but this Console is read-only and nothing was saved.");
        }
        if (reasonEl) reasonEl.value = "";
        setIamRevokeUserOpen(false);
        toast(res.data?.persisted ? tx(`${subjectId}의 역할을 회수했습니다.`, `Removed the role of ${subjectId}.`) : tx("읽기 전용이라 역할을 회수하지 않았습니다.", "This Console is read-only, so the role was not removed."));
        if (res.data?.persisted) await hydrateIamPanel();
      } finally {
        if (btn) btn.disabled = false;
      }
    });

    ["slIamUserTable", "slIamActorTable"].forEach((tableId) => document.getElementById(tableId)?.addEventListener("click", (ev) => {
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
        if (badgeEl) badgeEl.textContent = `${disp} · ${tx(slHumanize.role(role), role)}`;
        if (fb) { fb.classList.remove("sl-hint-err"); fb.textContent = tx("내 소유자 역할과 마지막 소유자는 회수할 수 없습니다. 회수한 기록은 운영 이력에 남습니다.", "Your own Owner role and the last Owner cannot be removed. The change is kept in the audit history."); }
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
    }));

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
        if (fb) { fb.classList.add("sl-hint-err"); fb.textContent = tx("리소스 그룹 이름을 영문, 숫자, . _ : / - 로 쓰세요.", "Write the resource group name with letters, digits and . _ : / -"); }
        scopeRes.inputEl?.focus();
        return;
      }
      const scope = scopeRes.value;
      const justification = (reasonEl?.value || "").trim();
      if (!subjectId) {
        subEl?.setAttribute("aria-invalid", "true");
        subEl?.classList.add("sl-input-invalid");
        if (fb) { fb.classList.add("sl-hint-err"); fb.textContent = tx("이메일이나 Entra 그룹 ID를 쓰세요.", "Enter an email or an Entra group ID."); }
        subEl?.focus();
        return;
      }
      subEl?.setAttribute("aria-invalid", "false");
      subEl?.classList.remove("sl-input-invalid");
      if (justification.length < 10) {
        reasonEl?.setAttribute("aria-invalid", "true");
        reasonEl?.classList.add("sl-input-invalid");
        if (fb) { fb.classList.add("sl-hint-err"); fb.textContent = tx("부여 이유를 10자 이상 쓰세요.", "Write a reason of 10 characters or more."); }
        reasonEl?.focus();
        return;
      }
      reasonEl?.setAttribute("aria-invalid", "false");
      reasonEl?.classList.remove("sl-input-invalid");
      const origLabel = iamAssignUserBtn.textContent || "역할 할당 저장";
      iamAssignUserBtn.textContent = tx("저장하는 중", "Saving");
      try {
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
          const msg = res.data?.message || tx("역할을 저장하지 못했습니다. 권한이 있는지 확인하고 다시 시도하세요.", "The role was not saved. Check your permission and try again.");
          if (fb) { fb.classList.add("sl-hint-err"); fb.textContent = msg; }
          toast(msg);
          return;
        }
        if (fb) {
          fb.classList.remove("sl-hint-err");
          fb.textContent = res.data?.persisted
            ? tx(`${displayName}에게 ${slHumanize.role(role)} 역할을 주었습니다.`, `Gave ${displayName} the ${role} role.`)
            : tx("입력은 올바르지만 읽기 전용이라 저장하지 않았습니다.", "The entry is valid, but this Console is read-only and nothing was saved.");
        }
        if (res.data?.persisted) {
          if (subEl) subEl.value = "";
          if (nameEl) nameEl.value = "";
          if (reasonEl) reasonEl.value = "";
          setIamAssignUserOpen(false);
          panelHydratedAt.delete("settings-iam");
          await hydrateIamPanel();
        }
        toast(res.data?.persisted ? tx(`${displayName}의 역할을 저장했습니다.`, `Saved the role of ${displayName}.`) : tx("읽기 전용이라 저장하지 않았습니다.", "This Console is read-only, so nothing was saved."));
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
        iamToggleAssignStewardBtn.textContent = open ? tx("입력 닫기", "Close the form") : tx("담당자 배정", "Assign an owner");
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
      reasonEl.value = tx(chip.getAttribute("data-iam-steward-chip"), chip.getAttribute("data-reason-en")) || "";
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
      if (cnt) cnt.textContent = tx(`${n} / 10자`, `${n} / 10`);
    });
    document.querySelectorAll("[data-iam-revoke-steward-chip]").forEach((chip) => {
      chip.addEventListener("click", () => {
        const input = document.getElementById("slIamRevokeStewardReason");
        if (!input) return;
        input.value = tx(chip.getAttribute("data-iam-revoke-steward-chip"), chip.getAttribute("data-reason-en")) || "";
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
        if (fb) { fb.classList.add("sl-hint-err"); fb.textContent = tx("담당을 해제할 에이전트를 목록에서 먼저 고르세요.", "Choose the agent in the list first."); }
        return;
      }
      if (reason.length < 10) {
        if (fb) { fb.classList.add("sl-hint-err"); fb.textContent = tx("해제 이유를 10자 이상 쓰세요.", "Write a reason of 10 characters or more."); }
        reasonEl?.focus();
        return;
      }
      if (btn) btn.disabled = true;
      try {
        const res = await callSettingsApi("/api/v1/settings/iam/assignments/revoke", "POST", {
          agent,
          duty,
          reason,
          actor_subject_id: currentIamActorId || "console-v1-operator"
        });
        if (!res.ok) {
          const msg = res.data?.message || tx("담당을 해제하지 못했습니다. 권한이 있는지 확인하고 다시 시도하세요.", "The owner was not removed. Check your permission and try again.");
          if (fb) { fb.classList.add("sl-hint-err"); fb.textContent = msg; }
          toast(msg);
          return;
        }
        if (reasonEl) reasonEl.value = "";
        setIamRevokeStewardOpen(false);
        toast(res.data?.persisted ? tx(`${agent}의 담당을 해제했습니다.`, `Removed the owner of ${agent}.`) : tx("읽기 전용이라 담당을 해제하지 않았습니다.", "This Console is read-only, so the owner was not removed."));
        if (res.data?.persisted) await hydrateIamPanel();
      } finally {
        if (btn) btn.disabled = false;
      }
    });

    ["slIamStewardTable", "slIamActorTable"].forEach((tableId) => document.getElementById(tableId)?.addEventListener("click", (ev) => {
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
        if (badgeEl) badgeEl.textContent = ag;
        setIamRevokeStewardOpen(true);
        document.getElementById("slIamRevokeStewardReason")?.focus();
        return;
      }
      const btn = ev.target?.closest?.("[data-iam-quick-assign-steward]");
      if (!btn) return;
      ev.stopPropagation();
      const ag = btn.getAttribute("data-iam-quick-assign-steward") || "Odin";
      activateIamSubtab("iam-assignments"); // the agent list is on another tab
      setIamRevokeStewardOpen(false);
      setIamAssignStewardOpen(true);
      const agEl = document.getElementById("slIamStewardAgent");
      if (agEl && [...agEl.options].some((o) => o.value === ag)) agEl.value = ag;
      document.getElementById("slIamStewardId")?.focus();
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
        if (fb) { fb.classList.add("sl-hint-err"); fb.textContent = tx("담당자의 이메일이나 ID를 쓰세요.", "Enter the email or ID of the owner."); }
        idEl?.focus();
        return;
      }
      idEl?.setAttribute("aria-invalid", "false");
      idEl?.classList.remove("sl-input-invalid");
      if (justification.length < 10) {
        reasonEl?.setAttribute("aria-invalid", "true");
        reasonEl?.classList.add("sl-input-invalid");
        if (fb) { fb.classList.add("sl-hint-err"); fb.textContent = tx("배정 이유를 10자 이상 쓰세요.", "Write a reason of 10 characters or more."); }
        reasonEl?.focus();
        return;
      }
      reasonEl?.setAttribute("aria-invalid", "false");
      reasonEl?.classList.remove("sl-input-invalid");
      const origLabel = iamAssignStewardBtn.textContent || "담당자 배정 저장";
      iamAssignStewardBtn.textContent = tx("저장하는 중", "Saving");
      try {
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
          const msg = res.data?.message || tx("담당자를 저장하지 못했습니다. 권한이 있는지 확인하고 다시 시도하세요.", "The owner was not saved. Check your permission and try again.");
          if (fb) { fb.classList.add("sl-hint-err"); fb.textContent = msg; }
          toast(msg);
          return;
        }
        if (fb) {
          fb.classList.remove("sl-hint-err");
          fb.textContent = res.data?.persisted
            ? tx(`${agent}의 담당자를 ${assigneeName}(으)로 저장했습니다.`, `${assigneeName} is now an owner of ${agent}.`)
            : tx("입력은 올바르지만 읽기 전용이라 저장하지 않았습니다.", "The entry is valid, but this Console is read-only and nothing was saved.");
        }
        if (res.data?.persisted) {
          if (idEl) idEl.value = "";
          if (nameEl) nameEl.value = "";
          if (reasonEl) reasonEl.value = "";
          setIamAssignStewardOpen(false);
          panelHydratedAt.delete("settings-iam");
          await hydrateIamPanel();
        }
        toast(res.data?.persisted ? tx(`${agent}의 담당자를 저장했습니다.`, `Saved the owner of ${agent}.`) : tx("읽기 전용이라 저장하지 않았습니다.", "This Console is read-only, so nothing was saved."));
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
        iamToggleNewReqBtn.textContent = open ? tx("입력 닫기", "Close the form") : tx("권한 요청", "Request access");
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
        iamReqCharEl.textContent = tx(`${len} / 20자`, `${len} / 20`);
      }
      if (iamReqSubmitBtn) iamReqSubmitBtn.disabled = !ready;
    };
    iamReqReasonEl?.addEventListener("input", syncNewIamReqBtn);
    iamNewReqCard?.addEventListener("click", (ev) => {
      const chip = ev.target?.closest?.("[data-iam-newreq-chip]");
      if (!chip || !iamReqReasonEl) return;
      iamReqReasonEl.value = tx(chip.getAttribute("data-iam-newreq-chip"), chip.getAttribute("data-reason-en")) || "";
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
        toast(tx("리소스 그룹 이름을 영문, 숫자, . _ : / - 로 쓰세요.", "Write the resource group name with letters, digits and . _ : / -"));
        scopeRes.inputEl?.focus();
        return;
      }
      const scope = scopeRes.value;
      const reason = (iamReqReasonEl?.value || "").trim();
      if (!requester) {
        toast(tx("요청하는 사람의 이메일이나 ID를 쓰세요.", "Enter the email or ID of the person who asks."));
        reqEl?.focus();
        return;
      }
      if (reason.length < 20) {
        toast(tx("요청 이유를 20자 이상 쓰세요.", "Write a reason of 20 characters or more."));
        iamReqReasonEl?.focus();
        return;
      }
      const origLabel = iamReqSubmitBtn.textContent || "권한 요청 제출";
      iamReqSubmitBtn.textContent = tx("보내는 중", "Sending");
      try {
        const res = await callSettingsApi("/api/v1/settings/iam/requests", "POST", {
          requester_subject_id: requester,
          target_subject_id: target,
          requested_role: requestedRole,
          scope,
          reason
        });
        if (!res.ok) {
          toast(res.data?.message || tx("권한 요청을 보내지 못했습니다. 다시 시도하세요.", "The request was not sent. Try again."));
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
          ? tx("권한 요청을 보냈습니다. 다른 소유자가 검토합니다.", "The request was sent. Another Owner will review it.")
          : tx("읽기 전용이라 요청을 보내지 않았습니다.", "This Console is read-only, so the request was not sent."));
      } finally {
        iamReqSubmitBtn.textContent = origLabel;
      }
    }));

    const iamAzureSaveBtn = document.getElementById("slIamAzureSaveBtn");
    iamAzureSaveBtn?.addEventListener("click", () => runWithSubmitLock(iamAzureSaveBtn, async () => {
      const fb = document.getElementById("slIamAzureFeedback");
      const st = document.getElementById("slIamAzureDraftState");
      const origLabel = iamAzureSaveBtn.textContent || tx("초안 저장", "Save the draft");
      iamAzureSaveBtn.textContent = tx("저장하는 중", "Saving");
      try {
        const body = {
          workload_group: document.getElementById("slIamAzureWorkloadGroup")?.value || "reader",
          binding_mode: document.getElementById("slIamAzureBindingMode")?.value || "direct",
          custom_role_scope: document.getElementById("slIamAzureRoleScope")?.value || "subscription",
          dev_gateway_executor_group: document.getElementById("slIamAzureDevgwGroup")?.value || "operator",
          environment: document.getElementById("slIamAzureEnv")?.value || "dev",
        };
        const res = await callSettingsApi("/api/v1/settings/iam/azure-groups", "PATCH", body);
        if (res.ok && res.data?.validated) {
          if (res.data.tfvars_preview) {
            const prev = document.getElementById("slIamAzureTfPreview");
            if (prev) {
              prev.textContent = String(res.data.tfvars_preview);
              enhanceSettingsCode(prev.closest(".disc-body") || document);
            }
          }
          if (st) st.textContent = res.data.persisted ? tx("저장됨", "Saved") : tx("읽기 전용", "Read only");
          if (fb) {
            fb.classList.remove("sl-hint-err");
            fb.textContent = res.data.persisted
              ? tx("초안을 저장했습니다. Terraform으로 배포할 때 적용됩니다.", "The draft is saved. It applies when you deploy with Terraform.")
              : tx("고른 값은 올바르지만 읽기 전용이라 저장하지 않았습니다.", "The choice is valid, but this Console is read-only and nothing was saved.");
          }
          toast(res.data.persisted ? tx("Azure 권한 초안을 저장했습니다.", "Saved the draft of the Azure permissions.") : tx("읽기 전용이라 저장하지 않았습니다.", "This Console is read-only, so nothing was saved."));
        } else {
          if (st) st.textContent = tx("저장 안 됨", "Not saved");
          const errMsg = res.data?.message || tx("고른 권한은 이 환경에서 쓸 수 없습니다.", "The chosen permission is not allowed for this environment.");
          if (fb) {
            fb.classList.add("sl-hint-err");
            fb.textContent = errMsg;
          }
          toast(errMsg);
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
      applyBrowserPrefsToControls();
      syncThemeButtonsFromDom();
      syncEmailRecipientPreview();
      applyLiveUnmeasuredBaseline();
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
      hydratePanelById(resolved)
        .then(() => {
          restorePanelViewStateFromUrl(resolved);
          if (urlItem) applyDeepLinkSelection(urlItem, { force: true, fromPulse: false });
        })
        .catch(() => {});
    });

    window.addEventListener("fdai:timezone-change", () => {
      if (lastLivePulseRxMs) {
        lastLiveClockStr = nowTime(lastLivePulseRxMs);
        refreshRelativeClockLabels();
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
      if (pid === "settings-models" && window.fdaiPeoplePanels.data("models")) hydrateModelsPanel();
      document.querySelectorAll("[data-sl-form-panel]").forEach((panel) => {
        evaluateFormPanel(panel);
      });
      if (nextLang === "en" && window.fdaiV1I18n?.apply) {
        window.fdaiV1I18n.apply("en", document.getElementById("fdaiMain") || document);
      }
    });
  })();
