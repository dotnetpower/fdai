// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

    /* Keyboard navigation (↑/↓, j/k, Enter & / search focus across all searchable operations panels) */
    document.addEventListener("keydown", (e) => {
      const tag = document.activeElement?.tagName;
      const isEditable = tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT" || document.activeElement?.isContentEditable;
      if (isEditable || e.ctrlKey || e.metaKey || e.altKey) return;
      if (e.key === "/") {
        const searchMap = {
          incidents: "incSearchInput",
          "hil-queue": "hilSearchInput",
          "code-security": "csSearchInput",
          "vulnerability-risk": "vrSearchInput",
          "workflow-apps": "wfSearchInput",
          processes: "procSearchInput",
          "background-tasks": "bgSearchInput",
        };
        const targetId = searchMap[activePanelId()];
        const inp = targetId ? document.getElementById(targetId) : null;
        if (inp && inp.offsetParent !== null) { e.preventDefault(); inp.focus(); return; }
      }
      // Enter opens the details of the selected row. On any other control it must press that control.
      const focused = document.activeElement;
      const onRow = !window.FdaiParts?.drawer.isOpen() && (!focused || focused === document.body || Boolean(focused.closest("[data-inc-id].is-active, [data-hil-id]")));
      if (e.key === "Enter" && onRow) {
        const incPanel = document.querySelector('[data-panel-id="incidents"]');
        if (incPanel && !incPanel.hidden && selectedIncId) {
          e.preventDefault();
          openSelectedIncident(document.querySelector(`[data-inc-id="${CSS.escape(selectedIncId)}"]`));
          return;
        }
        const hilPanel = document.querySelector('[data-panel-id="hil-queue"]');
        const chosen = hilPanel && !hilPanel.hidden ? HIL_ITEMS.find((it) => it.id === selectedHilId) : null;
        if (chosen) {
          e.preventDefault();
          openHilItem(chosen, document.querySelector(`[data-hil-id="${CSS.escape(selectedHilId)}"]`) || true);
          return;
        }
      }
      if (!window.FdaiParts?.drawer.isOpen() && ["ArrowDown", "ArrowUp", "j", "k"].includes(e.key)) {
        const step = (e.key === "ArrowDown" || e.key === "j") ? 1 : -1;
        const incPanel = document.querySelector('[data-panel-id="incidents"]');
        if (incPanel && !incPanel.hidden) {
          const rows = filteredIncidents();
          if (rows.length) {
            e.preventDefault();
            const idx = Math.max(0, rows.findIndex((r) => r.id === selectedIncId));
            selectedIncId = rows[(idx + step + rows.length) % rows.length].id;
            reflectSelectedItemUrl(selectedIncId);
            renderIncidents();
            const row = document.querySelector(`[data-inc-id="${CSS.escape(selectedIncId)}"]`);
            row?.scrollIntoView({ block: "nearest" });
            // The focus moves along, so Enter opens the row that is marked.
            if (document.activeElement?.closest("#incListBody")) row?.focus({ preventScroll: true });
          }
          return;
        }
        const hilPanel = document.querySelector('[data-panel-id="hil-queue"]');
        if (hilPanel && !hilPanel.hidden) {
          const rows = Array.from(document.querySelectorAll("#hilListBody [data-hil-id]"));
          if (rows.length) {
            e.preventDefault();
            const at = rows.findIndex((r) => r.getAttribute("data-hil-id") === selectedHilId && r === document.activeElement);
            const row = rows[at < 0 ? (step > 0 ? 0 : rows.length - 1) : (at + step + rows.length) % rows.length];
            selectedHilId = row.getAttribute("data-hil-id");
            row.focus();
          }
        }
      }
    });
    /* deferred via registerPanelRenderer("incidents" / "hil-queue") (Wave 4 R040) */

    /* ---------------- 5. INSPECTOR PANE AND CHAT HELPERS ---------------- */
    function replaceInspectorBody(inspEl, ...nodes) {
      if (!inspEl) return;
      if (typeof window.fdaiSetInlineInspectorContent === "function") {
        window.fdaiSetInlineInspectorContent(inspEl, nodes);
        return;
      }
      const inlineHead = inspEl.querySelector(":scope > .cs-float-inline-head");
      if (inlineHead) {
        inspEl.replaceChildren(inlineHead, ...nodes.filter(Boolean));
      } else {
        inspEl.replaceChildren(...nodes.filter(Boolean));
      }
    }
    function openInlineInspectorPane(inspEl, triggerEl, opts) {
      if (!inspEl) return;
      if (typeof window.fdaiOpenInlineInspector === "function") {
        window.fdaiOpenInlineInspector(inspEl, triggerEl || null, opts);
      }
    }
    function openChatWithPrompt(questionText, focusContext) {
      if (focusContext && typeof window.fdaiAskChatWithContext === "function") {
        window.fdaiAskChatWithContext(questionText, focusContext);
        return true;
      }
      if (typeof window.fdaiOpenChatWithPrompt === "function") {
        window.fdaiOpenChatWithPrompt(questionText);
        return true;
      }
      showToast("채팅 연동이 준비되지 않았습니다. 채팅 패널 연결 상태를 확인해 주세요.");
      return false;
    }

    /* ---------------- 5B. VULNERABILITY-RISK (확인됨 · 노출 연계 · 사전 점검 통합) ---------------- */
    const VR_ITEMS = [];
    let vrTier = "all", vrExp = "all", vrConf = "all", vrQuery = "", selectedVrId = "";
