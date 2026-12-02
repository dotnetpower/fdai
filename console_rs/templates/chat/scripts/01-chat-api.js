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
        .replace(/\b(Basic\s+)[A-Za-z0-9+/=]{8,}/gi, "$1[REDACTED]")
        .replace(/\bDefaultEndpointsProtocol=https?;[^\s"']*AccountKey=[^;\s"']+/gi, "DefaultEndpointsProtocol=https;AccountKey=[REDACTED]")
        .replace(/\beyJ[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{8,}\b/g, "[REDACTED]")
        .replace(/\b(?:postgres(?:ql)?|mysql|mongodb(?:\+srv)?|rediss?|amqps?):\/\/([^:\s/@]+):([^@\s/]+)@/gi, "$1:[REDACTED]@")
        .replace(/\b(?:ghp_|gho_|ghu_|ghs_|github_pat_|glpat-|sk-|xox[baprs]-|AIza)[A-Za-z0-9_-]{12,}\b/g, "[REDACTED]")
        .replace(/\bAKIA[0-9A-Z]{16}\b/g, "[REDACTED]")
        .replace(/([?&;\s]|^)(AccountKey|SharedAccessKey|password|passwd|api_key|apikey|client_secret|access_token|refresh_token|token|secret|sig)=([^;\s&"']+)/gi, "$1$2=[REDACTED]")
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

    function formatChatNum(raw) {
      const n = Number(raw);
      if (!Number.isFinite(n)) return String(raw ?? "");
      if (typeof window.fdaiFormatNumber === "function") {
        try {
          const out = window.fdaiFormatNumber(n);
          if (typeof out === "string" && out.trim()) return out;
        } catch (_e) {
          window.__fdaiReportDiag?.("chat", _e);
        }
      }
      return n.toLocaleString(chatNumberLocale());
    }

    function getActiveTimezoneName() {
      try {
        if (window.fdaiTimezone && typeof window.fdaiTimezone.get === "function") {
          const tz = String(window.fdaiTimezone.get() || "").toUpperCase();
          if (tz === "UTC") return "UTC";
        }
      } catch (_e) {
        window.__fdaiReportDiag?.("chat", _e);
      }
      return "KST";
    }

    function formatKstTime(iso) {
      if (!iso) return chatT("미측정", "Not measured");
      if (window.fdaiTimezone && typeof window.fdaiTimezone.format === "function") {
        try {
          const tzFormatted = window.fdaiTimezone.format(iso);
          if (typeof tzFormatted === "string" && tzFormatted.trim()) return tzFormatted;
        } catch (_e) {
          window.__fdaiReportDiag?.("chat", _e);
        }
      }
      const d = new Date(iso);
      if (Number.isNaN(d.getTime())) return String(iso);
      const activeTz = getActiveTimezoneName();
      if (activeTz !== "UTC" && window.fdaiV4Humanize && typeof window.fdaiV4Humanize.timestamp === "function") {
        return window.fdaiV4Humanize.timestamp(iso);
      }
      const loc = chatNumberLocale();
      try {
        return new Intl.DateTimeFormat(loc, {
          timeZone: activeTz === "UTC" ? "UTC" : "Asia/Seoul",
          month: "2-digit",
          day: "2-digit",
          hour: "2-digit",
          minute: "2-digit",
          hour12: false,
        }).format(d) + (activeTz === "UTC" ? " UTC" : "");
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
    const VALID_FILTERS = new Set(["all", "user", "starred", "recent24h", "incidents", "governance"]);
    const VALID_MODES = new Set(["operator", "discussion"]);
    const VALID_TIERS = new Set(["auto", "t1", "t2"]);

    function syncChatUrlState(patch, opts) {
      if (!patch || typeof patch !== "object") return;
      const usePush = Boolean(opts && opts.push);
      try {
        if (window.FdaiUrlState && typeof window.FdaiUrlState.set === "function") {
          window.FdaiUrlState.set(patch, { push: usePush });
          return;
        }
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
      } catch (_e) {
        window.__fdaiReportDiag?.("chat", _e);
      }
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
      lastSubmittedPrompt: "",
      lastSubmittedAttachments: [],
      promptHistory: [],
      promptHistoryIdx: -1,
      promptHistoryDraft: "",
      imeComposing: false,
      streaming: false,
      abortController: null,
      sessionTurnsAbort: null,
      sessionsListAbort: null,
      inspectorRafId: 0,
      scrollRafId: 0,
      autoGrowRafId: 0,
      lastAutoGrowHeight: 28,
      autoScrollPinned: true,
      sessionScrollTopMap: new Map(),
      activeIntervals: new Set(),
      activeLiveTimer: null,
      draftStorageBytes: 0,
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
    const inspCopySessionIdBtnEl = document.getElementById("inspCopySessionIdBtn");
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
            await navigator.clipboard.writeText(redactSecretsClient(md));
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

    function sanitizeRawVerificationText(raw) {
      const s = String(raw || "");
      if (!s) return s;
      const isEn = chatIsEn();
      return s
        .replace(/\bV-CLAIM\b/gi, isEn ? "Evidence check" : "근거 대조")
        .replace(/\bv_claim_guard\b/gi, isEn ? "evidence check guard" : "근거 대조 가드")
        .replace(/\bv_claim_retried_passed\b/gi, isEn ? "verified after re-check" : "재확인 보완 통과")
        .replace(/\bv_claim_passed\b/gi, isEn ? "evidence verified" : "근거 대조 통과")
        .replace(/\bfail_closed_verified_evidence\b/gi, isEn ? "confirmed summary applied" : "확인된 자료 요약 적용");
    }

    function extractTurnMarkdown(turnEl) {
      if (!turnEl) return "";
      const prose = turnEl.querySelector(".agent-prose");
      if (!prose) return "";
      if (prose.dataset && prose.dataset.rawMarkdown) return prose.dataset.rawMarkdown;
      const lines = [];
      prose.childNodes.forEach((node) => {
        if (node.nodeType === 3) {
          const t = String(node.textContent || "").trim();
          if (t) lines.push(t);
          return;
        }
        if (!(node instanceof Element)) return;
        const tag = node.tagName.toLowerCase();
        if (tag === "h1" || tag === "h2" || tag === "h3" || tag === "h4") {
          const lvl = "#".repeat(Number(tag.slice(1)) || 2);
          lines.push(lvl + " " + String(node.textContent || "").trim());
        } else if (tag === "pre") {
          lines.push("```\n" + String(node.textContent || "").trim() + "\n```");
        } else if (tag === "ul" || tag === "ol") {
          Array.from(node.querySelectorAll(":scope > li")).forEach((li, i) => {
            lines.push((tag === "ol" ? (i + 1) + ". " : "- ") + String(li.textContent || "").trim());
          });
        } else if (tag === "table") {
          const rows = Array.from(node.querySelectorAll("tr"));
          rows.forEach((tr, rIdx) => {
            const cells = Array.from(tr.children).map((c) => String(c.textContent || "").replace(/\s+/g, " ").trim());
            lines.push("| " + cells.join(" | ") + " |");
            if (rIdx === 0) lines.push("| " + cells.map(() => "---").join(" | ") + " |");
          });
        } else {
          const txt = String(node.textContent || "").trim();
          if (txt) lines.push(txt);
        }
      });
      return lines.join("\n\n").trim() || String(prose.textContent || "").trim();
    }

    function enhanceAnalysisAndTraceUi(container) {
      if (!container) return;
      // C100-083: Guard main verification UI against raw internal tokens (preserve inside <details class="ed-verify-tech">)
      container
        .querySelectorAll(".ed-session-insight-title, .ed-verify-label, .ed-verify-sub, .ed-rr-step-sum")
        .forEach((node) => {
          if (node.closest("details.ed-verify-tech")) return;
          const orig = node.textContent || "";
          const cleaned = sanitizeRawVerificationText(orig);
          if (cleaned !== orig) node.textContent = cleaned;
        });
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
        const bar = footEl.querySelector(".chat-action-bar, .sse-turn-actions, .ed-actions")
          || (footEl.firstElementChild && footEl.firstElementChild.querySelector("button") ? footEl.firstElementChild : null);
        if (!bar) return;
        const turnEl = footEl.closest(".chat-turn-agent");
        // C100-082: Source count summary pill
        const citeCount = turnEl ? turnEl.querySelectorAll("[data-cite-item]").length : 0;
        let citePill = bar.querySelector(".cd-cite-count-pill");
        const citeLabel = citeCount > 0
          ? chatT("출처 " + citeCount + "건", citeCount + (citeCount === 1 ? " source" : " sources"))
          : chatT("참고 자료 확인", "Checked scope");
        if (!citePill) {
          citePill = el("span", "cd-cite-count-pill", citeLabel);
          citePill.setAttribute("data-cite-summary-pill", "1");
          bar.insertBefore(citePill, bar.firstChild);
        } else if (citePill.textContent !== citeLabel) {
          citePill.textContent = citeLabel;
        }
        // W8-093: Ensure verification/source badges never expose raw technical tokens
        footEl.querySelectorAll(".ed-verify-badge, .chat-verify-badge, .ed-cite-pill, .cd-cite-count-pill, [data-verify-status]").forEach((badge) => {
          if (badge.childElementCount === 0 && badge.textContent) {
            const cleanTxt = sanitizeRawVerificationText(badge.textContent);
            if (cleanTxt !== badge.textContent) badge.textContent = cleanTxt;
          }
        });
        // W8-096: Enhance code block copy button check feedback
        turnEl.querySelectorAll(".cs-code-copy").forEach((codeBtn) => {
          if (codeBtn.dataset.cdCopyEnhanced === "1") return;
          codeBtn.dataset.cdCopyEnhanced = "1";
          codeBtn.addEventListener("click", () => {
            const orig = codeBtn.dataset.cdOrigLabel || codeBtn.textContent || chatT("복사", "Copy");
            codeBtn.dataset.cdOrigLabel = orig;
            codeBtn.classList.add("is-copied");
            codeBtn.textContent = chatT("✓ 복사됨", "✓ Copied");
            window.fdaiAnnounce?.(chatT("코드를 클립보드에 복사했습니다.", "Code copied to clipboard."));
            window.setTimeout(() => {
              codeBtn.classList.remove("is-copied");
              codeBtn.textContent = orig;
            }, 1600);
          });
        });
        // C100-082 & W8-096: One-click Markdown copy button with check feedback
        if (bar.dataset.cdMdCopyBtn !== "1") {
          bar.dataset.cdMdCopyBtn = "1";
          const mdBtn = el("button", "cd-md-copy-btn", chatT("마크다운 복사", "Copy MD"));
          mdBtn.type = "button";
          mdBtn.setAttribute("data-ut-title", chatT("마크다운 원문 복사", "Copy Markdown"));
          mdBtn.setAttribute("data-ut-body", chatT("이 에이전트 답변을 마크다운 형식으로 클립보드에 복사합니다.", "Copy this agent reply as Markdown."));
          mdBtn.addEventListener("click", async () => {
            const md = extractTurnMarkdown(turnEl);
            if (!md) return;
            try {
              if (navigator.clipboard && typeof navigator.clipboard.writeText === "function") {
                await navigator.clipboard.writeText(redactSecretsClient(md));
                mdBtn.classList.add("is-copied");
                mdBtn.textContent = chatT("✓ 복사됨", "✓ Copied");
                window.fdaiAnnounce?.(chatT("답변 마크다운을 클립보드에 복사했습니다.", "Reply Markdown copied to clipboard."));
                window.setTimeout(() => {
                  mdBtn.classList.remove("is-copied");
                  mdBtn.textContent = chatT("마크다운 복사", "Copy MD");
                }, 1600);
              }
            } catch (_e) {
              window.__fdaiReportDiag?.("chat", _e);
              showMicroToast(chatT("클립보드에 복사하지 못했습니다", "Could not copy to clipboard"));
            }
          });
          bar.appendChild(mdBtn);
        }
        // C100-082: Ensure collapsible <details class="ed-verify-tech"> wraps technical rows consistently
        const techPop = footEl.querySelector(".chat-tech-popover");
        if (techPop && !techPop.querySelector("details.ed-verify-tech")) {
          const list = techPop.querySelector(".drawer-tech-list");
          if (list) {
            const det = el("details", "ed-verify-tech");
            const sum = el("summary", "ed-eyebrow", chatT("검증 · 실행 기술 상세", "Verification & runtime tech details"));
            det.append(sum, list);
            techPop.replaceChildren(det);
          }
        }
        // W5-078: One-click "Save to Scratchpad" (`fdaiScratchpad.appendSnapshot`) button
        if (bar.dataset.cdScratchBtn !== "1") {
          bar.dataset.cdScratchBtn = "1";
          const spBtn = el("button", "cd-scratchpad-btn", chatT("메모장에 저장", "Save to scratchpad"));
          spBtn.type = "button";
          spBtn.setAttribute("data-ut-title", chatT("메모장에 저장", "Save to scratchpad"));
          spBtn.setAttribute("data-ut-body", chatT("이 에이전트 답변 요약을 운영 메모장 스냅샷으로 저장합니다.", "Append this agent reply snapshot to the operational scratchpad."));
          spBtn.addEventListener("click", () => {
            const md = redactSecretsClient(extractTurnMarkdown(turnEl));
            if (!md) return;
            const snap = {
              domain: "chat",
              sessionId: state.activeSessionId || "active",
              title: String(stageTitleEl?.textContent || chatT("운영 대화", "Operations chat")).trim(),
              content: md.slice(0, 4000),
              savedAt: new Date().toISOString(),
            };
            try {
              if (window.fdaiScratchpad && typeof window.fdaiScratchpad.appendSnapshot === "function") {
                window.fdaiScratchpad.appendSnapshot(snap);
              } else {
                const key = "fdai-scratchpad-v1";
                const prev = JSON.parse(window.localStorage.getItem(key) || "[]");
                const next = Array.isArray(prev) ? [snap, ...prev].slice(0, 50) : [snap];
                window.localStorage.setItem(key, JSON.stringify(next));
              }
              recordChatActivity("save_scratchpad", snap.title);
              spBtn.textContent = chatT("메모장 저장됨", "Saved");
              showMicroToast(chatT("에이전트 답변을 메모장에 저장했습니다", "Saved agent reply to scratchpad"));
              window.setTimeout(() => { spBtn.textContent = chatT("메모장에 저장", "Save to scratchpad"); }, 1400);
            } catch (_e) {
              window.__fdaiReportDiag?.("chat", _e);
              showMicroToast(chatT("메모장에 저장하지 못했습니다", "Could not save to scratchpad"));
            }
          });
          bar.appendChild(spBtn);
        }
        // W7-077: One-click "Add to Checklist" (`window.fdaiRunbookChecklist?.add(...)`) button
        if (bar.dataset.cdChecklistBtn !== "1") {
          bar.dataset.cdChecklistBtn = "1";
          const clBtn = el("button", "cd-checklist-btn", chatT("체크리스트 추가", "Add to checklist"));
          clBtn.type = "button";
          clBtn.setAttribute("data-ut-title", chatT("운영 체크리스트 추가", "Add to runbook checklist"));
          clBtn.setAttribute("data-ut-body", chatT("이 에이전트 응답의 핵심 조치 항목을 운영 체크리스트에 추가합니다.", "Add key remediation guidance from this reply to the runbook checklist."));
          clBtn.addEventListener("click", () => {
            const md = extractTurnMarkdown(turnEl);
            const heading = String(stageTitleEl?.textContent || chatT("채팅 응답 점검", "Chat response check")).trim();
            if (addRunbookChecklistItem(heading, md)) {
              clBtn.textContent = chatT("체크리스트 추가됨", "Added");
              showMicroToast(chatT("운영 체크리스트에 항목을 추가했습니다", "Added item to runbook checklist"));
              window.setTimeout(() => { clBtn.textContent = chatT("체크리스트 추가", "Add to checklist"); }, 1400);
            } else {
              showMicroToast(chatT("체크리스트에 추가하지 못했습니다", "Could not add to checklist"));
            }
          });
          bar.appendChild(clBtn);
        }
        if (bar.dataset.cdTraceBtn !== "1") {
          bar.dataset.cdTraceBtn = "1";
          const btn = el("button", "cd-trace-export-btn", "추적 JSON");
          btn.type = "button";
          btn.setAttribute("data-ut-title", "추적 영수증 다운로드");
          btn.setAttribute("data-ut-body", "이 턴의 IQL·SQL 쿼리와 출처 영수증을 JSON으로 내려받습니다.");
          btn.addEventListener("click", downloadChatTraceReceipt);
          bar.appendChild(btn);
        }
      });
      // W2-078: Collapsible citation list toggle + safe JSON copy (`fdaiCopyJson`)
      container.querySelectorAll(".ed-src").forEach((srcEl) => {
        if (srcEl.dataset.cdCiteTools === "1") return;
        const head = srcEl.querySelector(".ed-src-head");
        const list = srcEl.querySelector(".ed-src-list");
        if (!head || !list) return;
        srcEl.dataset.cdCiteTools = "1";
        const tools = el("span", "cd-cite-head-tools");
        const toggleBtn = el("button", "cd-cite-toggle-btn", chatT("출처 접기", "Collapse"));
        toggleBtn.type = "button";
        toggleBtn.setAttribute("aria-expanded", "true");
        toggleBtn.addEventListener("click", () => {
          const nextHidden = !list.hidden;
          list.hidden = nextHidden;
          toggleBtn.setAttribute("aria-expanded", String(!nextHidden));
          toggleBtn.textContent = nextHidden ? chatT("출처 펼치기", "Expand") : chatT("출처 접기", "Collapse");
        });
        const copyJsonBtn = el("button", "cd-cite-json-btn", chatT("JSON 복사", "Copy JSON"));
        copyJsonBtn.type = "button";
        copyJsonBtn.setAttribute("data-ut-title", chatT("근거 JSON 복사", "Copy evidence JSON"));
        copyJsonBtn.setAttribute("data-ut-body", chatT("이 답변의 참고 출처 목록을 민감 정보 마스킹 후 JSON으로 복사합니다.", "Copy masked citation metadata as JSON."));
        copyJsonBtn.addEventListener("click", async () => {
          const rows = Array.from(list.querySelectorAll("[data-cite-item]")).map((row) => ({
            id: row.getAttribute("data-cite-item") || "",
            label: String(row.querySelector(".ed-src-label")?.textContent || "").trim(),
            ref: String(row.querySelector(".ed-src-ref")?.textContent || "").trim(),
          }));
          const safePayload = JSON.parse(redactSecretsClient(JSON.stringify({
            session_id: state.activeSessionId || "active",
            citations: rows.length ? rows : (state.lastEvidence?.citations || []),
          })));
          try {
            if (typeof window.fdaiCopyJson === "function") {
              await window.fdaiCopyJson(safePayload);
            } else if (navigator.clipboard && typeof navigator.clipboard.writeText === "function") {
              await navigator.clipboard.writeText(JSON.stringify(safePayload, null, 2));
            }
            copyJsonBtn.textContent = chatT("복사됨", "Copied");
            window.setTimeout(() => { copyJsonBtn.textContent = chatT("JSON 복사", "Copy JSON"); }, 1400);
          } catch (_e) {
            window.__fdaiReportDiag?.("chat", _e);
            showMicroToast(chatT("근거 JSON을 복사하지 못했습니다", "Could not copy evidence JSON"));
          }
        });
        tools.append(toggleBtn, copyJsonBtn);
        head.appendChild(tools);
      });
      // W7-085: Link Session Insight summary card to Runbook Checklist
      container.querySelectorAll(".ed-session-insight").forEach((insightEl) => {
        if (insightEl.dataset.cdInsightChecklist === "1") return;
        const body = insightEl.querySelector(".ed-session-insight-body");
        if (!body) return;
        insightEl.dataset.cdInsightChecklist = "1";
        const row = el("div", "cd-insight-checklist-row");
        const btn = el("button", "cd-insight-checklist-btn", chatT("세션 요약 체크리스트 등록", "Add summary to checklist"));
        btn.type = "button";
        btn.addEventListener("click", () => {
          const headTitle = String(insightEl.querySelector(".ed-session-insight-title")?.textContent || chatT("세션 요약", "Session Insight")).trim();
          const bullets = Array.from(insightEl.querySelectorAll(".ed-insight-list li")).map((li) => String(li.textContent || "").trim()).filter(Boolean);
          const detail = bullets.length ? bullets.join(" · ") : headTitle;
          if (addRunbookChecklistItem(chatT("[세션 요약] ", "[Session Insight] ") + headTitle, detail)) {
            btn.textContent = chatT("체크리스트 등록됨", "Added to checklist");
            showMicroToast(chatT("세션 요약을 운영 체크리스트에 등록했습니다", "Added session summary to runbook checklist"));
            window.setTimeout(() => { btn.textContent = chatT("세션 요약 체크리스트 등록", "Add summary to checklist"); }, 1400);
          } else {
            showMicroToast(chatT("체크리스트에 등록하지 못했습니다", "Could not add summary to checklist"));
          }
        });
        row.appendChild(btn);
        body.appendChild(row);
      });
    }

    function trackChatInterval(id) {
      if (id !== null && id !== undefined) state.activeIntervals.add(id);
      return id;
    }

    function untrackChatInterval(id) {
      if (id === null || id === undefined) return;
      try {
        window.clearInterval(id);
      } catch (_e) {
        window.__fdaiReportDiag?.("chat", _e);
      }
      state.activeIntervals.delete(id);
    }

    function addRunbookChecklistItem(title, detail) {
      const cleanTitle = redactSecretsClient(String(title || "")).trim().slice(0, 140);
      const cleanDetail = redactSecretsClient(String(detail || "")).trim().slice(0, 800);
      if (!cleanTitle) return false;
      const item = {
        domain: "chat",
        sessionId: state.activeSessionId || "active",
        title: cleanTitle,
        detail: cleanDetail,
        scope: state.selectedNode || "active-scope",
        createdAt: new Date().toISOString(),
      };
      try {
        if (window.fdaiRunbookChecklist && typeof window.fdaiRunbookChecklist.add === "function") {
          window.fdaiRunbookChecklist.add(item);
        } else {
          const key = "fdai-runbook-checklist-v1";
          const prev = JSON.parse(window.localStorage.getItem(key) || "[]");
          const next = Array.isArray(prev) ? [item, ...prev].slice(0, 50) : [item];
          window.localStorage.setItem(key, JSON.stringify(next));
        }
        recordChatActivity("add_checklist", cleanTitle);
        return true;
      } catch (_e) {
        window.__fdaiReportDiag?.("chat", _e);
        return false;
      }
    }

    function recordChatActivity(action, detail) {
      try {
        if (typeof window.fdaiPushActivity === "function") {
          window.fdaiPushActivity({
            domain: "chat",
            action: String(action || "chat_action"),
            detail: String(detail || "").slice(0, 140),
            sessionId: state.activeSessionId || "active",
            ts: new Date().toISOString(),
          });
        }
      } catch (_e) {
        window.__fdaiReportDiag?.("chat", _e);
      }
    }

    function applySafeHighlightToNode(targetEl, rawText, query) {
      if (!targetEl) return;
      const text = String(rawText || "");
      const q = String(query || "").trim();
      if (!q) {
        targetEl.textContent = text;
        return;
      }
      if (typeof window.fdaiHighlightText === "function") {
        try {
          const out = window.fdaiHighlightText(text, q);
          if (out instanceof Node) {
            targetEl.replaceChildren(out);
            return;
          }
          if (targetEl.childNodes.length > 0 && out === undefined) {
            // Some implementations mutate targetEl when called as (targetEl, text, q)
            const out2 = window.fdaiHighlightText(targetEl, text, q);
            if (out2 instanceof Node) {
              targetEl.replaceChildren(out2);
              return;
            }
          }
        } catch (_e) {
          window.__fdaiReportDiag?.("chat", _e);
        }
      }
      const lower = text.toLowerCase();
      const qLower = q.toLowerCase();
      const frag = document.createDocumentFragment();
      let pos = 0;
      let idx = lower.indexOf(qLower, pos);
      while (idx >= 0) {
        if (idx > pos) frag.appendChild(document.createTextNode(text.slice(pos, idx)));
        const mark = document.createElement("mark");
        mark.className = "cd-search-hit";
        mark.textContent = text.slice(idx, idx + q.length);
        frag.appendChild(mark);
        pos = idx + q.length;
        idx = lower.indexOf(qLower, pos);
      }
      if (pos < text.length) frag.appendChild(document.createTextNode(text.slice(pos)));
      targetEl.replaceChildren(frag);
    }

    function exportConversationMarkdown() {
      if (!turnsContainerEl) return;
      const turnNodes = Array.from(turnsContainerEl.querySelectorAll(".chat-turn-user, .chat-turn-agent"));
      if (!turnNodes.length) {
        showMicroToast(chatT("내보낼 대화 기록이 아직 없습니다", "No conversation turns to export yet"));
        return;
      }
      const title = String(stageTitleEl?.textContent || chatT("운영 대화", "Operations chat")).trim();
      const scope = String(scopeLabelEl?.textContent || chatT("전체 관측 범위", "Full observation scope")).trim();
      const exportedAt = formatKstTime(new Date().toISOString());
      const sections = [
        "# " + title,
        "",
        "- Session: `" + (state.activeSessionId || "active") + "`",
        "- Scope: " + scope,
        "- Exported (KST): " + exportedAt,
        "- Boundary: Read-only (no execution authority)",
        "",
        "---",
      ];
      turnNodes.forEach((node) => {
        if (node.classList.contains("chat-turn-user")) {
          const q = String(node.querySelector(".chat-bubble-user")?.textContent || "").trim();
          if (q) {
            sections.push("", "## " + chatT("운영자", "Operator"), "", q);
          }
        } else if (node.classList.contains("chat-turn-agent")) {
          const md = extractTurnMarkdown(node);
          if (md) {
            sections.push("", "## Bragi", "", md);
          }
        }
      });
      const safeId = String(state.activeSessionId || "session").replace(/[^a-zA-Z0-9_-]/g, "_").slice(0, 48);
      const maskedMd = redactSecretsClient(sections.join("\n"));
      if (downloadTextFile("fdai-chat-" + safeId + ".md", maskedMd, "text/markdown;charset=utf-8")) {
        recordChatActivity("export_markdown", title);
        showMicroToast(chatT("대화를 마크다운(.md)으로 저장했습니다", "Exported conversation as Markdown (.md)"));
      }
    }

    async function copyConversationJson() {
      if (!turnsContainerEl) return;
      const turnNodes = Array.from(turnsContainerEl.querySelectorAll(".chat-turn-user, .chat-turn-agent"));
      if (!turnNodes.length) {
        showMicroToast(chatT("복사할 대화 기록이 아직 없습니다", "No conversation turns to copy yet"));
        return;
      }
      const messages = turnNodes.map((node, idx) => {
        if (node.classList.contains("chat-turn-user")) {
          return {
            index: idx,
            role: "user",
            content: String(node.querySelector(".chat-bubble-user")?.textContent || "").trim(),
          };
        }
        return {
          index: idx,
          role: "assistant",
          content: extractTurnMarkdown(node),
          citations_count: node.querySelectorAll("[data-cite-item]").length,
        };
      });
      const rawObj = {
        schema: "fdai.chat.thread_export.v1",
        exported_at: new Date().toISOString(),
        session_id: state.activeSessionId || "active",
        title: String(stageTitleEl?.textContent || "").trim(),
        selected_scope: state.selectedNode || "active-scope",
        read_only_boundary: true,
        messages,
        citations: Array.isArray(state.lastEvidence?.citations) ? state.lastEvidence.citations : [],
      };
      const maskedObj = JSON.parse(redactSecretsClient(JSON.stringify(rawObj)));
      try {
        if (typeof window.fdaiCopyJson === "function") {
          await window.fdaiCopyJson(maskedObj, chatT("대화 스레드", "Chat thread"));
        } else if (navigator.clipboard && typeof navigator.clipboard.writeText === "function") {
          await navigator.clipboard.writeText(JSON.stringify(maskedObj, null, 2));
        } else {
          throw new Error("Clipboard API unavailable");
        }
        recordChatActivity("copy_thread_json", rawObj.title || rawObj.session_id);
        showMicroToast(chatT("대화 스레드 JSON을 안전 복사했습니다", "Copied masked conversation thread JSON"));
      } catch (_e) {
        window.__fdaiReportDiag?.("chat", _e);
        showMicroToast(chatT("대화 JSON을 복사하지 못했습니다", "Could not copy conversation JSON"));
      }
    }

    function exportConversationJsonl() {
      if (!turnsContainerEl) return;
      const turnNodes = Array.from(turnsContainerEl.querySelectorAll(".chat-turn-user, .chat-turn-agent"));
      if (!turnNodes.length) {
        showMicroToast(chatT("내보낼 대화 기록이 아직 없습니다", "No conversation turns to export yet"));
        return;
      }
      const rows = turnNodes.map((node, idx) => {
        const isUser = node.classList.contains("chat-turn-user");
        const content = isUser
          ? String(node.querySelector(".chat-bubble-user")?.textContent || "").trim()
          : extractTurnMarkdown(node);
        return JSON.parse(redactSecretsClient(JSON.stringify({
          schema: "fdai.chat.turn.v1",
          turn_index: idx,
          session_id: state.activeSessionId || "active",
          role: isUser ? "user" : "assistant",
          scope: state.selectedNode || "active-scope",
          content,
          citations_count: isUser ? 0 : node.querySelectorAll("[data-cite-item]").length,
          exported_at: new Date().toISOString(),
        })));
      });
      const safeId = String(state.activeSessionId || "session").replace(/[^a-zA-Z0-9_-]/g, "_").slice(0, 48);
      const filename = "fdai-chat-" + safeId + ".jsonl";
      try {
        if (typeof window.fdaiExportJsonl === "function") {
          window.fdaiExportJsonl(rows, filename);
        } else {
          const jsonl = rows.map((r) => JSON.stringify(r)).join("\n") + "\n";
          downloadTextFile(filename, jsonl, "application/x-ndjson;charset=utf-8");
        }
        recordChatActivity("export_jsonl", filename);
        showMicroToast(chatT("대화를 턴별 JSONL로 내보냈습니다", "Exported conversation turns as JSONL"));
      } catch (_e) {
        window.__fdaiReportDiag?.("chat", _e);
        showMicroToast(chatT("JSONL 내보내기에 실패했습니다", "Could not export JSONL"));
      }
    }

    function exportConversationExecutiveBrief() {
      if (!turnsContainerEl) return;
      const turnNodes = Array.from(turnsContainerEl.querySelectorAll(".chat-turn-user, .chat-turn-agent"));
      if (!turnNodes.length) {
        showMicroToast(chatT("내보낼 대화 기록이 아직 없습니다", "No conversation turns to export yet"));
        return;
      }
      const title = String(stageTitleEl?.textContent || chatT("운영 대화 요약", "Operations Chat Brief")).trim();
      const scope = String(scopeLabelEl?.textContent || chatT("전체 관측 범위", "Full observation scope")).trim();
      const items = turnNodes.map((node, idx) => {
        const isUser = node.classList.contains("chat-turn-user");
        const body = isUser
          ? String(node.querySelector(".chat-bubble-user")?.textContent || "").trim()
          : extractTurnMarkdown(node);
        return {
          heading: (isUser ? chatT("질문", "Question") : chatT("분석 요약", "Analysis")) + " #" + (idx + 1),
          body: redactSecretsClient(body),
        };
      });
      const safeId = String(state.activeSessionId || "session").replace(/[^a-zA-Z0-9_-]/g, "_").slice(0, 48);
      const briefPayload = {
        domain: "chat",
        title: redactSecretsClient(title),
        scope,
        sessionId: state.activeSessionId || "active",
        exportedAt: new Date().toISOString(),
        readOnlyBoundary: true,
        sections: items,
        citationsCount: Array.isArray(state.lastEvidence?.citations) ? state.lastEvidence.citations.length : 0,
      };
      try {
        if (typeof window.fdaiExportExecutiveBrief === "function") {
          window.fdaiExportExecutiveBrief(briefPayload);
        } else {
          const lines = [
            "# Executive Brief: " + briefPayload.title,
            "",
            "- Scope: " + scope,
            "- Session: `" + briefPayload.sessionId + "`",
            "- Citations: " + briefPayload.citationsCount,
            "- Authority: Read-only (no execution authority)",
            "",
          ];
          items.forEach((it) => {
            lines.push("## " + it.heading, "", it.body, "");
          });
          downloadTextFile("fdai-chat-brief-" + safeId + ".md", redactSecretsClient(lines.join("\n")), "text/markdown;charset=utf-8");
        }
        recordChatActivity("export_executive_brief", briefPayload.title);
        showMicroToast(chatT("Executive Brief 마크다운을 내보냈습니다", "Exported Executive Brief Markdown"));
      } catch (_e) {
        window.__fdaiReportDiag?.("chat", _e);
        showMicroToast(chatT("Executive Brief 내보내기에 실패했습니다", "Could not export Executive Brief"));
      }
    }

    const exportJsonlBtnEl = document.getElementById("cdExportJsonlBtn");
    exportJsonlBtnEl?.addEventListener("click", exportConversationJsonl);

    const exportBriefBtnEl = document.getElementById("cdExportBriefBtn");
    exportBriefBtnEl?.addEventListener("click", exportConversationExecutiveBrief);

    const copyThreadJsonBtnEl = document.getElementById("cdCopyThreadJsonBtn");
    copyThreadJsonBtnEl?.addEventListener("click", copyConversationJson);

    const exportMdBtnEl = document.getElementById("cdExportMdBtn");
    exportMdBtnEl?.addEventListener("click", exportConversationMarkdown);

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
        try { target.focus(); } catch (_e) { window.__fdaiReportDiag?.("chat", _e); }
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
      if (typeof window.fdaiFormatDurationMs === "function") {
        try {
          const formatted = window.fdaiFormatDurationMs(n);
          if (typeof formatted === "string" && formatted.trim()) return formatted;
        } catch (_e) {
          window.__fdaiReportDiag?.("chat", _e);
        }
      }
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
        head.appendChild(el("span", "cd-traj-step-dur", p?.duration_ms != null ? formatDurationHuman(p.duration_ms) : "-"));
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
      if (inspCopySessionIdBtnEl) {
        const cleanSid = sanitizeSessionPathId(state.activeSessionId);
        if (cleanSid) {
          inspCopySessionIdBtnEl.hidden = false;
          inspCopySessionIdBtnEl.setAttribute("data-copy-value", cleanSid);
          const shortSid = cleanSid.length > 12 ? cleanSid.slice(0, 10) + "…" : cleanSid;
          inspCopySessionIdBtnEl.textContent = "ID: " + shortSid;
          inspCopySessionIdBtnEl.title = chatT("세션 ID 복사: ", "Copy session ID: ") + cleanSid;
        } else {
          inspCopySessionIdBtnEl.hidden = true;
          inspCopySessionIdBtnEl.setAttribute("data-copy-value", "");
        }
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

    function abortActiveStreamSafely(reason) {
      if (state.abortController) {
        try {
          state.abortController.abort(reason || "aborted");
        } catch (_e) {
          /* ignore already-aborted controller */
        }
        state.abortController = null;
      }
      state.streaming = false;
    }

    if (typeof window !== "undefined" && typeof window.addEventListener === "function") {
      window.addEventListener("pagehide", () => {
        abortActiveStreamSafely("pagehide");
      });
    }

    function fetchJsonDedup(url, opts) {
      const o = opts || {};
      if (!o.signal && window.fdaiV4Live && typeof window.fdaiV4Live.fetchJsonSafe === "function") {
        return window.fdaiV4Live.fetchJsonSafe(url, { force: Boolean(o.force) }).catch(() => null);
      }
      const ownedCtrl = !o.signal && typeof AbortController === "function" ? new AbortController() : null;
      const timerId = ownedCtrl
        ? setTimeout(() => {
            try {
              ownedCtrl.abort("timeout");
            } catch (_e) {
              /* ignore */
            }
          }, Math.max(1000, Number(o.timeoutMs) || 15000))
        : 0;
      const signal = o.signal || (ownedCtrl ? ownedCtrl.signal : undefined);
      return fetch(url, { headers: { Accept: "application/json" }, signal })
        .then((r) => (r.ok ? r.json() : null))
        .finally(() => {
          if (timerId) clearTimeout(timerId);
        });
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

    function resetScrollBottomButton() {
      if (!scrollBottomBtnEl) return;
      scrollBottomBtnEl.classList.remove("has-new-reply");
      scrollBottomBtnEl.textContent = chatT("최신 답변으로 ↓", "Latest answer ↓");
    }

    function notifyNewReplyWhileScrolledUp() {
      if (!scrollBottomBtnEl || state.autoScrollPinned) return;
      const hasTurns = Boolean(turnsContainerEl && turnsContainerEl.childElementCount > 0);
      if (!hasTurns) return;
      scrollBottomBtnEl.classList.add("has-new-reply");
      scrollBottomBtnEl.textContent = chatT("새 답변 도착 · 최신 답변으로 ↓", "New reply · Jump to latest ↓");
      scrollBottomBtnEl.hidden = false;
    }

    function syncScrollPinnedState() {
      if (!transcriptEl) return;
      const distFromBottom = transcriptEl.scrollHeight - transcriptEl.scrollTop - transcriptEl.clientHeight;
      const pinned = distFromBottom < 96;
      const showScrollBtn = distFromBottom >= 160;
      state.autoScrollPinned = pinned;
      if (state.activeSessionId && turnsContainerEl && turnsContainerEl.childElementCount > 0) {
        if (pinned) state.sessionScrollTopMap.delete(state.activeSessionId);
        else state.sessionScrollTopMap.set(state.activeSessionId, transcriptEl.scrollTop);
      }
      if (scrollBottomBtnEl) {
        const hasTurns = Boolean(turnsContainerEl && turnsContainerEl.childElementCount > 0);
        if (pinned || !hasTurns) {
          resetScrollBottomButton();
          scrollBottomBtnEl.hidden = true;
        } else if (showScrollBtn || scrollBottomBtnEl.classList.contains("has-new-reply")) {
          scrollBottomBtnEl.hidden = false;
        }
      }
    }

    function restoreThreadScrollPosition(sessionId) {
      if (!transcriptEl) return;
      const savedTop = sessionId ? state.sessionScrollTopMap.get(sessionId) : undefined;
      if (typeof savedTop === "number" && Number.isFinite(savedTop) && savedTop > 0) {
        state.autoScrollPinned = false;
        requestAnimationFrame(() => {
          if (!transcriptEl) return;
          const maxScroll = Math.max(0, transcriptEl.scrollHeight - transcriptEl.clientHeight);
          transcriptEl.scrollTop = Math.min(savedTop, maxScroll);
          syncScrollPinnedState();
        });
        return;
      }
      state.autoScrollPinned = true;
      resetScrollBottomButton();
      if (scrollBottomBtnEl) scrollBottomBtnEl.hidden = true;
      scheduleScrollToBottom(true);
    }

    transcriptEl?.addEventListener("scroll", syncScrollPinnedState, { passive: true });
    scrollBottomBtnEl?.addEventListener("click", () => {
      state.autoScrollPinned = true;
      resetScrollBottomButton();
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
          let sumIn = 0;
          let sumOut = 0;
          let sumTot = 0;
          let hasActualTok = false;
          const usedModels = [];
          steps.forEach((s) => {
            if (!s || typeof s !== "object") return;
            const m = typeof s.model === "string" ? s.model.trim() : "";
            if (m && !/^(운영 AI 서비스|결정적 데이터 분석|안전 정책 가드|조회 전용 안전 안내|Bragi 로컬)/.test(m) && !usedModels.includes(m)) {
              usedModels.push(m);
            }
            const u = s.usage && typeof s.usage === "object" ? s.usage : null;
            if (u) {
              const iVal = Number(u.input_tokens ?? u.prompt_tokens);
              const oVal = Number(u.output_tokens ?? u.completion_tokens);
              const tVal = Number(u.total_tokens);
              if (Number.isFinite(iVal)) { sumIn += iVal; hasActualTok = true; }
              if (Number.isFinite(oVal)) { sumOut += oVal; hasActualTok = true; }
              if (Number.isFinite(tVal)) { sumTot += tVal; hasActualTok = true; }
              else if (Number.isFinite(iVal) || Number.isFinite(oVal)) { sumTot += (Number.isFinite(iVal) ? iVal : 0) + (Number.isFinite(oVal) ? oVal : 0); }
            }
          });
          const modelTxt = usedModels.length ? " · " + usedModels.join(", ") : "";
          if (chatIsEn()) {
            const queryTxt = hasQueryField && sqlCount > 0
              ? "Verified " + formatChatNum(sqlCount) + " live ledger lookup" + (sqlCount === 1 ? "" : "s") + " (IQL · Ledger)"
              : "Verified " + formatChatNum(steps.length) + " live check step" + (steps.length === 1 ? "" : "s");
            const tokTxt = hasActualTok
              ? " · " + formatChatNum(sumTot) + " tokens (in " + formatChatNum(sumIn) + " / out " + formatChatNum(sumOut) + ")"
              : "";
            summaryEl.textContent = queryTxt + modelTxt + tokTxt + ". Expand the run record bar to inspect IQL queries, models, and actual token usage.";
          } else {
            const queryTxt = hasQueryField && sqlCount > 0 ? "실측 원장 조회 " + formatChatNum(sqlCount) + "건 (IQL · 원장)" : "실측 확인 단계 " + formatChatNum(steps.length) + "건";
            const tokTxt = hasActualTok
              ? " · 실측 " + formatChatNum(sumTot) + "토큰(입력 " + formatChatNum(sumIn) + " · 출력 " + formatChatNum(sumOut) + ")"
              : "";
            summaryEl.textContent =
              queryTxt +
              modelTxt +
              tokTxt +
              "을 확인했습니다. 실행 기록 바를 펼치면 IQL 조회문, 단계별 모델, 실측 토큰을 확인할 수 있습니다.";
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

