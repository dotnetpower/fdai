// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

    function syncCustomEmailVisibility(opts = {}) {
      const custom = document.querySelector('input[name="slEmailMode"][value="custom"]')?.checked;
      document.querySelectorAll('input[name="slEmailMode"]').forEach((r) => {
        r.closest(".sl-radio-card")?.classList.toggle("is-selected", r.checked);
      });
      const wrap = document.getElementById("slCustomEmailWrap");
      if (wrap) wrap.hidden = !custom;
      if (!custom) customEmailTouched = false;
      if (custom && opts.focusInput) {
        const input = document.getElementById("slCustomEmailInput");
        if (input) window.requestAnimationFrame(() => input.focus());
      }
      syncEmailRecipientPreview();
    }
    document.querySelectorAll('input[name="slEmailMode"]').forEach((r) => r.addEventListener("change", () => {
      customEmailTouched = false;
      syncCustomEmailVisibility({ focusInput: r.value === "custom" && r.checked });
    }));
    function activateEmailPreviewMode(mode, opts) {
      const next = mode === "text" ? "text" : "html";
      document.querySelectorAll("[data-email-preview-mode]").forEach((b) => {
        const on = b.getAttribute("data-email-preview-mode") === next;
        b.classList.toggle("is-active", on);
        b.setAttribute("aria-selected", String(on));
      });
      const h = document.getElementById("slEmailPreviewHtml"), t = document.getElementById("slEmailPreviewText");
      if (h) h.hidden = next !== "html";
      if (t) t.hidden = next !== "text";
      if (!opts?.skipUrlSync && getActivePanelId() === "settings-integrations") {
        syncSettingsQueryParam({ preview: next === "html" ? "" : next }, { push: opts?.push !== false });
      }
    }
    document.getElementById("slEmailOriginSave")?.addEventListener("click", () => {
      persistSettingsPanel(document.querySelector('[data-sl-form-panel="settings-integrations"]'));
    });
    document.querySelectorAll("[data-email-preview-mode]").forEach((btn) => {
      btn.addEventListener("click", () => {
        activateEmailPreviewMode(btn.getAttribute("data-email-preview-mode") || "html");
      });
    });

    let lastDiagnosticsPayload = null;
    let diagProbeSeq = 0;
    let diagAbortController = null;
    async function refreshDiagnosticsProbe(silent, externalSignal, opts) {
      const fromPulse = Boolean(opts?.fromPulse);
      const seq = ++diagProbeSeq;
      if (diagAbortController) {
        try { diagAbortController.abort(); } catch (_e) { window.__fdaiReportDiag?.("settings", _e); }
        diagAbortController = null;
      }
      const ts = nowTime();
      const diagBody = document.querySelector('[data-panel-id="settings-diagnostics"] .settings-body');
      clearPanelRecoveryError(diagBody);
      if (diagBody && !fromPulse) diagBody.setAttribute("aria-busy", "true");
      const ctrl = new AbortController();
      diagAbortController = ctrl;
      const onExternalAbort = () => { try { ctrl.abort(); } catch (_e) { window.__fdaiReportDiag?.("settings", _e); } };
      if (externalSignal) {
        if (externalSignal.aborted) onExternalAbort();
        else externalSignal.addEventListener("abort", onExternalAbort, { once: true });
      }
      let res;
      try {
        res = await callSettingsApi("/api/v1/settings/diagnostics", "GET", undefined, { signal: ctrl.signal });
      } finally {
        if (externalSignal) externalSignal.removeEventListener("abort", onExternalAbort);
        if (diagAbortController === ctrl) diagAbortController = null;
        if (diagBody && seq === diagProbeSeq) diagBody.setAttribute("aria-busy", "false");
      }
      if (res?.aborted) return null;
      if (seq !== diagProbeSeq) return null;
      if (!res.ok || !res.data) {
        if (fromPulse) return null;
        lastDiagnosticsPayload = null;
        window.fdaiSetupPanels.fail("diagnostics", { status: res.status }, () => refreshDiagnosticsProbe(false));
        if (!silent) toast(window.FdaiParts.tx(`진단 결과를 불러오지 못했습니다 · ${ts}`, `The check result could not be loaded · ${ts}`));
        return;
      }
      lastDiagnosticsPayload = res.data;
      window.fdaiSetupPanels.set("diagnostics", res.data);
      if (!silent) {
        shimmerActivePanel("settings-diagnostics", true);
        toast(window.FdaiParts.tx(`서비스와 저장소를 다시 진단했습니다 · ${ts}`, `Services and stores checked again · ${ts}`));
      }
    }
    const diagRefreshBtn = document.getElementById("slDiagRefreshBtn");
    diagRefreshBtn?.addEventListener("click", () => runWithSubmitLock(diagRefreshBtn, async () => {
      const origLabel = diagRefreshBtn.textContent || "지금 다시 진단 ↻";
      diagRefreshBtn.textContent = "진단 중...";
      try {
        await refreshDiagnosticsProbe(false);
      } finally {
        diagRefreshBtn.textContent = origLabel;
      }
    }));
    document.getElementById("slDiagCopyBtn")?.addEventListener("click", (ev) => {
      const checkedAt = window.fdaiSetupPanels.checkedAt("diagnostics") || "미측정";
      const summary = lastDiagnosticsPayload?.redacted_support_summary
        ? Object.assign({ checked_at: checkedAt }, lastDiagnosticsPayload.redacted_support_summary)
        : {
            checked_at: checkedAt,
            engine: "pure-rust-axum",
            redacted: true,
            secrets_included: false,
            dsn_included: false
          };
      const copyMsg = "마스킹된 지원 진단 요약을 클립보드에 복사했습니다 (시크릿·DSN 제외).";
      copyTextWithFeedback(ev.currentTarget, JSON.stringify(summary, null, 2), copyMsg);
      window.fdaiAnnounce?.(copyMsg);
    });
    function filterMemory(opts) {
      const sc = document.getElementById("slMemoryScope")?.value || "all";
      const exp = document.getElementById("slMemoryExpiryFilter")?.value || "all";
      const rawQ = (document.getElementById("slMemorySearch")?.value || "").trim();
      const q = rawQ.toLowerCase();
      if (!opts?.skipUrlSync && getActivePanelId() === "settings-memory") {
        const patch = {
          scope: sc === "all" ? "" : sc,
          expiry: exp === "all" ? "" : exp,
          q: rawQ
        };
        if (window.FdaiUrlState && typeof window.FdaiUrlState.set === "function") {
          window.FdaiUrlState.set(patch, { push: false });
        } else {
          syncSettingsQueryParam(patch, { push: false });
        }
      }
      window.fdaiMemoryScreen.drawNotes();
    }
    document.getElementById("slMemoryScope")?.addEventListener("change", () => filterMemory());
    document.getElementById("slMemoryExpiryFilter")?.addEventListener("change", () => filterMemory());
    document.getElementById("slMemorySearch")?.addEventListener("input", debounce(() => filterMemory(), 220));
    document.getElementById("slMemoryResetBtn")?.addEventListener("click", () => {
      const s = document.getElementById("slMemoryScope"), e = document.getElementById("slMemoryExpiryFilter"), q = document.getElementById("slMemorySearch");
      if (s) s.value = "all";
      if (e) e.value = "all";
      if (q) q.value = "";
      filterMemory();
      toast(tx("검색어와 필터를 지웠습니다.", "Search and filters cleared."));
    });

    // Event delegation so both server-hydrated and initial memory rows work identically.
    document.getElementById("slMemoryList")?.addEventListener("click", (ev) => {
      const extendBtn = ev.target?.closest?.("[data-mem-extend]");
      if (extendBtn) {
        runWithSubmitLock(extendBtn, async () => {
          const row = extendBtn.closest("[data-mem-row]");
          const memId = row?.getAttribute("data-mem-id");
          if (!memId) {
            toast(tx("메모를 찾지 못했습니다. 화면을 새로 고쳐 주세요.", "The note was not found. Reload the screen."));
            return;
          }
          const res = await callSettingsApi("/api/v1/settings/memory/extend", "POST", { memory_id: memId, extend_days: 14 });
          if (!res.ok) {
            toast(tx("메모 기한을 연장하지 못했습니다. 잠시 후 다시 시도해 주세요.", "The note could not be extended. Please try again in a moment."));
            return;
          }
          if (!res.data?.persisted) {
            toast(tx("읽기 전용이라 연장하지 않았습니다.", "Nothing was extended because the console is read-only."));
            return;
          }
          panelHydratedAt.delete("settings-memory");
          await hydrateMemoryPanel();
          toast(tx("메모 기한을 14일 연장했습니다.", "The note is kept 14 days longer."));
        });
        return;
      }
      const delAskBtn = ev.target?.closest?.("[data-mem-del-ask]");
      if (delAskBtn) {
        delAskBtn.hidden = true;
        const c = delAskBtn.parentElement?.querySelector("[data-mem-del-confirm]");
        if (c) {
          c.hidden = false;
          c.querySelector("[data-mem-del-yes]")?.focus();
        }
        return;
      }
      const delNoBtn = ev.target?.closest?.("[data-mem-del-no]");
      if (delNoBtn) {
        const c = delNoBtn.closest("[data-mem-del-confirm]");
        if (c) c.hidden = true;
        const ask = c?.parentElement?.querySelector("[data-mem-del-ask]");
        if (ask) ask.hidden = false;
        return;
      }
      const delYesBtn = ev.target?.closest?.("[data-mem-del-yes]");
      if (delYesBtn) {
        runWithSubmitLock(delYesBtn, async () => {
          const row = delYesBtn.closest("[data-mem-row]");
          const memId = row?.getAttribute("data-mem-id");
          if (!memId) {
            toast(tx("메모를 찾지 못했습니다. 화면을 새로 고쳐 주세요.", "The note was not found. Reload the screen."));
            return;
          }
          const res = await callSettingsApi("/api/v1/settings/memory/delete", "POST", { memory_id: memId, confirmed: true });
          if (!res.ok) {
            toast(tx("메모를 삭제하지 못했습니다. 잠시 후 다시 시도해 주세요.", "The note could not be deleted. Please try again in a moment."));
            return;
          }
          if (!res.data?.persisted) {
            toast(tx("읽기 전용이라 삭제하지 않았습니다.", "Nothing was deleted because the console is read-only."));
            return;
          }
          panelHydratedAt.delete("settings-memory");
          await hydrateMemoryPanel();
          toast(tx("메모를 삭제했습니다.", "The note was deleted."));
        });
      }
    });

    // Memory retention & safety confirmation modal
    let lastMemModalTrigger = null;
    function openMemoryModal(trigger) {
      const modal = document.getElementById("slMemoryConfirmModal");
      if (!modal) return;
      lastMemModalTrigger = trigger || document.activeElement;
      modal.hidden = false;
      document.getElementById("slMemModalConfirmBtn")?.focus();
    }
    function closeMemoryModal() {
      const modal = document.getElementById("slMemoryConfirmModal");
      if (!modal || modal.hidden) return;
      modal.hidden = true;
      if (lastMemModalTrigger && typeof lastMemModalTrigger.focus === "function") {
        lastMemModalTrigger.focus();
      }
    }
    document.getElementById("slMemoryPolicyModalBtn")?.addEventListener("click", (ev) => openMemoryModal(ev.currentTarget));
    document.getElementById("slMemModalCloseBtn")?.addEventListener("click", closeMemoryModal);
    document.getElementById("slMemModalCancelBtn")?.addEventListener("click", closeMemoryModal);
    document.getElementById("slMemModalConfirmBtn")?.addEventListener("click", () => {
      closeMemoryModal();
      
    });
    document.getElementById("slMemoryConfirmModal")?.addEventListener("click", (ev) => {
      if (ev.target === ev.currentTarget) closeMemoryModal();
    });
    document.addEventListener("keydown", (ev) => {
      const modal = document.getElementById("slMemoryConfirmModal");
      if (!modal || modal.hidden) return;
      if (ev.key === "Escape") {
        closeMemoryModal();
        return;
      }
      if (ev.key === "Tab") {
        const focusables = Array.from(modal.querySelectorAll('button:not([disabled]), [href], input:not([disabled]), select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex="-1"])'))
          .filter((el) => !el.hidden && el.offsetParent !== null);
        if (focusables.length === 0) return;
        const first = focusables[0];
        const last = focusables[focusables.length - 1];
        if (ev.shiftKey && (document.activeElement === first || !modal.contains(document.activeElement))) {
          ev.preventDefault();
          last.focus();
        } else if (!ev.shiftKey && (document.activeElement === last || !modal.contains(document.activeElement))) {
          ev.preventDefault();
          first.focus();
        }
      }
    });

    // --- Live PostgreSQL Hydration (XSS-safe DOM creation only) ---
    function isMeasuredResp(res) {
      return Boolean(res && res.ok && res.data && (res.data.measurement_status === "measured" || res.data.measurement_state === "measured"));
    }

    function setControlInitial(el, val) {
      if (!el || val == null) return;
      const str = String(val);
      if (el.tagName === "SELECT") {
        const hasOpt = Array.from(el.options).some((o) => o.value === str);
        if (!hasOpt && str) {
          const opt = document.createElement("option");
          opt.value = str;
          opt.textContent = str;
          el.appendChild(opt);
        }
      }
      el.setAttribute("data-initial-value", str);
      if (document.activeElement !== el) {
        el.value = str;
      }
    }

    function setSwitchInitial(el, checked) {
      if (!el || typeof checked !== "boolean") return;
      el.setAttribute("data-initial-checked", String(checked));
      if (document.activeElement !== el) {
        el.setAttribute("aria-checked", String(checked));
      }
    }

    function isFormPanelDirty(panelKey) {
      const panel = document.querySelector(`[data-sl-form-panel="${panelKey}"]`);
      const bar = panel?.querySelector("[data-sl-dirty-bar]");
      return Boolean(bar && !bar.hidden);
    }

    function replaceSelectOptions(sel, items, selectedValue) {
      if (!sel) return;
      const frag = document.createDocumentFragment();
      items.forEach(({ value, label }) => {
        const opt = document.createElement("option");
        opt.value = String(value);
        opt.textContent = String(label);
        frag.appendChild(opt);
      });
      sel.replaceChildren(frag);
      const target = selectedValue != null ? String(selectedValue) : (items[0] ? String(items[0].value) : "");
      sel.value = target;
      sel.setAttribute("data-initial-value", target);
    }

    // A failed read is said once above the screen; while a read runs the screen shows its own skeletons.
    function renderGeneralUnmeasured(reason) {
      window.fdaiPeoplePanels.notice("slGeneralStatusBadge", reason === READING ? "" : tx("계정에 저장한 설정을 불러오지 못했습니다. 이 브라우저의 설정으로 보여 드립니다.", "The settings saved to your account could not be loaded. This browser's settings are shown."));
    }

    function renderModelsUnmeasured(reason) {
      const loading = reason === READING;
      if (!loading) window.fdaiPeoplePanels.fail("models", { message: reason }, () => hydrateModelsPanel());
      if (!isFormPanelDirty("settings-models") && !window.fdaiPeoplePanels.data("models")) {
        const label = loading ? tx("불러오는 중", "Loading") : tx("불러오지 못함", "Could not be loaded");
        ["slNarratorSelect", "slT2Primary", "slT2Secondary"].forEach((id) => replaceSelectOptions(document.getElementById(id), [{ value: "", label }], ""));
      }
      const panel = document.querySelector('[data-sl-form-panel="settings-models"]');
      if (panel) evaluateFormPanel(panel);
    }

    function renderIamUnmeasured(res) {
      if (res === READING) return; // the screen shows its own skeleton
      const status = Number(res?.status) || 0;
      window.fdaiPeoplePanels.fail("iam", { status: status >= 400 ? status : 0 }, () => hydrateIamPanel());
    }

    function renderIntegrationsUnmeasured(res) {
      if (res === READING) return; // the screen shows its own skeleton
      const P = window.fdaiPeoplePanels;
      P.fail("integrations", res, () => hydrateIntegrationsPanel());
      if (P.data("integrations")) return;
      const missing = tx("확인하지 못함", "Not checked");
      document.getElementById("slWebhookList")?.replaceChildren(P.parts().state("error", { title: tx("등록한 웹훅을 불러오지 못했습니다", "The registered webhooks could not be loaded") }));
      ["slEmailLoginSub", "slOcrLocalSub", "slOcrAzureSub"].forEach((id) => { const node = document.getElementById(id); if (node) node.textContent = missing; });
      if (!isFormPanelDirty("settings-integrations")) setControlInitial(document.getElementById("slCustomEmailInput"), "");
    }

    // The read is still running.
    const READING = "실측 조회 중";

    // Show every field as not measured until the live reads answer.
    function applyLiveUnmeasuredBaseline() {
      renderGeneralUnmeasured(READING);
      renderModelsUnmeasured(READING);
      renderIamUnmeasured(READING);
      renderIntegrationsUnmeasured(READING);
    }

    async function hydrateGeneralPanel() {
      const res = await callSettingsApi("/api/v1/settings/general", "GET");
      if (res?.aborted) return null;
      if (!isMeasuredResp(res) || !res.data.data) {
        renderGeneralUnmeasured(res.data?.reason || "서버 미연결");
        return res.data;
      }
      if (typeof res.data.db_writes_allowed === "boolean") {
        syncReadonlyPills(res.data.db_writes_allowed);
      }
      const d = res.data.data;
      window.fdaiPeoplePanels.notice("slGeneralStatusBadge", "");
      if (isFormPanelDirty("settings-general")) return res.data;
      const localPrefs = window.fdaiV1Prefs?.get?.() || {};
      if (!localPrefs.lang && (d.locale === "ko" || d.locale === "en")) {
        setControlInitial(document.getElementById("slLocaleSelect"), d.locale);
        window.fdaiV1I18n?.apply?.(d.locale);
      }
      setControlInitial(document.getElementById("slAnswerDetail"), d.answer_detail);
      setControlInitial(document.getElementById("slAnswerFormat"), d.answer_format);
      setControlInitial(document.getElementById("slTzInput"), d.timezone);
      if (d.browser_preferences) {
        if (typeof localPrefs.reducedMotion !== "boolean") setSwitchInitial(document.getElementById("slReducedMotionSwitch"), d.browser_preferences.reduced_motion);
        if (typeof localPrefs.collapseChatTrace !== "boolean") setSwitchInitial(document.getElementById("slCollapseTraceSwitch"), d.browser_preferences.collapse_chat_trace);
        if (typeof localPrefs.showTokenUsage !== "boolean") setSwitchInitial(document.getElementById("slShowTokenSwitch"), d.browser_preferences.show_token_usage);
        if (typeof localPrefs.captureModelTrace !== "boolean") setSwitchInitial(document.getElementById("slCaptureTraceSwitch"), d.browser_preferences.capture_model_trace);
      }
      applyBrowserPrefsToControls();
      const panel = document.querySelector('[data-sl-form-panel="settings-general"]');
      if (panel) evaluateFormPanel(panel);
      if (pendingDeepLinkItemId) applyDeepLinkSelection(pendingDeepLinkItemId, { fromPulse: false });
      return res.data;
    }

    async function hydrateEnvironmentPanel(opts) {
      const fromPulse = Boolean(opts?.fromPulse);
      const res = await callSettingsApi("/api/v1/settings/environment", "GET");
      if (res?.aborted) return null;
      if (!isMeasuredResp(res) || !res.data.data) {
        if (fromPulse) return null;
        window.fdaiSetupPanels.fail("environment", { status: res.status }, () => hydrateEnvironmentPanel());
        return res.data;
      }
      window.fdaiSetupPanels.set("environment", res.data);
      return res.data;
    }

