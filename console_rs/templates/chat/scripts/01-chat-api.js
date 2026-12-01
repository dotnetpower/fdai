  (() => {
    "use strict";

    // Capture initial /chat/sessions/<id>#turn-N synchronously during HTML parse BEFORE defer shell scripts
    // can normalize location.pathname back to /chat.
    const INITIAL_CHAT_PATH = String(window.location.pathname || "");
    const INITIAL_CHAT_HASH = String(window.location.hash || "");
    let initialChatPathConsumed = false;

    const CHAT_API = {
      health: "/api/v4/chat/health",
      sessions: "/api/v4/chat/sessions",
      context: "/api/v4/chat/context",
      stream: "/api/v4/chat/stream",
    };

    function safeInternalHref(raw, fallback) {
      const fb = fallback || "/chat";
      if (!raw || typeof raw !== "string") return fb;
      const trimmed = raw.trim();
      const lower = trimmed.toLowerCase();
      if (
        trimmed.startsWith("/") &&
        !trimmed.startsWith("//") &&
        !/[\\\u0000-\u001f\u007f]/.test(trimmed) &&
        !lower.includes("javascript:") &&
        !lower.includes("data:") &&
        !lower.includes("vbscript:") &&
        !lower.includes("file:")
      ) {
        try {
          const url = new URL(trimmed, window.location.origin);
          if (url.origin !== window.location.origin || !url.pathname.startsWith("/")) {
            return fb;
          }
          const routes = {
            dashboard: "/overview/dashboard",
            "cost-governance": "/overview/cost-governance",
            incidents: "/operations/incidents",
            "hil-queue": "/operations/hil-queue",
            live: "/operations/live",
            "code-security": "/operations/code-security",
            "change-requests": "/operations/change-requests",
            "vulnerability-risk": "/operations/vulnerability-risk",
            rules: "/governance/rules",
            ontology: "/governance/ontology",
            knowledge: "/governance/knowledge",
            documents: "/governance/documents",
            scope: "/governance/scope",
            agents: "/agents/agents",
            "agent-activity": "/agents/agent-activity",
            audit: "/evidence/audit",
            trace: "/evidence/trace",
            reports: "/evidence/reports",
            iam: "/settings/iam",
            models: "/settings/models",
            general: "/settings/general",
          };
          const tab = new URLSearchParams(url.hash.slice(1)).get("tab");
          if (tab && routes[tab] && ["/overview", "/operations", "/governance", "/agents", "/evidence", "/settings"].includes(url.pathname)) {
            url.pathname = routes[tab];
            url.hash = "";
          } else if (routes[url.pathname.slice(1)]) {
            url.pathname = routes[url.pathname.slice(1)];
          }
          return url.pathname + url.search + url.hash;
        } catch (_e) {
          return fb;
        }
      }
      return fb;
    }

    function redactSecretsClient(raw) {
      if (raw == null) return "";
      return String(raw)
        .replace(/-----BEGIN [A-Z0-9 ]*PRIVATE KEY-----[\s\S]*?-----END [A-Z0-9 ]*PRIVATE KEY-----/g, "[REDACTED_PRIVATE_KEY]")
        .replace(/\b(Bearer\s+)[A-Za-z0-9._~+/=-]{8,}/gi, "$1[REDACTED]")
        .replace(/\beyJ[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{8,}\b/g, "[REDACTED]")
        .replace(/\b(?:ghp_|github_pat_|glpat-|sk-)[A-Za-z0-9_-]{12,}\b/g, "[REDACTED]")
        .replace(/\bAKIA[0-9A-Z]{16}\b/g, "[REDACTED]")
        .replace(/\b(AccountKey|SharedAccessKey|password|passwd|api_key|apikey|client_secret|access_token|refresh_token|token|secret|sig)=([^;\s&"']+)/gi, "$1=[REDACTED]")
        .replace(/\b(x-api-key|authorization)\s*:\s*([^\r\n;]+)/gi, "$1: [REDACTED]");
    }

    function safeAssetSrc(raw, fallback) {
      const fb = fallback || "/agent-icons/bragi.svg";
      if (!raw || typeof raw !== "string") return fb;
      const trimmed = raw.trim();
      const safeAssetSrcSafePath =
        (trimmed.startsWith("/agent-icons/") || trimmed.startsWith("/azure-icons/") || trimmed.startsWith("/assets/")) &&
        !trimmed.includes("..") &&
        !trimmed.includes("//") &&
        !/[\\\u0000-\u001f\u007f?#]/.test(trimmed);
      if (safeAssetSrcSafePath) {
        return trimmed;
      }
      return fb;
    }

    function isLiveMode() {
      if (window.fdaiV4Live && typeof window.fdaiV4Live.isLiveMode === "function") {
        return window.fdaiV4Live.isLiveMode();
      }
      return true;
    }

    function chatIsEn() {
      return Boolean(window.fdaiV4I18n && typeof window.fdaiV4I18n.isEn === "function" && window.fdaiV4I18n.isEn());
    }

    function chatT(koText, enOverride) {
      if (window.fdaiV4I18n && typeof window.fdaiV4I18n.t === "function") {
        return window.fdaiV4I18n.t(koText, enOverride);
      }
      return chatIsEn() && typeof enOverride === "string" && enOverride.length > 0 ? enOverride : String(koText ?? "");
    }

    function chatNumberLocale() {
      return chatIsEn() ? "en-US" : "ko-KR";
    }

    function formatKstTime(iso) {
      if (!iso) return chatT("미측정", "Not measured");
      if (window.fdaiV4Humanize && typeof window.fdaiV4Humanize.timestamp === "function") {
        return window.fdaiV4Humanize.timestamp(iso);
      }
      const d = new Date(iso);
      if (Number.isNaN(d.getTime())) return String(iso);
      const loc = chatNumberLocale();
      try {
        return new Intl.DateTimeFormat(loc, {
          timeZone: "Asia/Seoul",
          month: "2-digit",
          day: "2-digit",
          hour: "2-digit",
          minute: "2-digit",
          hour12: false,
        }).format(d);
      } catch (_e) {
        return d.toLocaleString(loc);
      }
    }

    function encodeSessionDeepId(id) {
      const clean = String(id || "").trim();
      if (!clean) return "";
      return clean.startsWith("session:") ? clean : "session:" + clean;
    }

    function decodeSessionDeepId(raw) {
      const clean = String(raw || "").trim();
      if (!clean) return "";
      return clean.startsWith("session:") ? clean.slice("session:".length).trim() : clean;
    }

    function sanitizeSessionPathId(raw) {
      const clean = decodeSessionDeepId(raw);
      if (!clean || clean.length > 80 || clean.includes("..")) return "";
      return /^[A-Za-z0-9_.:-]+$/.test(clean) ? clean : "";
    }

    function inboundSessionId() {
      const m = String(window.location.pathname || "").match(/^\/chat\/sessions\/([^/?#]+)\/?$/);
      if (m && m[1]) {
        initialChatPathConsumed = true;
        try {
          return sanitizeSessionPathId(decodeURIComponent(m[1]));
        } catch (_e) {
          return sanitizeSessionPathId(m[1]);
        }
      }
      if (!initialChatPathConsumed) {
        const mInit = INITIAL_CHAT_PATH.match(/^\/chat\/sessions\/([^/?#]+)\/?$/);
        if (mInit && mInit[1]) {
          initialChatPathConsumed = true;
          try {
            return sanitizeSessionPathId(decodeURIComponent(mInit[1]));
          } catch (_e) {
            return sanitizeSessionPathId(mInit[1]);
          }
        }
      }
      const params = new URLSearchParams(window.location.search);
      const selected = window.fdaiV4Selection?.getSelectedItem?.() || "";
      return sanitizeSessionPathId(params.get("item") || params.get("session") || selected);
    }

    const VALID_INSP_TABS = new Set(["evidence", "context", "lineage"]);
    const VALID_FILTERS = new Set(["all", "user", "incidents", "governance"]);
    const VALID_MODES = new Set(["operator", "discussion"]);
    const VALID_TIERS = new Set(["auto", "t1", "t2"]);

    function syncChatUrlState(patch, opts) {
      if (!patch || typeof patch !== "object") return;
      const usePush = Boolean(opts && opts.push);
      try {
        const u = new URL(window.location.href);
        Object.entries(patch).forEach(([k, v]) => {
          if (v === null || v === undefined || v === "") u.searchParams.delete(k);
          else u.searchParams.set(k, String(v));
        });
        const nextUrl = u.pathname + u.search + u.hash;
        const curUrl = window.location.pathname + window.location.search + window.location.hash;
        if (nextUrl === curUrl) return;
        const nextState = Object.assign({}, history.state && typeof history.state === "object" ? history.state : {}, {
          panelId: "command-deck-chat",
        });
        if (usePush) history.pushState(nextState, "", nextUrl);
        else history.replaceState(nextState, "", nextUrl);
      } catch (_e) {
        // ignore URL sync error
      }
    }

    function syncChatSessionPath(sessionId, opts) {
      const clean = sanitizeSessionPathId(sessionId);
      const usePush = Boolean(opts && opts.push);
      const restoreHash = opts && typeof opts.hash === "string" ? opts.hash : "";
      const clearHash = Boolean(opts && opts.clearHash);
      try {
        const u = new URL(window.location.href);
        const nextPath = clean ? ("/chat/sessions/" + encodeURIComponent(clean)) : "/chat";
        const pathChanged = u.pathname !== nextPath;
        u.pathname = nextPath;
        u.searchParams.delete("item");
        u.searchParams.delete("session");
        if (clean || pathChanged) u.searchParams.delete("sample");
        if (restoreHash) u.hash = restoreHash;
        else if (clearHash || pathChanged) u.hash = "";
        const nextUrl = u.pathname + u.search + u.hash;
        const curUrl = window.location.pathname + window.location.search + window.location.hash;
        if (nextUrl === curUrl) return;
        const nextState = Object.assign({}, history.state && typeof history.state === "object" ? history.state : {}, {
          panelId: "command-deck-chat",
          sessionId: clean || null,
        });
        if (usePush) history.pushState(nextState, "", nextUrl);
        else history.replaceState(nextState, "", nextUrl);
      } catch (_e) {
        // ignore URL sync error
      }
    }

    function scrollToTurnHashIfPresent(explicitHash) {
      const rawHash = typeof explicitHash === "string" && explicitHash ? explicitHash : String(window.location.hash || "");
      const m = rawHash.match(/^#turn-(\d+)$/i);
      if (!m || !turnsContainerEl) return false;
      const idx = Number(m[1]);
      let node = document.getElementById("turn-" + m[1]);
      if (!node) {
        const agentTurns = turnsContainerEl.querySelectorAll(".chat-turn-agent");
        if (Number.isFinite(idx) && idx >= 0 && idx < agentTurns.length) {
          node = agentTurns[idx];
          if (node && !node.id) node.id = "turn-" + m[1];
        }
      }
      if (!node) return false;
      try {
        node.scrollIntoView({ behavior: prefersReducedMotion() ? "auto" : "smooth", block: "center" });
        node.classList.remove("ed-turn-highlight");
        void node.offsetWidth;
        node.classList.add("ed-turn-highlight");
        window.setTimeout(() => node.classList.remove("ed-turn-highlight"), 2200);
      } catch (_e) {}
      return true;
    }

    function buildCrossUrl(panelId, itemId, fallbackHref) {
      const cleanItem = itemId == null ? "" : String(itemId).trim();
      if (window.fdaiV4Selection && typeof window.fdaiV4Selection.buildItemUrl === "function" && panelId) {
        return safeInternalHref(window.fdaiV4Selection.buildItemUrl(panelId, cleanItem), fallbackHref || "/chat");
      }
      const url = new URL(safeInternalHref(fallbackHref || "/chat"), window.location.origin);
      if (cleanItem && cleanItem !== "active-scope") url.searchParams.set("item", cleanItem);
      return url.pathname + url.search + url.hash;
    }

    function el(tag, cls, text) {
      const node = document.createElement(tag);
      if (cls) node.className = cls;
      if (text != null) node.textContent = String(text);
      if (tag === "button") queueMicrotask(() => annotateChatButton(node));
      return node;
    }

    const state = {
      activeSessionId: "conv-" + Date.now(),
      activeFilter: "all",
      searchQuery: "",
      selectedNode: "active-scope",
      selectedScopeLabel: "",
      scopeOptions: [],
      scopesError: false,
      scopesLoadSeq: 0,
      contextLoadSeq: 0,
      welcomeMetricsSig: "",
      lastLivePulseAt: 0,
      lastLivePulseSig: "",
      lastHealthRefreshAt: 0,
      lastHistoryRestoreUrl: "",
      lastHistoryRestoreAt: 0,
      scopeSelectSig: "",
      contextLabel: "AI 채팅 · 전체 관측 범위",
      sessions: [],
      sessionsSignature: "",
      citesSignature: "",
      contextSignature: "",
      sessionsError: false,
      lastContext: null,
      lastWelcomeSummary: null,
      lastTurnCount: 0,
      lastEvidence: null,
      lastTrajectory: null,
      stagedFile: null,
      streaming: false,
      abortController: null,
      sessionTurnsAbort: null,
      sessionsListAbort: null,
      inspectorRafId: 0,
      scrollRafId: 0,
      autoGrowRafId: 0,
      lastAutoGrowHeight: 28,
      autoScrollPinned: true,
      pendingInspectorPayload: null,
      promptQueue: [],
      queueSeq: 0,
      queuePaused: false,
      steerNext: null,
      stopRequested: false,
      sessionLoadSeq: 0,
      streamSeq: 0,
      pendingDelete: null,
      renamingSessionId: null,
      pinnedIds: [],
      showAllRefSessions: false,
      slashIndex: 0,
      activeInspTab: "evidence",
      microToastTimer: null,
      lastSubmittedText: "",
      lastSubmittedAt: 0,
      prevStageStatus: { label: "연결 확인 중", tone: "tone-neutral" },
    };

    const MAX_PROMPT_CHARS = 4000;
    const MAX_PROMPT_QUEUE = 8;
    const PREFS_STORAGE_KEY = "fdai.chat.prefs.v1";
    const CHAT_BUTTON_HELP = {
      cdNewChatBtn: ["새 대화", "저장된 대화는 보관합니다. 작성 중인 질문이나 예약이 있으면 초기화 전에 확인합니다."],
      cdHeaderNewBtn: ["새 대화", "저장된 대화는 보관합니다. 작성 중인 질문이나 예약이 있으면 초기화 전에 확인합니다."],
      cdActiveFilterReset: ["검색 · 필터 초기화", "목록의 검색어와 분류만 초기화합니다. 저장된 대화는 삭제하지 않습니다."],
      cdUndoBtn: ["대화 삭제 실행 취소", "5초 유예 중인 삭제를 취소하고 대화를 목록에 복원합니다."],
      cdQueueResumeBtn: ["다음 예약 질문 실행", "일시 중지된 예약에서 첫 질문 한 건을 지금 전송합니다."],
      cdQueueClearBtn: ["예약 질문 전체 취소", "확인 후 아직 전송하지 않은 예약 질문만 제거합니다. 현재 답변은 중지하지 않습니다."],
      cdInboundContextClear: ["조회 범위 해제", "조회 범위를 전체로 돌립니다. 대화와 작성 중인 질문은 유지합니다."],
      cdScrollBottomBtn: ["최신 답변으로 이동", "대화 스레드의 맨 아래로 이동합니다."],
      inspCopyLinkBtn: ["대화 링크 복사", "선택한 대화를 다시 열 수 있는 주소를 클립보드에 복사합니다."],
      cdAttachBtn: ["참고 파일명 연결", "파일 이름을 질문의 참고 정보로 연결합니다. 파일 내용은 업로드하지 않습니다."],
      cdAttachmentRemove: ["참고 파일명 제거", "연결한 파일 이름만 제거합니다. 로컬 파일은 삭제하지 않습니다."],
      fdaiDrawerClose: ["상세 보기 닫기", "변경을 확인하지 않고 상세 드로어를 닫습니다."],
      fdaiDrawerDismiss: ["상세 보기 닫기", "변경을 확인하지 않고 상세 드로어를 닫습니다."],
      inspRefreshCtxBtn: ["연결 상태 새로고침", "현재 조회 범위의 데이터 연결 상태를 다시 조회합니다."],
    };

    function annotateChatButton(button) {
      const actionHelp = {
        select: ["대화 열기", "선택한 대화의 이력과 관련 자료를 불러옵니다."],
        pin: ["대화 고정 전환", "이 브라우저에서 대화를 목록 상단에 고정하거나 해제합니다."],
        rename: ["대화 이름 변경", "선택한 대화의 표시 제목을 변경합니다. 이력은 유지됩니다."],
        delete: ["대화 삭제 검토", "삭제 확인 화면을 엽니다. 확인 후에도 5초 동안 실행 취소할 수 있습니다."],
        retry: ["목록 다시 조회", "실패한 대화 목록 조회를 다시 시도합니다."],
        "reset-filter": ["검색 · 필터 초기화", "목록의 검색어와 분류만 초기화합니다. 대화는 삭제하지 않습니다."],
        "toggle-more": ["관련 기록 펼치기 · 접기", "관련 운영 기록의 표시 개수만 변경합니다."],
      };
      let help = CHAT_BUTTON_HELP[button.id] || actionHelp[button.getAttribute("data-session-action")];
      const label = (button.getAttribute("aria-label") || button.textContent || "").replace(/\s+/g, " ").trim();
      if (button.matches(".cs-code-copy, .sse-copy-btn")) {
        button.disabled = !navigator.clipboard || typeof navigator.clipboard.writeText !== "function";
        help = [button.classList.contains("cs-code-copy") ? "코드 원문 복사" : "답변 복사", button.disabled ? "클립보드가 지원되지 않습니다. 내용을 직접 선택해 복사해 주세요." : "선택한 내용을 클립보드에 복사합니다."];
      }
      if (button.classList.contains("ed-flow-btn")) help = [button.querySelector(".ed-flow-name")?.textContent || "실행 단계", button.disabled ? "이 단계의 이동 가능한 상세 기록이 아직 없어 버튼을 사용할 수 없습니다." : "이 단계에 기록된 자료나 응답 위치로 이동합니다."];
      if (!help && button.getAttribute("data-ut-title") && button.getAttribute("data-ut-body")) {
        help = [button.getAttribute("data-ut-title"), button.getAttribute("data-ut-body")];
      }
      if (!help && button.hasAttribute("data-filter")) help = [label + " 분류", "선택한 분류로 대화 목록을 조회합니다. 대화는 삭제하지 않습니다."];
      if (!help && button.hasAttribute("data-insp-tab")) help = [label, "선택한 자료 패널을 표시합니다. 질문을 전송하거나 리소스를 변경하지 않습니다."];
      if (!help && button.hasAttribute("data-slash")) help = [button.getAttribute("data-cmd"), "이 조회 명령의 질문을 즉시 전송합니다. 리소스 변경은 실행하지 않습니다."];
      if (!help && button.hasAttribute("data-starter")) help = [label, "표시된 예시 질문을 즉시 전송합니다. 리소스 변경은 실행하지 않습니다."];
      if (!help && button.hasAttribute("data-queue-remove")) help = [label, "확인 후 이 예약 질문만 취소합니다. 현재 답변은 유지합니다."];
      if (!help && button.classList.contains("cd-insp-item-btn")) help = [label || "상세 자료", "선택한 자료의 출처와 기술 상세를 드로어에서 확인합니다."];
      if (!help && button.classList.contains("ed-refs-toggle")) help = ["참조한 내용 펼치기 · 접기", "이 답변에 기록된 조회와 인용 출처를 펼치거나 접습니다."];
      if (!help && (label === "도움됨" || label === "Helpful")) help = ["도움됨 표시", "이 화면에서 긍정 피드백을 선택하거나 해제합니다. 서버에 영구 저장하지 않습니다."];
      if (!help && (label === "보완 필요" || label === "Needs work")) help = ["보완 필요 표시", "이 화면에서 보완 요청을 선택하거나 해제합니다. 서버에 영구 저장하지 않습니다."];
      if (!help && (label === "다시 질문" || label === "Ask again")) help = ["같은 질문 다시 전송", "이 답변의 원래 질문을 즉시 다시 전송합니다."];
      if (!help && (label.startsWith("기술 상세") || label.startsWith("Technical details"))) help = ["기술 상세 펼치기 · 접기", "이 답변의 요청·세션·출처 메타데이터를 펼치거나 접습니다."];
      if (!help && (/다시 시도|Retry/i).test(label)) help = [label, "실패한 요청을 다시 시도합니다."];
      if (help) {
        button.setAttribute("data-ut-title", chatT(help[0]));
        button.setAttribute("data-ut-body", chatT(help[1]));
      }
      if (!button.title) button.title = button.getAttribute("data-ut-title") || label;
    }

    function createChatCodeBlock(source, language, title) {
      const clean = redactSecretsClient(source);
      if (window.fdaiCodeHighlight?.createBlock) {
        const block = window.fdaiCodeHighlight.createBlock(clean, language || "", { title });
        block.querySelectorAll("button").forEach(annotateChatButton);
        return block;
      }
      console.warn("Chat code highlighter unavailable; displaying plain source");
      const block = el("div", "cs-code-block");
      block.appendChild(el("p", "", "구문 강조기 미준비 · 원문 표시"));
      const pre = el("pre", "cs-code-pre");
      pre.appendChild(el("code", "", clean));
      block.appendChild(pre);
      return block;
    }

    const workspaceEl = document.getElementById("cdWorkspace");
    const mobileScrimEl = document.getElementById("cdMobileScrim");
    const microToastEl = document.getElementById("cdMicroToast");
    const scrollBottomBtnEl = document.getElementById("cdScrollBottomBtn");
    const activeFilterBarEl = document.getElementById("cdActiveFilterBar");
    const activeFilterTextEl = document.getElementById("cdActiveFilterText");
    const activeFilterResetEl = document.getElementById("cdActiveFilterReset");
    const undoBarEl = document.getElementById("cdUndoBar");
    const undoTextEl = document.getElementById("cdUndoText");
    const undoBtnEl = document.getElementById("cdUndoBtn");
    const queueBarEl = document.getElementById("cdQueueBar");
    const queueTextEl = document.getElementById("cdQueueText");
    const queueItemsEl = document.getElementById("cdQueueItems");
    const queueResumeBtnEl = document.getElementById("cdQueueResumeBtn");
    const queueClearBtnEl = document.getElementById("cdQueueClearBtn");
    const shareLinkBtnEl = document.getElementById("cdShareLinkBtn");
    const charCounterEl = document.getElementById("cdCharCounter");
    const inboundContextBarEl = document.getElementById("cdInboundContextBar");
    const inboundContextTextEl = document.getElementById("cdInboundContextText");
    const inboundContextClearEl = document.getElementById("cdInboundContextClear");
    const leftRailEl = document.getElementById("cdLeftRail");
    const rightRailEl = document.getElementById("cdRightRail");
    const closeLeftOverlayBtnEl = document.getElementById("cdCloseLeftOverlayBtn");
    const closeRightOverlayBtnEl = document.getElementById("cdCloseRightOverlayBtn");
    const inspCopyLinkBtnEl = document.getElementById("inspCopyLinkBtn");
    const inspSessionTitleEl = document.getElementById("inspSessionTitle");
    const inspSessionMetaEl = document.getElementById("inspSessionMeta");
    const inspProposalSlotEl = document.getElementById("inspProposalSlot");
    const inspProposalRiskEl = document.getElementById("inspProposalRisk");
    const inspProposalSummaryEl = document.getElementById("inspProposalSummary");
    const inspProposalLinkEl = document.getElementById("inspProposalLink");
    const inspTrajTimelineEl = document.getElementById("inspTrajTimeline");
    const inspCtxSourceEl = document.getElementById("inspCtxSource");
    const inspRefreshCtxBtnEl = document.getElementById("inspRefreshCtxBtn");
    const threadNoticeEl = document.getElementById("cdThreadNotice");
    const threadNoticeTextEl = document.getElementById("cdThreadNoticeText");

    function buildSkeletonStack(rows) {
      const stack = el("div", "cd-skeleton-stack");
      stack.setAttribute("aria-hidden", "true");
      const widths = ["is-wide", "is-mid", "is-short"];
      for (let i = 0; i < (rows || 3); i += 1) {
        stack.appendChild(el("div", "cd-skeleton-bar " + widths[i % widths.length]));
      }
      return stack;
    }

    function formatSourceScopeKo(source, measured) {
      if (!isLiveMode()) return "Sample 시뮬레이션 (실측 DB 격리됨)";
      const src = String(source || "").toLowerCase();
      if (src.includes("operator-service") || src.includes("operator_service")) return "운영 AI 서비스 (실측)";
      if (src.includes("postgres") || src.includes("local_db") || src.includes("db-direct")) return "로컬 실측 DB 직접 조회";
      if (measured) return "로컬 실측 원장";
      return "미연결 · 오프라인 대기";
    }

    function renderInlineRecoveryCard(container, opts) {
      if (!container) return;
      const box = el("div", "cd-inline-error");
      box.setAttribute("role", "alert");
      box.appendChild(el("strong", "", opts.title || "요청을 완료하지 못했습니다"));
      if (opts.detail) box.appendChild(el("span", "", opts.detail));
      const actions = el("div", "cd-inline-error-actions");
      if (typeof opts.onRetry === "function") {
        const retryBtn = el("button", "cs-btn cs-btn-sm", opts.retryLabel || "다시 시도");
        retryBtn.type = "button";
        retryBtn.addEventListener("click", () => {
          box.remove();
          opts.onRetry();
        });
        actions.appendChild(retryBtn);
      }
      if (typeof opts.onSecondary === "function") {
        const secBtn = el("button", "cs-btn cs-btn-sm", opts.secondaryLabel || "새 대화");
        secBtn.type = "button";
        secBtn.setAttribute("data-ut-title", opts.secondaryLabel || "새 대화");
        secBtn.setAttribute("data-ut-body", "현재 요청을 다시 실행하지 않고 새 대화 시작을 검토합니다. 작성 내용은 확인 후 초기화합니다.");
        secBtn.addEventListener("click", () => {
          box.remove();
          opts.onSecondary();
        });
        actions.appendChild(secBtn);
      }
      if (actions.childElementCount) box.appendChild(actions);
      container.appendChild(box);
      scheduleScrollToBottom(true);
    }
    const sessionListEl = document.getElementById("cdSessionList");
    const sessionSearchEl = document.getElementById("cdSessionSearch");
    const sessionFootStatusEl = document.getElementById("cdSessionFootStatus");
    const sessionCountEl = document.getElementById("cdSessionCount");
    const stageTitleEl = document.getElementById("cdStageTitle");
    const stageStatusBadgeEl = document.getElementById("cdStageStatusBadge");
    const scopeLabelEl = document.getElementById("cdScopeLabel");
    const transcriptEl = document.getElementById("cdTranscript");
    const welcomeHeroEl = document.getElementById("cdWelcomeHero");
    const turnsContainerEl = document.getElementById("cdTurnsContainer");
    function parseSortableCellValue(raw) {
      const text = String(raw || "").trim();
      const cleaned = text.replace(/,/g, "");
      const numMatch = cleaned.match(/^[-+]?\d+(?:\.\d+)?/);
      if (numMatch && cleaned.length <= numMatch[0].length + 4) {
        const parsed = Number(numMatch[0]);
        if (Number.isFinite(parsed)) return { numeric: true, num: parsed, text };
      }
      return { numeric: false, num: 0, text };
    }

    function extractTableRows(table) {
      const headers = Array.from(table.querySelectorAll("thead th")).map((th) => {
        const lbl = th.querySelector(".cd-th-sort-label");
        return (lbl ? lbl.textContent : th.textContent || "").trim();
      });
      const rows = Array.from(table.querySelectorAll("tbody tr")).map((tr) =>
        Array.from(tr.querySelectorAll("td")).map((td) => (td.textContent || "").replace(/\s+/g, " ").trim()),
      );
      return { headers, rows };
    }

    function tableToMarkdown(table) {
      const { headers, rows } = extractTableRows(table);
      if (!headers.length) return "";
      const escCell = (v) => String(v || "").replace(/\r?\n/g, " ").replace(/\|/g, "\\|");
      const lines = [
        "| " + headers.map(escCell).join(" | ") + " |",
        "| " + headers.map(() => "---").join(" | ") + " |",
      ];
      rows.forEach((r) => lines.push("| " + r.map(escCell).join(" | ") + " |"));
      return lines.join("\n");
    }

    function tableToCsv(table) {
      const { headers, rows } = extractTableRows(table);
      const escCsv = (v) => {
        let s = String(v || "");
        if (/^[=+\-@\t\r]/.test(s)) s = "'" + s;
        return /[",\n\r]/.test(s) ? "\"" + s.replace(/"/g, "\"\"") + "\"" : s;
      };
      return [headers, ...rows].map((r) => r.map(escCsv).join(",")).join("\r\n");
    }

    function downloadTextFile(filename, content, mimeType) {
      try {
        const blob = new Blob([content], { type: mimeType });
        const url = URL.createObjectURL(blob);
        const a = document.createElement("a");
        a.href = url;
        a.download = filename;
        document.body.appendChild(a);
        a.click();
        a.remove();
        setTimeout(() => URL.revokeObjectURL(url), 1000);
        return true;
      } catch (err) {
        console.warn("Download failed:", err);
        return false;
      }
    }

    function downloadChatTraceReceipt() {
      const traj = Array.isArray(state.lastTrajectory) ? state.lastTrajectory : [];
      const cites = Array.isArray(state.lastEvidence?.citations) ? state.lastEvidence.citations : [];
      if (!traj.length && !cites.length) {
        showMicroToast("저장할 추적 기록이 아직 없습니다");
        return;
      }
      const receipt = {
        schema: "fdai.chat.trace_receipt.v1",
        exported_at: new Date().toISOString(),
        session_id: state.activeSessionId || "active",
        selected_scope: state.selectedNode || "active-scope",
        read_only_boundary: true,
        trajectory: traj,
        citations: cites,
      };
      const safeId = String(state.activeSessionId || "session").replace(/[^a-zA-Z0-9_-]/g, "_").slice(0, 48);
      const safeReceiptJson = redactSecretsClient(JSON.stringify(receipt, null, 2));
      if (downloadTextFile("fdai-chat-trace-" + safeId + ".json", safeReceiptJson, "application/json;charset=utf-8")) {
        showMicroToast("추적 영수증 JSON을 저장했습니다");
      }
    }

    function enhanceMarkdownTables(container) {
      if (!container) return;
      container.querySelectorAll(".chat-md-table-wrap").forEach((wrap) => {
        if (wrap.dataset.cdTableReady === "1") return;
        const table = wrap.querySelector("table.chat-md-table");
        const thead = table?.querySelector("thead");
        const tbody = table?.querySelector("tbody");
        if (!table || !thead || !tbody) return;
        const ths = Array.from(thead.querySelectorAll("th"));
        if (!ths.length) return;
        wrap.dataset.cdTableReady = "1";

        const rowCount = tbody.querySelectorAll("tr").length;
        const toolbar = el("div", "cd-table-tools");
        toolbar.appendChild(el("span", "cd-table-count", rowCount + "행 · 헤더 클릭 정렬"));
        const actions = el("div", "cd-table-actions");

        const copyMdBtn = el("button", "cd-table-tool-btn", "표 복사");
        copyMdBtn.type = "button";
        copyMdBtn.setAttribute("data-ut-title", "표 마크다운 복사");
        copyMdBtn.setAttribute("data-ut-body", "표 내용을 마크다운 형식으로 클립보드에 복사합니다.");
        copyMdBtn.addEventListener("click", async () => {
          const md = tableToMarkdown(table);
          if (!navigator.clipboard || typeof navigator.clipboard.writeText !== "function") {
            showMicroToast(chatT("표를 복사하지 못했습니다", "Could not copy table"));
            return;
          }
          try {
            await navigator.clipboard.writeText(md);
            showMicroToast(chatT("표를 마크다운으로 복사했습니다", "Copied table as Markdown"));
          } catch (_e) {
            showMicroToast(chatT("표를 복사하지 못했습니다", "Could not copy table"));
          }
        });
        actions.appendChild(copyMdBtn);

        const csvBtn = el("button", "cd-table-tool-btn", "CSV");
        csvBtn.type = "button";
        csvBtn.setAttribute("data-ut-title", "CSV 다운로드");
        csvBtn.setAttribute("data-ut-body", "표 데이터를 CSV 파일로 다운로드합니다.");
        csvBtn.addEventListener("click", () => {
          if (downloadTextFile("fdai-chat-table-" + Date.now() + ".csv", "\uFEFF" + tableToCsv(table), "text/csv;charset=utf-8")) {
            showMicroToast("표 데이터를 CSV로 저장했습니다");
          }
        });
        actions.appendChild(csvBtn);
        toolbar.appendChild(actions);
        wrap.insertBefore(toolbar, table);

        ths.forEach((th, colIdx) => {
          const origText = (th.textContent || "").trim();
          th.setAttribute("aria-sort", "none");
          const sortBtn = el("button", "cd-th-sort-btn");
          sortBtn.type = "button";
          sortBtn.appendChild(el("span", "cd-th-sort-label", origText));
          const arrow = el("span", "cd-th-sort-icon", "↕");
          arrow.setAttribute("aria-hidden", "true");
          sortBtn.appendChild(arrow);
          sortBtn.addEventListener("click", () => {
            const prev = th.getAttribute("aria-sort");
            const nextDir = prev === "ascending" ? "descending" : "ascending";
            ths.forEach((other) => {
              other.setAttribute("aria-sort", other === th ? nextDir : "none");
              const ic = other.querySelector(".cd-th-sort-icon");
              if (ic) ic.textContent = other === th ? (nextDir === "ascending" ? "↑" : "↓") : "↕";
            });
            const rows = Array.from(tbody.querySelectorAll("tr"));
            rows.sort((ra, rb) => {
              const va = parseSortableCellValue(ra.children[colIdx]?.textContent || "");
              const vb = parseSortableCellValue(rb.children[colIdx]?.textContent || "");
              const cmp = va.numeric && vb.numeric
                ? va.num - vb.num
                : va.text.localeCompare(vb.text, chatIsEn() ? "en" : "ko", { numeric: true, sensitivity: "base" });
              return nextDir === "ascending" ? cmp : -cmp;
            });
            const frag = document.createDocumentFragment();
            rows.forEach((r) => frag.appendChild(r));
            tbody.replaceChildren(frag);
          });
          th.replaceChildren(sortBtn);
        });
      });
    }

    function enhanceAnalysisAndTraceUi(container) {
      if (!container) return;
      container.querySelectorAll(".ed-refs").forEach((refsEl) => {
        if (refsEl.dataset.cdSafePill === "1") return;
        const toggle = refsEl.querySelector(".ed-refs-toggle");
        if (!toggle) return;
        refsEl.dataset.cdSafePill = "1";
        const pill = el("span", "cd-refs-safe-pill", "읽기 전용 · Safe");
        const tally = toggle.querySelector(".ed-refs-tally");
        if (tally) toggle.insertBefore(pill, tally);
        else toggle.appendChild(pill);
      });
      container.querySelectorAll(".sse-turn-foot").forEach((footEl) => {
        const bar = footEl.querySelector(".sse-turn-actions, .ed-actions")
          || (footEl.firstElementChild && footEl.firstElementChild.querySelector("button") ? footEl.firstElementChild : null);
        if (!bar || bar.dataset.cdTraceBtn === "1") return;
        bar.dataset.cdTraceBtn = "1";
        const btn = el("button", "cd-trace-export-btn", "추적 JSON");
        btn.type = "button";
        btn.setAttribute("data-ut-title", "추적 영수증 다운로드");
        btn.setAttribute("data-ut-body", "이 턴의 IQL·SQL 쿼리와 출처 영수증을 JSON으로 내려받습니다.");
        btn.addEventListener("click", downloadChatTraceReceipt);
        bar.appendChild(btn);
      });
    }

    const downloadTraceBtnEl = document.getElementById("cdDownloadTraceBtn");
    downloadTraceBtnEl?.addEventListener("click", downloadChatTraceReceipt);

    const annotateTurnButtons = () => {
      enhanceMarkdownTables(turnsContainerEl);
      enhanceAnalysisAndTraceUi(turnsContainerEl);
      turnsContainerEl?.querySelectorAll("button").forEach(annotateChatButton);
    };
    ["pointerover", "focusin"].forEach((eventName) => turnsContainerEl?.addEventListener(eventName, (ev) => {
      const button = ev.target instanceof Element ? ev.target.closest("button") : null;
      if (button) annotateChatButton(button);
    }, true));
    turnsContainerEl?.addEventListener("click", (ev) => {
      const button = ev.target instanceof Element ? ev.target.closest(".ed-flow-btn") : null;
      if (button && !button.hasAttribute("aria-current")) showMicroToast("이 단계의 확인 가능한 기록이 아직 없습니다");
    });
    const sampleBarEl = document.getElementById("cdSampleBar");
    const sampleScenarioBtnsEl = document.getElementById("cdSampleScenarioBtns");
    const inputEl = document.getElementById("cdInput");
    const composerFormEl = document.getElementById("cdComposerForm");
    const sendBtnEl = document.getElementById("cdSendBtn");
    const stopBtnEl = document.getElementById("cdStopBtn");
    const busyModeEl = document.getElementById("cdBusyMode");
    const modeSelectEl = document.getElementById("cdModeSelect");
    const tierSelectEl = document.getElementById("cdTierSelect");
    const slashPopoverEl = document.getElementById("cdSlashPopover");
    const attachBtnEl = document.getElementById("cdAttachBtn");
    const fileInputEl = document.getElementById("cdFileInput");
    const attachmentChipEl = document.getElementById("cdAttachmentChip");
    const attachmentNameEl = document.getElementById("cdAttachmentName");
    const attachmentRemoveEl = document.getElementById("cdAttachmentRemove");
    const readinessGridEl = document.getElementById("readinessGrid");
    const drawerBackdropEl = document.getElementById("fdaiDrawerBackdrop");
    const drawerTitleEl = document.getElementById("fdaiDrawerTitle");
    const drawerMetaEl = document.getElementById("fdaiDrawerMeta");
    const drawerBodyEl = document.getElementById("fdaiDrawerBody");
    const drawerDeepLinkEl = document.getElementById("fdaiDrawerDeepLink");

    // Sample-only scenarios (never rendered in Live mode)
    function getSampleScenarios() {
      if (chatIsEn()) {
        return [
          {
            id: "sample-rca",
            title: "Cluster CPU saturation & pending approval analysis",
            sub: "Sample scenario · SRE",
            user: "Summarize the root cause of the production cluster CPU spike and pending approval actions",
            trajectory: [
              {
                step: 1,
                total: 5,
                phase: "intent",
                title: "Intent & query scope check",
                status: "done",
                duration_ms: 12,
                summary: "Classified as 'Incidents · Risk analysis' · Mode: Multi-agent discussion · Read-only boundary verified",
                details: { topic: "risks", mode: "discussion", tier: "t1", keywords: ["cluster", "CPU", "approval"] },
              },
              {
                step: 2,
                total: 5,
                phase: "ontology_query",
                title: "Ontology resource & lineage query",
                status: "done",
                duration_ms: 38,
                summary: "Matched 3 of 2,213 sample resources · Retrieved 5 two-hop relationships",
                queries: [
                  {
                    stage: "ontology_resources",
                    title: "Ontology resource keyword match lookup",
                    iql: "ontology_resource\n| where name ~ 'aks' or object_type ~ 'kubernetes'\n| sort updated_at desc\n| limit 6",
                    sql: "SELECT name, object_type, resource_group, region, properties\nFROM ontology_resource\nWHERE name ILIKE '%aks%' OR object_type ILIKE '%kubernetes%'\nORDER BY updated_at DESC LIMIT 6;",
                    row_count: 3,
                    duration_ms: 18,
                  },
                  {
                    stage: "ontology_links",
                    title: "2-Hop resource dependency lineage lookup",
                    iql: "ontology_link\n| where from_id in ('aks-prod-02', 'pg-orders-kr') or to_id in ('aks-prod-02', 'pg-orders-kr')\n| sort created_at desc\n| limit 12",
                    sql: "SELECT link_type, from_id, to_id\nFROM ontology_link\nWHERE from_id IN ($matched_ids) OR to_id IN ($matched_ids)\nLIMIT 12;",
                    row_count: 5,
                    duration_ms: 20,
                  },
                ],
              },
              {
                step: 3,
                total: 5,
                phase: "policy_audit",
                title: "Operating rules, incidents & audit cross-check",
                status: "done",
                duration_ms: 24,
                summary: "All 7 safeguards verified · Direct mutation blocked · Routed to Approval Queue",
              },
              {
                step: 4,
                total: 5,
                phase: "prompt_assembly",
                title: "Evidence synthesis & answer planning",
                status: "done",
                duration_ms: 14,
                summary: "Fast data analysis · ~310 est. input tokens · Safety rules and live summary grounded",
                prompt: {
                  model_route: "Fast data analysis (Sample)",
                  estimated_tokens: 310,
                  history_turns: 0,
                  system_prompt: "[FDAI Grounded Operations Prompt · Read-Only]\nYou are Bragi, the explanation agent of the FDAI autonomous operations control plane. Cite only observed facts and never guess unmeasured values. State changes are allowed only in the Approval Queue after verifying all 7 safeguards.",
                  grounding_context: "- Resource: Sample AKS Node Pool (CPU 91% forecast)\n- Linked DB: Sample Orders PostgreSQL (connection pool 92%)\n- Pending Approval: Node pool scale-out (A3 high risk · 18s rollback verified)",
                  user_prompt: "Summarize the root cause of the production cluster CPU spike and pending approval actions",
                },
              },
              {
                step: 5,
                total: 5,
                phase: "generation",
                title: "Verification & live response streaming",
                status: "done",
                duration_ms: 106,
                summary: "3 citations linked · High-speed streaming completed with Markdown table",
              },
            ],
            answer: [
              "### Cluster CPU Saturation & Pending Approval Analysis (Sample)",
              "",
              "Based on 2-hop ontology lineage [1] and recent audit records [2], connection pool contention accumulated right after the Orders API deployment, forecasting cluster CPU utilization to reach **91%**.",
              "",
              "| Category | Target Resource | Observed Metric | Risk Class · Action |",
              "| --- | --- | --- | --- |",
              "| Compute | Sample AKS Cluster | CPU 91% (+5m forecast) | A3 · Node pool scale-out pending approval |",
              "| Database | Sample Orders PostgreSQL | Pool 92% · p95 1.8s | Recommend checking connection timeout |",
              "| Security · Policy | Sample Key Vault | 2 exceptions expiring soon | Governance review required |",
              "",
              "- **Safety Boundary**: Chat never mutates resources directly. Execution is permitted only via the Approval Queue after verifying all 7 safeguards (stop condition, 18s rollback, target lock, idempotency key, two-phase audit).",
            ].join("\n"),
            citations: [
              { title: "Ontology 2-Hop Dependency Graph", tag: "Sample · Ontology", href: "/governance/ontology", panel_id: "ontology" },
              { title: "Approval Queue · Node Pool Scale-out Request", tag: "Sample · A3 Approval", href: "/operations/hil-queue", panel_id: "hil-queue" },
              { title: "Audit History Timeline", tag: "Sample · Audit", href: "/evidence/audit", panel_id: "audit" },
            ],
            proposal_draft: {
              title: "Node Pool Scale-out Approval Review (Sample)",
              badge: "A3 · Pending Approval",
              description: "Transferred to the Approval Queue after verifying all 7 safeguards.",
              safeguards: ["Stop condition", "18s rollback", "Blast-radius limit", "Dry-run passed", "Target lock", "Idempotency key", "Two-phase audit"],
              primary_label: "Open Approval Queue →",
              primary_href: "/operations/hil-queue",
              secondary_label: "View Audit History →",
              secondary_href: "/evidence/audit",
            },
            followups: [
              "Show detailed verification status for all 7 safeguards",
              "Analyze the linked database latency root cause further",
            ],
          },
        ];
      }
      return [
        {
          id: "sample-rca",
          title: "클러스터 CPU 포화 · 승인 대기 분석",
          sub: "Sample 시나리오 · SRE",
          user: "현재 프로덕션 클러스터 CPU 급증 원인과 승인 대기 중인 조치를 요약해 줘",
          trajectory: [
            {
              step: 1,
              total: 5,
              phase: "intent",
              title: "질문 의도 · 조회 범위 확인",
              status: "done",
              duration_ms: 12,
              summary: "의도 '인시던트 · 리스크 분석' 분류 · 모드: 에이전트 토론 · 조회 전용 경계 확인",
              details: { topic: "risks", mode: "discussion", tier: "t1", keywords: ["클러스터", "CPU", "승인"] },
            },
            {
              step: 2,
              total: 5,
              phase: "ontology_query",
              title: "온톨로지 리소스 · 계통 쿼리",
              status: "done",
              duration_ms: 38,
              summary: "샘플 리소스 2,213건 중 3건 매칭 · 2-Hop 관계 5건 조회",
              queries: [
                {
                  stage: "ontology_resources",
                  title: "온톨로지 리소스 키워드 매칭 조회",
                  iql: "ontology_resource\n| where name ~ 'aks' or object_type ~ 'kubernetes'\n| sort updated_at desc\n| limit 6",
                  sql: "SELECT name, object_type, resource_group, region, properties\nFROM ontology_resource\nWHERE name ILIKE '%aks%' OR object_type ILIKE '%kubernetes%'\nORDER BY updated_at DESC LIMIT 6;",
                  row_count: 3,
                  duration_ms: 18,
                },
                {
                  stage: "ontology_links",
                  title: "2-Hop 리소스 의존성 계통 조회",
                  iql: "ontology_link\n| where from_id in ('aks-prod-02', 'pg-orders-kr') or to_id in ('aks-prod-02', 'pg-orders-kr')\n| sort created_at desc\n| limit 12",
                  sql: "SELECT link_type, from_id, to_id\nFROM ontology_link\nWHERE from_id IN ($matched_ids) OR to_id IN ($matched_ids)\nLIMIT 12;",
                  row_count: 5,
                  duration_ms: 20,
                },
              ],
            },
            {
              step: 3,
              total: 5,
              phase: "policy_audit",
              title: "운영 규칙 · 인시던트 · 감사 기록 대조",
              status: "done",
              duration_ms: 24,
              summary: "7대 안전장치 검증 통과 · 직접 변경 차단 · 승인 대기열 이관 확인",
            },
            {
              step: 4,
              total: 5,
              phase: "prompt_assembly",
              title: "자료 정리 · 답변 설계",
              status: "done",
              duration_ms: 14,
              summary: "빠른 데이터 분석 · 입력 분량 약 310토큰 · 안전 규칙과 실측 요약 정리 완료",
              prompt: {
                model_route: "빠른 데이터 분석 (예시)",
                estimated_tokens: 310,
                history_turns: 0,
                system_prompt: "[FDAI Grounded Operations Prompt · Read-Only]\n당신은 FDAI 자율 운영 제어 평면의 설명 에이전트 Bragi입니다. 관측된 사실만 인용하고 미측정 값은 추정하지 마세요. 상태 변경은 7대 안전장치 검증 후 승인 대기열에서만 허용됩니다.",
                grounding_context: "- 리소스: 샘플 AKS 노드 풀 (CPU 91% 예측)\n- 연관 DB: 샘플 주문 PostgreSQL (연결 풀 92%)\n- 승인 대기: 노드 풀 확장 (A3 고위험 · 롤백 18초 검증)",
                user_prompt: "현재 프로덕션 클러스터 CPU 급증 원인과 승인 대기 중인 조치를 요약해 줘",
              },
            },
            {
              step: 5,
              total: 5,
              phase: "generation",
              title: "내용 확인 · 실시간 답변 출력",
              status: "done",
              duration_ms: 106,
              summary: "참고 출처 3건 연결 · 마크다운 표 포함 고속 스트리밍 완료",
            },
          ],
          answer: [
            "### 클러스터 CPU 포화 및 승인 대기 분석 (Sample)",
            "",
            "온톨로지 2-Hop 계통 분석 [1]과 최근 운영 이력 대조 [2] 결과, 주문 API 배포 직후 연결 풀 대기가 누적되며 클러스터 CPU 점유율이 **91%**까지 상승할 것으로 예측되었습니다.",
            "",
            "| 구분 | 대상 리소스 | 관측 지표 | 위험 등급 · 조치 |",
            "| --- | --- | --- | --- |",
            "| 컴퓨트 | 샘플 AKS 클러스터 | CPU 91% (+5분 예측) | A3 · 노드 풀 확장 승인 대기 |",
            "| 데이터베이스 | 샘플 주문 PostgreSQL | 커넥션 풀 92% · p95 1.8초 | 연결 타임아웃 점검 권고 |",
            "| 보안 · 정책 | 샘플 Key Vault | 예외 만료 예정 2건 | 거버넌스 검토 필요 |",
            "",
            "- **안전 경계**: 채팅에서는 리소스를 직접 변경하지 않으며, 7대 안전장치(중지 조건·18초 롤백·대상 잠금·멱등키·2단계 감사) 검증 후 승인 대기열에서만 실행할 수 있습니다.",
          ].join("\n"),
          citations: [
            { title: "온톨로지 2-Hop 의존성 그래프", tag: "Sample · 온톨로지", href: "/governance/ontology", panel_id: "ontology" },
            { title: "승인 대기열 · 노드 풀 확장 요청", tag: "Sample · A3 승인", href: "/operations/hil-queue", panel_id: "hil-queue" },
            { title: "운영 이력 타임라인", tag: "Sample · 감사", href: "/evidence/audit", panel_id: "audit" },
          ],
          proposal_draft: {
            title: "노드 풀 확장 승인 요청 검토 (Sample)",
            badge: "A3 · 승인 대기",
            description: "7대 안전장치 검증을 마친 뒤 승인 대기열로 이관되었습니다.",
            safeguards: ["중지 조건", "롤백 18초", "영향 반경 제한", "사전 모의 통과", "대상 잠금", "멱등키 고정", "2단계 감사"],
            primary_label: "승인 대기열 열기 →",
            primary_href: "/operations/hil-queue",
            secondary_label: "운영 이력 보기 →",
            secondary_href: "/evidence/audit",
          },
          followups: [
            "7대 안전장치 검증 상세 내용을 보여줘",
            "연관 데이터베이스 지연 원인을 더 분석해 줘",
          ],
        },
      ];
    }

    function openDetailDrawer(opts) {
      if (!drawerBackdropEl || !drawerTitleEl || !drawerBodyEl) return;
      state.lastFocusBeforeDrawer = document.activeElement instanceof HTMLElement ? document.activeElement : null;
      drawerTitleEl.textContent = opts.title || "상세 정보";
      if (drawerMetaEl) drawerMetaEl.textContent = opts.meta || "";
      drawerBodyEl.textContent = "";
      const panel = document.getElementById("fdaiDrawerPanel");
      panel?.setAttribute("role", opts.onConfirmAction ? "alertdialog" : "dialog");
      panel?.removeAttribute("aria-describedby");

      if (opts.summary) {
        const card = el("div", "drawer-summary-card");
        card.id = "fdaiDrawerSummary";
        panel?.setAttribute("aria-describedby", card.id);
        card.appendChild(el("p", "", opts.summary));
        drawerBodyEl.appendChild(card);
      }

      if (Array.isArray(opts.kv) && opts.kv.length) {
        const grid = el("div", "drawer-kv-grid");
        opts.kv.forEach(([k, v]) => {
          const cell = el("div", "drawer-kv-item");
          cell.appendChild(el("span", "drawer-kv-k", k));
          cell.appendChild(el("strong", "drawer-kv-v", v));
          grid.appendChild(cell);
        });
        drawerBodyEl.appendChild(grid);
      }

      if (typeof opts.onResetAction === "function") {
        const resetActionBtn = el("button", "cs-btn cs-btn-sm", opts.resetActionLabel || "전체 관측 범위로 재설정");
        resetActionBtn.type = "button";
        resetActionBtn.setAttribute("data-ut-title", "조회 범위 재설정");
        resetActionBtn.setAttribute("data-ut-body", "조회 범위만 전체로 돌립니다. 대화나 질문은 삭제하지 않습니다.");
        resetActionBtn.addEventListener("click", () => {
          opts.onResetAction();
          closeDetailDrawer();
        });
        drawerBodyEl.appendChild(resetActionBtn);
      }

      if (typeof opts.onConfirmAction === "function") {
        const confirmBtn = el("button", "cs-btn", opts.confirmActionLabel || "확인");
        confirmBtn.id = "cdConfirmAction";
        confirmBtn.type = "button";
        confirmBtn.setAttribute("data-ut-title", opts.confirmActionLabel || "변경 확인");
        confirmBtn.setAttribute("data-ut-body", "위에 설명된 변경만 확인하고 실행합니다. 닫기나 Esc는 변경을 취소합니다.");
        confirmBtn.addEventListener("click", () => {
          confirmBtn.disabled = true;
          closeDetailDrawer();
          opts.onConfirmAction();
        }, { once: true });
        drawerBodyEl.appendChild(confirmBtn);
      }

      if (opts.techDetails) {
        const det = el("details", "drawer-tech-details");
        det.appendChild(el("summary", "", "기술 상세 보기"));
        const rawTech = typeof opts.techDetails === "string" ? opts.techDetails : JSON.stringify(opts.techDetails, null, 2);
        det.appendChild(createChatCodeBlock(rawTech, opts.codeLanguage || (typeof opts.techDetails === "string" ? "" : "json"), "기술 상세"));
        drawerBodyEl.appendChild(det);
      }

      if (drawerDeepLinkEl) {
        if (opts.actionHref) {
          drawerDeepLinkEl.href = safeInternalHref(opts.actionHref, "/chat");
          drawerDeepLinkEl.textContent = opts.actionLabel || "해당 화면으로 이동 →";
          drawerDeepLinkEl.hidden = false;
        } else {
          drawerDeepLinkEl.hidden = true;
        }
      }

      drawerBackdropEl.hidden = false;
      document.getElementById("fdaiDrawerClose")?.focus();
    }

    function closeDetailDrawer() {
      if (drawerBackdropEl) drawerBackdropEl.hidden = true;
      const target = state.lastFocusBeforeDrawer;
      state.lastFocusBeforeDrawer = null;
      if (target && document.contains(target)) {
        try { target.focus(); } catch (_e) {}
      } else {
        inputEl?.focus();
      }
    }

    document.getElementById("fdaiDrawerClose")?.addEventListener("click", closeDetailDrawer);
    document.getElementById("fdaiDrawerDismiss")?.addEventListener("click", closeDetailDrawer);
    drawerBackdropEl?.addEventListener("click", (ev) => {
      if (ev.target === drawerBackdropEl) closeDetailDrawer();
    });

    function setStageStatus(label, tone, isTransient) {
      if (!stageStatusBadgeEl) return;
      if (!isTransient) {
        state.prevStageStatus = { label: String(label || ""), tone: tone || "tone-neutral" };
      }
      stageStatusBadgeEl.className = "cd-status-inline " + (tone || "tone-neutral");
      stageStatusBadgeEl.textContent = "";
      stageStatusBadgeEl.appendChild(el("span", "cs-dot"));
      stageStatusBadgeEl.appendChild(el("span", "", label));
    }

    function markMetricsUnmeasured() {
      ["kpiResourcesVal", "kpiIncidentsVal", "kpiHilVal", "kpiAuditVal"].forEach((id) => {
        const node = document.getElementById(id);
        if (node && (node.textContent === "확인 중" || node.textContent === "Checking" || node.textContent === "미측정" || node.textContent === "Not measured" || !node.textContent)) {
          node.textContent = chatT("미측정", "Not measured");
        }
      });
    }

    function syncThreadNotice(turnCount) {
      if (!threadNoticeEl || !threadNoticeTextEl) return;
      const n = Number(turnCount || 0);
      state.lastTurnCount = n;
      if (n >= 8) {
        threadNoticeTextEl.textContent = chatT(
          "저장된 대화 " + n + "턴 · 위로 스크롤해 이전 질문을 확인하거나 하단 버튼으로 최신 답변으로 이동하세요.",
          n + " saved turns · Scroll up for earlier questions or use the bottom button to jump to the latest answer.",
        );
        threadNoticeEl.hidden = false;
      } else {
        threadNoticeEl.hidden = true;
      }
    }

    const LIVE_PULSE_COOLDOWN_MS = 10000;

    function isUserInteractingInChat() {
      if (state.streaming || state.pendingDelete || state.renamingSessionId) return true;
      if (drawerBackdropEl && !drawerBackdropEl.hidden) return true;
      if (slashPopoverEl && !slashPopoverEl.hidden) return true;
      if (
        document.querySelector(
          ".fdai-agui-lightbox:not([hidden]), .fdai-support-modal:not([hidden]), .fdai-support-backdrop:not([hidden]), [role='dialog']:not([hidden])",
        )
      ) {
        return true;
      }
      const active = document.activeElement;
      if (active && (active === inputEl || active === sessionSearchEl)) return true;
      if (active && active instanceof HTMLElement && ["INPUT", "TEXTAREA", "SELECT"].includes(active.tagName)) {
        if (workspaceEl && workspaceEl.contains(active)) return true;
      }
      if (inputEl && String(inputEl.value || "").trim().length > 0) return true;
      return false;
    }

    function mergeWelcomeMetrics(base, patch) {
      const merged = base && typeof base === "object" ? Object.assign({}, base) : {};
      if (!patch || typeof patch !== "object") return merged;
      const pickFinite = (val) => (val != null && val !== "" && Number.isFinite(Number(val)) ? Number(val) : null);
      const res = pickFinite(patch.ontology_resources_total);
      const incs = pickFinite(patch.incidents_total ?? patch.open_incidents);
      const hil = pickFinite(patch.hil_pending);
      const audits = pickFinite(patch.audits_total);
      if (res != null) merged.ontology_resources_total = res;
      if (incs != null) {
        merged.incidents_total = incs;
        merged.open_incidents = incs;
      }
      if (hil != null) merged.hil_pending = hil;
      if (audits != null) merged.audits_total = audits;
      if (patch.measurement_status) merged.measurement_status = patch.measurement_status;
      return merged;
    }

    function applyMetricsToWelcome(summary, opts) {
      if (!summary) return;
      const merged = mergeWelcomeMetrics(state.lastWelcomeSummary, summary);
      state.lastWelcomeSummary = merged;
      const silent = Boolean(opts && opts.silent);
      const loc = chatNumberLocale();
      const en = chatIsEn();
      const res = merged.ontology_resources_total;
      const incs = merged.incidents_total ?? merged.open_incidents;
      const hil = merged.hil_pending;
      const audits = merged.audits_total;
      if (res == null && incs == null && hil == null && audits == null) return;
      const nextSig = JSON.stringify([en, res ?? null, incs ?? null, hil ?? null, audits ?? null]);
      if (nextSig === state.welcomeMetricsSig) return;
      state.welcomeMetricsSig = nextSig;

      const setVal = (valId, valText) => {
        const vEl = document.getElementById(valId);
        if (vEl && valText != null && vEl.textContent !== String(valText)) {
          vEl.textContent = String(valText);
        }
      };

      if (res != null && Number.isFinite(Number(res))) {
        setVal("kpiResourcesVal", Number(res).toLocaleString(loc) + (en ? "" : "개"));
      }
      if (incs != null && Number.isFinite(Number(incs))) {
        setVal("kpiIncidentsVal", Number(incs).toLocaleString(loc) + (en ? "" : "건"));
      }
      if (hil != null && Number.isFinite(Number(hil))) {
        setVal("kpiHilVal", Number(hil).toLocaleString(loc) + (en ? "" : "건"));
      }
      if (audits != null && Number.isFinite(Number(audits))) {
        setVal("kpiAuditVal", Number(audits).toLocaleString(loc) + (en ? "" : "건"));
      }
      const kpiRow = document.getElementById("cdWelcomeKpis");
      const welcomeVisible = Boolean(welcomeHeroEl && !welcomeHeroEl.hidden);
      if (!silent && welcomeVisible && kpiRow && !prefersReducedMotion() && window.fdaiV4Shimmer && typeof window.fdaiV4Shimmer.pulse === "function") {
        kpiRow.querySelectorAll(".cd-live-metric-pill").forEach((pill) => window.fdaiV4Shimmer.pulse(pill));
      }
    }

    function classifyCitationBadge(c) {
      const pid = String(c?.panel_id || "").toLowerCase();
      const href = String(c?.href || "").toLowerCase();
      const rawTag = String(c?.tag || c?.kind || "").trim();
      const label = String(c?.title || c?.label || "").toLowerCase();
      if (pid === "ontology" || href.includes("/ontology") || label.includes("온톨로지")) {
        return { text: "온톨로지", symbol: "◈" };
      }
      if (pid === "rules" || href.includes("/rules") || label.includes("규칙") || label.includes("정책")) {
        return { text: "규칙 · 정책", symbol: "§" };
      }
      if (pid === "audit" || pid === "trace" || href.includes("/audit") || href.includes("/trace") || label.includes("감사")) {
        return { text: "운영 이력", symbol: "≡" };
      }
      if (pid === "incidents" || href.includes("/incidents") || label.includes("인시던트")) {
        return { text: "인시던트", symbol: "△" };
      }
      if (pid === "hil-queue" || href.includes("/hil-queue") || label.includes("승인")) {
        return { text: "승인 대기", symbol: "◇" };
      }
      return { text: rawTag && rawTag !== "출처" ? rawTag : "운영 자료", symbol: "•" };
    }

    function cleanParens(raw) {
      return String(raw || "")
        .replace(/\(\(/g, "(")
        .replace(/\)\)/g, ")")
        .replace(/\(\s*\)/g, "")
        .replace(/\s{2,}/g, " ")
        .trim();
    }

    function shortResourceId(raw) {
      const cleaned = cleanParens(raw);
      return cleaned
        .replace(/\b[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}\b/gi, (m) => m.slice(0, 8) + "…")
        .replace(/([a-z0-9-]{10,})([0-9a-f]{12,})([a-z0-9_-]*)/gi, (_m, head, _hash, tail) => {
          const h = head.replace(/[-_.]+$/, "").slice(0, 20);
          const t = tail ? tail.replace(/^[-_.]+/, "").slice(-6) : "";
          return h + "…" + t;
        });
    }

    function formatDurationHuman(ms) {
      if (ms === null || ms === undefined || ms === "") return chatT("미측정", "Not measured");
      const n = Number(ms);
      if (!Number.isFinite(n) || n < 0) return chatT("미측정", "Not measured");
      if (n === 0) return "<1ms";
      if (n >= 1000) return (n / 1000).toFixed(1) + (chatIsEn() ? "s" : "초");
      return Math.round(n) + "ms";
    }

    function renderInspectorTrajTimeline(steps) {
      if (!inspTrajTimelineEl) return;
      const frag = document.createDocumentFragment();
      if (!Array.isArray(steps) || !steps.length) {
        const preview = [
          { title: "질문 의도 · 조회 범위 확인", summary: "질문 목적과 대상 리소스 범위를 판별합니다." },
          { title: "온톨로지 IQL · 원장 조회", summary: "온톨로지 IQL과 인시던트 · 운영 이력에서 자료를 수집합니다." },
          { title: "운영 규칙 · 안전 경계 대조", summary: "발동된 정책 규칙과 조회 전용 경계를 확인합니다." },
          { title: "자료 정리 · 답변 생성", summary: "확인된 출처 번호와 함께 답변을 실시간 스트리밍합니다." },
        ];
        preview.forEach((step) => {
          const row = el("div", "cd-traj-step-row is-idle");
          row.setAttribute("data-ut-title", step.title);
          row.setAttribute("data-ut-body", step.summary);
          const head = el("div", "cd-traj-step-head");
          const label = el("span", "cd-traj-step-label");
          label.appendChild(el("span", "cd-traj-step-sym", "◌"));
          label.appendChild(el("span", "", step.title));
          head.appendChild(label);
          head.appendChild(el("span", "cd-traj-step-dur", "대기"));
          row.appendChild(head);
          frag.appendChild(row);
        });
        inspTrajTimelineEl.replaceChildren(frag);
        return;
      }

      const maxMs = steps.reduce((mx, p) => Math.max(mx, Number(p?.duration_ms) || 0), 1);
      steps.forEach((p, idx) => {
        const done = p?.status === "done" || p?.status === "completed" || p?.duration_ms != null;
        const row = el("div", "cd-traj-step-row" + (done ? " is-done" : ""));
        const stepTitle = String(p?.title || "단계 " + (idx + 1));
        const qCount = Array.isArray(p?.queries) ? p.queries.length : 0;
        const stepTip = [p?.summary || "", qCount > 0 ? "조회 쿼리 " + qCount + "건" : ""].filter(Boolean).join(" · ");
        row.setAttribute("data-ut-title", stepTitle);
        row.setAttribute("data-ut-body", stepTip || "실측 자료 수집 및 답변 구성 단계입니다.");

        const head = el("div", "cd-traj-step-head");
        const label = el("span", "cd-traj-step-label");
        label.appendChild(el("span", "cd-traj-step-sym", done ? "✓" : "◌"));
        label.appendChild(el("span", "", stepTitle));
        head.appendChild(label);
        head.appendChild(el("span", "cd-traj-step-dur", p?.duration_ms != null ? formatDurationHuman(p.duration_ms) : "—"));
        row.appendChild(head);

        const track = el("div", "cd-traj-bar-track");
        const fill = el("div", "cd-traj-bar-fill");
        const pct = p?.duration_ms != null ? Math.max(12, Math.min(100, Math.round((Number(p.duration_ms) / maxMs) * 100))) : done ? 100 : 35;
        fill.style.width = pct + "%";
        track.appendChild(fill);
        row.appendChild(track);
        if (Array.isArray(p?.queries) && p.queries.length) {
          const details = el("details", "drawer-tech-details");
          details.appendChild(el("summary", "", "조회 코드 " + p.queries.length + "건 보기"));
          p.queries.forEach((query, queryIdx) => {
            const title = query?.label || "조회 " + (queryIdx + 1);
            if (typeof query === "string") {
              details.appendChild(createChatCodeBlock(query, "", title));
              return;
            }
            const languages = ["iql", "sql"].filter((lang) => typeof query?.[lang] === "string");
            if (languages.length) {
              languages.forEach((lang) => details.appendChild(createChatCodeBlock(query[lang], lang, title)));
            } else {
              details.appendChild(createChatCodeBlock(JSON.stringify(query, null, 2), "json", title));
            }
          });
          row.appendChild(details);
        }
        frag.appendChild(row);
      });
      inspTrajTimelineEl.replaceChildren(frag);
    }

    function syncCitedChipHighlight(targetIdx) {
      if (!turnsContainerEl) return;
      turnsContainerEl.querySelectorAll(".cite-chip").forEach((chip) => {
        const cNum = String(chip.getAttribute("data-cite-ref") || chip.getAttribute("data-cite") || chip.textContent || "").replace(/[^\d]/g, "");
        chip.classList.toggle("is-cited-active", Boolean(targetIdx) && cNum === String(targetIdx));
      });
    }

    function compactCitationTitle(raw) {
      return shortResourceId(raw || "참고 자료");
    }

    function activateInspectorTab(target, optsOrSkipSave) {
      const opts =
        typeof optsOrSkipSave === "boolean"
          ? { skipSave: optsOrSkipSave, syncUrl: false }
          : (optsOrSkipSave || {});
      const skipSave = Boolean(opts.skipSave);
      const shouldSyncUrl = opts.syncUrl !== false;
      const tabName = VALID_INSP_TABS.has(target) ? target : "evidence";
      const changed = state.activeInspTab !== tabName;
      state.activeInspTab = tabName;
      document.querySelectorAll("[data-insp-tab]").forEach((b) => {
        const active = b.getAttribute("data-insp-tab") === tabName;
        b.classList.toggle("is-active", active);
        b.setAttribute("aria-selected", String(active));
      });
      const tabs = {
        evidence: document.getElementById("cdTabEvidence"),
        context: document.getElementById("cdTabContext"),
        lineage: document.getElementById("cdTabLineage"),
      };
      Object.entries(tabs).forEach(([k, node]) => {
        if (node) node.hidden = k !== tabName;
      });
      if (!skipSave) saveChatPrefs();
      if (shouldSyncUrl && (changed || opts.forceUrl)) {
        syncChatUrlState({ insp: tabName === "evidence" ? null : tabName }, { push: opts.push !== false });
      }
    }

    function syncOverlayAccessibility() {
      const isNarrowRight = window.innerWidth <= 1280;
      const isNarrowLeft = window.innerWidth <= 820;
      const leftOpen = Boolean(workspaceEl?.classList.contains("left-open-mobile"));
      const rightOpen = Boolean(workspaceEl?.classList.contains("right-open-mobile"));
      if (leftRailEl) {
        if (isNarrowLeft && leftOpen) leftRailEl.setAttribute("aria-modal", "true");
        else leftRailEl.removeAttribute("aria-modal");
      }
      if (rightRailEl) {
        if (isNarrowRight && rightOpen) rightRailEl.setAttribute("aria-modal", "true");
        else rightRailEl.removeAttribute("aria-modal");
      }
      document.getElementById("cdToggleLeftBtn")?.setAttribute(
        "aria-pressed",
        String(isNarrowLeft ? leftOpen : !workspaceEl?.classList.contains("left-collapsed")),
      );
      document.getElementById("cdToggleRightBtn")?.setAttribute(
        "aria-pressed",
        String(isNarrowRight ? rightOpen : !workspaceEl?.classList.contains("right-collapsed")),
      );
    }

    function syncMobileScrim() {
      const open = Boolean(
        workspaceEl &&
          (workspaceEl.classList.contains("left-open-mobile") || workspaceEl.classList.contains("right-open-mobile")),
      );
      if (mobileScrimEl) mobileScrimEl.hidden = !open;
      syncOverlayAccessibility();
    }

    function closeMobileOverlays(returnFocus) {
      const hadOverlay = Boolean(
        workspaceEl &&
          (workspaceEl.classList.contains("left-open-mobile") || workspaceEl.classList.contains("right-open-mobile")),
      );
      workspaceEl?.classList.remove("left-open-mobile", "right-open-mobile");
      syncMobileScrim();
      if (hadOverlay && returnFocus !== false) {
        inputEl?.focus();
      }
    }

    function syncInspectorSessionSummary(title, metaText) {
      if (inspSessionTitleEl) {
        inspSessionTitleEl.textContent = shortResourceId(title || stageTitleEl?.textContent || "새 운영 대화");
      }
      if (inspSessionMetaEl) {
        inspSessionMetaEl.textContent = metaText || (isLiveMode() ? "실측 대화" : "예시 시나리오");
      }
    }

    function syncQuickCrossLinks(cites) {
      const quickEl = document.getElementById("inspQuickLinks");
      if (!quickEl) return;
      const byPanel = {};
      (Array.isArray(cites) ? cites : []).forEach((c) => {
        if (c && c.panel_id && !byPanel[c.panel_id]) {
          byPanel[c.panel_id] = buildCrossUrl(c.panel_id, c.item_id, c.href);
        }
      });
      const fallbackMap = {
        incidents: "/operations/incidents",
        "hil-queue": "/operations/hil-queue",
        ontology: "/governance/ontology",
        audit: "/evidence/audit",
      };
      quickEl.querySelectorAll("[data-quick-panel]").forEach((a) => {
        const panel = a.getAttribute("data-quick-panel") || "";
        const target = byPanel[panel] || buildCrossUrl(panel, state.selectedNode !== "active-scope" ? state.selectedNode : "", fallbackMap[panel] || "/chat");
        a.setAttribute("href", target);
      });
    }

    function prefersReducedMotion() {
      try {
        if (document.documentElement.getAttribute("data-reduced-motion") === "true") return true;
        return Boolean(window.matchMedia && window.matchMedia("(prefers-reduced-motion: reduce)").matches);
      } catch (_e) {
        return false;
      }
    }

    function focusInspectorCitation(num) {
      const targetIdx = String(num || "").trim();
      if (!targetIdx) return;
      if (window.innerWidth <= 1280) {
        workspaceEl?.classList.add("right-open-mobile");
        workspaceEl?.classList.remove("left-open-mobile");
        syncMobileScrim();
        syncChatUrlState({ insp_open: "1" }, { push: false });
      } else {
        workspaceEl?.classList.remove("right-collapsed");
        document.getElementById("cdToggleRightBtn")?.setAttribute("aria-pressed", "true");
        syncChatUrlState({ insp_open: null }, { push: false });
      }
      activateInspectorTab("evidence", { push: false });
      const citeListEl = document.getElementById("inspCiteList");
      if (!citeListEl) return;
      let matchedBtn = null;
      citeListEl.querySelectorAll(".cd-insp-item-btn").forEach((btn) => {
        const isMatch = btn.getAttribute("data-cite-index") === targetIdx;
        btn.classList.remove("is-highlighted");
        if (isMatch) {
          void btn.offsetWidth;
          btn.classList.add("is-highlighted");
          matchedBtn = btn;
        }
      });
      syncCitedChipHighlight(targetIdx);
      if (matchedBtn) {
        matchedBtn.scrollIntoView({ block: "nearest", behavior: prefersReducedMotion() ? "auto" : "smooth" });
        if (!prefersReducedMotion() && window.fdaiV4Shimmer && typeof window.fdaiV4Shimmer.border === "function") {
          window.fdaiV4Shimmer.border(matchedBtn);
        }
        matchedBtn.focus({ preventScroll: true });
      }
    }

    function fetchJsonDedup(url, opts) {
      const o = opts || {};
      if (!o.signal && window.fdaiV4Live && typeof window.fdaiV4Live.fetchJsonSafe === "function") {
        return window.fdaiV4Live.fetchJsonSafe(url, { force: Boolean(o.force) }).catch(() => null);
      }
      return fetch(url, { headers: { Accept: "application/json" }, signal: o.signal })
        .then((r) => (r.ok ? r.json() : null));
    }

    function scheduleScrollToBottom(force) {
      if (!transcriptEl) return;
      if (!force && !state.autoScrollPinned) return;
      if (state.scrollRafId) return;
      state.scrollRafId = requestAnimationFrame(() => {
        state.scrollRafId = 0;
        if (!transcriptEl) return;
        if (force || state.autoScrollPinned) {
          transcriptEl.scrollTop = transcriptEl.scrollHeight;
        }
      });
    }

    function syncScrollPinnedState() {
      if (!transcriptEl) return;
      const distFromBottom = transcriptEl.scrollHeight - transcriptEl.scrollTop - transcriptEl.clientHeight;
      const pinned = distFromBottom < 96;
      state.autoScrollPinned = pinned;
      if (scrollBottomBtnEl) {
        const hasTurns = Boolean(turnsContainerEl && turnsContainerEl.childElementCount > 0);
        scrollBottomBtnEl.hidden = pinned || !hasTurns;
      }
    }

    transcriptEl?.addEventListener("scroll", syncScrollPinnedState, { passive: true });
    scrollBottomBtnEl?.addEventListener("click", () => {
      state.autoScrollPinned = true;
      if (scrollBottomBtnEl) scrollBottomBtnEl.hidden = true;
      scheduleScrollToBottom(true);
    });

    function scheduleInspectorEvidenceRender(evidence, trajectory) {
      state.pendingInspectorPayload = { evidence, trajectory };
      if (state.inspectorRafId) return;
      state.inspectorRafId = requestAnimationFrame(() => {
        state.inspectorRafId = 0;
        const pending = state.pendingInspectorPayload;
        state.pendingInspectorPayload = null;
        if (pending) renderInspectorEvidence(pending.evidence, pending.trajectory);
      });
    }

    function renderInspectorEvidence(evidence, trajectory) {
      const badgeEl = document.getElementById("inspTrajBadge");
      const summaryEl = document.getElementById("inspTrajSummary");
      const citeCountEl = document.getElementById("inspCiteCount");
      const citeListEl = document.getElementById("inspCiteList");

      const steps = Array.isArray(trajectory)
        ? trajectory
        : Array.isArray(trajectory?.phases)
        ? trajectory.phases
        : [];
      renderInspectorTrajTimeline(steps);
      if (steps.length) {
        const hasQueryField = steps.some((p) => Array.isArray(p.queries));
        const sqlCount = steps.reduce((acc, p) => acc + (Array.isArray(p.queries) ? p.queries.length : 0), 0);
        const promptStep = steps.find((p) => p.prompt && typeof p.prompt === "object");
        const measuredDurations = steps.filter((p) => p && p.duration_ms != null && Number.isFinite(Number(p.duration_ms)));
        const stepSumMs = measuredDurations.length
          ? measuredDurations.reduce((acc, p) => acc + Number(p.duration_ms), 0)
          : null;
        const reportedElapsedMs = evidence && evidence.elapsed_ms != null && Number.isFinite(Number(evidence.elapsed_ms))
          ? Number(evidence.elapsed_ms)
          : null;
        const totalMs =
          stepSumMs != null && reportedElapsedMs != null
            ? Math.max(stepSumMs, reportedElapsedMs)
            : reportedElapsedMs != null
            ? reportedElapsedMs
            : stepSumMs;
        if (badgeEl) {
          badgeEl.textContent = chatIsEn()
            ? steps.length + " steps · " + (totalMs != null ? formatDurationHuman(totalMs) : "Latency not measured")
            : steps.length + "단계 · " + (totalMs != null ? formatDurationHuman(totalMs) : "지연 미측정");
        }
        if (summaryEl) {
          const loc = chatNumberLocale();
          const rawTokens = Number(promptStep?.prompt?.estimated_tokens);
          if (chatIsEn()) {
            const queryTxt = hasQueryField && sqlCount > 0
              ? "Verified " + sqlCount + " live ledger lookup" + (sqlCount === 1 ? "" : "s") + " (IQL · Ledger)"
              : "Verified " + steps.length + " live check step" + (steps.length === 1 ? "" : "s");
            const tokTxt = Number.isFinite(rawTokens) && rawTokens > 0
              ? " · ~" + rawTokens.toLocaleString(loc) + " input tokens"
              : "";
            summaryEl.textContent = queryTxt + tokTxt + ". Expand the run record bar above the answer to inspect IQL queries and steps.";
          } else {
            const queryTxt = hasQueryField && sqlCount > 0 ? "실측 원장 조회 " + sqlCount + "건 (IQL · 원장)" : "실측 확인 단계 " + steps.length + "건";
            const tokTxt = Number.isFinite(rawTokens) && rawTokens > 0
              ? " · 입력 분량 약 " + rawTokens.toLocaleString(loc) + "토큰"
              : "";
            summaryEl.textContent =
              queryTxt +
              tokTxt +
              "을 확인했습니다. 답변 위 실행 기록 바를 펼치면 IQL 조회문과 단계별 처리 과정을 바로 볼 수 있습니다.";
          }
        }
      }

      const rawCites = Array.isArray(evidence?.citations) ? evidence.citations : [];
      const cites = rawCites
        .map((c, idx) => ({ c, idx, order: Number.isFinite(Number(c?.id)) ? Number(c.id) : idx + 1 }))
        .sort((a, b) => a.order - b.order || a.idx - b.idx)
        .map((x) => x.c);
      const nextCiteSig = JSON.stringify(cites.map((c, idx) => [c.id ?? idx + 1, c.title || c.label || "", c.panel_id || "", c.item_id || ""]));
      if (nextCiteSig === state.citesSignature && citeListEl && citeListEl.childElementCount > 0) {
        return;
      }
      state.citesSignature = nextCiteSig;
      if (citeCountEl) citeCountEl.textContent = cites.length > 0 ? cites.length + "건" : steps.length ? "인용 없음" : "미측정";
      if (citeListEl) {
        const frag = document.createDocumentFragment();
        if (!cites.length) {
          const emptyMsg = steps.length
            ? "이 답변은 별도 출처 인용 없이 조회 경계 안내로 생성되었습니다."
            : "아직 수집된 참고 출처가 없습니다. 질문을 보내면 확인 자료가 번호순으로 표시됩니다.";
          frag.appendChild(el("div", "cs-empty-state cd-empty-compact is-left", emptyMsg));
        } else {
          cites.forEach((c, idx) => {
            const citeNum = String(c.id != null ? c.id : idx + 1);
            const btn = el("button", "cd-insp-item-btn");
            btn.type = "button";
            btn.setAttribute("data-cite-index", citeNum);
            const citeTitle = compactCitationTitle(c.title || c.label || "참고 자료");
            const badgeInfo = classifyCitationBadge(c);
            const citeDetail = c.detail || c.meta || "";
            btn.setAttribute("data-ut-title", "[" + citeNum + "] " + badgeInfo.text);
            btn.setAttribute("data-ut-body", citeDetail || citeTitle);
            const top = el("div", "cd-insp-item-top");
            top.appendChild(el("span", "", "[" + citeNum + "] " + citeTitle));
            top.appendChild(el("span", "cd-insp-tag", badgeInfo.symbol + " " + badgeInfo.text));
            btn.appendChild(top);
            if (citeDetail) btn.appendChild(el("div", "cd-insp-item-sub", citeDetail));
            const href = buildCrossUrl(c.panel_id, c.item_id, c.href);
            btn.addEventListener("click", () => {
              citeListEl.querySelectorAll(".cd-insp-item-btn").forEach((b) => b.classList.toggle("is-highlighted", b === btn));
              syncCitedChipHighlight(citeNum);
              openDetailDrawer({
                title: citeTitle,
                meta: badgeInfo.symbol + " " + badgeInfo.text,
                summary: citeDetail || "실측 운영 원장에서 확인한 참고 자료입니다.",
                kv: [
                  ["출처 분류", badgeInfo.text],
                  ["이동 대상", href],
                ],
                techDetails: c,
                actionHref: href,
                actionLabel: "해당 도메인에서 열기 →",
              });
            });
            frag.appendChild(btn);
          });
        }
        citeListEl.replaceChildren(frag);
      }
      syncQuickCrossLinks(cites);

      const proposal = evidence?.proposal_draft || evidence?.proposal || null;
      if (inspProposalSlotEl) {
        if (proposal && typeof proposal === "object") {
          if (inspProposalRiskEl) inspProposalRiskEl.textContent = proposal.badge || proposal.risk_class || "승인 검토";
          if (inspProposalSummaryEl) {
            inspProposalSummaryEl.textContent =
              proposal.read_only_notice ||
              proposal.description ||
              "AI 채팅에서는 직접 변경하지 않으며, 7대 안전장치 확인 후 승인 대기열에서 승인해야 실행됩니다.";
          }
          if (inspProposalLinkEl) {
            const pHref = buildCrossUrl(
              proposal.panel_id || "hil-queue",
              proposal.item_id || proposal.id || "",
              proposal.href || proposal.primary_href || "/operations/hil-queue",
            );
            inspProposalLinkEl.setAttribute("href", pHref);
          }
          inspProposalSlotEl.hidden = false;
        } else {
          inspProposalSlotEl.hidden = true;
        }
      }
    }

