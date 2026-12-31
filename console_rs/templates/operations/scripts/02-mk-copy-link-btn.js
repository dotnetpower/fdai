// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

    function mkCopyLinkBtn(panelId, itemId) {
      return domEl("button", {
        type: "button",
        className: "cs-btn cs-btn-sm",
        attrs: { "data-action-surface": "copy" },
        text: "링크 복사",
        on: {
          click: (ev) => {
            if (itemId) reflectSelectedItemUrl(itemId);
            const shareUrl = itemId
              ? new URL(buildPanelItemUrl(panelId, itemId), location.origin).href
              : location.href;
            if (navigator.clipboard?.writeText) navigator.clipboard.writeText(shareUrl).catch((_e) => { window.__fdaiReportDiag?.("operations", _e); });
            flashBtnFeedback(ev.currentTarget, "복사됨 ✓", 1800);
            showToast("현재 항목의 고유 URL을 복사했습니다.");
          },
        },
      });
    }

    function matchesDeepLinkToken(query, candidates) {
      const q = String(query || "").trim().toLowerCase();
      if (!q) return false;
      const qNorm = q.replace(/^(audit-|seq-|hil-|inc-|#)/i, "");
      for (const raw of (candidates || [])) {
        if (raw == null) continue;
        const c = String(raw).trim().toLowerCase();
        if (!c) continue;
        if (c === q || c === qNorm) return true;
        const cNorm = c.replace(/^(audit-|seq-|hil-|inc-|#)/i, "");
        if (cNorm && (cNorm === q || cNorm === qNorm)) return true;
        if (q.length >= 4 && c.includes(q)) return true;
        if (qNorm.length >= 4 && c.includes(qNorm)) return true;
      }
      return false;
    }

    function clearDeepLinkNotFound(panelId) {
      const panel = document.querySelector(`.panel-view[data-panel-id="${panelId}"]`);
      if (!panel) return;
      panel.querySelector("[data-deeplink-not-found]")?.remove();
    }

    function showDeepLinkNotFound(panelId, missingId) {
      const panel = document.querySelector(`.panel-view[data-panel-id="${panelId}"]`);
      if (!panel || !missingId) return;
      clearDeepLinkNotFound(panelId);
      const panelTitle = panel.getAttribute("data-panel-title") || panelId;
      const msg = panelId === "hil-queue"
        ? `지정한 항목(${missingId})을 현재 승인 대기열에서 찾지 못했습니다. 이미 처리·만료되었거나 다른 운영 화면의 항목일 수 있습니다.`
        : `지정한 항목(${missingId})을 현재 ${panelTitle} 목록에서 찾지 못했습니다. 최근 관측 범위를 벗어났거나 다른 화면의 항목일 수 있습니다.`;
      const banner = mkEmptyBox(
        `요청한 항목을 찾을 수 없음 (${missingId})`,
        msg,
        [
          domEl(
            "div",
            { className: "toolbar-inline" },
            domEl("a", { className: "cs-btn cs-btn-sm cs-btn-accent", href: buildSafeAuditHref(missingId, missingId), attrs: { "data-action-surface": "navigate" }, text: "운영 이력에서 찾기" }),
            domEl("button", {
              type: "button",
              className: "cs-btn cs-btn-sm",
              attrs: { "data-action-surface": "none" },
              text: "선택 해제",
              on: { click: () => { clearSelectedItemUrl(); clearDeepLinkNotFound(panelId); } },
            })
          ),
        ]
      );
      banner.setAttribute("data-deeplink-not-found", "1");
      panel.prepend(banner);
    }

    const opsPendingConfirms = new WeakSet();
    const opsPendingConfirmScopes = new WeakSet();
    const opsPaintedCode = new WeakMap();

    function setOpsActionHint(button, kind, impact) {
      if (!button) return;
      button.setAttribute("data-ops-action-kind", kind);
      button.setAttribute("data-ut-title", kind === "write" ? "대상·영향 확인 후 요청" : "조회·초안 검토 (즉시 리소스 변경 없음)");
      button.setAttribute("data-ut-body", impact);
      if (kind === "write") button.setAttribute("data-no-float-open", "true");
    }

    function confirmOpsAction({ button, target, impact, reason = "", snapshot = () => "", liveOnly = false }) {
      if (!button || opsPendingConfirms.has(button)) return Promise.resolve(false);
      if (!button.isConnected) {
        showToast("화면이 갱신되어 요청을 확인할 수 없습니다. 현재 항목에서 다시 검토해 주세요.");
        return Promise.resolve(false);
      }
      const panel = button.closest(".panel-view");
      const scope = button.closest("form") || panel || button.parentElement;
      if (opsPendingConfirmScopes.has(scope)) {
        showToast("이 화면에서 다른 요청을 확인 중입니다. 먼저 확인하거나 취소해 주세요.");
        return Promise.resolve(false);
      }
      // A field that loses the focus reports its last change. That must happen before the confirmation watches for changes.
      if (document.activeElement !== button) document.activeElement?.blur?.();
      const initial = `${true}:${activePanelId()}:${snapshot()}`;
      const wasDisabled = button.disabled;
      const bar = domEl("div", { className: "adv-inline-confirm", attrs: { role: "group", "aria-label": "작업 요청 최종 확인", "data-no-float-open": "true" } });
      const title = domEl("strong", { text: `대상 확인: ${target}` });
      const description = domEl("p", { className: "ops-muted", text: impact });
      // Its own element, so that the English page can translate the word before the reason.
      if (reason) description.append(" ", domEl("span", { text: `사유: ${reason}` }));
      const proceed = domEl("button", { type: "button", className: "cs-btn cs-btn-accent", attrs: { "data-action-surface": "modal", "data-action-risk": "write" }, text: "확인 후 요청" });
      const cancel = domEl("button", { type: "button", className: "cs-btn", attrs: { "data-action-surface": "none" }, text: "취소" });
      setOpsActionHint(proceed, "write", impact);
      const actions = domEl("div", { className: "adv-inline-confirm-actions" }, proceed, cancel);
      bar.append(domEl("div", { className: "adv-inline-confirm-head" }, title, actions), description);
      button.parentElement.insertAdjacentElement("afterend", bar);
      button.disabled = true;
      opsPendingConfirms.add(button);
      opsPendingConfirmScopes.add(scope);
      return new Promise((resolve) => {
        let settled = false;
        const finish = (approved, notice = "") => {
          if (settled) return;
          settled = true;
          clearTimeout(timer);
          scope.removeEventListener("input", invalidate);
          scope.removeEventListener("change", invalidate);
          window.removeEventListener("fdai:panelchange", invalidate);
          window.removeEventListener("popstate", invalidate);
          document.removeEventListener("keydown", cancelOnEscape);
          bar.remove();
          opsPendingConfirms.delete(button);
          opsPendingConfirmScopes.delete(scope);
          button.disabled = wasDisabled;
          if (notice) showToast(notice);
          if (button.isConnected) button.focus();
          resolve(approved);
        };
        const invalidate = () => finish(false, "입력·대상·모드가 변경되어 확인을 취소했습니다.");
        const cancelOnEscape = (event) => { if (event.key === "Escape") finish(false); };
        const timer = setTimeout(() => finish(false, "확인 유효 시간이 지났습니다. 대상을 다시 확인해 주세요."), 120000);
        scope.addEventListener("input", invalidate);
        scope.addEventListener("change", invalidate);
        window.addEventListener("fdai:panelchange", invalidate);
        window.addEventListener("popstate", invalidate);
        document.addEventListener("keydown", cancelOnEscape);
        cancel.addEventListener("click", () => finish(false));
        proceed.addEventListener("click", () => {
          const current = `${true}:${activePanelId()}:${snapshot()}`;
          if (!button.isConnected || button.closest("[hidden]") || panel?.hidden || current !== initial) {
            finish(false, "대상이나 입력이 변경되었습니다. 다시 확인해 주세요.");
            return;
          }
          finish(true);
        });
        proceed.focus();
      });
    }

    function createOpsCodeBlock(source, lang, title, opts) {
      const cb = window.FdaiCodeBlock || window.fdaiCodeHighlight;
      if (cb?.createBlock) {
        return cb.createBlock(source, lang, Object.assign({ title }, opts || {}));
      }
      return domEl("div", null, domEl("p", { text: "구문 표시기 미연결: 원본 코드만 표시합니다." }), domEl("pre", { text: source }));
    }

    function enhanceOpsPresentation(root) {
      if (!root?.querySelectorAll) return;
      const cb = window.FdaiCodeBlock || window.fdaiCodeHighlight;
      if (cb?.enhanceAll) {
        cb.enhanceAll(root);
      }
      if (cb?.paint || cb?.highlightElement) {
        root.querySelectorAll("pre, .cs-source-code, .diff-line-del, .diff-line-add").forEach((node) => {
          if (node.closest(".cs-code-block") && (node.dataset.hlDone === "1" || node.classList.contains("ed-hl"))) return;
          // Already painted. The translator may have changed the text since, and painting that would lose the Korean original.
          if (node.matches(".diff-line-del, .diff-line-add") && node.querySelector(':scope > span[class^="hl-"]')) return;
          const source = node.textContent || "";
          if (!source || opsPaintedCode.get(node) === source) return;
          if (node.dataset.hlDone === "1" && node.dataset.hlSourceLen === String(source.length) && node.querySelector('span[class^="hl-"]')) {
            opsPaintedCode.set(node, source);
            return;
          }
          const rawHint = node.getAttribute("data-code-lang") || node.getAttribute("data-ops-code-lang")
            || (node.matches(".diff-line-del, .diff-line-add") ? "diff" : "");
          const hint = rawHint === "log" ? "prompt" : rawHint;
          if (node.tagName === "PRE") {
            const showLineNumbers = source.split("\n").length >= 3;
            if (cb.highlightElement) {
              cb.highlightElement(node, hint, { inline: true, lineNumbers: showLineNumbers });
            } else {
              const code = domEl("code");
              cb.paint(code, source, hint, { lineNumbers: showLineNumbers });
              node.replaceChildren(code);
              node.classList.add("cs-code-pre", "ed-hl");
              if (showLineNumbers) node.classList.add("has-lines");
              node.dataset.hlDone = "1";
            }
            node.dataset.hlSourceLen = String(source.length);
          } else if (cb.paint) {
            cb.paint(node, source, hint, { lineNumbers: false });
            node.classList.add("ed-hl");
          }
          opsPaintedCode.set(node, source);
        });
      }
      root.querySelectorAll("button").forEach((button) => {
        if (!button.hasAttribute("data-ops-action-kind") && !button.hasAttribute("data-ut-body")) {
          setOpsActionHint(button, "read", "화면 보기·필터·복사·초안 검토 기능입니다. 클릭해도 실제 리소스를 즉시 변경하지 않습니다.");
        }
      });
    }

    window.fdaiOpsSafety = { confirm: confirmOpsAction, hint: setOpsActionHint };

    function openDetailDrawer(title, meta, facts, body, opts = {}) {
      const primaryFacts = [];
      const hasExplicitTech = Array.isArray(opts.techFacts);
      const techFacts = hasExplicitTech ? [...opts.techFacts] : [];
      (facts || []).forEach(([k, v]) => {
        if (!k || v == null) return;
        const valStr = String(v).trim();
        if (!valStr || valStr === "-") return;
        const isTech = /식별자|원본|해시|sha256|다이제스트|시퀀스|멱등|리비전|키|ID|URI|correlation/i.test(String(k || ""));
        if (isTech && !hasExplicitTech) techFacts.push([k, valStr]);
        else primaryFacts.push([k, valStr]);
      });
      const itemId = opts.itemId ? String(opts.itemId).trim() : "";
      if (itemId) reflectSelectedItemUrl(itemId);
      const footerLinks = Array.isArray(opts.footerLinks)
        ? opts.footerLinks
        : [buildSafeAuditLink(itemId, itemId)];

      const resolvedAskPrompt = opts.askChatPrompt || opsTx(`${title} 항목의 실측 상태·원인 근거와 권장 조치를 쉽게 설명해 줘.`, `Explain the state of ${title}, its cause and what to do, in simple words.`);
      const resolvedFocusContext = opts.focusContext && typeof opts.focusContext === "object"
        ? opts.focusContext
        : {
            source_domain: "operations",
            source_panel: typeof activePanelId === "function" ? activePanelId() : "",
            entity_id: itemId,
            display_title: title,
            raw_reason: opts.rawReason || meta || "",
          };
      if (typeof window.fdaiOpenFloatingDrawer === "function") {
        window.fdaiOpenFloatingDrawer({
          title,
          subtitle: meta,
          badgeText: opts.badgeText || "운영 상세",
          badgeTone: opts.badgeTone || "live",
          body,
          facts: primaryFacts,
          techFacts,
          itemId: itemId || undefined,
          footerLinks,
          focusContext: resolvedFocusContext,
          rawReason: opts.rawReason || "",
          askChatPrompt: resolvedAskPrompt,
        });
        return;
      }
      const bd = document.getElementById("fdaiDrawerBackdrop");
      const t = document.getElementById("fdaiDrawerTitle");
      const m = document.getElementById("fdaiDrawerMeta");
      const b = document.getElementById("fdaiDrawerBody");
      const f = document.getElementById("fdaiDrawerFacts");
      const askBtn = document.getElementById("fdaiDrawerAskChat");
      if (t) t.textContent = title;
      if (m) m.textContent = meta;
      if (b) {
        b.className = body ? "drawer-summary-card" : "drawer-desc";
        b.textContent = body || "";
      }
      if (f) {
        const nodes = [];
        const grid = mkKvGrid(primaryFacts);
        if (grid) nodes.push(grid);
        const tech = mkTechDetails(techFacts);
        if (tech) nodes.push(tech);
        f.replaceChildren(...nodes);
      }
      if (askBtn) {
        askBtn.dataset.askPrompt = resolvedAskPrompt;
      }
      if (bd) bd.hidden = false;
      document.getElementById("fdaiDrawerClose")?.focus();
    }

    const closeLegacyDrawer = () => {
      const bd = document.getElementById("fdaiDrawerBackdrop");
      if (bd) bd.hidden = true;
    };
    document.getElementById("fdaiDrawerClose")?.addEventListener("click", closeLegacyDrawer);
    document.getElementById("fdaiDrawerDismiss")?.addEventListener("click", closeLegacyDrawer);
    document.getElementById("fdaiDrawerBackdrop")?.addEventListener("click", (ev) => {
      if (ev.target === ev.currentTarget) closeLegacyDrawer();
    });
    document.addEventListener("keydown", (ev) => {
      if (ev.key === "Escape") {
        const bd = document.getElementById("fdaiDrawerBackdrop");
        if (bd && !bd.hidden) closeLegacyDrawer();
        if (typeof window.fdaiCloseFloatingDrawer === "function") window.fdaiCloseFloatingDrawer();
      }
    });

    function isOpenLiveIncidentTile(item) {
      return String(item.id || "").startsWith("inc:") && safeTone(item.tone) !== "live";
    }
