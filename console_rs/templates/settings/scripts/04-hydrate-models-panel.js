// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

    async function hydrateModelsPanel(extraOpts) {
      window.fdaiPeoplePanels.loadChatRatings();
      const res = await callSettingsApi("/api/v1/settings/models", "GET", undefined, extraOpts);
      if (res?.aborted) return null;
      if (!isMeasuredResp(res) || !res.data.data) {
        renderModelsUnmeasured(res.data?.reason || null);
        return res.data;
      }
      if (typeof res.data.db_writes_allowed === "boolean") {
        syncReadonlyPills(res.data.db_writes_allowed);
      }
      const d = res.data.data;
      const savedModelPrefs = d.saved_preferences?.values || null;
      const narSel = document.getElementById("slNarratorSelect");
      if (!isFormPanelDirty("settings-models") && narSel) {
        const cands = Array.isArray(d.narrator?.candidates) ? d.narrator.candidates : [];
        const savedNarrator = typeof savedModelPrefs?.narrator_deployment === "string"
          ? savedModelPrefs.narrator_deployment : null;
        if (cands.length > 0) {
          const items = [{ value: "auto", label: tx("자동 (가장 빠른 모델)", "Automatic (fastest model)") }];
          cands.forEach((c) => {
            if (c && c.deployment) {
              const stLabel = ["available", "registered", "resolved"].includes(c.status) ? "" : ` (${tx("확인 필요", "to check")})`;
              items.push({ value: String(c.deployment), label: `${c.deployment}${stLabel}` });
            }
          });
          const eff = savedNarrator !== null
            ? savedNarrator
            : (d.narrator?.effective ? String(d.narrator.effective) : "auto");
          if (savedNarrator && !items.some((item) => item.value === savedNarrator)) {
            items.push({ value: savedNarrator, label: `${savedNarrator} (${tx("배포를 확인하지 못함", "deployment not confirmed")})` });
          }
          // The operator names a placeholder when it has no model of its own.
          replaceSelectOptions(narSel, items, items.some((item) => item.value === eff) ? eff : "auto");
        } else if (savedNarrator) {
          replaceSelectOptions(narSel, [
            { value: savedNarrator, label: `${savedNarrator} (${tx("배포를 확인하지 못함", "deployment not confirmed")})` }
          ], savedNarrator);
        } else {
          replaceSelectOptions(narSel, [{ value: "", label: tx("고를 수 있는 모델이 없음", "No model to choose from") }], "");
        }
      }
      if (!isFormPanelDirty("settings-models")) {
        const policy = d.t2_model_policy || {};
        const formatSpec = (entry) => {
          if (!entry || !entry.family) return null;
          const pub = String(entry.publisher || "unknown").toLowerCase();
          const tag = entry.catalog_status === "registered"
            ? ` (${tx("등록됨", "registered")})`
            : (entry.catalog_status === "not-deployed" ? ` (${tx("배포 안 됨", "not deployed")})` : "");
          return {
            value: `${pub}:${entry.family}`,
            label: `${entry.publisher || "Unknown"} · ${entry.family}${tag}`
          };
        };
        const buildT2Opts = (candList, activeEntry, emptyLabel, allowEmpty, savedValue) => {
          const map = new Map();
          if (allowEmpty) map.set("", emptyLabel);
          if (activeEntry) {
            const sp = formatSpec(activeEntry);
            if (sp) map.set(sp.value, sp.label);
          }
          if (Array.isArray(candList)) {
            candList.forEach((c) => {
              const sp = formatSpec(c);
              if (sp && !map.has(sp.value)) map.set(sp.value, sp.label);
            });
          }
          if (typeof savedValue === "string" && !map.has(savedValue)) {
            map.set(savedValue, savedValue
              ? `${savedValue} (${tx("Azure에서 찾지 못함", "not found in Azure")})`
              : tx("없음", "None"));
          }
          if (map.size === 0) map.set("", emptyLabel);
          return Array.from(map.entries()).map(([value, label]) => ({ value, label }));
        };

        const activePrimary = formatSpec(policy.active_primary);
        const primaryOpts = buildT2Opts(
          policy.primary_candidates,
          policy.active_primary,
          policy.shared_model ? tx("채팅 모델과 같음", "Same as chat") : tx("없음", "None"),
          !activePrimary,
          savedModelPrefs?.t2_primary
        );
        replaceSelectOptions(
          document.getElementById("slT2Primary"),
          primaryOpts,
          typeof savedModelPrefs?.t2_primary === "string"
            ? savedModelPrefs.t2_primary : (activePrimary ? activePrimary.value : "")
        );

        const activeSecondary = formatSpec(policy.active_secondary);
        const secondaryOpts = buildT2Opts(
          policy.secondary_candidates,
          policy.active_secondary,
          tx("없음", "None"),
          !activeSecondary,
          savedModelPrefs?.t2_secondary
        );
        replaceSelectOptions(
          document.getElementById("slT2Secondary"),
          secondaryOpts,
          typeof savedModelPrefs?.t2_secondary === "string"
            ? savedModelPrefs.t2_secondary : (activeSecondary ? activeSecondary.value : "")
        );
      }
      window.fdaiPeoplePanels.set("models", d);
      const panel = document.querySelector('[data-sl-form-panel="settings-models"]');
      if (panel) evaluateFormPanel(panel);
      if (pendingDeepLinkItemId) applyDeepLinkSelection(pendingDeepLinkItemId, { fromPulse: false });
      return res.data;
    }

    // After a change the lists are read again, never from the short cache.
    window.fdaiReloadModels = () => { panelHydratedAt.delete("settings-models"); return hydrateModelsPanel({ bypassCache: true }); };

    /** Only an Owner changes the operating policy. Everyone else reads it. */
    function lockRuntimePolicy(locked) {
      const panel = document.querySelector('[data-sl-form-panel="settings-runtime"]');
      const note = document.getElementById("slRuntimeOwnerOnly");
      if (!panel || !note) return;
      note.hidden = !locked;
      note.textContent = tx("운영 정책은 소유자만 바꿀 수 있습니다. 지금은 보기만 할 수 있습니다.", "Only an Owner can change the operations policy. You can view it here.");
      panel.querySelectorAll("[data-sl-control], [data-sl-switch]").forEach((control) => { control.disabled = locked; });
    }

    async function hydrateRuntimePanel() {
      const res = await callSettingsApi("/api/v1/settings/runtime", "GET");
      if (res?.aborted) return null;
      if (typeof res.data?.can_manage === "boolean") lockRuntimePolicy(!res.data.can_manage);
      if (!isMeasuredResp(res) || !res.data.data) {
        window.fdaiPeoplePanels.fail("runtime", { status: res.status }, () => hydrateRuntimePanel());
        return res.data;
      }
      if (typeof res.data.db_writes_allowed === "boolean") {
        syncReadonlyPills(res.data.db_writes_allowed);
      }
      const d = res.data.data;
      window.fdaiPeoplePanels.set("runtime", res.data);
      if (isFormPanelDirty("settings-runtime")) return res.data;
      if (d.autonomy_profile) setControlInitial(document.getElementById("slAutonomyProfile"), d.autonomy_profile);
      if (d.approval_expiry_min != null) setControlInitial(document.getElementById("slApprovalExpiry"), d.approval_expiry_min);
      if (d.turn_budget_sec != null) setControlInitial(document.getElementById("slTurnBudget"), d.turn_budget_sec);
      if (d.batch_concurrency != null) setControlInitial(document.getElementById("slBatchConcurrency"), d.batch_concurrency);
      const costMin = d.cost_alert_min ?? d.cost_alert_min_default;
      if (costMin != null) setControlInitial(document.getElementById("slCostAlertMin"), costMin);
      const costUnit = document.getElementById("slCostAlertUnit");
      if (costUnit && d.cost_currency) costUnit.textContent = d.cost_currency;
      setSwitchInitial(document.getElementById("slOutageAlertSwitch"), d.availability_policy?.enabled !== false);
      setSwitchInitial(document.getElementById("slOwnRestartSwitch"), d.own_restart_approval?.enabled === true);
      const panel = document.querySelector('[data-sl-form-panel="settings-runtime"]');
      if (panel) {
        if (Number.isSafeInteger(d.revision) && d.revision >= 0) {
          panel.setAttribute("data-runtime-revision", String(d.revision));
        } else {
          panel.removeAttribute("data-runtime-revision");
        }
        evaluateFormPanel(panel);
      }
      window.fdaiPeoplePanels.redraw("settings-runtime");
      if (pendingDeepLinkItemId) applyDeepLinkSelection(pendingDeepLinkItemId, { fromPulse: false });
      return res.data;
    }

    function renderIntegrationForms(answer) {
      const P = window.fdaiPeoplePanels;
      const d = answer.data;
      const whList = document.getElementById("slWebhookList");
      const webhooks = Array.isArray(answer.channels_boundary?.a2_a4_notifications)
        ? answer.channels_boundary.a2_a4_notifications
        : [];
      const whProbeBox = document.getElementById("slWebhookProbeBox");
      if (answer.slack_oauth && typeof window.__fdaiRenderSlackOauthState === "function") {
        window.__fdaiRenderSlackOauthState(answer.slack_oauth);
      }
      if (answer.a1_bidirectional && typeof window.__fdaiRenderA1BidirectionalState === "function") {
        window.__fdaiRenderA1BidirectionalState(answer.a1_bidirectional);
      }
      if (typeof window.__fdaiSyncWebhookQuickConnectBanner === "function") {
        window.__fdaiSyncWebhookQuickConnectBanner(webhooks.length);
      }
      if (whList) {
        if (webhooks.length > 0) {
          if (whProbeBox) {
            whProbeBox.hidden = false;
            whProbeBox.open = false;
          }
          const { webhookName, webhookSource, named } = P.integrations;
          whList.replaceChildren(...webhooks.map((wh, idx) => {
            const whId = String(wh.id || `webhook-${idx + 1}`);
            const code = P.el("div", "sl-url-code", String(wh.url_masked || "-"));
            code.id = `slLiveWhCode_${idx}`;
            code.setAttribute("data-masked", String(wh.url_masked || "-"));
            if (wh.probe_url) code.setAttribute("data-probe-url", String(wh.probe_url));
            const testBtn = P.el("button", "cs-btn cs-btn-sm", tx("연결 확인", "Check"));
            testBtn.setAttribute("data-sl-webhook-test", whId);
            testBtn.setAttribute("data-sl-url-target", code.id);
            testBtn.setAttribute("data-action-surface", "none");
            const buttons = [testBtn];
            if (wh.source === "console_masked_registry" || wh.source === "slack_oauth") {
              const delBtn = P.el("button", "cs-btn cs-btn-sm", tx("연결 해제", "Disconnect"));
              delBtn.setAttribute("data-sl-webhook-delete", whId);
              delBtn.setAttribute("data-action-risk", "write");
              buttons.push(delBtn);
            }
            buttons.forEach((btn) => { btn.type = "button"; });
            const row = P.el("div", "settings-row sl-selectable",
              P.el("div", "", P.el("strong", "", named(wh.provider || "webhook", webhookName(wh))), P.el("div", "wb-item-sub", webhookSource(wh)), code),
              P.el("div", "toolbar-inline", ...buttons));
            row.setAttribute("data-sl-item-id", `integration:webhook:${whId}`);
            row.tabIndex = 0;
            return row;
          }));
        } else {
          whList.replaceChildren(P.parts().state("empty", { title: tx("추가로 등록한 웹훅이 없습니다", "No extra webhook is registered") }));
        }
      }

      // The last check of an address on this page stays; an older one from the records is not repeated here.
      const whRes = document.getElementById("slWebhookLastResult");
      if (whRes && whRes.getAttribute("data-sl-tested") !== "true") whRes.textContent = "";

      const signedInAccount = typeof answer.signed_in_account === "string" ? answer.signed_in_account.trim() : "";
      const loginSub = document.getElementById("slEmailLoginSub");
      if (loginSub) loginSub.textContent = signedInAccount || tx("로그인한 계정을 확인하지 못했습니다", "The signed-in account could not be read");
      const selfSlackEmail = document.getElementById("slA1SlackSelfEmailInput");
      if (selfSlackEmail && !selfSlackEmail.value.trim() && signedInAccount.includes("@")) {
        selfSlackEmail.value = signedInAccount;
      }
      syncEmailRecipientPreview();
      resetAppTokenInputVisibility();

      const ocr = d.document_ocr;
      const setSub = (id, text) => { const node = document.getElementById(id); if (node) node.textContent = text; };
      const localReady = ocr?.local_rust_available ?? ocr?.available;
      const languages = [ocr?.korean_enabled ? tx("한국어", "Korean") : "", ocr?.english_enabled !== false ? tx("영어", "English") : ""].filter(Boolean).join(", ");
      setSub("slOcrLocalSub", localReady == null
        ? tx("상태를 확인하지 못했습니다", "The state could not be read")
        : localReady ? tx(`${languages}를 읽고, 문서를 밖으로 보내지 않습니다`, `Reads ${languages}. No document leaves FDAI`) : tx("설치되어 있지 않습니다", "Not installed"));
      setSub("slOcrAzureSub", ocr?.azure_available === true
        ? tx("사용할 수 있습니다", "Ready to use")
        : tx("아직 Azure에 없습니다. 골라도 요청만 저장되고, 변경 계획이 승인될 때까지 기본 엔진이 읽습니다", "Not in Azure yet. Choosing it only saves a request: the built-in engine reads until the plan is approved"));
    }

    async function hydrateIntegrationsPanel() {
      void window.fdaiOutsideTools.load();
      void window.fdaiAlertDesks.load();
      const res = await callSettingsApi("/api/v1/settings/integrations", "GET");
      if (res?.aborted) return null;
      if (!isMeasuredResp(res) || !res.data.data) {
        renderIntegrationsUnmeasured(res);
        return res.data;
      }
      const d = res.data.data;
      window.fdaiPeoplePanels.set("integrations", res.data);
      renderIntegrationForms(res.data);
      const ocr = d.document_ocr;
      if (typeof res.data.db_writes_allowed === "boolean") {
        syncReadonlyPills(res.data.db_writes_allowed);
      }
      const prefs = d.preferences?.values;
      if (!isFormPanelDirty("settings-integrations")) {
        setControlInitial(document.getElementById("slCustomEmailInput"), prefs?.custom_email || "");
        setControlInitial(document.getElementById("slEmailLang"), prefs?.email_lang || "ko");
        // A value that was never saved keeps the default that Core uses, which the page starts with.
        if (prefs?.email_digest_hours) setControlInitial(document.getElementById("slMailDigestHours"), prefs.email_digest_hours);
        if (prefs?.daily_summary_hour) setControlInitial(document.getElementById("slDailySummaryHour"), prefs.daily_summary_hour);
        Object.entries(prefs?.email_levels || {}).forEach(([level, timing]) => {
          document.querySelectorAll(`input[name="slMailLevel-${CSS.escape(level)}"]`).forEach((r) => {
            r.checked = r.value === timing;
            r.setAttribute("data-initial-checked", String(r.checked));
          });
        });
        const resolvedEmailMode = prefs?.email_mode === "custom" ? "custom" : "login";
        document.querySelectorAll('input[name="slEmailMode"]').forEach((r) => {
          const on = r.value === resolvedEmailMode;
          r.checked = on;
          r.setAttribute("data-initial-checked", String(on));
          r.closest(".sl-radio-card")?.classList.toggle("is-selected", on);
        });
        syncCustomEmailVisibility();
        const rawPrefOcr = String(prefs?.ocr_provider || "").trim().toLowerCase();
        const rawEffOcr = String(ocr?.effective_provider || "").trim().toLowerCase();
        const effectiveOcr = (rawPrefOcr === "azure_doc_intel" || rawPrefOcr === "azure_document_intelligence")
          ? "azure_doc_intel"
          : (rawPrefOcr === "local_rust" || rawPrefOcr === "local_python")
            ? "local_rust"
            : (rawEffOcr === "azure_doc_intel" || rawEffOcr === "azure_document_intelligence")
              ? "azure_doc_intel"
              : "local_rust";
        document.querySelectorAll('input[name="slOcrProvider"]').forEach((r) => {
          const on = r.value === effectiveOcr;
          r.checked = on;
          r.setAttribute("data-initial-checked", String(on));
        });
        const panel = document.querySelector('[data-sl-form-panel="settings-integrations"]');
        if (panel) evaluateFormPanel(panel);
      }
      // Without this field the database could not be read, and the page shows defaults instead of what is saved.
      if ("preferences" in d) window.dispatchEvent(new CustomEvent("fdai:integrations-loaded"));
      if (pendingDeepLinkItemId) applyDeepLinkSelection(pendingDeepLinkItemId, { fromPulse: false });
      return res.data;
    }

    const connectionTestBtn = document.getElementById("slIntSidebarTestBtn");
    connectionTestBtn?.addEventListener("click", () => runWithSubmitLock(connectionTestBtn, async () => {
      await Promise.all([hydrateIntegrationsPanel(), window.fdaiSettingsDelivery?.hydrate()]);
      const main = window.fdaiPeoplePanels.data("integrations")?.a1_bidirectional?.active_provider;
      document.getElementById(main === "slack" ? "slA1SlackTestBtn" : "slA1TestBtn")?.click();
    }));
    document.getElementById("slDelivGoChannelsBtn")?.addEventListener("click", () => window.fdaiSettingsDelivery.setTab("channels", { push: true }));
    // The forms of this screen are drawn from the answer, so a language change draws them again.
    ["fdai:locale-change", "fdai:i18n-ready"].forEach((name) => window.addEventListener(name, () => {
      const last = window.fdaiPeoplePanels.data("integrations");
      if (last) renderIntegrationForms(last);
    }));

    async function hydrateMemoryPanel(opts) {
      const fromPulse = Boolean(opts?.fromPulse);
      const res = await callSettingsApi("/api/v1/settings/memory", "GET");
      if (res?.aborted) return null;
      if (!isMeasuredResp(res)) {
        if (fromPulse) return null;
        window.fdaiPeoplePanels.fail("memory", { status: res.status }, () => hydrateMemoryPanel());
        return res.data;
      }
      const nextSig = computeStablePayloadSignature(res.data);
      if (fromPulse && nextSig && panelPayloadSignatures.get("settings-memory") === nextSig) {
        return res.data;
      }
      if (nextSig) panelPayloadSignatures.set("settings-memory", nextSig);
      if (typeof res.data.db_writes_allowed === "boolean") {
        syncReadonlyPills(res.data.db_writes_allowed);
      }
      window.fdaiPeoplePanels.set("memory", res.data);
      if (!fromPulse && pendingDeepLinkItemId) applyDeepLinkSelection(pendingDeepLinkItemId, { fromPulse: false });
      return res.data;
    }

