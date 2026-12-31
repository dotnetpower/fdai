// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

    async function refreshHealthAndContext(forceRefresh) {

      const nowMs = Date.now();
      if (
        !forceRefresh &&
        state.lastContext &&
        state.contextSignature &&
        nowMs - state.lastHealthRefreshAt < LIVE_PULSE_COOLDOWN_MS &&
        state.lastHealthNode === state.selectedNode
      ) {
        return;
      }
      state.lastHealthRefreshAt = nowMs;
      state.lastHealthNode = state.selectedNode;

      const myCtxSeq = ++state.contextLoadSeq;
      const showBusyChrome = Boolean(forceRefresh || !state.lastContext);
      if (showBusyChrome) {
        if (readinessGridEl) readinessGridEl.setAttribute("aria-busy", "true");
        if (inspRefreshCtxBtnEl) inspRefreshCtxBtnEl.disabled = true;
      }
      try {
        const fetchOpt = { force: Boolean(forceRefresh) };
        const requestedNode = state.selectedNode;
        const [hRes, cRes, mRes] = await Promise.all([
          fetchJsonDedup(CHAT_API.health, fetchOpt),
          fetchJsonDedup(CHAT_API.context + "?panel=command-deck-chat&node=" + encodeURIComponent(requestedNode), fetchOpt),
          fetchJsonDedup(CHAT_API.memory, fetchOpt),
        ]);
        if (myCtxSeq !== state.contextLoadSeq || requestedNode !== state.selectedNode) return;
        if (hRes) {
          const measured = hRes.measurement_state === "measured";
          // "Connected" only says that a model is set. The last question shows whether it answered.
          const quality = hRes.measured_quality || {};
          const lastFailed = Boolean(quality.last_failure_at) && quality.last_failure_at > (quality.last_answer_at || "");
          const label =
            hRes.model_connected === true && lastFailed
              ? "AI 모델 마지막 응답 실패"
              : hRes.model_connected === true
              ? "운영 AI 연결됨"
              : hRes.model_connected === false && measured
              ? "AI 모델 미연결 · 기록 조회만 가능"
              : measured
              ? "실측 연결됨"
              : "연결 대기 중";
          const tone = measured && hRes.model_connected !== false && !lastFailed ? "tone-live" : "tone-neutral";
          if (!state.streaming) {
            setStageStatus(label, tone);
          } else {
            state.prevStageStatus = { label, tone };
          }
          if (inspCtxSourceEl && !cRes) {
            inspCtxSourceEl.textContent = formatSourceScopeKo(hRes.source, measured);
          }
          if (hRes.counts && typeof hRes.counts === "object") {
            applyMetricsToWelcome({
              azure_resources_total: hRes.counts.resource_instances,
              ontology_links_total: hRes.counts.ontology_links,
              open_incidents: hRes.counts.active_incidents,
              hil_pending: hRes.counts.hil_pending,
              audits_total: hRes.counts.audit_log,
            });
          } else {
            markMetricsUnmeasured();
          }
        } else {
          // Nobody answered, so "checking" would stay for good.
          const failed = { label: "연결 상태를 확인하지 못함", tone: "tone-neutral" };
          if (state.streaming) state.prevStageStatus = failed;
          else setStageStatus(failed.label, failed.tone);
          markMetricsUnmeasured();
        }
        if (forceRefresh) state.memorySignature = "";
        renderInspectorMemory(mRes);
        if (cRes) {
          if (forceRefresh) state.contextSignature = "";
          renderInspectorContext(cRes);
          if (forceRefresh) showMicroToast("실측 연결 상태를 새로고침했습니다");
        } else if (readinessGridEl) {
          const frag = document.createDocumentFragment();
          const errWrap = el("div", "cs-empty-state cd-empty-compact");
          errWrap.appendChild(el("span", "", "데이터 소스 상태를 조회하지 못했습니다."));
          const retryCtxBtn = el("button", "cs-btn cs-btn-sm", "다시 시도");
          retryCtxBtn.type = "button";
          retryCtxBtn.setAttribute("data-action-surface", "none");
          retryCtxBtn.addEventListener("click", () => refreshHealthAndContext(true));
          errWrap.appendChild(retryCtxBtn);
          frag.appendChild(errWrap);
          readinessGridEl.replaceChildren(frag);
        }
      } catch (_e) {
        if (myCtxSeq !== state.contextLoadSeq) return;
        if (!state.streaming) setStageStatus("연결 확인 실패", "tone-neutral");
        if (inspCtxSourceEl) inspCtxSourceEl.textContent = "미연결 · 오프라인 대기";
        markMetricsUnmeasured();
      } finally {
        if (myCtxSeq === state.contextLoadSeq) {
          readinessGridEl?.removeAttribute("aria-busy");
          if (inspRefreshCtxBtnEl) inspRefreshCtxBtnEl.disabled = false;
        }
      }
    }

    inspRefreshCtxBtnEl?.addEventListener("click", () => refreshHealthAndContext(true));

    const handleNewChat = () => {
      const snapshot = () => JSON.stringify([state.activeSessionId, inputEl?.value, state.stagedFile, state.promptQueue.map((item) => item.qid)]);
      const expected = snapshot();
      const reset = () => {
        if (snapshot() !== expected) {
          showMicroToast("작성 내용이나 대화 상태가 변경되었습니다. 다시 확인해 주세요");
          return;
        }
        state.promptQueue = [];
        state.queuePaused = false;
        state.steerNext = null;
        state.stagedFile = null;
        if (attachmentChipEl) attachmentChipEl.hidden = true;
        if (inputEl) inputEl.value = "";
        autoGrowTextarea();
        syncSendButtonEmptyState();
        renderQueueBar();
        startNewConversation(false);
      };
      if (state.streaming || state.promptQueue.length || state.stagedFile || inputEl?.value.trim() || turnsContainerEl?.children.length) {
        openDetailDrawer({
          title: "새 대화 시작 확인",
          summary: "저장된 대화는 보관합니다. 현재 답변을 중지하고 작성 중인 질문, 참고 파일명, 예약 질문을 초기화합니다.",
          confirmActionLabel: "작성 내용 초기화 후 새 대화",
          onConfirmAction: reset,
        });
      } else {
        reset();
      }
    };
    document.getElementById("cdNewChatBtn")?.addEventListener("click", handleNewChat);
    document.getElementById("cdHeaderNewBtn")?.addEventListener("click", handleNewChat);

    async function copySessionDeepLink(triggerBtn) {
      const url = new URL(window.location.href);
      const hasPersistedTurns = Boolean(turnsContainerEl && turnsContainerEl.children.length > 0);
      const cleanSid = sanitizeSessionPathId(state.activeSessionId);
      if (cleanSid && hasPersistedTurns) {
        url.pathname = "/chat/sessions/" + encodeURIComponent(cleanSid);
        url.searchParams.delete("item");
        url.searchParams.delete("session");
      } else {
        url.pathname = "/chat";
        url.searchParams.delete("item");
        url.searchParams.delete("session");
        url.hash = "";
      }
      const textToCopy = url.toString();
      try {
        if (window.FdaiUrlState && typeof window.FdaiUrlState.copyCanonicalLink === "function") {
          await window.FdaiUrlState.copyCanonicalLink(
            cleanSid && hasPersistedTurns ? { item: null, session: null } : { item: null, session: null }
          );
        } else {
          if (!navigator.clipboard || typeof navigator.clipboard.writeText !== "function") throw new Error("Clipboard API unavailable");
          await navigator.clipboard.writeText(textToCopy);
        }
        recordChatActivity("copy_deeplink", cleanSid || "chat");
        if (triggerBtn) {
          triggerBtn.classList.add("is-active", "is-copied");
          if (triggerBtn.classList.contains("fdai-copy-chip")) {
            const orig = triggerBtn.dataset.cdOrigLabel || triggerBtn.textContent || chatT("링크 복사", "Copy link");
            triggerBtn.dataset.cdOrigLabel = orig;
            triggerBtn.textContent = chatT("✓ 복사됨", "✓ Copied");
            setTimeout(() => {
              triggerBtn.classList.remove("is-active", "is-copied");
              triggerBtn.textContent = orig;
            }, 1600);
          } else {
            setTimeout(() => {
              triggerBtn.classList.remove("is-active", "is-copied");
            }, 1600);
          }
        }
        showMicroToast(
          cleanSid && hasPersistedTurns
            ? "대화 링크를 복사했습니다"
            : "새 대화이므로 기본 채팅 URL(/chat)을 복사했습니다",
        );
      } catch (err) {
        window.__fdaiReportDiag?.("chat", err);
        showMicroToast("링크를 복사하지 못했습니다. 주소창에서 직접 복사해 주세요");
      }
    }

    // W3-076: In-thread message search with safe DOM highlight (`fdaiHighlightText` / TreeWalker) + prev/next navigation
    const threadSearchToggleEl = document.getElementById("cdThreadSearchToggleBtn");
    const threadSearchBarEl = document.getElementById("cdThreadSearchBar");
    const threadSearchInputEl = document.getElementById("cdThreadSearchInput");
    const threadSearchCountEl = document.getElementById("cdThreadSearchCount");
    const threadSearchPrevEl = document.getElementById("cdThreadSearchPrev");
    const threadSearchNextEl = document.getElementById("cdThreadSearchNext");
    const threadSearchCloseEl = document.getElementById("cdThreadSearchClose");
    let threadSearchHits = [];
    let threadSearchIndex = -1;

    function clearThreadSearchHighlights() {
      if (!turnsContainerEl) return;
      turnsContainerEl.querySelectorAll("mark.cd-search-hit").forEach((m) => {
        const parent = m.parentNode;
        if (!parent) return;
        parent.replaceChild(document.createTextNode(m.textContent || ""), m);
        parent.normalize();
      });
      threadSearchHits = [];
      threadSearchIndex = -1;
      if (threadSearchCountEl) threadSearchCountEl.textContent = "0 / 0";
    }

    function focusThreadSearchHit(nextIdx) {
      if (!threadSearchHits.length) {
        threadSearchIndex = -1;
        if (threadSearchCountEl) threadSearchCountEl.textContent = "0 / 0";
        return;
      }
      threadSearchHits.forEach((m) => m.classList.remove("is-current"));
      threadSearchIndex = ((nextIdx % threadSearchHits.length) + threadSearchHits.length) % threadSearchHits.length;
      const active = threadSearchHits[threadSearchIndex];
      if (active) {
        active.classList.add("is-current");
        try {
          active.scrollIntoView({ behavior: prefersReducedMotion() ? "auto" : "smooth", block: "center" });
        } catch (_e) {
          window.__fdaiReportDiag?.("chat", _e);
        }
      }
      if (threadSearchCountEl) {
        threadSearchCountEl.textContent = (threadSearchIndex + 1) + " / " + threadSearchHits.length;
      }
    }

    function runThreadMessageSearch(rawQuery) {
      clearThreadSearchHighlights();
      const q = String(rawQuery || "").trim();
      if (!q || !turnsContainerEl) return;
      const qLower = q.toLowerCase();
      const targets = turnsContainerEl.querySelectorAll(".chat-bubble-user, .agent-prose");
      const textNodes = [];
      targets.forEach((root) => {
        const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT, {
          acceptNode(node) {
            if (!node.nodeValue || !node.nodeValue.trim()) return NodeFilter.FILTER_REJECT;
            const p = node.parentElement;
            if (!p || p.closest("script, style, mark.cd-search-hit")) return NodeFilter.FILTER_REJECT;
            return node.nodeValue.toLowerCase().includes(qLower) ? NodeFilter.FILTER_ACCEPT : NodeFilter.FILTER_SKIP;
          },
        });
        let cur = walker.nextNode();
        while (cur) {
          textNodes.push(cur);
          cur = walker.nextNode();
        }
      });
      textNodes.forEach((tn) => {
        const val = tn.nodeValue || "";
        const parent = tn.parentNode;
        if (!parent) return;
        const holder = document.createElement("span");
        applySafeHighlightToNode(holder, val, q);
        const frag = document.createDocumentFragment();
        while (holder.firstChild) {
          const ch = holder.firstChild;
          if (ch instanceof Element && ch.tagName === "MARK") {
            ch.classList.add("cd-search-hit");
            threadSearchHits.push(ch);
          }
          frag.appendChild(ch);
        }
        parent.replaceChild(frag, tn);
      });
      if (threadSearchHits.length) focusThreadSearchHit(0);
    }

    function setThreadSearchOpen(open) {
      if (!threadSearchBarEl) return;
      threadSearchBarEl.hidden = !open;
      threadSearchToggleEl?.setAttribute("aria-pressed", String(Boolean(open)));
      if (open) {
        threadSearchInputEl?.focus();
        threadSearchInputEl?.select();
        if (threadSearchInputEl?.value) runThreadMessageSearch(threadSearchInputEl.value);
      } else {
        clearThreadSearchHighlights();
        inputEl?.focus();
      }
    }

    threadSearchToggleEl?.addEventListener("click", () => {
      setThreadSearchOpen(Boolean(threadSearchBarEl?.hidden));
    });
    threadSearchCloseEl?.addEventListener("click", () => setThreadSearchOpen(false));
    threadSearchInputEl?.addEventListener("input", () => runThreadMessageSearch(threadSearchInputEl.value));
    threadSearchInputEl?.addEventListener("keydown", (ev) => {
      if (ev.key === "Enter") {
        ev.preventDefault();
        focusThreadSearchHit(threadSearchIndex + (ev.shiftKey ? -1 : 1));
      } else if (ev.key === "Escape") {
        ev.preventDefault();
        setThreadSearchOpen(false);
      }
    });
    threadSearchPrevEl?.addEventListener("click", () => focusThreadSearchHit(threadSearchIndex - 1));
    threadSearchNextEl?.addEventListener("click", () => focusThreadSearchHit(threadSearchIndex + 1));

    shareLinkBtnEl?.addEventListener("click", () => copySessionDeepLink(shareLinkBtnEl));
    inspCopySessionIdBtnEl?.addEventListener("click", async () => {
      const sid = sanitizeSessionPathId(inspCopySessionIdBtnEl.getAttribute("data-copy-value") || state.activeSessionId);
      if (!sid) return;
      try {
        if (!navigator.clipboard || typeof navigator.clipboard.writeText !== "function") throw new Error("Clipboard API unavailable");
        await navigator.clipboard.writeText(sid);
        const orig = inspCopySessionIdBtnEl.dataset.cdOrigLabel || inspCopySessionIdBtnEl.textContent || ("ID: " + sid.slice(0, 10));
        inspCopySessionIdBtnEl.dataset.cdOrigLabel = orig;
        inspCopySessionIdBtnEl.classList.add("is-copied");
        inspCopySessionIdBtnEl.textContent = chatT("✓ 복사됨", "✓ Copied");
        showMicroToast(chatT("대화 ID를 복사했습니다", "Session ID copied to clipboard"));
        setTimeout(() => {
          inspCopySessionIdBtnEl.classList.remove("is-copied");
          inspCopySessionIdBtnEl.textContent = orig;
        }, 1600);
      } catch (err) {
        window.__fdaiReportDiag?.("chat", err);
        showMicroToast(chatT("대화 ID를 복사하지 못했습니다", "Could not copy session ID"));
      }
    });
    function triggerChatPrintView() {
      if (state.streaming || turnsContainerEl?.getAttribute("aria-busy") === "true" || !turnsContainerEl?.children.length) {
        showMicroToast("불러온 대화가 있어야 인쇄할 수 있습니다. 답변 생성 중에는 완료 후 다시 시도해 주세요");
        return;
      }
      const title = String(stageTitleEl?.textContent || chatT("운영 대화", "Operations chat")).trim();
      recordChatActivity("print_chat", title);
      if (typeof window.fdaiPrintView === "function") {
        try {
          window.fdaiPrintView({ domain: "chat", title });
          return;
        } catch (_e) {
          window.__fdaiReportDiag?.("chat", _e);
        }
      }
      showMicroToast("브라우저 인쇄 화면에서 인쇄 또는 PDF 저장을 선택해 주세요");
      window.print();
    }

    document.getElementById("cdPrintChatBtn")?.addEventListener("click", triggerChatPrintView);

    // W6-077: Shift Handover (.md) download (`window.fdaiShiftHandover?.download()`)
    document.getElementById("cdHandoverBtn")?.addEventListener("click", () => {
      const title = String(stageTitleEl?.textContent || chatT("운영 대화", "Operations chat")).trim();
      const scope = String(scopeLabelEl?.textContent || chatT("전체 관측 범위", "Full observation scope")).trim();
      recordChatActivity("shift_handover", title);
      try {
        if (window.fdaiShiftHandover && typeof window.fdaiShiftHandover.download === "function") {
          window.fdaiShiftHandover.download({
            domain: "chat",
            sessionId: state.activeSessionId || "active",
            title,
            scope,
          });
          showMicroToast(chatT("교대 핸드오버 (.md)를 내려받았습니다", "Downloaded shift handover (.md)"));
          return;
        }
        const turns = turnsContainerEl ? Array.from(turnsContainerEl.querySelectorAll(".chat-turn-user, .chat-turn-agent")) : [];
        const lines = [
          "# Shift Handover: " + title,
          "",
          "- Session: `" + (state.activeSessionId || "active") + "`",
          "- Scope: " + scope,
          "- Time (" + getActiveTimezoneName() + "): " + formatKstTime(new Date().toISOString()),
          "- Boundary: Read-only (no execution authority)",
          "",
        ];
        turns.slice(-6).forEach((node) => {
          if (node.classList.contains("chat-turn-user")) {
            lines.push("## " + chatT("운영자 질문", "Operator prompt"), "", String(node.querySelector(".chat-bubble-user")?.textContent || "").trim(), "");
          } else {
            lines.push("## Bragi", "", extractTurnMarkdown(node), "");
          }
        });
        const safeId = String(state.activeSessionId || "session").replace(/[^a-zA-Z0-9_-]/g, "_").slice(0, 48);
        if (downloadTextFile("fdai-shift-handover-" + safeId + ".md", redactSecretsClient(lines.join("\n")), "text/markdown;charset=utf-8")) {
          showMicroToast(chatT("교대 핸드오버 (.md)를 내려받았습니다", "Downloaded shift handover (.md)"));
        }
      } catch (_e) {
        window.__fdaiReportDiag?.("chat", _e);
        showMicroToast(chatT("교대 핸드오버를 생성하지 못했습니다", "Could not generate shift handover"));
      }
    });

    document.getElementById("cdExportBriefBtn")?.addEventListener("click", () => {
      const title = String(stageTitleEl?.textContent || chatT("운영 대화", "Operations chat")).trim();
      const scope = String(scopeLabelEl?.textContent || chatT("전체 관측 범위", "Full observation scope")).trim();
      recordChatActivity("export_brief", title);
      try {
        const turns = turnsContainerEl ? Array.from(turnsContainerEl.querySelectorAll(".chat-turn-user, .chat-turn-agent")) : [];
        const lines = [
          "# " + chatT("운영 요약 브리핑: ", "Operations Brief: ") + title,
          "",
          "- " + chatT("조회 범위: ", "Scope: ") + scope,
          "- " + chatT("생성 시각: ", "Generated: ") + formatKstTime(new Date().toISOString()),
          "- " + chatT("권한 경계: 조회 전용 (실행 권한 없음)", "Boundary: Read-only (no execution authority)"),
          "",
        ];
        const agentTurns = turns.filter((n) => n.classList.contains("chat-turn-agent"));
        if (agentTurns.length) {
          lines.push("## " + chatT("핵심 답변 요약", "Key Findings"), "", extractTurnMarkdown(agentTurns[agentTurns.length - 1]), "");
        } else {
          lines.push(chatT("아직 기록된 응답이 없습니다.", "No responses recorded yet."), "");
        }
        const safeId = String(state.activeSessionId || "brief").replace(/[^a-zA-Z0-9_-]/g, "_").slice(0, 48);
        if (downloadTextFile("fdai-brief-" + safeId + ".md", redactSecretsClient(lines.join("\n")), "text/markdown;charset=utf-8")) {
          showMicroToast(chatT("요약 브리핑 (.md)을 내려받았습니다", "Downloaded brief (.md)"));
        }
      } catch (_e) {
        window.__fdaiReportDiag?.("chat", _e);
        showMicroToast(chatT("요약 브리핑을 생성하지 못했습니다", "Could not generate brief"));
      }
    });

    // W7-079: Clipboard History (`fdaiClipboardHistory.openModal`)
    document.getElementById("cdClipboardHistoryBtn")?.addEventListener("click", () => {
      try {
        if (window.fdaiClipboardHistory && typeof window.fdaiClipboardHistory.openModal === "function") {
          window.fdaiClipboardHistory.openModal();
          recordChatActivity("open_clipboard_history", "modal");
        } else {
          showMicroToast(chatT("최근 복사 이력 패널을 준비 중입니다", "Clipboard history panel is initializing"));
        }
      } catch (_e) {
        window.__fdaiReportDiag?.("chat", _e);
      }
    });

    // W5-077: Focus mode toggle (`fdaiFocusMode.toggle`) with local `.console-app[data-focus-mode="1"]` fallback
    const focusModeBtnEl = document.getElementById("cdFocusModeBtn");
    const syncFocusModeButtonState = () => {
      const appEl = document.getElementById("fdaiShellRoot");
      const active = appEl?.getAttribute("data-focus-mode") === "1";
      focusModeBtnEl?.setAttribute("aria-pressed", String(Boolean(active)));
      focusModeBtnEl?.classList.toggle("is-active", Boolean(active));
    };
    // Focus mode also ends from outside this screen (Esc, the exit button), so follow the shell state.
    const focusModeRoot = document.getElementById("fdaiShellRoot");
    if (focusModeRoot && typeof MutationObserver === "function") {
      new MutationObserver(syncFocusModeButtonState)
        .observe(focusModeRoot, { attributes: true, attributeFilter: ["data-focus-mode"] });
    }
    focusModeBtnEl?.addEventListener("click", () => {
      try {
        if (window.fdaiFocusMode && typeof window.fdaiFocusMode.toggle === "function") {
          window.fdaiFocusMode.toggle();
        } else {
          const appEl = document.getElementById("fdaiShellRoot");
          if (appEl) {
            const next = appEl.getAttribute("data-focus-mode") === "1" ? "0" : "1";
            if (next === "1") appEl.setAttribute("data-focus-mode", "1");
            else appEl.removeAttribute("data-focus-mode");
          }
        }
        syncFocusModeButtonState();
        const isNowOn = document.getElementById("fdaiShellRoot")?.getAttribute("data-focus-mode") === "1";
        showMicroToast(isNowOn ? chatT("집중 모드를 켰습니다", "Focus mode enabled") : chatT("집중 모드를 껐습니다", "Focus mode disabled"));
      } catch (_e) {
        window.__fdaiReportDiag?.("chat", _e);
      }
    });

    modeSelectEl?.addEventListener("change", () => {
      saveChatPrefs();
      syncChatUrlState({ mode: modeSelectEl.value === "operator" ? null : modeSelectEl.value }, { push: false });
      showMicroToast("답변 방식: " + (modeSelectEl.value === "discussion" ? "다중 관점 토론" : "단일 요약"));
    });
    tierSelectEl?.addEventListener("change", () => {
      saveChatPrefs();
      syncChatUrlState({ tier: tierSelectEl.value === "auto" ? null : tierSelectEl.value }, { push: false });
      const labels = { auto: "자동 (자료 우선)", t1: "빠른 요약", t2: "심층 분석" };
      showMicroToast("분석 깊이: " + (labels[tierSelectEl.value] || tierSelectEl.value));
    });
    busyModeEl?.addEventListener("change", saveChatPrefs);

    document.getElementById("cdToggleLeftBtn")?.addEventListener("click", (ev) => {
      if (window.innerWidth <= 820) {
        const opened = workspaceEl?.classList.toggle("left-open-mobile");
        workspaceEl?.classList.remove("right-open-mobile");
        syncMobileScrim();
        syncChatUrlState({ hist: opened ? "1" : null, insp_open: null }, { push: false });
      } else {
        const collapsed = workspaceEl?.classList.toggle("left-collapsed");
        ev.currentTarget.setAttribute("aria-pressed", String(!collapsed));
        saveChatPrefs();
        syncChatUrlState({ hist: collapsed ? "0" : null }, { push: false });
      }
    });

    document.getElementById("cdToggleRightBtn")?.addEventListener("click", (ev) => {
      if (window.innerWidth <= 1280) {
        const opened = workspaceEl?.classList.toggle("right-open-mobile");
        workspaceEl?.classList.remove("left-open-mobile");
        syncMobileScrim();
        syncChatUrlState({ insp_open: opened ? "1" : null, hist: null }, { push: false });
      } else {
        const collapsed = workspaceEl?.classList.toggle("right-collapsed");
        ev.currentTarget.setAttribute("aria-pressed", String(!collapsed));
        saveChatPrefs();
        syncChatUrlState({ insp_open: collapsed ? "0" : null }, { push: false });
      }
    });

    closeLeftOverlayBtnEl?.addEventListener("click", () => {
      closeMobileOverlays(true);
      syncChatUrlState({ hist: null }, { push: false });
    });
    closeRightOverlayBtnEl?.addEventListener("click", () => {
      if (window.innerWidth <= 1280) {
        closeMobileOverlays(true);
        syncChatUrlState({ insp_open: null }, { push: false });
      } else {
        workspaceEl?.classList.add("right-collapsed");
        syncOverlayAccessibility();
        saveChatPrefs();
        syncChatUrlState({ insp_open: "0" }, { push: false });
        inputEl?.focus();
      }
    });

    mobileScrimEl?.addEventListener("click", () => {
      closeMobileOverlays(true);
      if (window.innerWidth <= 1280) syncChatUrlState({ insp_open: null, hist: null }, { push: false });
    });

    // <chat-scope-names>
    function scopeMatchKey(value) {
      return String(value || "").trim().replace(/^rg:/i, "").toLowerCase();
    }

    // A name, or a plain sentence that it is not known. A person cannot read the stored key.
    function chatScopeName(id) {
      const where = window.FdaiParts?.where;
      const key = String(id || "");
      if (/^rg:/i.test(key)) return key.slice(3);
      if (!where?.keyOf(key)) return key;
      return where.groupOf(key) || where.wholeName(key);
    }

    function resolveChatScope(value) {
      const clean = String(value || "").trim();
      const key = scopeMatchKey(clean);
      const matches = (test) => state.scopeOptions.filter(test);
      const byId = matches((option) => scopeMatchKey(option.id) === key || option.keys?.includes(key));
      if (byId.length === 1) return byId[0];
      const byLabel = matches((option) => scopeMatchKey(option.label) === key);
      return byLabel.length === 1 ? byLabel[0] : { id: clean, label: chatScopeName(clean) };
    }
    // </chat-scope-names>

    async function loadChatScopes() {
      const loadSeq = ++state.scopesLoadSeq;
      try {
        const [resp] = await Promise.all([
          fetch("/api/v1/governance/scope", { headers: { Accept: "application/json" } }),
          window.FdaiParts?.where.load(),
        ]);
        if (!resp.ok) throw new Error("HTTP " + resp.status);
        const body = await resp.json();
        const data = body.data && typeof body.data === "object" ? body.data : body;
        if (loadSeq !== state.scopesLoadSeq) return;
        if (data.measurement_status !== "measured" && data.measurement_state !== "measured") {
          throw new Error("Scope inventory is not measured");
        }
        const where = window.FdaiParts?.where;
        const scopes = Array.isArray(data.observed_scopes) ? data.observed_scopes : [];
        const groups = Array.isArray(data.observed_resource_groups) ? data.observed_resource_groups : [];
        const byName = (a, b) => a.label.localeCompare(b.label);
        state.scopeOptions = [
          ...scopes
            .filter((s) => where?.idOf(s.scope))
            .map((s) => ({ id: String(s.scope), label: chatScopeName(s.scope), kind: "subscription", keys: [String(where.idOf(s.scope)).toLowerCase()] }))
            .sort(byName),
          ...groups
            .filter((g) => g.resource_group && g.key)
            .map((g) => ({
              id: String(g.key).split("/")[0] + "/resource-group/" + g.resource_group,
              label: String(g.resource_group),
              kind: "group",
              place: chatScopeName(String(g.key).split("/")[0]),
            }))
            .sort(byName),
        ];
        state.scopesError = false;
      } catch (err) {
        if (loadSeq !== state.scopesLoadSeq) return;
        state.scopesError = true;
        console.warn("Chat scope inventory unavailable:", err);
      }
      if (loadSeq !== state.scopesLoadSeq) return;
      // Resolve the current URL, not the URL captured before the asynchronous load.
      syncScopeFromUrlOrEvent({ params: Object.fromEntries(new URLSearchParams(window.location.search)) });
      syncChatScopeSelect();
    }

    // The places to choose from, with a search that finds a subscription and everything in it.
    function syncChatScopeSelect() {
      const host = document.getElementById("cdScopeChoices");
      const parts = window.FdaiParts;
      if (!host || !parts) return;
      const status = document.getElementById("cdScopeStatus");
      if (status) {
        status.hidden = !state.scopesError;
        status.textContent = status.hidden ? "" : "범위 목록을 불러오지 못했습니다. 전달된 조회 범위는 유지됩니다.";
      }
      const wanted = String(document.getElementById("cdScopeSearch")?.value || "").trim().toLowerCase();
      const fits = (option) => !wanted || [option.label, option.place, ...(option.keys || [])].some((text) => String(text || "").toLowerCase().includes(wanted));
      const known = state.scopeOptions.slice();
      const current = state.selectedNode;
      const isAll = !current || current === "active-scope";
      if (!isAll && !known.some((option) => option.id === current)) known.unshift({ id: current, label: state.selectedScopeLabel || chatScopeName(current), kind: "other" });
      const icon = (src) => {
        const img = el("img", "cd-scope-icon");
        img.src = src;
        img.alt = "";
        return img;
      };
      const row = (option) => ({
        badge: option.kind === "subscription" ? icon("/azure-icons/subscriptions.svg") : option.kind === "group" ? icon("/azure-icons/resource-groups.svg") : null,
        title: option.label,
        sub: option.place || "",
        end: option.id === (isAll ? "active-scope" : current) ? chatT("선택됨", "Selected") : "",
        onOpen: () => {
          setChatScope(option.id, "", true);
          refreshHealthAndContext();
        },
      });
      const section = (title, options) => {
        const shown = options.filter(fits).sort((a, b) => Number(b.id === current) - Number(a.id === current));
        return shown.length ? [el("h4", "cd-scope-heading", title + " " + formatChatNum(shown.length)), parts.list(shown.map(row), { page: 20 })] : [];
      };
      const nodes = [
        ...(wanted ? [] : [parts.list([row({ id: "active-scope", label: chatT("전체 관측 범위", "Full observation scope") })])]),
        ...section(chatT("지금 고른 항목", "Chosen item"), known.filter((option) => option.kind === "other")),
        ...section(chatT("구독", "Subscriptions"), known.filter((option) => option.kind === "subscription")),
        ...section(chatT("리소스 그룹", "Resource groups"), known.filter((option) => option.kind === "group")),
      ];
      if (!nodes.length) nodes.push(el("p", "cd-scope-none", chatT("찾는 이름과 같은 구독이나 리소스 그룹이 없습니다.", "No subscription or resource group has this name.")));
      const hadFocus = host.contains(document.activeElement);
      host.replaceChildren(...nodes);
      host.querySelectorAll(".fp-row").forEach((node) => {
        const chosen = node.querySelector(".fp-row-end")?.textContent !== "";
        node.setAttribute("aria-pressed", String(chosen));
        if (chosen && hadFocus) node.focus();
      });
    }

    function setChatScope(scopeValue, labelOverride, syncUrl) {
      const clean = String(scopeValue || "").trim();
      const isAll = !clean || ["active-scope", "all"].includes(clean.toLowerCase());
      const resolved = isAll ? { id: "active-scope", label: "" } : resolveChatScope(clean);
      const prevNode = state.selectedNode;
      const prevLabel = state.selectedScopeLabel;
      state.selectedNode = resolved.id;
      state.selectedScopeLabel = isAll ? "" : (/^scope-[0-9a-f]{16}/i.test(labelOverride || "") ? "" : labelOverride) || resolved.label;
      const scopeChanged = prevNode !== state.selectedNode || prevLabel !== state.selectedScopeLabel;
      const friendlyLabel = isAll
        ? "전체 관측 범위"
        : shortResourceId(state.selectedScopeLabel);
      state.contextLabel = "AI 채팅 · " + friendlyLabel;
      if (scopeLabelEl && scopeLabelEl.textContent !== friendlyLabel) scopeLabelEl.textContent = friendlyLabel;
      const scopeResetBtnEl = document.getElementById("cdScopeResetBtn");
      if (scopeResetBtnEl) scopeResetBtnEl.hidden = isAll;
      if (inboundContextBarEl && inboundContextTextEl) {
        if (isAll) {
          if (!inboundContextBarEl.hidden) inboundContextBarEl.hidden = true;
        } else {
          const nextInboundText = "연결된 조회 범위: " + friendlyLabel;
          if (inboundContextTextEl.textContent !== nextInboundText) inboundContextTextEl.textContent = nextInboundText;
          if (inboundContextBarEl.hidden) inboundContextBarEl.hidden = false;
        }
      }
      if (syncUrl) {
        try {
          if (window.fdaiUrlState && typeof window.fdaiUrlState.set === "function") {
            window.fdaiUrlState.set(
              { scope: null, subscription: null, node: null, context: isAll ? null : resolved.id, context_label: null, label: null },
              { push: false },
            );
          } else {
            const u = new URL(window.location.href);
            ["scope", "subscription", "context", "node", "context_label", "label"].forEach((k) => u.searchParams.delete(k));
            if (!isAll) u.searchParams.set("context", resolved.id);
            history.replaceState(history.state, "", u.pathname + u.search + u.hash);
          }
        } catch (err) {
          console.warn("Chat scope URL update failed:", err);
          showMicroToast("조회 범위 주소를 갱신하지 못했습니다");
        }
      }
      if (scopeChanged) {
        state.contextSignature = "";
        // The numbers above belong to the place before.
        if (prevNode !== state.selectedNode && (SCOPE_IS_PLACE.test(prevNode) || SCOPE_IS_PLACE.test(state.selectedNode))) {
          state.lastWelcomeSummary = null;
          state.welcomeMetricsSig = "";
          ["kpiResourcesVal", "kpiIncidentsVal", "kpiHilVal"].forEach((id) => {
            const value = document.getElementById(id);
            if (value) value.textContent = chatT("확인 중", "Checking");
          });
          const actsPill = document.getElementById("kpiAuditVal")?.closest(".fp-figure");
          if (actsPill) actsPill.hidden = SCOPE_IS_PLACE.test(state.selectedNode);
        }
        syncQuickCrossLinks(state.lastEvidence?.citations || []);
      }
      syncChatScopeSelect();
    }

    const resetChatScopeToAll = () => {
      state.focusContext = null;
      setChatScope("active-scope", "", true);
      refreshHealthAndContext();
      showMicroToast("조회 범위를 전체 관측 범위로 재설정했습니다");
      inputEl?.focus();
    };
    inboundContextClearEl?.addEventListener("click", resetChatScopeToAll);
    document.getElementById("cdScopeResetBtn")?.addEventListener("click", resetChatScopeToAll);

    // C100-081 & W2-082: Preset category tabs (ops/sec/cost) + keyboard navigation + one-click fill
    const presetTabsEl = document.getElementById("cdPresetTabs");
    const presetChipsEl = document.getElementById("cdPresetChips");
    const presetDockEl = document.getElementById("cdPresetDock");
    const presetToggleEl = document.getElementById("cdPresetToggleBtn");
    const setPresetDockOpen = (open) => {
      if (!presetDockEl) return;
      presetDockEl.hidden = !open;
      presetToggleEl?.setAttribute("aria-expanded", String(open));
    };
    presetToggleEl?.addEventListener("click", () => {
      setSlashPopoverOpen(false);
      setPresetDockOpen(Boolean(presetDockEl?.hidden));
    });
    presetDockEl?.addEventListener("keydown", (ev) => {
      if (ev.key !== "Escape") return;
      ev.stopPropagation();
      setPresetDockOpen(false);
      presetToggleEl?.focus();
    });
    const activatePresetCategory = (cat) => {
      const targetCat = cat || "ops";
      presetTabsEl?.querySelectorAll("[data-preset-tab]").forEach((tab) => {
        const active = (tab.getAttribute("data-preset-tab") || "ops") === targetCat;
        tab.classList.toggle("is-active", active);
        tab.setAttribute("aria-selected", String(active));
        tab.setAttribute("tabindex", active ? "0" : "-1");
      });
      presetChipsEl?.querySelectorAll("[data-preset-cat]").forEach((chip) => {
        chip.hidden = (chip.getAttribute("data-preset-cat") || "ops") !== targetCat;
      });
    };
    presetTabsEl?.addEventListener("click", (ev) => {
      const tab = ev.target instanceof Element ? ev.target.closest("[data-preset-tab]") : null;
      if (tab) activatePresetCategory(tab.getAttribute("data-preset-tab") || "ops");
    });
    presetTabsEl?.addEventListener("keydown", (ev) => {
      const tabs = Array.from(presetTabsEl.querySelectorAll("[data-preset-tab]"));
      if (!tabs.length) return;
      const idx = tabs.indexOf(document.activeElement);
      if (idx < 0) return;
      let next = -1;
      if (ev.key === "ArrowRight") next = (idx + 1) % tabs.length;
      else if (ev.key === "ArrowLeft") next = (idx - 1 + tabs.length) % tabs.length;
      else if (ev.key === "Home") next = 0;
      else if (ev.key === "End") next = tabs.length - 1;
      if (next >= 0) {
        ev.preventDefault();
        const tBtn = tabs[next];
        activatePresetCategory(tBtn.getAttribute("data-preset-tab") || "ops");
        tBtn.focus();
      }
    });
    presetChipsEl?.addEventListener("keydown", (ev) => {
      const chips = Array.from(presetChipsEl.querySelectorAll("[data-preset]")).filter((c) => !c.hidden);
      if (!chips.length) return;
      const idx = chips.indexOf(document.activeElement);
      if (idx < 0) return;
      if (ev.key === "ArrowRight") {
        ev.preventDefault();
        chips[(idx + 1) % chips.length].focus();
      } else if (ev.key === "ArrowLeft") {
        ev.preventDefault();
        chips[(idx - 1 + chips.length) % chips.length].focus();
      }
    });
    presetChipsEl?.addEventListener("click", (ev) => {
      const chip = ev.target instanceof Element ? ev.target.closest("[data-preset]") : null;
      if (!chip || !inputEl) return;
      const preset = (chatIsEn() ? chip.getAttribute("data-preset-en") : "") || chip.getAttribute("data-preset") || "";
      if (!preset) return;
      setSlashPopoverOpen(false);
      recordChatActivity("preset_click", preset.slice(0, 80));
      setPresetDockOpen(false);
      inputEl.value = preset;
      autoGrowTextarea();
      syncSendButtonEmptyState();
      inputEl.focus();
      try {
        const len = inputEl.value.length;
        inputEl.setSelectionRange(len, len);
      } catch (_e) {
        window.__fdaiReportDiag?.("chat", _e);
      }
    });

    // C100-084: One-click resend bar for last stopped/failed prompt
    document.getElementById("cdLastRetryBtn")?.addEventListener("click", () => {
      const lastRetryBarEl = document.getElementById("cdLastRetryBar");
      if (lastRetryBarEl) lastRetryBarEl.hidden = true;
      const lastPrompt = String(state.lastSubmittedPrompt || "").trim();
      if (!lastPrompt) return;
      submitPrompt(lastPrompt, {
        bypassQueue: true,
        attachments: Array.isArray(state.lastSubmittedAttachments) ? state.lastSubmittedAttachments.slice() : [],
      });
    });
    document.getElementById("cdLastRetryDismiss")?.addEventListener("click", () => {
      const lastRetryBarEl = document.getElementById("cdLastRetryBar");
      if (lastRetryBarEl) lastRetryBarEl.hidden = true;
    });

    function applyInboundQueryParams(opts) {
      const fromHistory = Boolean(opts && opts.fromHistory);
      const sp = new URLSearchParams(window.location.search || "");
      const inboundScope =
        sp.get("context") || sp.get("scope") || sp.get("subscription") || sp.get("node") || "";
      const inboundLabel = sp.get("context_label") || sp.get("label") || "";
      setChatScope(inboundScope, inboundLabel, false);

      // 1. Right inspector tab (?insp=evidence|context|lineage)
      const urlInsp = (sp.get("insp") || "").trim();
      if (VALID_INSP_TABS.has(urlInsp)) {
        activateInspectorTab(urlInsp, { skipSave: true, syncUrl: false });
      } else if (fromHistory) {
        activateInspectorTab("evidence", { skipSave: true, syncUrl: false });
      }

      // 2. Right inspector & left history rail open/collapsed (?insp_open=0|1, ?hist=0|1)
      const urlInspOpen = sp.get("insp_open");
      if (urlInspOpen === "0" || urlInspOpen === "1") {
        if (window.innerWidth <= 1280) {
          workspaceEl?.classList.toggle("right-open-mobile", urlInspOpen === "1");
          if (urlInspOpen === "1") workspaceEl?.classList.remove("left-open-mobile");
          syncMobileScrim();
        } else {
          workspaceEl?.classList.toggle("right-collapsed", urlInspOpen === "0");
          syncOverlayAccessibility();
        }
      } else if (fromHistory) {
        if (window.innerWidth <= 1280) {
          workspaceEl?.classList.remove("right-open-mobile");
          syncMobileScrim();
        } else {
          workspaceEl?.classList.remove("right-collapsed");
          syncOverlayAccessibility();
        }
      }

      const urlHist = sp.get("hist");
      if (urlHist === "0" || urlHist === "1") {
        if (window.innerWidth <= 820) {
          workspaceEl?.classList.toggle("left-open-mobile", urlHist === "1");
          if (urlHist === "1") workspaceEl?.classList.remove("right-open-mobile");
          syncMobileScrim();
        } else {
          workspaceEl?.classList.toggle("left-collapsed", urlHist === "0");
          syncOverlayAccessibility();
        }
      } else if (fromHistory) {
        if (window.innerWidth <= 820) {
          workspaceEl?.classList.remove("left-open-mobile");
          syncMobileScrim();
        } else {
          workspaceEl?.classList.remove("left-collapsed");
          syncOverlayAccessibility();
        }
      }

      // 3. Left history category filter (?filter=all|user|incidents|governance) & search (?search=)
      const prevFilter = state.activeFilter;
      const prevSearch = state.searchQuery;
      const rawFilter = (sp.get("filter") || "").trim();
      const nextFilter = VALID_FILTERS.has(rawFilter) ? rawFilter : "all";
      if (rawFilter || fromHistory) {
        state.activeFilter = nextFilter;
        document.querySelectorAll("#cdFilterPills .cd-filter-pill").forEach((p) => {
          p.classList.toggle("is-active", (p.getAttribute("data-filter") || "all") === nextFilter);
          p.setAttribute("aria-pressed", String(p.classList.contains("is-active")));
        });
      }
      const hasSearchParam = sp.has("search");
      const nextSearch = hasSearchParam ? String(sp.get("search") || "").trim() : "";
      if (hasSearchParam || fromHistory) {
        state.searchQuery = nextSearch;
        if (sessionSearchEl && sessionSearchEl.value !== nextSearch) {
          sessionSearchEl.value = nextSearch;
        }
      }

      // 4. Response mode (?mode=operator|discussion) & analysis depth (?tier=auto|t1|t2)
      const urlMode = (sp.get("mode") || "").trim();
      if (modeSelectEl) {
        if (VALID_MODES.has(urlMode)) modeSelectEl.value = urlMode;
        else if (fromHistory) modeSelectEl.value = "operator";
      }
      const urlTier = (sp.get("tier") || "").trim();
      if (tierSelectEl) {
        if (VALID_TIERS.has(urlTier)) tierSelectEl.value = urlTier;
        else if (fromHistory) tierSelectEl.value = "auto";
      }

      // 5. Inbound external prompt & focusContext handoff (?prompt=, ?q=, ?focus_*, sessionStorage)
      if (!fromHistory) {
        let inboundFocus = null;
        try {
          const rawStoredFocus =
            window.sessionStorage.getItem("fdai:chat:focus_context") ||
            window.sessionStorage.getItem("fdai.chat.focusContext");
          if (rawStoredFocus) {
            const parsedFocus = JSON.parse(rawStoredFocus);
            if (parsedFocus && typeof parsedFocus === "object" && !Array.isArray(parsedFocus)) {
              inboundFocus = parsedFocus;
            }
            window.sessionStorage.removeItem("fdai:chat:focus_context");
            window.sessionStorage.removeItem("fdai.chat.focusContext");
          }
        } catch (_e) {
          window.__fdaiReportDiag?.("chat", _e);
        }
        const urlFocusKind = (sp.get("focus_kind") || sp.get("entity_kind") || "").trim();
        const urlFocusId = (sp.get("focus_id") || sp.get("entity_id") || "").trim();
        const urlFocusTitle = (sp.get("focus_title") || sp.get("display_title") || "").trim();
        const urlFocusReason = (sp.get("focus_reason") || sp.get("raw_reason") || "").trim();
        const urlFocusDomain = (sp.get("focus_domain") || sp.get("source_domain") || "").trim();
        const urlFocusPanel = (sp.get("focus_panel") || sp.get("source_panel") || "").trim();
        const urlFocusSeqRaw = Number(sp.get("focus_audit_seq") || sp.get("audit_seq") || "");
        if (urlFocusKind || urlFocusId || urlFocusTitle || urlFocusReason) {
          inboundFocus = {
            source_domain: urlFocusDomain || (inboundFocus?.source_domain || ""),
            source_panel: urlFocusPanel || (inboundFocus?.source_panel || ""),
            entity_kind: urlFocusKind || (inboundFocus?.entity_kind || ""),
            entity_id: urlFocusId || (inboundFocus?.entity_id || ""),
            audit_seq: Number.isFinite(urlFocusSeqRaw) && urlFocusSeqRaw > 0 ? urlFocusSeqRaw : (inboundFocus?.audit_seq || undefined),
            event_type: (sp.get("focus_event") || sp.get("event_type") || inboundFocus?.event_type || "").trim(),
            actor: (sp.get("focus_actor") || sp.get("actor") || inboundFocus?.actor || "").trim(),
            display_title: urlFocusTitle || (inboundFocus?.display_title || ""),
            observed_at: (sp.get("focus_observed_at") || sp.get("observed_at") || inboundFocus?.observed_at || "").trim(),
            raw_reason: urlFocusReason || (inboundFocus?.raw_reason || ""),
          };
        }
        if (inboundFocus) {
          state.focusContext = inboundFocus;
        }
        const inboundPrompt = (sp.get("prompt") || sp.get("q") || "").trim();
        if (inboundPrompt && inputEl) {
          inputEl.value = inboundPrompt;
          autoGrowTextarea();
          syncSendButtonEmptyState();
          if (inboundContextBarEl && inboundContextTextEl) {
            const focusLabel = String(state.focusContext?.display_title || state.focusContext?.entity_id || "").trim();
            inboundContextTextEl.textContent = focusLabel
              ? chatT(
                  `외부 화면 포커스(${focusLabel})와 질문이 입력창에 준비되었습니다.`,
                  `Focus context (${focusLabel}) and prompt are ready in the input box.`,
                )
              : chatT(
                  "외부 화면에서 전달된 질문이 입력창에 준비되었습니다.",
                  "The prompt handed off from another view is ready in the input box.",
                );
            inboundContextBarEl.hidden = false;
          }
        }
      }

      return {
        filterOrSearchChanged: prevFilter !== state.activeFilter || prevSearch !== state.searchQuery,
      };
    }

    function syncScopeFromUrlOrEvent(detail) {
      const src = detail && typeof detail === "object" ? detail : {};
      const params = src.params && typeof src.params === "object" ? src.params : src;
      const nextScope =
        params.context || params.scope || params.subscription || params.node || params.resourceId || params.id || "";
      const hasExplicitScopeKey =
        "context" in params || "scope" in params || "subscription" in params || "node" in params || "resourceId" in params || "id" in params;
      if (!nextScope && !hasExplicitScopeKey && state.selectedNode === "active-scope") return;
      if (!nextScope && !src.params) return;
      const previous = state.selectedNode;
      setChatScope(nextScope, params.context_label || params.label || params.name || "", false);
      if (previous !== state.selectedNode && !isUserInteractingInChat()) refreshHealthAndContext();
    }

    document.getElementById("cdScopeBtn")?.addEventListener("click", () => {
      openDetailDrawer({
        title: "조회 범위",
        meta: "",
        summary: chatT(
          "고른 구독이나 리소스 그룹 안에서만 답합니다. 질문에 다른 구독이나 리소스 이름을 쓰면 그곳을 조회하고, 답에 그렇게 적습니다.",
          "Answers cover only the chosen subscription or resource group. When a question names another one, FDAI reads that one and says so in the answer.",
        ),
      });
      const search = el("input", "cs-input");
      search.type = "search";
      search.id = "cdScopeSearch";
      search.autocomplete = "off";
      search.placeholder = chatT("구독이나 리소스 그룹 이름", "Name of a subscription or resource group");
      search.setAttribute("aria-label", chatT("조회 범위 찾기", "Find a scope"));
      search.addEventListener("input", syncChatScopeSelect);
      const choices = el("div", "cd-scope-choices");
      choices.id = "cdScopeChoices";
      drawerBodyEl.append(search, choices);
      const status = el("p", "");
      status.id = "cdScopeStatus";
      status.setAttribute("role", "status");
      drawerBodyEl.appendChild(status);
      syncChatScopeSelect();
      if (state.scopesError) loadChatScopes();
    });

    // Event delegation for Inspector tabs, Filter pills, Welcome starters, and Slash popover (R039)
    const inspTabsEl = document.querySelector(".cd-insp-tabs");
    inspTabsEl?.addEventListener("click", (ev) => {
      const tabBtn = ev.target instanceof Element ? ev.target.closest("[data-insp-tab]") : null;
      if (tabBtn) activateInspectorTab(tabBtn.getAttribute("data-insp-tab") || "evidence");
    });
    inspTabsEl?.addEventListener("keydown", (ev) => {
      const tabs = Array.from(inspTabsEl.querySelectorAll("[data-insp-tab]"));
      if (!tabs.length) return;
      const curIdx = tabs.indexOf(document.activeElement);
      if (curIdx < 0) return;
      let nextIdx = -1;
      if (ev.key === "ArrowRight") nextIdx = (curIdx + 1) % tabs.length;
      else if (ev.key === "ArrowLeft") nextIdx = (curIdx - 1 + tabs.length) % tabs.length;
      else if (ev.key === "Home") nextIdx = 0;
      else if (ev.key === "End") nextIdx = tabs.length - 1;
      if (nextIdx >= 0) {
        ev.preventDefault();
        const targetBtn = tabs[nextIdx];
        activateInspectorTab(targetBtn.getAttribute("data-insp-tab") || "evidence");
        targetBtn.focus();
      }
    });

    document.getElementById("cdFilterPills")?.addEventListener("click", (ev) => {
      const pill = ev.target instanceof Element ? ev.target.closest("[data-filter]") : null;
      if (!pill) return;
      const nextFilter = pill.getAttribute("data-filter") || "all";
      state.activeFilter = VALID_FILTERS.has(nextFilter) ? nextFilter : "all";
      document.querySelectorAll("#cdFilterPills .cd-filter-pill").forEach((p) => {
        p.classList.toggle("is-active", p === pill);
        p.setAttribute("aria-pressed", String(p === pill));
      });
      syncChatUrlState({ filter: state.activeFilter === "all" ? null : state.activeFilter }, { push: true });
      loadSessions(true);
    });

    let searchTimer = null;
    sessionSearchEl?.addEventListener("input", () => {
      state.searchQuery = (sessionSearchEl.value || "").trim();
      clearTimeout(searchTimer);
      searchTimer = setTimeout(() => {
        syncChatUrlState({ search: state.searchQuery || null }, { push: false });
        loadSessions(true);
      }, 220);
    });

    welcomeHeroEl?.addEventListener("click", (ev) => {
      const btn = ev.target instanceof Element ? ev.target.closest("[data-starter]") : null;
      if (!btn) return;
      const q = (chatIsEn() ? btn.getAttribute("data-starter-en") : "") || btn.getAttribute("data-starter") || "";
      if (inputEl) inputEl.focus();
      if (q) submitPrompt(q);
    });

    function autoGrowTextarea() {
      if (!inputEl) return;
      const val = inputEl.value || "";
      if (!val.includes("\n") && val.length < 44 && state.lastAutoGrowHeight === 28) {
        return;
      }
      if (state.autoGrowRafId) cancelAnimationFrame(state.autoGrowRafId);
      state.autoGrowRafId = requestAnimationFrame(() => {
        state.autoGrowRafId = 0;
        if (!inputEl) return;
        inputEl.style.height = "auto";
        const nextH = Math.max(28, Math.min(inputEl.scrollHeight, 180));
        if (nextH !== state.lastAutoGrowHeight) {
          state.lastAutoGrowHeight = nextH;
          inputEl.style.height = nextH + "px";
        } else {
          inputEl.style.height = state.lastAutoGrowHeight + "px";
        }
      });
    }

    function getVisibleSlashRows() {
      if (!slashPopoverEl) return [];
      return Array.from(slashPopoverEl.querySelectorAll(".cd-slash-row")).filter((r) => !r.hidden);
    }

    function syncSlashSelection() {
      const visible = getVisibleSlashRows();
      if (!visible.length) {
        inputEl?.removeAttribute("aria-activedescendant");
        return;
      }
      state.slashIndex = ((state.slashIndex % visible.length) + visible.length) % visible.length;
      visible.forEach((row, idx) => {
        const selected = idx === state.slashIndex;
        row.setAttribute("aria-selected", String(selected));
        if (selected) {
          if (!row.id) row.id = "cdSlashOpt-" + idx;
          inputEl?.setAttribute("aria-activedescendant", row.id);
          row.scrollIntoView({ block: "nearest" });
        }
      });
    }

    function setSlashPopoverOpen(open) {
      if (!slashPopoverEl) return;
      slashPopoverEl.hidden = !open;
      inputEl?.setAttribute("aria-expanded", String(Boolean(open)));
      if (!open) inputEl?.removeAttribute("aria-activedescendant");
    }

    function updateSlashPopover(rawVal, forceOpen) {
      if (!slashPopoverEl) return;
      const trimmed = String(rawVal || "").trim();
      const isPrefix = trimmed.startsWith("/") && !trimmed.includes(" ");
      if (!forceOpen && !isPrefix) {
        setSlashPopoverOpen(false);
        return;
      }
      const q = isPrefix ? trimmed.toLowerCase() : "/";
      const rows = Array.from(slashPopoverEl.querySelectorAll(".cd-slash-row"));
      let visibleCount = 0;
      rows.forEach((row) => {
        const cmd = String(row.getAttribute("data-cmd") || "").toLowerCase();
        const aliases = String(row.getAttribute("data-aliases") || "")
          .toLowerCase()
          .split(/\s+/)
          .filter(Boolean);
        const txt = String(row.textContent || "").toLowerCase();
        const match =
          q === "/" ||
          cmd.startsWith(q) ||
          aliases.some((a) => a.startsWith(q)) ||
          txt.includes(q.slice(1));
        row.hidden = !match;
        if (match) visibleCount += 1;
      });
      setSlashPopoverOpen(visibleCount > 0);
      state.slashIndex = 0;
      if (visibleCount > 0) syncSlashSelection();
    }

    inputEl?.addEventListener("input", () => {
      autoGrowTextarea();
      syncSendButtonEmptyState();
      updateSlashPopover(inputEl.value, false);
    });

    inputEl?.addEventListener("compositionstart", () => {
      state.imeComposing = true;
    });
    inputEl?.addEventListener("compositionend", () => {
      state.imeComposing = false;
    });

    inputEl?.addEventListener("keydown", (ev) => {
      const isIme = Boolean(ev.isComposing || ev.keyCode === 229 || state.imeComposing);
      if (slashPopoverEl && !slashPopoverEl.hidden) {
        const visible = getVisibleSlashRows();
        if (ev.key === "ArrowDown" && visible.length) {
          ev.preventDefault();
          state.slashIndex = (state.slashIndex + 1) % visible.length;
          syncSlashSelection();
          return;
        }
        if (ev.key === "ArrowUp" && visible.length) {
          ev.preventDefault();
          state.slashIndex = (state.slashIndex - 1 + visible.length) % visible.length;
          syncSlashSelection();
          return;
        }
        if (ev.key === "Tab" && visible.length) {
          ev.preventDefault();
          const chosen = visible[state.slashIndex] || visible[0];
          const cmdText = (chatIsEn() ? chosen.getAttribute("data-slash-en") : "") || chosen.getAttribute("data-slash") || "";
          setSlashPopoverOpen(false);
          inputEl.value = cmdText;
          autoGrowTextarea();
          syncSendButtonEmptyState();
          return;
        }
        if (ev.key === "Enter" && !ev.shiftKey && !isIme && visible.length) {
          ev.preventDefault();
          const chosen = visible[state.slashIndex] || visible[0];
          const cmdText = (chatIsEn() ? chosen.getAttribute("data-slash-en") : "") || chosen.getAttribute("data-slash") || "";
          setSlashPopoverOpen(false);
          inputEl.value = "";
          autoGrowTextarea();
          syncSendButtonEmptyState();
          submitPrompt(cmdText);
          return;
        }
        if (ev.key === "Escape") {
          ev.preventDefault();
          ev.stopPropagation();
          setSlashPopoverOpen(false);
          return;
        }
      }
      if (ev.key === "Escape") {
        if (state.streaming && state.abortController) {
          ev.preventDefault();
          ev.stopPropagation();
          requestStopStreaming();
        }
        return;
      }
      // W4-084: Prompt history navigation via ArrowUp / ArrowDown when slash popover is closed
      if (!isIme && state.promptHistory.length > 0 && (!slashPopoverEl || slashPopoverEl.hidden)) {
        const val = inputEl.value || "";
        const selStart = typeof inputEl.selectionStart === "number" ? inputEl.selectionStart : 0;
        const selEnd = typeof inputEl.selectionEnd === "number" ? inputEl.selectionEnd : 0;
        if (ev.key === "ArrowUp" && (val.length === 0 || (selStart === 0 && selEnd === 0) || state.promptHistoryIdx >= 0)) {
          ev.preventDefault();
          if (state.promptHistoryIdx < 0) {
            state.promptHistoryDraft = val;
            state.promptHistoryIdx = state.promptHistory.length - 1;
          } else if (state.promptHistoryIdx > 0) {
            state.promptHistoryIdx -= 1;
          }
          inputEl.value = state.promptHistory[state.promptHistoryIdx] || "";
          autoGrowTextarea();
          syncSendButtonEmptyState();
          return;
        }
        if (ev.key === "ArrowDown" && state.promptHistoryIdx >= 0) {
          ev.preventDefault();
          if (state.promptHistoryIdx < state.promptHistory.length - 1) {
            state.promptHistoryIdx += 1;
            inputEl.value = state.promptHistory[state.promptHistoryIdx] || "";
          } else {
            state.promptHistoryIdx = -1;
            inputEl.value = state.promptHistoryDraft || "";
            state.promptHistoryDraft = "";
          }
          autoGrowTextarea();
          syncSendButtonEmptyState();
          return;
        }
      }
      if (ev.key === "Enter" && !ev.shiftKey && !isIme) {
        ev.preventDefault();
        composerFormEl?.requestSubmit();
      }
    });

    composerFormEl?.addEventListener("submit", (ev) => {
      ev.preventDefault();
      setSlashPopoverOpen(false);
      const text = (inputEl?.value || "").trim();
      if (!text) return;
      inputEl.value = "";
      clearDraftFromSessionStorage();
      autoGrowTextarea();
      syncSendButtonEmptyState();
      submitPrompt(text);
    });

    function requestStopStreaming() {
      if (!state.streaming || !state.abortController) return;
      state.steerNext = null;
      state.stopRequested = true;
      try { state.abortController.abort(); } catch (_e) { window.__fdaiReportDiag?.("chat", _e); }
      if (state.promptQueue.length > 0) {
        showMicroToast("현재 응답을 중지했습니다 · 예약 " + state.promptQueue.length + "건 보관됨");
      } else {
        showMicroToast("응답 생성을 중지했습니다");
      }
    }

    stopBtnEl?.addEventListener("click", requestStopStreaming);

    document.getElementById("cdSlashBtn")?.addEventListener("click", (ev) => {
      ev.stopPropagation();
      if (slashPopoverEl && !slashPopoverEl.hidden) {
        setSlashPopoverOpen(false);
      } else {
        updateSlashPopover("/", true);
      }
      inputEl?.focus();
    });

    slashPopoverEl?.addEventListener("click", (ev) => {
      const btn = ev.target instanceof Element ? ev.target.closest("[data-slash]") : null;
      if (!btn) return;
      setSlashPopoverOpen(false);
      if (inputEl) {
        inputEl.value = "";
        autoGrowTextarea();
        syncSendButtonEmptyState();
      }
      const slashPrompt = (chatIsEn() ? btn.getAttribute("data-slash-en") : "") || btn.getAttribute("data-slash") || "";
      submitPrompt(slashPrompt);
    });

    document.addEventListener("click", (ev) => {
      if (slashPopoverEl && !slashPopoverEl.hidden) {
        const target = ev.target;
        if (
          target instanceof Node &&
          !slashPopoverEl.contains(target) &&
          target.id !== "cdSlashBtn" &&
          target !== inputEl
        ) {
          setSlashPopoverOpen(false);
        }
      }
    });

    document.addEventListener("keydown", (ev) => {
      if (ev.key === "Tab" && drawerBackdropEl && !drawerBackdropEl.hidden) {
        const panel = document.getElementById("fdaiDrawerPanel");
        const focusable = Array.from(panel.querySelectorAll("button:not(:disabled), a[href], input:not(:disabled), textarea:not(:disabled), select:not(:disabled), summary, [tabindex='0']"))
          .filter((node) => node.getClientRects().length && !node.closest("[hidden]"));
        const first = focusable[0];
        const last = focusable[focusable.length - 1];
        if (first && ((!ev.shiftKey && document.activeElement === last) || (ev.shiftKey && document.activeElement === first) || !panel.contains(document.activeElement))) {
          ev.preventDefault();
          (ev.shiftKey ? last : first).focus();
        }
        return;
      }
      const mod = ev.ctrlKey || ev.metaKey;
      // R047: Ctrl/Cmd+Shift+N starts a fresh conversation
      if (mod && ev.shiftKey && String(ev.key || "").toLowerCase() === "n") {
        ev.preventDefault();
        handleNewChat();
        return;
      }
      // R047: Ctrl/Cmd+K focuses left session search (expands rail if collapsed)
      if (mod && !ev.shiftKey && String(ev.key || "").toLowerCase() === "k") {
        ev.preventDefault();
        if (window.innerWidth <= 820) {
          workspaceEl?.classList.add("left-open-mobile");
          syncMobileScrim();
          syncChatUrlState({ hist: "1" }, { push: false });
        } else if (workspaceEl?.classList.contains("left-collapsed")) {
          workspaceEl.classList.remove("left-collapsed");
          document.getElementById("cdToggleLeftBtn")?.setAttribute("aria-pressed", "true");
          saveChatPrefs();
          syncChatUrlState({ hist: null }, { push: false });
        }
        sessionSearchEl?.focus();
        sessionSearchEl?.select();
        return;
      }
      if (ev.key === "Escape") {
        if (drawerBackdropEl && !drawerBackdropEl.hidden) {
          closeDetailDrawer();
          return;
        }
        if (slashPopoverEl && !slashPopoverEl.hidden) {
          setSlashPopoverOpen(false);
          inputEl?.focus();
          return;
        }
        if (mobileScrimEl && !mobileScrimEl.hidden) {
          closeMobileOverlays(true);
          return;
        }
        if (state.streaming && state.abortController) {
          requestStopStreaming();
        }
      }
    });

    window.addEventListener("resize", () => {
      if (window.innerWidth > 1280) {
        closeMobileOverlays(false);
      } else {
        syncOverlayAccessibility();
      }
    });

    function sanitizeClientFilename(raw) {
      const base = String(raw || "").split(/[\\/]/).pop() || "";
      const cleaned = base.replace(/[\u0000-\u001f\u007f]/g, "").trim().slice(0, 120);
      return cleaned && cleaned !== "." && cleaned !== ".." ? cleaned : "attachment";
    }

    async function stageLocalFileForAnalysis(f) {
      if (!f) return;
      if (window.fdaiChatEngine && typeof window.fdaiChatEngine.inspectAttachmentPreflight === "function") {
        const pre = await window.fdaiChatEngine.inspectAttachmentPreflight(f);
        if (pre && pre.offloadToCli && typeof window.fdaiChatEngine.buildCliOffloadGuidanceCard === "function") {
          state.stagedFile = null;
          state.stagedFileObj = null;
          if (attachmentChipEl) attachmentChipEl.hidden = true;
          if (turnsContainerEl) {
            const card = window.fdaiChatEngine.buildCliOffloadGuidanceCard(pre, (node) => node.remove());
            turnsContainerEl.appendChild(card);
            if (transcriptEl) transcriptEl.scrollTop = transcriptEl.scrollHeight;
          }
          showMicroToast(chatT(
            "대용량/압축 로그 감지 (" + pre.sizeLabel + ") — 로컬 fdai-log CLI 안내를 표시했습니다",
            "Large/compressed log detected (" + pre.sizeLabel + ") — showing local fdai-log CLI instructions"
          ));
          return;
        }
      }
      const safeName = sanitizeClientFilename(f.name);
      state.stagedFile = safeName;
      state.stagedFileObj = f;
      const sizeKb = Math.max(1, Math.round((Number(f.size) || 0) / 1024));
      if (attachmentNameEl) attachmentNameEl.textContent = safeName + " (" + sizeKb.toLocaleString(chatNumberLocale()) + " KB)";
      if (attachmentChipEl) attachmentChipEl.hidden = false;
      showMicroToast(chatT("파일 첨부됨 (메모리 전용 분석): ", "Attached (in-memory analysis only): ") + safeName);
      inputEl?.focus();
    }
    attachBtnEl?.addEventListener("click", () => fileInputEl?.click());
    fileInputEl?.addEventListener("change", () => {
      const f = fileInputEl.files && fileInputEl.files[0];
      if (!f) return;
      stageLocalFileForAnalysis(f);
      fileInputEl.value = "";
    });
    const dropHostEl = document.getElementById("cdComposer") || inputEl?.parentElement;
    if (dropHostEl) {
      dropHostEl.addEventListener("dragover", (ev) => {
        if (ev.dataTransfer && Array.from(ev.dataTransfer.types || []).includes("Files")) {
          ev.preventDefault();
        }
      });
      dropHostEl.addEventListener("drop", (ev) => {
        const f = ev.dataTransfer && ev.dataTransfer.files && ev.dataTransfer.files[0];
        if (!f) return;
        ev.preventDefault();
        stageLocalFileForAnalysis(f);
      });
      inputEl?.addEventListener("paste", (ev) => {
        const f = ev.clipboardData && ev.clipboardData.files && ev.clipboardData.files[0];
        if (!f) return;
        ev.preventDefault();
        stageLocalFileForAnalysis(f);
      });
    }
    attachmentRemoveEl?.addEventListener("click", () => {
      const removedName = state.stagedFile;
      state.stagedFile = null;
      state.stagedFileObj = null;
      if (attachmentChipEl) attachmentChipEl.hidden = true;
      if (removedName) showMicroToast("첨부 파일을 제거했습니다");
      inputEl?.focus();
    });

    window.addEventListener("fdai:live-pulse", (ev) => {
      if (document.visibilityState === "hidden") return;
      const pulse = ev.detail || (window.fdaiV1Live && window.fdaiV1Live.getLastPulse && window.fdaiV1Live.getLastPulse());
      if (!pulse || pulse.measurement_status !== "measured") return;

      // Always merge finite KPI metrics into memory without clobbering existing measured values
      // (delta-only pulses such as { delta_audit: 5, delta_watermark: 3 } have no KPI counts).
      const merged = mergeWelcomeMetrics(state.lastWelcomeSummary, pulse);
      state.lastWelcomeSummary = merged;

      const kpiSig = JSON.stringify([
        merged.azure_resources_total ?? null,
        merged.open_incidents ?? null,
        merged.hil_pending ?? null,
        merged.audits_total ?? null,
      ]);

      // Never disrupt active session view (/chat/sessions/<id>), turns, scroll, inspector,
      // typing/streaming, open drawers/modals, or slash popover on background SSE pulses.
      const onActiveThread = Boolean(
        (turnsContainerEl && turnsContainerEl.children.length > 0) ||
        welcomeHeroEl?.hidden ||
        /^\/chat\/sessions\//.test(window.location.pathname || ""),
      );
      if (onActiveThread || isUserInteractingInChat()) {
        return;
      }

      // Data-signature dedup + cooldown guard for idle /chat welcome KPI pills only.
      const nowMs = Date.now();
      if (kpiSig === state.lastLivePulseSig) return;
      if (nowMs - state.lastLivePulseAt < LIVE_PULSE_COOLDOWN_MS) return;
      state.lastLivePulseSig = kpiSig;
      state.lastLivePulseAt = nowMs;
      applyMetricsToWelcome(merged, { silent: true });
    });

    function cleanupActiveResources() {
      state.contextLoadSeq += 1;
      state.streamSeq += 1;
      state.sessionLoadSeq += 1;
      clearTimeout(searchTimer);
      clearTimeout(state.microToastTimer);
      // W7-076 & W7-083: Clear every tracked setInterval and active streaming timers/readers on pagehide
      if (state.activeIntervals && typeof state.activeIntervals.forEach === "function") {
        Array.from(state.activeIntervals).forEach((id) => untrackChatInterval(id));
        state.activeIntervals.clear();
      }
      if (state.activeLiveTimer !== null) {
        untrackChatInterval(state.activeLiveTimer);
        state.activeLiveTimer = null;
      }
      if (state.inspectorRafId) cancelAnimationFrame(state.inspectorRafId);
      if (state.scrollRafId) cancelAnimationFrame(state.scrollRafId);
      if (state.autoGrowRafId) cancelAnimationFrame(state.autoGrowRafId);
      state.inspectorRafId = 0;
      state.scrollRafId = 0;
      state.autoGrowRafId = 0;
      state.streaming = false;
      purgeLiveWaitCards();
      turnsContainerEl?.setAttribute("aria-busy", "false");
      if (state.abortController) {
        try { state.abortController.abort(); } catch (_e) { window.__fdaiReportDiag?.("chat", _e); }
        state.abortController = null;
      }
      if (state.sessionTurnsAbort) {
        try { state.sessionTurnsAbort.abort(); } catch (_e) { window.__fdaiReportDiag?.("chat", _e); }
        state.sessionTurnsAbort = null;
      }
      if (state.sessionsListAbort) {
        try { state.sessionsListAbort.abort(); } catch (_e) { window.__fdaiReportDiag?.("chat", _e); }
        state.sessionsListAbort = null;
      }
      if (state.pendingDelete) {
        flushPendingDelete(true);
      }
    }

    window.addEventListener("offline", () => {
      const offlineBannerEl = document.getElementById("cdOfflineBanner");
      if (offlineBannerEl) offlineBannerEl.hidden = false;
      syncSendButtonEmptyState();
      setStageStatus(chatT("오프라인 · 연결 대기 중", "Offline · Waiting to reconnect"), "tone-neutral", true);
      showMicroToast(chatT("네트워크가 오프라인입니다. 연결이 복구되면 다시 전송할 수 있습니다", "Network offline. You can send again once reconnected"));
    });
    window.addEventListener("online", () => {
      const offlineBannerEl = document.getElementById("cdOfflineBanner");
      if (offlineBannerEl) offlineBannerEl.hidden = true;
      syncSendButtonEmptyState();
      showMicroToast(chatT("네트워크 연결이 복구되었습니다. 바로 질문을 전송할 수 있습니다", "Network reconnected. Ready to send prompts"));
      refreshHealthAndContext(true);
    });

    // W6-076/078/079: Live KST <-> UTC timestamp refresh on `fdai:timezone-change`
    function refreshChatTimestampsForTimezone() {
      const tzLabel = getActiveTimezoneName();
      const noticeTzEl = document.getElementById("cdThreadNoticeTz");
      if (noticeTzEl) {
        noticeTzEl.textContent = tzLabel === "UTC" ? chatT("UTC 기준", "UTC basis") : chatT("KST 기준", "KST basis");
      }
      document.querySelectorAll("#cdWorkspace [data-ts-iso]").forEach((elNode) => {
        const iso = elNode.getAttribute("data-ts-iso");
        if (!iso) return;
        const nextText = formatKstTime(iso);
        if (elNode.textContent !== nextText) elNode.textContent = nextText;
        elNode.title = nextText;
      });
      if (state.sessions.length) {
        renderSessionList(state.sessions);
      }
      if (state.lastContext) {
        state.contextSignature = "";
        renderInspectorContext(state.lastContext);
      }
    }
    window.addEventListener("fdai:timezone-change", refreshChatTimestampsForTimezone);

    // W6-082: Multi-tab synchronization (`fdai:tab-sync`) for session pins/list/display consistency
    window.addEventListener("fdai:tab-sync", (ev) => {
      const detail = ev && ev.detail && typeof ev.detail === "object" ? ev.detail : {};
      if (detail.domain && detail.domain !== "chat" && detail.domain !== "global") return;
      try {
        restoreChatPrefs();
        syncStarredFilterCount();
        refreshChatTimestampsForTimezone();
        if (!state.streaming) {
          state.sessionsSignature = "";
          loadSessions(true);
        }
      } catch (_e) {
        window.__fdaiReportDiag?.("chat", _e);
      }
    });

    window.addEventListener("pagehide", cleanupActiveResources);
    document.addEventListener("visibilitychange", () => {
      if (document.visibilityState === "hidden") {
        clearTimeout(searchTimer);
        if (state.inspectorRafId) {
          cancelAnimationFrame(state.inspectorRafId);
          state.inspectorRafId = 0;
        }
      }
    });

    async function restoreInboundSession() {
      if (state.streaming) return;
      const targetId = inboundSessionId();
      if (!targetId) return;
      const expectedPath = "/chat/sessions/" + encodeURIComponent(targetId);
      if (window.location.pathname !== expectedPath) {
        syncChatSessionPath(targetId, { push: false, hash: INITIAL_CHAT_HASH });
      }
      const alreadyRendered = targetId === state.activeSessionId && Boolean(turnsContainerEl && turnsContainerEl.children.length > 0);
      if (alreadyRendered) return;
      const match = state.sessions.find((s) => String(s.id) === targetId);
      await selectLiveSession(match || { id: targetId, title: "복원된 대화", record_kind: "user_chat" }, { fromHistory: true });
    }

    function handleHistoryRestore() {
      const nowMs = Date.now();
      const curHref = String(window.location.href || "");
      if (curHref === state.lastHistoryRestoreUrl && nowMs - state.lastHistoryRestoreAt < 150) {
        return;
      }
      state.lastHistoryRestoreUrl = curHref;
      state.lastHistoryRestoreAt = nowMs;
      const previousScope = state.selectedNode;
      const delta = applyInboundQueryParams({ fromHistory: true }) || {};
      syncActiveFilterBar();
      if (previousScope !== state.selectedNode) refreshHealthAndContext();
      if (delta.filterOrSearchChanged) loadSessions(true);
      const targetId = inboundSessionId();
      if (!targetId) {
        if ((turnsContainerEl && turnsContainerEl.children.length > 0) || !String(state.activeSessionId || "").startsWith("conv-")) {
          startNewConversation(true, { fromHistory: true });
        }
        return;
      }
      if (targetId === state.activeSessionId && turnsContainerEl && turnsContainerEl.children.length > 0) {
        scrollToTurnHashIfPresent();
        return;
      }
      restoreInboundSession();
    }

    window.addEventListener("popstate", handleHistoryRestore);
    window.addEventListener("hashchange", () => scrollToTurnHashIfPresent());
    window.addEventListener("fdai:selectionchange", (ev) => {
      if (ev?.detail?.source === "popstate") handleHistoryRestore();
    });
    window.addEventListener("fdai:urlstatechange", (ev) => syncScopeFromUrlOrEvent(ev?.detail));
    window.addEventListener("fdai:graph-node-select", (ev) => syncScopeFromUrlOrEvent(ev?.detail));

    window.addEventListener("fdai:locale-change", () => {
      state.sessionsSignature = "";
      state.citesSignature = "";
      state.contextSignature = "";
      state.welcomeMetricsSig = "";
      setChatScope(state.selectedNode, state.selectedScopeLabel, false);
      syncActiveFilterBar();
      renderQueueBar();
      syncSendButtonEmptyState();
      syncChatScopeSelect();
      syncThreadNotice(state.lastTurnCount);
      if (state.lastWelcomeSummary) {
        applyMetricsToWelcome(state.lastWelcomeSummary);
      } else {
        markMetricsUnmeasured();
      }
      if (state.prevStageStatus && !state.streaming) {
        setStageStatus(state.prevStageStatus.label, state.prevStageStatus.tone, true);
      }
      if (state.lastContext) renderInspectorContext(state.lastContext);
      if (state.lastEvidence || state.lastTrajectory) {
        renderInspectorEvidence(state.lastEvidence || {}, state.lastTrajectory || []);
      } else {
        renderInspectorTrajTimeline([]);
      }
      renderSessionList(state.sessions);
      if (sessionCountEl) {
        sessionCountEl.textContent = chatIsEn() ? formatChatNum(state.sessions.length) : formatChatNum(state.sessions.length) + "건";
      }
      document.querySelectorAll("#cdWorkspace button, #fdaiDrawerPanel button").forEach(annotateChatButton);
      annotateTurnButtons();
    });

    async function boot() {
      document.querySelectorAll("#cdWorkspace button, #fdaiDrawerPanel button").forEach(annotateChatButton);
      restoreChatPrefs();
      applyInboundQueryParams();
      restoreDraftFromSessionStorage();
      renderInspectorTrajTimeline([]);
      syncOverlayAccessibility();
      syncSendButtonEmptyState();
      syncActiveFilterBar();
      await Promise.all([refreshHealthAndContext(), loadSessions(true), loadChatScopes()]);
      await restoreInboundSession();
      inputEl?.focus();
    }

    if (document.readyState === "loading") {
      document.addEventListener("DOMContentLoaded", boot, { once: true });
    } else {
      boot();
    }
  })();
