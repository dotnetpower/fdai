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
      let target = SETTINGS_IDS.has(pid)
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
        if (!p.startsWith("/") || p.startsWith("//")) return "";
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
      if (msgEl) msgEl.textContent = window.fdaiV4I18n?.t ? window.fdaiV4I18n.t(msgKo) : msgKo;
      if (goBtn) goBtn.textContent = window.fdaiV4I18n?.t ? window.fdaiV4I18n.t(btnKo) : btnKo;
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
      const btns = Array.from(nav.querySelectorAll("[data-sl-nav]"));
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
            emailHint.textContent = window.fdaiV4I18n?.t ? window.fdaiV4I18n.t(rawHint) : rawHint;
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
        const out = window.fdaiV4I18n && typeof window.fdaiV4I18n.t === "function"
          ? window.fdaiV4I18n.t(text)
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

    // Immediate browser-scope preference persistence (`window.fdaiV4Prefs`)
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
      const prefs = window.fdaiV4Prefs?.get?.() || {};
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
          if (window.fdaiV4Prefs?.set) window.fdaiV4Prefs.set({ [key]: next });
          flashBrowserSavedHint();
          if (key === "reducedMotion") {
            toast(`모션 축소가 ${next ? "활성화" : "해제"}되어 이 브라우저에 즉시 적용되었습니다.`);
          }
        });
      } else {
        el.addEventListener("change", () => {
          const val = el.value;
          if (window.fdaiV4Prefs?.set) window.fdaiV4Prefs.set({ [key]: val });
          if (key === "lang" && window.fdaiV4I18n?.apply) {
            window.fdaiV4I18n.apply(val);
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
          const res = await callSettingsApi("/api/v4/settings/general", "PATCH", payload);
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
              if (window.fdaiV4I18n && typeof window.fdaiV4I18n.setLang === "function") {
                window.fdaiV4I18n.setLang(payload.locale);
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
          const res = await callSettingsApi("/api/v4/settings/models", "PATCH", payload);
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
          const res = await callSettingsApi("/api/v4/settings/runtime", "PATCH", payload);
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
          const res = await callSettingsApi("/api/v4/settings/integrations", "PATCH", payload);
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

    let slCollectorExpanded = false;
    function filterCollectors(opts) {
      const q = (document.getElementById("slCollectorSearch")?.value || "").trim().toLowerCase();
      const rawQ = (document.getElementById("slCollectorSearch")?.value || "").trim();
      const st = document.getElementById("slCollectorFilter")?.value || "all";
      const rows = Array.from(document.querySelectorAll("[data-collector-row]"));
      const isFiltering = Boolean(q) || st !== "all";
      let vis = 0;
      let liveMatched = 0;
      let collapsedLive = 0;
      const LIVE_FOLD_LIMIT = 6;
      rows.forEach((row) => {
        const isLive = row.getAttribute("data-collector-status") === "live";
        const ok = (!q || (row.textContent || "").toLowerCase().includes(q)) && (st === "all" || row.getAttribute("data-collector-status") === st);
        if (!ok) {
          row.hidden = true;
          return;
        }
        if (isLive && !isFiltering && !slCollectorExpanded) {
          liveMatched += 1;
          if (liveMatched > LIVE_FOLD_LIMIT) {
            row.hidden = true;
            collapsedLive += 1;
            return;
          }
        }
        row.hidden = false;
        vis += 1;
      });
      const moreWrap = document.getElementById("slCollectorMoreWrap");
      const moreBtn = document.getElementById("slCollectorMoreBtn");
      if (moreWrap && moreBtn) {
        const totalLive = rows.filter((r) => r.getAttribute("data-collector-status") === "live").length;
        const shouldShowToggle = !isFiltering && totalLive > LIVE_FOLD_LIMIT;
        moreWrap.hidden = !shouldShowToggle;
        if (shouldShowToggle) {
          moreBtn.textContent = slCollectorExpanded
            ? `정상 수집기 접기 (${LIVE_FOLD_LIMIT}건만 표시)`
            : `나머지 정상 수집기 ${collapsedLive}건 더 보기`;
        }
      }
      const empty = document.getElementById("slCollectorEmpty");
      if (empty) empty.hidden = rows.length === 0 || vis > 0;
      if (!opts?.skipUrlSync && getActivePanelId() === "settings-environment") {
        syncSettingsQueryParam({ collector: st === "all" ? "" : st, q: rawQ }, { push: false });
      }
    }
    document.getElementById("slCollectorMoreBtn")?.addEventListener("click", () => {
      slCollectorExpanded = !slCollectorExpanded;
      filterCollectors({ skipUrlSync: true });
    });
    document.getElementById("slCollectorSearch")?.addEventListener("input", debounce(() => filterCollectors(), 220));
    document.getElementById("slCollectorFilter")?.addEventListener("change", () => filterCollectors());
    document.getElementById("slCollectorResetBtn")?.addEventListener("click", () => {
      const s = document.getElementById("slCollectorSearch");
      const f = document.getElementById("slCollectorFilter");
      if (s) s.value = "";
      if (f) f.value = "all";
      filterCollectors();
    });
    let envRefreshSeq = 0;
    const envRefreshBtn = document.getElementById("slEnvRefreshBtn");
    envRefreshBtn?.addEventListener("click", () => runWithSubmitLock(envRefreshBtn, async () => {
      const seq = ++envRefreshSeq;
      const origLabel = envRefreshBtn.textContent || "상태 다시 확인 ↻";
      envRefreshBtn.textContent = "확인 중...";
      try {
        const ts = nowTime();
        const el = document.getElementById("slEnvCheckedAt");
        if (el) el.textContent = `${ts} KST · 방금 확인`;
        if (!isLiveMode()) {
          toast(`Sample 모드 수집기 점검 시각 갱신 · ${ts}`);
          return;
        }
        const res = await hydrateEnvironmentPanel();
        if (seq !== envRefreshSeq) return;
        const measured = res && (res.measurement_status === "measured" || res.measurement_state === "measured");
        if (measured) shimmerActivePanel("settings-environment", true);
        const stateText = measured
          ? "실측 근거 동기화 완료"
          : "미수집 경계 확인 · 0 대체 없음";
        toast(`수집기 상태 재확인 완료 · ${ts} (${stateText})`);
      } finally {
        envRefreshBtn.textContent = origLabel;
      }
    }));

    const validateT2Btn = document.getElementById("slValidateT2Btn");
    validateT2Btn?.addEventListener("click", () => runWithSubmitLock(validateT2Btn, async () => {
      const primaryEl = document.getElementById("slT2Primary");
      const secondaryEl = document.getElementById("slT2Secondary");
      const primary = (primaryEl?.value || "").trim();
      const secondary = (secondaryEl?.value || "").trim();
      const statusEl = document.getElementById("slT2PairStatus");
      if (!primary || !secondary || !primary.includes(":") || !secondary.includes(":")) {
        const msg = "심층 추론 주 모델(T2)과 독립 교차 검증 모델을 모두 선택한 뒤 검증을 실행하세요.";
        if (statusEl) {
          statusEl.classList.add("sl-hint-err");
          statusEl.textContent = window.fdaiV4I18n?.t ? window.fdaiV4I18n.t(msg) : msg;
        }
        toast(msg);
        (!primary ? primaryEl : secondaryEl)?.focus();
        return;
      }
      if (!isLiveMode()) {
        const pPub = primary.includes(":") ? primary.split(":")[0] : "";
        const sPub = secondary.includes(":") ? secondary.split(":")[0] : "";
        const ok = Boolean(pPub && sPub && pPub !== sPub);
        if (statusEl) {
          statusEl.classList.toggle("sl-hint-err", !ok);
          statusEl.textContent = ok
            ? `Sample 모드 검증 통과: ${primary} / ${secondary} · PR 초안 전용 (실행 권한 없음)`
            : "경고: 주 추론 모델과 독립 검증 모델은 서로 다른 공급자를 선택해야 저장할 수 있습니다.";
        }
        toast(ok
          ? `Sample 모드: T2 공급자 분리 검증 통과 (${primary} ≠ ${secondary})`
          : "Sample 모드: T2 교차 검증 차단 (동일 공급자 금지)");
        return;
      }
      const res = await callSettingsApi("/api/v4/settings/models/validate-t2", "POST", { primary, secondary });
      if (!res.ok) {
        if (statusEl) {
          statusEl.classList.add("sl-hint-err");
          statusEl.textContent = `검증 차단 (${res.status}): ${res.data?.message || "서로 다른 공급자를 선택해야 합니다."}`;
        }
        toast(`T2 교차 검증 차단 (${res.status}): 동일 공급자 금지`);
        return;
      }
      if (statusEl) {
        statusEl.classList.remove("sl-hint-err");
        statusEl.textContent = `서버 검증 통과: ${primary} / ${secondary} · PR 초안 전용 (실행 권한 없음)`;
      }
      toast(`T2 공급자 분리 검증 통과 (${primary} ≠ ${secondary}) · ${nowTime()}`);
    }));

    document.getElementById("slT2Primary")?.addEventListener("change", () => {
      const panel = document.querySelector('[data-sl-form-panel="settings-models"]');
      if (panel) evaluateFormPanel(panel);
    });
    document.getElementById("slT2Secondary")?.addEventListener("change", () => {
      const panel = document.querySelector('[data-sl-form-panel="settings-models"]');
      if (panel) evaluateFormPanel(panel);
    });
    document.getElementById("slCopyT2DraftBtn")?.addEventListener("click", (ev) => {
      const draft = JSON.stringify({
        t2_primary: document.getElementById("slT2Primary")?.value,
        t2_secondary: document.getElementById("slT2Secondary")?.value,
        distinct_publisher_required: true,
        enforcement: "pr_artifact_only"
      }, null, 2);
      copyTextWithFeedback(ev.currentTarget, draft, "T2 혼합 모델 정책 PR 초안을 클립보드에 복사했습니다.");
    });

    function applyIamRoleFilter(opts) {
      const sel = document.getElementById("slIamRoleFilter");
      const searchEl = document.getElementById("slIamUserSearch");
      const resetBtn = document.getElementById("slIamUserResetBtn");
      const val = sel ? sel.value : "all";
      const rawQ = (searchEl?.value || "").trim();
      const q = rawQ.toLowerCase();
      if (resetBtn) resetBtn.hidden = (val === "all" && !q);
      if (!opts?.skipUrlSync && getActivePanelId() === "settings-iam") {
        syncSettingsQueryParam({ role: val === "all" ? "" : val, q: rawQ }, { push: false });
      }
      const tbody = document.getElementById("slIamUserTbody") || document.querySelector("#slIamUserTable tbody");
      if (!tbody) return;
      const existingEmpty = document.getElementById("slIamRoleEmptyRow");
      if (existingEmpty) existingEmpty.remove();
      const rows = Array.from(tbody.querySelectorAll("tr[data-iam-role]"));
      let vis = 0;
      rows.forEach((tr) => {
        const roleOk = val === "all" || tr.getAttribute("data-iam-role") === val;
        const textOk = !q || (tr.textContent || "").toLowerCase().includes(q);
        const ok = roleOk && textOk;
        tr.hidden = !ok;
        if (ok) vis += 1;
      });
      if (rows.length > 0 && vis === 0) {
        const tr = document.createElement("tr");
        tr.id = "slIamRoleEmptyRow";
        const td = document.createElement("td");
        td.colSpan = 4;
        td.className = "cell-muted";
        td.style.textAlign = "center";
        td.style.padding = "14px";
        const wrap = document.createElement("div");
        wrap.className = "toolbar-inline";
        wrap.style.justifyContent = "center";
        const msg = document.createElement("span");
        msg.textContent = q
          ? `검색어("${q}")와 역할 조건에 일치하는 관측 주체가 없습니다.`
          : `선택한 역할(${slHumanize.role(val)})에 해당하는 관측 주체가 없습니다.`;
        const emptyResetBtn = document.createElement("button");
        emptyResetBtn.type = "button";
        emptyResetBtn.className = "cs-btn cs-btn-sm";
        emptyResetBtn.textContent = "필터 초기화";
        emptyResetBtn.addEventListener("click", () => {
          if (sel) sel.value = "all";
          if (searchEl) searchEl.value = "";
          applyIamRoleFilter();
        });
        wrap.append(msg, emptyResetBtn);
        td.appendChild(wrap);
        tr.appendChild(td);
        tbody.appendChild(tr);
      }
    }
    document.getElementById("slIamRoleFilter")?.addEventListener("change", () => applyIamRoleFilter());
    document.getElementById("slIamUserSearch")?.addEventListener("input", debounce(() => applyIamRoleFilter(), 220));
    document.getElementById("slIamUserResetBtn")?.addEventListener("click", () => {
      const sel = document.getElementById("slIamRoleFilter");
      const searchEl = document.getElementById("slIamUserSearch");
      if (sel) sel.value = "all";
      if (searchEl) searchEl.value = "";
      applyIamRoleFilter();
    });
    const iamInboxListEl = document.getElementById("slIamInboxList");
    const syncIamReasonState = (input) => {
      if (!input) return;
      const reqId = input.getAttribute("data-iam-reason") || "";
      const len = input.value.trim().length;
      const box = input.closest("[data-iam-req]");
      const cnt = box?.querySelector("[data-iam-char]");
      const ready = len >= 20;
      if (cnt) {
        cnt.classList.toggle("is-ready", ready);
        cnt.textContent = ready
          ? `✓ 검토 사유 충족 (${len}자 · 승인·반려 가능)`
          : `${len} / 20자 · 빠른 사유 선택 또는 직접 입력`;
      }
      box?.querySelectorAll(`[data-iam-id="${reqId}"]`).forEach((btn) => {
        btn.disabled = !ready || btn.hasAttribute("data-sl-action-complete");
      });
    };
    iamInboxListEl?.addEventListener("input", (ev) => {
      const input = ev.target?.closest?.("[data-iam-reason]");
      if (!input) return;
      const box = input.closest("[data-iam-req]");
      box?.querySelectorAll("[data-iam-quick-reason].is-selected").forEach((chip) => {
        if ((chip.getAttribute("data-iam-quick-text") || "") !== input.value.trim()) {
          chip.classList.remove("is-selected");
        }
      });
      syncIamReasonState(input);
    });
    const handleIamUtilityClick = (ev) => {
      const copyBtn = ev.target?.closest?.("[data-iam-copy-oid]");
      if (copyBtn) {
        ev.stopPropagation();
        const oid = copyBtn.getAttribute("data-iam-copy-oid") || "";
        if (!oid) return;
        const orig = copyBtn.textContent || "OID 복사";
        const done = () => {
          copyBtn.textContent = "복사됨 ✓";
          toast("대상 계정 OID를 클립보드에 복사했습니다.");
          window.setTimeout(() => { copyBtn.textContent = orig; }, 1600);
        };
        if (navigator.clipboard?.writeText) {
          navigator.clipboard.writeText(oid).then(done).catch(() => toast("클립보드 복사에 실패했습니다."));
        } else {
          toast(`OID: ${oid}`);
        }
        return true;
      }
      const azureBtn = ev.target?.closest?.("[data-iam-goto-azure]");
      if (azureBtn) {
        ev.stopPropagation();
        if (typeof activateIamSubtab === "function") activateIamSubtab("iam-azure");
        return true;
      }
      return false;
    };
    document.getElementById("slIamHistoryList")?.addEventListener("click", (ev) => {
      handleIamUtilityClick(ev);
    });
    iamInboxListEl?.addEventListener("click", (ev) => {
      if (handleIamUtilityClick(ev)) return;
      const quickChip = ev.target?.closest?.("[data-iam-quick-reason]");
      if (quickChip) {
        ev.stopPropagation();
        const reqId = quickChip.getAttribute("data-iam-quick-reason") || "";
        const quickText = quickChip.getAttribute("data-iam-quick-text") || "";
        const quickKind = quickChip.getAttribute("data-iam-quick-kind") || "approve";
        const box = quickChip.closest("[data-iam-req]");
        const reasonInput = box?.querySelector(`[data-iam-reason="${reqId}"]`);
        if (reasonInput && quickText) {
          reasonInput.value = quickText;
          box.querySelectorAll("[data-iam-quick-reason]").forEach((c) => {
            c.classList.toggle("is-selected", c === quickChip);
          });
          syncIamReasonState(reasonInput);
          const targetBtn = box.querySelector(`[data-iam-decide="${quickKind}"][data-iam-id="${reqId}"]`);
          if (targetBtn && !targetBtn.disabled) targetBtn.focus();
        }
        return;
      }
      const btn = ev.target?.closest?.("[data-iam-decide]");
      if (!btn || btn.disabled) return;
      runWithSubmitLock(btn, async () => {
        const decision = btn.getAttribute("data-iam-decide");
        const reqId = btn.getAttribute("data-iam-id") || "";
        const box = btn.closest("[data-iam-req]");
        const reasonInput = box?.querySelector("[data-iam-reason]");
        const reason = (reasonInput?.value || "").trim();
        const actorId = box?.getAttribute("data-iam-actor") || (isLiveMode() ? (currentIamActorId || "console-v4-operator") : "kim.lead@org");
        const requesterId = box?.getAttribute("data-iam-requester") || (isLiveMode() ? "" : "park.sre@org");
        const targetId = box?.getAttribute("data-iam-target") || (isLiveMode() ? "" : "sre.oncall@org");
        if (!isLiveMode()) {
          if (actorId && (
            (requesterId && actorId.toLowerCase() === requesterId.toLowerCase())
            || (targetId && actorId.toLowerCase() === targetId.toLowerCase())
          )) {
            toast("자가 승인 금지 불변식: 본인 요청은 승인하거나 반려할 수 없습니다.");
            return;
          }
          if (reason.length < 20) {
            toast("검토 사유는 최소 20자 이상 입력해야 합니다.");
            return;
          }
          const badge = box?.querySelector("[data-iam-req-badge]");
          if (badge) {
            badge.className = decision === "approve" ? "cs-badge tone-live" : "cs-badge tone-sec";
            badge.textContent = decision === "approve" ? "승인 완료 (Entra 반영 확인)" : "반려됨";
          }
          box?.querySelectorAll("[data-iam-decide]").forEach((b) => {
            b.setAttribute("data-sl-action-complete", "true");
            b.disabled = true;
          });
          const remaining = document.querySelectorAll('#slIamInboxList [data-iam-req]:not(:has([data-sl-action-complete="true"]))').length;
          const pend = document.getElementById("slIamPendingCount");
          if (pend) pend.textContent = `대기 ${remaining}건`;
          const pendSum = document.getElementById("slIamPendingSummary");
          if (pendSum) pendSum.textContent = `대기 ${remaining}건`;
          toast(`Sample 모드: ${reqId} ${decision === "approve" ? "권한 승인이 기록" : "반려 처리"}되었습니다.`);
          return;
        }
        const res = await callSettingsApi("/api/v4/settings/iam/decisions", "POST", {
          request_id: reqId,
          decision,
          reason,
          actor_subject_id: actorId,
          requester_subject_id: requesterId,
          target_subject_id: targetId,
          self_owned: false
        });
        if (!res.ok) {
          toast(`권한 결정 차단 (${res.status}): ${res.data?.message || "정책 위반"}`);
          return;
        }
        if (isLiveMode() && !res.data?.persisted) {
          toast("권한 결정 검증만 통과했습니다. 읽기 전용 모드에서는 결정 기록을 저장하지 않습니다.");
          return;
        }
        const badge = box?.querySelector("[data-iam-req-badge]");
        if (badge) {
          badge.className = decision === "approve" ? "cs-badge tone-live" : "cs-badge tone-sec";
          badge.textContent = decision === "approve" ? "승인 완료 (Entra 반영 확인)" : "반려됨";
        }
        box?.querySelectorAll("[data-iam-decide]").forEach((b) => {
          b.setAttribute("data-sl-action-complete", "true");
          b.disabled = true;
        });
        if (isLiveMode()) {
          panelHydratedAt.delete("settings-iam");
          await hydrateIamPanel();
        } else {
          const pend = document.getElementById("slIamPendingCount");
          if (pend) pend.textContent = "대기 1건";
        }
        toast(`${reqId} ${decision === "approve" ? "권한 승인이 기록" : "반려 처리"}되었습니다.`);
      });
    });

    function isSafeSampleWebhookUrl(raw) {
      const trimmed = String(raw || "").trim();
      if (!trimmed || trimmed.length > 2048 || /[\x00-\x1F\x7F]/.test(trimmed)) return false;
      try {
        const u = new URL(trimmed);
        if (u.protocol !== "https:" || u.username || u.password) return false;
        const h = (u.hostname || "").replace(/^\[|\]$/g, "").replace(/\.+$/, "").toLowerCase();
        if (!h || h.includes("..") || /^\d+$/.test(h) || /^0x[0-9a-f]+$/.test(h)) return false;
        if (h.split(".").every((seg) => /^(\d+|0x[0-9a-f]+)$/.test(seg))) {
          if (h.split(".").some((seg) => seg.startsWith("0x") || (seg.length > 1 && seg.startsWith("0")))) return false;
        }
        if (
          h === "localhost"
          || h.endsWith(".localhost")
          || h.endsWith(".local")
          || h.endsWith(".internal")
          || h.endsWith(".home.arpa")
          || h.endsWith(".svc")
          || h.endsWith(".lan")
          || h.endsWith(".corp")
          || h.endsWith(".intranet")
        ) return false;
        if (
          /^(127\.|10\.|192\.168\.|169\.254\.|172\.(1[6-9]|2\d|3[01])\.|100\.(6[4-9]|[7-9]\d|1[01]\d|12[0-7])\.|0\.|255\.255\.255\.255$)/.test(h)
        ) return false;
        if (h.includes(":")) {
          if (
            h === "::1"
            || h === "::"
            || /^(fe[89ab]|fe[cdef]|f[cd]|ff|64:ff9b:|2002:|2001:db8:|::ffff:)/.test(h)
          ) return false;
          return true;
        }
        return h.includes(".");
      } catch (_e) {
        return false;
      }
    }
    function maskSampleWebhookUrl(raw) {
      try {
        const u = new URL(String(raw || "").trim());
        const segs = u.pathname.split("/").filter(Boolean);
        const tail = segs.length > 0 ? segs[segs.length - 1] : "";
        const suffix = tail.length > 4 ? `****${tail.slice(-4)}` : "****";
        return `${u.origin}/${segs.length > 1 ? `${segs[0]}/` : ""}${suffix}`;
      } catch (_e) {
        return "https://****";
      }
    }

    const webhookListEl = document.getElementById("slWebhookList");
    webhookListEl?.addEventListener("click", (ev) => {
      const toggleBtn = ev.target?.closest?.("[data-sl-mask-toggle]");
      if (toggleBtn) {
        const codeId = toggleBtn.getAttribute("data-sl-mask-toggle");
        const code = codeId ? document.getElementById(codeId) : null;
        const shown = toggleBtn.getAttribute("aria-pressed") === "true";
        toggleBtn.setAttribute("aria-pressed", String(!shown));
        toggleBtn.textContent = shown ? "표시" : "숨김";
        if (code) {
          code.textContent = shown
            ? (code.getAttribute("data-masked") || "")
            : (code.getAttribute("data-revealed") || code.getAttribute("data-masked") || "");
        }
        if (!shown) scheduleWebhookAutoRemask();
        return;
      }
      const delBtn = ev.target?.closest?.("[data-sl-webhook-delete]");
      if (delBtn) {
        runWithSubmitLock(delBtn, async () => {
          const whId = delBtn.getAttribute("data-sl-webhook-delete") || "";
          if (!whId) return;
          if (!isLiveMode()) {
            delBtn.closest(".settings-row")?.remove();
            toast(`Sample 모드: ${whId} 알림 채널 연결을 해제했습니다.`);
            return;
          }
          const delRes = await callSettingsApi("/api/v4/settings/integrations/webhooks/delete", "POST", { id: whId });
          if (!delRes.ok) {
            toast(`채널 연결 해제 실패 (${delRes.status || "연결 오류"})`);
            return;
          }
          toast(delRes.data?.persisted ? `${whId} 채널 연결을 해제했습니다.` : `${whId} 연결 해제 검증 완료 (읽기 전용 보호 모드)`);
          if (typeof hydrateIntegrationsPanel === "function") await hydrateIntegrationsPanel();
        });
        return;
      }
      const testBtn = ev.target?.closest?.("[data-sl-webhook-test]");
      if (!testBtn) return;
      runWithSubmitLock(testBtn, async () => {
        const ch = testBtn.getAttribute("data-sl-webhook-test") || "Webhook";
        const isoNow = new Date().toISOString();
        const ts = `${nowTime()} KST`;
        const renderWebhookFeedback = (prefix, suffix, isErr) => {
          if (!res) return;
          res.classList.toggle("sl-hint-err", Boolean(isErr));
          if (!isErr) res.setAttribute("data-sl-tested", "true");
          const timeEl = document.createElement("time");
          timeEl.id = "slWebhookLastTime";
          timeEl.className = "cell-num";
          timeEl.setAttribute("data-fdai-reltime", isoNow);
          timeEl.textContent = ts;
          res.replaceChildren(
            document.createTextNode(prefix),
            timeEl,
            document.createTextNode(suffix || "")
          );
          window.fdaiAnnounce?.(`${prefix}${ts}${suffix || ""}`);
        };
        const urlId = testBtn.getAttribute("data-sl-url-target");
        const urlEl = urlId ? document.getElementById(urlId) : null;
        const testUrl = urlEl?.getAttribute("data-probe-url") || urlEl?.getAttribute("data-revealed") || urlEl?.getAttribute("data-masked") || "";
        const res = document.getElementById("slWebhookLastResult");
        if (!isLiveMode()) {
          const safe = isSafeSampleWebhookUrl(testUrl);
          renderWebhookFeedback(
            safe
              ? `최근 웹훅 테스트: ${ch} → SSRF·마스킹 경계 통과 (원격 전송 미측정) · ${maskSampleWebhookUrl(testUrl)} · `
              : `최근 웹훅 테스트 차단 (400): ${ch} · HTTPS 공용 주소가 아니거나 내부망 우회(SSRF) 차단 규칙에 위배됩니다. · `,
            safe ? " (단방향 알림 경계)" : "",
            !safe
          );
          toast(safe
            ? `Sample 모드: ${ch} 경계 점검 완료 (실제 전송 없음)`
            : `${ch} 차단됨 (400): HTTPS 공용 주소가 아니거나 내부망 우회(SSRF) 차단 규칙에 위배됩니다.`);
          return;
        }
        const apiRes = await callSettingsApi("/api/v4/settings/integrations/test", "POST", {
          channel: ch,
          webhook_url: testUrl,
          boundary: "notification_only"
        });
        if (!apiRes.ok) {
          const errMsg = apiRes.data?.message || "HTTPS 공용 주소가 아니거나 내부망 우회(SSRF) 차단 규칙에 위배됩니다.";
          renderWebhookFeedback(`최근 웹훅 테스트 차단 (${apiRes.status}): ${ch} · ${errMsg} · `, "", true);
          toast(`${ch} 차단됨 (${apiRes.status}): ${errMsg}`);
          return;
        }
        const verifiedRemote = apiRes.data?.delivery_status === "verified_boundary";
        const maskedLabel = apiRes.data?.url_masked ? ` · ${apiRes.data.url_masked}` : "";
        const stateLabel = verifiedRemote
          ? "원격 경계 검증 완료"
          : "SSRF·마스킹 경계 통과 (원격 전송 미측정)";
        renderWebhookFeedback(`최근 웹훅 테스트: ${ch} → ${stateLabel}${maskedLabel} · `, " (단방향 알림 경계)", false);
        toast(`${ch} 점검 완료 (${stateLabel})`);
      });
    });
    document.getElementById("slA1PlanBtn")?.addEventListener("click", () => {
      if (typeof window.fdaiOpenChatWithPrompt !== "function") {
        toast("채팅을 사용할 수 없습니다. 승인 연결 상태는 변경하지 않았습니다.");
        return;
      }
      window.fdaiOpenChatWithPrompt("현재 설정의 Teams A1 양방향 승인 연결을 위한 보호 계획 초안을 작성해 주세요. 승인과 실행을 분리하고, 서명 검증과 영향 범위를 명시하세요. 설정 변경은 실행하지 마세요.");
    });
    const a1TestBtn = document.getElementById("slA1TestBtn");
    a1TestBtn?.addEventListener("click", () => runWithSubmitLock(a1TestBtn, async () => {
      if (!isLiveMode()) {
        toast("Sample 모드: Teams A1 승인 콜백 경계 점검 완료 (실제 전송 없음)");
        return;
      }
      const res = await callSettingsApi("/api/v4/settings/integrations/test", "POST", {
        channel: "Microsoft Teams A1 Approval",
        boundary: "a1_approval_callback"
      });
      if (!res.ok) {
        toast(`Teams A1 승인 경계 점검 실패 (${res.status || "연결 오류"})`);
        return;
      }
      const detail = res.data?.delivery_status === "verified_boundary"
        ? "원격 경계 검증 완료"
        : "SSRF·권한 경계 확인 완료 (원격 전송 미측정)";
      const a1Msg = `Teams A1 승인 콜백 경계 점검 완료 (${detail})`;
      window.fdaiAnnounce?.(a1Msg);
      toast(a1Msg);
    }));
    const webhookProbeBtn = document.getElementById("slWebhookProbeBtn");
    document.getElementById("slWebhookProbeInput")?.addEventListener("keydown", (ev) => {
      if (ev.key === "Enter") {
        ev.preventDefault();
        webhookProbeBtn?.click();
      }
    });
    webhookProbeBtn?.addEventListener("click", () => runWithSubmitLock(webhookProbeBtn, async () => {
      const rawUrl = (document.getElementById("slWebhookProbeInput")?.value || "").trim();
      const resEl = document.getElementById("slWebhookLastResult");
      const ts = `${nowTime()} KST`;
      if (!rawUrl) {
        if (resEl) {
          resEl.classList.add("sl-hint-err");
          resEl.textContent = "점검할 HTTPS 웹훅 URL을 입력하세요.";
        }
        return;
      }
      if (!isLiveMode()) {
        const safe = isSafeSampleWebhookUrl(rawUrl);
        if (!safe) {
          const errMsg = "HTTPS 공용 주소가 아니거나 내부망 우회(SSRF) 차단 규칙에 위배됩니다.";
          if (resEl) {
            resEl.classList.add("sl-hint-err");
            resEl.textContent = `웹훅 사전 점검 차단 (400): ${errMsg} · ${ts}`;
          }
          toast(`웹훅 사전 점검 차단 (400): ${errMsg}`);
          return;
        }
        if (resEl) {
          resEl.classList.remove("sl-hint-err");
          resEl.setAttribute("data-sl-tested", "true");
          resEl.textContent = `웹훅 사전 점검 통과 · ${maskSampleWebhookUrl(rawUrl)} · ${ts} (SSRF·마스킹 경계 통과 · 실제 전송 없음)`;
        }
        toast("Sample 모드: 웹훅 주소 안전성 사전 점검을 통과했습니다.");
        return;
      }
      const apiRes = await callSettingsApi("/api/v4/settings/integrations/test", "POST", {
        channel: "사전 점검 웹훅",
        webhook_url: rawUrl,
        boundary: "notification_only"
      });
      if (!apiRes.ok) {
        const errMsg = apiRes.data?.message || "HTTPS 공용 주소가 아니거나 내부망 우회(SSRF) 차단 규칙에 위배됩니다.";
        if (resEl) {
          resEl.classList.add("sl-hint-err");
          resEl.textContent = `웹훅 사전 점검 차단 (${apiRes.status}): ${errMsg} · ${ts}`;
        }
        toast(`웹훅 사전 점검 차단 (${apiRes.status}): ${errMsg}`);
        return;
      }
      const maskedLabel = apiRes.data?.url_masked ? ` · ${apiRes.data.url_masked}` : "";
      if (resEl) {
        resEl.classList.remove("sl-hint-err");
        resEl.setAttribute("data-sl-tested", "true");
        resEl.textContent = `웹훅 사전 점검 통과${maskedLabel} · ${ts} (SSRF·마스킹 경계 통과 · 실제 전송 없음)`;
      }
      toast("웹훅 주소 안전성(내부망 우회 차단·마스킹) 사전 점검을 통과했습니다.");
    }));
