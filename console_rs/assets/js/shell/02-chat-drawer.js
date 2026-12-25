  function renderChatSidebar() {
    const aside = document.getElementById("fdaiChatSidebar");
    if (!aside) return;
    aside.innerHTML = `
      <div class="chat-resize-handle" id="chatResizeHandle" role="separator" aria-orientation="vertical" aria-label="채팅 사이드바 너비 조절" aria-valuemin="380" aria-valuemax="640" aria-valuenow="450" tabindex="0"></div>
      <div class="chat-head chat-head-slim">
        <div class="chat-head-left">
          <button type="button" class="icon-btn" id="chatHistoryToggle" data-tip="대화 이력" aria-label="대화 이력 열기/닫기" aria-expanded="false">${ICONS.history}</button>
          <h3 class="chat-head-title">AI 어시스턴트</h3>
          <span class="chat-ctx-pill" id="chatCtxBadge">${escapeShellHtml(activeDomainLabel)}</span>
          <span class="cs-badge tone-neutral" id="chatLiveStatusPill"><span class="cs-dot"></span><span>확인 중</span></span>
        </div>
        <div class="chat-head-actions">
          <button type="button" class="icon-btn" id="chatQuickNewBtn" data-tip="새 대화" aria-label="새 대화 시작">+</button>
          <button type="button" class="icon-btn" id="chatInspectorToggle" data-tip="대화 정보 · AI 요약 패널" aria-label="우측 대화 정보 패널 접기/펼치기" aria-pressed="true" hidden>${ICONS.panelRight}</button>
          <button type="button" class="icon-btn" id="chatFullscreenToggle" data-tip="전체화면으로 확장" aria-label="전체화면 모드 전환">${ICONS.expand}</button>
          <button type="button" class="icon-btn" id="chatCloseBtn" data-tip="채팅 닫기 (Esc)" aria-label="채팅 닫기">${ICONS.close}</button>
        </div>
      </div>
      <div class="chat-body-grid has-history" id="chatBodyGrid">
        <div class="chat-history-scrim" id="chatHistoryScrim" hidden></div>
        <div class="chat-history-pane" id="chatHistoryPane" hidden>
          <button type="button" class="cs-btn cs-btn-accent" id="chatNewBtn">+ 새 대화</button>
          <input type="search" class="cs-input" id="chatHistorySearch" placeholder="대화 제목 검색..." aria-label="대화 제목 검색" style="min-width:0;width:100%;height:32px;min-height:32px">
          <div class="seg-group" role="group" aria-label="대화 이력 필터">
            <button type="button" class="seg-btn is-active" data-hist-filter="all">전체</button>
            <button type="button" class="seg-btn" data-hist-filter="unread">안 읽음</button>
            <button type="button" class="seg-btn" data-hist-filter="starred">즐겨찾기</button>
          </div>
          <div id="chatHistoryList" style="display:grid;gap:4px"></div>
        </div>
        <div class="chat-main-col">
          <div class="chat-transcript" id="chatTranscript">
            <div class="chat-transcript-inner" id="chatTranscriptInner"></div>
          </div>
          <form class="chat-composer chat-composer-floating" id="chatForm">
            <div class="chat-composer-inner">
              <div class="slash-popover" id="chatSlashPopover" role="listbox" aria-label="슬래시 명령 자동완성" hidden>
                <button type="button" class="cmd-row" data-slash-pick="/risks 현재 화면 리스크 요약"><span><strong>/risks</strong> · 현재 화면 핵심 리스크 요약</span><span class="cs-badge tone-sre">SRE·보안</span></button>
                <button type="button" class="cmd-row" data-slash-pick="/approvals 승인 대기 우선순위"><span><strong>/approvals</strong> · 승인 대기 우선순위 정리</span><span class="cs-badge tone-human">승인</span></button>
                <button type="button" class="cmd-row" data-slash-pick="/ontology 리소스 관계 및 데이터 계통"><span><strong>/ontology</strong> · 리소스 관계 및 데이터 계통 조회</span><span class="cs-badge tone-live">온톨로지</span></button>
                <button type="button" class="cmd-row" data-slash-pick="/trace 최신 실행 추적 요약"><span><strong>/trace</strong> · 실행 추적 워터폴 및 감사 기록 요약</span><span class="cs-badge tone-neutral">감사</span></button>
              </div>
              <div class="chat-pill-box">
                <input type="file" id="chatFileInput" accept=".csv,.tsv,.xlsx,.json,.jsonl,.gz,.gzip,.zip,.tar,.tgz,.zst,.bz2,.xz" hidden>
                <span class="cs-badge tone-live chat-pill-attach-chip" id="chatAttachmentChip" hidden><span id="chatAttachmentName"></span><button type="button" id="chatAttachmentRemove" aria-label="첨부 제거" style="border:0;background:transparent;color:inherit;cursor:pointer;padding:0 2px;font-weight:700">×</button></span>
                <textarea class="chat-pill-textarea" id="chatInput" rows="1" aria-label="AI 에이전트에게 질문 입력" placeholder="운영 상태, 인시던트, 온톨로지 리소스를 질문하세요... (/ 명령어)"></textarea>
                <div class="chat-pill-bar">
                  <div class="chat-pill-left">
                    <button type="button" class="chat-pill-icon-btn" id="chatAttachBtn" title="자료 첨부" aria-label="자료 첨부">${ICONS.clip}</button>
                    <button type="button" class="chat-pill-icon-btn" id="chatSlashTriggerBtn" title="슬래시 명령어" aria-label="슬래시 명령어">/</button>
                    <select class="chat-ghost-select" id="chatModeSelect" aria-label="대화 모드">
                      <option value="operator">운영자</option>
                      <option value="discussion">토론</option>
                    </select>
                    <select class="chat-ghost-select" id="chatTierSelect" aria-label="모델 티어">
                      <option value="auto">자동 (T0)</option>
                      <option value="t1">T1 고속</option>
                      <option value="t2">T2 심층</option>
                    </select>
                  </div>
                  <div class="chat-pill-right">
                    <span class="toolbar-inline" id="chatBusyControls" hidden>
                      <select class="chat-ghost-select" id="chatBusyMode" aria-label="응답 중 입력 모드">
                        <option value="queue">대기열</option>
                        <option value="steer">조향</option>
                      </select>
                      <button type="button" class="chat-circle-stop" id="chatStopBtn" aria-label="생성 중지" title="생성 중지">■</button>
                    </span>
                    <button type="submit" class="chat-circle-send" id="chatSendBtn" aria-label="전송" title="전송 (Enter)">↑</button>
                  </div>
                </div>
              </div>
            </div>
          </form>
        </div>
        <aside class="chat-inspector-pane" aria-label="대화 정보 및 AI 요약">
          <div class="insp-card">
            <div class="insp-title">대화 정보</div>
            <div class="insp-kv"><span>대상 화면</span><strong id="chatInspContext">${escapeShellHtml(activeDomainLabel)}</strong></div>
            <div class="insp-kv"><span>권한 경계</span><strong>조회 전용 · 실측 기준</strong></div>
          </div>
        </aside>
      </div>
    `;

    syncChatSidebarForDataMode();
    if (isShellLiveMode()) refreshLiveSidebarState().catch(() => {});
    window.addEventListener("fdai:data-mode-change", () => {
      syncChatSidebarForDataMode();
      if (isShellLiveMode()) refreshLiveSidebarState().catch(() => {});
    });
    window.addEventListener("fdai:live-pulse", () => {
      if (isShellLiveMode() && activeDomain !== "chat") {
        syncChatSidebarForDataMode({ fromPulse: true });
      }
    });

    document.getElementById("chatCloseBtn")?.addEventListener("click", () => toggleChatSidebar(false));
    document.getElementById("chatFullscreenToggle")?.addEventListener("click", () => setChatFullscreen(!chatFullscreen));
    document.getElementById("chatInspectorToggle")?.addEventListener("click", (e) => {
      const hidden = aside.classList.toggle("is-insp-hidden");
      e.currentTarget.setAttribute("aria-pressed", String(!hidden));
    });
    document.getElementById("chatHistoryToggle")?.addEventListener("click", () => {
      if (chatFullscreen) fullHistoryOpen = !fullHistoryOpen;
      else dockHistoryOpen = !dockHistoryOpen;
      syncChatVisibility();
    });
    document.getElementById("chatHistoryScrim")?.addEventListener("click", () => {
      dockHistoryOpen = false;
      syncChatVisibility();
    });
    document.getElementById("chatHistorySearch")?.addEventListener("input", renderHistoryItems);
    aside.querySelectorAll("[data-hist-filter]").forEach((btn) => {
      btn.addEventListener("click", () => {
        histFilter = btn.getAttribute("data-hist-filter") || "all";
        aside.querySelectorAll("[data-hist-filter]").forEach((b) => b.classList.toggle("is-active", b === btn));
        renderHistoryItems();
      });
    });
    document.getElementById("chatModeSelect")?.addEventListener("change", (e) => { chatMode = e.target.value; });
    document.getElementById("chatTierSelect")?.addEventListener("change", (e) => { chatTier = e.target.value; });
    const chatFileInput = document.getElementById("chatFileInput");
    document.getElementById("chatAttachBtn")?.addEventListener("click", () => {
      if (chatFileInput) {
        chatFileInput.click();
        return;
      }
      if (!isShellLiveMode()) {
        stagedFile = "aks-oomkill-snapshot.log (18 KB)";
        const chip = document.getElementById("chatAttachmentChip");
        const nm = document.getElementById("chatAttachmentName");
        if (nm) nm.textContent = `첨부: ${stagedFile}`;
        if (chip) chip.hidden = false;
      }
    });
    const handleDrawerFilePick = async (f) => {
      if (!f) return;
      if (window.fdaiChatEngine && typeof window.fdaiChatEngine.inspectAttachmentPreflight === "function") {
        const pre = await window.fdaiChatEngine.inspectAttachmentPreflight(f);
        if (pre && pre.offloadToCli && typeof window.fdaiChatEngine.buildCliOffloadGuidanceCard === "function") {
          stagedFile = null;
          stagedFileObj = null;
          const chip = document.getElementById("chatAttachmentChip");
          if (chip) chip.hidden = true;
          const transcriptInner = document.getElementById("chatTranscriptInner");
          if (transcriptInner) {
            const card = window.fdaiChatEngine.buildCliOffloadGuidanceCard(pre, (node) => node.remove());
            transcriptInner.appendChild(card);
            const scroller = document.getElementById("chatTranscript");
            if (scroller) scroller.scrollTop = scroller.scrollHeight;
          }
          const isEn = String(document.documentElement.lang || "").toLowerCase().startsWith("en");
          showToast(isEn
            ? `Large/compressed log detected (${pre.sizeLabel}) — showing local fdai-log CLI instructions.`
            : `대용량/압축 로그 감지 (${pre.sizeLabel}) — 로컬 fdai-log CLI 안내를 표시했습니다.`);
          return;
        }
      }
      stagedFileObj = f;
      const safeName = String(f.name || "attachment").replace(/\\/g, "/").split("/").pop().slice(0, 120);
      stagedFile = safeName;
      const sizeKb = Math.max(1, Math.round((Number(f.size) || 0) / 1024));
      const chip = document.getElementById("chatAttachmentChip");
      const nm = document.getElementById("chatAttachmentName");
      if (nm) nm.textContent = `${safeName} (${sizeKb.toLocaleString()} KB)`;
      if (chip) chip.hidden = false;
      const isEnAttach = String(document.documentElement.lang || "").toLowerCase().startsWith("en");
      showToast(isEnAttach
        ? `Attached (in-memory analysis only): ${safeName}`
        : `파일 첨부됨 (메모리 전용 분석): ${safeName}`);
    };
    chatFileInput?.addEventListener("change", () => {
      const f = chatFileInput.files && chatFileInput.files[0];
      chatFileInput.value = "";
      void handleDrawerFilePick(f);
    });
    const drawerComposer = document.getElementById("chatForm");
    if (drawerComposer) {
      drawerComposer.addEventListener("dragover", (ev) => {
        if (ev.dataTransfer && Array.from(ev.dataTransfer.types || []).includes("Files")) {
          ev.preventDefault();
        }
      });
      drawerComposer.addEventListener("drop", (ev) => {
        const f = ev.dataTransfer && ev.dataTransfer.files && ev.dataTransfer.files[0];
        if (!f) return;
        ev.preventDefault();
        void handleDrawerFilePick(f);
      });
      drawerComposer.addEventListener("paste", (ev) => {
        const f = ev.clipboardData && ev.clipboardData.files && ev.clipboardData.files[0];
        if (!f) return;
        ev.preventDefault();
        void handleDrawerFilePick(f);
      });
    }
    document.getElementById("chatAttachmentRemove")?.addEventListener("click", () => {
      stagedFile = null;
      stagedFileObj = null;
      const chip = document.getElementById("chatAttachmentChip");
      if (chip) chip.hidden = true;
    });
    const slashPop = document.getElementById("chatSlashPopover");
    aside.querySelectorAll("[data-slash-pick]").forEach((btn) => {
      btn.addEventListener("click", () => {
        if (slashPop) slashPop.hidden = true;
        const inp = document.getElementById("chatInput");
        if (inp) inp.value = "";
        appendUserAndAgentTurn(btn.getAttribute("data-slash-pick") || "");
      });
    });
    aside.querySelectorAll("[data-slash-cmd]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const cmd = btn.getAttribute("data-slash-cmd") || "";
        appendUserAndAgentTurn(`${cmd} — ${currentPanelTitle} 기준 조회`);
      });
    });
    const triggerNewChat = () => {
      window.__fdaiPendingPrefillFocus = null;
      window.__fdaiPendingPrefillText = "";
      if (typeof setChatFocusIndicator === "function") setChatFocusIndicator(null);
      if (isShellLiveMode()) {
        liveChatActiveId = `conv-${Date.now()}`;
        renderActiveThread(null);
        renderHistoryItems();
        syncShellChatUrl();
        if (!chatFullscreen) { dockHistoryOpen = false; syncChatVisibility(); }
        document.getElementById("chatInput")?.focus();
        return;
      }
      const nt = { id: `t-${Date.now()}`, title: `${currentPanelTitle} 새 질의`, sub: "방금 전 · 새 대화", unread: false, starred: false, user: "", agent: "", messages: [] };
      CHAT_THREADS.unshift(nt);
      activeThreadId = nt.id;
      renderHistoryItems();
      const inner = document.getElementById("chatTranscriptInner");
      if (inner) {
        inner.innerHTML = `<div class="chat-turn-agent" data-chat-welcome="1"><div class="chat-turn-meta"><strong>Bragi</strong><span>새 대화 · ${escapeShellHtml(currentPanelTitle)}</span></div><div class="agent-prose"><p><strong>${escapeShellHtml(currentPanelTitle)}</strong> 컨텍스트로 새 대화를 시작했습니다. 아래 추천 질문을 누르거나 직접 입력하세요.</p></div><div class="chat-followups"><button type="button" class="signal-chip" data-starter-prompt="${escapeShellHtml(currentPanelTitle)}에서 가장 시급한 리스크 3건을 요약해 줘">시급한 리스크 3건 요약</button><button type="button" class="signal-chip" data-starter-prompt="승인 대기 중인 고위험(A3) 항목의 롤백 검증 상태를 알려줘">승인 대기 롤백 검증 확인</button><button type="button" class="signal-chip" data-starter-prompt="미수집·지연 수집기 원인과 연결 방법을 안내해 줘">미수집 지표 연결 안내</button></div></div>`;
        inner.querySelectorAll("[data-starter-prompt]").forEach((b) => {
          b.addEventListener("click", () => appendUserAndAgentTurn(b.getAttribute("data-starter-prompt") || ""));
        });
      }
      if (!chatFullscreen) { dockHistoryOpen = false; syncChatVisibility(); }
      document.getElementById("chatInput")?.focus();
    };
    document.getElementById("chatNewBtn")?.addEventListener("click", triggerNewChat);
    document.getElementById("chatQuickNewBtn")?.addEventListener("click", triggerNewChat);

    // Slash popover real-time prefix filtering + keyboard navigation + outside click close
    let slashActiveIdx = -1;
    const getVisibleSlashItems = () =>
      slashPop ? Array.from(slashPop.querySelectorAll("button, [data-slash-cmd]")).filter((b) => !b.hidden) : [];
    const syncSlashSelection = () => {
      const items = getVisibleSlashItems();
      if (!items.length) { slashActiveIdx = -1; return; }
      if (slashActiveIdx < 0 || slashActiveIdx >= items.length) slashActiveIdx = 0;
      items.forEach((b, i) => {
        const active = i === slashActiveIdx;
        b.classList.toggle("is-active", active);
        b.setAttribute("aria-selected", String(active));
      });
    };
    const filterSlashPopover = (rawVal) => {
      if (!slashPop) return;
      const val = String(rawVal || "").trim();
      if (!val.startsWith("/")) { slashPop.hidden = true; slashActiveIdx = -1; return; }
      const q = val.toLowerCase();
      const all = Array.from(slashPop.querySelectorAll("button, [data-slash-cmd]"));
      let visCount = 0;
      all.forEach((b) => {
        const cmd = (b.getAttribute("data-slash-cmd") || b.textContent || "").toLowerCase();
        const match = q === "/" || cmd.includes(q);
        b.hidden = !match;
        if (match) visCount += 1;
      });
      slashPop.hidden = visCount === 0;
      slashActiveIdx = visCount > 0 ? 0 : -1;
      syncSlashSelection();
    };
    document.addEventListener("click", (ev) => {
      if (!slashPop || slashPop.hidden) return;
      if (slashPop.contains(ev.target) || ev.target === document.getElementById("chatSlashTriggerBtn") || ev.target === document.getElementById("chatInput")) return;
      slashPop.hidden = true;
    });
    document.getElementById("chatSlashTriggerBtn")?.addEventListener("click", () => {
      if (!slashPop) return;
      if (slashPop.hidden) filterSlashPopover("/");
      else slashPop.hidden = true;
      document.getElementById("chatInput")?.focus();
    });
    document.getElementById("chatStopBtn")?.addEventListener("click", () => {
      if (shellStreamAbortController) {
        try { shellStreamAbortController.abort(); } catch (_e) { if (window.__fdaiReportDiag) window.__fdaiReportDiag("shell", _e); }
      }
      shellPromptQueue.length = 0;
      isBusy = false;
      const busy = document.getElementById("chatBusyControls");
      const sendBtn = document.getElementById("chatSendBtn");
      if (busy) busy.hidden = true;
      if (sendBtn) sendBtn.hidden = false;
    });
    const syncShellSendState = () => {
      const inp = document.getElementById("chatInput");
      const sendBtn = document.getElementById("chatSendBtn");
      if (!sendBtn) return;
      const empty = !(inp && String(inp.value || "").trim());
      sendBtn.classList.toggle("is-empty", empty);
    };
    const autoGrowShellInput = () => {
      const inp = document.getElementById("chatInput");
      if (!inp) return;
      inp.style.height = "auto";
      inp.style.height = `${Math.min(inp.scrollHeight, 160)}px`;
      syncShellSendState();
    };
    syncShellSendState();
    document.getElementById("chatForm")?.addEventListener("submit", (ev) => {
      ev.preventDefault();
      if (slashPop) slashPop.hidden = true;
      const input = document.getElementById("chatInput");
      const text = (input?.value || "").trim();
      if (!text) return;
      input.value = "";
      autoGrowShellInput();
      const prefillFc = window.__fdaiPendingPrefillFocus || null;
      const prefillTxt = String(window.__fdaiPendingPrefillText || "").trim();
      window.__fdaiPendingPrefillFocus = null;
      window.__fdaiPendingPrefillText = "";
      const reusePrefillFocus = prefillFc && prefillTxt && (text === prefillTxt || (prefillFc.display_title && text.includes(prefillFc.display_title)));
      appendUserAndAgentTurn(text, reusePrefillFocus ? { focusContext: prefillFc } : undefined);
    });
    document.getElementById("chatInput")?.addEventListener("input", (ev) => {
      autoGrowShellInput();
      filterSlashPopover(ev.target.value || "");
    });
    document.getElementById("chatInput")?.addEventListener("keydown", (ev) => {
      if (slashPop && !slashPop.hidden) {
        const items = getVisibleSlashItems();
        if (ev.key === "Escape") { ev.preventDefault(); ev.stopPropagation(); slashPop.hidden = true; return; }
        if (ev.key === "ArrowDown" && items.length) {
          ev.preventDefault();
          slashActiveIdx = (slashActiveIdx + 1) % items.length;
          syncSlashSelection();
          return;
        }
        if (ev.key === "ArrowUp" && items.length) {
          ev.preventDefault();
          slashActiveIdx = (slashActiveIdx - 1 + items.length) % items.length;
          syncSlashSelection();
          return;
        }
        if ((ev.key === "Enter" || ev.key === "Tab") && items.length && slashActiveIdx >= 0) {
          ev.preventDefault();
          items[slashActiveIdx].click();
          slashPop.hidden = true;
          syncShellSendState();
          return;
        }
      }
      if (ev.key === "Enter" && !ev.shiftKey) {
        ev.preventDefault();
        document.getElementById("chatForm")?.requestSubmit();
      }
    });

    // Drag & keyboard resize handle (380px - 640px)
    const handle = document.getElementById("chatResizeHandle");
    let resizing = false;
    handle?.addEventListener("mousedown", (e) => { e.preventDefault(); resizing = true; });
    window.addEventListener("mousemove", (e) => {
      if (!resizing || chatFullscreen) return;
      const w = Math.max(380, Math.min(640, window.innerWidth - e.clientX));
      document.documentElement.style.setProperty("--chat-w", `${w}px`);
      handle?.setAttribute("aria-valuenow", String(Math.round(w)));
    });
    window.addEventListener("mouseup", () => { resizing = false; });
    handle?.addEventListener("keydown", (e) => {
      if (chatFullscreen) return;
      const cur = parseInt(getComputedStyle(document.documentElement).getPropertyValue("--chat-w"), 10) || 450;
      if (e.key === "ArrowLeft" || e.key === "ArrowRight") {
        e.preventDefault();
        const next = Math.max(380, Math.min(640, cur + (e.key === "ArrowLeft" ? 24 : -24)));
        document.documentElement.style.setProperty("--chat-w", `${next}px`);
        handle.setAttribute("aria-valuenow", String(next));
      }
    });
    syncChatVisibility();
  }

  let shellStreamAbortController = null;
  const shellPromptQueue = [];

  function inferFocusEntityKind(panelId, title, itemId) {
    const p = String(panelId || "").toLowerCase();
    const t = String(title || "").toLowerCase();
    const id = String(itemId || "").toLowerCase();
    if (p === "rules" || p === "change-policies" || t.includes("t0_opa_eval") || t.includes("*.rego") || t.includes("정책·보안 일괄 점검")) return "policy_evaluation";
    if (p === "promotion-gates" || p === "trust-routing") return "rule";
    if (t.includes("삭제 감지") || t.includes("resource_deleted")) return "deleted_resource";
    if (p === "hil-queue" || id.startsWith("hil:") || id.startsWith("hil-")) return "hil_approval";
    if (p === "change-requests" || p === "change-calendar" || id.startsWith("chg-")) return "change_request";
    if (p === "incidents" || id.startsWith("inc:") || id.startsWith("inc-")) return "incident";
    if (p === "code-security" || p === "vulnerability-risk" || id.startsWith("cve-") || id.startsWith("cs-")) return "code_finding";
    if (p === "audit" || p === "trace" || p === "rca" || id.startsWith("audit:") || id.startsWith("audit-")) return "audit_event";
    if (p === "reports" || p === "browser-evidence" || p === "conversation-search") return "report";
    if (p === "capabilities") return "capability";
    if (p === "agents" || p === "pantheon" || p === "handover" || p === "agent-activity") return "agent";
    if (p === "skills") return "skill";
    if (p === "documents" || p === "knowledge" || p === "github" || p === "gitlab" || p === "azure-devops") return "governance_doc";
    if (p === "workflow-apps" || p === "workflow-builder" || p === "automation-blueprints" || p === "processes" || p === "scheduler-runs" || p === "background-tasks") return "workflow";
    if (p === "configuration-baselines" || p === "alert-quality" || p === "detection-readiness") return "baseline";
    if (p === "cost-governance" || p === "llm-cost") return "cost_governance";
    if (p === "labs" || p === "aks-commerce" || p === "assurance-twin" || p === "forecast-learning" || p === "conversation-assurance" || p === "context-selection-comparisons" || p === "agent-gateway") return "lab_experiment";
    if (p.startsWith("settings-")) return "setting";
    if (p === "live" || p === "gpu" || t.includes("azure-monitor-metrics") || t.includes("관측 소스")) return "observer_source";
    if (p === "ontology" || p === "architecture" || p === "blast-radius" || p === "scope" || id.startsWith("/subscriptions/")) return "azure_resource";
    return "panel";
  }

  function sanitizeClientFocusContext(fc) {
    if (!fc || typeof fc !== "object") return null;
    const clean = (v, max) => String(v ?? "").replace(/[\u0000-\u001f\u007f]/g, " ").trim().slice(0, max);
    const seqNum = Number(fc.audit_seq);
    return {
      source_domain: clean(fc.source_domain, 48),
      source_panel: clean(fc.source_panel, 64),
      entity_kind: clean(fc.entity_kind, 48),
      entity_id: clean(fc.entity_id, 180),
      audit_seq: Number.isFinite(seqNum) && seqNum > 0 ? Math.floor(seqNum) : null,
      event_type: clean(fc.event_type, 96),
      actor: clean(fc.actor, 80),
      display_title: clean(fc.display_title, 180),
      observed_at: clean(fc.observed_at, 64),
      raw_reason: clean(fc.raw_reason, 260),
    };
  }

  function setChatFocusIndicator(focusContext) {
    const host = document.getElementById("chatContextBadge") || document.querySelector(".chat-sidebar-head .cs-badge, .chat-ctx-pill");
    if (!host) return;
    if (focusContext && focusContext.display_title) {
      if (!host.dataset.origLabel) host.dataset.origLabel = host.textContent || "";
      const shortTitle = focusContext.display_title.slice(0, 34);
      const seqTxt = focusContext.audit_seq ? ` #${focusContext.audit_seq}` : "";
      host.textContent = `참조: ${shortTitle}${seqTxt}`;
      host.setAttribute("title", `${focusContext.entity_kind || "context"} · ${focusContext.display_title}`);
    } else if (host.dataset.origLabel) {
      host.textContent = host.dataset.origLabel;
      host.removeAttribute("title");
      delete host.dataset.origLabel;
    }
  }

  function appendUserAndAgentTurn(text, extraOpts) {
    const inner = document.getElementById("chatTranscriptInner");
    const scroller = document.getElementById("chatTranscript");
    const busy = document.getElementById("chatBusyControls");
    if (!inner) return;
    const focusContext = sanitizeClientFocusContext(extraOpts && typeof extraOpts.focusContext === "object" ? extraOpts.focusContext : null);
    if (extraOpts && extraOpts.freshSession && isShellLiveMode()) {
      liveChatActiveId = `conv-${Date.now()}`;
      inner.innerHTML = "";
      syncShellChatUrl();
    }
    setChatFocusIndicator(focusContext);
    const attachedFiles = stagedFile ? [stagedFile] : [];
    const attachedFileObj = stagedFileObj;
    stagedFile = null;
    stagedFileObj = null;
    const chip = document.getElementById("chatAttachmentChip");
    if (chip) chip.hidden = true;

    if (isShellLiveMode() && !(window.fdaiChatEngine && typeof window.fdaiChatEngine.streamTurn === "function") && !(extraOpts && extraOpts._chatEngineRetry)) {
      ensureChatEngineLoaded().then((ok) => {
        if (ok) {
          appendUserAndAgentTurn(text, Object.assign({}, extraOpts || {}, { _chatEngineRetry: true }));
        }
      });
      return;
    }
    if (isShellLiveMode() && window.fdaiChatEngine && typeof window.fdaiChatEngine.streamTurn === "function") {
      const busySel = document.getElementById("chatBusyMode");
      const busyModeVal = busySel ? busySel.value : "queue";
      if (isBusy && shellStreamAbortController) {
        if (busyModeVal === "queue") {
          shellPromptQueue.push({ text, focusContext });
          showToast(`대기열에 질의를 예약했습니다 (${shellPromptQueue.length}건 대기 중).`);
          return;
        }
        // steer mode: abort current turn and immediately steer with new prompt
        try { shellStreamAbortController.abort(); } catch (_e) { if (window.__fdaiReportDiag) window.__fdaiReportDiag("shell", _e); }
      }
      const ctrl = new AbortController();
      shellStreamAbortController = ctrl;
      isBusy = true;
      const sendBtn = document.getElementById("chatSendBtn");
      if (busy) busy.hidden = false;
      if (sendBtn) sendBtn.hidden = false;
      const stopBtn = document.getElementById("chatStopBtn");
      if (stopBtn) {
        stopBtn.onclick = () => {
          shellPromptQueue.length = 0;
          try { ctrl.abort(); } catch (_e) { if (window.__fdaiReportDiag) window.__fdaiReportDiag("shell", _e); }
        };
      }
      window.fdaiChatEngine
        .streamTurn({
          message: text,
          sessionId: liveChatActiveId || "active",
          mode: chatMode,
          tier: chatTier,
          context: `${activeDomainLabel} / ${currentPanelTitle}`,
          selectedNode: (focusContext && focusContext.entity_kind === "azure_resource" && focusContext.entity_id)
            ? focusContext.entity_id
            : "active-scope",
          busyMode: busyModeVal,
          attachments: attachedFiles,
          attachmentFile: attachedFileObj,
          focusContext,
          includeVisuals: window.fdaiChatVisuals
            ? window.fdaiChatVisuals.isEnabled(chatFullscreen ? "fullscreen" : "sidebar")
            : chatFullscreen,
          transcriptEl: inner,
          scrollerEl: scroller,
          signal: ctrl.signal,
          onQuickAsk: (q) => appendUserAndAgentTurn(q),
        })
        .then((res) => {
          if (res && res.sessionId) {
            liveChatActiveId = res.sessionId;
            syncShellChatUrl();
          }
          refreshLiveSidebarState().catch(() => {});
        })
        .finally(() => {
          if (shellStreamAbortController === ctrl) {
            shellStreamAbortController = null;
            isBusy = false;
            if (busy) busy.hidden = true;
            if (sendBtn) sendBtn.hidden = false;
            if (shellPromptQueue.length > 0) {
              const nextItem = shellPromptQueue.shift();
              if (nextItem) {
                const nextText = typeof nextItem === "string" ? nextItem : nextItem.text;
                const nextFocus = typeof nextItem === "object" ? nextItem.focusContext : null;
                if (nextText) window.setTimeout(() => appendUserAndAgentTurn(nextText, { focusContext: nextFocus }), 60);
              }
            }
          }
        });
      return;
    }

    // Remove welcome placeholder in Sample/fallback mode too
    inner.querySelectorAll("[data-chat-welcome], [data-chat-empty-state]").forEach((n) => n.remove());

    const now = new Date().toTimeString().slice(0, 5);
    const att = attachedFiles.length ? `<div class="chat-turn-meta">첨부: ${escapeShellHtml(attachedFiles[0])}</div>` : "";

    const u = document.createElement("div");
    u.className = "chat-turn-user";
    u.innerHTML = `<div class="chat-turn-meta"><span>운영자</span><span>${now}</span></div>${att}<div class="chat-bubble-user"></div>`;
    u.querySelector(".chat-bubble-user").textContent = text;
    inner.appendChild(u);

    isBusy = true;
    if (busy) busy.hidden = false;
    const grounding = document.createElement("div");
    grounding.className = "chat-turn-agent";
    grounding.innerHTML = `<div class="chat-turn-meta"><strong>Bragi</strong><span class="cs-badge tone-sre"><span class="cs-dot"></span>관련 정보 확인 중</span></div><div class="agent-prose"><p>1. 현재 화면 스냅샷 수집 → 2. 온톨로지·정책 가드 대조 → 3. 내용 확인 중...</p></div>`;
    inner.appendChild(grounding);
    if (scroller) scroller.scrollTop = scroller.scrollHeight;

    if (isShellLiveMode()) {
      fetch("/api/v1/chat/messages", {
        method: "POST",
        headers: { "Content-Type": "application/json", Accept: "application/json" },
        body: JSON.stringify({
          message: text,
          session_id: liveChatActiveId || "active",
          panel_id: currentPanelId,
          domain: activeDomain,
          selected_node: (focusContext && focusContext.entity_kind === "azure_resource" && focusContext.entity_id)
            ? focusContext.entity_id
            : "active-scope",
          context: `${activeDomainLabel} / ${currentPanelTitle}`,
          focus_context: focusContext || undefined,
          mode: chatMode,
          tier: chatTier,
        }),
      })
        .then(async (resp) => {
          const data = await resp.json().catch(() => null);
          return { ok: resp.ok, status: resp.status, data };
        })
        .then((res) => {
          isBusy = false;
          if (busy) busy.hidden = true;
          if (res.ok && res.data && res.data.session_id) {
            liveChatActiveId = String(res.data.session_id);
            syncShellChatUrl();
          }
          const answer = res.ok && res.data && (res.data.reply || res.data.answer || res.data.content || res.data.message);
          if (answer) {
            const metaDiv = document.createElement("div");
            metaDiv.className = "chat-turn-meta";
            const st = document.createElement("strong");
            st.textContent = "Bragi";
            const bdg = document.createElement("span");
            bdg.className = "cs-badge tone-live";
            const dot = document.createElement("span");
            dot.className = "cs-dot";
            bdg.append(dot, document.createTextNode("로컬 DB 실측"));
            metaDiv.append(st, bdg);
            const proseDiv = document.createElement("div");
            proseDiv.className = "agent-prose";
            const p = document.createElement("p");
            if (window.fdaiCodeHighlight && typeof window.fdaiCodeHighlight.renderInlineMarkdown === "function") {
              window.fdaiCodeHighlight.renderInlineMarkdown(p, String(answer));
            } else {
              p.textContent = String(answer);
            }
            proseDiv.appendChild(p);
            grounding.replaceChildren(metaDiv, proseDiv);
          } else {
            const reason = (res.data && (res.data.reason || res.data.error || res.data.detail)) || (res.status ? `HTTP ${res.status}` : "실측 백엔드 미연결");
            grounding.innerHTML = `
              <div class="chat-turn-meta"><strong>Bragi</strong><span class="cs-badge tone-neutral"><span class="cs-dot"></span>미연결 · 미측정</span></div>
              <div class="agent-prose"><p>실측 대화 응답을 받지 못했습니다 (${escapeShellHtml(reason)}). Live 모드에서는 예제 답변을 생성하지 않습니다.</p></div>
            `;
          }
          if (scroller) scroller.scrollTop = scroller.scrollHeight;
        })
        .catch(() => {
          isBusy = false;
          if (busy) busy.hidden = true;
          grounding.innerHTML = `
            <div class="chat-turn-meta"><strong>Bragi</strong><span class="cs-badge tone-neutral"><span class="cs-dot"></span>미연결</span></div>
            <div class="agent-prose"><p>대화 서버에 연결할 수 없습니다. Live 모드에서는 예제 답변을 생성하지 않습니다.</p></div>
          `;
          if (scroller) scroller.scrollTop = scroller.scrollHeight;
        });
      return;
    }

    window.setTimeout(() => {
      if (!isBusy) return;
      isBusy = false;
      if (busy) busy.hidden = true;
      const replyText = `${currentPanelTitle} 컨텍스트에서 질의를 검증했습니다. 관련 감사 로그와 정책 가드 기준 정책 위반은 0건이며, 변경이 필요한 작업은 조회 전용 정책에 따라 승인 요청을 통해서만 진행됩니다.`;
      const curT = CHAT_THREADS.find((x) => x.id === activeThreadId);
      if (curT) {
        if (!curT.messages) curT.messages = [];
        curT.messages.push({ ts: now, user: text, agent: replyText });
        curT.sub = `방금 전 · 메시지 ${curT.messages.length + (curT.user ? 1 : 0)}건`;
        renderHistoryItems();
      }
      grounding.innerHTML = `
        <div class="chat-turn-meta"><strong>Bragi · 운영 에이전트</strong><span class="cs-badge tone-live"><span class="cs-dot"></span>${escapeShellHtml(chatTier.toUpperCase())} · ${chatMode === "operator" ? "운영자" : "에이전트 토론"}</span></div>
        ${buildRichAgentReplyHtml({
          prose: replyText,
          proposalTitle: `작업 제안 초안 · ${currentPanelTitle} 후속 점검`,
          primaryHref: panelUrl("hil-queue"),
          primaryLabel: "승인 요청 열기 →",
          secondaryHref: panelUrl("audit"),
          secondaryLabel: "운영 이력 보기 →"
        })}
      `;
      wireRichReplyEvents(grounding);
      if (scroller) scroller.scrollTop = scroller.scrollHeight;
    }, 280);
  }

  function syncChatVisibility() {
    const aside = document.getElementById("fdaiChatSidebar");
    const trigger = document.getElementById("fdaiChatTrigger");
    const fsBtn = document.getElementById("chatFullscreenToggle");
    const histBtn = document.getElementById("chatHistoryToggle");
    const inspBtn = document.getElementById("chatInspectorToggle");
    const histPane = document.getElementById("chatHistoryPane");
    const scrim = document.getElementById("chatHistoryScrim");
    const grid = document.getElementById("chatBodyGrid");
    if (aside) {
      aside.hidden = !chatOpen;
      aside.classList.toggle("is-fullscreen", chatOpen && chatFullscreen);
      if (window.fdaiChatVisuals && typeof window.fdaiChatVisuals.sync === "function") {
        window.fdaiChatVisuals.sync(chatOpen && chatFullscreen ? "fullscreen" : "sidebar");
      }
    }
    if (trigger) trigger.setAttribute("aria-expanded", String(chatOpen));
    if (inspBtn) {
      inspBtn.hidden = !chatFullscreen;
    }
    if (fsBtn) {
      fsBtn.innerHTML = chatFullscreen ? `${ICONS.dock}<span>사이드바</span>` : `${ICONS.expand}`;
      fsBtn.setAttribute("data-tip", chatFullscreen ? "사이드바로 축소" : "전체화면으로 확장");
      fsBtn.setAttribute("aria-label", chatFullscreen ? "사이드바로 축소" : "전체화면으로 확장");
    }
    const showHist = chatOpen && (chatFullscreen ? fullHistoryOpen : dockHistoryOpen);
    if (histBtn) {
      histBtn.innerHTML = chatFullscreen ? `${ICONS.history}<span>대화 이력</span>` : `${ICONS.history}`;
      histBtn.setAttribute("aria-expanded", String(showHist));
    }
    if (histPane) histPane.hidden = !showHist;
    if (scrim) scrim.hidden = !(chatOpen && !chatFullscreen && dockHistoryOpen);
    if (grid) grid.classList.toggle("has-history", chatFullscreen && fullHistoryOpen);
  }

  let toastTimer = null;
  function showToast(msg) {
    let el = document.getElementById("fdaiToast");
    if (!el) {
      el = document.createElement("div");
      el.id = "fdaiToast";
      el.className = "fdai-toast";
      el.setAttribute("role", "status");
      el.setAttribute("aria-live", "polite");
      document.body.appendChild(el);
    }
    el.textContent =
      window.fdaiV1I18n && typeof window.fdaiV1I18n.t === "function"
        ? window.fdaiV1I18n.t(msg)
        : msg;
    el.hidden = false;
    if (toastTimer) window.clearTimeout(toastTimer);
    toastTimer = window.setTimeout(() => { el.hidden = true; }, 2600);
  }

  function openCommandPalette() {
    let bd = document.getElementById("fdaiCmdBackdrop");
    if (!bd) {
      bd = document.createElement("div");
      bd.id = "fdaiCmdBackdrop";
      bd.className = "cmd-backdrop";
      bd.innerHTML = `
        <div class="cmd-modal" role="dialog" aria-modal="true" aria-label="통합 검색">
          <div class="cmd-head">
            <svg width="16" height="16" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.6" aria-hidden="true"><circle cx="7" cy="7" r="4.8"/><path d="M10.7 10.7L14 14"/></svg>
            <input type="search" class="cmd-input" id="fdaiCmdInput" placeholder="리소스(VM·AKS·RG·태그) · 메뉴 · 액션 검색..." aria-label="통합 검색">
            <button type="button" class="icon-btn" id="fdaiCmdClose" aria-label="닫기">${ICONS.close}</button>
          </div>
          <div class="cmd-list" id="fdaiCmdList"></div>
          <div class="cmd-foot"><span>↑/↓ 선택 · Enter: 이동 · &gt; 액션 · Esc: 닫기</span><span>채팅 토글: Ctrl+J</span></div>
        </div>
      `;
      document.body.appendChild(bd);
      let cancelLiveResourceSearch = () => {};
      const closePalette = (restoreFocus) => {
        bd.hidden = true;
        cancelLiveResourceSearch();
        if (restoreFocus) {
          const opener = document.getElementById("fdaiQuickJumpBtn");
          if (opener && typeof opener.focus === "function") opener.focus();
        }
      };
      bd.addEventListener("click", (e) => { if (e.target === bd) closePalette(true); });
      document.addEventListener("keydown", (e) => {
        if (!bd.hidden && e.key === "Escape") {
          e.preventDefault();
          e.stopPropagation();
          closePalette(true);
        }
      });
      document.getElementById("fdaiCmdClose")?.addEventListener("click", () => closePalette(true));
      const inp = document.getElementById("fdaiCmdInput");
      const allItems = [];
      NAV_DOMAINS.forEach((d) => d.items.forEach((it) => {
        allItems.push({ dom: d.id, domLbl: d.label, file: d.file, id: it.id, label: it.label });
        navChildPanelsFor(it.id, isStencilPanelEnabled).forEach((c) => allItems.push({ dom: d.id, domLbl: d.label, file: d.file, id: c.id, label: c.label }));
      }));
      if (isStencilPanelEnabled("command-deck-chat")) {
        allItems.push({ dom: "chat", domLbl: "AI 채팅", file: "/chat", id: "command-deck-chat", label: "AI 채팅 (우측 사이드바 · 3단 전체화면)" });
      }
      if (inp) {
        inp.setAttribute(
          "placeholder",
          tUi(
            `리소스(VM·AKS·RG·태그) · 메뉴(${allItems.length}) · 액션 검색...`,
            `Search Azure resources (VM, AKS, RG, tags), ${allItems.length} menus, or actions...`
          )
        );
      }
      const SAMPLE_CMD_RESOURCES = [
        { id: "app-worker-vm-01", name: "app-worker-vm-01", category: "vm", resource_type: "Microsoft.Compute/virtualMachines", rg: "rg-compute-prod", location: "koreacentral", tags: { env: "prod", workload: "worker" }, statusLabel: "정상 관측", tone: "tone-live", icon: "/azure-icons/virtual-machine.svg" },
        { id: "batch-runner-vm-01", name: "batch-runner-vm-01", category: "vm", resource_type: "Microsoft.Compute/virtualMachines", rg: "rg-compute-lab", location: "koreacentral", tags: { env: "lab", workload: "batch" }, statusLabel: "정상 관측", tone: "tone-live", icon: "/azure-icons/virtual-machine.svg" },
        { id: "prod-aks-02", name: "prod-aks-02", category: "aks", resource_type: "Microsoft.ContainerService/managedClusters", rg: "rg-commerce-prod", location: "koreacentral", tags: { env: "prod", workload: "commerce" }, statusLabel: "SRE 주의", tone: "tone-sre", icon: "/azure-icons/kubernetes-services.svg" },
        { id: "pg-orders-kr", name: "pg-orders-kr", category: "db", resource_type: "Microsoft.DBforPostgreSQL/flexibleServers", rg: "rg-commerce-prod", location: "koreacentral", tags: { env: "prod" }, statusLabel: "SRE 주의", tone: "tone-sre", icon: "/azure-icons/postgresql.svg" },
        { id: "kv-prod-kr", name: "kv-prod-kr", category: "security", resource_type: "Microsoft.KeyVault/vaults", rg: "rg-sec-hub", location: "koreacentral", tags: { env: "prod" }, statusLabel: "보안 이상", tone: "tone-sec", icon: "/azure-icons/key-vault.svg" },
      ];
      const safeCmdIconSrc = (raw) => {
        const s = String(raw || "").trim();
        return (s.startsWith("/") && !/^\/[\t\r\n]*[\\/]/.test(s) && !s.includes("\\")) ? s : "";
      };
      const appendCmdHighlighted = (parent, text, query) => {
        const s = String(text || "");
        const qStr = String(query || "").trim();
        if (!qStr) { parent.textContent = s; return; }
        const low = s.toLowerCase();
        const qLow = qStr.toLowerCase();
        let pos = 0;
        let idx = low.indexOf(qLow, pos);
        while (idx !== -1) {
          if (idx > pos) parent.appendChild(document.createTextNode(s.slice(pos, idx)));
          const mk = document.createElement("mark");
          mk.className = "cs-ac-mark";
          mk.textContent = s.slice(idx, idx + qStr.length);
          parent.appendChild(mk);
          pos = idx + qStr.length;
          idx = low.indexOf(qLow, pos);
        }
        if (pos < s.length) parent.appendChild(document.createTextNode(s.slice(pos)));
      };
      let liveCmdRes = [];
      let liveCmdQuery = "";
      let liveCmdLoading = false;
      let liveCmdError = "";
      let liveCmdTimer = 0;
      let liveCmdAbort = null;
      let liveCmdSeq = 0;
      let userMovedCursor = false;
      cancelLiveResourceSearch = () => {
        liveCmdSeq += 1;
        if (liveCmdTimer) {
          window.clearTimeout(liveCmdTimer);
          liveCmdTimer = 0;
        }
        if (liveCmdAbort) {
          try { liveCmdAbort.abort(); } catch (_e) {}
          liveCmdAbort = null;
        }
        liveCmdLoading = false;
      };
      const scheduleLiveResourceSearch = (rawQ) => {
        const trimmed = String(rawQ || "").trim();
        cancelLiveResourceSearch();
        liveCmdError = "";
        userMovedCursor = false;
        if (trimmed.startsWith(">")) {
          liveCmdRes = [];
          liveCmdQuery = "";
          return;
        }
        const normQ = (trimmed && typeof window.fdaiNormalizeResourceSearchQuery === "function")
          ? window.fdaiNormalizeResourceSearchQuery(trimmed)
          : trimmed;
        const isLive = document.documentElement.dataset.fdaiDataMode !== "sample";
        if (!isLive) {
          if (!trimmed) {
            liveCmdRes = SAMPLE_CMD_RESOURCES.slice(0, 5);
            liveCmdQuery = "";
            return;
          }
          const toks = normQ.toLowerCase().split(/\s+/).filter(Boolean);
          liveCmdRes = SAMPLE_CMD_RESOURCES.filter((r) => {
            const tagsTxt = Object.entries(r.tags || {}).map(([k, v]) => `${k}=${v}`).join(" ");
            const hay = `${r.name} ${r.id} ${r.category} ${r.resource_type || ""} ${r.rg} ${r.location} ${tagsTxt}`.toLowerCase();
            return toks.every((t) => {
              const ci = t.indexOf(":");
              if (ci > 0 && ci < t.length - 1) return hay.includes(t.slice(ci + 1));
              return hay.includes(t);
            });
          });
          liveCmdQuery = trimmed;
          return;
        }
        const reqLimit = trimmed ? 8 : 5;
        const activeSub = typeof window.fdaiResolveActiveSubscription === "function"
          ? window.fdaiResolveActiveSubscription()
          : "all";
        if (typeof window.fdaiSearchAutocompleteSync === "function") {
          const syncRes = window.fdaiSearchAutocompleteSync(trimmed, {
            limit: reqLimit,
            subscription: activeSub,
          });
          if (syncRes) {
            liveCmdQuery = trimmed;
            if (syncRes.notMeasured) {
              liveCmdRes = [];
              liveCmdError = tUi("리소스 원장 미측정 (관측 연결 확인 필요)", "Resource ledger not measured");
              liveCmdLoading = false;
              return;
            }
            liveCmdRes = Array.isArray(syncRes.items) ? syncRes.items.slice(0, reqLimit).map((it) => ({
              id: it.id,
              name: it.name,
              resource_type: it.rawType,
              category: it.category || it.typeLabel,
              rg: it.resourceGroup,
              location: it.location || "",
              tags: it.tags || null,
              statusLabel: it.statusLabel,
              tone: it.tone,
              icon: it.icon,
            })) : [];
            if (!syncRes.needsRemote) {
              liveCmdLoading = false;
              return;
            }
          }
        }
        liveCmdQuery = trimmed;
        liveCmdLoading = true;
        const mySeq = ++liveCmdSeq;
        const delayMs = trimmed ? 35 : 0;
        liveCmdTimer = window.setTimeout(async () => {
          const ctrl = typeof AbortController === "function" ? new AbortController() : null;
          liveCmdAbort = ctrl;
          try {
            if (typeof window.fdaiFetchAutocompleteResources === "function") {
              const acRes = await window.fdaiFetchAutocompleteResources(trimmed, {
                limit: reqLimit,
                subscription: activeSub,
                signal: ctrl ? ctrl.signal : undefined,
              });
              if (mySeq !== liveCmdSeq || bd.hidden) return;
              if (acRes && acRes.notMeasured) {
                liveCmdRes = [];
                liveCmdError = tUi("리소스 원장 미측정 (관측 연결 확인 필요)", "Resource ledger not measured");
              } else {
                liveCmdRes = Array.isArray(acRes?.items) ? acRes.items.slice(0, reqLimit).map((it) => ({
                  id: it.id,
                  name: it.name,
                  resource_type: it.rawType,
                  category: it.category || it.typeLabel,
                  rg: it.resourceGroup,
                  location: it.location || "",
                  tags: it.tags || null,
                  statusLabel: it.statusLabel,
                  tone: it.tone,
                  icon: it.icon,
                })) : [];
              }
            } else {
              const subQ = activeSub && activeSub !== "all" ? `&subscription=${encodeURIComponent(activeSub)}` : "";
              const url = trimmed
                ? `/api/v1/console/autocomplete?limit=${reqLimit}${subQ}&q=${encodeURIComponent(normQ)}`
                : `/api/v1/console/autocomplete?limit=${reqLimit}${subQ}`;
              const resp = await fetch(url, { headers: { Accept: "application/json" }, signal: ctrl ? ctrl.signal : undefined });
              if (mySeq !== liveCmdSeq || bd.hidden) return;
              if (!resp.ok) {
                liveCmdRes = [];
                liveCmdError = tUi(`리소스 검색 오류 (HTTP ${resp.status})`, `Resource search failed (HTTP ${resp.status})`);
              } else {
                const payload = await resp.json();
                if (mySeq !== liveCmdSeq || bd.hidden) return;
                const data = payload && (payload.data || payload);
                liveCmdRes = (Array.isArray(data?.items) ? data.items : []).slice(0, reqLimit);
              }
            }
          } catch (_e) {
            if (ctrl && ctrl.signal && ctrl.signal.aborted) return;
            if (mySeq !== liveCmdSeq || bd.hidden) return;
            liveCmdRes = [];
            liveCmdError = tUi("리소스 실측 조회 실패 (네트워크 확인)", "Live resource lookup failed");
          } finally {
            if (mySeq === liveCmdSeq && !bd.hidden && liveCmdQuery === trimmed) {
              liveCmdLoading = false;
              if (!userMovedCursor) activeIdx = 0;
              renderList(true);
            }
          }
        }, delayMs);
      };
      let activeIdx = 0;
      const syncActiveRow = () => {
        const rows = Array.from(document.querySelectorAll("#fdaiCmdList .cmd-row"));
        if (!rows.length) return;
        activeIdx = Math.max(0, Math.min(activeIdx, rows.length - 1));
        rows.forEach((r, i) => {
          const on = i === activeIdx;
          r.classList.toggle("is-active", on);
          r.setAttribute("aria-selected", on ? "true" : "false");
          if (on) r.scrollIntoView({ block: "nearest" });
        });
      };
      const RECENT_STORAGE_KEY = "fdai_recent_panels_v1";
      const PIN_STORAGE_KEY = "fdai_pinned_panels_v1";
      const readRecentIds = () => {
        try {
          const parsed = JSON.parse(sessionStorage.getItem(RECENT_STORAGE_KEY) || "[]");
          return Array.isArray(parsed) ? parsed.filter((x) => typeof x === "string").slice(0, 5) : [];
        } catch (_e) { return []; }
      };
      const readPinnedIds = () => {
        try {
          const parsed = JSON.parse(localStorage.getItem(PIN_STORAGE_KEY) || "[]");
          return Array.isArray(parsed) ? parsed.filter((x) => typeof x === "string").slice(0, 8) : [];
        } catch (_e) { return []; }
      };
      const buildActionCommands = () => [
        { action: "csv", label: "> 현재 테이블 CSV 내보내기", domLbl: "액션", run: () => {
          const tbl = document.querySelector(".panel-view:not([hidden]) table");
          if (tbl && typeof window.fdaiExportTableCsv === "function") window.fdaiExportTableCsv(tbl, `${panelFromLocation() || "console"}-export.csv`);
          else if (typeof window.fdaiToast === "function") window.fdaiToast("내보낼 테이블이 현재 화면에 없습니다.");
        }},
        { action: "deeplink", label: "> 현재 화면 딥링크 복사", domLbl: "액션", run: () => {
          if (window.FdaiUrlState && typeof window.FdaiUrlState.copyCanonicalLink === "function") window.FdaiUrlState.copyCanonicalLink();
        }},
        { action: "pin", label: "> 현재 화면 핀 고정 / 해제", domLbl: "액션", run: () => {
          if (typeof window.fdaiTogglePinCurrentPanel === "function") window.fdaiTogglePinCurrentPanel();
        }},
        { action: "density", label: "> 화면 밀도 전환 (기본 ↔ 조밀)", domLbl: "액션", run: () => {
          if (typeof window.fdaiToggleDensity === "function") window.fdaiToggleDensity();
        }},
        { action: "diag", label: "> 글로벌 진단 콘솔 열기 (Ctrl+Shift+D)", domLbl: "액션", run: () => {
          if (typeof window.fdaiOpenDiagnosticsModal === "function") window.fdaiOpenDiagnosticsModal();
        }},
        { action: "kbd", label: "> 키보드 단축키 가이드 (?)", domLbl: "액션", run: () => {
          if (typeof window.fdaiOpenShortcutsModal === "function") window.fdaiOpenShortcutsModal();
        }},
        { action: "locale", label: "> 표시 언어 전환 (KO ↔ EN)", domLbl: "액션", run: () => {
          const btn = document.querySelector("[data-locale-toggle], #fdaiLocaleToggle");
          if (btn instanceof HTMLElement) btn.click();
        }},
        { action: "theme", label: "> 화면 테마 전환 (라이트 ↔ 다크)", domLbl: "액션", run: () => {
          if (typeof window.fdaiToggleTheme === "function") window.fdaiToggleTheme();
        }},
        { action: "activity", label: "> 최근 세션 활동 로그 보기", domLbl: "액션", run: () => {
          if (typeof window.fdaiOpenActivityModal === "function") window.fdaiOpenActivityModal();
        }},
        { action: "notifs", label: "> 통합 알림 센터 열기 (Ctrl+Shift+N)", domLbl: "액션", run: () => {
          if (window.fdaiNotifications && typeof window.fdaiNotifications.openModal === "function") window.fdaiNotifications.openModal();
        }},
        { action: "refresh-cycle", label: "> 자동 새로고침 주기 순환 (15s/30s/60s/일시정지)", domLbl: "액션", run: () => {
          if (window.fdaiRefreshControl && typeof window.fdaiRefreshControl.cycle === "function") window.fdaiRefreshControl.cycle();
        }},
        { action: "font-scale", label: "> 폰트 크기 접근성 순환 (100%/110%/120%)", domLbl: "액션", run: () => {
          if (window.fdaiFontScale && typeof window.fdaiFontScale.cycle === "function") window.fdaiFontScale.cycle();
        }},
        { action: "focus-mode", label: "> 집중 · 프레젠테이션 모드 전환 (Ctrl+Shift+F)", domLbl: "액션", run: () => {
          if (window.fdaiFocusMode && typeof window.fdaiFocusMode.toggle === "function") window.fdaiFocusMode.toggle();
        }},
        { action: "profile-export", label: "> 워크스페이스 환경설정 백업 (.json)", domLbl: "액션", run: () => {
          if (window.fdaiWorkspaceProfile && typeof window.fdaiWorkspaceProfile.exportProfile === "function") window.fdaiWorkspaceProfile.exportProfile();
        }},
        { action: "profile-import", label: "> 워크스페이스 환경설정 복원 (.json)", domLbl: "액션", run: () => {
          if (window.fdaiWorkspaceProfile && typeof window.fdaiWorkspaceProfile.promptImport === "function") window.fdaiWorkspaceProfile.promptImport();
        }},
        { action: "handover", label: "> 교대근무 핸드오버 패키지 생성 (.md · Ctrl+Shift+H)", domLbl: "액션", run: () => {
          if (window.fdaiShiftHandover && typeof window.fdaiShiftHandover.download === "function") window.fdaiShiftHandover.download();
        }},
        { action: "timezone", label: "> 표시 시간대 전환 (KST ↔ UTC · Ctrl+Shift+T)", domLbl: "액션", run: () => {
          if (window.fdaiTimezone && typeof window.fdaiTimezone.toggle === "function") window.fdaiTimezone.toggle();
        }},
        { action: "contrast", label: "> 고대비 모드 전환 (표준 ↔ WCAG AAA)", domLbl: "액션", run: () => {
          if (window.fdaiContrast && typeof window.fdaiContrast.toggle === "function") window.fdaiContrast.toggle();
        }},
        { action: "tabsync", label: "> 멀티탭 환경설정 즉시 동기화", domLbl: "액션", run: () => {
          if (window.fdaiTabSync && typeof window.fdaiTabSync.broadcastPreferences === "function") window.fdaiTabSync.broadcastPreferences();
        }},
        { action: "checklist", label: "> 운영 체크리스트 열기 (Ctrl+Shift+L)", domLbl: "액션", run: () => {
          if (window.fdaiRunbookChecklist && typeof window.fdaiRunbookChecklist.openModal === "function") window.fdaiRunbookChecklist.openModal();
        }},
        { action: "storage-doc", label: "> 브라우저 스토리지 진단 · 캐시 정리", domLbl: "액션", run: () => {
          if (window.fdaiStorageDoctor && typeof window.fdaiStorageDoctor.openModal === "function") window.fdaiStorageDoctor.openModal();
        }},
        { action: "clip-hist", label: "> 최근 복사 이력 복구 (최대 10건)", domLbl: "액션", run: () => {
          if (window.fdaiClipboardHistory && typeof window.fdaiClipboardHistory.openModal === "function") window.fdaiClipboardHistory.openModal();
        }},
        { action: "recent-panels", label: "> 최근 방문 패널 기록 보기 (MRU)", domLbl: "액션", run: () => {
          if (window.fdaiRecentPanels && typeof window.fdaiRecentPanels.openModal === "function") window.fdaiRecentPanels.openModal();
        }},
        { action: "share-url", label: "> 현재 패널 공유 링크 복사", domLbl: "액션", run: () => {
          if (typeof window.fdaiCopyText === "function") window.fdaiCopyText(location.href, tUi("현재 패널 공유 링크를 복사했습니다.", "Copied canonical panel link."));
        }},
        { action: "conn-check", label: "> 서버 연결 · 상태 즉시 점검", domLbl: "액션", run: () => {
          if (window.fdaiConnectionGuard && typeof window.fdaiConnectionGuard.checkNow === "function") window.fdaiConnectionGuard.checkNow();
        }},
        { action: "table-nav-hint", label: "> 테이블 키보드 탐색 (j/k/Enter) 첫 행 포커스", domLbl: "액션", run: () => {
          if (window.fdaiTableNav && typeof window.fdaiTableNav.focusFirst === "function") window.fdaiTableNav.focusFirst();
        }},
        { action: "print-view", label: "> 현재 화면 인쇄 미리보기", domLbl: "액션", run: () => {
          if (typeof window.fdaiPrintView === "function") window.fdaiPrintView();
          else window.print();
        }},
        { action: "reload", label: "> 현재 화면 강제 새로고침", domLbl: "액션", run: () => location.reload() },
      ];
      const renderList = (preserveActiveIdx) => {
        const rawQ = (inp?.value || "").trim();
        const q = rawQ.toLowerCase();
        const list = document.getElementById("fdaiCmdList");
        if (!list) return;
        const recentIds = readRecentIds();
        const pinnedIds = readPinnedIds();
        const isActionMode = rawQ.startsWith(">");
        const actionQ = isActionMode ? q.slice(1).trim() : q;
        const actionMatches = buildActionCommands().filter((a) => !actionQ || a.label.toLowerCase().includes(actionQ) || a.action.includes(actionQ));
        const matched = isActionMode
          ? []
          : allItems.filter((x) => !q || `${x.domLbl} ${x.label} ${x.id} ${panelUrl(x.id)}`.toLowerCase().includes(q));
        if (!q && (pinnedIds.length || recentIds.length)) {
          matched.sort((a, b) => {
            const pa = pinnedIds.indexOf(a.id);
            const pb = pinnedIds.indexOf(b.id);
            if (pa !== -1 && pb !== -1) return pa - pb;
            if (pa !== -1) return -1;
            if (pb !== -1) return 1;
            const ia = recentIds.indexOf(a.id);
            const ib = recentIds.indexOf(b.id);
            if (ia !== -1 && ib !== -1) return ia - ib;
            if (ia !== -1) return -1;
            if (ib !== -1) return 1;
            return 0;
          });
        }
        const prevActive = (preserveActiveIdx && userMovedCursor) ? activeIdx : 0;
        activeIdx = prevActive;
        list.replaceChildren();
        const hasLiveRes = !isActionMode && Array.isArray(liveCmdRes) && liveCmdRes.length > 0;
        const canDirectJumpRes = !isActionMode && rawQ.length >= 1;
        const combinedCount = (isActionMode ? actionMatches.length : matched.length + (q ? actionMatches.length : 0))
          + (hasLiveRes ? liveCmdRes.length : 0)
          + (canDirectJumpRes ? 1 : 0);
        if (!combinedCount) {
          const emptyDiv = document.createElement("div");
          emptyDiv.style.cssText = "padding:16px;text-align:center;color:var(--cs-text-soft);font-size:13px";
          emptyDiv.textContent = tUi("일치하는 메뉴, 리소스 또는 액션이 없습니다.", "No matching menus, resources, or actions.");
          list.appendChild(emptyDiv);
          return;
        }
        const jumpToResourceInventory = (queryStr, itemId) => {
          closePalette(false);
          const onOverview = String(location.pathname || "").startsWith("/overview");
          if (onOverview && typeof window.dispatchEvent === "function") {
            if (panelFromLocation() !== "resources") {
              navigatePanel("resources", false);
            }
            const ev = new CustomEvent("fdai:jump-resource", {
              cancelable: true,
              detail: { q: queryStr, item: itemId || "", view: "list" },
            });
            window.dispatchEvent(ev);
            if (ev.defaultPrevented) return;
          }
          if (itemId && window.fdaiV1Selection && typeof window.fdaiV1Selection.buildItemUrl === "function") {
            location.href = window.fdaiV1Selection.buildItemUrl("resources", itemId, {
              q: queryStr || undefined,
              view: "list",
            });
            return;
          }
          const sp = new URLSearchParams();
          if (queryStr) sp.set("q", queryStr);
          if (itemId) sp.set("item", itemId);
          sp.set("view", "list");
          location.href = `/overview/resources?${sp.toString()}`;
        };
        let lastCmdSelectTs = 0;
        const bindCmdRowSelect = (btn, idx, onSelect) => {
          btn.addEventListener("mouseenter", () => {
            userMovedCursor = true;
            activeIdx = idx;
            syncActiveRow();
          });
          btn.addEventListener("pointerdown", (ev) => {
            if (ev.pointerType === "mouse" && ev.button === 0) {
              ev.preventDefault();
              lastCmdSelectTs = Date.now();
              cancelLiveResourceSearch();
              onSelect();
            }
          });
          btn.addEventListener("click", (ev) => {
            if (Date.now() - lastCmdSelectTs < 350) return;
            ev.preventDefault();
            cancelLiveResourceSearch();
            onSelect();
          });
        };
        let rowCounter = 0;
        const appendDirectResourceJumpRow = () => {
          if (isActionMode || !canDirectJumpRes) return;
          const jumpIdx = rowCounter++;
          const jumpBtn = document.createElement("button");
          jumpBtn.type = "button";
          jumpBtn.className = "cmd-row" + (jumpIdx === 0 ? " is-active" : "");
          jumpBtn.setAttribute("data-cmd-resource-search", rawQ);
          jumpBtn.setAttribute("aria-selected", jumpIdx === 0 ? "true" : "false");
          const jLeft = document.createElement("span");
          const jStrong = document.createElement("strong");
          jStrong.textContent = tUi(`리소스 현황에서 "${rawQ}" 전체 검색 →`, `Search all "${rawQ}" in Resource Inventory →`);
          jLeft.appendChild(jStrong);
          const jRight = document.createElement("span");
          jRight.className = "cs-badge tone-neutral";
          jRight.textContent = tUi("리소스 현황", "Resources");
          jumpBtn.append(jLeft, jRight);
          bindCmdRowSelect(jumpBtn, jumpIdx, () => {
            jumpToResourceInventory(rawQ, "");
          });
          list.appendChild(jumpBtn);
        };
        const appendLiveResourceRows = () => {
          if (isActionMode) return;
          if (liveCmdLoading && !hasLiveRes && rawQ.length >= 1) {
            const loadingRow = document.createElement("div");
            loadingRow.style.cssText = "padding:8px 12px;color:var(--cs-text-soft);font-size:12px";
            loadingRow.textContent = tUi(`Azure 리소스 실측 검색 중 ("${rawQ}")...`, `Searching live Azure resources ("${rawQ}")...`);
            list.appendChild(loadingRow);
          } else if (liveCmdError && !hasLiveRes && rawQ.length >= 1) {
            const errRow = document.createElement("div");
            errRow.style.cssText = "padding:8px 12px;color:var(--cs-text-soft);font-size:12px";
            errRow.textContent = liveCmdError;
            list.appendChild(errRow);
          }
          if (hasLiveRes) {
            const hdr = document.createElement("div");
            hdr.className = "cs-ac-head";
            const hL = document.createElement("span");
            hL.textContent = rawQ
              ? tUi(`리소스 자동완성 (${liveCmdRes.length}건)`, `Azure Resources (${liveCmdRes.length})`)
              : tUi(`추천 실측 리소스 (${liveCmdRes.length}건)`, `Suggested Resources (${liveCmdRes.length})`);
            const hR = document.createElement("span");
            hR.textContent = tUi("↑↓ 이동 · Enter 선택", "↑↓ Navigate · Enter Select");
            hdr.append(hL, hR);
            list.appendChild(hdr);
            liveCmdRes.forEach((r) => {
              const idx = rowCounter++;
              const btn = document.createElement("button");
              btn.type = "button";
              btn.className = "cmd-row cs-ac-item" + (idx === 0 ? " is-active" : "");
              btn.setAttribute("data-cmd-resource", String(r.id || r.name || ""));
              btn.setAttribute("aria-selected", idx === 0 ? "true" : "false");
              const tipTxt = [r.name, r.rg, r.location, r.id].filter(Boolean).join(" · ");
              if (tipTxt) btn.setAttribute("data-ut-tip", tipTxt);

              const rawType = String(r.resource_type || r.type || r.category || "");
              const resName = String(r.name || r.id || "");
              const fallbackIcon = typeof window.fdaiResolveAzureIcon === "function"
                ? window.fdaiResolveAzureIcon(rawType, resName)
                : "/azure-icons/resource-graph.svg";
              const iconSrc = safeCmdIconSrc(r.icon) || fallbackIcon;
              const ico = document.createElement("img");
              ico.className = "cs-ac-icon";
              ico.src = iconSrc;
              ico.alt = "";
              ico.width = 20;
              ico.height = 20;

              const body = document.createElement("div");
              body.className = "cs-ac-body";
              const row1 = document.createElement("div");
              row1.className = "cs-ac-row1";
              const nm = document.createElement("span");
              nm.className = "cs-ac-name";
              appendCmdHighlighted(nm, resName, rawQ);
              row1.appendChild(nm);

              const typeLabel = typeof window.fdaiHumanizeAzureType === "function"
                ? window.fdaiHumanizeAzureType(rawType)
                : String(r.category || "").toUpperCase();
              if (typeLabel) {
                const tp = document.createElement("span");
                tp.className = "cs-ac-type";
                tp.textContent = typeLabel;
                row1.appendChild(tp);
              }

              const sub = document.createElement("div");
              sub.className = "cs-ac-sub";
              const subParts = [];
              if (r.rg) subParts.push(r.location && r.location !== "global" ? `${r.rg} · ${r.location}` : String(r.rg));
              else if (r.location) subParts.push(String(r.location));
              if (r.tags && typeof r.tags === "object") {
                const tagList = Object.entries(r.tags).filter(([k]) => !String(k).toLowerCase().startsWith("aks-managed-"));
                tagList.sort(([a], [b]) => {
                  const score = (k) => /^(workload|benchmark|env|fdai:workload|fdai:env|fdai:purpose|fdai:layer|purpose|owner)$/i.test(k) ? 0 : (String(k).toLowerCase().startsWith("fdai:") ? 1 : 2);
                  return score(a) - score(b);
                });
                const firstTag = tagList[0];
                if (firstTag) subParts.push(`${firstTag[0]}=${firstTag[1]}`);
              }
              sub.textContent = subParts.join(" · ") || String(r.id || "");
              body.append(row1, sub);

              const safeTone = /^tone-(live|sre|sec|human|neutral|auto)$/.test(String(r.tone || ""))
                ? String(r.tone)
                : "tone-neutral";
              const right = document.createElement("span");
              right.className = "cs-badge cs-ac-status " + safeTone;
              right.textContent = String(r.statusLabel || r.category || tUi("리소스", "Resource"));
              btn.append(ico, body, right);
              bindCmdRowSelect(btn, idx, () => {
                jumpToResourceInventory(String(r.name || rawQ), String(r.id || ""));
              });
              list.appendChild(btn);
            });
          }
        };
        const appendActionRows = (rows) => {
          rows.forEach((act) => {
            const idx = rowCounter++;
            const btn = document.createElement("button");
            btn.type = "button";
            btn.className = "cmd-row" + (idx === 0 ? " is-active" : "");
            btn.setAttribute("data-cmd-action", act.action);
            btn.setAttribute("aria-selected", idx === 0 ? "true" : "false");
            const left = document.createElement("span");
            const strong = document.createElement("strong");
            strong.textContent = act.label;
            left.appendChild(strong);
            const right = document.createElement("span");
            right.className = "cs-badge tone-neutral";
            right.textContent = act.domLbl;
            btn.append(left, right);
            bindCmdRowSelect(btn, idx, () => { closePalette(false); act.run(); });
            list.appendChild(btn);
          });
        };
        if (isActionMode) {
          appendActionRows(actionMatches);
          return;
        }
        const appendMenuRows = () => {
          matched.forEach((x) => {
            const idx = rowCounter++;
            const isPinned = !q && pinnedIds.includes(x.id);
            const isRecent = !q && !isPinned && recentIds.includes(x.id);
            const btn = document.createElement("button");
            btn.type = "button";
            btn.className = "cmd-row" + (idx === 0 ? " is-active" : "");
            btn.setAttribute("data-cmd-dom", x.dom);
            btn.setAttribute("data-cmd-file", x.file);
            btn.setAttribute("data-cmd-id", x.id);
            btn.setAttribute("aria-selected", idx === 0 ? "true" : "false");
            const left = document.createElement("span");
            const strong = document.createElement("strong");
            strong.textContent = x.label;
            left.appendChild(strong);
            if (isPinned || isRecent) {
              const tag = document.createElement("span");
              tag.className = "cs-badge tone-neutral";
              tag.style.marginLeft = "6px";
              tag.textContent = isPinned ? "고정" : "최근";
              left.appendChild(tag);
            }
            const right = document.createElement("span");
            right.className = "cs-badge tone-neutral";
            right.textContent = x.domLbl;
            btn.append(left, right);
            bindCmdRowSelect(btn, idx, () => {
              closePalette(false);
              if (x.id) navigatePanel(x.id, false);
              else if (x.file) location.href = x.file;
            });
            list.appendChild(btn);
          });
        };
        const menusFirst = Boolean(q) && matched.length > 0 && (
          !hasLiveRes
          || matched.some((x) => {
            const lbl = String(x.label || "").toLowerCase();
            return lbl === q || lbl.startsWith(q) || String(x.id || "").toLowerCase() === q;
          })
        );
        if (menusFirst) {
          appendMenuRows();
          appendLiveResourceRows();
        } else {
          appendLiveResourceRows();
        }
        // W3-018: Surface Saved Views at top of Command Palette when matching query
        const savedViews = (window.fdaiSavedViews && typeof window.fdaiSavedViews.list === "function")
          ? window.fdaiSavedViews.list().filter((sv) => !q || `${sv.name} ${sv.url}`.toLowerCase().includes(q))
          : [];
        savedViews.forEach((sv) => {
          const idx = rowCounter++;
          const btn = document.createElement("button");
          btn.type = "button";
          btn.className = "cmd-row" + (idx === 0 ? " is-active" : "");
          btn.setAttribute("data-cmd-saved-view", sv.id);
          btn.setAttribute("aria-selected", idx === 0 ? "true" : "false");
          const left = document.createElement("span");
          const strong = document.createElement("strong");
          strong.textContent = sv.name;
          left.appendChild(strong);
          const tag = document.createElement("span");
          tag.className = "cs-badge tone-neutral";
          tag.style.marginLeft = "6px";
          tag.textContent = "프리셋";
          left.appendChild(tag);
          const right = document.createElement("span");
          right.className = "cs-badge tone-neutral";
          right.textContent = sv.panel || "저장된 보기";
          btn.append(left, right);
          bindCmdRowSelect(btn, idx, () => {
            closePalette(false);
            if (window.fdaiSavedViews) window.fdaiSavedViews.apply(sv.id);
          });
          list.appendChild(btn);
        });
        if (!menusFirst) {
          appendMenuRows();
        }
        appendDirectResourceJumpRow();
        if (q && actionMatches.length) appendActionRows(actionMatches);
        syncActiveRow();
      };
      inp?.addEventListener("input", () => {
        scheduleLiveResourceSearch(inp.value || "");
        renderList(false);
      });
      inp?.addEventListener("keydown", (e) => {
        if (e.isComposing || e.keyCode === 229) return;
        if (e.key === "ArrowDown") {
          e.preventDefault();
          userMovedCursor = true;
          activeIdx += 1;
          syncActiveRow();
        } else if (e.key === "ArrowUp") {
          e.preventDefault();
          userMovedCursor = true;
          activeIdx = Math.max(0, activeIdx - 1);
          syncActiveRow();
        } else if (e.key === "Enter") {
          e.preventDefault();
          const rows = document.querySelectorAll("#fdaiCmdList .cmd-row");
          const target = rows[activeIdx] || rows[0];
          if (target) target.click();
        } else if (e.key === "Escape") {
          e.preventDefault();
          closePalette(true);
        }
      });
      renderList();
    }
    bd.hidden = false;
    if (typeof window.fdaiWarmResourceIndex === "function") window.fdaiWarmResourceIndex();
    const inp = document.getElementById("fdaiCmdInput");
    if (inp) { inp.value = ""; inp.dispatchEvent(new Event("input")); inp.focus(); }
  }

  let chatEngineLoadPromise = null;
  function ensureChatEngineLoaded() {
    if (window.fdaiChatEngine && typeof window.fdaiChatEngine.streamTurn === "function") {
      return Promise.resolve(true);
    }
    if (chatEngineLoadPromise) return chatEngineLoadPromise;
    chatEngineLoadPromise = new Promise((resolve) => {
      const ver = window.__FDAI_V1_BOOTSTRAP__?.assetVersions?.chatEngine;
      const src = ver ? `/assets/fdai-chat-engine.js?v=${encodeURIComponent(ver)}` : "/assets/fdai-chat-engine.js";
      const s = document.createElement("script");
      s.src = src;
      s.async = true;
      s.onload = () => resolve(Boolean(window.fdaiChatEngine));
      s.onerror = () => { chatEngineLoadPromise = null; resolve(false); };
      (document.head || document.documentElement).appendChild(s);
    });
    return chatEngineLoadPromise;
  }

  function toggleChatSidebar(forceState) {
    if (!isStencilPanelEnabled("command-deck-chat")) {
      chatOpen = false;
      chatFullscreen = false;
      dockHistoryOpen = false;
      syncChatVisibility();
      return;
    }
    chatOpen = typeof forceState === "boolean" ? forceState : !chatOpen;
    if (chatOpen) {
      closeFloatingDrawer();
      ensureChatEngineLoaded();
    }
    if (!chatOpen) { chatFullscreen = false; dockHistoryOpen = false; }
    syncChatVisibility();
    syncShellChatUrl();
    if (chatOpen) {
      window.setTimeout(() => document.getElementById("chatInput")?.focus(), 40);
    } else {
      window.setTimeout(() => document.getElementById("fdaiChatTrigger")?.focus(), 20);
    }
  }

  function setChatFullscreen(fs) {
    chatOpen = true;
    chatFullscreen = fs;
    if (!fs) {
      dockHistoryOpen = false;
    } else if (window.innerWidth <= 780) {
      fullHistoryOpen = false;
      document.getElementById("fdaiChatSidebar")?.classList.add("is-insp-hidden");
    }
    syncChatVisibility();
    syncShellChatUrl();
  }

  if (window.matchMedia) {
    const narrowChatMq = window.matchMedia("(max-width: 780px)");
    const collapseMobileFullscreenDrawers = () => {
      if (!narrowChatMq.matches) return;
      if (chatFullscreen) {
        fullHistoryOpen = false;
        const aside = document.getElementById("fdaiChatSidebar");
        if (aside) aside.classList.add("is-insp-hidden");
        const inspBtn = document.getElementById("chatInspectorToggle");
        if (inspBtn) inspBtn.setAttribute("aria-pressed", "false");
        syncChatVisibility();
      }
    };
    if (typeof narrowChatMq.addEventListener === "function") {
      narrowChatMq.addEventListener("change", collapseMobileFullscreenDrawers);
    }
  }

  const FULLBLEED_PANELS = new Set([
    "ontology", "architecture", "blast-radius", "workflow-builder",
    "rules", "agents", "pantheon", "agent-activity",
    "hil-queue", "incidents", "audit", "conversation-search"
  ]);
  const WIDE_GRAPH_AUTODOCK_PANELS = new Set([
    "agents", "pantheon", "blast-radius", "workflow-builder"
  ]);

  function autoDockWideGraphInspector(panelId) {
    if (window.innerWidth < 1680 || chatOpen) return;
    if (!WIDE_GRAPH_AUTODOCK_PANELS.has(panelId)) return;
    const target = document.querySelector(`.panel-view[data-panel-id="${panelId}"]:not([hidden])`);
    const aside = target?.querySelector('[data-float-inspector="panel"]');
    if (!aside) return;
    drawerPinned = true;
    openInlineInspector(aside, target);
  }
  const FULLWIDE_PANELS = new Set([
    "resources", "trace", "rca",
    "code-security", "vulnerability-risk", "configuration-baselines", "threat-map",
    "skills", "capabilities", "documents", "provision", "settings-provision", "settings-scope"
  ]);
  const READABLE_PANELS = new Set([
    "settings-general", "settings-environment", "settings-provision", "settings-scope", "settings-models", "settings-runtime",
    "settings-iam", "settings-integrations", "settings-diagnostics", "settings-memory",
    "onboarding"
  ]);

  function ensureCompactPageHelp(summaryText) {
    const copy = document.querySelector(".page-head-copy");
    if (!copy) return;
    let wrap = copy.querySelector(".page-help-wrap");
    if (!wrap) {
      wrap = document.createElement("span");
      wrap.className = "page-help-wrap";
      wrap.innerHTML = `<button type="button" class="page-help-btn" id="fdaiPageHelpBtn" aria-label="화면 설명 보기" aria-expanded="false" aria-controls="fdaiPageHelpPop">?</button><div class="page-help-pop" id="fdaiPageHelpPop" role="dialog" aria-label="화면 설명" hidden></div>`;
      const h2 = copy.querySelector(".page-breadcrumb");
      if (h2) h2.insertAdjacentElement("afterend", wrap);
      else copy.appendChild(wrap);
      const btn = wrap.querySelector("#fdaiPageHelpBtn");
      const pop = wrap.querySelector("#fdaiPageHelpPop");
      const setOpen = (open) => {
        if (!pop) return;
        pop.hidden = !open;
        pop.style.display = open ? "block" : "none";
        btn?.setAttribute("aria-expanded", String(open));
        if (open) {
          window.fdaiUltraTip?.hide?.();
          const rect = btn?.getBoundingClientRect();
          if (rect) {
            const maxLeft = Math.max(12, window.innerWidth - Math.min(440, window.innerWidth * 0.78) - 16);
            pop.style.left = `${Math.max(12, Math.min(rect.left, maxLeft))}px`;
            pop.style.top = `${Math.round(rect.bottom + 8)}px`;
          }
        }
      };
      btn?.addEventListener("click", (e) => {
        e.stopPropagation();
        const next = pop ? pop.hidden : false;
        setOpen(next);
      });
      document.addEventListener("click", (e) => {
        if (pop && !pop.hidden && !wrap.contains(e.target)) {
          setOpen(false);
        }
      });
      document.addEventListener("keydown", (e) => {
        if (e.key === "Escape" && pop && !pop.hidden) {
          setOpen(false);
          btn?.focus();
        }
      });
    }
    const pop = wrap.querySelector("#fdaiPageHelpPop");
    if (pop) {
      const resolved = String(
        summaryText
        || document.getElementById("activePanelSubtitle")?.textContent
        || currentPanelTitle
        || ""
      ).trim();
      pop.textContent = resolved || "현재 화면의 운영 상태와 상세 정보를 확인합니다.";
    }
  }

  function applyLayoutTier(panelId, summaryText) {
    const main = document.getElementById("fdaiMain") || document.querySelector(".main-canvas");
    if (!main) return;
    let tier = "fluid";
    if (FULLBLEED_PANELS.has(panelId)) tier = "fullbleed";
    else if (FULLWIDE_PANELS.has(panelId)) tier = "fullwide";
    else if (READABLE_PANELS.has(panelId)) tier = "readable";
    main.setAttribute("data-layout-tier", tier);
    ensureCompactPageHelp(summaryText);
    window.requestAnimationFrame(() => window.dispatchEvent(new Event("resize")));
  }

  function activatePanel(panelId) {
    closeFloatingDrawer(true);
    closeDrawer();
    const views = document.querySelectorAll(".panel-view[data-panel-id]");
    if (!views.length) return;
    let target = document.querySelector(`.panel-view[data-panel-id="${panelId}"]`);
    if (!target) target = views[0];
    const resolvedId = target.getAttribute("data-panel-id");
    currentPanelId = resolvedId || "";
    const hubRoot = target.getAttribute("data-hub-root") || resolvedId;
    const title = target.getAttribute("data-panel-title") || activeDomainLabel;
    const summary = target.getAttribute("data-panel-summary") || "";
    currentPanelTitle = title;
    renderExplorerContents();
    applyLayoutTier(currentPanelId, summary);

    views.forEach((v) => { v.hidden = v !== target; });
    document.querySelectorAll("[data-hub-trigger]").forEach((btn) => {
      const match = btn.getAttribute("data-hub-trigger") === hubRoot;
      btn.classList.toggle("is-active", match);
      btn.setAttribute("aria-selected", String(match));
    });
    document.querySelectorAll("[data-subtab-group]").forEach((bar) => {
      bar.hidden = bar.getAttribute("data-subtab-group") !== hubRoot;
    });
    document.querySelectorAll("[data-panel-tab]").forEach((btn) => {
      const match = btn.getAttribute("data-panel-tab") === resolvedId;
      btn.classList.toggle("is-active", match);
      btn.setAttribute("aria-selected", String(match));
    });
    const titleEl = document.getElementById("activePanelTitle");
    const subEl = document.getElementById("activePanelSubtitle");
    const badgeEl = document.getElementById("chatCtxBadge");
    const inspCtx = document.getElementById("chatInspContext");
    const inspSum = document.getElementById("chatInspSummary");
    if (titleEl) titleEl.textContent = title;
    if (subEl && summary) subEl.textContent = summary;
    const ctxText = title === activeDomainLabel ? title : `${activeDomainLabel} / ${title}`;
    if (badgeEl) badgeEl.textContent = ctxText;
    if (inspCtx) inspCtx.textContent = ctxText;
    if (inspSum && summary) inspSum.textContent = `${title} 컨텍스트 요약: ${summary} (정책 위반 0건 · 조회 전용)`;
    window.requestAnimationFrame(() => autoDockWideGraphInspector(currentPanelId));
  }

  let activeDrawerItemId = null;

  function isDetailLayerOpen() {
    const bd = document.getElementById("fdaiDrawerBackdrop");
    const fd = document.getElementById("fdaiFloatDrawer");
    return Boolean((bd && !bd.hidden) || (fd && !fd.hidden) || activeInlineInspector);
  }
  function activeModalDetailRoot() {
    const bd = document.getElementById("fdaiDrawerBackdrop");
    if (bd && !bd.hidden) return document.getElementById("fdaiDrawerPanel") || bd.querySelector(".drawer-panel");
    const fd = document.getElementById("fdaiFloatDrawer");
    if (fd && !fd.hidden && fd.getAttribute("aria-modal") === "true") return fd;
    return null;
  }
  // True when focus sits in another dialog stacked above the detail panel (command palette, modals).
  function isOtherDialogFocused(root) {
    const active = document.activeElement;
    if (!active || typeof active.closest !== "function") return false;
    const other = active.closest('[role="dialog"], [role="alertdialog"], [aria-modal="true"], #fdaiCmdBackdrop');
    if (!other) return false;
    if (other.id === "fdaiFloatDrawer" || other.id === "fdaiDrawerPanel") return false;
    if (activeInlineInspector && (other === activeInlineInspector || activeInlineInspector.contains(other))) return false;
    return !(root && (other === root || root.contains(other)));
  }
  // <fdai-detail-facts>
  // Shared reading rules for every detail panel. A panel answers "what is this" in words, so stored
  // codes become labels, rows that say nothing are left out, and raw identifiers move to the
  // collapsed reference block instead of filling the key facts.
  const DETAIL_CODE_LABELS = {
    shadow: ["관찰 전용", "Observe only"],
    enforce: ["실제 적용", "Enforced"],
    active: ["사용 중", "Active"],
    enabled: ["사용", "Enabled"],
    disabled: ["중지됨", "Disabled"],
    paused: ["일시 중지", "Paused"],
    open: ["진행 중", "Open"],
    pending: ["대기 중", "Pending"],
    queued: ["대기 중", "Queued"],
    running: ["실행 중", "Running"],
    succeeded: ["성공", "Succeeded"],
    completed: ["완료", "Completed"],
    failed: ["실패", "Failed"],
    timeout: ["시간 초과", "Timed out"],
    expired: ["만료됨", "Expired"],
    resolved: ["해결됨", "Resolved"],
    closed: ["종료됨", "Closed"],
    approved: ["승인됨", "Approved"],
    rejected: ["거절됨", "Rejected"],
    hil: ["담당자 승인 필요", "Needs human approval"],
    abstain: ["판단 보류", "Undecided"],
    compliant: ["준수", "Compliant"],
    violated: ["위반", "Violated"],
    reachable: ["코드에서 사용됨", "Used by the code"],
    unreachable: ["코드에서 사용되지 않음", "Not used by the code"],
    unknown: ["확인 안 됨", "Unknown"],
    true: ["예", "Yes"],
    false: ["아니요", "No"],
  };
  const DETAIL_GUID = "[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}";

  function detailIsEmpty(value) {
    return /^(?:|-|—|null|undefined|NaN|N\/A|\[object Object\])$/i.test(String(value ?? "").trim());
  }

  // True when the whole value is an identifier for machines: GUID, hash, ARM path or tracking number.
  function detailIsRawId(value) {
    const s = String(value ?? "").trim();
    return new RegExp(`^${DETAIL_GUID}$`, "i").test(s)
      || /^(?:sha\d+:)?[0-9a-f]{16,}$/i.test(s)
      || /^(?:inc-)?corr-[\w.-]{6,}$/i.test(s)
      || /^(?:\/subscriptions\/|scope-[0-9a-f]{6,})\S*$/i.test(s)
      || /^[\w.]+=\S+(?:\s*[|;,]\s*[\w.]+=\S+)+$/.test(s);
  }

  function detailCodeLabel(value, isEn) {
    const key = String(value ?? "").trim().toLowerCase();
    const hit = Object.prototype.hasOwnProperty.call(DETAIL_CODE_LABELS, key) ? DETAIL_CODE_LABELS[key] : null;
    return hit ? hit[isEn ? 1 : 0] : String(value ?? "").trim();
  }

  // Headline and prose: no empty code marks, no mode tag, and a GUID shortened to its first block.
  function detailProse(value) {
    return String(value ?? "")
      .replace(/``/g, "")
      .replace(/\s*\[(?:shadow|enforce)\]/gi, "")
      .replace(new RegExp(`\\b([0-9a-f]{8})${DETAIL_GUID.slice(11)}\\b`, "gi"), "$1…")
      .replace(/[ \t]{2,}/g, " ")
      .trim();
  }

  // Splits [key, value] rows into key facts and collapsed references.
  function planDetailFacts(rows, opts) {
    const o = opts && typeof opts === "object" ? opts : {};
    const title = String(o.title || "").trim();
    const facts = [];
    const tech = [];
    const seen = new Set();
    (Array.isArray(rows) ? rows : []).forEach((row) => {
      if (!Array.isArray(row)) return;
      const k = String(row[0] ?? "").trim();
      const raw = String(row[1] ?? "").trim();
      if (!k || detailIsEmpty(raw)) return;
      if (raw === title) return;
      const id = `${k}|${raw}`;
      if (seen.has(id)) return;
      seen.add(id);
      if (detailIsRawId(raw)) {
        const arm = raw.match(/^(?:\/subscriptions\/|scope-).*\/([^/]+)$/i);
        if (arm && arm[1] !== title && !detailIsRawId(arm[1])) facts.push([k, arm[1]]);
        tech.push([k, raw]);
        return;
      }
      facts.push([k, detailProse(detailCodeLabel(raw, o.isEn === true))]);
    });
    return { facts, tech };
  }
  // </fdai-detail-facts>
  window.fdaiPlanDetailFacts = planDetailFacts;
  window.fdaiDetailProse = detailProse;
  window.fdaiDetailCodeLabel = (value) => detailCodeLabel(value, (document.documentElement.lang || "").toLowerCase().startsWith("en"));

  function openDrawerFrom(el, openOpts) {
    if (chatOpen) toggleChatSidebar(false);
    const bd = document.getElementById("fdaiDrawerBackdrop");
    const drawerWasOpen = Boolean(bd && !bd.hidden);
    const prevDrawerItemId = activeDrawerItemId;
    // Keep the original trigger when the open panel only switches items, so focus returns to it.
    if (!drawerWasOpen || !lastDrawerTrigger) lastDrawerTrigger = captureFocusReturn(el);
    const t = document.getElementById("fdaiDrawerTitle");
    const m = document.getElementById("fdaiDrawerMeta");
    const b = document.getElementById("fdaiDrawerBody");
    const f = document.getElementById("fdaiDrawerFacts");
    const foot = bd?.querySelector(".drawer-foot");
    const escD = escapeShellHtml;

    const tD = (v) =>
      v && window.fdaiV1I18n && typeof window.fdaiV1I18n.t === "function"
        ? window.fdaiV1I18n.t(String(v))
        : String(v ?? "");
    const rawTitle = detailProse(tD(el.getAttribute("data-drawer-title") || "상세 보기"));
    const metaText = detailProse(tD(el.getAttribute("data-drawer-meta") || ""));
    const rawMeta = metaText === rawTitle ? "" : metaText;
    const bodyText = detailProse(tD(el.getAttribute("data-drawer-body") || ""));
    const rawBody = bodyText === rawTitle || bodyText === rawMeta ? "" : bodyText;
    const rawBadge = tD(detailCodeLabel(el.getAttribute("data-drawer-badge") || "", false));
    const rawTone = el.getAttribute("data-drawer-tone") || "live";
    const itemId = (el.getAttribute("data-drawer-item-id") || "").trim();

    if (itemId) {
      activeDrawerItemId = itemId;
      const wantPush = drawerHistory.shouldPush(Boolean(openOpts && openOpts.userGesture === true), drawerWasOpen);
      const urlChanged = setSelectedItemInUrl(itemId, { push: wantPush });
      drawerHistory.recordOpen(wantPush && urlChanged === true, drawerWasOpen);
    } else {
      activeDrawerItemId = null;
      drawerHistory.reset();
    }

    if (t) {
      t.textContent = rawTitle;
    }
    if (m) {
      m.replaceChildren();
      if (rawBadge) {
        const badge = document.createElement("span");
        badge.className = `cs-badge tone-${rawTone}`;
        const dot = document.createElement("span");
        dot.className = "cs-dot";
        badge.append(dot, document.createTextNode(rawBadge));
        m.appendChild(badge);
      }
      if (rawMeta) {
        const sp = document.createElement("span");
        sp.textContent = rawMeta;
        m.appendChild(sp);
      }
    }
    if (b) {
      b.className = rawBody ? "drawer-summary-card" : "drawer-desc";
      b.textContent = rawBody;
      b.hidden = !rawBody;
      b.setAttribute("data-drawer-block", "summary");
      // Block order contract: head -> one-line summary -> key facts -> next actions -> collapsed evidence.
      if (f && b.parentNode && b.parentNode === f.parentNode && b.nextElementSibling !== f) {
        b.parentNode.insertBefore(b, f);
      }
    }
    if (f) {
      const rawFacts = el.getAttribute("data-drawer-facts") || "";
      const rawTech = el.getAttribute("data-drawer-tech") || "";
      const pairs = rawFacts.split(";").filter(Boolean).map((pair) => {
        const idx = pair.indexOf("|");
        if (idx === -1) return [pair.trim(), ""];
        return [pair.slice(0, idx).trim(), pair.slice(idx + 1).trim()];
      });
      const techPairs = rawTech.split(";").filter(Boolean).map((pair) => {
        const idx = pair.indexOf("|");
        if (idx === -1) return [pair.trim(), ""];
        return [pair.slice(0, idx).trim(), pair.slice(idx + 1).trim()];
      });
      const autoTechRows = techPairs.filter(([k, v]) => Boolean(String(k || "").trim()) && !detailIsEmpty(v));
      const isTechKey = (k) => /식별자|원본|해시|sha256|시퀀스|키|ID|URI|ARN|ARM/i.test(k);
      const plan = planDetailFacts(
        pairs.filter(([k]) => rawTech || !isTechKey(k)),
        { title: rawTitle, isEn: (document.documentElement.lang || "").toLowerCase().startsWith("en") }
      );
      const primaryRows = plan.facts;
      const keyedTechRows = rawTech ? [] : pairs.filter(([k, v]) => isTechKey(k) && !detailIsEmpty(v));
      const knownTech = new Set(autoTechRows.map(([, v]) => String(v)));
      keyedTechRows.concat(plan.tech).forEach((row) => {
        if (knownTech.has(String(row[1]))) return;
        knownTech.add(String(row[1]));
        autoTechRows.push(row);
      });

      const gridHtml = primaryRows.length
        ? `<div class="drawer-kv-grid" data-drawer-block="facts">${primaryRows.map(([k, v]) => {
            const fullCls = String(tD(v) || "").length >= 26 ? " is-full" : "";
            return `
            <div class="drawer-kv-cell${fullCls}">
              <dt>${escD(tD(k))}</dt>
              <dd>${escD(tD(v) || "-")}</dd>
            </div>`;
          }).join("")}</div>`
        : "";

      const techHtml = autoTechRows.length
        ? `<details class="drawer-tech-details" data-drawer-block="evidence">
            <summary><span>${escD(tD(`추적 참조 ID (${autoTechRows.length}건)`))}</span><span class="drawer-tech-hint">${escD(tD("펼쳐서 확인"))}</span></summary>
            <div class="drawer-tech-list">${autoTechRows.map(([k, v]) => `
              <div class="drawer-tech-row"><span>${escD(tD(k))}</span><code class="cell-mono">${escD(v || "-")}</code></div>`).join("")}
            </div>
          </details>`
        : "";
      f.innerHTML = `${gridHtml}${techHtml}`;
    }
    const panelEl = document.getElementById("fdaiDrawerPanel") || bd?.querySelector(".drawer-panel");
    const closeBtn = document.getElementById("fdaiDrawerClose");
    if (panelEl) {
      panelEl.querySelector(".drawer-head")?.setAttribute("data-drawer-block", "head");
      applyDetailMode(panelEl, false);
    }
    if (closeBtn) closeBtn.setAttribute("aria-label", tD(DETAIL_CLOSE_LABEL));
    if (foot) {
      foot.setAttribute("data-drawer-block", "actions");
      let copyBtn = document.getElementById("fdaiDrawerCopyLink");
      if (!copyBtn) {
        copyBtn = document.createElement("button");
        copyBtn.type = "button";
        copyBtn.id = "fdaiDrawerCopyLink";
        copyBtn.addEventListener("click", () => {
          const shareUrl = location.href;
          if (navigator.clipboard?.writeText) navigator.clipboard.writeText(shareUrl).catch(() => {});
          showToast("현재 항목의 고유 URL을 복사했습니다.");
        });
        // The share action is a quiet icon tool in the head; the footer keeps only actions.
        if (closeBtn && closeBtn.parentNode && panelEl && panelEl.contains(closeBtn)) {
          copyBtn.className = "icon-btn drawer-copy-btn";
          copyBtn.innerHTML = `<svg width="14" height="14" viewBox="0 0 20 20" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M8.5 11.5a3.5 3.5 0 005 0l2.5-2.5a3.5 3.5 0 00-5-5L10 5"/><path d="M11.5 8.5a3.5 3.5 0 00-5 0L4 11a3.5 3.5 0 005 5l1-1"/></svg>`;
          closeBtn.parentNode.insertBefore(copyBtn, closeBtn);
        } else {
          copyBtn.className = "cs-btn cs-btn-sm";
          copyBtn.textContent = "링크 복사";
          foot.prepend(copyBtn);
        }
      }
      if (copyBtn.classList.contains("drawer-copy-btn")) {
        copyBtn.setAttribute("aria-label", tD("현재 항목 링크 복사"));
        copyBtn.title = tD("링크 복사");
      } else {
        copyBtn.textContent = tD("링크 복사");
      }
      copyBtn.hidden = !itemId;

      let jmp = document.getElementById("fdaiDrawerJump");
      if (!jmp) {
        jmp = document.createElement("a");
        jmp.id = "fdaiDrawerJump";
        jmp.className = "cs-btn cs-btn-sm cs-btn-accent";
        foot.prepend(jmp);
      }
      jmp.removeAttribute("data-drawer-merged");
      const rawHref = (el.getAttribute("data-drawer-href") || "").trim();
      if (rawHref) {
        const hashMatch = rawHref.match(/^#tab=([a-z0-9-]+)$/i);
        const cleanHref = hashMatch ? panelUrl(hashMatch[1]) : rawHref;
        jmp.href = cleanHref;
        jmp.textContent = tD(el.getAttribute("data-drawer-href-label") || "관련 상세 화면 열기 →");
        jmp.hidden = false;
      } else {
        jmp.hidden = true;
      }
      // Exactly one accent (primary) action per panel: the jump link when present, else the chat ask.
      const askBtn = document.getElementById("fdaiDrawerAskChat");
      if (askBtn) askBtn.classList.toggle("cs-btn-accent", jmp.hidden);
    }
    if (bd) bd.hidden = false;
    const drawerBodyEl = panelEl?.querySelector(".drawer-body");
    // New item: start at the top. Same item refreshed in place: keep the reading position.
    if (drawerBodyEl && (!drawerWasOpen || prevDrawerItemId !== activeDrawerItemId)) drawerBodyEl.scrollTop = 0;
    if (!drawerWasOpen || !panelEl || !panelEl.contains(document.activeElement)) {
      closeBtn?.focus();
    }
  }

  function closeDrawer(closeOpts) {
    const how = closeOpts && typeof closeOpts === "object" ? closeOpts : {};
    const bd = document.getElementById("fdaiDrawerBackdrop");
    if (bd) bd.hidden = true;
    const closedItemId = activeDrawerItemId;
    if (activeDrawerItemId) {
      activeDrawerItemId = null;
      if (how.fromHistory === true) {
        // Back/Forward already moved the URL; never rewrite it here.
        drawerHistory.reset();
      } else if (how.viaUi === true && drawerHistory.takeBack()) {
        // The panel owns the current history entry: closing equals Back, so no dead entry remains.
        history.back();
      } else {
        drawerHistory.reset();
        setSelectedItemInUrl(null, { clearCompat: false });
      }
    } else {
      drawerHistory.reset();
    }
    restoreDrawerTriggerFocus(closedItemId);
  }

  // <fdai-focus-return>
  // Live refreshes re-render rows and cards while a panel is open, so the element that opened it is
  // often gone when it closes. Remember what the opener looked like and find its successor.
  const FOCUS_RETURN_SELECTOR = 'a[href], button:not([disabled]), input:not([disabled]), select:not([disabled]), textarea:not([disabled]), summary, [tabindex]:not([tabindex="-1"])';
  const focusReturnUsable = (el) => Boolean(el && el.isConnected && typeof el.getClientRects === "function" && el.getClientRects().length > 0);
  const focusReturnText = (el) => String(el.textContent || "").replace(/\s+/g, " ").trim().slice(0, 160);

  // Ways to recognise the same element after a re-render, most exact first.
  function focusReturnKeys(el) {
    const data = Array.from(el.attributes || [])
      .filter((a) => /^data-(?!drawer-(?!item-id)|i18n|float|ut-)/.test(a.name) && a.value)
      .map((a) => `${a.name}=${a.value}`).sort().join("|");
    const text = focusReturnText(el);
    return [el.id ? `id:${el.id}` : "", data ? `data:${data}` : "", text ? `text:${text}` : "", text ? `shape:${text.replace(/\d+/g, "#")}` : ""];
  }

  function focusReturnPeers(tag) {
    return Array.from(document.querySelectorAll(tag)).filter((el) => focusReturnUsable(el)
      && !el.closest("#fdaiDrawerBackdrop, #fdaiFloatDrawer, .is-float-open"));
  }

  // Describes the control to return to. Its position among elements of the same tag settles ties.
  function describeFocusReturn(from) {
    if (!from || !from.isConnected || from === document.body || typeof from.closest !== "function") return null;
    const el = from.closest(`${FOCUS_RETURN_SELECTOR}, tr`) || from.closest("li, article") || from;
    const tag = el.tagName.toLowerCase();
    return { el, tag, keys: focusReturnKeys(el), at: Array.from(document.querySelectorAll(tag)).indexOf(el) };
  }

  // Many screens redraw the clicked row before they open its panel, so the click itself is
  // remembered: by the time the panel opens, the element may already be gone.
  let lastGestureFocusReturn = null;
  function rememberGestureFocusReturn(target) {
    if (!(target instanceof Element) || target.closest("#fdaiDrawerBackdrop, #fdaiFloatDrawer, .is-float-open")) return;
    lastGestureFocusReturn = { memo: describeFocusReturn(target), time: Date.now() };
  }

  function captureFocusReturn(el) {
    // What the person pressed comes first: a filter button can open the panel of the first row.
    const pressed = lastGestureFocusReturn ? Date.now() - lastGestureFocusReturn.time : Infinity;
    if (pressed < 1000 && lastGestureFocusReturn.memo) return lastGestureFocusReturn.memo;
    if (el && el.isConnected) return describeFocusReturn(el);
    if (pressed < 3000) return lastGestureFocusReturn.memo;
    const active = document.activeElement;
    return active && !active.closest("#fdaiDrawerBackdrop, #fdaiFloatDrawer, .is-float-open") ? describeFocusReturn(active) : null;
  }

  function findFocusReturn(memo) {
    if (!memo) return null;
    if (focusReturnUsable(memo.el)) return memo.el;
    const peers = focusReturnPeers(memo.tag);
    for (let i = 0; i < memo.keys.length; i += 1) {
      const key = memo.keys[i];
      if (!key) continue;
      const same = peers.filter((p) => focusReturnKeys(p)[i] === key);
      if (same.length > 1) {
        const all = Array.from(document.querySelectorAll(memo.tag));
        same.sort((a, b) => Math.abs(all.indexOf(a) - memo.at) - Math.abs(all.indexOf(b) - memo.at));
      }
      if (same.length) return same[0];
    }
    return null;
  }

  // Focuses an element, or the control inside it when the element itself takes no focus.
  function focusElementOrControl(el) {
    if (!el) return false;
    const control = el.matches(FOCUS_RETURN_SELECTOR) ? el : el.querySelector(FOCUS_RETURN_SELECTOR);
    const target = control || el;
    if (!control) target.setAttribute("tabindex", "-1");
    try { target.focus({ preventScroll: true }); } catch (_e) { target.focus(); }
    return document.activeElement === target;
  }

  function returnFocusTo(memo) {
    focusElementOrControl(findFocusReturn(memo));
    // Closing also moves the URL, and some screens empty and redraw their list after that.
    [60, 200, 350, 600, 900, 1250, 1600].forEach((delay, i, all) => window.setTimeout(() => {
      const at = document.activeElement;
      const lost = !at || at === document.body || !at.isConnected || !focusReturnUsable(at);
      if (lost && !document.querySelector("#fdaiDrawerBackdrop:not([hidden]), #fdaiFloatDrawer:not([hidden]), .is-float-open")) {
        if (focusElementOrControl(findFocusReturn(memo)) || i < all.length - 1) return;
        // Nothing on the screen matches the opener any more: start again from the screen itself.
        const screen = document.querySelector(".panel-view:not([hidden])");
        screen?.setAttribute("tabindex", "-1");
        screen?.focus({ preventScroll: true });
      }
    }, delay));
  }
  // </fdai-focus-return>

  function restoreDrawerTriggerFocus(itemId) {
    const memo = lastDrawerTrigger;
    lastDrawerTrigger = null;
    if (!findFocusReturn(memo) && itemId) {
      const row = Array.from(document.querySelectorAll("[data-drawer-item-id]")).find((el) =>
        el.getAttribute("data-drawer-item-id") === itemId && focusReturnUsable(el) && !el.closest("#fdaiDrawerBackdrop"));
      if (row) { returnFocusTo(describeFocusReturn(row)); return; }
    }
    returnFocusTo(memo);
  }

