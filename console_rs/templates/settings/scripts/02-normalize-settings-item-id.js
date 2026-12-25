    function normalizeSettingsItemId(itemId) {
      return String(itemId || "").trim().toLowerCase()
        .replace(/^(?:general|collector|lifecycle|model-policy|model|policy|actor|user|steward|iam-req|azure-group|human-role|iam-policy|integration|service|infra|memory-scope|memory|retention)[:-]/, "");
    }

    function findSettingsDeepLinkItem(panel, targetId) {
      const items = Array.from(panel.querySelectorAll("[data-sl-item-id]"));
      const aliases = (el) => [el.getAttribute("data-sl-item-id"), ...(el.getAttribute("data-sl-item-aliases") || "").split("\n")].filter(Boolean);
      const unique = (matches) => matches.length === 1 ? matches[0] : null;
      const exact = items.filter((el) => aliases(el).some((id) => id === targetId));
      if (exact.length) return unique(exact);
      const normalized = normalizeSettingsItemId(targetId);
      const equivalent = items.filter((el) => aliases(el).some((id) => normalizeSettingsItemId(id) === normalized));
      if (equivalent.length) return unique(equivalent);
      // Match complete token sequences only; never pick the first of multiple deployments.
      const tokens = normalized.split(/[^a-z0-9]+/).filter(Boolean);
      if (!tokens.length || normalized.length < 3) return null;
      const matches = items.filter((el) => aliases(el).some((id) => {
        const parts = normalizeSettingsItemId(id).split(/[^a-z0-9]+/).filter(Boolean);
        return parts.some((_, start) => tokens.every((token, offset) => parts[start + offset] === token));
      }));
      return unique(matches);
    }

    function applyDeepLinkSelection(rawItemId, opts = {}) {
      if (opts?.fromPulse) return false;
      let targetId = String(rawItemId || "").trim().toLowerCase();
      if (!targetId) return false;
      if (targetId === "general:display") targetId = "general:theme";
      else if (targetId === "general:preferences") targetId = "general:answer-detail";
      const activePanel = document.querySelector(".panel-view[data-panel-id]:not([hidden])");
      if (!activePanel) return false;
      const activePanelId = activePanel.getAttribute("data-panel-id") || getActivePanelId();
      const dedupeKey = `${activePanelId}::${targetId}`;
      if (!opts?.force && appliedDeepLinkKeys.has(dedupeKey)) {
        pendingDeepLinkItemId = null;
        return true;
      }
      const el = findSettingsDeepLinkItem(activePanel, targetId);
      if (!el) return false;
      const subpanel = el.closest("[data-iam-subpanel]");
      if (subpanel) {
        activateIamSubtab(subpanel.getAttribute("data-iam-subpanel"), { skipPersist: true, skipUrlSync: true });
      } else if (targetId.startsWith("actor:") || targetId.startsWith("user:")) {
        activateIamSubtab("iam-actors", { skipPersist: true, skipUrlSync: true });
      } else if (targetId.startsWith("steward:")) {
        activateIamSubtab("iam-assignments", { skipPersist: true, skipUrlSync: true });
      } else if (targetId.startsWith("iam-req:")) {
        activateIamSubtab("iam-requests", { skipPersist: true, skipUrlSync: true });
      } else if (targetId.startsWith("azure-group:") || targetId.startsWith("human-role:")) {
        activateIamSubtab("iam-azure", { skipPersist: true, skipUrlSync: true });
      } else if (targetId.startsWith("iam-policy:")) {
        activateIamSubtab("iam-matrix", { skipPersist: true, skipUrlSync: true });
      } else if (targetId.startsWith("service:")) {
        const disc = document.getElementById("slDiagServicesDisclosure");
        if (disc) disc.open = true;
      }
      // R044: Automatically expand any enclosing <details> disclosure (e.g., human-role table, JSON policy)
      let anc = el.closest("details");
      while (anc) {
        anc.open = true;
        anc = anc.parentElement ? anc.parentElement.closest("details") : null;
      }
      // Consume once so background re-hydrations never re-open the drawer
      appliedDeepLinkKeys.add(dedupeKey);
      pendingDeepLinkItemId = null;
      const rawItemExact = (el.getAttribute("data-sl-item-id") || targetId).trim();
      const suppressed = isSettingsChatOpen()
        || (typeof window.fdaiIsDeepLinkInspectorSuppressed === "function"
          && (window.fdaiIsDeepLinkInspectorSuppressed(activePanelId, rawItemExact)
            || window.fdaiIsDeepLinkInspectorSuppressed(activePanelId, targetId)));
      if (suppressed) {
        markSelectedElement(el);
        return true;
      }
      openSettingsItemDrawer(el, { focus: true, push: false, auto: true, source: "deeplink" });
      return true;
    }

    // R055: Open floating detail drawer ONLY on genuine inspectable .sl-selectable rows/cards (never ordinary form rows)
    document.addEventListener("click", (ev) => {
      if (window.getSelection && window.getSelection().toString().trim().length > 0) return;
      const itemEl = ev.target?.closest?.(".panel-view[data-panel-id] .sl-selectable[data-sl-item-id]");
      if (!itemEl) return;
      const interactive = ev.target?.closest?.("button, a, input, select, textarea, label, summary, [role='switch'], .seg-group, .sl-inline-confirm, .toolbar-inline, pre, .cs-code-block, .sl-url-code");
      if (interactive && itemEl.contains(interactive)) return;
      // Only block .disc-body when it is nested INSIDE the selectable item (e.g., collector error details),
      // never when the selectable rows themselves live inside a <details><div class="disc-body"> (e.g., diagnostics 6-service table, IAM human-role table).
      const discBody = ev.target?.closest?.(".disc-body");
      if (discBody && itemEl.contains(discBody)) return;
      openSettingsItemDrawer(itemEl, { focus: false, push: true, userGesture: true, source: "user" });
    });
    document.addEventListener("keydown", (ev) => {
      if (ev.key !== "Enter" && ev.key !== " ") return;
      const interactive = ev.target?.closest?.("button, a, input, select, textarea, label, summary, [role='switch'], .seg-group, .sl-inline-confirm");
      if (interactive) return;
      const itemEl = ev.target?.closest?.(".panel-view[data-panel-id] .sl-selectable[data-sl-item-id]");
      if (!itemEl || ev.target !== itemEl) return;
      ev.preventDefault();
      openSettingsItemDrawer(itemEl, { focus: false, push: true, userGesture: true, source: "user" });
    });

    function getHashTab() {
      const path = location.pathname.replace(/\/+$/, "");
      const legacyTab = location.hash.match(/tab=([a-z0-9-]+)/i)?.[1] || "";
      if (path === "/settings/provision") {
        const view = (new URLSearchParams(location.search).get("view") || "").trim().toLowerCase();
        if (view === "onboarding") return "settings-scope";
      }
      if (path === "/settings" && !legacyTab) {
        const params = new URLSearchParams(location.search);
        return inferPanelFromItemId(params.get("item")) || (getIamSubtabFromUrl() ? "settings-iam" : "");
      }
      if (typeof window.fdaiResolvePanelFromLocation === "function") {
        return window.fdaiResolvePanelFromLocation() || "";
      }
      if (path.startsWith("/settings/")) return `settings-${path.slice("/settings/".length)}`;
      return legacyTab;
    }

    function normalizeSettingsPanelUrl(panelId, replace, preserveSearch) {
      let queryStr = "";
      if (preserveSearch) {
        if (panelId === "settings-scope") {
          const sp = new URLSearchParams(location.search);
          if ((sp.get("view") || "").trim().toLowerCase() === "onboarding") {
            sp.delete("view");
          }
          const cleaned = sp.toString();
          queryStr = cleaned ? `?${cleaned}` : "";
        } else {
          queryStr = location.search;
        }
      } else {
        const ret = new URLSearchParams(location.search).get("return");
        if (ret) {
          const p = new URLSearchParams();
          p.set("return", ret);
          queryStr = `?${p.toString()}`;
        }
      }
      const nextUrl = settingsPanelUrl(panelId) + queryStr;
      if (`${location.pathname}${location.search}${location.hash}` === nextUrl) return;
      if (replace) history.replaceState({ panelId }, "", nextUrl);
      else history.pushState({ panelId }, "", nextUrl);
    }

    function restorePanelViewStateFromUrl(panelId) {
      const params = new URLSearchParams(location.search);
      if (panelId === "settings-iam") {
        const urlSubtab = getIamSubtabFromUrl();
        activateIamSubtab(urlSubtab || "iam-actors", { skipUrlSync: true, skipPersist: true });
        if (params.has("subtab") && urlSubtab) {
          syncSettingsQueryParam({ tab: urlSubtab === "iam-actors" ? "" : urlSubtab, subtab: "" }, { push: false });
        }
        const roleEl = document.getElementById("slIamRoleFilter");
        const searchEl = document.getElementById("slIamUserSearch");
        const urlRole = (params.get("role") || "").trim();
        const urlQ = params.get("q") || "";
        if (roleEl) {
          roleEl.value = Array.from(roleEl.options).some((o) => o.value === urlRole) ? urlRole : "all";
        }
        if (searchEl) searchEl.value = urlQ;
        applyIamRoleFilter({ skipUrlSync: true });
      } else if (panelId === "settings-environment") {
        const f = document.getElementById("slCollectorFilter");
        const s = document.getElementById("slCollectorSearch");
        const urlCol = (params.get("collector") || "").trim();
        const urlQ = params.get("q") || "";
        if (f) {
          f.value = Array.from(f.options).some((o) => o.value === urlCol) ? urlCol : "all";
        }
        if (s) s.value = urlQ;
        filterCollectors({ skipUrlSync: true });
      } else if (panelId === "settings-provision") {
        window.fdaiSettingsProvision?.syncFromUrl?.();
      } else if (panelId === "settings-integrations") {
        const preview = (params.get("preview") || "").trim().toLowerCase();
        if (typeof activateEmailPreviewMode === "function") {
          activateEmailPreviewMode(preview === "text" ? "text" : "html", { skipUrlSync: true });
        }
        window.fdaiSettingsDelivery?.syncFromUrl?.();
      } else if (panelId === "settings-memory") {
        const scEl = document.getElementById("slMemoryScope");
        const expEl = document.getElementById("slMemoryExpiryFilter");
        const qEl = document.getElementById("slMemorySearch");
        const urlScope = (params.get("scope") || "").trim();
        const urlExp = (params.get("expiry") || "").trim();
        const urlQ = params.get("q") || "";
        if (scEl) {
          scEl.value = Array.from(scEl.options).some((o) => o.value === urlScope) ? urlScope : "all";
        }
        if (expEl) {
          expEl.value = Array.from(expEl.options).some((o) => o.value === urlExp) ? urlExp : "all";
        }
        if (qEl) qEl.value = urlQ;
        if (typeof filterMemory === "function") filterMemory({ skipUrlSync: true });
      } else if (panelId === "settings-models") {
        const authEl = document.getElementById("slArmAuthMode");
        const urlAuth = (params.get("auth") || "").trim();
        if (authEl) {
          authEl.value = Array.from(authEl.options).some((o) => o.value === urlAuth) ? urlAuth : "signed_in_user";
        }
      }
    }

    function getActivePanelId() {
      const visible = document.querySelector(".panel-view[data-panel-id]:not([hidden])");
      return visible ? visible.getAttribute("data-panel-id") : "settings-general";
    }

    function hasOpenDirtyBar() {
      const active = document.querySelector(".panel-view[data-panel-id]:not([hidden])");
      const bar = active?.querySelector("[data-sl-dirty-bar]");
      return Boolean(bar && !bar.hidden);
    }

    function ensureReadableTier() {
      const main = document.getElementById("fdaiMain") || document.querySelector(".main-canvas");
      if (main) main.setAttribute("data-layout-tier", "readable");
    }

    function syncScopeChrome() {
      ensureReadableTier();
      document.querySelectorAll("[data-settings-scope]").forEach((btn) => {
        const on = btn.getAttribute("data-settings-scope") === "settings";
        btn.classList.toggle("is-active", on);
        btn.setAttribute("aria-selected", String(on));
      });
    }

    function activateLocalPanel(pid) {
      cancelSettingsConfirmation?.();
      if (LAB_IDS.has(pid)) {
        routeToLabs(pid);
        return pid;
      }
      hideRevealedWebhookUrls();
      const views = document.querySelectorAll(".panel-view[data-panel-id]");
      if (!views.length) return "settings-general";
      let target = SETTINGS_IDS.has(pid) && !window.fdaiIsPanelDisabled?.(pid)
        ? document.querySelector(`.panel-view[data-panel-id="${pid}"]`)
        : null;
      if (!target) {
        target = document.querySelector('.panel-view[data-panel-id="settings-general"]') || views[0];
      }
      const resolvedId = target.getAttribute("data-panel-id") || "settings-general";
      const metaKo = getPanelMetaKo(resolvedId, target);
      const title = metaKo.title;
      const summary = metaKo.summary;
      views.forEach((v) => { v.hidden = v !== target; });
      document.querySelectorAll("#slUnifiedNav [data-sl-nav], .settings-nav [data-sl-nav]").forEach((nb) => {
        const on = nb.getAttribute("data-sl-nav") === resolvedId;
        nb.classList.toggle("is-active", on);
        if (on) nb.setAttribute("aria-current", "page");
        else nb.removeAttribute("aria-current");
      });
      const titleEl = document.getElementById("activePanelTitle");
      const subEl = document.getElementById("activePanelSubtitle");
      const badgeEl = document.getElementById("chatCtxBadge");
      const inspCtx = document.getElementById("chatInspContext");
      const inspSum = document.getElementById("chatInspSummary");
      if (titleEl) titleEl.textContent = title;
      if (subEl && summary) subEl.textContent = summary;
      const ctxText = `설정 / ${title}`;
      if (badgeEl) badgeEl.textContent = ctxText;
      if (inspCtx) inspCtx.textContent = ctxText;
      if (inspSum && summary) inspSum.textContent = `${title} 컨텍스트 요약: ${summary} (정책 위반 0건 · 조회 전용)`;
      syncScopeChrome();
      syncSettingsChatContext(null);
      // R059: Reset scroll to top on panel switch (unless focusing a deep-linked item) so sticky nav aligns cleanly
      if (!pendingDeepLinkItemId) {
        const mc = document.querySelector(".main-canvas");
        if (mc && mc.scrollTop > 0) mc.scrollTop = 0;
      }
      if (typeof hydratePanelById === "function") {
        hydratePanelById(resolvedId).catch(() => {});
      }
      return resolvedId;
    }

    const RETURN_URL_STORAGE_KEY = "fdai-last-non-settings-url";
    function sanitizeReturnUrl(raw) {
      if (!raw || typeof raw !== "string") return "";
      const trimmed = raw.trim();
      if (!trimmed) return "";
      try {
        const parsed = new URL(trimmed, location.origin);
        if (parsed.origin !== location.origin) return "";
        const p = parsed.pathname || "/";
        if (!p.startsWith("/") || /^\/[\t\r\n]*[\\/]/.test(p)) return "";
        if (p === "/settings" || p.startsWith("/settings/")) return "";
        const safeHash = parsed.hash && !parsed.hash.startsWith("#tab=") ? parsed.hash : "";
        return `${p}${parsed.search}${safeHash}`;
      } catch (_e) {
        return "";
      }
    }
    function recordSettingsReturnUrl() {
      try {
        const qReturn = sanitizeReturnUrl(new URLSearchParams(location.search).get("return") || "");
        if (qReturn) {
          sessionStorage.setItem(RETURN_URL_STORAGE_KEY, qReturn);
          return;
        }
        const refReturn = sanitizeReturnUrl(document.referrer || "");
        if (refReturn) {
          sessionStorage.setItem(RETURN_URL_STORAGE_KEY, refReturn);
        }
      } catch (_e) { window.__fdaiReportDiag?.("settings", _e); }
    }
    function resolveSettingsReturnUrl() {
      try {
        const qReturn = sanitizeReturnUrl(new URLSearchParams(location.search).get("return") || "");
        if (qReturn) return qReturn;
        const stored = sanitizeReturnUrl(sessionStorage.getItem(RETURN_URL_STORAGE_KEY) || "");
        if (stored) return stored;
      } catch (_e) { window.__fdaiReportDiag?.("settings", _e); }
      const refReturn = sanitizeReturnUrl(document.referrer || "");
      return refReturn || "/overview/dashboard";
    }

    let pendingNavTarget = null;
    function showUnsavedPrompt(mode) {
      const prompt = document.getElementById("slUnsavedPrompt");
      const msgEl = document.getElementById("slUnsavedPromptMsg");
      const goBtn = document.getElementById("slDiscardAndGoBtn");
      const isClose = mode === "close";
      const msgKo = isClose
        ? "저장되지 않은 설정 변경 사항이 있습니다. 변경을 취소하고 설정을 닫을까요?"
        : "저장되지 않은 설정 변경 사항이 있습니다. 변경을 취소하고 이동할까요?";
      const btnKo = isClose ? "변경 취소 후 닫기" : "변경 취소 후 이동";
      if (msgEl) msgEl.textContent = window.fdaiV1I18n?.t ? window.fdaiV1I18n.t(msgKo) : msgKo;
      if (goBtn) goBtn.textContent = window.fdaiV1I18n?.t ? window.fdaiV1I18n.t(btnKo) : btnKo;
      if (prompt) {
        prompt.hidden = false;
        document.getElementById("slStayHereBtn")?.focus();
      }
    }
    function closeSettingsView(force) {
      if (!force && hasOpenDirtyBar()) {
        pendingNavTarget = "__close_settings__";
        showUnsavedPrompt("close");
        return;
      }
      pendingNavTarget = null;
      const prompt = document.getElementById("slUnsavedPrompt");
      if (prompt) prompt.hidden = true;
      window.location.assign(resolveSettingsReturnUrl());
    }
    function navigateToPanel(pid, force) {
      if (!pid) return;
      if (pid === "__close_settings__") {
        closeSettingsView(force);
        return;
      }
      if (!force && pid !== getActivePanelId() && hasOpenDirtyBar()) {
        pendingNavTarget = pid;
        showUnsavedPrompt("navigate");
        return;
      }
      pendingNavTarget = null;
      const prompt = document.getElementById("slUnsavedPrompt");
      if (prompt) prompt.hidden = true;
      if (LAB_IDS.has(pid)) {
        routeToLabs(pid);
        return;
      }
      const prevPid = getActivePanelId();
      const resolved = activateLocalPanel(pid);
      if (resolved !== prevPid) {
        markSelectedElement(null);
        pendingDeepLinkItemId = null;
        if (typeof window.fdaiCloseFloatingDrawer === "function") {
          window.fdaiCloseFloatingDrawer(false);
        }
      }
      const normalizingRoot = location.pathname.replace(/\/+$/, "") === "/settings";
      normalizeSettingsPanelUrl(resolved, normalizingRoot, normalizingRoot || resolved === prevPid);
    }

    // Intercept lab switches in capture phase before shared shell listeners run.
    document.addEventListener("click", (e) => {
      const scopeBtn = e.target?.closest?.("[data-settings-scope]");
      if (scopeBtn) {
        const sc = scopeBtn.getAttribute("data-settings-scope");
        if (sc === "labs") {
          e.preventDefault();
          e.stopImmediatePropagation();
          navigateToPanel("labs", false);
          return;
        }
        if (sc === "settings") {
          e.preventDefault();
          e.stopImmediatePropagation();
          syncScopeChrome();
          return;
        }
      }
      const expLink = e.target?.closest?.("[data-exp-panel]");
      if (expLink) {
        const pid = expLink.getAttribute("data-exp-panel");
        if (pid && LAB_IDS.has(pid)) {
          e.preventDefault();
          e.stopImmediatePropagation();
          navigateToPanel(pid, false);
          return;
        }
        if (pid && SETTINGS_IDS.has(pid) && hasOpenDirtyBar() && pid !== getActivePanelId()) {
          e.preventDefault();
          e.stopImmediatePropagation();
          navigateToPanel(pid, false);
          return;
        }
      }
    }, true);

    document.getElementById("slStayHereBtn")?.addEventListener("click", () => {
      pendingNavTarget = null;
      const prompt = document.getElementById("slUnsavedPrompt");
      if (prompt) prompt.hidden = true;
    });
    document.getElementById("slDiscardAndGoBtn")?.addEventListener("click", () => {
      const nextTarget = pendingNavTarget;
      const active = document.querySelector(".panel-view[data-panel-id]:not([hidden])");
      active?.querySelector("[data-sl-reset]")?.click();
      navigateToPanel(nextTarget, true);
    });
    // Event delegation: replaces 72 individual [data-sl-nav] click listeners with 1 delegated handler
    document.addEventListener("click", (ev) => {
      const btn = ev.target?.closest?.("[data-sl-nav]");
      if (!btn) return;
      const targetPid = btn.getAttribute("data-sl-nav");
      const currentPid = getActivePanelId();
      const wasSame = Boolean(targetPid && targetPid === currentPid);
      navigateToPanel(targetPid, false);
      if (targetPid && SETTINGS_IDS.has(targetPid) && wasSame) {
        const activePanel = document.querySelector(`.panel-view[data-panel-id="${targetPid}"]`);
        const panelTitle = getPanelMetaKo(targetPid, activePanel).title;
        if (targetPid === "settings-models") syncT2PairStatus();
        if (typeof hydratePanelById === "function") {
          hydratePanelById(targetPid, { force: true }).catch(() => {});
        }
        toast(`${panelTitle} 탭 활성 · 실측 데이터 최신화 (${nowTime()})`);
      }
    });

    // Unified sidebar category filter
    const navFilterInput = document.getElementById("slNavFilterInput");
    function filterSettingsNav() {
      const nav = document.getElementById("slUnifiedNav");
      if (!nav) return;
      const q = (navFilterInput?.value || "").trim().toLowerCase();
      const btns = Array.from(nav.querySelectorAll("[data-sl-nav]:not([data-edition-hidden])"));
      const visibleGroups = new Set();
      let visCount = 0;
      btns.forEach((btn) => {
        const text = `${btn.textContent || ""} ${btn.getAttribute("data-sl-keywords") || ""}`.toLowerCase();
        const show = !q || text.includes(q);
        btn.hidden = !show;
        if (show) {
          visCount += 1;
          const grp = btn.getAttribute("data-sl-nav-group");
          if (grp) visibleGroups.add(grp);
        }
      });
      nav.querySelectorAll(".settings-nav-section-lbl[data-sl-nav-group]").forEach((lbl) => {
        lbl.hidden = Boolean(q) && !visibleGroups.has(lbl.getAttribute("data-sl-nav-group"));
      });
      const emptyEl = document.getElementById("slNavFilterEmpty");
      if (emptyEl) emptyEl.hidden = visCount > 0;
      const countEl = document.getElementById("slNavFilterCount");
      if (countEl) {
        if (q) {
          countEl.hidden = false;
          countEl.textContent = `${visCount} / ${btns.length}개`;
        } else {
          countEl.hidden = true;
          countEl.textContent = "";
        }
      }
    }
    navFilterInput?.addEventListener("input", filterSettingsNav);
    navFilterInput?.addEventListener("keydown", (ev) => {
      if (ev.key === "Escape" && navFilterInput.value) {
        ev.preventDefault();
        ev.stopPropagation();
        navFilterInput.value = "";
        filterSettingsNav();
      }
    });

    document.getElementById("slCloseSettingsBtn")?.addEventListener("click", () => {
      closeOpenFloatDrawerSilently();
      closeSettingsView(false);
    });

    // Coalesce burst attribute mutations (8 panels toggling hidden simultaneously) into 1 rAF frame
    let panelObserverRaf = 0;
    const panelObserver = new MutationObserver(() => {
      if (panelObserverRaf) return;
      panelObserverRaf = window.requestAnimationFrame(() => {
        panelObserverRaf = 0;
        syncScopeChrome();
      });
    });
    document.querySelectorAll(".panel-view[data-panel-id]").forEach((el) => {
      panelObserver.observe(el, { attributes: true, attributeFilter: ["hidden"] });
    });
    window.addEventListener("hashchange", () => {
      const tab = getHashTab();
      if (LAB_IDS.has(tab)) {
        routeToLabs(tab);
        return;
      }
      if (SETTINGS_IDS.has(tab)) activateLocalPanel(tab);
      else syncScopeChrome();
    });

    function syncGeneralDerived() {
      const tzInput = document.getElementById("slTzInput");
      const tz = (tzInput?.value || "").trim();
      const hrRaw = Number(document.getElementById("slBriefingHour")?.value ?? 9);
      const tzHint = document.getElementById("slTzHint");
      const validTz = isValidIanaTz(tz);
      if (tzInput) {
        tzInput.setAttribute("aria-invalid", String(!validTz));
        tzInput.classList.toggle("sl-input-invalid", !validTz);
      }
      if (tzHint) {
        tzHint.classList.toggle("sl-hint-err", !validTz);
        tzHint.textContent = validTz
          ? `유효한 표준 시간대입니다 (${tz}).`
          : "유효한 국제 표준 시간대(예: Asia/Seoul, UTC, America/New_York)를 입력해야 저장할 수 있습니다.";
      }
      const hrInput = document.getElementById("slBriefingHour");
      const prev = document.getElementById("slBriefingPreview");
      const validHr = hrInput ? (hrInput.value !== "" && Number.isInteger(hrRaw) && hrRaw >= 0 && hrRaw <= 23) : (Number.isInteger(hrRaw) && hrRaw >= 0 && hrRaw <= 23);
      if (hrInput) {
        hrInput.setAttribute("aria-invalid", String(!validHr));
        hrInput.classList.toggle("sl-input-invalid", !validHr);
      }
      const hh = validHr ? String(hrRaw).padStart(2, "0") : "--";
      if (prev) {
        prev.classList.toggle("sl-hint-err", !validHr);
        prev.textContent = validHr
          ? `예상 실행: 매일 ${hh}:00 (${validTz ? tz : "시간대 확인 필요"})`
          : "일일 브리핑 시각은 0~23 사이 정수를 입력해야 저장할 수 있습니다.";
      }
      return validTz && validHr;
    }

    function syncT2PairStatus() {
      const pVal = (document.getElementById("slT2Primary")?.value || "").trim();
      const sVal = (document.getElementById("slT2Secondary")?.value || "").trim();
      const p = pVal.includes(":") ? pVal.split(":")[0] : "";
      const s = sVal.includes(":") ? sVal.split(":")[0] : "";
      const el = document.getElementById("slT2PairStatus");
      if (!pVal || !sVal) {
        if (el) {
          el.classList.remove("sl-hint-err");
          el.textContent = !pVal && !sVal
            ? "미측정: T2 주 추론 모델 및 독립 교차 검증기가 할당되지 않았습니다."
            : "미구성: T2 독립 교차 검증기(서로 다른 공급자)가 아직 할당되지 않았습니다.";
        }
        return false;
      }
      const distinct = Boolean(p && s && p !== s);
      if (el) {
        el.classList.toggle("sl-hint-err", !distinct);
        el.textContent = distinct
          ? `공급자 분리 충족: ${p} != ${s} · 콘솔에서 직접 활성화되지 않으며 PR 초안으로 반영됩니다.`
          : "경고: 주 추론 모델과 독립 검증 모델은 서로 다른 공급자를 선택해야 저장할 수 있습니다.";
      }
      return distinct;
    }

    let customEmailTouched = false;
    function syncEmailRecipientPreview() {
      const line = document.getElementById("slEmailRecipientLine");
      const customChecked = document.querySelector('input[name="slEmailMode"][value="custom"]')?.checked;
      const customVal = (document.getElementById("slCustomEmailInput")?.value || "").trim();
      const loginVal = (document.getElementById("slEmailLoginSub")?.textContent || "").trim() || "로그인 계정";
      const recipientText = customChecked
        ? (customVal ? `${customVal} (직접 지정)` : "직접 지정 이메일 입력 대기")
        : `${loginVal} (로그인 계정)`;
      if (line) line.textContent = `수신 대상: ${recipientText}`;
      const prevPre = document.querySelector("#slEmailPreviewText pre");
      if (prevPre) {
        const raw = prevPre.textContent || "";
        const toLine = `To: ${recipientText}`;
        if (/^To: .*/m.test(raw)) {
          prevPre.textContent = raw.replace(/^To: .*/m, toLine);
        } else if (raw.trim()) {
          prevPre.textContent = `${toLine}\n${raw}`;
        }
        enhanceSettingsCode(document.getElementById("slEmailPreviewText"));
      }
    }

    function updateRuntimeRiskSummary() {
      const el = document.getElementById("slRuntimeRiskSummary");
      if (!el) return;
      const parts = [];
      const profSel = document.getElementById("slAutonomyProfile");
      if (profSel && String(profSel.value) !== String(profSel.getAttribute("data-initial-value") ?? "")) {
        const initVal = profSel.getAttribute("data-initial-value") || "";
        const initLbl = Array.from(profSel.options).find((o) => o.value === initVal)?.textContent || initVal;
        const curLbl = profSel.selectedOptions?.[0]?.textContent || profSel.value;
        parts.push(`자율성 프로필: ${initLbl} → ${curLbl}`);
      }
      const expSel = document.getElementById("slApprovalExpiry");
      if (expSel && String(expSel.value) !== String(expSel.getAttribute("data-initial-value") ?? "")) {
        const initVal = expSel.getAttribute("data-initial-value") || "";
        parts.push(`승인 만료 시간: ${initVal}분 → ${expSel.value}분`);
      }
      el.textContent = parts.length > 0
        ? `변경 요약: ${parts.join(" · ")}`
        : "현재 자율성 프로필과 승인 만료 시간도 함께 저장합니다. 고영향 설정이 포함되면 명시적인 확인이 필요합니다.";
    }

    function syncNavDirtyIndicator(panelKey, isDirty) {
      if (!panelKey) return;
      document.querySelectorAll(`[data-sl-nav-dirty="${panelKey}"]`).forEach((dot) => {
        dot.hidden = !isDirty;
      });
    }

    function isT2PairDirty() {
      const p = document.getElementById("slT2Primary");
      const s = document.getElementById("slT2Secondary");
      const pDirty = p && String(p.value) !== String(p.getAttribute("data-initial-value") ?? "");
      const sDirty = s && String(s.value) !== String(s.getAttribute("data-initial-value") ?? "");
      return Boolean(pDirty || sDirty);
    }

    function evaluateFormPanel(panel) {
      if (panel.getAttribute("data-sl-form-panel") === "settings-runtime") enhanceSettingsCode();
      let dirtyCount = 0;
      let highImpactDirty = false;
      let invalid = false;

      panel.querySelectorAll("[data-sl-switch]").forEach((sw) => {
        if ((sw.getAttribute("aria-checked") === "true") !== (sw.getAttribute("data-initial-checked") === "true")) dirtyCount += 1;
      });
      panel.querySelectorAll("[data-sl-control]").forEach((ctrl) => {
        if (ctrl.type === "radio") {
          if (ctrl.checked !== (ctrl.getAttribute("data-initial-checked") === "true")) dirtyCount += 1;
          ctrl.closest(".sl-radio-card")?.classList.toggle("is-selected", ctrl.checked);
        } else {
          if (String(ctrl.value) !== String(ctrl.getAttribute("data-initial-value") ?? "")) {
            dirtyCount += 1;
            if (ctrl.getAttribute("data-high-impact") === "true") highImpactDirty = true;
          }
          if (ctrl.id === "slRuntimeJson") {
            const st = document.getElementById("slJsonStatus");
            let jsonErrMsg = "";
            try {
              const rawText = String(ctrl.value || "");
              if (new TextEncoder().encode(rawText).length > 4096) {
                jsonErrMsg = "정책 JSON 크기는 4096바이트를 초과할 수 없습니다.";
              } else {
                const parsed = JSON.parse(rawText);
                if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) {
                  jsonErrMsg = "JSON 형식을 확인해 주세요. 중괄호 { }로 감싼 객체여야 저장할 수 있습니다.";
                } else {
                  let keysSeen = 0;
                  const walkPolicy = (v, depth) => {
                    if (depth > 4) return "정책 JSON 중첩 깊이는 최대 4단계까지 허용됩니다.";
                    if (Array.isArray(v)) {
                      if (v.length > 32) return "정책 JSON 배열 항목은 최대 32개까지 허용됩니다.";
                      for (const item of v) {
                        const err = walkPolicy(item, depth + 1);
                        if (err) return err;
                      }
                    } else if (v && typeof v === "object") {
                      for (const k of Object.keys(v)) {
                        keysSeen += 1;
                        if (keysSeen > 32) return "정책 JSON 키 개수는 최대 32개까지 허용됩니다.";
                        if (k === "__proto__" || k === "constructor" || k === "prototype") {
                          return "허용되지 않는 예약 키(__proto__/constructor/prototype)가 포함되어 있습니다.";
                        }
                        if (/[\x00-\x1F\x7F]/.test(k)) return "정책 JSON 키에 제어 문자가 포함되어 있습니다.";
                        const err = walkPolicy(v[k], depth + 1);
                        if (err) return err;
                      }
                    } else if (typeof v === "string" && (v.length > 256 || /[\x00-\x1F\x7F]/.test(v))) {
                      return "정책 JSON 문자열 값이 너무 길거나 제어 문자가 포함되어 있습니다.";
                    }
                    return "";
                  };
                  jsonErrMsg = walkPolicy(parsed, 0);
                }
              }
            } catch (_err) {
              jsonErrMsg = "JSON 형식을 확인해 주세요. 중괄호 { }로 감싼 객체여야 저장할 수 있습니다.";
            }
            const jsonOk = !jsonErrMsg;
            ctrl.setAttribute("aria-invalid", String(!jsonOk));
            ctrl.classList.toggle("sl-input-invalid", !jsonOk);
            if (jsonOk) {
              if (st) {
                st.classList.remove("sl-hint-err");
                st.textContent = "JSON 구문 유효 · 정적 안전 규칙 검증 통과";
              }
            } else {
              invalid = true;
              const disc = document.getElementById("slRuntimeJsonDisclosure");
              if (disc) disc.open = true;
              if (st) {
                st.classList.add("sl-hint-err");
                st.textContent = jsonErrMsg;
              }
            }
          }
        }
      });

      const panelKey = panel.getAttribute("data-sl-form-panel");
      if (panelKey === "settings-general") {
        if (!syncGeneralDerived()) invalid = true;
      }
      if (panelKey === "settings-models") {
        const pairOk = syncT2PairStatus();
        // Only block save when T2 pair itself was edited, so T1 narrator & deterministic routing remain saveable even if T2 verifier is unassigned.
        if (isT2PairDirty() && !pairOk) invalid = true;
      }
      if (panelKey === "settings-runtime") {
        const tb = document.getElementById("slTurnBudget");
        const tbHint = document.getElementById("slTurnBudgetHint");
        if (tb) {
          const v = Number(tb.value);
          const ok = tb.value !== "" && Number.isInteger(v) && v >= 10 && v <= 300;
          tb.setAttribute("aria-invalid", String(!ok));
          tb.classList.toggle("sl-input-invalid", !ok);
          if (tbHint) {
            tbHint.classList.toggle("sl-hint-err", !ok);
            tbHint.textContent = ok
              ? "환경 기본값: 30초 · 허용 범위 10~300초"
              : "조사 턴 예산은 10~300 사이 정수여야 저장할 수 있습니다.";
          }
          if (!ok) invalid = true;
        }
        const bc = document.getElementById("slBatchConcurrency");
        const bcHint = document.getElementById("slBatchConcHint");
        if (bc) {
          const v = Number(bc.value);
          const ok = bc.value !== "" && Number.isInteger(v) && v >= 1 && v <= 4;
          bc.setAttribute("aria-invalid", String(!ok));
          bc.classList.toggle("sl-input-invalid", !ok);
          if (bcHint) {
            bcHint.classList.toggle("sl-hint-err", !ok);
            bcHint.textContent = ok
              ? "환경 기본값: 2 · 폭주 방지를 위한 동시성 제한 (1~4)"
              : "배치 동시 실행 상한은 1~4 사이 정수여야 저장할 수 있습니다.";
          }
          if (!ok) invalid = true;
        }
        updateRuntimeRiskSummary();
      }
      if (panelKey === "settings-integrations") {
        const customChecked = document.querySelector('input[name="slEmailMode"][value="custom"]')?.checked;
        const emailInput = document.getElementById("slCustomEmailInput");
        const emailHint = document.getElementById("slCustomEmailHint");
        if (emailInput) {
          const v = (emailInput.value || "").trim();
          const emailOk = !customChecked || /^[^\s@]+@[^\s@]+\.[^\s@]+$/.test(v);
          const showErr = !emailOk && (customEmailTouched || v.length > 0);
          emailInput.setAttribute("aria-invalid", String(showErr));
          emailInput.classList.toggle("sl-input-invalid", showErr);
          if (emailHint) {
            const savedEmail = panel.dataset.lastSavedEmail || "";
            const savedAt = panel.dataset.lastSavedAt || "";
            const isSavedMatch = customChecked && emailOk && v && v === savedEmail && Boolean(savedAt);
            emailHint.classList.toggle("sl-hint-err", showErr);
            emailHint.style.color = isSavedMatch ? "var(--sig-live)" : "";
            emailHint.style.fontWeight = isSavedMatch ? "600" : "";
            const rawHint = showErr
              ? "올바른 이메일 주소 형식(예: oncall@company.com)을 입력하세요."
              : (isSavedMatch
                  ? `✓ 저장됨 · ${savedAt} (${v})`
                  : (customChecked && !v
                      ? "전용 온콜 이메일 주소를 입력하면 자동으로 저장됩니다."
                      : "수신할 이메일 주소를 입력하면 저장 버튼 없이 자동으로 저장 및 미리보기에 반영됩니다."));
            emailHint.textContent = window.fdaiV1I18n?.t ? window.fdaiV1I18n.t(rawHint) : rawHint;
          }
          if (!emailOk) invalid = true;
        }
        syncEmailRecipientPreview();
      }

      const radioChanged = Array.from(panel.querySelectorAll('input[type="radio"][data-sl-control]'))
        .filter((r) => r.checked !== (r.getAttribute("data-initial-checked") === "true")).length;
      if (radioChanged >= 2) dirtyCount -= Math.floor(radioChanged / 2);

      const bar = panel.querySelector("[data-sl-dirty-bar]");
      const badge = panel.querySelector("[data-sl-dirty-badge]");
      const txt = panel.querySelector("[data-sl-dirty-text]");
      const saveBtn = panel.querySelector("[data-sl-save]");
      const isAutoSave = panel.getAttribute("data-sl-autosave") === "true";
      let riskBlocked = false;

      if (panel.getAttribute("data-sl-requires-risk-ack") === "true") {
        const profile = document.getElementById("slAutonomyProfile")?.value;
        const expiry = document.getElementById("slApprovalExpiry")?.value;
        if (dirtyCount > 0 && profile && expiry) {
          highImpactDirty = highImpactDirty
            || !["multi-operator-shadow", "standard-shadow"].includes(profile)
            || Number(expiry) !== 15;
        }
        const riskBox = document.getElementById("slRuntimeRiskBox");
        const ack = document.getElementById("slRuntimeRiskAck");
        if (riskBox) riskBox.hidden = !highImpactDirty;
        if (!highImpactDirty && ack) ack.checked = false;
        riskBlocked = highImpactDirty && !ack?.checked;
        if (saveBtn) saveBtn.disabled = dirtyCount === 0 || invalid || riskBlocked;
      } else if (saveBtn) {
        saveBtn.disabled = dirtyCount === 0 || invalid;
      }

      const showDirtyBar = dirtyCount > 0 && (!isAutoSave || highImpactDirty || (isLiveMode() && dbWritesAllowed === false));
      if (bar) bar.hidden = !showDirtyBar;
      if (badge) badge.textContent = `${dirtyCount}건 변경`;
      if (txt) txt.textContent = `저장되지 않은 변경 ${dirtyCount}건이 있습니다.`;
      syncNavDirtyIndicator(panelKey, dirtyCount > 0);
      syncReadonlyPills();
      if (window.fdaiUnsavedGuard) {
        const anyDirty = dirtyCount > 0 || Array.from(document.querySelectorAll("[data-sl-nav-dirty]")).some((d) => !d.hidden);
        if (anyDirty) window.fdaiUnsavedGuard.markDirty?.("settings");
        else window.fdaiUnsavedGuard.clear?.("settings");
      }

      if (isAutoSave && dirtyCount > 0) {
        if (invalid) {
          setPanelAutoSaveStatus(panel, "warn", "입력 확인 필요");
        } else if (riskBlocked) {
          setPanelAutoSaveStatus(panel, "warn", "위험 확인 필요");
        }
      }
      return { dirtyCount, invalid, highImpactDirty, riskBlocked };
    }

    function setPanelAutoSaveStatus(panel, tone, text) {
      if (!panel) return;
      panel.querySelectorAll("[data-sl-autosave-status]").forEach((el) => {
        el.dataset.slStatusKo = String(text ?? "");
        const out = window.fdaiV1I18n && typeof window.fdaiV1I18n.t === "function"
          ? window.fdaiV1I18n.t(text)
          : text;
        el.textContent = out;
        el.classList.toggle("sl-hint-err", tone === "error" || tone === "warn");
        el.style.color = tone === "saved" ? "var(--sig-live)" : "";
        el.style.fontWeight = tone === "saved" ? "650" : "";
      });
    }

    function capturePanelControlSnapshot(panel) {
      const switches = new Map();
      const controls = new Map();
      if (!panel) return { switches, controls };
      panel.querySelectorAll("[data-sl-switch]").forEach((sw) => {
        switches.set(sw, sw.getAttribute("aria-checked") || "false");
      });
      panel.querySelectorAll("[data-sl-control]").forEach((ctrl) => {
        controls.set(ctrl, ctrl.type === "radio" ? Boolean(ctrl.checked) : String(ctrl.value));
      });
      return { switches, controls };
    }

    function commitPanelInitials(panel, sentSnapshot) {
      if (!panel) return;
      if (sentSnapshot) {
        sentSnapshot.switches.forEach((checkedStr, sw) => {
          if (panel.contains(sw)) sw.setAttribute("data-initial-checked", checkedStr);
        });
        sentSnapshot.controls.forEach((val, ctrl) => {
          if (!panel.contains(ctrl)) return;
          if (ctrl.type === "radio") ctrl.setAttribute("data-initial-checked", String(val));
          else ctrl.setAttribute("data-initial-value", String(val));
        });
      } else {
        panel.querySelectorAll("[data-sl-switch]").forEach((sw) => {
          sw.setAttribute("data-initial-checked", sw.getAttribute("aria-checked") || "false");
        });
        panel.querySelectorAll("[data-sl-control]").forEach((ctrl) => {
          if (ctrl.type === "radio") ctrl.setAttribute("data-initial-checked", String(ctrl.checked));
          else ctrl.setAttribute("data-initial-value", String(ctrl.value));
        });
      }
      const postEval = evaluateFormPanel(panel);
      if (panel.getAttribute("data-sl-form-panel") === "settings-runtime" && postEval.dirtyCount === 0) {
        const ack = document.getElementById("slRuntimeRiskAck");
        if (ack) ack.checked = false;
      }
    }

    // Immediate browser-scope preference persistence (`window.fdaiV1Prefs`)
    let browserSavedHintTimer = null;
    function flashBrowserSavedHint(previewMsg) {
      const hint = document.getElementById("slBrowserSavedHint");
      if (!hint) return;
      hint.textContent = previewMsg || "브라우저에 저장됨";
      hint.hidden = false;
      if (browserSavedHintTimer) window.clearTimeout(browserSavedHintTimer);
      browserSavedHintTimer = window.setTimeout(() => { hint.hidden = true; }, 2200);
    }

    function applyBrowserPrefsToControls() {
      const prefs = window.fdaiV1Prefs?.get?.() || {};
      const langSel = document.getElementById("slLocaleSelect");
      if (langSel && (prefs.lang === "ko" || prefs.lang === "en")) {
        langSel.value = prefs.lang;
      }
      // R089: Honor OS prefers-reduced-motion when browser pref has not been explicitly saved
      const osReduced = Boolean(window.matchMedia && window.matchMedia("(prefers-reduced-motion: reduce)").matches);
      const effectiveReduced = typeof prefs.reducedMotion === "boolean" ? prefs.reducedMotion : osReduced;
      if (effectiveReduced) document.documentElement.setAttribute("data-reduced-motion", "true");
      else document.documentElement.removeAttribute("data-reduced-motion");
      const swMap = [
        ["slReducedMotionSwitch", "reducedMotion", effectiveReduced],
        ["slCollapseTraceSwitch", "collapseChatTrace", prefs.collapseChatTrace],
        ["slShowTokenSwitch", "showTokenUsage", prefs.showTokenUsage],
        ["slCaptureTraceSwitch", "captureModelTrace", prefs.captureModelTrace]
      ];
      swMap.forEach(([id, _key, val]) => {
        const sw = document.getElementById(id);
        if (sw && typeof val === "boolean") {
          sw.setAttribute("aria-checked", String(val));
        }
      });
    }
    if (window.matchMedia) {
      const rmQuery = window.matchMedia("(prefers-reduced-motion: reduce)");
      if (typeof rmQuery.addEventListener === "function") {
        rmQuery.addEventListener("change", applyBrowserPrefsToControls);
      }
    }

    document.querySelectorAll("[data-sl-browser-pref]").forEach((el) => {
      const key = el.getAttribute("data-sl-browser-pref");
      if (!key) return;
      if (el.getAttribute("role") === "switch") {
        el.addEventListener("click", () => {
          const next = el.getAttribute("aria-checked") !== "true";
          el.setAttribute("aria-checked", String(next));
          if (window.fdaiV1Prefs?.set) window.fdaiV1Prefs.set({ [key]: next });
          flashBrowserSavedHint();
          if (key === "reducedMotion") {
            toast(`모션 축소가 ${next ? "활성화" : "해제"}되어 이 브라우저에 즉시 적용되었습니다.`);
          }
        });
      } else {
        el.addEventListener("change", () => {
          const val = el.value;
          if (window.fdaiV1Prefs?.set) window.fdaiV1Prefs.set({ [key]: val });
          if (key === "lang" && window.fdaiV1I18n?.apply) {
            window.fdaiV1I18n.apply(val);
          }
          flashBrowserSavedHint();
          if (key === "lang") {
            toast(
              val === "en"
                ? "Display language saved to this browser as English."
                : "표시 언어가 한국어로 브라우저에 저장되었습니다."
            );
          }
        });
      }
    });

    let lastSyncedTheme = null;
    function syncThemeButtonsFromDom() {
      const theme = document.documentElement.getAttribute("data-theme") === "dark" ? "dark" : "light";
      if (theme === lastSyncedTheme) return;
      lastSyncedTheme = theme;
      document.querySelectorAll("[data-sl-theme]").forEach((b) => {
        b.classList.toggle("is-active", b.getAttribute("data-sl-theme") === theme);
      });
      // R058: Keep global topbar theme toggle aria-pressed in sync with settings theme segment
      const globalBtn = document.getElementById("fdaiThemeToggle");
      if (globalBtn) globalBtn.setAttribute("aria-pressed", String(theme === "dark"));
    }
    window.addEventListener("fdai:browser-prefs-change", applyBrowserPrefsToControls);
    window.addEventListener("storage", (ev) => {
      if (ev.key === THEME_STORAGE_KEY) {
        const nextTheme = ev.newValue === "dark" ? "dark" : "light";
        if (nextTheme === "dark") document.documentElement.setAttribute("data-theme", "dark");
        else document.documentElement.removeAttribute("data-theme");
        lastSyncedTheme = null;
        syncThemeButtonsFromDom();
      } else if (ev.key === "fdai-console-browser-prefs") {
        applyBrowserPrefsToControls();
      }
    });
    const themeAttrObserver = new MutationObserver(syncThemeButtonsFromDom);
    themeAttrObserver.observe(document.documentElement, { attributes: true, attributeFilter: ["data-theme"] });

    // R048: 2-step inline confirmation before overwriting account settings with defaults
    document.getElementById("slGeneralDefaultsBtn")?.addEventListener("click", () => {
      const ask = document.getElementById("slGeneralDefaultsBtn");
      const conf = document.getElementById("slGeneralDefaultsConfirm");
      if (ask && conf) {
        ask.hidden = true;
        conf.hidden = false;
        document.getElementById("slGeneralDefaultsYesBtn")?.focus();
      }
    });
    document.getElementById("slGeneralDefaultsNoBtn")?.addEventListener("click", () => {
      const ask = document.getElementById("slGeneralDefaultsBtn");
      const conf = document.getElementById("slGeneralDefaultsConfirm");
      if (conf) conf.hidden = true;
      if (ask) { ask.hidden = false; ask.focus(); }
    });
    document.getElementById("slGeneralDefaultsYesBtn")?.addEventListener("click", () => {
      const ask = document.getElementById("slGeneralDefaultsBtn");
      const conf = document.getElementById("slGeneralDefaultsConfirm");
      if (conf) conf.hidden = true;
      if (ask) ask.hidden = false;
      const panel = document.querySelector('[data-sl-form-panel="settings-general"]');
      const setVal = (id, val) => { const e = document.getElementById(id); if (e) e.value = String(val); };
      setVal("slAnswerDetail", "standard");
      setVal("slAnswerFormat", "mixed");
      setVal("slTzInput", "Asia/Seoul");
      setVal("slBriefingHour", "9");
      document.getElementById("slOpeningBriefingSwitch")?.setAttribute("aria-checked", "true");
      document.getElementById("slShareLearnerSwitch")?.setAttribute("aria-checked", "false");
      if (panel) {
        evaluateFormPanel(panel);
        schedulePanelAutoSave(panel, 60);
      }
      toast("계정 설정을 기본값으로 복원하고 자동 저장합니다.");
    });

    document.getElementById("slFormatJsonBtn")?.addEventListener("click", () => {
      const ta = document.getElementById("slRuntimeJson");
      const panel = document.querySelector('[data-sl-form-panel="settings-runtime"]');
      if (!ta) return;
      try {
        const parsed = JSON.parse(ta.value);
        if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) throw new Error("object only");
        ta.value = JSON.stringify(parsed, null, 2);
        if (panel) evaluateFormPanel(panel);
        toast("정책 JSON을 보기 좋게 정렬했습니다.");
      } catch (_err) {
        toast("JSON 구문 오류가 있어 정렬할 수 없습니다.");
      }
    });

    const panelAutoSaveMeta = new WeakMap();
    function getAutoSaveMeta(panel) {
      let meta = panelAutoSaveMeta.get(panel);
      if (!meta) {
        meta = { inFlight: false, queued: false, timer: null, queuedTimer: null, seq: 0 };
        panelAutoSaveMeta.set(panel, meta);
      }
      return meta;
    }

    function cancelPanelAutoSave(panel) {
      if (!panel) return;
      const meta = getAutoSaveMeta(panel);
      if (meta.timer) {
        window.clearTimeout(meta.timer);
        meta.timer = null;
      }
      if (meta.queuedTimer) {
        window.clearTimeout(meta.queuedTimer);
        meta.queuedTimer = null;
      }
      meta.queued = false;
      meta.seq += 1;
    }

    function isPanelSaveInFlight(panelKey) {
      const panel = panelKey
        ? document.querySelector(`[data-sl-form-panel="${panelKey}"]`)
        : document.querySelector(".panel-view[data-panel-id]:not([hidden]) [data-sl-form-panel]");
      if (!panel) return false;
      const meta = panelAutoSaveMeta.get(panel);
      return Boolean(meta && (meta.inFlight || meta.timer || meta.queuedTimer));
    }

    async function persistSettingsPanel(panel, opts = {}) {
      if (!panel) return;
      const meta = getAutoSaveMeta(panel);
      if (meta.inFlight) {
        meta.queued = true;
        return;
      }
      const evalState = evaluateFormPanel(panel);
      if (opts.auto) {
        if (evalState.dirtyCount === 0 || evalState.invalid || evalState.riskBlocked) {
          return;
        }
      } else if (evalState.invalid || evalState.riskBlocked) {
        toast("입력 오류 또는 읽기 전용 제한을 확인한 뒤 저장할 수 있습니다.");
        return;
      }
      if (!isLiveMode()) {
        commitPanelInitials(panel);
        setPanelAutoSaveStatus(panel, "saved", "Sample 모드 · 화면에만 적용됨");
        if (!opts.auto) {
          const sampleLabel = panel.getAttribute("data-sl-form-label") || "설정";
          toast(`Sample 모드: ${sampleLabel} 변경 사항을 화면에만 반영했습니다.`);
        }
        return;
      }
      const sentSnapshot = capturePanelControlSnapshot(panel);
      const saveSeq = ++meta.seq;
      const modeAtStart = isLiveMode();
      meta.inFlight = true;
      meta.queued = false;
      const panelKey = panel.getAttribute("data-sl-form-panel");
      const label = panel.getAttribute("data-sl-form-label") || "설정";
      const triggerRetry = () => persistSettingsPanel(panel, { auto: false });
      clearPanelRecoveryError(panel);
      panel.setAttribute("aria-busy", "true");
      setPanelAutoSaveStatus(panel, "saving", "저장 중...");
      try {
        if (panelKey === "settings-general") {
          const payload = {
            locale: document.getElementById("slLocaleSelect")?.value || "ko",
            answer_detail: document.getElementById("slAnswerDetail")?.value || "standard",
            answer_format: document.getElementById("slAnswerFormat")?.value || "mixed",
            timezone: (document.getElementById("slTzInput")?.value || "Asia/Seoul").trim(),
            briefing_hour: Number(document.getElementById("slBriefingHour")?.value ?? 9),
            opening_briefing: document.getElementById("slOpeningBriefingSwitch")?.getAttribute("aria-checked") === "true",
            share_with_learner: document.getElementById("slShareLearnerSwitch")?.getAttribute("aria-checked") === "true",
            reduced_motion: document.getElementById("slReducedMotionSwitch")?.getAttribute("aria-checked") === "true",
            collapse_chat_trace: document.getElementById("slCollapseTraceSwitch")?.getAttribute("aria-checked") === "true",
            show_token_usage: document.getElementById("slShowTokenSwitch")?.getAttribute("aria-checked") === "true",
            capture_model_trace: document.getElementById("slCaptureTraceSwitch")?.getAttribute("aria-checked") === "true"
          };
          const res = await callSettingsApi("/api/v1/settings/general", "PATCH", payload);
          if (isLiveMode() !== modeAtStart || meta.seq !== saveSeq) return;
          if (!res.ok) {
            const errMsg = `일반 설정 저장 실패 (${res.status || "연결 오류"}): ${res.data?.message || "입력값 또는 서버 연결을 확인하세요."}`;
            setPanelAutoSaveStatus(panel, "error", "저장 실패 · 재시도 필요");
            showPanelRecoveryError(panel, errMsg, triggerRetry);
            toast(errMsg);
            return;
          }
          if (res.data?.persisted_upstream || res.data?.persisted) {
            commitPanelInitials(panel, sentSnapshot);
            setPanelAutoSaveStatus(panel, "saved", `✓ 저장됨 · ${nowTime()}`);
            if (payload.locale === "ko" || payload.locale === "en") {
              document.documentElement.lang = payload.locale;
              if (window.fdaiV1I18n && typeof window.fdaiV1I18n.setLang === "function") {
                window.fdaiV1I18n.setLang(payload.locale);
              }
              window.dispatchEvent(new CustomEvent("fdai:locale-change", { detail: { lang: payload.locale, source: "settings-general-save" } }));
            }
          } else {
            setPanelAutoSaveStatus(panel, "warn", "읽기 전용 보호 모드");
          }
          const suffix = res.data?.persisted_upstream
            ? "서버 반영 완료"
            : (res.data?.persisted ? "자동 저장 완료" : "검증 통과 (읽기 전용 보호 모드)");
          toast(`${label} ${suffix} · ${nowTime()}`);
          return;
        }
        if (panelKey === "settings-models") {
          const payload = {
            narrator_deployment: document.getElementById("slNarratorSelect")?.value || "auto",
            deterministic_first: document.getElementById("slDeterministicFirstSwitch")?.getAttribute("aria-checked") === "true"
          };
          const primary = document.getElementById("slT2Primary")?.value || "";
          const secondary = document.getElementById("slT2Secondary")?.value || "";
          if (isT2PairDirty() || (primary && secondary)) {
            payload.t2_primary = primary;
            payload.t2_secondary = secondary;
          }
          const res = await callSettingsApi("/api/v1/settings/models", "PATCH", payload);
          if (isLiveMode() !== modeAtStart || meta.seq !== saveSeq) return;
          if (!res.ok) {
            const errMsg = `AI 모델 설정 저장 차단 (${res.status || "연결 오류"}): ${res.data?.message || "입력값 또는 공급자 분리를 확인하세요."}`;
            setPanelAutoSaveStatus(panel, "error", "저장 차단 · 규칙 확인");
            showPanelRecoveryError(panel, errMsg, triggerRetry);
            toast(errMsg);
            return;
          }
          if (res.data?.persisted) {
            commitPanelInitials(panel, sentSnapshot);
            setPanelAutoSaveStatus(panel, "saved", `✓ 저장됨 · ${nowTime()}`);
          } else {
            setPanelAutoSaveStatus(panel, "warn", "읽기 전용 보호 모드");
          }
          const suffix = res.data?.persisted
            ? "자동 저장 완료"
            : "안전 규칙 검증 통과 (읽기 전용 보호 · PR 초안 전용)";
          toast(`${label} ${suffix} · ${nowTime()}`);
          return;
        }
        if (panelKey === "settings-runtime") {
          let policyObj = {};
          try {
            policyObj = JSON.parse(document.getElementById("slRuntimeJson")?.value || "{}");
          } catch (_e) {
            setPanelAutoSaveStatus(panel, "warn", "JSON 형식 확인 필요");
            toast("정책 JSON 형식을 확인하세요. 저장 요청을 보내지 않았습니다.");
            return;
          }
          const payload = {
            autonomy_profile: document.getElementById("slAutonomyProfile")?.value || "multi-operator-shadow",
            approval_expiry_min: Number(document.getElementById("slApprovalExpiry")?.value || 15),
            turn_budget_sec: Number(document.getElementById("slTurnBudget")?.value || 60),
            batch_concurrency: Number(document.getElementById("slBatchConcurrency")?.value || 2),
            availability_policy: policyObj,
            risk_acknowledged: Boolean(document.getElementById("slRuntimeRiskAck")?.checked)
          };
          const revision = panel.getAttribute("data-runtime-revision");
          if (revision !== null) payload.revision = Number(revision);
          const res = await callSettingsApi("/api/v1/settings/runtime", "PATCH", payload);
          if (isLiveMode() !== modeAtStart || meta.seq !== saveSeq) return;
          if (!res.ok) {
            const errMsg = `운영 정책 저장 거부 (${res.status || "연결 오류"}): ${res.data?.message || "고영향 변경 확인이 필요합니다."}`;
            setPanelAutoSaveStatus(panel, "error", "저장 거부 · 확인 필요");
            showPanelRecoveryError(panel, errMsg, triggerRetry);
            toast(errMsg);
            return;
          }
          if (res.data?.persisted_upstream || res.data?.persisted) {
            const nextRev = res.data?.data?.revision;
            if (Number.isSafeInteger(nextRev) && nextRev >= 0) {
              panel.setAttribute("data-runtime-revision", String(nextRev));
            }
            commitPanelInitials(panel, sentSnapshot);
            setPanelAutoSaveStatus(panel, "saved", `✓ 저장됨 · ${nowTime()}`);
          } else {
            setPanelAutoSaveStatus(panel, "warn", "읽기 전용 보호 모드");
          }
          const suffix = res.data?.persisted_upstream
            ? "정책 리비전 반영 완료"
            : (res.data?.persisted ? "자동 저장 완료" : "불변식·위험확인 검증 통과 (읽기 전용 보호)");
          toast(`${label} ${suffix} · ${nowTime()}`);
          if (window.fdaiNotifications && typeof window.fdaiNotifications.push === "function") {
            try {
              window.fdaiNotifications.push({
                level: res.data?.persisted_upstream || res.data?.persisted ? "info" : "warn",
                domain: "settings",
                title: "운영 정책 저장",
                message: `${payload.autonomy_profile} · ${suffix}`,
                at: new Date().toISOString()
              });
            } catch (_e) {
              window.__fdaiReportDiag?.("settings", _e);
            }
          }
          return;
        }
        if (panelKey === "settings-integrations") {
          const emailMode = document.querySelector('input[name="slEmailMode"]:checked')?.value || "login";
          const ocrProvider = document.querySelector('input[name="slOcrProvider"]:checked')?.value || "local_rust";
          const payload = {
            email_mode: emailMode,
            custom_email: emailMode === "custom" ? (document.getElementById("slCustomEmailInput")?.value || "").trim() : undefined,
            ocr_provider: ocrProvider
          };
          const res = await callSettingsApi("/api/v1/settings/integrations", "PATCH", payload);
          if (isLiveMode() !== modeAtStart || meta.seq !== saveSeq) return;
          if (!res.ok) {
            const errMsg = `외부 연동 설정 저장 실패 (${res.status || "연결 오류"}): ${res.data?.message || "입력값을 확인하세요."}`;
            setPanelAutoSaveStatus(panel, "error", "저장 실패 · 재시도 필요");
            showPanelRecoveryError(panel, errMsg, triggerRetry);
            toast(errMsg);
            return;
          }
          if (res.data?.persisted) {
            const ts = nowTime();
            panel.dataset.lastSavedAt = ts;
            panel.dataset.lastSavedEmail = emailMode === "custom" ? (payload.custom_email || "") : "";
            commitPanelInitials(panel, sentSnapshot);
            setPanelAutoSaveStatus(panel, "saved", `✓ 저장됨 · ${ts}`);
          } else {
            setPanelAutoSaveStatus(panel, "warn", "읽기 전용 보호 모드");
          }
          const suffix = res.data?.persisted ? "자동 저장 완료" : "검증 통과 (시크릿 미노출 · 읽기 전용 보호)";
          toast(`${label} ${suffix} · ${nowTime()}`);
          return;
        }
        toast(`${label} 저장 경로가 등록되어 있지 않습니다. 요청을 보내지 않았습니다.`);
      } finally {
        panel.setAttribute("aria-busy", "false");
        meta.inFlight = false;
        if (meta.queued && isLiveMode() === modeAtStart && meta.seq === saveSeq) {
          meta.queued = false;
          if (meta.queuedTimer) window.clearTimeout(meta.queuedTimer);
          meta.queuedTimer = window.setTimeout(() => {
            meta.queuedTimer = null;
            persistSettingsPanel(panel, { auto: true });
          }, 80);
        }
      }
    }

    function schedulePanelAutoSave(panel, delayMs = 180) {
      if (!panel || panel.getAttribute("data-sl-autosave") !== "true") return;
      const meta = getAutoSaveMeta(panel);
      if (meta.timer) window.clearTimeout(meta.timer);
      const run = () => {
        meta.timer = null;
        persistSettingsPanel(panel, { auto: true });
      };
      if (delayMs <= 0) run();
      else meta.timer = window.setTimeout(run, delayMs);
    }

    document.querySelectorAll("[data-sl-form-panel]").forEach((panel) => {
      const panelKey = panel.getAttribute("data-sl-form-panel");
      const debouncedEval = debounce(() => {
        evaluateFormPanel(panel);
        schedulePanelAutoSave(panel, 450);
      }, 220);
      panel.querySelectorAll("[data-sl-switch]").forEach((sw) => {
        sw.addEventListener("click", () => {
          sw.setAttribute("aria-checked", String(sw.getAttribute("aria-checked") !== "true"));
          evaluateFormPanel(panel);
          schedulePanelAutoSave(panel, 120);
        });
      });
      panel.querySelectorAll("[data-sl-control]").forEach((ctrl) => {
        const isTextual = ctrl.tagName === "TEXTAREA" || (ctrl.tagName === "INPUT" && ctrl.type !== "radio" && ctrl.type !== "checkbox");
        const immediateHandler = () => {
          if (ctrl.id === "slCustomEmailInput") customEmailTouched = true;
          evaluateFormPanel(panel);
          schedulePanelAutoSave(panel, isTextual ? 0 : 120);
        };
        const inputHandler = isTextual
          ? () => {
              if (ctrl.id === "slCustomEmailInput") customEmailTouched = true;
              debouncedEval();
            }
          : immediateHandler;
        ctrl.addEventListener("input", inputHandler);
        ctrl.addEventListener("change", immediateHandler);
        if (isTextual) {
          ctrl.addEventListener("blur", immediateHandler);
          ctrl.addEventListener("keydown", (ev) => {
            if (ev.key === "Enter" && ctrl.tagName !== "TEXTAREA") {
              ev.preventDefault();
              immediateHandler();
            }
          });
        }
      });
      panel.querySelector("[data-sl-reset]")?.addEventListener("click", () => {
        cancelPanelAutoSave(panel);
        customEmailTouched = false;
        clearPanelRecoveryError(panel);
        panel.querySelectorAll("[data-sl-switch]").forEach((sw) => {
          sw.setAttribute("aria-checked", sw.getAttribute("data-initial-checked") || "false");
        });
        panel.querySelectorAll("[data-sl-control]").forEach((ctrl) => {
          if (ctrl.type === "radio") {
            ctrl.checked = ctrl.getAttribute("data-initial-checked") === "true";
            ctrl.closest(".sl-radio-card")?.classList.toggle("is-selected", ctrl.checked);
          } else {
            ctrl.value = ctrl.getAttribute("data-initial-value") ?? "";
          }
        });
        if (panelKey === "settings-runtime") {
          const ack = document.getElementById("slRuntimeRiskAck");
          if (ack) ack.checked = false;
        } else if (panelKey === "settings-integrations") {
          delete panel.dataset.lastSavedAt;
          delete panel.dataset.lastSavedEmail;
          syncCustomEmailVisibility();
        } else if (panelKey === "settings-general") {
          syncGeneralDerived();
        } else if (panelKey === "settings-models") {
          syncT2PairStatus();
        }
        evaluateFormPanel(panel);
        setPanelAutoSaveStatus(panel, "idle", "변경 시 자동 저장");
        toast(`${panel.getAttribute("data-sl-form-label")} 변경 사항을 원래 값으로 되돌렸습니다.`);
      });
      const saveBtnEl = panel.querySelector("[data-sl-save]");
      saveBtnEl?.addEventListener("click", () => runWithSubmitLock(saveBtnEl, () => persistSettingsPanel(panel, { auto: false })));
    });

    document.getElementById("slRuntimeRiskAck")?.addEventListener("change", (ev) => {
      const panel = document.querySelector('[data-sl-form-panel="settings-runtime"]');
      if (!panel) return;
      const st = evaluateFormPanel(panel);
      if (ev.currentTarget?.checked && st.dirtyCount > 0 && !st.invalid && !st.riskBlocked) {
        schedulePanelAutoSave(panel, 120);
      }
    });

    document.querySelectorAll("[data-sl-theme]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const rawMode = btn.getAttribute("data-sl-theme") || "light";
        const mode = rawMode === "dark" ? "dark" : (rawMode === "system" ? "system" : "light");
        const resolved = mode === "system"
          ? (window.matchMedia && window.matchMedia("(prefers-color-scheme: dark)").matches ? "dark" : "light")
          : mode;
        lastSyncedTheme = resolved;
        document.querySelectorAll("[data-sl-theme]").forEach((b) => b.classList.toggle("is-active", b === btn));
        if (typeof window.fdaiSetTheme === "function") {
          window.fdaiSetTheme(mode);
        } else if (resolved === "dark") {
          document.documentElement.setAttribute("data-theme", "dark");
          try { localStorage.setItem(THEME_STORAGE_KEY, mode); } catch (_e) { window.__fdaiReportDiag?.("settings", _e); }
        } else {
          document.documentElement.removeAttribute("data-theme");
          try { localStorage.setItem(THEME_STORAGE_KEY, mode); } catch (_e) { window.__fdaiReportDiag?.("settings", _e); }
        }
        const globalBtn = document.getElementById("fdaiThemeToggle");
        if (globalBtn) globalBtn.setAttribute("aria-pressed", String(resolved === "dark"));
        window.dispatchEvent(new CustomEvent("fdai:theme-change", { detail: { theme: resolved, preference: mode } }));
        const label = mode === "dark" ? "다크" : (mode === "system" ? "시스템" : "라이트");
        const msg = `테마가 ${label} 모드로 즉시 적용되었습니다.`;
        flashBrowserSavedHint(msg);
        window.fdaiAnnounce?.(msg);
        toast(`테마가 ${label} 모드로 전환되었습니다.`);
      });
    });

    function syncDensityButtonsFromDom() {
      const app = document.getElementById("fdaiShellRoot") || document.querySelector(".console-app");
      const cur = app?.getAttribute("data-density") === "compact" ? "compact" : "comfortable";
      document.querySelectorAll("[data-sl-density]").forEach((b) => {
        b.classList.toggle("is-active", b.getAttribute("data-sl-density") === cur);
      });
    }
    document.querySelectorAll("[data-sl-density]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const target = btn.getAttribute("data-sl-density") === "compact" ? "compact" : "comfortable";
        const app = document.getElementById("fdaiShellRoot") || document.querySelector(".console-app");
        const cur = app?.getAttribute("data-density") === "compact" ? "compact" : "comfortable";
        if (target !== cur && typeof window.fdaiToggleDensity === "function") {
          window.fdaiToggleDensity();
        } else if (app) {
          if (target === "compact") app.setAttribute("data-density", "compact");
          else app.removeAttribute("data-density");
        }
        syncDensityButtonsFromDom();
        const msg = `보기 밀도가 ${target === "compact" ? "조밀" : "기본"} 모드로 즉시 적용되었습니다.`;
        flashBrowserSavedHint(msg);
        window.fdaiAnnounce?.(msg);
        toast(`보기 밀도가 ${target === "compact" ? "조밀" : "기본"} 모드로 전환되었습니다.`);
      });
    });
    ["slIamUserSubject", "slIamStewardId", "slIamReqReason"].forEach((id) => {
      document.getElementById(id)?.addEventListener("input", (ev) => {
        const val = (ev.currentTarget?.value || "").trim();
        if (val) window.fdaiUnsavedGuard?.markDirty?.("settings-iam");
        else window.fdaiUnsavedGuard?.clear?.("settings-iam");
      });
    });
    syncDensityButtonsFromDom();

    document.getElementById("slTzInput")?.addEventListener("input", () => {
      syncGeneralDerived();
    });
    document.getElementById("slBriefingHour")?.addEventListener("input", () => {
      syncGeneralDerived();
    });

