(function () {
  "use strict";

  const ICONS = {
    chat: `<svg width="15" height="15" viewBox="0 0 20 20" fill="none" stroke="currentColor" stroke-width="1.7" aria-hidden="true"><path d="M4 5.5A2.5 2.5 0 016.5 3h7A2.5 2.5 0 0116 5.5v5A2.5 2.5 0 0113.5 13H9l-3.5 3v-3H6.5A2.5 2.5 0 014 10.5v-5z"/></svg>`,
    theme: `<svg width="15" height="15" viewBox="0 0 20 20" fill="none" stroke="currentColor" stroke-width="1.7" aria-hidden="true"><circle cx="10" cy="10" r="6"/><path d="M10 4v12a6 6 0 000-12z" fill="currentColor"/></svg>`,
    menu: `<svg width="15" height="15" viewBox="0 0 20 20" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" aria-hidden="true"><path d="M3 5h14M3 10h14M3 15h14"/></svg>`,
    pin: `<svg width="14" height="14" viewBox="0 0 20 20" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" aria-hidden="true"><path d="M7 3h6l-1 5 3 3H5l3-3-1-5zm3 8v6"/></svg>`,
    history: `<svg width="15" height="15" viewBox="0 0 20 20" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M3.5 10a6.5 6.5 0 101.8-4.5L3.5 7.2"/><path d="M3.5 3.8v3.4h3.4"/><path d="M10 6.8v3.4l2.3 1.4"/></svg>`,
    panelRight: `<svg width="15" height="15" viewBox="0 0 20 20" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><rect x="2.5" y="3.5" width="15" height="13" rx="2"/><path d="M12.5 3.5v13"/></svg>`,
    close: `<svg width="14" height="14" viewBox="0 0 14 14" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" aria-hidden="true"><path d="M3 3l8 8M11 3l-8 8"/></svg>`,
    expand: `<svg width="14" height="14" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" aria-hidden="true"><path d="M10 2h4v4M6 14H2v-4M14 2l-4.5 4.5M2 14l4.5-4.5"/></svg>`,
    dock: `<svg width="14" height="14" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" aria-hidden="true"><rect x="2" y="2.5" width="12" height="11" rx="1.5"/><path d="M9.5 2.5v11"/></svg>`,
    settings: `<svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><circle cx="12" cy="12" r="3"/><path d="M19.4 15a1.65 1.65 0 00.33 1.82l.06.06a2 2 0 11-2.83 2.83l-.06-.06a1.65 1.65 0 00-1.82-.33 1.65 1.65 0 00-1 1.51V21a2 2 0 11-4 0v-.09a1.65 1.65 0 00-1-1.51 1.65 1.65 0 00-1.82.33l-.06.06a2 2 0 11-2.83-2.83l.06-.06a1.65 1.65 0 00.33-1.82 1.65 1.65 0 00-1.51-1H3a2 2 0 110-4h.09a1.65 1.65 0 001.51-1 1.65 1.65 0 00-.33-1.82l-.06-.06a2 2 0 112.83-2.83l.06.06a1.65 1.65 0 001.82.33H9a1.65 1.65 0 001-1.51V3a2 2 0 114 0v.09a1.65 1.65 0 001 1.51 1.65 1.65 0 001.82-.33l.06-.06a2 2 0 112.83 2.83l-.06.06a1.65 1.65 0 00-.33 1.82V9c.26.6.85 1 1.51 1H21a2 2 0 110 4h-.09a1.65 1.65 0 00-1.51 1z"/></svg>`,
    labs: `<svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M9 3h6M10 3v5.5L4.8 18.2A2 2 0 006.5 21h11a2 2 0 001.7-2.8L14 8.5V3"/><path d="M7.5 15h9"/></svg>`,
    external: `<svg width="14" height="14" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M9.5 2.5h4v4M13.5 2.5L7 9M6.5 3.5H3.5a1 1 0 00-1 1v8a1 1 0 001 1h8a1 1 0 001-1v-3"/></svg>`,
    clip: `<svg width="14" height="14" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" aria-hidden="true"><path d="M13 7.5l-5.6 5.6a3 3 0 01-4.2-4.2l6.2-6.2a2 2 0 012.8 2.8L6 11.7a1 1 0 01-1.4-1.4l5.2-5.2"/></svg>`
  };

  const NAV_DOMAINS = [
    {
      id: "overview", label: "전체 현황", file: "/overview", icon: "M3 13h4v6H3zm6-5h4v11H9zm6-5h4v16h-4z",
      items: [
        { id: "dashboard", label: "대시보드" },
        { id: "dashboard-v2", label: "리소스 현황", sub: true },
        { id: "operating-outcomes", label: "운영 성과" },
        { id: "control-assurance", label: "안전 통제 현황", sub: true },
        { id: "verticals", label: "영역별 성과", sub: true },
        { id: "cost-governance", label: "비용 거버넌스" },
        { id: "llm-cost", label: "AI 모델 비용", sub: true }
      ]
    },
    {
      id: "operations", label: "운영", file: "/operations", icon: "M13 2L4 14h6l-1 8 9-12h-6z",
      items: [
        { id: "live", label: "실시간 모니터링" },
        { id: "incidents", label: "장애 대응" },
        { id: "hil-queue", label: "승인 요청" },
        { id: "code-security", label: "보안 · 취약점" },
        { id: "workflow-apps", label: "자동화 실행" },
        { id: "change-requests", label: "변경 관리" },
        { id: "alert-quality", label: "알림 · 탐지 품질" }
      ]
    },
    {
      id: "agents", label: "에이전트", file: "/agents", icon: "M12 4a4 4 0 110 8 4 4 0 010-8zm-7 15a7 7 0 0114 0",
      items: [
        { id: "agents", label: "에이전트 현황" },
        { id: "pantheon", label: "역할 · 담당 영역" },
        { id: "handover", label: "담당자 · 인수인계", sub: true },
        { id: "agent-activity", label: "에이전트 작업 이력" },
        { id: "skills", label: "에이전트 도구(스킬)" },
        { id: "capabilities", label: "지원 기능 목록", sub: true }
      ]
    },
    {
      id: "governance", label: "거버넌스", file: "/governance", icon: "M12 3l7 4v5c0 4.5-3 7.5-7 9-4-1.5-7-4.5-7-9V7l7-4z",
      items: [
        { id: "rules", label: "운영 규칙" },
        { id: "trust-routing", label: "자동 · AI 처리 비율", sub: true },
        { id: "ontology", label: "온톨로지" },
        { id: "scope", label: "관리 대상 범위", sub: true },
        { id: "architecture", label: "시스템 구성도", sub: true },
        { id: "blast-radius", label: "변경 영향 분석" },
        { id: "promotion-gates", label: "자동화 적용 심사", sub: true },
        { id: "change-policies", label: "변경 정책 · 표준 카탈로그", sub: true },
        { id: "workflow-builder", label: "자동화 편집기" },
        { id: "knowledge", label: "지식 관리" },
        { id: "github", label: "GitHub 연동", sub: true },
        { id: "gitlab", label: "GitLab 연동", sub: true },
        { id: "azure-devops", label: "Azure DevOps 연동", sub: true },
        { id: "documents", label: "운영 문서", sub: true }
      ]
    },
    {
      id: "evidence", label: "감사 · 이력", file: "/evidence", icon: "M5 4h14v16H5zm3 4h8m-8 4h8m-8 4h5",
      items: [
        { id: "audit", label: "감사 로그" },
        { id: "trace", label: "실행 추적" },
        { id: "rca", label: "원인 분석(RCA)", sub: true },
        { id: "browser-evidence", label: "웹 수집 기록", sub: true },
        { id: "conversation-search", label: "대화 이력 검색" },
        { id: "reports", label: "운영 보고서" }
      ]
    },
    {
      id: "settings_labs", label: "설정 · 실험실", file: "/settings", icon: "",
      items: [
        { id: "settings-general", label: "일반" },
        { id: "settings-environment", label: "실행 환경 · 수집기", sub: true },
        { id: "settings-provision", label: "배포 · 초기 설정" },
        { id: "settings-models", label: "AI 모델" },
        { id: "settings-runtime", label: "운영 정책", sub: true },
        { id: "settings-iam", label: "사용자 · 권한" },
        { id: "settings-integrations", label: "외부 연동" },
        { id: "settings-diagnostics", label: "시스템 상태 진단" },
        { id: "settings-memory", label: "저장된 운영 메모", sub: true },
        { id: "labs", label: "실험실 개요" },
        { id: "aks-commerce", label: "AKS 데모 환경", sub: true },
        { id: "assurance-twin", label: "사전 검증 시뮬레이션" },
        { id: "forecast-learning", label: "예측 모델 학습", sub: true },
        { id: "conversation-assurance", label: "대화 품질 점검", sub: true },
        { id: "context-selection-comparisons", label: "참조 정보 비교", sub: true },
        { id: "agent-gateway", label: "MCP · A2A 에이전트 연동", sub: true }
      ]
    }
  ];

  const STENCIL_CFG = (typeof window !== "undefined" && window.__FDAI_V4_STENCIL__) || null;
  const STENCIL_ACTIVE = Boolean(STENCIL_CFG && STENCIL_CFG.active);
  const STENCIL_ENABLED_SET = STENCIL_ACTIVE && Array.isArray(STENCIL_CFG.enabledPanels)
    ? new Set(STENCIL_CFG.enabledPanels)
    : null;
  function isStencilPanelEnabled(panelId) {
    if (!STENCIL_ACTIVE || !STENCIL_ENABLED_SET || !panelId) return true;
    return STENCIL_ENABLED_SET.has(panelId);
  }
  if (STENCIL_ACTIVE && STENCIL_ENABLED_SET) {
    for (let i = NAV_DOMAINS.length - 1; i >= 0; i -= 1) {
      NAV_DOMAINS[i].items = (NAV_DOMAINS[i].items || []).filter((it) => isStencilPanelEnabled(it.id));
      if (NAV_DOMAINS[i].items.length === 0) {
        NAV_DOMAINS.splice(i, 1);
      }
    }
  }

  const LAB_SUBPANELS = new Set([
    "aks-commerce",
    "assurance-twin",
    "forecast-learning",
    "conversation-assurance",
    "context-selection-comparisons",
    "agent-gateway"
  ]);

  const IS_STATIC_MOCK = /\.html$/i.test(location.pathname || "");
  const MOCK_DOMAIN_FILE = {
    overview: "mockup-overview.html",
    operations: "mockup-operations.html",
    agents: "mockup-agents.html",
    governance: "mockup-governance.html",
    evidence: "mockup-evidence.html",
    settings_labs: "mockup-settings-labs.html",
    chat: "mockup-chat.html"
  };

  const PANEL_NAV_PARENT_MAP = new Map([
    ["gpu", "live"],
    ["vulnerability-risk", "code-security"],
    ["configuration-baselines", "code-security"],
    ["processes", "workflow-apps"],
    ["scheduler-runs", "workflow-apps"],
    ["background-tasks", "workflow-apps"],
    ["change-calendar", "change-requests"],
    ["detection-readiness", "alert-quality"],
    ["automation-blueprints", "workflow-builder"],
    ["provision", "settings-provision"],
    ["onboarding", "settings-provision"],
    ["conversation-delivery", "settings-integrations"]
  ]);

  // <fdai-nav-child-panels>
  // Subtab-only panels stay discoverable: the explorer lists them as child links of their hub
  // and the command palette can search them. Labels mirror the hub tab's data-panel-title.
  const NAV_CHILD_PANELS = [
    { id: "gpu", parent: "live", label: "GPU 현황" },
    { id: "vulnerability-risk", parent: "code-security", label: "취약점 · 위험 예측" },
    { id: "configuration-baselines", parent: "code-security", label: "설정 기준선" },
    { id: "processes", parent: "workflow-apps", label: "실행 중인 작업" },
    { id: "scheduler-runs", parent: "workflow-apps", label: "정기 작업 이력" },
    { id: "background-tasks", parent: "workflow-apps", label: "백그라운드 작업" },
    { id: "change-calendar", parent: "change-requests", label: "변경 캘린더 · 프리즈" },
    { id: "detection-readiness", parent: "alert-quality", label: "탐지 커버리지" },
    { id: "automation-blueprints", parent: "workflow-builder", label: "자동화 템플릿" }
  ];
  function navChildPanelsFor(parentId, isEnabled) {
    if (!parentId) return [];
    const allow = typeof isEnabled === "function" ? isEnabled : () => true;
    return NAV_CHILD_PANELS.filter((c) => c.parent === parentId && allow(c.id) === true);
  }
  // Session-scoped disclosure state for the explorer's collapsed sub menus.
  const EXPLORER_SUB_STORAGE_KEY = "fdai_explorer_sub_expanded_v1";
  function parseExplorerSubExpanded(raw) {
    const out = {};
    if (typeof raw !== "string" || !raw) return out;
    try {
      const parsed = JSON.parse(raw);
      if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) return out;
      Object.keys(parsed).slice(0, 32).forEach((k) => {
        if (parsed[k] === true && /^[a-z0-9_-]{1,48}$/i.test(k)) out[k] = true;
      });
    } catch (_e) {
      return {};
    }
    return out;
  }
  // </fdai-nav-child-panels>

  const PANEL_DOMAIN_MAP = (() => {
    const map = new Map();
    NAV_DOMAINS.forEach((d) => {
      const domSlug = d.id === "settings_labs" ? "settings" : d.id;
      (d.items || []).forEach((it) => {
        if (it.id === "labs" || LAB_SUBPANELS.has(it.id)) {
          map.set(it.id, "labs");
        } else if (it.id.startsWith("settings-")) {
          map.set(it.id, "settings");
        } else {
          map.set(it.id, domSlug);
        }
      });
    });
    // Subtab-only panels (not duplicated in left explorer) keep canonical domain paths
    [
      "gpu",
      "vulnerability-risk",
      "configuration-baselines",
      "processes",
      "scheduler-runs",
      "background-tasks",
      "change-calendar",
      "detection-readiness"
    ].forEach((pid) => {
      if (!map.has(pid)) map.set(pid, "operations");
    });
    if (!map.has("automation-blueprints")) map.set("automation-blueprints", "governance");
    return map;
  })();

  function panelUrl(panelId) {
    if (IS_STATIC_MOCK) {
      if (!panelId) return "mockup-overview.html#tab=dashboard";
      if (panelId === "command-deck-chat") return "mockup-chat.html";
      const owner = NAV_DOMAINS.find((d) => d.items.some((it) => it.id === panelId));
      const file = (owner && MOCK_DOMAIN_FILE[owner.id]) || "mockup-overview.html";
      return `${file}#tab=${panelId}`;
    }
    if (!panelId) return "/overview/dashboard";
    if (panelId === "command-deck-chat") return "/chat";
    if (panelId === "agents") return "/agents";
    if (panelId === "labs") return "/labs";
    if (panelId === "provision" || panelId === "settings-provision") return "/settings/provision";
    if (panelId === "onboarding") return "/settings/provision?view=onboarding";
    if (panelId === "conversation-delivery") return "/settings/integrations?tab=delivery";
    if (panelId === "automation-blueprints") return "/governance/automation-blueprints";
    if (panelId === "scheduled-continuations") return "/operations/workflow-apps";
    if (LAB_SUBPANELS.has(panelId)) return `/labs/${panelId}`;
    if (panelId.startsWith("settings-")) return `/settings/${panelId.slice("settings-".length)}`;
    const dom = PANEL_DOMAIN_MAP.get(panelId);
    if (dom) return `/${dom}/${panelId}`;
    return `/${panelId}`;
  }

  function panelFromLocation() {
    const hashMatch = (location.hash || "").match(/tab=([a-z0-9-]+)/i);
    if (hashMatch) return hashMatch[1];
    const clean = (location.pathname || "/").replace(/\/+$/, "") || "/";
    if (clean === "/" || clean === "/overview") return "dashboard";
    if (clean === "/operations") return "live";
    if (clean === "/agents") return "agents";
    if (clean === "/governance") return "rules";
    if (clean === "/evidence") return "audit";
    if (clean === "/settings") return "settings-general";
    if (clean === "/labs") return "labs";
    if (clean === "/chat" || clean.startsWith("/chat/sessions/")) return "command-deck-chat";
    if (clean === "/agents/deliberations" || clean.startsWith("/agents/deliberations/")) return "agent-activity";
    if (clean.startsWith("/settings/")) return `settings-${clean.slice("/settings/".length)}`;
    if (clean.startsWith("/labs/")) return clean.slice("/labs/".length);
    const parts = clean.slice(1).split("/").filter(Boolean);
    if (parts.length === 2 && ["overview", "operations", "agents", "governance", "evidence"].includes(parts[0])) {
      return parts[1];
    }
    if (parts.length === 1) return parts[0];
    const boot = window.__FDAI_V4_BOOTSTRAP__;
    if (boot && typeof boot.defaultPanel === "string" && boot.defaultPanel) return boot.defaultPanel;
    return "";
  }

  const FdaiUrlState = {
    get() {
      const out = {};
      try {
        const sp = new URLSearchParams(location.search || "");
        sp.forEach((v, k) => { out[k] = v; });
      } catch (_e) { if (window.__fdaiReportDiag) window.__fdaiReportDiag("shell", _e); }
      return out;
    },
    getParam(key, fallback = "") {
      try {
        const v = new URLSearchParams(location.search || "").get(key);
        return v !== null && v !== "" ? v : fallback;
      } catch (_e) {
        return fallback;
      }
    },
    set(patch, opts) {
      if (IS_STATIC_MOCK || !patch || typeof patch !== "object") return;
      try {
        const sp = new URLSearchParams(location.search || "");
        let changed = false;
        Object.keys(patch).forEach((k) => {
          const v = patch[k];
          const prev = sp.get(k);
          if (v === null || v === undefined || v === "") {
            if (prev !== null) {
              sp.delete(k);
              changed = true;
            }
          } else {
            const next = String(v);
            if (prev !== next) {
              sp.set(k, next);
              changed = true;
            }
          }
        });
        const targetPath = (opts && typeof opts.pathname === "string" && opts.pathname.startsWith("/"))
          ? opts.pathname
          : location.pathname;
        const pathChanged = targetPath !== location.pathname;
        if (!changed && !pathChanged) return;
        const qs = sp.toString();
        const safeHash = (location.hash && !/^#tab=/i.test(location.hash)) ? location.hash : "";
        const nextUrl = `${qs ? `${targetPath}?${qs}` : targetPath}${safeHash}`;
        const usePush = Boolean(opts && opts.push);
        if (usePush) history.pushState({ panelId: panelFromLocation(), query: qs }, "", nextUrl);
        else history.replaceState({ panelId: panelFromLocation(), query: qs }, "", nextUrl);
        window.dispatchEvent(new CustomEvent("fdai:urlstatechange", { detail: { params: this.get(), url: nextUrl } }));
      } catch (_e) { if (window.__fdaiReportDiag) window.__fdaiReportDiag("shell", _e); }
    },
    onChange(cb) {
      if (typeof cb !== "function") return () => {};
      const handler = () => cb(this.get());
      window.addEventListener("popstate", handler);
      window.addEventListener("fdai:urlstatechange", handler);
      return () => {
        window.removeEventListener("popstate", handler);
        window.removeEventListener("fdai:urlstatechange", handler);
      };
    }
  };
  window.FdaiUrlState = FdaiUrlState;

  function navigatePanel(panelId, replace) {
    if (!panelId) return;
    if (!isStencilPanelEnabled(panelId)) return;
    const targetUrl = panelUrl(panelId);
    const localEl = document.querySelector(`.panel-view[data-panel-id="${panelId}"]`);
    if (localEl) {
      const resolvedCurrent = panelFromLocation();
      const samePanel = location.pathname === targetUrl || resolvedCurrent === panelId;
      const shouldResetSamePanelQuery = !replace && samePanel && Boolean(location.search);
      activatePanel(panelId);
      let urlStateReset = false;
      const isChatSessionPath =
        panelId === "command-deck-chat" &&
        /^\/chat\/sessions\/[^/?#]+\/?$/.test(location.pathname || "");
      const isAgentDelibPath =
        panelId === "agent-activity" &&
        /^\/agents\/deliberations(?:\/[^/?#]+)?\/?$/.test(location.pathname || "");
      const preserveChatTurnHash =
        panelId === "command-deck-chat" && /^#turn-\d+$/i.test(location.hash || "");
      if (IS_STATIC_MOCK) {
        const nextHash = `#tab=${panelId}`;
        if (location.hash !== nextHash) {
          try {
            if (replace) history.replaceState({ panelId }, "", nextHash);
            else history.pushState({ panelId }, "", nextHash);
          } catch (_e) { location.hash = nextHash; }
        }
      } else if ((isChatSessionPath || isAgentDelibPath) && replace) {
        // Preserve canonical subpath deep links (/chat/sessions/<id>#turn-N, /agents/deliberations/<id>) during initial shell boot
      } else if (location.pathname !== targetUrl || (location.hash && !preserveChatTurnHash) || shouldResetSamePanelQuery) {
        const preserveSearch = Boolean(replace) && Boolean(location.search);
        const nextHash = preserveChatTurnHash ? location.hash : "";
        const nextUrl = `${preserveSearch ? `${targetUrl}${location.search}` : targetUrl}${nextHash}`;
        const prevSearch = location.search;
        try {
          if (replace) history.replaceState({ panelId }, "", nextUrl);
          else history.pushState({ panelId }, "", nextUrl);
        } catch (_e) { if (window.__fdaiReportDiag) window.__fdaiReportDiag("shell", _e); }
        urlStateReset = Boolean(prevSearch) && !preserveSearch;
      }
      if (urlStateReset) {
        window.dispatchEvent(new CustomEvent("fdai:urlstatechange", { detail: { params: FdaiUrlState.get(), url: targetUrl } }));
      }
      window.dispatchEvent(new CustomEvent("fdai:panelchange", { detail: { panelId, url: targetUrl } }));
      return;
    }
    window.location.href = targetUrl;
  }

  window.fdaiPanelUrl = panelUrl;
  window.fdaiResolvePanelFromLocation = panelFromLocation;
  window.fdaiNavigatePanel = navigatePanel;

  const SELECTION_COMPAT_KEYS = [
    "item", "seq", "corr", "incident", "hil", "rule", "resource_id", "resource",
    "agent", "session", "trace", "rca", "doc", "lineage_target", "setting", "id"
  ];

  function getSelectedItemFromUrl() {
    try {
      const sp = new URLSearchParams(location.search || "");
      for (const key of SELECTION_COMPAT_KEYS) {
        const v = (sp.get(key) || "").trim();
        if (v) return v;
      }
    } catch (_e) { if (window.__fdaiReportDiag) window.__fdaiReportDiag("shell", _e); }
    return "";
  }

  function setSelectedItemInUrl(itemId, opts = {}) {
    let didChange = false;
    try {
      const url = new URL(location.href);
      const clean = itemId == null ? "" : String(itemId).trim();
      const prev = url.searchParams.get("item") || "";
      if (clean) {
        url.searchParams.set("item", clean);
        if (opts.extraParams && typeof opts.extraParams === "object") {
          Object.entries(opts.extraParams).forEach(([k, v]) => {
            if (v == null || v === "") url.searchParams.delete(k);
            else url.searchParams.set(k, String(v));
          });
        }
      } else {
        url.searchParams.delete("item");
        if (opts.clearCompat) {
          SELECTION_COMPAT_KEYS.forEach((k) => url.searchParams.delete(k));
        }
      }
      const next = `${url.pathname}${url.search}${url.hash}`;
      const changed = next !== `${location.pathname}${location.search}${location.hash}`;
      didChange = changed;
      if (changed) {
        if (opts.push) history.pushState({ panelId: currentPanelId, itemId: clean || null }, "", next);
        else history.replaceState({ panelId: currentPanelId, itemId: clean || null }, "", next);
      }
      // Emit selectionchange only when explicitly requested (e.g. popstate/external) to avoid re-entrant drawer loops
      if (opts.emit === true && (changed || prev !== clean)) {
        window.dispatchEvent(new CustomEvent("fdai:selectionchange", {
          detail: { itemId: clean || null, panelId: currentPanelId, url: location.href, source: opts.source || "programmatic" }
        }));
      }
    } catch (_e) { if (window.__fdaiReportDiag) window.__fdaiReportDiag("shell", _e); }
    return didChange;
  }

  function buildItemUrl(panelId, itemId, extraParams) {
    const base = panelUrl(panelId);
    const params = new URLSearchParams();
    const clean = itemId == null ? "" : String(itemId).trim();
    if (clean) params.set("item", clean);
    if (extraParams && typeof extraParams === "object") {
      Object.entries(extraParams).forEach(([k, v]) => {
        if (v != null && v !== "") params.set(k, String(v));
      });
    }
    const qs = params.toString();
    return qs ? `${base}?${qs}` : base;
  }

  // <fdai-detail-panel-kit>
  // Shared detail-panel interaction contract (shared drawer, floating drawer, inline inspector).
  // Pure helpers only: no DOM lookups by id and no globals, so the contract is unit-testable.
  const FdaiDetailPanelKit = (function () {
    const SHEET_MAX_WIDTH = 640;
    const FOCUSABLE_SELECTOR = [
      "a[href]", "button:not([disabled])", "input:not([disabled])", "select:not([disabled])",
      "textarea:not([disabled])", "summary", "[tabindex]"
    ].join(", ");

    function isFocusableNow(el) {
      if (!el || typeof el.focus !== "function") return false;
      if (el.hidden || el.disabled) return false;
      if (typeof el.getAttribute === "function") {
        if (el.getAttribute("tabindex") === "-1") return false;
        if (el.getAttribute("type") === "hidden") return false;
        if (el.getAttribute("aria-hidden") === "true") return false;
      }
      if (typeof el.closest === "function" && el.closest("[hidden], [inert]")) return false;
      if (typeof el.getClientRects === "function" && el.getClientRects().length === 0) return false;
      return true;
    }

    function focusableWithin(root) {
      if (!root || typeof root.querySelectorAll !== "function") return [];
      return Array.from(root.querySelectorAll(FOCUSABLE_SELECTOR)).filter(isFocusableNow);
    }

    // Keeps Tab / Shift+Tab inside `root`. Returns true when the key was handled.
    function trapTabKey(event, root, activeEl) {
      if (!event || event.key !== "Tab" || !root) return false;
      const items = focusableWithin(root);
      if (!items.length) {
        event.preventDefault();
        if (typeof root.focus === "function") root.focus();
        return true;
      }
      const first = items[0];
      const last = items[items.length - 1];
      const inside = Boolean(activeEl && typeof root.contains === "function" && root.contains(activeEl));
      if (!inside) {
        event.preventDefault();
        (event.shiftKey ? last : first).focus();
        return true;
      }
      if (event.shiftKey && activeEl === first) {
        event.preventDefault();
        last.focus();
        return true;
      }
      if (!event.shiftKey && activeEl === last) {
        event.preventDefault();
        first.focus();
        return true;
      }
      return false;
    }

    // overlay: floats above the page (modal); docked: pinned beside the canvas (non-modal);
    // sheet: full-width panel on narrow viewports (modal).
    function resolveMode(input) {
      const width = Number(input && input.width);
      if (input && input.docked === true) return "docked";
      if (Number.isFinite(width) && width > 0 && width <= SHEET_MAX_WIDTH) return "sheet";
      return "overlay";
    }

    function isModalMode(mode) {
      return mode !== "docked";
    }

    // Tracks the single history entry a user-opened detail panel may own, so that closing the
    // panel from the UI and pressing the browser Back button converge on the same history state.
    function createHistoryLedger(env) {
      const readHref = env && typeof env.href === "function" ? env.href : () => "";
      let pushedHref = "";
      return {
        // Only an explicit user gesture that opens a closed panel may add a history entry.
        // Deep links, background refresh and switching items inside an open panel replace.
        shouldPush(userGesture, alreadyOpen) {
          return userGesture === true && alreadyOpen !== true;
        },
        recordOpen(didPush, alreadyOpen) {
          if (didPush === true) pushedHref = readHref();
          else if (alreadyOpen === true && pushedHref) pushedHref = readHref();
          else pushedHref = "";
        },
        // True only when the current entry is still the one this panel pushed.
        takeBack() {
          const ok = Boolean(pushedHref) && readHref() === pushedHref;
          pushedHref = "";
          return ok;
        },
        reset() { pushedHref = ""; },
        ownsEntry() { return Boolean(pushedHref) && readHref() === pushedHref; },
      };
    }

    function prefersReducedMotion(win) {
      try {
        return Boolean(win && typeof win.matchMedia === "function"
          && win.matchMedia("(prefers-reduced-motion: reduce)").matches);
      } catch (_e) {
        return false;
      }
    }

    function scrollBehavior(win) {
      return prefersReducedMotion(win) ? "auto" : "smooth";
    }

    return {
      SHEET_MAX_WIDTH, FOCUSABLE_SELECTOR, focusableWithin, trapTabKey, resolveMode, isModalMode,
      createHistoryLedger, prefersReducedMotion, scrollBehavior,
    };
  })();
  // </fdai-detail-panel-kit>
  window.FdaiDetailPanelKit = FdaiDetailPanelKit;
  const DETAIL_CLOSE_LABEL = "상세 패널 닫기";
  const drawerHistory = FdaiDetailPanelKit.createHistoryLedger({ href: () => location.href });
  const floatHistory = FdaiDetailPanelKit.createHistoryLedger({ href: () => location.href });
  function applyDetailMode(el, docked) {
    if (!el || typeof el.setAttribute !== "function") return "";
    const mode = FdaiDetailPanelKit.resolveMode({ width: window.innerWidth, docked: docked === true });
    el.setAttribute("data-detail-mode", mode);
    return mode;
  }

  function focusItemElement(el) {
    if (!el || !(el instanceof Element)) return;
    try {
      el.scrollIntoView({ block: "center", behavior: FdaiDetailPanelKit.scrollBehavior(window) });
    } catch (_e) { if (window.__fdaiReportDiag) window.__fdaiReportDiag("shell", _e); }
    el.classList.remove("is-deeplink-focus");
    void el.offsetWidth;
    el.classList.add("is-deeplink-focus");
    window.setTimeout(() => el.classList.remove("is-deeplink-focus"), 2400);
  }

  window.fdaiV4Selection = {
    getSelectedItem: getSelectedItemFromUrl,
    setSelectedItem: setSelectedItemInUrl,
    clearSelectedItem: (opts) => setSelectedItemInUrl(null, Object.assign({ clearCompat: true }, opts || {})),
    buildItemUrl,
    focusItemElement,
  };

  const CHAT_THREADS = [
    {
      id: "t-current", title: "현재 화면 리스크·현황 요약", sub: "방금 전 · 출처 3건", unread: false, starred: true,
      user: "현재 보고 있는 화면에서 가장 시급한 리스크와 참고 자료 상태를 요약해 줘.",
      agent: "가장 우선 검토가 필요한 항목은 prod-aks-02 CPU 포화 예측(+5m)과 kv-prod-kr 임시 예외 만료 2건입니다. 정책 위반은 0건을 유지 중이며, 수집되지 않은 지표는 0으로 표시하지 않고 별도 상태로 분리했습니다.",
      messages: []
    },
    {
      id: "t-aks", title: "prod-aks-02 CPU 포화 예측", sub: "12분 전 · Freyr 예측", unread: true, starred: false,
      user: "prod-aks-02 노드 풀 CPU 추세 예측의 확인 자료와 사전 조치안을 알려줘.",
      agent: "Freyr가 EWMA 추세 기울기와 14일 요일 주기를 대조한 결과 5분 내 85% 도달 가능성이 91%입니다. 조회 전용 정책에 따라 노드 풀 확장 초안을 승인 요청 #8841에 준비했습니다.",
      messages: []
    },
    {
      id: "t-kv", title: "kv-prod-kr 예외 만료 검토", sub: "28분 전 · Forseti 판정", unread: false, starred: true,
      user: "kv-prod-kr 임시 IP 허용 규칙 만료 초과 건의 감사 해시와 회수 절차를 보여줘.",
      agent: "운영 이력 #86641(sha256:9f4a...c10e)에 기록되었으며 Forseti가 고위험 승인 필수로 판정했습니다. 승인 요청 #8839에서 회수 승인을 진행할 수 있습니다.",
      messages: []
    }
  ];

  const body = document.body;
  const activeDomain = body.dataset.domain || "overview";
  const activeDomainLabel = body.dataset.domainLabel || "전체 현황";
  function sanitizeShellSessionId(raw) {
    const clean = String(raw || "").trim();
    if (!clean || clean.length > 80 || clean.includes("..")) return "";
    return /^[A-Za-z0-9_.:-]+$/.test(clean) ? clean : "";
  }

  function getShellChatSessionUrl() {
    const clean = sanitizeShellSessionId(liveChatActiveId);
    return clean ? `/chat/sessions/${encodeURIComponent(clean)}` : "/chat";
  }

  const initialChatParams = (() => {
    try {
      const sp = new URLSearchParams(window.location.search);
      const chatId = sanitizeShellSessionId(sp.get("chat") || "");
      const chatFs = sp.get("chat_fs") === "1";
      return { chatId, chatFs };
    } catch (_e) {
      return { chatId: "", chatFs: false };
    }
  })();
  let chatOpen = body.dataset.openChatDefault === "true" || (activeDomain !== "chat" && Boolean(initialChatParams.chatId));
  let chatFullscreen = activeDomain !== "chat" && Boolean(initialChatParams.chatId) && initialChatParams.chatFs;
  let pendingRestoreChatId = activeDomain !== "chat" ? initialChatParams.chatId : "";
  let liveChatActiveId = pendingRestoreChatId || null;
  let dockHistoryOpen = false;
  let fullHistoryOpen = true;

  function syncShellChatUrl() {
    if (activeDomain === "chat") return;
    try {
      const safeId = sanitizeShellSessionId(liveChatActiveId);
      const u = new URL(window.location.href);
      if (chatOpen && safeId) {
        u.searchParams.set("chat", safeId);
        if (chatFullscreen) u.searchParams.set("chat_fs", "1");
        else u.searchParams.delete("chat_fs");
      } else {
        u.searchParams.delete("chat");
        u.searchParams.delete("chat_fs");
      }
      const next = u.pathname + u.search + u.hash;
      const cur = window.location.pathname + window.location.search + window.location.hash;
      if (next !== cur) {
        history.replaceState(history.state, "", next);
      }
      document.querySelectorAll('a[href="/chat"], a[href^="/chat/sessions/"]').forEach((lnk) => {
        lnk.setAttribute("href", getShellChatSessionUrl());
      });
    } catch (_e) {
      // ignore URL update errors
    }
  }

  function syncShellChatFromUrlOnPopstate() {
    if (activeDomain === "chat") return;
    try {
      const sp = new URLSearchParams(window.location.search);
      const nextChatId = sanitizeShellSessionId(sp.get("chat") || "");
      const nextFs = sp.get("chat_fs") === "1";
      if (!nextChatId) {
        if (chatOpen) {
          chatOpen = false;
          chatFullscreen = false;
          dockHistoryOpen = false;
          syncChatVisibility();
        }
        return;
      }
      chatOpen = true;
      chatFullscreen = nextFs;
      const changed = nextChatId !== liveChatActiveId;
      liveChatActiveId = nextChatId;
      syncChatVisibility();
      renderHistoryItems();
      if (changed && isShellLiveMode()) {
        loadShellLiveSessionTurns(nextChatId);
      }
    } catch (_e) {
      // ignore popstate sync errors
    }
  }
  window.addEventListener("popstate", syncShellChatFromUrlOnPopstate);
  let explorerPinned = false;
  let explorerDomainId = activeDomain === "chat" ? "overview" : (activeDomain === "labs" ? "labs_only" : (activeDomain === "settings" ? "settings_only" : activeDomain));
  let explorerShowAll = false;
  let explorerSubExpanded = (() => {
    try { return parseExplorerSubExpanded(window.sessionStorage.getItem(EXPLORER_SUB_STORAGE_KEY)); } catch (_e) { return {}; }
  })();
  function persistExplorerSubExpanded() {
    try { window.sessionStorage.setItem(EXPLORER_SUB_STORAGE_KEY, JSON.stringify(explorerSubExpanded)); } catch (_e) { /* storage unavailable: keep in-memory state */ }
  }
  let explorerReturnFocusEl = null;

  const SAMPLE_MENU_BADGES = {
    incidents: "3",
    "code-security": "4",
    "hil-queue": "12"
  };
  let liveMenuBadges = {};

  function isShellLiveMode() {
    if (window.fdaiV4Live && typeof window.fdaiV4Live.isLiveMode === "function") {
      return window.fdaiV4Live.isLiveMode();
    }
    const active = document.querySelector("[data-data-mode].is-active");
    return !active || active.getAttribute("data-data-mode") === "live";
  }

  function resolveMenuBadge(panelId) {
    if (isShellLiveMode()) {
      return liveMenuBadges[panelId] || "";
    }
    return SAMPLE_MENU_BADGES[panelId] || "";
  }
  let currentPanelTitle = activeDomainLabel;
  let activeThreadId = "t-current";
  let histFilter = "all";
  let chatMode = "operator";
  let chatTier = "auto";
  let stagedFile = null;
  let isBusy = false;
  let lastDrawerTrigger = null;

  function applySavedTheme() {
    const saved = localStorage.getItem("fdai-mockup-theme");
    if (saved === "dark") document.documentElement.setAttribute("data-theme", "dark");
    else document.documentElement.removeAttribute("data-theme");
  }
  applySavedTheme();

  function renderTopbar() {
    const el = document.getElementById("fdaiTopbar");
    if (!el) return;
    el.innerHTML = `
      <div class="topbar-left-group">
        <a class="brand-link" href="/overview/dashboard">
          <img class="brand-logo" src="/brand/fdai-logo.png" alt="FDAI">
          <span>FDAI</span>
          <span class="brand-sub">운영 콘솔</span>
        </a>
      </div>
      <div class="topbar-right">
        <button type="button" class="cs-job-pill" id="fdaiGlobalJobPill" hidden aria-label="백그라운드 작업 진행 상태 열기">
          <span class="cs-spinner" id="fdaiGlobalJobSpinner" aria-hidden="true"></span>
          <span class="cs-dot" id="fdaiGlobalJobDot" hidden aria-hidden="true"></span>
          <span class="cs-job-pill-label" id="fdaiGlobalJobLabel">백그라운드 작업</span>
          <span class="cs-job-pill-meta" id="fdaiGlobalJobMeta"></span>
          <span class="cs-job-pill-bar"><span class="cs-job-pill-bar-fill" id="fdaiGlobalJobBarFill" style="width:0%"></span></span>
        </button>
        <button type="button" class="top-pill" id="fdaiQuickJumpBtn" aria-label="전체 메뉴 빠른 검색 (Ctrl+K)"><span>메뉴 검색</span><span class="count-num">⌘K</span></button>
        <div class="seg-group" role="group" aria-label="데이터 모드">
          <button type="button" class="seg-btn is-active" aria-pressed="true" data-data-mode="live">Live</button>
          <button type="button" class="seg-btn" aria-pressed="false" data-data-mode="sample">Sample</button>
        </div>
        <button type="button" class="chat-header-trigger" id="fdaiChatTrigger" aria-expanded="${chatOpen}" aria-label="AI 채팅 열기 (Ctrl+J)">
          ${ICONS.chat}<span>채팅</span>
        </button>
        <button type="button" class="icon-btn" id="fdaiThemeToggle" aria-label="라이트 다크 테마 전환">${ICONS.theme}</button>
      </div>
    `;
    document.getElementById("fdaiQuickJumpBtn")?.addEventListener("click", () => openCommandPalette());
    document.getElementById("fdaiChatTrigger")?.addEventListener("click", () => toggleChatSidebar());
    document.getElementById("fdaiThemeToggle")?.addEventListener("click", () => {
      const dark = document.documentElement.getAttribute("data-theme") === "dark";
      if (dark) {
        document.documentElement.removeAttribute("data-theme");
        localStorage.setItem("fdai-mockup-theme", "light");
      } else {
        document.documentElement.setAttribute("data-theme", "dark");
        localStorage.setItem("fdai-mockup-theme", "dark");
      }
    });
    document.documentElement.dataset.fdaiDataMode = "live";
    el.querySelectorAll("[data-data-mode]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const mode = btn.getAttribute("data-data-mode") || "live";
        el.querySelectorAll("[data-data-mode]").forEach((b) => {
          const on = b === btn;
          b.classList.toggle("is-active", on);
          b.setAttribute("aria-pressed", String(on));
        });
        document.documentElement.dataset.fdaiDataMode = mode;
        const bar = document.getElementById("sampleBoundaryBar");
        if (bar) bar.hidden = mode !== "sample";
        renderExplorerContents();
        window.dispatchEvent(new CustomEvent("fdai:data-mode-change", { detail: { mode } }));
      });
    });
  }

  let lastLiveMenuBadgesSig = "";
  window.addEventListener("fdai:live-pulse", (ev) => {
    const p = ev && ev.detail;
    if (!p || typeof p !== "object") return;
    const next = {};
    if (p.measurement_status === "measured") {
      if (typeof p.open_incidents === "number" && p.open_incidents > 0) next.incidents = String(p.open_incidents);
      if (typeof p.hil_pending === "number" && p.hil_pending > 0) next["hil-queue"] = String(p.hil_pending);
    }
    const nextSig = JSON.stringify(next);
    if (nextSig === lastLiveMenuBadgesSig) return;
    lastLiveMenuBadgesSig = nextSig;
    liveMenuBadges = next;
    if (isShellLiveMode()) renderExplorerContents();
  });

  function syncRailExpandedState() {
    const explorer = document.getElementById("fdaiExplorer");
    const open = Boolean(explorer && !explorer.hidden);
    document.querySelectorAll("#fdaiRail [data-rail-domain], #railLabsBtn").forEach((btn) => {
      const dom = btn.id === "railLabsBtn" ? "labs_only" : btn.getAttribute("data-rail-domain");
      btn.setAttribute("aria-expanded", String(open && !explorerShowAll && explorerDomainId === dom));
    });
  }

  function focusExplorerEntry() {
    const explorer = document.getElementById("fdaiExplorer");
    if (!explorer || explorer.hidden) return;
    const entry = explorer.querySelector('.explorer-link[aria-current="page"]')
      || explorer.querySelector(".explorer-link")
      || explorer.querySelector("#closeExplorerBtn");
    if (entry && typeof entry.focus === "function") entry.focus();
  }

  function closeExplorer(opts) {
    const explorer = document.getElementById("fdaiExplorer");
    if (!explorer || explorer.hidden) return;
    explorerPinned = false;
    explorer.classList.remove("is-pinned");
    explorer.hidden = true;
    syncRailExpandedState();
    const back = explorerReturnFocusEl;
    explorerReturnFocusEl = null;
    if (opts && opts.restoreFocus === true && back && back.isConnected && typeof back.focus === "function") back.focus();
  }

  function renderExplorerLink(it, domId) {
    const tExp = (ko) => (window.fdaiV4I18n && typeof window.fdaiV4I18n.t === "function" ? window.fdaiV4I18n.t(ko) : ko);
    const activeParentId = PANEL_NAV_PARENT_MAP.get(currentPanelId);
    const isChild = it.child === true;
    const isCurrent = it.id === currentPanelId;
    const isActive = isCurrent || (!isChild && it.id === activeParentId);
    const badge = isChild ? "" : resolveMenuBadge(it.id);
    const dot = isCurrent ? `<span class="explorer-active-dot" aria-hidden="true"></span>` : "";
    const badgeHtml = badge ? `<span class="explorer-badge">${tExp(badge)}</span>` : "";
    // The exact panel is the current page; a hub whose child panel is open is only marked as its ancestor.
    const ariaCur = isCurrent ? ` aria-current="page"` : (isActive ? ` aria-current="true"` : "");
    const childHtml = isChild
      ? ""
      : navChildPanelsFor(it.id, isStencilPanelEnabled).map((c) => renderExplorerLink({ id: c.id, label: c.label, child: true }, domId)).join("");
    return `<a class="explorer-link${it.sub ? " is-sub" : ""}${isChild ? " is-child" : ""}${isActive ? " is-active" : ""}" href="${panelUrl(it.id)}"${ariaCur} data-exp-domain="${domId}" data-exp-panel="${it.id}"><span class="explorer-link-label">${dot}${tExp(it.label)}</span>${badgeHtml}</a>${childHtml}`;
  }

  function renderExplorerContents() {
    if (!window.__fdaiExplorerLocaleWired) {
      window.__fdaiExplorerLocaleWired = true;
      window.addEventListener("fdai:locale-change", () => {
        renderExplorerContents();
      });
    }
    const explorer = document.getElementById("fdaiExplorer");
    if (!explorer) return;
    const sl = NAV_DOMAINS.find((d) => d.id === "settings_labs") || { id: "settings_labs", label: "설정 · 실험실", file: "/settings", items: [] };
    const labsDomainObj = { id: "labs_only", label: "개발 전용 실험실", file: "/labs", items: sl.items.filter((it) => !it.id.startsWith("settings-")) };
    const settingsDomainObj = { id: "settings_only", label: "시스템 설정", file: "/settings", items: sl.items.filter((it) => it.id.startsWith("settings-")) };
    const isLabsOnly = !explorerShowAll && explorerDomainId === "labs_only";
    const isSettingsOnly = !explorerShowAll && explorerDomainId === "settings_only";
    const domainsToShow = explorerShowAll
      ? NAV_DOMAINS
      : (isLabsOnly ? [labsDomainObj] : isSettingsOnly ? [settingsDomainObj] : NAV_DOMAINS.filter((d) => d.id === explorerDomainId));
    const curDom = isLabsOnly ? labsDomainObj : isSettingsOnly ? settingsDomainObj : (NAV_DOMAINS.find((d) => d.id === explorerDomainId) || NAV_DOMAINS[0] || settingsDomainObj);
    const tExp = (ko) => (window.fdaiV4I18n && typeof window.fdaiV4I18n.t === "function" ? window.fdaiV4I18n.t(ko) : ko);
    const totalVisibleMenus = NAV_DOMAINS.reduce((acc, d) => acc + (d.items ? d.items.length : 0), 0) + (isStencilPanelEnabled("command-deck-chat") ? 1 : 0);
    const headTitle = explorerShowAll
      ? tExp(`전체 메뉴 (${totalVisibleMenus})`)
      : `${tExp(curDom.label)} (${curDom.items.length})`;
    explorer.classList.toggle("is-pinned", explorerPinned);

    const renderDomainSection = (d) => {
      const primary = d.items.filter((it) => !it.sub);
      const secondary = d.items.filter((it) => it.sub);
      const activeHubId = PANEL_NAV_PARENT_MAP.get(currentPanelId);
      const hasActiveSub = secondary.some((it) => it.id === currentPanelId || it.id === activeHubId);
      const showSub = explorerShowAll || hasActiveSub || Boolean(explorerSubExpanded[d.id]);
      const primaryHtml = primary.map((it) => renderExplorerLink(it, d.id)).join("");
      const secondaryHtml = secondary.length
        ? `<button type="button" class="explorer-more-btn" data-exp-more="${d.id}" aria-expanded="${showSub}"><span>${tExp(`${showSub ? "▾" : "▸"} 세부 메뉴 (${secondary.length})`)}</span></button>${showSub ? secondary.map((it) => renderExplorerLink(it, d.id)).join("") : ""}`
        : "";
      return `
        <div class="explorer-section">
          ${explorerShowAll ? `<div class="explorer-group-title">${tExp(d.label)} <span>${d.items.length}</span></div>` : ""}
          ${primaryHtml}
          ${secondaryHtml}
        </div>
      `;
    };

    explorer.innerHTML = `
      <div class="explorer-head">
        <span>${headTitle}</span>
        <div class="chat-head-actions">
          <button type="button" class="icon-btn" id="explorerScopeBtn" aria-label="${tExp("전체 메뉴 보기 전환")}">${tExp(explorerShowAll ? "현재" : "전체")}</button>
          <button type="button" class="icon-btn" id="closeExplorerBtn" aria-label="${tExp("메뉴 닫기")}">${ICONS.close}</button>
        </div>
      </div>
      ${domainsToShow.map(renderDomainSection).join("")}
    `;
    if (window.fdaiV4I18n && typeof window.fdaiV4I18n.applyLocale === "function") {
      try { window.fdaiV4I18n.applyLocale(undefined, explorer); } catch (_e) { if (window.__fdaiReportDiag) window.__fdaiReportDiag("shell", _e); }
    }
    document.getElementById("explorerScopeBtn")?.addEventListener("click", (e) => {
      e.stopPropagation();
      explorerShowAll = !explorerShowAll;
      renderExplorerContents();
      syncRailExpandedState();
      // The re-render replaced the control; keep the keyboard position on it.
      document.getElementById("explorerScopeBtn")?.focus();
    });
    document.getElementById("closeExplorerBtn")?.addEventListener("click", (e) => {
      e.stopPropagation();
      closeExplorer({ restoreFocus: true });
    });
    explorer.querySelectorAll("[data-exp-more]").forEach((btn) => {
      btn.addEventListener("click", (e) => {
        e.stopPropagation();
        const k = btn.getAttribute("data-exp-more");
        if (k) {
          if (explorerSubExpanded[k]) delete explorerSubExpanded[k];
          else explorerSubExpanded[k] = true;
          persistExplorerSubExpanded();
          renderExplorerContents();
          const again = Array.from(explorer.querySelectorAll("[data-exp-more]")).find((b) => b.getAttribute("data-exp-more") === k);
          if (again) again.focus();
        }
      });
    });
    explorer.querySelectorAll("[data-exp-panel]").forEach((link) => {
      link.addEventListener("click", (e) => {
        const pid = link.getAttribute("data-exp-panel");
        if (pid && document.querySelector(`.panel-view[data-panel-id="${pid}"]`)) {
          e.preventDefault();
          navigatePanel(pid, false);
          closeExplorer();
        }
      });
    });
  }

  let currentPanelId = "";

  function openExplorerForDomain(domId, opts) {
    window.fdaiTip?.hide?.();
    const explorer = document.getElementById("fdaiExplorer");
    if (!explorer) return;
    if (!explorer.hidden && !explorerShowAll && explorerDomainId === domId) {
      closeExplorer();
      return;
    }
    const opener = document.activeElement;
    if (opener instanceof HTMLElement && opener.closest("#fdaiRail, [data-toggle-explorer]")) explorerReturnFocusEl = opener;
    explorerDomainId = domId;
    explorerShowAll = false;
    explorer.hidden = false;
    renderExplorerContents();
    syncRailExpandedState();
    // Keyboard activation moves into the menu; pointer activation keeps the pointer context.
    if (opts && opts.focusFirst === true) focusExplorerEntry();
  }

  function renderRailAndExplorer() {
    const rail = document.getElementById("fdaiRail");
    const explorer = document.getElementById("fdaiExplorer");
    if (rail) {
      const topHtml = NAV_DOMAINS.filter((d) => d.id !== "settings_labs").map((d) => `
        <button type="button" class="rail-btn${d.id === activeDomain ? " is-active" : ""}"${d.id === activeDomain ? ` aria-current="page"` : ""} data-rail-domain="${d.id}" data-tip="${d.label}" aria-label="${d.label} 하위 메뉴 열기" aria-haspopup="true" aria-expanded="false" aria-controls="fdaiExplorer">
          <svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="${d.icon}"/></svg>
        </button>
      `).join("");
      const isLabsActive = activeDomain === "labs" || (activeDomain === "settings_labs" && !currentPanelId.startsWith("settings-"));
      const isSettingsActive = activeDomain === "settings" || (activeDomain === "settings_labs" && currentPanelId.startsWith("settings-"));
      const slDom = NAV_DOMAINS.find((d) => d.id === "settings_labs");
      const hasLabsEnabled = Boolean(slDom && slDom.items.some((it) => !it.id.startsWith("settings-")));
      rail.innerHTML = `
        <div class="rail-group">${topHtml}</div>
        <div class="rail-group">
          ${hasLabsEnabled ? `<button type="button" class="rail-btn${isLabsActive ? " is-active" : ""}"${isLabsActive ? ` aria-current="page"` : ""} id="railLabsBtn" data-tip="개발 전용 실험실" aria-label="개발 전용 실험실 메뉴 열기" aria-haspopup="true" aria-expanded="false" aria-controls="fdaiExplorer">${ICONS.labs}</button>` : ""}
          <button type="button" class="rail-btn${isSettingsActive ? " is-active" : ""}"${isSettingsActive ? ` aria-current="page"` : ""} id="railSettingsBtn" data-rail-navigates="true" data-tip="설정 화면으로 이동 (Ctrl+,)" aria-label="설정 화면으로 이동">${ICONS.settings}</button>
        </div>
      `;
      rail.querySelectorAll("[data-rail-domain]").forEach((btn) => {
        btn.addEventListener("click", (e) => {
          e.stopPropagation();
          const domId = btn.getAttribute("data-rail-domain");
          if (domId) openExplorerForDomain(domId, { focusFirst: e.detail === 0 });
        });
      });
      document.getElementById("railLabsBtn")?.addEventListener("click", (e) => {
        e.stopPropagation();
        openExplorerForDomain("labs_only", { focusFirst: e.detail === 0 });
      });
      document.getElementById("railSettingsBtn")?.addEventListener("click", (e) => {
        e.stopPropagation();
        closeExplorer();
        if (typeof openSettingsOverlay === "function") {
          openSettingsOverlay("settings-general", e.currentTarget);
        }
      });
    }
    if (explorer) {
      explorer.hidden = true;
      renderExplorerContents();
    }

    // Close Mode-A floating flyout whenever the user clicks anywhere in the main body or outside the menu
    if (!window.__fdaiExplorerOutsideWired) {
      window.__fdaiExplorerOutsideWired = true;
      document.addEventListener("pointerdown", (e) => {
        const exp = document.getElementById("fdaiExplorer");
        if (!exp || exp.hidden) return;
        const target = e.target;
        if (!(target instanceof Element)) return;
        if (exp.contains(target)) return;
        if (target.closest("#fdaiRail, [data-toggle-explorer]")) return;
        closeExplorer();
      }, true);
      document.addEventListener("keydown", (e) => {
        if (e.key !== "Escape" || e.defaultPrevented) return;
        // One layer per Escape: an open detail panel is the top layer and closes first.
        if (typeof isDetailLayerOpen === "function" && isDetailLayerOpen()) return;
        const exp = document.getElementById("fdaiExplorer");
        if (!exp || exp.hidden) return;
        // Return to the rail only when the keyboard position is inside the menu or already on the rail.
        const at = document.activeElement;
        closeExplorer({ restoreFocus: Boolean(at instanceof Element && (exp.contains(at) || at.closest("#fdaiRail"))) });
        e.preventDefault();
      });
    }
  }

  function toggleExplorer() {
    const dom = activeDomain === "chat" ? "overview" : (activeDomain === "labs" ? "labs_only" : (activeDomain === "settings" ? "settings_only" : activeDomain));
    openExplorerForDomain(dom);
  }

  let liveChatThreads = [];
  let liveChatLoaded = false;
  let liveChatReadySummary = null;

  function escapeShellHtml(v) {
    return String(v == null ? "" : v).replace(/[&<>"']/g, (m) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", "\"": "&quot;", "'": "&#39;" }[m]));
  }

  async function refreshLiveSidebarState() {
    if (!isShellLiveMode() || IS_STATIC_MOCK || activeDomain === "chat") return;
    try {
      const [readyRes, sessRes] = await Promise.all([
        fetch("/readyz", { headers: { Accept: "application/json" } }).then((r) => r.ok ? r.json() : null).catch(() => null),
        fetch("/api/v4/chat/sessions", { headers: { Accept: "application/json" } }).then((r) => r.ok ? r.json() : null).catch(() => null),
      ]);
      liveChatReadySummary = readyRes;
      const items = Array.isArray(sessRes?.items) ? sessRes.items
        : Array.isArray(sessRes?.sessions) ? sessRes.sessions
        : Array.isArray(sessRes?.data?.sessions) ? sessRes.data.sessions
        : [];
      const fmtTs = (iso) => {
        if (!iso) return "로컬 DB 실측";
        if (window.fdaiV4Humanize && typeof window.fdaiV4Humanize.timestamp === "function") {
          return window.fdaiV4Humanize.timestamp(iso);
        }
        return String(iso);
      };
      liveChatThreads = items.map((s, idx) => ({
        id: String(s.id || s.session_id || s.conversation_id || `live-${idx}`),
        title: String(s.display_title || s.title || s.summary || s.session_id || "실측 대화"),
        sub: String(s.display_subtitle || (s.updated_at || s.created_at ? fmtTs(s.updated_at || s.created_at) : "로컬 DB 실측")),
        unread: Boolean(s.unread),
        starred: Boolean(s.starred),
        user: "",
        agent: "",
        messages: Array.isArray(s.messages) ? s.messages : [],
        isLiveRecord: true,
        recordKind: String(s.record_kind || ""),
      }));
      liveChatLoaded = true;
      if (pendingRestoreChatId) {
        liveChatActiveId = pendingRestoreChatId;
      } else if (
        !liveChatActiveId ||
        (!String(liveChatActiveId).startsWith("conv-") && !liveChatThreads.some((t) => t.id === liveChatActiveId))
      ) {
        if (liveChatThreads.length) liveChatActiveId = liveChatThreads[0].id;
      }
    } catch (_e) {
      liveChatLoaded = true;
    }
    syncChatSidebarForDataMode({ preserveTranscript: true });
    if (pendingRestoreChatId && chatOpen && isShellLiveMode()) {
      const targetRestoreId = pendingRestoreChatId;
      pendingRestoreChatId = "";
      loadShellLiveSessionTurns(targetRestoreId);
      syncShellChatUrl();
    }
  }

  async function loadShellLiveSessionTurns(sessionId) {
    if (isBusy) return;
    const safeSid = sanitizeShellSessionId(sessionId);
    if (!safeSid || !isShellLiveMode() || activeDomain === "chat") return;
    const inner = document.getElementById("chatTranscriptInner");
    const scroller = document.getElementById("chatTranscript");
    if (!inner) return;
    try {
      const resp = await fetch(`/api/v4/chat/sessions/${encodeURIComponent(safeSid)}/turns`, {
        headers: { Accept: "application/json" },
      });
      if (!resp.ok) return;
      const data = await resp.json();
      const turns = Array.isArray(data?.turns) ? data.turns : [];
      if (!turns.length) {
        renderActiveThread(null);
        return;
      }
      inner.textContent = "";
      if (!window.fdaiChatEngine || typeof window.fdaiChatEngine.renderStoredTurn !== "function") {
        await ensureChatEngineLoaded();
      }
      if (window.fdaiChatEngine && typeof window.fdaiChatEngine.renderStoredTurn === "function") {
        turns.forEach((turn) => {
          window.fdaiChatEngine.renderStoredTurn(inner, turn, {
            onQuickAsk: (q) => appendUserAndAgentTurn(q),
          });
        });
      }
      if (scroller) scroller.scrollTop = scroller.scrollHeight;
    } catch (_e) {
      // ignore fetch error
    }
  }

  function renderHistoryItems() {
    const list = document.getElementById("chatHistoryList");
    const q = (document.getElementById("chatHistorySearch")?.value || "").trim().toLowerCase();
    if (!list) return;
    const liveMode = isShellLiveMode();
    const pool = liveMode ? liveChatThreads : CHAT_THREADS;
    const curId = liveMode ? liveChatActiveId : activeThreadId;
    const filtered = pool.filter((t) => {
      if (histFilter === "unread" && !t.unread) return false;
      if (histFilter === "starred" && !t.starred) return false;
      if (q && !`${t.title} ${t.sub}`.toLowerCase().includes(q)) return false;
      return true;
    });
    const emptyMsg = liveMode
      ? (liveChatLoaded ? "저장된 Live 대화 이력이 없습니다." : "Live 대화 이력을 조회하는 중...")
      : "일치하는 대화가 없습니다.";
    list.innerHTML = filtered.map((t) => `
      <button type="button" class="chat-hist-item${t.id === curId ? " is-active" : ""}" data-thread-id="${escapeShellHtml(t.id)}">
        <strong>${escapeShellHtml(t.title)}</strong>
        <span class="chat-hist-sub">${escapeShellHtml(t.sub)}${t.unread ? " · 안 읽음" : ""}</span>
      </button>
    `).join("") || `<div class="chat-hist-sub">${emptyMsg}</div>`;
    list.querySelectorAll("[data-thread-id]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const id = btn.getAttribute("data-thread-id");
        const found = pool.find((x) => x.id === id);
        if (!found) return;
        found.unread = false;
        if (liveMode) {
          liveChatActiveId = found.id;
          if (!chatFullscreen) dockHistoryOpen = false;
          renderHistoryItems();
          syncChatVisibility();
          syncShellChatUrl();
          loadShellLiveSessionTurns(found.id);
        } else {
          activeThreadId = found.id;
          if (!chatFullscreen) dockHistoryOpen = false;
          renderActiveThread(found);
          renderHistoryItems();
          syncChatVisibility();
        }
      });
    });
  }

  function buildRichAgentReplyHtml(opts) {
    const kpis = opts.kpis || [
      ["영향 리소스", "3개 (2-Hop)"],
      ["위험 등급", "A3 승인 필수"],
      ["롤백 검증", "18초 통과"],
      ["운영 이력", "#86641 봉인"]
    ];
    const discussion = opts.discussion || [
      { agent: "Heimdall", icon: "/agent-icons/heimdall.svg", role: "실시간 탐지", status: "완료", ref: "metric:pg_pool_92%", text: "pg-orders-kr 연결 풀 점유율 92% 및 p95 응답 1.8초 급증을 19:35:10에 최초 포착했습니다." },
      { agent: "Mimir", icon: "/agent-icons/mimir.svg", role: "온톨로지 · RCA", status: "일치 검증", ref: "ontology:2-hop", text: "orders-api Rev#4810 배포 이후 커넥션 반환 지연이 2-Hop 경로(prod-aks-02 → pg-orders-kr)로 전파된 인과 사슬을 확인했습니다." },
      { agent: "Forseti", icon: "/agent-icons/forseti.svg", role: "정책 · 위험 가드", status: "A3 판정", ref: "policy:7/7-ok", text: "자동 실행을 차단하고 7대 안전장치(중지 조건·18초 롤백·대상 잠금·멱등키)를 검증한 뒤 Var 승인 관문으로 이관했습니다." }
    ];
    const resources = opts.resources || [
      { name: "pg-orders-kr", kind: "PostgreSQL", icon: "/azure-icons/postgresql.svg", href: panelUrl("ontology") },
      { name: "prod-aks-02", kind: "AKS Cluster", icon: "/azure-icons/kubernetes-services.svg", href: panelUrl("incidents") },
      { name: "kv-prod-kr", kind: "Key Vault", icon: "/azure-icons/key-vault.svg", href: panelUrl("code-security") }
    ];
    const followups = opts.followups || [
      "정책 위반 0건 확인 자료를 보여줘",
      "변경 영향 2단계 분석 결과 알려줘",
      "비용 거버넌스 예산 초과 위험을 요약해 줘"
    ];
    const primaryHref = opts.primaryHref || panelUrl("hil-queue");
    const primaryLabel = opts.primaryLabel || "승인 요청 열기 →";
    const secondaryHref = opts.secondaryHref || panelUrl("audit");
    const secondaryLabel = opts.secondaryLabel || "운영 이력 보기 →";

    return `
      <div class="chat-kpi-strip" aria-label="핵심 지표 요약">
        ${kpis.map(([k, v]) => `<div class="chat-kpi-cell"><span>${k}</span><strong>${v}</strong></div>`).join("")}
      </div>
      <details class="cs-disclosure" style="width:100%">
        <summary><span>5단계 확인 파이프라인 · 282ms</span><span class="disc-meta">출처 4건 · 정책 위반 0건</span></summary>
        <div class="disc-body">1. 의도 해석(T0 · 18ms) → 2. 온톨로지 2-Hop 탐색(42ms) → 3. 관측·감사 대조(64ms) → 4. Forseti 7대 안전장치 판정(38ms) → 5. Bragi 요약 생성(120ms)</div>
      </details>
      <div class="agent-prose"><p>${opts.prose}</p></div>
      <section class="deck-agent-discussion" aria-label="에이전트 협력 분석 기록">
        <div class="deck-discussion-head">
          <span>멀티 에이전트 협력 · 교차 검증 (${discussion.length}개 에이전트)</span>
          <span class="cs-badge tone-live"><span class="cs-dot"></span>교차 검증 일치 (consistent)</span>
        </div>
        <div class="deck-discussion-list">
          ${discussion.map((d) => `
            <div class="deck-discussion-row">
              <img src="${d.icon}" alt="${d.agent}">
              <div>
                <div class="deck-discussion-meta"><strong>${d.agent}</strong><span>${d.role} · ${d.status}</span><code>${d.ref}</code></div>
                <div>${d.text}</div>
              </div>
            </div>
          `).join("")}
        </div>
      </section>
      <div class="chat-impact-row" aria-label="영향 리소스 바로가기">
        ${resources.map((r) => `<a class="chat-impact-chip" href="${r.href}"><img src="${r.icon}" alt=""><span>${r.name}</span><span style="color:var(--cs-text-soft);font-weight:500">${r.kind}</span></a>`).join("")}
      </div>
      <div class="chat-evidence-strip" aria-label="감사 자료 및 신선도">
        <span>원장: <code>#86641</code></span>
        <span>해시: <code>sha256:9f4a…c10e</code></span>
        <span>출처: <code>postgres-audit</code></span>
        <span>신선도: <strong>18초 전</strong></span>
        <span>미측정 0 대체: <strong>금지 준수</strong></span>
      </div>
      <div class="chat-proposal">
        <div class="card-head">
          <strong style="font-size:13.5px">${opts.proposalTitle || "작업 제안 초안 · 승인 요청 #8841"}</strong>
          <span class="cs-badge tone-human"><span class="cs-dot"></span>조회 전용 · 고위험(A3) 승인 필요</span>
        </div>
        <div style="font-size:13px;color:var(--cs-text-soft)">채팅에서는 직접 리소스 변경을 실행하지 않습니다. 아래 7대 안전장치 검증 후 승인 요청 화면에서 명시적으로 승인할 수 있습니다.</div>
        <div class="chat-safeguards-row">
          <span class="cs-badge tone-live">중지 조건</span>
          <span class="cs-badge tone-live">롤백 18초</span>
          <span class="cs-badge tone-live">영향 반경 제한</span>
          <span class="cs-badge tone-live">사전 모의 통과</span>
          <span class="cs-badge tone-live">대상 잠금</span>
          <span class="cs-badge tone-live">멱등키 고정</span>
          <span class="cs-badge tone-live">2단계 감사</span>
        </div>
        <div class="toolbar-inline">
          <a class="cs-btn cs-btn-sm cs-btn-accent" href="${primaryHref}">${primaryLabel}</a>
          <a class="cs-btn cs-btn-sm" href="${secondaryHref}">${secondaryLabel}</a>
        </div>
      </div>
      <div class="chat-reply-actions">
        <button type="button" class="cs-btn cs-btn-sm" data-chat-copy>답변 복사</button>
        <button type="button" class="cs-btn cs-btn-sm" data-chat-fb="up">도움됨</button>
        <button type="button" class="cs-btn cs-btn-sm" data-chat-fb="down">보완 필요</button>
      </div>
      <div class="chat-followups">
        ${followups.map((q) => `<button type="button" class="signal-chip" data-quick-ask="${q}">${q}</button>`).join("")}
      </div>
    `;
  }

  function wireRichReplyEvents(root) {
    root.querySelectorAll("[data-quick-ask]").forEach((btn) => {
      if (btn.dataset.qaWired === "1") return;
      btn.dataset.qaWired = "1";
      btn.addEventListener("click", () => appendUserAndAgentTurn(btn.getAttribute("data-quick-ask") || ""));
    });
    root.querySelectorAll("[data-chat-copy]").forEach((btn) => {
      if (btn.dataset.cpWired === "1") return;
      btn.dataset.cpWired = "1";
      btn.addEventListener("click", () => {
        const prose = btn.closest(".chat-turn-agent")?.querySelector(".agent-prose")?.textContent?.trim() || "";
        if (prose && navigator.clipboard?.writeText) navigator.clipboard.writeText(prose).catch(() => {});
        showToast("에이전트 답변을 클립보드에 복사했습니다.");
      });
    });
    root.querySelectorAll("[data-chat-fb]").forEach((btn) => {
      if (btn.dataset.fbWired === "1") return;
      btn.dataset.fbWired = "1";
      btn.addEventListener("click", () => {
        const kind = btn.getAttribute("data-chat-fb");
        showToast(kind === "up" ? "긍정 피드백을 대화 품질 평가 원장에 기록했습니다." : "보완 요청을 대화 품질 점검 큐에 기록했습니다.");
      });
    });
  }

  function renderActiveThread(thread) {
    if (activeDomain === "chat") return;
    const inner = document.getElementById("chatTranscriptInner");
    if (!inner) return;
    if (isShellLiveMode()) {
      if (!thread || (!thread.user && !(thread.messages && thread.messages.length))) {
        const pulse = window.fdaiV4Live && typeof window.fdaiV4Live.getLastPulse === "function" ? window.fdaiV4Live.getLastPulse() : null;
        const opUp = Boolean(liveChatReadySummary && liveChatReadySummary.operator_service_reachable);
        const dbUp = Boolean((liveChatReadySummary && liveChatReadySummary.db_configured) || (pulse && pulse.measurement_status === "measured"));
        const statusDesc = (opUp || dbUp)
          ? "실제 자산 관계 · 장애 현황 · 운영 이력과 연결되었습니다. 질문하시면 추론 과정과 함께 고속 스트리밍으로 답변합니다."
          : "실측 운영 원장 연결을 확인하고 있습니다. 바로 질문하거나 추천 질의를 눌러 점검할 수 있습니다.";
        inner.innerHTML = `
          <div class="chat-welcome-mini" data-chat-welcome="1">
            <div class="chat-welcome-mini-brand">
              <img src="/agent-icons/bragi.svg" alt="Bragi" width="28" height="28">
              <div>
                <h4 class="chat-welcome-mini-title">무엇을 점검할까요?</h4>
                <p class="chat-welcome-mini-sub" id="chatWelcomeDesc">${escapeShellHtml(statusDesc)}</p>
              </div>
            </div>
            <div class="chat-welcome-mini-chips">
              <button type="button" class="chat-starter-pill" data-quick-ask="/risks 현재 화면 리스크와 진행 인시던트 요약해 줘">
                <strong>현재 리스크 · 인시던트 요약</strong>
                <span>활성 인시던트와 우선 대응 항목 점검</span>
              </button>
              <button type="button" class="chat-starter-pill" data-quick-ask="/approvals 7대 안전장치 승인 대기 현황 점검해 줘">
                <strong>승인 대기 · 7대 안전장치</strong>
                <span>고위험 변경 승인 대기열 및 안전 경계</span>
              </button>
              <button type="button" class="chat-starter-pill" data-quick-ask="/ontology 현재 관측 중인 리소스 계통과 연결 상태 분석해 줘">
                <strong>온톨로지 리소스 · 계통 분석</strong>
                <span>실측 의존성 그래프와 IQL 조회</span>
              </button>
            </div>
          </div>
        `;
        wireRichReplyEvents(inner);
        return;
      }
      const turns = (thread.messages || []).map((m) => `
        <div class="chat-turn-user"><div class="chat-turn-meta"><span>운영자</span><span>${escapeShellHtml(m.ts || "")}</span></div><div class="chat-bubble-user">${escapeShellHtml(m.user || m.content || "")}</div></div>
        ${m.agent ? `<div class="chat-turn-agent"><div class="chat-turn-meta"><strong>Bragi</strong><span class="cs-badge tone-live"><span class="cs-dot"></span>실측 응답</span></div><div class="agent-prose"><p>${escapeShellHtml(m.agent)}</p></div></div>` : ""}
      `).join("");
      inner.innerHTML = turns;
      return;
    }
    const extraTurns = (thread.messages || []).map((m) => `
      <div class="chat-turn-user"><div class="chat-turn-meta"><span>운영자</span><span>${m.ts}</span></div><div class="chat-bubble-user">${m.user}</div></div>
      <div class="chat-turn-agent"><div class="chat-turn-meta"><strong>Bragi · 운영 에이전트</strong><span class="cs-badge tone-live"><span class="cs-dot"></span>출처 확인됨</span></div>${buildRichAgentReplyHtml({ prose: m.agent })}</div>
    `).join("");
    inner.innerHTML = (thread.user ? `
      <div class="chat-turn-user">
        <div class="chat-turn-meta"><span>운영자</span><span>19:40</span></div>
        <div class="chat-bubble-user">${thread.user}</div>
      </div>
      <div class="chat-turn-agent">
        <div class="chat-turn-meta"><strong>Bragi · 운영 에이전트</strong><span class="cs-badge tone-live"><span class="cs-dot"></span>${chatTier.toUpperCase()} · ${chatMode === "operator" ? "운영자" : "에이전트 토론"}</span></div>
        ${buildRichAgentReplyHtml({ prose: thread.agent })}
      </div>
    ` : "") + extraTurns;
    wireRichReplyEvents(inner);
  }

  function syncChatSidebarForDataMode(opts) {
    if (activeDomain === "chat") return;
    const o = opts || {};
    const aside = document.getElementById("fdaiChatSidebar");
    if (!aside) return;
    const liveMode = isShellLiveMode();
    const liveDotPill = document.getElementById("chatLiveStatusPill");
    if (liveDotPill) {
      if (liveMode) {
        const pulse = window.fdaiV4Live && typeof window.fdaiV4Live.getLastPulse === "function" ? window.fdaiV4Live.getLastPulse() : null;
        const opUp = Boolean(liveChatReadySummary && liveChatReadySummary.operator_service_reachable);
        const dbUp = Boolean((liveChatReadySummary && liveChatReadySummary.db_configured) || (pulse && pulse.measurement_status === "measured"));
        liveDotPill.className = `cs-badge ${(opUp || dbUp) ? "tone-live" : "tone-neutral"}`;
        liveDotPill.innerHTML = `<span class="cs-dot"></span><span>${opUp ? "운영 실측" : (dbUp ? "로컬 실측" : "확인 중")}</span>`;
        const wDesc = document.getElementById("chatWelcomeDesc");
        if (wDesc && (opUp || dbUp)) {
          wDesc.textContent = "실제 자산 관계 · 장애 현황 · 운영 이력과 연결되었습니다. 질문하시면 추론 과정과 함께 고속 스트리밍으로 답변합니다.";
        }
      } else {
        liveDotPill.className = "cs-badge tone-human";
        liveDotPill.innerHTML = `<span class="cs-dot"></span><span>Sample</span>`;
      }
    }
    const inspPane = aside.querySelector(".chat-inspector-pane");
    if (inspPane) {
      const surfaceMode = chatFullscreen ? "fullscreen" : "sidebar";
      const visOn = window.fdaiChatVisuals ? window.fdaiChatVisuals.isEnabled(surfaceMode) : chatFullscreen;
      const pulseForSig = liveMode && window.fdaiV4Live && typeof window.fdaiV4Live.getLastPulse === "function" ? window.fdaiV4Live.getLastPulse() : null;
      const nextInspSig = JSON.stringify([
        liveMode,
        surfaceMode,
        visOn,
        currentPanelTitle,
        pulseForSig ? pulseForSig.measurement_status : "",
        pulseForSig ? pulseForSig.ontology_resources_total : null,
        pulseForSig ? pulseForSig.open_incidents : null,
        pulseForSig ? pulseForSig.hil_pending : null,
      ]);
      if (o.fromPulse && inspPane.dataset.fdaiInspSig === nextInspSig) {
        return;
      }
      inspPane.dataset.fdaiInspSig = nextInspSig;
      const visToggleRow = `
            <div class="insp-kv insp-kv-toggle">
              <span>시각화 응답</span>
              <button type="button" class="ed-visuals-toggle${visOn ? " is-on" : ""}" id="chatVisualsToggleShell" data-chat-visuals-toggle="1" role="switch" aria-checked="${visOn ? "true" : "false"}" aria-label="시각화 응답 켜기 또는 끄기" data-ut-title="시각화 응답 (그래프 · 차트)" data-ut-body="활성화 시 리소스 관계 그래프·CIDR 겹침 맵·분포 차트를 함께 표시합니다. 비활성화 시 텍스트·근거 위주로 빠르게 응답합니다.">
                <span class="ed-visuals-toggle-track"><span class="ed-visuals-toggle-thumb"></span></span>
                <span class="ed-visuals-toggle-lbl">${visOn ? "켜짐" : "꺼짐"}</span>
              </button>
            </div>`;
      if (liveMode) {
        const pulse = window.fdaiV4Live && typeof window.fdaiV4Live.getLastPulse === "function" ? window.fdaiV4Live.getLastPulse() : null;
        const measured = pulse && pulse.measurement_status === "measured";
        const resTxt = measured && pulse.ontology_resources_total != null ? `${Number(pulse.ontology_resources_total).toLocaleString()}개 실측` : "미측정";
        const syncTxt = measured ? "실시간 연결됨" : "미측정";
        const summaryTxt = measured
          ? `로컬 운영 원장 기준 관측 리소스 ${resTxt}, 진행 인시던트 ${pulse.open_incidents ?? "미측정"}건, 승인 대기 ${pulse.hil_pending ?? "미측정"}건을 관측 중입니다.`
          : "실측 펄스 또는 대화 세션 자료가 아직 수집되지 않았습니다. 미수집 값은 0이나 예제 값으로 대체하지 않습니다.";
        inspPane.innerHTML = `
          <div class="insp-card">
            <div class="insp-title">대화 정보 (Live)</div>
            <div class="insp-kv"><span>대상 화면</span><strong id="chatInspContext">${escapeShellHtml(currentPanelTitle)}</strong></div>
            <div class="insp-kv"><span>관측 리소스</span><strong>${escapeShellHtml(resTxt)}</strong></div>
            <div class="insp-kv"><span>원장 동기화</span><strong>${escapeShellHtml(syncTxt)}</strong></div>
            <div class="insp-kv"><span>권한 경계</span><strong>조회 전용 · 실측 기준</strong></div>
            ${visToggleRow}
          </div>
          <div class="insp-card">
            <div class="insp-title">실측 현황 요약</div>
            <p class="insp-summary" id="chatInspSummary">${escapeShellHtml(summaryTxt)}</p>
          </div>
          <div class="insp-card">
            <div class="insp-title">바로 이동</div>
            <a class="insp-action-item" href="${panelUrl("hil-queue")}"><span>승인 요청 대기열 열기</span><span>→</span></a>
            <a class="insp-action-item" href="${panelUrl("ontology")}"><span>온톨로지 인스턴스 조회</span><span>→</span></a>
            <a class="insp-action-item" href="${panelUrl("audit")}"><span>운영 이력 보기</span><span>→</span></a>
          </div>
        `;
      } else {
        inspPane.innerHTML = `
          <div class="insp-card">
            <div class="insp-title">대화 정보 (Sample)</div>
            <div class="insp-kv"><span>대상 화면</span><strong id="chatInspContext">${escapeShellHtml(currentPanelTitle)}</strong></div>
            <div class="insp-kv"><span>구독 범위</span><strong>전체 Azure 구독 (3)</strong></div>
            <div class="insp-kv"><span>추적 ID</span><strong class="cell-mono">corr-8a91f</strong></div>
            <div class="insp-kv"><span>권한 경계</span><strong>조회 전용 · 위반 0건</strong></div>
            ${visToggleRow}
          </div>
          <div class="insp-card">
            <div class="insp-title">AI 요약</div>
            <p class="insp-summary" id="chatInspSummary">prod-aks-02 CPU 포화 예측(+5m, 91%)과 kv-prod-kr 예외 만료 2건을 운영 이력과 대조했습니다. 변경 작업은 승인 요청 #8841로 연결되었습니다.</p>
          </div>
          <div class="insp-card">
            <div class="insp-title">추출된 후속 조치 초안</div>
            <a class="insp-action-item" href="${panelUrl("hil-queue")}"><span>HIL-8841 · 노드 풀 확장 승인 검토</span><span>→</span></a>
            <a class="insp-action-item" href="${panelUrl("ontology")}"><span>prod-aks-02 데이터 계통 확인</span><span>→</span></a>
            <a class="insp-action-item" href="${panelUrl("trace")}"><span>corr-8a91f 실행 추적 열기</span><span>→</span></a>
          </div>
        `;
      }
    }
    if (o.fromPulse) return;
    const slashPop = document.getElementById("chatSlashPopover");
    if (slashPop) {
      if (liveMode) {
        slashPop.innerHTML = `
          <button type="button" class="cmd-row" data-slash-pick="/risks 현재 화면 실측 리스크 요약"><span><strong>/risks</strong> · 현재 화면 실측 리스크 요약</span><span class="cs-badge tone-sre">SRE·보안</span></button>
          <button type="button" class="cmd-row" data-slash-pick="/approvals 승인 대기 우선순위"><span><strong>/approvals</strong> · 실측 승인 대기 우선순위 정리</span><span class="cs-badge tone-human">승인</span></button>
          <button type="button" class="cmd-row" data-slash-pick="/ontology 리소스 관계 및 데이터 계통"><span><strong>/ontology</strong> · 실측 리소스 관계 및 계통 조회</span><span class="cs-badge tone-live">온톨로지</span></button>
          <button type="button" class="cmd-row" data-slash-pick="/trace 최신 실행 추적 요약"><span><strong>/trace</strong> · 최신 실행 추적 및 감사 기록 요약</span><span class="cs-badge tone-neutral">감사</span></button>
        `;
      } else {
        slashPop.innerHTML = `
          <button type="button" class="cmd-row" data-slash-pick="/risks 현재 화면 리스크 요약"><span><strong>/risks</strong> · 현재 화면 핵심 리스크 요약</span><span class="cs-badge tone-sre">SRE·보안</span></button>
          <button type="button" class="cmd-row" data-slash-pick="/approvals 승인 대기 우선순위"><span><strong>/approvals</strong> · 승인 대기 12건 우선순위 정리</span><span class="cs-badge tone-human">승인</span></button>
          <button type="button" class="cmd-row" data-slash-pick="/ontology prod-aks-02 관계 및 데이터 계통"><span><strong>/ontology</strong> · 리소스 관계 및 데이터 계통 조회</span><span class="cs-badge tone-live">온톨로지</span></button>
          <button type="button" class="cmd-row" data-slash-pick="/trace corr-8a91f 실행 추적 요약"><span><strong>/trace</strong> · 실행 추적 워터폴 및 감사 기록 요약</span><span class="cs-badge tone-neutral">감사</span></button>
        `;
      }
      slashPop.querySelectorAll("[data-slash-pick]").forEach((btn) => {
        btn.addEventListener("click", () => {
          slashPop.hidden = true;
          const inp = document.getElementById("chatInput");
          if (inp) inp.value = "";
          appendUserAndAgentTurn(btn.getAttribute("data-slash-pick") || "");
        });
      });
    }
    renderHistoryItems();
    const innerEl = document.getElementById("chatTranscriptInner");
    const hasActiveConversation = Boolean(innerEl && innerEl.querySelector("[data-sse-turn], .chat-turn-user"));
    if (liveMode && (o.preserveTranscript || hasActiveConversation)) {
      return;
    }
    const cur = liveMode
      ? (liveChatThreads.find((t) => t.id === liveChatActiveId) || liveChatThreads[0] || null)
      : (CHAT_THREADS.find((t) => t.id === activeThreadId) || CHAT_THREADS[0]);
    renderActiveThread(cur);
  }

  function renderChatSidebar() {
    const aside = document.getElementById("fdaiChatSidebar");
    if (!aside) return;
    aside.innerHTML = `
      <div class="chat-resize-handle" id="chatResizeHandle" role="separator" aria-orientation="vertical" aria-label="채팅 사이드바 너비 조절" aria-valuemin="380" aria-valuemax="640" aria-valuenow="450" tabindex="0"></div>
      <div class="chat-head chat-head-slim">
        <div class="chat-head-left">
          <button type="button" class="icon-btn" id="chatHistoryToggle" data-tip="대화 이력" aria-label="대화 이력 열기/닫기" aria-expanded="false">${ICONS.history}</button>
          <h3 class="chat-head-title">AI 어시스턴트</h3>
          <span class="chat-ctx-pill" id="chatCtxBadge">${activeDomainLabel}</span>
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
            <div class="insp-kv"><span>대상 화면</span><strong id="chatInspContext">${activeDomainLabel}</strong></div>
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
    document.getElementById("chatAttachBtn")?.addEventListener("click", () => {
      if (isShellLiveMode()) {
        showToast("Live 모드에서는 예제 로그 첨부를 삽입하지 않습니다. /chat 전체 화면에서 실제 자료를 첨부하세요.");
        return;
      }
      stagedFile = "aks-oomkill-snapshot.log (18 KB)";
      const chip = document.getElementById("chatAttachmentChip");
      const nm = document.getElementById("chatAttachmentName");
      if (nm) nm.textContent = `첨부: ${stagedFile}`;
      if (chip) chip.hidden = false;
    });
    document.getElementById("chatAttachmentRemove")?.addEventListener("click", () => {
      stagedFile = null;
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
        inner.innerHTML = `<div class="chat-turn-agent" data-chat-welcome="1"><div class="chat-turn-meta"><strong>Bragi</strong><span>새 대화 · ${currentPanelTitle}</span></div><div class="agent-prose"><p><strong>${currentPanelTitle}</strong> 컨텍스트로 새 대화를 시작했습니다. 아래 추천 질문을 누르거나 직접 입력하세요.</p></div><div class="chat-followups"><button type="button" class="signal-chip" data-starter-prompt="${currentPanelTitle}에서 가장 시급한 리스크 3건을 요약해 줘">시급한 리스크 3건 요약</button><button type="button" class="signal-chip" data-starter-prompt="승인 대기 중인 고위험(A3) 항목의 롤백 검증 상태를 알려줘">승인 대기 롤백 검증 확인</button><button type="button" class="signal-chip" data-starter-prompt="미수집·지연 수집기 원인과 연결 방법을 안내해 줘">미수집 지표 연결 안내</button></div></div>`;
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
      appendUserAndAgentTurn(text);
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
    if (t.includes("삭제 감지") || t.includes("resource_deleted")) return "deleted_resource";
    if (p === "hil-queue" || id.startsWith("hil:") || id.startsWith("hil-")) return "hil_approval";
    if (p === "incidents" || id.startsWith("inc:") || id.startsWith("inc-")) return "incident";
    if (p === "code-security" || p === "vulnerability-risk" || id.startsWith("cve-") || id.startsWith("cs-")) return "code_finding";
    if (p === "audit" || p === "trace" || p === "rca" || id.startsWith("audit:") || id.startsWith("audit-")) return "audit_event";
    if (t.includes("azure-monitor-metrics") || t.includes("관측 소스")) return "observer_source";
    return "azure_resource";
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
      delete host.dataset.origLabel;
    }
  }

  function appendUserAndAgentTurn(text, extraOpts) {
    const inner = document.getElementById("chatTranscriptInner");
    const scroller = document.getElementById("chatTranscript");
    const busy = document.getElementById("chatBusyControls");
    if (!inner) return;
    const focusContext = sanitizeClientFocusContext(extraOpts && typeof extraOpts.focusContext === "object" ? extraOpts.focusContext : null);
    setChatFocusIndicator(focusContext);
    const attachedFiles = stagedFile ? [stagedFile] : [];
    stagedFile = null;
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
          selectedNode: currentPanelId || "active-scope",
          busyMode: busyModeVal,
          attachments: attachedFiles,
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
      fetch("/api/v4/chat/messages", {
        method: "POST",
        headers: { "Content-Type": "application/json", Accept: "application/json" },
        body: JSON.stringify({
          message: text,
          session_id: liveChatActiveId || "active",
          panel_id: currentPanelId,
          domain: activeDomain,
          context: `${activeDomainLabel} / ${currentPanelTitle}`,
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
            grounding.innerHTML = `
              <div class="chat-turn-meta"><strong>Bragi</strong><span class="cs-badge tone-live"><span class="cs-dot"></span>로컬 DB 실측</span></div>
              <div class="agent-prose"><p>${escapeShellHtml(answer)}</p></div>
            `;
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
        <div class="chat-turn-meta"><strong>Bragi · 운영 에이전트</strong><span class="cs-badge tone-live"><span class="cs-dot"></span>${chatTier.toUpperCase()} · ${chatMode === "operator" ? "운영자" : "에이전트 토론"}</span></div>
        ${buildRichAgentReplyHtml({
          prose: replyText,
          proposalTitle: `작업 제안 초안 · ${currentPanelTitle} 후속 점검`,
          primaryHref: panelUrl("hil-queue"),
          primaryLabel: "승인 요청 열기 →",
          secondaryHref: panelUrl("audit"),
          secondaryLabel: "감사 원장 보기 →"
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
      window.fdaiV4I18n && typeof window.fdaiV4I18n.t === "function"
        ? window.fdaiV4I18n.t(msg)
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
        <div class="cmd-modal" role="dialog" aria-modal="true" aria-label="전체 메뉴 빠른 이동">
          <div class="cmd-head">
            <svg width="16" height="16" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.6" aria-hidden="true"><circle cx="7" cy="7" r="4.8"/><path d="M10.7 10.7L14 14"/></svg>
            <input type="search" class="cmd-input" id="fdaiCmdInput" placeholder="전체 메뉴에서 이동할 화면 검색 (예: 온톨로지, 승인, GPU, 감사, 설정)..." aria-label="메뉴 빠른 검색">
            <button type="button" class="icon-btn" id="fdaiCmdClose" aria-label="닫기">${ICONS.close}</button>
          </div>
          <div class="cmd-list" id="fdaiCmdList"></div>
          <div class="cmd-foot"><span>↑/↓ 선택 · Enter: 바로 이동 · Esc: 닫기</span><span>채팅 토글: Ctrl+J</span></div>
        </div>
      `;
      document.body.appendChild(bd);
      bd.addEventListener("click", (e) => { if (e.target === bd) bd.hidden = true; });
      document.getElementById("fdaiCmdClose")?.addEventListener("click", () => { bd.hidden = true; });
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
        inp.setAttribute("placeholder", `${allItems.length}개 메뉴 중 이동할 화면 검색 (예: 온톨로지, 승인, GPU, 감사, 설정)...`);
      }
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
        { action: "save-view", label: "> 현재 보기 프리셋 저장 (Saved View)", domLbl: "액션", run: () => {
          if (window.fdaiSavedViews && typeof window.fdaiSavedViews.promptSave === "function") window.fdaiSavedViews.promptSave();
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
        { action: "brief", label: "> 현재 화면 Executive Brief (.md) 내보내기", domLbl: "액션", run: () => {
          if (typeof window.fdaiExportExecutiveBrief === "function") window.fdaiExportExecutiveBrief();
        }},
        { action: "scratchpad", label: "> 운영자 빠른 메모장 열기 (Ctrl+Shift+S)", domLbl: "액션", run: () => {
          if (window.fdaiScratchpad && typeof window.fdaiScratchpad.openModal === "function") window.fdaiScratchpad.openModal();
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
        { action: "war-room", label: "> 온콜 워룸 바 전환 (Ctrl+Shift+W)", domLbl: "액션", run: () => {
          if (window.fdaiWarRoom && typeof window.fdaiWarRoom.toggle === "function") window.fdaiWarRoom.toggle();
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
      const renderList = () => {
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
        activeIdx = 0;
        list.replaceChildren();
        const combinedCount = (isActionMode ? actionMatches.length : matched.length + (q ? actionMatches.length : 0));
        if (!combinedCount) {
          const emptyDiv = document.createElement("div");
          emptyDiv.style.cssText = "padding:16px;text-align:center;color:var(--cs-text-soft);font-size:13px";
          emptyDiv.textContent = "일치하는 메뉴 또는 액션이 없습니다.";
          list.appendChild(emptyDiv);
          return;
        }
        let rowCounter = 0;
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
            btn.addEventListener("mouseenter", () => { activeIdx = idx; syncActiveRow(); });
            btn.addEventListener("click", () => { bd.hidden = true; act.run(); });
            list.appendChild(btn);
          });
        };
        if (isActionMode) {
          appendActionRows(actionMatches);
          return;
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
          btn.addEventListener("mouseenter", () => { activeIdx = idx; syncActiveRow(); });
          btn.addEventListener("click", () => {
            bd.hidden = true;
            if (window.fdaiSavedViews) window.fdaiSavedViews.apply(sv.id);
          });
          list.appendChild(btn);
        });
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
          btn.addEventListener("mouseenter", () => {
            activeIdx = idx;
            syncActiveRow();
          });
          btn.addEventListener("click", () => {
            bd.hidden = true;
            if (x.id) navigatePanel(x.id, false);
            else if (x.file) location.href = x.file;
          });
          list.appendChild(btn);
        });
        if (q && actionMatches.length) appendActionRows(actionMatches);
      };
      inp?.addEventListener("input", renderList);
      inp?.addEventListener("keydown", (e) => {
        if (e.key === "ArrowDown") {
          e.preventDefault();
          activeIdx += 1;
          syncActiveRow();
        } else if (e.key === "ArrowUp") {
          e.preventDefault();
          activeIdx = Math.max(0, activeIdx - 1);
          syncActiveRow();
        } else if (e.key === "Enter") {
          e.preventDefault();
          const rows = document.querySelectorAll("#fdaiCmdList .cmd-row");
          const target = rows[activeIdx] || rows[0];
          if (target) target.click();
        }
      });
      renderList();
    }
    bd.hidden = false;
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
      const ver = window.__FDAI_V4_BOOTSTRAP__?.assetVersions?.chatEngine;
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
    chatOpen = typeof forceState === "boolean" ? forceState : !chatOpen;
    if (chatOpen) {
      closeFloatingDrawer();
      ensureChatEngineLoaded();
    }
    if (!chatOpen) { chatFullscreen = false; dockHistoryOpen = false; }
    syncChatVisibility();
    syncShellChatUrl();
    if (chatOpen) window.setTimeout(() => document.getElementById("chatInput")?.focus(), 40);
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
    "dashboard-v2", "trace", "rca",
    "code-security", "vulnerability-risk", "configuration-baselines",
    "skills", "capabilities", "documents", "provision", "settings-provision"
  ]);
  const READABLE_PANELS = new Set([
    "settings-general", "settings-environment", "settings-provision", "settings-models", "settings-runtime",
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
      wrap.innerHTML = `<button type="button" class="page-help-btn" id="fdaiPageHelpBtn" aria-label="화면 설명 보기" aria-expanded="false">?</button><div class="page-help-pop" id="fdaiPageHelpPop" role="note" hidden></div>`;
      const h2 = copy.querySelector(".page-breadcrumb");
      if (h2) h2.insertAdjacentElement("afterend", wrap);
      else copy.appendChild(wrap);
      const btn = wrap.querySelector("#fdaiPageHelpBtn");
      const pop = wrap.querySelector("#fdaiPageHelpPop");
      btn?.addEventListener("click", (e) => {
        e.stopPropagation();
        const next = pop.hidden;
        pop.hidden = !next;
        btn.setAttribute("aria-expanded", String(next));
      });
      document.addEventListener("click", (e) => {
        if (pop && !pop.hidden && !wrap.contains(e.target)) {
          pop.hidden = true;
          btn?.setAttribute("aria-expanded", "false");
        }
      });
      document.addEventListener("keydown", (e) => {
        if (e.key === "Escape" && pop && !pop.hidden) {
          pop.hidden = true;
          btn?.setAttribute("aria-expanded", "false");
          btn?.focus();
        }
      });
    }
    const pop = wrap.querySelector("#fdaiPageHelpPop");
    if (pop && summaryText) pop.textContent = summaryText;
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
  function openDrawerFrom(el, openOpts) {
    if (chatOpen) toggleChatSidebar(false);
    const bd = document.getElementById("fdaiDrawerBackdrop");
    const drawerWasOpen = Boolean(bd && !bd.hidden);
    const prevDrawerItemId = activeDrawerItemId;
    // Keep the original trigger when the open panel only switches items, so focus returns to it.
    if (!drawerWasOpen || !bd.contains(el)) lastDrawerTrigger = el;
    const t = document.getElementById("fdaiDrawerTitle");
    const m = document.getElementById("fdaiDrawerMeta");
    const b = document.getElementById("fdaiDrawerBody");
    const f = document.getElementById("fdaiDrawerFacts");
    const foot = bd?.querySelector(".drawer-foot");
    const escD = escapeShellHtml;

    const tD = (v) =>
      v && window.fdaiV4I18n && typeof window.fdaiV4I18n.t === "function"
        ? window.fdaiV4I18n.t(String(v))
        : String(v ?? "");
    const rawTitle = tD(el.getAttribute("data-drawer-title") || "상세 보기");
    const rawMeta = tD(el.getAttribute("data-drawer-meta") || "");
    const rawBody = tD(el.getAttribute("data-drawer-body") || "");
    const rawBadge = tD(el.getAttribute("data-drawer-badge") || "");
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
      const primaryRows = [];
      const autoTechRows = [...techPairs];
      pairs.forEach(([k, v]) => {
        const isTechKey = /식별자|원본|해시|sha256|시퀀스|키|ID|URI|ARN|ARM/i.test(k);
        if (isTechKey && !rawTech) autoTechRows.push([k, v]);
        else primaryRows.push([k, v]);
      });

      const gridHtml = primaryRows.length
        ? `<div class="drawer-kv-grid" data-drawer-block="facts">${primaryRows.map(([k, v]) => `
            <div class="drawer-kv-cell">
              <dt>${escD(tD(k))}</dt>
              <dd>${escD(tD(v) || "-")}</dd>
            </div>`).join("")}</div>`
        : "";

      const techHtml = autoTechRows.length
        ? `<details class="drawer-tech-details" data-drawer-block="evidence">
            <summary><span>${escD(tD(`기술 상세 (${autoTechRows.length}개 항목)`))}</span><span class="drawer-tech-hint">${escD(tD("펼쳐서 확인"))}</span></summary>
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

  // Return focus to the element that opened the panel. Live refreshes re-render rows, so when the
  // original trigger is detached or hidden, fall back to the visible element for the same item.
  function restoreDrawerTriggerFocus(itemId) {
    const isUsable = (el) => Boolean(el && el.isConnected && typeof el.getClientRects === "function" && el.getClientRects().length > 0);
    let target = isUsable(lastDrawerTrigger) ? lastDrawerTrigger : null;
    if (!target && itemId) {
      const bd = document.getElementById("fdaiDrawerBackdrop");
      target = Array.from(document.querySelectorAll("[data-drawer-item-id]")).find((el) =>
        el.getAttribute("data-drawer-item-id") === itemId && isUsable(el) && !(bd && bd.contains(el))) || null;
    }
    if (target && typeof target.focus === "function") target.focus();
  }

  function wirePageInteractions() {
    // Every domain template ships its own drawer markup; one name for the close control everywhere.
    document.querySelectorAll("#fdaiDrawerClose, #fdaiFloatDrawerClose").forEach((b) => b.setAttribute("aria-label", DETAIL_CLOSE_LABEL));
    document.querySelectorAll("[data-toggle-explorer]").forEach((b) => b.addEventListener("click", toggleExplorer));
    document.querySelectorAll("[data-jump-panel]").forEach((b) => {
      b.addEventListener("click", () => {
        const pid = b.getAttribute("data-jump-panel");
        if (pid) navigatePanel(pid, false);
      });
    });
    document.querySelectorAll("[data-hub-trigger]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const hub = btn.getAttribute("data-hub-trigger");
        if (hub) navigatePanel(hub, false);
      });
    });
    document.querySelectorAll("[data-panel-tab]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const pid = btn.getAttribute("data-panel-tab");
        if (pid) navigatePanel(pid, false);
      });
    });
    // Chart modes, time window, pause, series filters, hover tips
    document.querySelectorAll("[data-chart-mode]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const card = btn.closest(".chart-panel");
        const mode = btn.getAttribute("data-chart-mode");
        if (!card || !mode) return;
        card.querySelectorAll("[data-chart-mode]").forEach((b) => {
          const on = b === btn;
          b.classList.toggle("is-active", on);
          b.setAttribute("aria-selected", String(on));
        });
        card.querySelectorAll("[data-chart-view]").forEach((box) => {
          box.hidden = box.getAttribute("data-chart-view") !== mode;
        });
      });
    });
    const WIN_SUMMARY = {
      "15m": "표본 15m: 412건 (자동 처리 330 · SRE 42 · 보안 28 · 사람 알림 12)",
      "1h": "표본 1h: 1,648건 (자동 처리 1,340 · SRE 164 · 보안 102 · 사람 알림 42)",
      "24h": "표본 24h: 38,420건 (자동 처리 37,910 · SRE 312 · 보안 146 · 사람 알림 52)"
    };
    document.querySelectorAll("[data-chart-win]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const card = btn.closest(".chart-panel");
        const win = btn.getAttribute("data-chart-win") || "15m";
        if (!card) return;
        card.querySelectorAll("[data-chart-win]").forEach((b) => {
          const on = b === btn;
          b.classList.toggle("is-active", on);
          b.setAttribute("aria-pressed", String(on));
        });
        const sum = card.querySelector("[data-chart-summary]");
        if (sum) sum.textContent = WIN_SUMMARY[win] || WIN_SUMMARY["15m"];
      });
    });
    document.querySelectorAll("[data-chart-pause]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const paused = btn.getAttribute("aria-pressed") === "true";
        const next = !paused;
        btn.setAttribute("aria-pressed", String(next));
        btn.textContent = next ? "재개" : "일시정지";
        const badge = btn.closest(".chart-panel")?.querySelector("[data-stream-badge]");
        if (badge) {
          badge.className = `cs-badge ${next ? "tone-sre" : "tone-live"}`;
          badge.innerHTML = `<span class="cs-dot"></span>${next ? "일시정지" : "LIVE"}`;
        }
      });
    });
    document.querySelectorAll("[data-series-toggle]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const next = btn.getAttribute("aria-pressed") !== "true";
        btn.setAttribute("aria-pressed", String(next));
        const key = btn.getAttribute("data-series-toggle");
        const grp = btn.closest(".chart-panel")?.querySelector(`[data-series-group="${key}"]`);
        if (grp) grp.style.display = next ? "" : "none";
      });
    });
    document.querySelectorAll("[data-tip-text]").forEach((pt) => {
      const show = () => {
        const tip = pt.closest(".chart-box")?.querySelector("[data-chart-tip]");
        if (tip) tip.textContent = pt.getAttribute("data-tip-text") || "";
      };
      pt.addEventListener("mouseenter", show);
      pt.addEventListener("focus", show);
    });
    // Subscription filter + table search/clear/status + empty state
    document.querySelectorAll("[data-sub-filter]").forEach((sel) => {
      sel.addEventListener("change", () => {
        const val = sel.value;
        const badge = document.getElementById("chatCtxBadge");
        if (badge) badge.textContent = val === "all" ? currentPanelTitle : `${currentPanelTitle} · ${val}`;
      });
    });
    document.querySelectorAll("[data-table-search], [data-table-status]").forEach((ctrl) => {
      const applyFilter = () => {
        const tblId = ctrl.getAttribute("data-table-search") || ctrl.getAttribute("data-table-status");
        const tbl = document.getElementById(tblId);
        if (!tbl) return;
        const inp = document.querySelector(`[data-table-search="${tblId}"]`);
        const clr = document.querySelector(`[data-clear-search="${tblId}"]`);
        const q = (inp?.value || "").trim().toLowerCase();
        if (clr) clr.hidden = !q;
        const st = document.querySelector(`[data-table-status="${tblId}"]`)?.value || "all";
        let visible = 0;
        tbl.querySelectorAll("tbody tr:not(.empty-row)").forEach((tr) => {
          const ok = (!q || (tr.textContent || "").toLowerCase().includes(q))
            && (st === "all" || tr.getAttribute("data-row-tone") === st);
          tr.hidden = !ok;
          if (ok) visible += 1;
        });
        const emptyRow = tbl.querySelector(`[data-empty-row="${tblId}"]`);
        if (emptyRow) emptyRow.hidden = visible > 0;
      };
      ctrl.addEventListener("input", applyFilter);
      ctrl.addEventListener("change", applyFilter);
    });
    document.querySelectorAll("[data-clear-search]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const tblId = btn.getAttribute("data-clear-search");
        const inp = document.querySelector(`[data-table-search="${tblId}"]`);
        if (inp) { inp.value = ""; inp.dispatchEvent(new Event("input")); inp.focus(); }
      });
    });
    // Settings switches + dirty bar, hop depth, copy button
    document.querySelectorAll("[data-switch-toggle]").forEach((sw) => {
      sw.addEventListener("click", () => {
        const on = sw.getAttribute("aria-checked") === "true";
        sw.setAttribute("aria-checked", String(!on));
        const bar = sw.closest(".surface-card")?.querySelector("[data-dirty-bar]");
        if (bar) bar.hidden = false;
      });
    });
    document.querySelectorAll("[data-setting-control]").forEach((el) => {
      el.addEventListener("change", () => {
        const bar = el.closest(".surface-card")?.querySelector("[data-dirty-bar]");
        if (bar) bar.hidden = false;
      });
    });
    document.querySelectorAll("[data-dirty-reset], [data-dirty-save]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const bar = btn.closest("[data-dirty-bar]");
        if (bar) bar.hidden = true;
      });
    });
    document.querySelectorAll("[data-hop-depth]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const grp = btn.closest(".seg-group");
        grp?.querySelectorAll("[data-hop-depth]").forEach((b) => {
          const on = b === btn;
          b.classList.toggle("is-active", on);
          b.setAttribute("aria-pressed", String(on));
        });
      });
    });
    document.querySelectorAll("[data-copy-text]").forEach((btn) => {
      btn.addEventListener("click", () => {
        navigator.clipboard?.writeText(btn.getAttribute("data-copy-text") || "").catch(() => {});
        const orig = btn.textContent;
        btn.textContent = "복사됨";
        window.setTimeout(() => { btn.textContent = orig; }, 1200);
      });
    });
    // Detail drawer (delegated click + Enter/Space keyboard access — supports dynamic tables & cards)
    document.addEventListener("click", (e) => {
      if (!(e.target instanceof Element)) return;
      const el = e.target.closest("[data-drawer-title]");
      if (!el) return;
      openDrawerFrom(el, { userGesture: isUserOpenEvent(e) });
    });
    document.addEventListener("keydown", (e) => {
      if (e.key !== "Enter" && e.key !== " ") return;
      if (!(e.target instanceof Element)) return;
      const el = e.target.closest("[data-drawer-title]");
      if (!el || el.tagName === "BUTTON" || el.tagName === "A") return;
      e.preventDefault();
      openDrawerFrom(el, { userGesture: isUserOpenEvent(e) });
    });
    document.getElementById("fdaiDrawerClose")?.addEventListener("click", () => closeDrawer({ viaUi: true }));
    document.getElementById("fdaiDrawerDismiss")?.addEventListener("click", () => closeDrawer({ viaUi: true }));
    document.getElementById("fdaiDrawerBackdrop")?.addEventListener("click", (e) => {
      if (e.target === e.currentTarget) closeDrawer({ viaUi: true });
    });
    document.getElementById("fdaiDrawerAskChat")?.addEventListener("click", () => {
      const t = document.getElementById("fdaiDrawerTitle")?.textContent || currentPanelTitle;
      closeDrawer();
      toggleChatSidebar(true);
      appendUserAndAgentTurn(`${t} 항목의 상세 자료와 권장 조치를 분석해 줘.`);
    });
    document.querySelectorAll("[data-open-chat-context]").forEach((b) => b.addEventListener("click", () => toggleChatSidebar(true)));
    document.querySelectorAll("[data-open-chat-dock]").forEach((b) => b.addEventListener("click", () => setChatFullscreen(false)));
    document.querySelectorAll("[data-open-chat-fullscreen]").forEach((b) => b.addEventListener("click", () => setChatFullscreen(true)));

    // v3 Luxury Workbench Interactions
    // 1) 3-Pane Master-Detail selection & combined AND search + filter chips + approval validation
    document.querySelectorAll("[data-wb-root]").forEach((wb) => {
      const items = Array.from(wb.querySelectorAll("[data-wb-item]"));
      let curFilter = "all";
      const applyWbFilter = () => {
        const q = (wb.querySelector("[data-wb-search]")?.value || "").trim().toLowerCase();
        let vis = 0;
        items.forEach((it) => {
          const ok = (curFilter === "all" || it.getAttribute("data-wb-tone") === curFilter)
            && (!q || (it.textContent || "").toLowerCase().includes(q));
          it.hidden = !ok;
          if (ok) vis += 1;
        });
        const empty = wb.querySelector("[data-wb-empty]");
        if (empty) empty.hidden = vis > 0;
      };
      items.forEach((btn) => {
        btn.addEventListener("click", () => {
          items.forEach((x) => x.classList.toggle("is-active", x === btn));
          const t = wb.querySelector("[data-wb-detail-title]");
          const sub = wb.querySelector("[data-wb-detail-sub]");
          const bodyEl = wb.querySelector("[data-wb-detail-body]");
          const badge = wb.querySelector("[data-wb-detail-badge]");
          const aiSum = wb.querySelector("[data-wb-ai-summary]");
          const kvTarget = wb.querySelector("[data-wb-kv-target]");
          const kvTime = wb.querySelector("[data-wb-kv-time]");
          const diffDel = wb.querySelector("[data-wb-diff-before]");
          const diffAdd = wb.querySelector("[data-wb-diff-after]");
          const tlEl = wb.querySelector("[data-wb-timeline]");
          const trEl = wb.querySelector("[data-wb-transcript]");
          const name = btn.getAttribute("data-wb-title") || "";
          const detail = btn.getAttribute("data-wb-body") || "";
          const ts = btn.getAttribute("data-wb-time") || "";
          if (t) t.textContent = name;
          if (sub) sub.textContent = btn.getAttribute("data-wb-sub") || "";
          if (bodyEl) bodyEl.textContent = detail;
          if (badge) {
            badge.className = `cs-badge tone-${btn.getAttribute("data-wb-tone") || "live"}`;
            badge.innerHTML = `<span class="cs-dot"></span>${btn.getAttribute("data-wb-status") || ""}`;
          }
          if (aiSum) aiSum.textContent = btn.getAttribute("data-wb-ai") || "";
          if (kvTarget) kvTarget.textContent = name;
          if (kvTime) kvTime.textContent = ts;
          if (diffDel) diffDel.textContent = `- 대상: ${name} (현재 운영 기준)`;
          if (diffAdd) diffAdd.textContent = `+ 제안: ${detail}`;
          if (tlEl) tlEl.innerHTML = `<div class="insp-kv"><span>${ts} · Heimdall</span><strong>${name} 이상 신호 감지 및 근거 수집</strong></div><div class="insp-kv"><span>${ts} · Forseti</span><strong>${detail}</strong></div>`;
          if (trEl) trEl.innerHTML = `<div class="chat-turn-user"><div class="chat-bubble-user">${name} 관련 상세 근거와 처리 상태를 알려줘.</div></div><div class="chat-turn-agent" style="margin-top:8px"><div class="agent-prose"><p><mark>${name}</mark> 분석 결과: ${detail}. 감사 원장 대조 및 정책 위반 0건 확인 완료.</p></div></div>`;
        });
        btn.addEventListener("keydown", (e) => {
          if (e.key !== "ArrowDown" && e.key !== "ArrowUp") return;
          e.preventDefault();
          const vis = items.filter((x) => !x.hidden);
          const idx = vis.indexOf(btn);
          const next = vis[e.key === "ArrowDown" ? Math.min(vis.length - 1, idx + 1) : Math.max(0, idx - 1)];
          if (next) { next.focus(); next.click(); }
        });
      });
      wb.querySelectorAll("[data-wb-filter]").forEach((chip) => {
        chip.addEventListener("click", () => {
          curFilter = chip.getAttribute("data-wb-filter") || "all";
          wb.querySelectorAll("[data-wb-filter]").forEach((c) => c.classList.toggle("is-active", c === chip));
          applyWbFilter();
        });
      });
      wb.querySelector("[data-wb-search]")?.addEventListener("input", applyWbFilter);
      wb.querySelector("[data-wb-reset]")?.addEventListener("click", () => {
        curFilter = "all";
        const inp = wb.querySelector("[data-wb-search]");
        if (inp) inp.value = "";
        wb.querySelectorAll("[data-wb-filter]").forEach((c) => c.classList.toggle("is-active", c.getAttribute("data-wb-filter") === "all"));
        applyWbFilter();
      });
      // Approval/Reject reason validation + live char count
      const reasonEl = wb.querySelector("[data-approval-reason]");
      const countEl = wb.querySelector("[data-approval-count]");
      reasonEl?.addEventListener("input", () => {
        if (countEl) countEl.textContent = `${reasonEl.value.length} / 2000`;
      });
      wb.querySelectorAll("[data-approval-action]").forEach((ab) => {
        ab.addEventListener("click", () => {
          const act = ab.getAttribute("data-approval-action");
          const txt = (reasonEl?.value || "").trim();
          if (!txt) {
            showToast("사유를 1자 이상 입력해야 기록할 수 있습니다 (미입력 시 자동 거부).");
            reasonEl?.focus();
            return;
          }
          showToast(`${act === "approve" ? "승인" : "거절"} 사유 검증 완료 (시안 모드 · 실제 Azure 변경 미실행)`);
        });
      });
    });

    // 2) Interactive Graph & Ontology 4-View switcher + node inspector
    document.querySelectorAll("[data-graph-wb]").forEach((gwb) => {
      gwb.querySelectorAll("[data-graph-view-btn]").forEach((btn) => {
        btn.addEventListener("click", () => {
          const v = btn.getAttribute("data-graph-view-btn");
          gwb.querySelectorAll("[data-graph-view-btn]").forEach((b) => {
            const on = b === btn;
            b.classList.toggle("is-active", on);
            b.setAttribute("aria-selected", String(on));
          });
          const ontoGrid = gwb.querySelector("[data-onto-grid]");
          if (ontoGrid) ontoGrid.hidden = (v === "knowledge" || v === "lineage");
          gwb.querySelectorAll("[data-tree-mode]").forEach((tm) => {
            const want = v === "lineage" ? "lineage" : "instance";
            tm.hidden = tm.getAttribute("data-tree-mode") !== want;
          });
          gwb.querySelectorAll("[data-graph-view-pane]").forEach((p) => {
            p.hidden = p.getAttribute("data-graph-view-pane") !== v;
          });
        });
      });
      // Live 1-Hop / 2-Hop / 3-Hop selector for Blast Radius
      gwb.querySelectorAll("[data-hop-btn]").forEach((hb) => {
        hb.addEventListener("click", () => {
          const hop = parseInt(hb.getAttribute("data-hop-btn") || "1", 10);
          gwb.querySelectorAll("[data-hop-btn]").forEach((b) => {
            const on = b === hb;
            b.classList.toggle("is-active", on);
            b.setAttribute("aria-pressed", String(on));
          });
          gwb.querySelectorAll("[data-hop-ring]").forEach((el) => {
            const r = parseInt(el.getAttribute("data-hop-ring") || "1", 10);
            el.style.opacity = r <= hop ? "1" : "0.22";
          });
          showToast(`${hop}-Hop 영향 반경 시뮬레이션 표시 중`);
        });
      });
      const selectNode = (el) => {
        gwb.querySelectorAll("[data-gnode-name]").forEach((n) => n.classList.toggle("is-selected", n === el));
        gwb.querySelectorAll(".tree-node-btn").forEach((n) => n.classList.toggle("is-active", n === el));
        const nameEl = gwb.querySelector("[data-ginsp-name]");
        const typeEl = gwb.querySelector("[data-ginsp-type]");
        const statusEl = gwb.querySelector("[data-ginsp-status]");
        const lineageEl = gwb.querySelector("[data-ginsp-lineage]");
        const noteEl = gwb.querySelector("[data-ginsp-note]");
        if (nameEl) nameEl.textContent = el.getAttribute("data-gnode-name") || "";
        if (typeEl) typeEl.textContent = el.getAttribute("data-gnode-type") || "";
        if (statusEl) statusEl.textContent = el.getAttribute("data-gnode-status") || "";
        if (lineageEl) lineageEl.textContent = el.getAttribute("data-gnode-lineage") || "";
        if (noteEl) noteEl.textContent = el.getAttribute("data-gnode-note") || "";
        const cSum = document.getElementById("chatInspSummary");
        if (cSum) cSum.textContent = `선택 리소스(${el.getAttribute("data-gnode-name") || ""}): ${el.getAttribute("data-gnode-note") || ""}`;
        // Highlight connected SVG edges when clicking a resource node with data-gnode-id
        const nid = el.getAttribute("data-gnode-id");
        const stage = el.closest(".svg-graph-stage");
        if (nid && stage) {
          stage.classList.add("has-focus");
          const connectedIds = new Set([nid]);
          stage.querySelectorAll(".svg-edge-group").forEach((eg) => {
            const s = eg.getAttribute("data-edge-src");
            const t = eg.getAttribute("data-edge-dst");
            const hit = s === nid || t === nid;
            eg.classList.toggle("is-connected", hit);
            if (hit) { if (s) connectedIds.add(s); if (t) connectedIds.add(t); }
          });
          stage.querySelectorAll(".graph-node[data-gnode-id]").forEach((gn) => {
            gn.classList.toggle("is-connected", connectedIds.has(gn.getAttribute("data-gnode-id")));
          });
        }
      };
      gwb.addEventListener("click", (e) => {
        const target = e.target && e.target.closest ? e.target.closest(".graph-node[data-gnode-name], .tree-node-btn[data-gnode-name]") : null;
        if (target && gwb.contains(target)) {
          selectNode(target);
          gwb.dispatchEvent(new CustomEvent("fdai:graph-node-select", {
            bubbles: true,
            detail: {
              id: target.getAttribute("data-gnode-id") || "",
              name: target.getAttribute("data-gnode-name") || "",
              type: target.getAttribute("data-gnode-type") || "",
              element: target
            }
          }));
        }
      });
      gwb.addEventListener("keydown", (e) => {
        if (e.key !== "Enter" && e.key !== " ") return;
        const target = e.target && e.target.closest ? e.target.closest(".graph-node[data-gnode-name], .tree-node-btn[data-gnode-name]") : null;
        if (target && gwb.contains(target)) {
          e.preventDefault();
          selectNode(target);
          gwb.dispatchEvent(new CustomEvent("fdai:graph-node-select", {
            bubbles: true,
            detail: {
              id: target.getAttribute("data-gnode-id") || "",
              name: target.getAttribute("data-gnode-name") || "",
              type: target.getAttribute("data-gnode-type") || "",
              element: target
            }
          }));
        }
      });
      // Live SVG edge-kind filter checkboxes & Zoom controls
      gwb.querySelectorAll("[data-svg-edge-filter]").forEach((cb) => {
        cb.addEventListener("change", () => {
          const k = cb.getAttribute("data-svg-edge-filter");
          gwb.querySelectorAll(`.svg-edge-group[data-edge-kind="${k}"]`).forEach((eg) => {
            eg.style.display = cb.checked ? "" : "none";
          });
        });
      });
      gwb.querySelectorAll("[data-svg-zoom]").forEach((zbtn) => {
        zbtn.addEventListener("click", () => {
          const stage = zbtn.closest("[data-graph-view-pane]")?.querySelector(".svg-graph-stage") || gwb.querySelector(".svg-graph-stage");
          const svg = stage?.querySelector("svg");
          if (!svg) return;
          const act = zbtn.getAttribute("data-svg-zoom");
          let cur = parseFloat(svg.getAttribute("data-zoom") || "1");
          if (act === "in") cur = Math.min(1.6, cur + 0.15);
          else if (act === "out") cur = Math.max(0.75, cur - 0.15);
          else {
            cur = 1;
            stage.classList.remove("has-focus");
          }
          svg.setAttribute("data-zoom", cur.toFixed(2));
          const vbW = parseFloat(svg.getAttribute("data-orig-vbw") || "920");
          const vbH = parseFloat(svg.getAttribute("data-orig-vbh") || "440");
          const cap = 1.10 * cur;
          svg.style.maxWidth = `${Math.round(vbW * cap)}px`;
          svg.style.maxHeight = `${Math.round(vbH * cap)}px`;
          svg.style.width = cur > 1 ? `${Math.round(vbW * cap)}px` : "100%";
        });
      });
    });

    // 3) Waterfall span selection <-> bidirectional Data Lineage highlight
    document.querySelectorAll("[data-wf-root]").forEach((wfr) => {
      const highlightStep = (step) => {
        wfr.querySelectorAll("[data-lineage-step]").forEach((el) => {
          el.classList.toggle("is-active", el.getAttribute("data-lineage-step") === step);
        });
      };
      wfr.querySelectorAll("[data-wf-span]").forEach((row) => {
        row.addEventListener("click", () => {
          wfr.querySelectorAll("[data-wf-span]").forEach((r) => r.classList.toggle("is-active", r === row));
          const title = wfr.querySelector("[data-wf-sel-title]");
          const meta = wfr.querySelector("[data-wf-sel-meta]");
          const bodyEl = wfr.querySelector("[data-wf-sel-body]");
          if (title) title.textContent = row.getAttribute("data-wf-title") || "";
          if (meta) meta.textContent = row.getAttribute("data-wf-meta") || "";
          if (bodyEl) bodyEl.textContent = row.getAttribute("data-wf-body") || "";
          highlightStep(row.getAttribute("data-wf-step") || "");
        });
      });
      wfr.querySelectorAll("[data-lineage-step]").forEach((ls) => {
        ls.addEventListener("click", () => {
          const step = ls.getAttribute("data-lineage-step") || "";
          const match = wfr.querySelector(`[data-wf-step="${step}"]`);
          if (match) match.click();
        });
      });
    });

    // 3b) Interactive Handover Checkboxes, Heatmap cell readout, Export/Copy toast, Settings snapshot restore
    document.querySelectorAll("[data-handover-check]").forEach((cb) => {
      cb.addEventListener("change", () => {
        cb.closest(".check-row")?.classList.toggle("is-done", cb.checked);
        const root = cb.closest("[data-handover-list]");
        if (!root) return;
        const all = root.querySelectorAll("[data-handover-check]");
        const done = Array.from(all).filter((x) => x.checked).length;
        const prog = root.querySelector("[data-handover-progress]");
        if (prog) prog.textContent = `${done} / ${all.length} 완료`;
        showToast(`인수인계 체크리스트 업데이트 (${done}/${all.length} 완료)`);
      });
    });
    document.querySelectorAll(".hm-cell[data-hm-info]").forEach((cell) => {
      const show = () => {
        const out = cell.closest(".surface-card")?.querySelector("[data-hm-readout]");
        if (out) out.textContent = cell.getAttribute("data-hm-info") || "";
      };
      cell.addEventListener("mouseenter", show);
      cell.addEventListener("click", show);
    });
    document.querySelectorAll("[data-toast-msg]").forEach((btn) => {
      btn.addEventListener("click", () => showToast(btn.getAttribute("data-toast-msg") || "완료되었습니다."));
    });
    document.querySelectorAll("[data-setting-control]").forEach((ctrl) => {
      if (!ctrl.hasAttribute("data-initial-val")) ctrl.setAttribute("data-initial-val", ctrl.value);
      ctrl.addEventListener("change", () => {
        const bar = ctrl.closest(".settings-body")?.querySelector("[data-dirty-bar]");
        if (bar) bar.hidden = false;
      });
    });
    document.querySelectorAll("[data-dirty-reset]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const body = btn.closest(".settings-body");
        body?.querySelectorAll("[data-setting-control]").forEach((c) => {
          c.value = c.getAttribute("data-initial-val") || c.value;
        });
        body?.querySelectorAll("[data-switch-toggle]").forEach((sw) => {
          const orig = sw.getAttribute("data-initial-checked") || "true";
          sw.setAttribute("aria-checked", orig);
        });
        const bar = body?.querySelector("[data-dirty-bar]");
        if (bar) bar.hidden = true;
        showToast("변경 사항을 원래 설정으로 되돌렸습니다.");
      });
    });
    document.querySelectorAll("[data-dirty-save]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const bar = btn.closest("[data-dirty-bar]");
        if (bar) bar.hidden = true;
        showToast("설정 변경 사항이 저장되었습니다 (시안 모드 · 실제 운영 미반영).");
      });
    });

    // 4) Faceted rail table filtering
    document.querySelectorAll("[data-facet-root]").forEach((fr) => {
      fr.querySelectorAll("[data-facet-tone]").forEach((btn) => {
        btn.addEventListener("click", () => {
          const tone = btn.getAttribute("data-facet-tone") || "all";
          fr.querySelectorAll("[data-facet-tone]").forEach((b) => b.classList.toggle("is-active", b === btn));
          fr.querySelectorAll("tbody tr:not(.empty-row)").forEach((tr) => {
            tr.hidden = tone !== "all" && tr.getAttribute("data-row-tone") !== tone;
          });
        });
      });
    });

    // 5) Kanban / Schedule view switcher & Chaos trigger feedback
    document.querySelectorAll("[data-mode-switch-btn]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const grp = btn.closest("[data-mode-switch-root]");
        const key = btn.getAttribute("data-mode-switch-btn");
        if (!grp) return;
        grp.querySelectorAll("[data-mode-switch-btn]").forEach((b) => {
          const on = b === btn;
          b.classList.toggle("is-active", on);
          b.setAttribute("aria-pressed", String(on));
        });
        grp.querySelectorAll("[data-mode-switch-pane]").forEach((p) => {
          p.hidden = p.getAttribute("data-mode-switch-pane") !== key;
        });
      });
    });
    document.querySelectorAll("[data-chaos-btn]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const out = btn.closest(".surface-card")?.querySelector("[data-chaos-status]");
        if (out) out.textContent = `시뮬레이션 실행됨: ${btn.getAttribute("data-chaos-btn")} (개발 전용 격리 범위 · 운영 무영향)`;
        showToast(btn.getAttribute("data-chaos-btn") || "시뮬레이션 실행 완료");
      });
    });
    document.querySelectorAll("[data-rca-toggle-excluded]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const grp = btn.closest(".surface-card")?.querySelector("[data-rca-excluded-group]");
        if (!grp) return;
        const nextHidden = !grp.hidden;
        grp.hidden = nextHidden;
        btn.textContent = nextHidden ? "원인 제외 이벤트 펼치기 (2)" : "원인 제외 이벤트 접기";
      });
    });
    document.querySelectorAll("[data-yaml-toggle]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const box = btn.closest(".graph-wb")?.querySelector("[data-yaml-preview]");
        if (box) box.hidden = !box.hidden;
      });
    });
    document.querySelectorAll("[data-settings-scope]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const sc = btn.getAttribute("data-settings-scope");
        document.querySelectorAll("[data-settings-scope]").forEach((b) => b.classList.toggle("is-active", b === btn));
        const targetId = sc === "labs" ? "labs" : "settings-general";
        navigatePanel(targetId, false);
      });
    });

    initOntologyKnowledgeGraph();
  }

  // Exact reusable HTML5 Canvas 2D Community Knowledge Graph engine matching Console Web (`ontology-knowledge-graph.renderer.ts`)
  function initOntologyKnowledgeGraph() {
    const canvas = document.getElementById("fdaiOntologyKgCanvas");
    const viewport = document.getElementById("fdaiOntologyKgViewport");
    if (!canvas || !viewport) return;
    const ctx = canvas.getContext("2d");
    if (!ctx) return;

    const NODE_STYLES = {
      object_type: { label: "ObjectType", fill: "#44688e" },
      interface_type: { label: "InterfaceType", fill: "#57758f" },
      function_type: { label: "FunctionType", fill: "#9b7048" },
      resource_type: { label: "ResourceType", fill: "#4f847e" },
      rule: { label: "Rule", fill: "#7b6c9c" },
      action_type: { label: "ActionType", fill: "#bc7449" },
      workflow: { label: "Workflow", fill: "#a58a4a" },
      agent: { label: "Agent", fill: "#5e8259" },
      signal_type: { label: "SignalType", fill: "#a65d67" },
      property: { label: "Property", fill: "#6e747b" }
    };
    const NODE_GLYPHS = {
      object_type: "O",
      resource_type: "R",
      agent: "A",
      rule: "G",
      action_type: "X",
      workflow: "W",
      signal_type: "S",
      function_type: "f",
      interface_type: "I",
      property: "P"
    };
    function drawCrispRoundRect(c, x, y, w, h, r) {
      const rx = Math.round(x) + 0.5;
      const ry = Math.round(y) + 0.5;
      const rw = Math.round(w);
      const rh = Math.round(h);
      const rr = Math.min(r, rw / 2, rh / 2);
      c.beginPath();
      c.moveTo(rx + rr, ry);
      c.arcTo(rx + rw, ry, rx + rw, ry + rh, rr);
      c.arcTo(rx + rw, ry + rh, rx, ry + rh, rr);
      c.arcTo(rx, ry + rh, rx, ry, rr);
      c.arcTo(rx, ry, rx + rw, ry, rr);
      c.closePath();
    }
    const EDGE_COLORS = {
      link_type: "#4f847e",
      interface: "#57758f",
      instance_of: "#a5a8ab",
      rule_dispatch: "#6f88a5",
      workflow: "#7b6c9c",
      agent: "#bc7449"
    };

    // 48 canonical FDAI Ontology nodes clustered into 5 real domain communities
    const nodes = [
      // C0: Core ObjectTypes & ResourceTypes (center-left)
      { id: "ot:Resource", label: "Resource", kind: "object_type", community: 0, x: -210, y: -30 },
      { id: "ot:BusinessService", label: "BusinessService", kind: "object_type", community: 0, x: -330, y: -115 },
      { id: "ot:Deployment", label: "Deployment", kind: "object_type", community: 0, x: -340, y: 50 },
      { id: "ot:Incident", label: "Incident", kind: "object_type", community: 0, x: -115, y: -135 },
      { id: "ot:ChangeRecord", label: "ChangeRecord", kind: "object_type", community: 0, x: -245, y: 120 },
      { id: "rt:aks", label: "kubernetes-cluster", kind: "resource_type", community: 0, x: -415, y: -35 },
      { id: "rt:postgres", label: "postgresql-flexible", kind: "resource_type", community: 0, x: -410, y: 110 },
      { id: "rt:keyvault", label: "key-vault", kind: "resource_type", community: 0, x: -310, y: 185 },
      { id: "rt:redis", label: "redis-cache", kind: "resource_type", community: 0, x: -165, y: 185 },
      { id: "if:Observable", label: "ObservableResource", kind: "interface_type", community: 0, x: -255, y: -185 },
      { id: "prop:recorded_state", label: "recorded_state", kind: "property", community: 0, x: -130, y: 75 },
      // C1: 15-Agent Pantheon & Control Loop (top-right)
      { id: "ag:Odin", label: "Odin (Orchestrator)", kind: "agent", community: 1, x: 185, y: -175 },
      { id: "ag:Heimdall", label: "Heimdall (Detect)", kind: "agent", community: 1, x: 55, y: -230 },
      { id: "ag:Forseti", label: "Forseti (Policy)", kind: "agent", community: 1, x: 195, y: -60 },
      { id: "ag:Var", label: "Var (HIL Approval)", kind: "agent", community: 1, x: 320, y: -120 },
      { id: "ag:Thor", label: "Thor (Executor)", kind: "agent", community: 1, x: 350, y: -25 },
      { id: "ag:Vidar", label: "Vidar (Verifier)", kind: "agent", community: 1, x: 265, y: 35 },
      { id: "ag:Muninn", label: "Muninn (Ontology)", kind: "agent", community: 1, x: 65, y: -120 },
      { id: "ag:Saga", label: "Saga (Audit Ledger)", kind: "agent", community: 1, x: 145, y: 20 },
      { id: "ag:Freyr", label: "Freyr (Forecast)", kind: "agent", community: 1, x: 310, y: -230 },
      { id: "ag:Njord", label: "Njord (FinOps)", kind: "agent", community: 1, x: 185, y: -265 },
      // C2: Rules, Policies & Safety Gates (bottom-right)
      { id: "rl:aks_cpu", label: "rule.aks.cpu_saturation", kind: "rule", community: 2, x: 120, y: 155 },
      { id: "rl:pg_pool", label: "rule.pg.pool_exhaustion", kind: "rule", community: 2, x: 260, y: 145 },
      { id: "rl:kv_exp", label: "rule.kv.temp_ip_expiry", kind: "rule", community: 2, x: 365, y: 125 },
      { id: "rl:policy_zero", label: "rule.policy_escape_zero", kind: "rule", community: 2, x: 215, y: 240 },
      { id: "fn:ewma", label: "fn.ewma_horizon_14d", kind: "function_type", community: 2, x: 345, y: 225 },
      { id: "fn:blast", label: "fn.blast_radius_hop", kind: "function_type", community: 2, x: 95, y: 245 },
      { id: "if:RiskGated", label: "RiskGatedAction", kind: "interface_type", community: 2, x: 20, y: 185 },
      // C3: Telemetry, Data Lineage & Signals (top-left)
      { id: "sig:cpu_p95", label: "sig.aks_cpu_p95", kind: "signal_type", community: 3, x: -75, y: -260 },
      { id: "sig:pg_conn", label: "sig.pg_active_conn", kind: "signal_type", community: 3, x: -195, y: -275 },
      { id: "sig:kv_audit", label: "sig.kv_access_drift", kind: "signal_type", community: 3, x: -325, y: -255 },
      { id: "ot:SLO", label: "SLOObjective", kind: "object_type", community: 3, x: -425, y: -175 },
      { id: "ot:Lineage", label: "orders_slo_hourly", kind: "object_type", community: 3, x: -155, y: -195 },
      { id: "prop:freshness", label: "freshness_sec", kind: "property", community: 3, x: -40, y: -195 },
      // C4: ActionTypes & Workflows (bottom-center)
      { id: "act:scale_aks", label: "aks.scale_node_pool", kind: "action_type", community: 4, x: -45, y: 105 },
      { id: "act:pg_pool", label: "pg.adjust_pool_size", kind: "action_type", community: 4, x: -115, y: 255 },
      { id: "act:kv_revoke", label: "kv.revoke_temp_ip", kind: "action_type", community: 4, x: -245, y: 265 },
      { id: "wf:sre_relief", label: "wf.pg_pool_relief", kind: "workflow", community: 4, x: -10, y: 270 },
      { id: "wf:aks_scale", label: "wf.aks_autoscale_gate", kind: "workflow", community: 4, x: -185, y: 315 },
      { id: "ot:AuditReceipt", label: "AuditReceipt (SHA-256)", kind: "object_type", community: 4, x: 45, y: 45 }
    ];

    const edges = [
      { id: "e1", source: "ot:BusinessService", target: "ot:Resource", kind: "link_type", label: "owns" },
      { id: "e2", source: "ot:Deployment", target: "ot:Resource", kind: "link_type", label: "deploys_to" },
      { id: "e3", source: "ot:Incident", target: "ot:Resource", kind: "link_type", label: "affects" },
      { id: "e4", source: "ot:ChangeRecord", target: "ot:Resource", kind: "link_type", label: "modifies" },
      { id: "e5", source: "rt:aks", target: "ot:Resource", kind: "instance_of", label: "instance_of" },
      { id: "e6", source: "rt:postgres", target: "ot:Resource", kind: "instance_of", label: "instance_of" },
      { id: "e7", source: "rt:keyvault", target: "ot:Resource", kind: "instance_of", label: "instance_of" },
      { id: "e8", source: "rt:redis", target: "ot:Resource", kind: "instance_of", label: "instance_of" },
      { id: "e9", source: "rt:aks", target: "rt:postgres", kind: "link_type", label: "depends_on" },
      { id: "e10", source: "rt:aks", target: "rt:redis", kind: "link_type", label: "caches_in" },
      { id: "e11", source: "rt:aks", target: "rt:keyvault", kind: "link_type", label: "reads_secret" },
      { id: "e12", source: "ot:Resource", target: "if:Observable", kind: "interface", label: "implements" },
      { id: "e13", source: "ot:Resource", target: "prop:recorded_state", kind: "link_type", label: "has_property" },
      { id: "e14", source: "ot:Resource", target: "ot:Resource", kind: "link_type", label: "depends_on" },
      { id: "e15", source: "ot:BusinessService", target: "ot:SLO", kind: "link_type", label: "measured_by" },
      { id: "e16", source: "sig:cpu_p95", target: "ot:Lineage", kind: "link_type", label: "feeds" },
      { id: "e17", source: "sig:pg_conn", target: "ot:Lineage", kind: "link_type", label: "feeds" },
      { id: "e18", source: "sig:kv_audit", target: "ot:Incident", kind: "link_type", label: "triggers" },
      { id: "e19", source: "ot:Lineage", target: "ot:SLO", kind: "link_type", label: "computes" },
      { id: "e20", source: "ot:Lineage", target: "prop:freshness", kind: "link_type", label: "tracks" },
      { id: "e21", source: "ag:Heimdall", target: "sig:cpu_p95", kind: "agent", label: "observes" },
      { id: "e22", source: "ag:Heimdall", target: "ot:Incident", kind: "agent", label: "detects" },
      { id: "e23", source: "ag:Muninn", target: "ot:Resource", kind: "agent", label: "snapshots" },
      { id: "e24", source: "ag:Odin", target: "ag:Heimdall", kind: "agent", label: "orchestrates" },
      { id: "e25", source: "ag:Odin", target: "ag:Forseti", kind: "agent", label: "orchestrates" },
      { id: "e26", source: "ag:Odin", target: "ag:Var", kind: "agent", label: "orchestrates" },
      { id: "e27", source: "ag:Odin", target: "ag:Freyr", kind: "agent", label: "orchestrates" },
      { id: "e28", source: "ag:Odin", target: "ag:Njord", kind: "agent", label: "orchestrates" },
      { id: "e29", source: "ag:Heimdall", target: "ag:Forseti", kind: "agent", label: "pub_sub" },
      { id: "e30", source: "ag:Forseti", target: "ag:Var", kind: "agent", label: "routes_a3" },
      { id: "e31", source: "ag:Var", target: "ag:Thor", kind: "agent", label: "approves" },
      { id: "e32", source: "ag:Thor", target: "ag:Vidar", kind: "agent", label: "verifies" },
      { id: "e33", source: "ag:Vidar", target: "ag:Saga", kind: "agent", label: "seals" },
      { id: "e34", source: "ag:Saga", target: "ot:AuditReceipt", kind: "agent", label: "appends" },
      { id: "e35", source: "ag:Freyr", target: "fn:ewma", kind: "agent", label: "evaluates" },
      { id: "e36", source: "ag:Forseti", target: "rl:aks_cpu", kind: "rule_dispatch", label: "evaluates" },
      { id: "e37", source: "ag:Forseti", target: "rl:pg_pool", kind: "rule_dispatch", label: "evaluates" },
      { id: "e38", source: "ag:Forseti", target: "rl:kv_exp", kind: "rule_dispatch", label: "evaluates" },
      { id: "e39", source: "ag:Forseti", target: "rl:policy_zero", kind: "rule_dispatch", label: "enforces" },
      { id: "e40", source: "rl:aks_cpu", target: "act:scale_aks", kind: "rule_dispatch", label: "proposes" },
      { id: "e41", source: "rl:pg_pool", target: "act:pg_pool", kind: "rule_dispatch", label: "proposes" },
      { id: "e42", source: "rl:kv_exp", target: "act:kv_revoke", kind: "rule_dispatch", label: "proposes" },
      { id: "e43", source: "rl:pg_pool", target: "fn:blast", kind: "rule_dispatch", label: "checks_hop" },
      { id: "e44", source: "act:scale_aks", target: "if:RiskGated", kind: "interface", label: "implements" },
      { id: "e45", source: "act:pg_pool", target: "if:RiskGated", kind: "interface", label: "implements" },
      { id: "e46", source: "act:kv_revoke", target: "if:RiskGated", kind: "interface", label: "implements" },
      { id: "e47", source: "wf:sre_relief", target: "act:pg_pool", kind: "workflow", label: "runs_shadow" },
      { id: "e48", source: "wf:aks_scale", target: "act:scale_aks", kind: "workflow", label: "runs_shadow" },
      { id: "e49", source: "wf:sre_relief", target: "ot:AuditReceipt", kind: "workflow", label: "records" },
      { id: "e50", source: "act:scale_aks", target: "ot:Resource", kind: "link_type", label: "targets" },
      { id: "e51", source: "act:pg_pool", target: "rt:postgres", kind: "link_type", label: "targets" },
      { id: "e52", source: "act:kv_revoke", target: "rt:keyvault", kind: "link_type", label: "targets" },
      { id: "e53", source: "ot:Lineage", target: "rl:aks_cpu", kind: "rule_dispatch", label: "inputs" },
      { id: "e54", source: "ot:AuditReceipt", target: "ot:Incident", kind: "link_type", label: "evidences" }
    ];

    const nodeById = new Map();
    const adj = new Map();
    nodes.forEach((n) => { n.degree = 0; nodeById.set(n.id, n); adj.set(n.id, []); });
    edges.forEach((e) => {
      const s = nodeById.get(e.source);
      const t = nodeById.get(e.target);
      if (s && t) {
        s.degree += 1;
        t.degree += 1;
        adj.get(e.source).push(e);
        if (e.source !== e.target) adj.get(e.target).push(e);
      }
    });

    const enabledEdges = new Set(Object.keys(EDGE_COLORS));
    let selectedId = "ot:Resource";
    let hoveredId = null;
    const camera = { x: 0, y: 0, scale: 1 };
    let gesture = null;

    function nodeRadius(n) { return Math.min(18, 6.2 + Math.sqrt(n.degree) * 2.5); }
    function worldToScreen(pt) { return { x: pt.x * camera.scale + camera.x, y: pt.y * camera.scale + camera.y }; }
    function screenToWorld(pt) { return { x: (pt.x - camera.x) / camera.scale, y: (pt.y - camera.y) / camera.scale }; }

    function convexHull(pts) {
      if (pts.length <= 2) return pts;
      const s = [...pts].sort((a, b) => a.x - b.x || a.y - b.y);
      const cross = (o, a, b) => (a.x - o.x) * (b.y - o.y) - (a.y - o.y) * (b.x - o.x);
      const lo = [];
      for (const p of s) { while (lo.length >= 2 && cross(lo[lo.length - 2], lo[lo.length - 1], p) <= 0) lo.pop(); lo.push(p); }
      const hi = [];
      for (let i = s.length - 1; i >= 0; i--) { const p = s[i]; while (hi.length >= 2 && cross(hi[hi.length - 2], hi[hi.length - 1], p) <= 0) hi.pop(); hi.push(p); }
      hi.pop(); lo.pop();
      return lo.concat(hi);
    }

    function palette() {
      const dark = document.documentElement.getAttribute("data-theme") === "dark";
      return {
        bg: dark ? "#0f1114" : "#fbfaf9",
        fg: dark ? "#f0f2f4" : "#1f2937",
        muted: dark ? "#9ca3af" : "#59616a",
        selected: dark ? "#2dd4bf" : "#0f766e",
        hovered: dark ? "#c5d0da" : "#4b5563",
        labelBg: dark ? "rgba(18,20,24,.92)" : "rgba(255,255,255,.92)",
        nodeStroke: dark ? "#16191e" : "#ffffff",
        grid: dark ? "rgba(139,183,223,.075)" : "rgba(68,104,142,.06)",
        hull: dark ? "rgba(45,212,191,.04)" : "rgba(68,104,142,.03)",
        hullStroke: dark ? "rgba(139,183,223,.22)" : "rgba(68,104,142,.18)",
        selectedHull: dark ? "rgba(45,212,191,.10)" : "rgba(15,118,110,.07)"
      };
    }

    function fit() {
      const r = viewport.getBoundingClientRect();
      if (r.width < 10 || r.height < 10) return;
      let minX = Infinity, maxX = -Infinity, minY = Infinity, maxY = -Infinity;
      nodes.forEach((n) => {
        if (n.x < minX) minX = n.x; if (n.x > maxX) maxX = n.x;
        if (n.y < minY) minY = n.y; if (n.y > maxY) maxY = n.y;
      });
      const pad = 74;
      const sx = (r.width - pad * 2) / Math.max(1, maxX - minX);
      const sy = (r.height - pad * 2) / Math.max(1, maxY - minY);
      camera.scale = Math.max(0.45, Math.min(1.25, Math.min(sx, sy)));
      camera.x = r.width / 2 - ((minX + maxX) / 2) * camera.scale;
      camera.y = r.height / 2 - ((minY + maxY) / 2) * camera.scale;
      draw();
    }

    function focusNode(id) {
      const n = nodeById.get(id);
      if (!n) return;
      selectedId = id;
      const r = viewport.getBoundingClientRect();
      camera.scale = Math.max(camera.scale, 0.95);
      camera.x = r.width / 2 - n.x * camera.scale;
      camera.y = r.height / 2 - n.y * camera.scale;
      updateInspector();
      draw();
    }

    function updateInspector() {
      const n = nodeById.get(selectedId);
      const nameEl = document.getElementById("ontoKgInspName");
      const kindEl = document.getElementById("ontoKgInspKind");
      const commEl = document.getElementById("ontoKgInspComm");
      const degEl = document.getElementById("ontoKgInspDeg");
      const relList = document.getElementById("ontoKgInspRels");
      if (!n || !nameEl) return;
      const st = NODE_STYLES[n.kind] || { label: n.kind, fill: "#44688e" };
      nameEl.textContent = n.label;
      if (kindEl) kindEl.textContent = st.label;
      if (commEl) commEl.textContent = `C${n.community} 커뮤니티`;
      if (degEl) degEl.textContent = `${n.degree}개 연결`;
      if (relList) {
        const rels = (adj.get(n.id) || []).filter((e) => enabledEdges.has(e.kind));
        relList.innerHTML = rels.map((e) => {
          const out = e.source === n.id;
          const otherId = out ? e.target : e.source;
          const other = nodeById.get(otherId);
          return `<button type="button" class="insp-action-item" data-kg-jump="${otherId}"><span>${out ? "→" : "←"} <strong>${e.label}</strong> · ${other ? other.label : otherId}</span><span>이동</span></button>`;
        }).join("") || `<div class="wb-item-sub">표시된 관계 필터에 해당하는 연결이 없습니다.</div>`;
        relList.querySelectorAll("[data-kg-jump]").forEach((btn) => {
          btn.addEventListener("click", () => focusNode(btn.getAttribute("data-kg-jump")));
        });
      }
    }

    function visualNodeState(n) {
      if (n.id === selectedId) return "selected";
      if (n.id === hoveredId) return "hovered";
      if (!selectedId) return "normal";
      const rels = adj.get(selectedId) || [];
      return rels.some((e) => enabledEdges.has(e.kind) && (e.source === n.id || e.target === n.id)) ? "related" : "muted";
    }

    function draw() {
      const r = viewport.getBoundingClientRect();
      if (r.width < 10 || r.height < 10) return;
      const dpr = Math.min(2, window.devicePixelRatio || 1);
      if (canvas.width !== Math.round(r.width * dpr) || canvas.height !== Math.round(r.height * dpr)) {
        canvas.width = Math.round(r.width * dpr);
        canvas.height = Math.round(r.height * dpr);
      }
      ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
      const pal = palette();
      ctx.fillStyle = pal.bg;
      ctx.fillRect(0, 0, r.width, r.height);

      // 1) Precision micro-dot blueprint grid (camera-synced, zero visual clutter)
      const spacing = Math.max(20, 44 * camera.scale);
      const ox = ((camera.x % spacing) + spacing) % spacing;
      const oy = ((camera.y % spacing) + spacing) % spacing;
      ctx.fillStyle = pal.grid;
      for (let x = ox; x < r.width; x += spacing) {
        const px = Math.round(x);
        for (let y = oy; y < r.height; y += spacing) {
          ctx.fillRect(px, Math.round(y), 1.5, 1.5);
        }
      }

      // 2) Smooth quadratic-spline community contours
      const groups = new Map();
      nodes.forEach((n) => {
        const arr = groups.get(n.community) || [];
        arr.push(worldToScreen(n));
        groups.set(n.community, arr);
      });
      const selComm = selectedId ? nodeById.get(selectedId)?.community : null;
      groups.forEach((pts, c) => {
        const base = convexHull(pts);
        if (base.length < 3) return;
        const cx = base.reduce((s, p) => s + p.x, 0) / base.length;
        const cy = base.reduce((s, p) => s + p.y, 0) / base.length;
        const hull = base.map((p) => {
          const dx = p.x - cx, dy = p.y - cy, d = Math.max(1, Math.hypot(dx, dy));
          return { x: p.x + (dx / d) * 26, y: p.y + (dy / d) * 26 };
        });
        ctx.beginPath();
        const len = hull.length;
        const m0x = (hull[len - 1].x + hull[0].x) / 2;
        const m0y = (hull[len - 1].y + hull[0].y) / 2;
        ctx.moveTo(m0x, m0y);
        for (let i = 0; i < len; i++) {
          const cur = hull[i];
          const nxt = hull[(i + 1) % len];
          ctx.quadraticCurveTo(cur.x, cur.y, (cur.x + nxt.x) / 2, (cur.y + nxt.y) / 2);
        }
        ctx.closePath();
        ctx.fillStyle = c === selComm ? pal.selectedHull : pal.hull;
        ctx.fill();
        ctx.setLineDash([4, 5]);
        ctx.strokeStyle = c === selComm ? pal.selected : pal.hullStroke;
        ctx.lineWidth = c === selComm ? 1.4 : 1;
        ctx.stroke();
        ctx.setLineDash([]);
        const top = hull.reduce((a, b) => b.y < a.y ? b : a);
        const tag = `C${c} · ${pts.length}`;
        ctx.font = "600 12px 'Cascadia Code', monospace";
        const tw = ctx.measureText(tag).width + 10;
        drawCrispRoundRect(ctx, top.x - 2, top.y - 20, tw, 18, 3);
        ctx.fillStyle = pal.labelBg;
        ctx.fill();
        ctx.strokeStyle = c === selComm ? pal.selected : pal.hullStroke;
        ctx.lineWidth = 1;
        ctx.stroke();
        ctx.textAlign = "left";
        ctx.textBaseline = "middle";
        ctx.fillStyle = pal.muted;
        ctx.fillText(tag, top.x + 3, top.y - 11);
      });

      // 3) Quadratic curved directional edges with delicate micro-arrowheads & non-overlapping labels
      const edgeLabelBoxes = [];
      edges.forEach((e) => {
        if (!enabledEdges.has(e.kind)) return;
        const sn = nodeById.get(e.source), tn = nodeById.get(e.target);
        if (!sn || !tn) return;
        const sp = worldToScreen(sn), tp = worldToScreen(tn);
        const rel = !selectedId ? "normal" : (e.source === selectedId || e.target === selectedId ? "related" : "muted");
        const color = EDGE_COLORS[e.kind] || "#4f847e";
        ctx.save();
        ctx.strokeStyle = color;
        ctx.fillStyle = color;
        ctx.globalAlpha = rel === "related" ? 0.78 : rel === "muted" ? 0.04 : 0.2;
        ctx.lineWidth = rel === "related" ? 1.35 : 0.85;
        if (e.source === e.target) {
          const rad = nodeRadius(sn) * Math.min(1.15, Math.max(0.65, camera.scale)) + 10;
          ctx.beginPath();
          ctx.arc(sp.x, sp.y - rad, rad * 0.72, 0.3, Math.PI * 2 - 0.3);
          ctx.stroke();
        } else {
          const dx = tp.x - sp.x, dy = tp.y - sp.y, dist = Math.max(1, Math.hypot(dx, dy));
          const dir = (e.id.charCodeAt(e.id.length - 1) % 2) ? 1 : -1;
          const bend = Math.min(28, dist * 0.12) * dir;
          const cx = (sp.x + tp.x) / 2 - (dy / dist) * bend;
          const cy = (sp.y + tp.y) / 2 + (dx / dist) * bend;
          ctx.beginPath();
          ctx.moveTo(sp.x, sp.y);
          ctx.quadraticCurveTo(cx, cy, tp.x, tp.y);
          ctx.stroke();
          // Balanced tapered arrowhead
          const nr = nodeRadius(tn) * Math.min(1.15, Math.max(0.65, camera.scale)) + 3;
          const ang = Math.atan2(tp.y - cy, tp.x - cx);
          const tx = tp.x - Math.cos(ang) * nr;
          const ty = tp.y - Math.sin(ang) * nr;
          const al = rel === "related" ? 8.5 : 6.8;
          ctx.beginPath();
          ctx.moveTo(tx, ty);
          ctx.lineTo(tx - al * Math.cos(ang - 0.42), ty - al * Math.sin(ang - 0.42));
          ctx.lineTo(tx - al * Math.cos(ang + 0.42), ty - al * Math.sin(ang + 0.42));
          ctx.closePath();
          ctx.fill();
          if (rel === "related" && camera.scale > 0.65) {
            const mx = 0.25 * sp.x + 0.5 * cx + 0.25 * tp.x;
            const my = 0.25 * sp.y + 0.5 * cy + 0.25 * tp.y;
            ctx.globalAlpha = 1;
            ctx.font = "500 12px 'Cascadia Code', monospace";
            ctx.textAlign = "center";
            ctx.textBaseline = "middle";
            const lw = Math.ceil(ctx.measureText(e.label).width) + 10;
            const lh = 17;
            const eb = { l: mx - lw / 2, r: mx + lw / 2, t: my - lh / 2, b: my + lh / 2 };
            const overlap = edgeLabelBoxes.some((o) => eb.l < o.r + 4 && eb.r > o.l - 4 && eb.t < o.b + 3 && eb.b > o.t - 3);
            if (!overlap) {
              edgeLabelBoxes.push(eb);
              drawCrispRoundRect(ctx, eb.l, eb.t, lw, lh, 3);
              ctx.fillStyle = pal.labelBg;
              ctx.fill();
              ctx.strokeStyle = pal.hullStroke;
              ctx.lineWidth = 0.8;
              ctx.stroke();
              ctx.fillStyle = pal.muted;
              ctx.fillText(e.label, Math.round(mx), Math.round(my + 0.5));
            }
          }
        }
        ctx.restore();
      });

      // 4) Ultra-crisp High-DPI degree-scaled nodes (double-ring collar + soft elevation + kind glyph)
      const isDarkMode = document.documentElement.getAttribute("data-theme") === "dark";
      const ordered = [...nodes].sort((a, b) => a.degree - b.degree);
      ordered.forEach((n) => {
        const p = worldToScreen(n);
        const st = visualNodeState(n);
        const rad = Math.max(5.5, nodeRadius(n) * Math.min(1.18, Math.max(0.68, camera.scale)));
        const fill = (NODE_STYLES[n.kind] || { fill: "#44688e" }).fill;
        ctx.save();
        ctx.globalAlpha = st === "muted" ? 0.16 : 1;
        if (st === "selected" || st === "hovered") {
          ctx.beginPath();
          ctx.arc(p.x, p.y, rad + 5, 0, Math.PI * 2);
          ctx.fillStyle = st === "selected" ? "rgba(15, 118, 110, 0.14)" : "rgba(15, 118, 110, 0.08)";
          ctx.fill();
          ctx.beginPath();
          ctx.arc(p.x, p.y, rad + 3.5, 0, Math.PI * 2);
          ctx.strokeStyle = st === "selected" ? pal.selected : pal.hovered;
          ctx.lineWidth = 2;
          ctx.stroke();
        }
        // Subtle architectural shadow
        ctx.shadowColor = isDarkMode ? "rgba(0,0,0,0.45)" : "rgba(15,23,42,0.14)";
        ctx.shadowBlur = st === "selected" ? 10 : 6;
        ctx.shadowOffsetY = 1.5;
        // Clean outer collar ring
        ctx.beginPath();
        ctx.arc(p.x, p.y, rad + 1.4, 0, Math.PI * 2);
        ctx.fillStyle = pal.nodeStroke;
        ctx.fill();
        ctx.shadowBlur = 0;
        ctx.shadowOffsetY = 0;
        // Core filled node
        ctx.beginPath();
        ctx.arc(p.x, p.y, rad, 0, Math.PI * 2);
        ctx.fillStyle = fill;
        ctx.fill();
        // Crisp inner hairline rim
        ctx.beginPath();
        ctx.arc(p.x, p.y, Math.max(2, rad - 1), 0, Math.PI * 2);
        ctx.strokeStyle = "rgba(255,255,255,0.28)";
        ctx.lineWidth = 1;
        ctx.stroke();
        // Kind monogram glyph inside node when readable
        if (rad >= 8.5) {
          const glyph = NODE_GLYPHS[n.kind] || "";
          if (glyph) {
            ctx.font = `700 ${Math.min(11, Math.round(rad * 0.92))}px 'Cascadia Code', monospace`;
            ctx.textAlign = "center";
            ctx.textBaseline = "middle";
            ctx.fillStyle = "#ffffff";
            ctx.fillText(glyph, p.x, p.y + 0.5);
          }
        }
        ctx.restore();
      });

      // 5) Crisp pixel-snapped bordered label tags (non-overlapping)
      const boxes = [];
      const prio = { selected: 4, hovered: 3, related: 2, normal: 1, muted: 0 };
      const labelOrder = [...nodes].sort((a, b) => prio[visualNodeState(b)] - prio[visualNodeState(a)] || b.degree - a.degree);
      labelOrder.forEach((n) => {
        const st = visualNodeState(n);
        if (!(st === "selected" || st === "hovered" || st === "related" || n.degree >= 4 || camera.scale > 1.0)) return;
        const p = worldToScreen(n);
        const rad = Math.max(5.5, nodeRadius(n) * Math.min(1.18, Math.max(0.68, camera.scale)));
        ctx.save();
        ctx.globalAlpha = st === "muted" ? 0.2 : 1;
        ctx.font = `${st === "selected" ? "700" : "600"} 12px 'Segoe UI', sans-serif`;
        ctx.textAlign = "center";
        ctx.textBaseline = "middle";
        const txt = n.label.length > 26 ? `${n.label.slice(0, 24)}..` : n.label;
        const w = Math.ceil(ctx.measureText(txt).width) + 12;
        const h = 19;
        const box = { l: p.x - w / 2, r: p.x + w / 2, t: p.y + rad + 5, b: p.y + rad + 5 + h };
        const hit = boxes.some((o) => box.l < o.r + 4 && box.r > o.l - 4 && box.t < o.b + 3 && box.b > o.t - 3);
        if (!hit || st === "selected" || st === "hovered") {
          boxes.push(box);
          drawCrispRoundRect(ctx, box.l, box.t, w, h, 3);
          ctx.fillStyle = pal.labelBg;
          ctx.fill();
          ctx.strokeStyle = st === "selected" ? pal.selected : pal.hullStroke;
          ctx.lineWidth = st === "selected" ? 1.4 : 1;
          ctx.stroke();
          ctx.fillStyle = pal.fg;
          ctx.fillText(txt, Math.round(p.x), Math.round(box.t + h / 2 + 0.5));
        }
        ctx.restore();
      });
    }

    function hitNode(sx, sy) {
      for (let i = nodes.length - 1; i >= 0; i--) {
        const n = nodes[i];
        const p = worldToScreen(n);
        const rad = Math.max(7, nodeRadius(n) * Math.min(1.15, Math.max(0.65, camera.scale)) + 4);
        if (Math.hypot(sx - p.x, sy - p.y) <= rad) return n;
      }
      return null;
    }

    canvas.addEventListener("pointerdown", (e) => {
      if (window.fdaiTip) window.fdaiTip.hide();
      const r = canvas.getBoundingClientRect();
      const sx = e.clientX - r.left, sy = e.clientY - r.top;
      const hit = hitNode(sx, sy);
      canvas.setPointerCapture(e.pointerId);
      viewport.classList.add("is-dragging");
      if (hit) gesture = { mode: "node", id: hit.id, sx, sy, nx: hit.x, ny: hit.y, moved: false };
      else gesture = { mode: "pan", sx, sy, cx: camera.x, cy: camera.y, moved: false };
    });
    canvas.addEventListener("pointermove", (e) => {
      const r = canvas.getBoundingClientRect();
      const sx = e.clientX - r.left, sy = e.clientY - r.top;
      if (gesture) {
        const dx = sx - gesture.sx, dy = sy - gesture.sy;
        if (Math.hypot(dx, dy) > 3) gesture.moved = true;
        if (gesture.mode === "node") {
          const n = nodeById.get(gesture.id);
          if (n) { n.x = gesture.nx + dx / camera.scale; n.y = gesture.ny + dy / camera.scale; }
        } else {
          camera.x = gesture.cx + dx;
          camera.y = gesture.cy + dy;
        }
        draw();
      } else {
        const hit = hitNode(sx, sy);
        const nid = hit ? hit.id : null;
        if (nid !== hoveredId) { hoveredId = nid; canvas.style.cursor = nid ? "pointer" : "grab"; draw(); }
        if (window.fdaiTip) {
          if (hit) {
            const commNames = [
              "핵심 ObjectType · Resource",
              "15-에이전트 판테온",
              "규칙 · 정책 · 안전 관문",
              "텔레메트리 · 데이터 계통",
              "ActionType · 워크플로"
            ];
            const styleMeta = NODE_STYLES[hit.kind] || { label: hit.kind };
            const relEdges = edges.filter((ed) => enabledEdges.has(ed.kind) && (ed.source === hit.id || ed.target === hit.id));
            const tone = hit.kind === "action_type" || hit.kind === "workflow" ? "human"
              : hit.kind === "object_type" || hit.kind === "resource_type" ? "live"
              : hit.kind === "rule" || hit.kind === "signal_type" ? "sre" : "auto";
            window.fdaiTip.show({
              title: hit.label,
              value: `차수 ${hit.degree || relEdges.length}`,
              tone,
              body: `${commNames[hit.community] || "온톨로지"} · ${styleMeta.label} · 활성 관계 ${relEdges.length}건`,
              meta: "클릭하여 우측 상세 인스펙터 열기 · 드래그 이동 · 휠 확대/축소"
            }, { x: e.clientX, y: e.clientY });
          } else {
            window.fdaiTip.hide();
          }
        }
      }
    });
    canvas.addEventListener("pointerleave", () => {
      if (hoveredId) { hoveredId = null; draw(); }
      if (window.fdaiTip) window.fdaiTip.hide();
    });
    canvas.addEventListener("pointerup", (e) => {
      if (!gesture) return;
      const g = gesture;
      gesture = null;
      viewport.classList.remove("is-dragging");
      if (!g.moved) {
        selectedId = g.mode === "node" ? g.id : null;
        updateInspector();
        draw();
        if (g.mode === "node") {
          const kgAside = viewport.parentElement?.querySelector('[data-float-inspector="panel"]');
          if (kgAside && window.fdaiOpenInlineInspector) window.fdaiOpenInlineInspector(kgAside, canvas);
        } else if (!drawerPinned) {
          closeFloatingDrawer();
        }
      }
    });
    canvas.addEventListener("wheel", (e) => {
      if (!(e.ctrlKey || e.metaKey)) {
        showCanvasZoomHint(viewport);
        return;
      }
      e.preventDefault();
      hideCanvasZoomHint(viewport);
      const r = canvas.getBoundingClientRect();
      const sx = e.clientX - r.left, sy = e.clientY - r.top;
      const before = screenToWorld({ x: sx, y: sy });
      camera.scale = Math.max(0.4, Math.min(2.6, camera.scale * (e.deltaY < 0 ? 1.12 : 0.9)));
      camera.x = sx - before.x * camera.scale;
      camera.y = sy - before.y * camera.scale;
      draw();
    }, { passive: false });
    canvas.addEventListener("keydown", (e) => {
      if (e.key === "+" || e.key === "=") { camera.scale = Math.min(2.4, camera.scale * 1.15); draw(); }
      else if (e.key === "-") { camera.scale = Math.max(0.4, camera.scale / 1.15); draw(); }
      else if (e.key === "0" || e.key === "Home") { fit(); }
      else if (e.key === "ArrowLeft") { camera.x += 36; draw(); }
      else if (e.key === "ArrowRight") { camera.x -= 36; draw(); }
      else if (e.key === "ArrowUp") { camera.y += 36; draw(); }
      else if (e.key === "ArrowDown") { camera.y -= 36; draw(); }
    });
    if (typeof window.ResizeObserver === "function") {
      let kgRaf = 0;
      const kgRo = new ResizeObserver(() => {
        if (kgRaf) cancelAnimationFrame(kgRaf);
        kgRaf = requestAnimationFrame(() => { kgRaf = 0; fit(); });
      });
      kgRo.observe(viewport);
    }

    // Wire toolbar controls
    const dl = document.getElementById("fdaiOntologyKgDatalist");
    if (dl) dl.innerHTML = nodes.map((n) => `<option value="${n.label}"></option>`).join("");
    const searchInp = document.getElementById("fdaiOntologyKgSearch");
    const runFind = () => {
      const q = (searchInp?.value || "").trim().toLowerCase();
      if (!q) return;
      const m = nodes.find((n) => n.label.toLowerCase() === q) || nodes.find((n) => n.label.toLowerCase().includes(q));
      if (m) focusNode(m.id);
    };
    document.getElementById("fdaiOntologyKgFind")?.addEventListener("click", runFind);
    searchInp?.addEventListener("keydown", (e) => { if (e.key === "Enter") runFind(); });
    document.getElementById("fdaiOntologyKgZoomIn")?.addEventListener("click", () => { camera.scale = Math.min(2.4, camera.scale * 1.18); draw(); });
    document.getElementById("fdaiOntologyKgZoomOut")?.addEventListener("click", () => { camera.scale = Math.max(0.4, camera.scale / 1.18); draw(); });
    document.getElementById("fdaiOntologyKgFit")?.addEventListener("click", () => { selectedId = "ot:Resource"; updateInspector(); fit(); });
    document.querySelectorAll("[data-kg-edge-filter]").forEach((cb) => {
      cb.addEventListener("change", () => {
        const k = cb.getAttribute("data-kg-edge-filter");
        if (cb.checked) enabledEdges.add(k); else enabledEdges.delete(k);
        updateInspector();
        draw();
      });
    });

    // Re-fit when tab becomes visible or window resizes or theme changes
    const ro = new ResizeObserver(() => { if (viewport.getBoundingClientRect().width > 40) fit(); });
    ro.observe(viewport);
    const mo = new MutationObserver(() => draw());
    mo.observe(document.documentElement, { attributes: true, attributeFilter: ["data-theme"] });
    updateInspector();
    window.requestAnimationFrame(() => fit());
  }

  let lastFloatDrawerTrigger = null;
  let drawerPinned = false;
  try { drawerPinned = window.localStorage.getItem("fdai-drawer-pinned") === "1"; } catch (_e) { if (window.__fdaiReportDiag) window.__fdaiReportDiag("shell", _e); }
  function canDockInspector() {
    return window.innerWidth >= 1520;
  }
  function ensureFloatDrawer() {
    let scrim = document.getElementById("fdaiFloatDrawerScrim");
    let drawer = document.getElementById("fdaiFloatDrawer");
    if (!scrim) {
      scrim = document.createElement("div");
      scrim.id = "fdaiFloatDrawerScrim";
      scrim.className = "cs-float-drawer-scrim";
      scrim.hidden = true;
      scrim.addEventListener("click", () => closeFloatingDrawer(false, { viaUi: true }));
      document.body.appendChild(scrim);
    }
    if (!drawer) {
      drawer = document.createElement("aside");
      drawer.id = "fdaiFloatDrawer";
      drawer.className = "cs-float-drawer";
      drawer.setAttribute("role", "dialog");
      drawer.setAttribute("aria-modal", "true");
      drawer.setAttribute("aria-labelledby", "fdaiFloatDrawerTitle");
      drawer.hidden = true;
      drawer.innerHTML = `
        <div class="cs-float-drawer-head">
          <div>
            <h3 class="cs-float-drawer-title" id="fdaiFloatDrawerTitle">상세 정보</h3>
            <p class="cs-float-drawer-sub" id="fdaiFloatDrawerSub"></p>
          </div>
          <div class="cs-float-inline-actions">
            <span class="cs-badge tone-live" id="fdaiFloatDrawerBadge" hidden></span>
            <button type="button" class="icon-btn drawer-copy-btn" id="fdaiFloatDrawerCopyLink" aria-label="현재 항목 링크 복사" hidden><svg width="14" height="14" viewBox="0 0 20 20" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M8.5 11.5a3.5 3.5 0 005 0l2.5-2.5a3.5 3.5 0 00-5-5L10 5"/><path d="M11.5 8.5a3.5 3.5 0 00-5 0L4 11a3.5 3.5 0 005 5l1-1"/></svg></button>
            <button type="button" class="cs-btn cs-btn-sm cs-pin-btn" data-float-pin aria-pressed="false">핀 고정</button>
            <button type="button" class="icon-btn" id="fdaiFloatDrawerClose" aria-label="상세 패널 닫기">${ICONS.close}</button>
          </div>
        </div>
        <div class="cs-float-drawer-body" id="fdaiFloatDrawerBody"></div>
        <section class="drawer-next-actions" id="fdaiFloatDrawerActions" data-drawer-block="actions" aria-labelledby="fdaiFloatDrawerActionsTitle" hidden></section>
        <div class="cs-float-drawer-foot" id="fdaiFloatDrawerFoot"></div>
      `;
      document.body.appendChild(drawer);
      document.getElementById("fdaiFloatDrawerCopyLink")?.addEventListener("click", () => {
        if (navigator.clipboard?.writeText) navigator.clipboard.writeText(location.href).catch(() => {});
        showToast("현재 항목의 고유 URL을 복사했습니다.");
      });
      document.getElementById("fdaiFloatDrawerClose")?.addEventListener("click", () => closeFloatingDrawer(false, { viaUi: true }));
      drawer.querySelector("[data-float-pin]")?.addEventListener("click", () => toggleInspectorPin());
    }
    return { scrim, drawer };
  }
  let activeInlineInspector = null;
  let lastInspectorDockedState = null;
  let lastInspectorOpenState = null;
  let dispatchingInspectorResize = false;
  function syncInspectorPinState(fromResize = false) {
    const scrim = document.getElementById("fdaiFloatDrawerScrim");
    const drawer = document.getElementById("fdaiFloatDrawer");
    const hasOpenGeneric = !!(drawer && !drawer.hidden);
    const hasOpenInline = !!activeInlineInspector;
    const anyOpen = hasOpenGeneric || hasOpenInline;
    const docked = anyOpen && drawerPinned && canDockInspector();
    const noScrim = !!(hasOpenInline && !hasOpenGeneric && activeInlineInspector.getAttribute("data-float-scrim") === "none");
    document.body.classList.toggle("has-docked-inspector", docked);
    if (scrim) scrim.hidden = !anyOpen || docked || noScrim;
    if (drawer) drawer.classList.toggle("is-pin-docked", docked && hasOpenGeneric);
    if (activeInlineInspector) activeInlineInspector.classList.toggle("is-pin-docked", docked && hasOpenInline);
    // Mode contract: overlay/sheet are modal; a pin-docked panel sits beside the canvas and is non-modal.
    if (drawer) {
      const mode = applyDetailMode(drawer, docked && hasOpenGeneric);
      drawer.setAttribute("aria-modal", FdaiDetailPanelKit.isModalMode(mode) ? "true" : "false");
    }
    if (activeInlineInspector) applyDetailMode(activeInlineInspector, docked && hasOpenInline);
    const isEn = (document.documentElement.lang || "").toLowerCase().startsWith("en");
    document.querySelectorAll("[data-float-pin]").forEach((btn) => {
      const on = drawerPinned && canDockInspector();
      btn.classList.toggle("is-pinned", on);
      btn.setAttribute("aria-pressed", String(on));
      const desired = on ? (isEn ? "Unpin" : "핀 해제") : (isEn ? "Pin" : "핀 고정");
      if (btn.textContent !== desired) {
        btn.textContent = desired;
      }
    });
    const layoutChanged = (lastInspectorDockedState !== docked) || (lastInspectorOpenState !== anyOpen);
    lastInspectorDockedState = docked;
    lastInspectorOpenState = anyOpen;
    if (!fromResize && anyOpen && layoutChanged && !dispatchingInspectorResize) {
      window.requestAnimationFrame(() => {
        dispatchingInspectorResize = true;
        try {
          window.dispatchEvent(new Event("resize"));
        } finally {
          dispatchingInspectorResize = false;
        }
      });
    }
  }
  function toggleInspectorPin() {
    if (!drawerPinned && !canDockInspector()) {
      showToast("1520px 미만 화면에서는 중앙 캔버스(680px 이상) 확보를 위해 플로팅 모드로 유지됩니다.");
      return;
    }
    drawerPinned = !drawerPinned;
    try { window.localStorage.setItem("fdai-drawer-pinned", drawerPinned ? "1" : "0"); } catch (_e) { if (window.__fdaiReportDiag) window.__fdaiReportDiag("shell", _e); }
    syncInspectorPinState();
    showToast(drawerPinned ? "우측 상세 패널을 화면에 고정했습니다 (Esc로 닫기)." : "우측 상세 패널을 플로팅 모드로 전환했습니다.");
  }
  const inlineInspectorAnchors = new WeakMap();

  function portalInlineInspectorToBody(asideEl) {
    if (!asideEl || asideEl.parentElement === document.body) return;
    const parent = asideEl.parentElement;
    if (!parent) return;
    if (!asideEl.hasAttribute("data-float-scrim")) {
      const hostNoScrim = asideEl.closest("[data-float-scrim='none']");
      if (hostNoScrim) asideEl.setAttribute("data-float-scrim", "none");
    }
    const anchor = document.createComment("fdai-float-inspector-anchor");
    parent.insertBefore(anchor, asideEl);
    inlineInspectorAnchors.set(asideEl, anchor);
    document.body.appendChild(asideEl);
    asideEl.setAttribute("data-float-portaled", "1");
  }

  function restoreInlineInspectorOrigin(asideEl) {
    if (!asideEl) return;
    const anchor = inlineInspectorAnchors.get(asideEl);
    if (anchor && anchor.parentNode) {
      anchor.parentNode.insertBefore(asideEl, anchor);
      anchor.parentNode.removeChild(anchor);
    }
    inlineInspectorAnchors.delete(asideEl);
    asideEl.removeAttribute("data-float-portaled");
  }

  function isShellChatOpen() {
    if (activeDomain === "chat") return true;
    const sb = document.getElementById("fdaiChatSidebar");
    return Boolean(chatOpen || (sb && !sb.hidden));
  }
  window.fdaiIsChatOpen = isShellChatOpen;

  let lastShellUserGestureAt = 0;
  document.addEventListener("pointerdown", () => { lastShellUserGestureAt = Date.now(); }, true);
  // True only while a trusted Enter/Space keydown is being dispatched. Row and card handlers turn
  // that key into a synthetic click on their detail button; such a click is still a user open.
  let shellKeyActivationInFlight = false;
  document.addEventListener("keydown", (e) => {
    if (e.key !== "Enter" && e.key !== " ") return;
    lastShellUserGestureAt = Date.now();
    if (e.isTrusted !== true) return;
    shellKeyActivationInFlight = true;
    window.setTimeout(() => { shellKeyActivationInFlight = false; }, 0);
  }, true);
  function isUserOpenEvent(e) {
    return Boolean(e && (e.isTrusted === true || shellKeyActivationInFlight)) && isRecentUserGesture();
  }
  const dismissedDeepLinkInspectorKeys = new Set();
  function currentDeepLinkSuppressKey() {
    const pid = panelFromLocation() || currentPanelId || "";
    const item = getSelectedItemFromUrl() || "";
    return pid && item ? `${pid}::${item}` : "";
  }
  function isRecentUserGesture(opts) {
    if (opts && opts.userGesture === true) return true;
    if (opts && (opts.auto === true || opts.source === "background" || opts.source === "deeplink" || opts.fromPulse === true)) {
      return false;
    }
    return Date.now() - lastShellUserGestureAt < 800;
  }
  window.fdaiIsDeepLinkInspectorSuppressed = (panelId, itemId) => {
    if (isShellChatOpen()) return true;
    const pid = panelId || panelFromLocation() || currentPanelId || "";
    const item = itemId != null ? String(itemId).trim() : (getSelectedItemFromUrl() || "");
    if (!pid || !item) return false;
    return dismissedDeepLinkInspectorKeys.has(`${pid}::${item}`);
  };
  window.fdaiMarkDeepLinkInspectorDismissed = (panelId, itemId) => {
    const pid = panelId || panelFromLocation() || currentPanelId || "";
    const item = itemId != null ? String(itemId).trim() : (getSelectedItemFromUrl() || "");
    if (pid && item) dismissedDeepLinkInspectorKeys.add(`${pid}::${item}`);
  };

  function closeFloatingDrawer(skipRelease, closeOpts) {
    const scrim = document.getElementById("fdaiFloatDrawerScrim");
    const drawer = document.getElementById("fdaiFloatDrawer");
    const wasOpen = Boolean((drawer && !drawer.hidden) || activeInlineInspector);
    if (wasOpen) {
      const suppressKey = currentDeepLinkSuppressKey();
      if (suppressKey) dismissedDeepLinkInspectorKeys.add(suppressKey);
    }
    if (activeFloatItemId) {
      activeFloatItemId = null;
      if (closeOpts && closeOpts.viaUi === true && floatHistory.takeBack()) {
        // The panel owns the current history entry: closing equals Back.
        history.back();
      } else {
        floatHistory.reset();
        setSelectedItemInUrl(null, { clearCompat: false });
      }
    } else {
      floatHistory.reset();
    }
    if (scrim) scrim.hidden = true;
    if (drawer) {
      drawer.hidden = true;
      drawer.classList.remove("is-pin-docked");
    }
    if (activeInlineInspector) {
      activeInlineInspector.classList.remove("is-float-open");
      activeInlineInspector.classList.remove("is-pin-docked");
      restoreInlineInspectorOrigin(activeInlineInspector);
      activeInlineInspector = null;
    }
    document.body.classList.remove("has-docked-inspector");
    if (wasOpen && skipRelease !== true && typeof releaseDiagramSelection === "function") {
      const activePanel = document.querySelector(".panel-view[data-panel-id]:not([hidden])");
      if (activePanel) releaseDiagramSelection(activePanel, true);
    }
    window.requestAnimationFrame(() => window.dispatchEvent(new Event("resize")));
    lastFloatDrawerTrigger?.focus?.();
    lastFloatDrawerTrigger = null;
  }
  function openInlineInspector(asideEl, triggerEl, opts) {
    if (!asideEl) return false;
    const userGesture = isRecentUserGesture(opts);
    const suppressKey = currentDeepLinkSuppressKey();
    // Never let background hydration, SSE live-pulse, or deep-link auto-open steal focus from an open chat sidebar
    // or reopen an inspector the operator already dismissed.
    if (!userGesture) {
      if (isShellChatOpen()) return false;
      if (suppressKey && dismissedDeepLinkInspectorKeys.has(suppressKey)) return false;
    } else if (suppressKey) {
      dismissedDeepLinkInspectorKeys.delete(suppressKey);
    }
    if (chatOpen) toggleChatSidebar(false);
    if (activeInlineInspector && activeInlineInspector !== asideEl) {
      activeInlineInspector.classList.remove("is-float-open");
      activeInlineInspector.classList.remove("is-pin-docked");
      restoreInlineInspectorOrigin(activeInlineInspector);
    }
    ensureFloatDrawer();
    if (asideEl.getAttribute("data-float-inspector") !== "panel") {
      asideEl.setAttribute("data-float-inspector", "panel");
    }
    portalInlineInspectorToBody(asideEl);
    const inlineWasActive = activeInlineInspector === asideEl && asideEl.classList.contains("is-float-open");
    // Never record the panel itself as the element to return focus to.
    if (triggerEl) lastFloatDrawerTrigger = triggerEl;
    else if (!asideEl.contains(document.activeElement)) lastFloatDrawerTrigger = document.activeElement;
    activeInlineInspector = asideEl;
    asideEl.classList.add("is-float-open");
    asideEl.scrollTop = 0;
    syncInspectorPinState();
    // Same focus contract as the shared drawer: an explicit user open moves focus to the panel's
    // close control; background refresh and deep-link opens never steal focus.
    if (userGesture && !inlineWasActive) {
      const focusTarget = asideEl.querySelector(".cs-float-inline-head [data-float-close]");
      if (focusTarget && typeof focusTarget.focus === "function") {
        try { focusTarget.focus({ preventScroll: true }); } catch (_e) { focusTarget.focus(); }
      }
    }
    return true;
  }
  window.fdaiOpenInlineInspector = openInlineInspector;
  window.fdaiToggleInspectorPin = toggleInspectorPin;
  let inspResizeRaf = 0;
  window.addEventListener("resize", () => {
    if (dispatchingInspectorResize || inspResizeRaf) return;
    inspResizeRaf = window.requestAnimationFrame(() => {
      inspResizeRaf = 0;
      if (activeInlineInspector || (document.getElementById("fdaiFloatDrawer") && !document.getElementById("fdaiFloatDrawer").hidden)) {
        syncInspectorPinState(true);
      }
    });
  }, { passive: true });

  // Convert all 25 Group A (21) + Group B (4) panels to Full-Width Default + Right Floating Slide-Over Drawer
  function initFloatingInspectors() {
    const GROUP_A = new Set([
      "rules", "ontology", "architecture", "blast-radius", "workflow-builder", "documents", "promotion-gates",
      "dashboard-v2", "gpu", "code-security", "vulnerability-risk", "configuration-baselines", "detection-readiness", "processes", "scheduler-runs",
      "agents", "pantheon", "agent-activity", "skills", "capabilities", "conversation-assurance", "rca"
    ]);
    const GROUP_B = new Set(["hil-queue", "incidents", "conversation-search"]);
    const LEFT_COL_BY_CLASS = {
      "wb-3pane": "296px",
      "ag-act-3pane": "268px",
      "ag-const-grid": "248px",
      "gov-rules-wb": "236px",
      "graph-grid": "232px",
      "ag-catalog-wb": "230px",
      "gov-doc-3pane": "230px",
      "ops-facet-3col": "216px"
    };
    const ITEM_TRIGGER_SELECTOR = [
      "tbody tr",
      ".wb-item",
      ".graph-node",
      ".tree-node-btn",
      ".kanban-card",
      ".gov-rule-row",
      ".gov-ctrl-row",
      ".gov-doc-row",
      ".gov-gate-row",
      ".ag-card",
      ".ag-roster-row",
      ".ag-node",
      ".ag-tree-node",
      ".ag-org-node",
      ".ag-swim-chip",
      ".ag-ev-row",
      ".ag-cat-item",
      ".ov-res-chip",
      ".ov-res-row",
      ".ov-res-tile",
      ".gpu-node-card",
      ".ops-gpu-card",
      ".ops-cve-row",
      ".ops-drift-row",
      ".ops-det-cell",
      ".det-cell",
      ".ops-proc-row",
      ".ops-run-row",
      ".sl-eval-row",
      "[data-gnode-name]",
      "[data-rule-id]",
      "[data-ctrl-id]",
      "[data-control-id]",
      "[data-agent-id]",
      "[data-skill-id]",
      "[data-cap-id]",
      "[data-doc-id]",
      "[data-gate-id]",
      "[data-gpu-id]",
      "[data-cve-id]",
      "[data-drift-id]",
      "[data-proc-id]",
      "[data-run-id]",
      "[data-case-id]",
      "[data-eval-id]",
      "[data-res-id]",
      "[data-rca-node]",
      ".ops-slot-pill",
      "[data-sched-id]",
      ".ag-list-btn",
      ".ag-cnode",
      "[data-ag-pick]",
      "[data-org-node]"
    ].join(", ");

    document.querySelectorAll(".panel-view[data-panel-id]").forEach((panel) => {
      const pid = panel.getAttribute("data-panel-id") || "";
      const isA = GROUP_A.has(pid);
      const isB = GROUP_B.has(pid);
      if (!isA && !isB) return;

      const panelTitle = panel.getAttribute("data-panel-title") || pid;
      const candidates = Array.from(panel.querySelectorAll("aside, .ov-inspector-card, .gov-inspector")).filter((el) => {
        if (el.classList.contains("graph-tree") || el.classList.contains("facet-rail") || el.classList.contains("gov-rules-rail") || el.classList.contains("ops-facet-rail") || el.classList.contains("ag-left-rail") || el.classList.contains("settings-nav")) return false;
        const p = el.parentElement;
        if (!p) return false;
        const kids = Array.from(p.children).filter((c) => c.tagName !== "SCRIPT");
        return kids.length >= 2 && kids[kids.length - 1] === el;
      });

      candidates.forEach((aside) => {
        if (aside.classList.contains("lin-inspector") || aside.classList.contains("lin-explorer")) return;
        if (aside.getAttribute("data-float-inspector") === "panel") return;
        aside.setAttribute("data-float-inspector", "panel");
        const parent = aside.parentElement;
        if (parent) {
          const kids = Array.from(parent.children).filter((c) => c.tagName !== "SCRIPT");
          if (kids.length === 2) {
            parent.setAttribute("data-float-grid", "1col");
            parent.style.gridTemplateColumns = "minmax(0, 1fr)";
          } else if (kids.length >= 3) {
            parent.setAttribute("data-float-grid", "2col");
            let leftW = "240px";
            for (const [cls, w] of Object.entries(LEFT_COL_BY_CLASS)) {
              if (parent.classList.contains(cls)) { leftW = w; break; }
            }
            parent.style.gridTemplateColumns = `${leftW} minmax(0, 1fr)`;
          }
        }
        // Inject sticky floating header with pin + close button
        if (!aside.querySelector(".cs-float-inline-head")) {
          const head = document.createElement("div");
          head.className = "cs-float-inline-head";
          const label = aside.getAttribute("aria-label") || `${panelTitle} 상세`;
          head.innerHTML = `<span class="cs-float-inline-title">${label}</span><div class="cs-float-inline-actions"><button type="button" class="cs-btn cs-btn-sm cs-pin-btn" data-float-pin aria-pressed="false">핀 고정</button><button type="button" class="icon-btn" data-float-close aria-label="상세 패널 닫기">${ICONS.close}</button></div>`;
          head.querySelector("[data-float-pin]")?.addEventListener("click", toggleInspectorPin);
          head.querySelector("[data-float-close]")?.addEventListener("click", () => closeFloatingDrawer(false, { viaUi: true }));
          aside.prepend(head);
        }
        // Inject reopen toggle button in toolbar/center header
        const reopenHost = isB
          ? parent?.querySelector(".wb-center-head")
          : (parent?.closest(".graph-wb")?.querySelector(".graph-toolbar") || parent?.querySelector(".card-head, .wb-center-head, .gov-rules-toolbar, .ag-toolbar, .ov-res-bar") || panel.querySelector(".card-head, .graph-toolbar, .stat-strip"));
        if (reopenHost && !reopenHost.querySelector(`[data-float-open-target="${pid}"]`)) {
          const btn = document.createElement("button");
          btn.type = "button";
          btn.className = "cs-btn cs-btn-sm cs-float-reopen-btn";
          btn.setAttribute("data-float-open-target", pid);
          btn.textContent = isB ? "AI 요약 · 상세" : "상세 패널 열기";
          btn.addEventListener("click", (e) => {
            e.stopPropagation();
            const liveAside = Array.from(panel.querySelectorAll('[data-float-inspector="panel"]')).find((a) => !a.closest("[hidden]")) || aside;
            openInlineInspector(liveAside, btn);
          });
          reopenHost.appendChild(btn);
        }
        // Group A: clicking any item/row/node/card opens this panel's floating right inspector
        if (isA && parent) {
          parent.addEventListener("click", (e) => {
            const target = e.target;
            if (!(target instanceof Element)) return;
            if (target.closest('[data-float-inspector="panel"]')) return;
            if (target.closest("[data-no-float-open]")) return;
            if (target.closest(".graph-toolbar, .svg-graph-controls, .onto-kg-toolbar, .seg-group, .search-wrap, [data-float-open-target], .gov-rail, .gov-rail-btn, [data-rule-rail], .cs-rail-collapse-btn, [data-rail-collapse], [data-cs-sev], [data-cs-lang], [data-cs-filter], [data-vr-sev], [data-bl-cat], [data-filter], select, input, a[href]")) return;
            if (target.closest(".wb-filter-chips") && !target.closest("[data-proc-id]")) return;
            if (target.closest(".wb-col-rail") && !target.closest("[data-node-id], [data-select-rule], [data-select-item], [data-res-id]")) return;
            // Inside Ontology KG canvas, pointerup handles node clicks cleanly (skip generic canvas click)
            if (target.tagName === "CANVAS") return;
            const hit = target.closest(ITEM_TRIGGER_SELECTOR);
            if (!hit) return;
            // Let the domain script update the inspector first (synchronous), then open floating drawer
            window.requestAnimationFrame(() => openInlineInspector(aside, hit));
          });
        }
      });
    });
  }
  let activeFloatItemId = null;

  // <fdai-float-actions>
  // Pure planner for the floating drawer's "next actions" block: the first valid link is the single
  // primary action, the rest stay as secondary links. Nothing valid is dropped; empty, duplicate
  // and script-scheme links are rejected.
  function planFloatDrawerActions(opts) {
    const o = opts && typeof opts === "object" ? opts : {};
    const src = Array.isArray(o.footerLinks) && o.footerLinks.length
      ? o.footerLinks
      : (o.href ? [{ href: o.href, label: o.hrefLabel || "관련 화면 열기 →" }] : []);
    const seen = new Set();
    const out = [];
    src.forEach((l) => {
      if (!l || typeof l !== "object") return;
      const href = String(l.href == null ? "" : l.href).trim();
      const label = String(l.label == null ? "" : l.label).trim();
      if (!href || !label) return;
      if (/^(javascript|data|vbscript):/i.test(href.replace(/\s+/g, ""))) return;
      const key = href + "|" + label;
      if (seen.has(key)) return;
      seen.add(key);
      out.push({ href, label, primary: out.length === 0 });
    });
    return out;
  }
  // </fdai-float-actions>

  function openFloatingDrawer(opts = {}) {
    const userGesture = isRecentUserGesture(opts);
    const suppressKey = currentDeepLinkSuppressKey();
    if (!userGesture) {
      if (isShellChatOpen()) return false;
      if (suppressKey && dismissedDeepLinkInspectorKeys.has(suppressKey)) return false;
    } else if (suppressKey) {
      dismissedDeepLinkInspectorKeys.delete(suppressKey);
    }
    if (chatOpen) toggleChatSidebar(false);
    const existingFloat = document.getElementById("fdaiFloatDrawer");
    const floatWasOpen = Boolean(existingFloat && !existingFloat.hidden);
    const prevFloatItemId = activeFloatItemId;
    if (opts.triggerEl) lastFloatDrawerTrigger = opts.triggerEl;
    else if (!floatWasOpen || !existingFloat.contains(document.activeElement)) lastFloatDrawerTrigger = document.activeElement;
    if (opts.itemId) {
      activeFloatItemId = String(opts.itemId).trim();
      const wantPush = floatHistory.shouldPush(userGesture, floatWasOpen);
      const urlChanged = setSelectedItemInUrl(activeFloatItemId, { push: wantPush });
      floatHistory.recordOpen(wantPush && urlChanged === true, floatWasOpen);
    } else {
      activeFloatItemId = null;
      floatHistory.reset();
    }
    const { scrim, drawer } = ensureFloatDrawer();
    const t = document.getElementById("fdaiFloatDrawerTitle");
    const s = document.getElementById("fdaiFloatDrawerSub");
    const b = document.getElementById("fdaiFloatDrawerBadge");
    const bodyEl = document.getElementById("fdaiFloatDrawerBody");
    const footEl = document.getElementById("fdaiFloatDrawerFoot");
    if (t) t.textContent = opts.title || "상세 정보";
    if (s) s.textContent = opts.subtitle || opts.meta || "";
    if (b) {
      if (opts.badgeText) {
        b.className = `cs-badge tone-${opts.badgeTone || "live"}`;
        b.innerHTML = `<span class="cs-dot"></span>${escapeShellHtml(opts.badgeText)}`;
        b.hidden = false;
      } else b.hidden = true;
    }
    if (bodyEl) {
      if (opts.bodyHtml) {
        bodyEl.innerHTML = opts.bodyHtml;
      } else {
        const escD = escapeShellHtml;
        const proseHtml = opts.body ? `<div class="drawer-summary-card">${escD(opts.body)}</div>` : "";
        const factsHtml = Array.isArray(opts.facts) && opts.facts.length
          ? `<div class="drawer-kv-grid">${opts.facts.map(([k, v]) => `<div class="drawer-kv-cell"><dt>${escD(k)}</dt><dd>${escD(v)}</dd></div>`).join("")}</div>`
          : "";
        const techHtml = Array.isArray(opts.techFacts) && opts.techFacts.length
          ? `<details class="drawer-tech-details"><summary><span>기술 상세 (${opts.techFacts.length}개 항목)</span><span class="drawer-tech-hint">펼쳐서 확인</span></summary><div class="drawer-tech-list">${opts.techFacts.map(([k, v]) => `<div class="drawer-tech-row"><span>${escD(k)}</span><code class="cell-mono">${escD(v)}</code></div>`).join("")}</div></details>`
          : "";
        bodyEl.innerHTML = `${proseHtml}${factsHtml}${techHtml}`;
      }
    }
    const floatActions = planFloatDrawerActions(opts);
    const actionsEl = document.getElementById("fdaiFloatDrawerActions");
    if (actionsEl) {
      actionsEl.innerHTML = floatActions.length
        ? `<h4 class="drawer-block-title" id="fdaiFloatDrawerActionsTitle">다음 행동</h4><div class="drawer-next-list">${floatActions.map((l) => `<a class="cs-btn cs-btn-sm${l.primary ? " cs-btn-accent" : ""}" href="${escapeShellHtml(l.href)}">${escapeShellHtml(l.label)}</a>`).join("")}</div>`
        : "";
      actionsEl.hidden = floatActions.length === 0;
    }
    const floatCopyBtn = document.getElementById("fdaiFloatDrawerCopyLink");
    if (floatCopyBtn) floatCopyBtn.hidden = !activeFloatItemId;
    if (footEl) {
      // Footer anatomy matches the shared drawer: ask in chat + close. Links live in the actions block,
      // copy-link is a head tool, so there is one accent action at a time.
      const askPrompt = opts.askChatPrompt || (opts.title ? `${opts.title} 항목의 원인 자료와 권장 조치를 설명해 줘.` : "");
      const ask = askPrompt ? `<button type="button" class="cs-btn cs-btn-sm${floatActions.length ? "" : " cs-btn-accent"}" id="fdaiFloatDrawerAsk">이 항목 채팅으로 질문</button>` : "";
      footEl.innerHTML = `<div class="toolbar-inline">${ask}<button type="button" class="cs-btn cs-btn-sm" id="fdaiFloatDrawerDismiss">닫기</button></div>`;
      document.getElementById("fdaiFloatDrawerDismiss")?.addEventListener("click", () => closeFloatingDrawer(false, { viaUi: true }));
      document.getElementById("fdaiFloatDrawerAsk")?.addEventListener("click", () => {
        const focusContext = opts.focusContext && typeof opts.focusContext === "object"
          ? opts.focusContext
          : {
              source_domain: activeDomain || "",
              source_panel: currentPanelId || "",
              entity_kind: inferFocusEntityKind(currentPanelId, opts.title, activeFloatItemId),
              entity_id: activeFloatItemId || "",
              display_title: opts.title || "",
              raw_reason: opts.rawReason || "",
            };
        closeFloatingDrawer(false);
        toggleChatSidebar(true);
        appendUserAndAgentTurn(askPrompt, { focusContext });
      });
    }
    scrim.hidden = false;
    drawer.hidden = false;
    syncInspectorPinState();
    if (bodyEl && (!floatWasOpen || prevFloatItemId !== activeFloatItemId)) bodyEl.scrollTop = 0;
    if (!floatWasOpen || !drawer.contains(document.activeElement)) {
      document.getElementById("fdaiFloatDrawerClose")?.focus();
    }
  }
  function setInlineInspectorContent(asideEl, nodes) {
    if (!asideEl) return;
    const head = asideEl.querySelector(":scope > .cs-float-inline-head");
    const items = Array.isArray(nodes) ? nodes.filter(Boolean) : (nodes ? [nodes] : []);
    if (head) {
      asideEl.replaceChildren(head, ...items);
    } else {
      asideEl.replaceChildren(...items);
    }
  }
  window.fdaiSetInlineInspectorContent = setInlineInspectorContent;
  window.fdaiAskChatWithContext = (promptText, focusContext) => {
    toggleChatSidebar(true);
    appendUserAndAgentTurn(promptText, { focusContext });
  };

  // Shared Table Sorting & Formula-Safe UTF-8 BOM CSV Export
  function csvSafeCell(raw) {
    let s = String(raw == null ? "" : raw).replace(/\r?\n/g, " ").trim();
    if (/^[=+\-@\t\r]/.test(s)) s = "'" + s;
    if (/[",]/.test(s)) return `"${s.replace(/"/g, '""')}"`;
    return s;
  }

  function parseSortableValue(cell) {
    if (!cell) return { num: NaN, str: "" };
    const explicit = cell.getAttribute("data-sort-val");
    const raw = explicit != null ? explicit : (cell.textContent || "").trim();
    const cleaned = raw.replace(/[₩$,%건회초분ms,]/g, "").trim();
    if (cleaned !== "" && /^-?\d+(\.\d+)?$/.test(cleaned)) {
      return { num: Number(cleaned), str: raw };
    }
    return { num: NaN, str: raw.toLowerCase() };
  }

  function initSortableTable(tableEl) {
    if (!tableEl || tableEl.dataset.fdaiSortBound === "1") return;
    tableEl.dataset.fdaiSortBound = "1";
    const headers = Array.from(tableEl.querySelectorAll("thead th[data-sort-key]"));
    headers.forEach((th) => {
      th.setAttribute("tabindex", "0");
      const runSort = () => {
        const tbody = tableEl.tBodies && tableEl.tBodies[0];
        if (!tbody) return;
        const colIdx = th.cellIndex;
        const cur = th.getAttribute("aria-sort");
        const nextDir = cur === "ascending" ? "descending" : "ascending";
        headers.forEach((h) => h.removeAttribute("aria-sort"));
        th.setAttribute("aria-sort", nextDir);
        const rows = Array.from(tbody.rows);
        rows.sort((ra, rb) => {
          const a = parseSortableValue(ra.cells[colIdx]);
          const b = parseSortableValue(rb.cells[colIdx]);
          let cmp = 0;
          const activeLocale = document.documentElement.lang === "en" ? "en" : "ko";
          if (!Number.isNaN(a.num) && !Number.isNaN(b.num)) cmp = a.num - b.num;
          else cmp = a.str.localeCompare(b.str, activeLocale);
          return nextDir === "ascending" ? cmp : -cmp;
        });
        rows.forEach((r) => tbody.appendChild(r));
      };
      th.addEventListener("click", runSort);
      th.addEventListener("keydown", (ev) => {
        if (ev.key === "Enter" || ev.key === " ") { ev.preventDefault(); runSort(); }
      });
    });
  }

  function exportTableCsv(tableEl, filename) {
    if (!tableEl) return;
    const headers = Array.from(tableEl.querySelectorAll("thead th")).map((th) => csvSafeCell(th.textContent || ""));
    const tbody = tableEl.tBodies && tableEl.tBodies[0];
    const rows = tbody ? Array.from(tbody.rows).filter((r) => !r.hidden && r.style.display !== "none") : [];
    const lines = [headers.join(",")];
    rows.forEach((r) => {
      const vals = Array.from(r.cells).map((td) => csvSafeCell(td.textContent || ""));
      lines.push(vals.join(","));
    });
    const blob = new Blob(["\uFEFF" + lines.join("\n")], { type: "text/csv;charset=utf-8;" });
    const url = URL.createObjectURL(blob);
    const a = document.createElement("a");
    a.href = url;
    a.download = filename || `fdai-export-${new Date().toISOString().slice(0, 10)}.csv`;
    document.body.appendChild(a);
    a.click();
    a.remove();
    window.setTimeout(() => URL.revokeObjectURL(url), 1000);
    showToast(`표 데이터 ${rows.length}건을 CSV로 내보냈습니다.`);
  }

  document.addEventListener("click", (ev) => {
    const btn = ev.target && ev.target.closest ? ev.target.closest("button[data-csv-table]") : null;
    if (!btn) return;
    const sel = btn.getAttribute("data-csv-table");
    const tbl = sel ? document.querySelector(sel) : null;
    if (tbl) exportTableCsv(tbl, btn.getAttribute("data-csv-name") || undefined);
  });

  window.fdaiV4Table = {
    initSortable: initSortableTable,
    initAll: () => document.querySelectorAll("table[data-sortable]").forEach(initSortableTable),
    exportCsv: exportTableCsv,
    csvSafeCell,
  };
  window.fdaiShowToast = showToast;
  window.fdaiOpenFloatingDrawer = openFloatingDrawer;
  window.fdaiCloseFloatingDrawer = closeFloatingDrawer;

  // Phase 2: Collapsible Left Tree / Facet Rail ([◀ 접기] / [▶ 탐색 패널])
  function initCollapsibleLeftRails() {
    const RAIL_SELECTOR = ".graph-tree, .gov-rules-rail, .wb-col-list, .ops-facet-rail, .ag-left-rail, .facet-rail";
    document.querySelectorAll(".panel-view[data-panel-id]").forEach((panel) => {
      const pid = panel.getAttribute("data-panel-id") || "";
      const rails = Array.from(panel.querySelectorAll(RAIL_SELECTOR));
      rails.forEach((rail, idx) => {
        if (rail.hasAttribute("data-collapsible-left-rail")) return;
        const grid = rail.parentElement;
        if (!grid) return;
        const visibleKids = Array.from(grid.children).filter((c) => c.tagName !== "SCRIPT" && c.getAttribute("data-float-inspector") !== "panel");
        if (visibleKids.length < 2 || visibleKids[0] !== rail) return;
        rail.setAttribute("data-collapsible-left-rail", "true");
        const storeKey = `fdai-left-rail-collapsed:${pid}:${idx}`;
        const label = rail.getAttribute("aria-label") || "탐색 · 필터";
        const bar = document.createElement("div");
        bar.className = "cs-rail-collapse-bar";
        bar.innerHTML = `<span>${label}</span><button type="button" class="cs-rail-collapse-btn" data-rail-collapse aria-label="좌측 탐색 패널 접기">◀ 접기</button>`;
        rail.prepend(bar);

        const host = grid.closest(".graph-wb")?.querySelector(".graph-toolbar")
          || grid.querySelector(".wb-center-head, .gov-rules-toolbar, .ag-toolbar, .card-head")
          || panel.querySelector(".graph-toolbar, .stat-strip");
        let restoreBtn = null;
        if (host) {
          restoreBtn = document.createElement("button");
          restoreBtn.type = "button";
          restoreBtn.className = "cs-btn cs-btn-sm cs-rail-restore-btn";
          restoreBtn.setAttribute("data-rail-restore", `${pid}:${idx}`);
          restoreBtn.textContent = "▶ 탐색 패널";
          restoreBtn.hidden = true;
          host.prepend(restoreBtn);
        }
        const applyCollapsed = (collapsed) => {
          grid.setAttribute("data-left-rail-collapsed", collapsed ? "true" : "false");
          if (restoreBtn) restoreBtn.hidden = !collapsed;
          try { window.localStorage.setItem(storeKey, collapsed ? "1" : "0"); } catch (_e) { if (window.__fdaiReportDiag) window.__fdaiReportDiag("shell", _e); }
          window.requestAnimationFrame(() => window.dispatchEvent(new Event("resize")));
        };
        bar.querySelector("[data-rail-collapse]")?.addEventListener("click", () => applyCollapsed(true));
        restoreBtn?.addEventListener("click", () => applyCollapsed(false));
        try {
          if (window.localStorage.getItem(storeKey) === "1") applyCollapsed(true);
        } catch (_e) { if (window.__fdaiReportDiag) window.__fdaiReportDiag("shell", _e); }
      });
    });
  }

  // =========================================================================
  // Global Fullscreen Settings Navigation (/settings/* Single Source of Truth)
  // Records the last non-settings URL so the top-right Close (× ESC) button
  // always returns cleanly to the caller view without duplicate overlay state.
  // =========================================================================
  const SETTINGS_RETURN_URL_KEY = "fdai-last-non-settings-url";

  function recordReturnUrlBeforeSettings() {
    try {
      const cleanPath = (location.pathname || "/").replace(/\/+$/, "") || "/";
      if (cleanPath !== "/settings" && !cleanPath.startsWith("/settings/")) {
        sessionStorage.setItem(
          SETTINGS_RETURN_URL_KEY,
          `${location.pathname}${location.search}${location.hash}`
        );
      }
    } catch (_e) { if (window.__fdaiReportDiag) window.__fdaiReportDiag("shell", _e); }
  }

  document.addEventListener("click", (ev) => {
    const link = ev.target?.closest?.("a[href]");
    if (!link) return;
    const rawHref = link.getAttribute("href") || "";
    if (rawHref === "/settings" || rawHref.startsWith("/settings/") || rawHref.startsWith("/settings?")) {
      recordReturnUrlBeforeSettings();
    }
  }, true);

  function openSettingsOverlay(panelId, _triggerEl) {
    closeFloatingDrawer();
    const explorer = document.getElementById("fdaiExplorer");
    if (explorer && !explorerPinned) explorer.hidden = true;
    const targetPanel = (panelId && String(panelId).startsWith("settings-"))
      ? String(panelId)
      : "settings-general";
    const cleanPath = (location.pathname || "/").replace(/\/+$/, "") || "/";
    if (cleanPath === "/settings" || cleanPath.startsWith("/settings/")) {
      const navBtn = document.querySelector(`#slUnifiedNav [data-sl-nav="${targetPanel}"], .settings-nav [data-sl-nav="${targetPanel}"]`);
      if (navBtn) {
        navBtn.click();
      }
      return;
    }
    recordReturnUrlBeforeSettings();
    window.location.assign(panelUrl(targetPanel));
  }

  function closeSettingsOverlay(_force) {
    const closeBtn = document.getElementById("slCloseSettingsBtn");
    if (closeBtn) {
      closeBtn.click();
    }
  }

  window.fdaiOpenSettingsOverlay = openSettingsOverlay;
  window.fdaiCloseSettingsOverlay = closeSettingsOverlay;


  window.addEventListener("popstate", () => {
    dismissedDeepLinkInspectorKeys.clear();
    // Back/Forward is the source of truth: close a shared drawer whose item left the URL, without rewriting history.
    const popBd = document.getElementById("fdaiDrawerBackdrop");
    if (popBd && !popBd.hidden && (getSelectedItemFromUrl() || "") !== (activeDrawerItemId || "")) {
      closeDrawer({ fromHistory: true });
    }
    closeFloatingDrawer();
    const pid = panelFromLocation();
    if (pid && document.querySelector(`.panel-view[data-panel-id="${pid}"]`)) {
      activatePanel(pid);
      window.dispatchEvent(new CustomEvent("fdai:panelchange", { detail: { panelId: pid, url: location.pathname } }));
    }
    window.dispatchEvent(new CustomEvent("fdai:urlstatechange", {
      detail: { params: FdaiUrlState.get(), url: `${location.pathname}${location.search}${location.hash}`, source: "popstate" }
    }));
    window.dispatchEvent(new CustomEvent("fdai:selectionchange", {
      detail: { itemId: getSelectedItemFromUrl() || null, panelId: pid || currentPanelId, url: location.href, source: "popstate" }
    }));
  });
  window.addEventListener("hashchange", () => {
    closeFloatingDrawer();
    const m = location.hash.match(/tab=([a-z0-9-]+)/i);
    if (m) navigatePanel(m[1], true);
  });
  document.addEventListener("keydown", (e) => {
    if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "k") {
      e.preventDefault();
      openCommandPalette();
    } else if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "j") {
      e.preventDefault();
      toggleChatSidebar();
    } else if ((e.ctrlKey || e.metaKey) && e.key === ",") {
      e.preventDefault();
      const closeBtn = document.getElementById("slCloseSettingsBtn");
      if (closeBtn) closeBtn.click();
      else openSettingsOverlay("settings-general");
    } else if (e.key === "Tab") {
      // Modal detail panels keep keyboard focus inside; docked (non-modal) panels do not trap.
      const trapRoot = activeModalDetailRoot();
      if (trapRoot && !isOtherDialogFocused(trapRoot)) {
        FdaiDetailPanelKit.trapTabKey(e, trapRoot, document.activeElement);
      }
    } else if (e.key === "Escape") {
      // One layer per Escape: skip when another handler already consumed this key press.
      if (e.defaultPrevented) return;
      const cmd = document.getElementById("fdaiCmdBackdrop");
      if (cmd && !cmd.hidden) { cmd.hidden = true; e.preventDefault(); return; }
      const helpPop = document.getElementById("fdaiPageHelpPop");
      if (helpPop && !helpPop.hidden) {
        helpPop.hidden = true;
        document.getElementById("fdaiPageHelpBtn")?.setAttribute("aria-expanded", "false");
        e.preventDefault();
        return;
      }
      // A dialog stacked above the detail panel owns this Escape through its own handler.
      if (isDetailLayerOpen() && isOtherDialogFocused(activeModalDetailRoot())) return;
      const fd = document.getElementById("fdaiFloatDrawer");
      if ((fd && !fd.hidden) || activeInlineInspector) { closeFloatingDrawer(false, { viaUi: true }); e.preventDefault(); return; }
      const bd = document.getElementById("fdaiDrawerBackdrop");
      if (bd && !bd.hidden) { closeDrawer({ viaUi: true }); e.preventDefault(); return; }
      if (chatOpen && !chatFullscreen && dockHistoryOpen) { dockHistoryOpen = false; syncChatVisibility(); return; }
      if (chatFullscreen) { setChatFullscreen(false); return; }
      if (chatOpen) toggleChatSidebar(false);
    }
  });

  // Component-First Crisp 1:1 SVG Chart Reflow & Max-Font Scale Guard
  // Guarantees 12px <= rendered SVG text <= 16px across 1280px, 1440px, 1920px, 2560px & 390px
  function mapSvgPathD(d, mx, my) {
    const tokens = d.match(/[a-zA-Z]|[-+]?(?:\d*\.\d+|\d+)(?:[eE][-+]?\d+)?/g);
    if (!tokens) return d;
    let out = [];
    let cmd = "";
    let i = 0;
    const isCmd = (t) => /^[a-zA-Z]$/.test(t);
    while (i < tokens.length) {
      if (isCmd(tokens[i])) {
        cmd = tokens[i++];
        out.push(cmd);
        continue;
      }
      if (cmd === "M" || cmd === "L" || cmd === "T") {
        const x = parseFloat(tokens[i++]), y = parseFloat(tokens[i++]);
        out.push(`${mx(x).toFixed(1)},${my(y).toFixed(1)}`);
      } else if (cmd === "H") {
        out.push(mx(parseFloat(tokens[i++])).toFixed(1));
      } else if (cmd === "V") {
        out.push(my(parseFloat(tokens[i++])).toFixed(1));
      } else if (cmd === "Q" || cmd === "S") {
        const x1 = parseFloat(tokens[i++]), y1 = parseFloat(tokens[i++]);
        const x2 = parseFloat(tokens[i++]), y2 = parseFloat(tokens[i++]);
        out.push(`${mx(x1).toFixed(1)},${my(y1).toFixed(1)} ${mx(x2).toFixed(1)},${my(y2).toFixed(1)}`);
      } else if (cmd === "C") {
        const x1 = parseFloat(tokens[i++]), y1 = parseFloat(tokens[i++]);
        const x2 = parseFloat(tokens[i++]), y2 = parseFloat(tokens[i++]);
        const x3 = parseFloat(tokens[i++]), y3 = parseFloat(tokens[i++]);
        out.push(`${mx(x1).toFixed(1)},${my(y1).toFixed(1)} ${mx(x2).toFixed(1)},${my(y2).toFixed(1)} ${mx(x3).toFixed(1)},${my(y3).toFixed(1)}`);
      } else {
        out.push(tokens[i++]);
      }
    }
    return out.join(" ");
  }

  function snapshotChartSvgBase(svg) {
    if (!svg.hasAttribute("data-orig-vb")) {
      const vb = (svg.getAttribute("viewBox") || "").trim();
      const parts = vb.split(/[\s,]+/).map(Number);
      if (parts.length !== 4 || !parts[2] || !parts[3]) return false;
      svg.setAttribute("data-orig-vb", vb);
      svg.setAttribute("data-orig-vbw", String(parts[2]));
      svg.setAttribute("data-orig-vbh", String(parts[3]));
    }
    svg.querySelectorAll("g.forecast-marker").forEach((g) => {
      if (!g.hasAttribute("data-fg-cx")) {
        const c = g.querySelector("circle");
        if (c) {
          g.setAttribute("data-fg-cx", c.getAttribute("cx") || "0");
          g.setAttribute("data-fg-cy", c.getAttribute("cy") || "0");
        }
      }
    });
    svg.querySelectorAll("line, rect, circle, text, polyline, polygon, path").forEach((el) => {
      if (el.closest("defs") || el.closest("g.forecast-marker") || el.hasAttribute("data-ut-overlay")) return;
      ["x", "y", "x1", "y1", "x2", "y2", "cx", "cy", "width", "height", "points", "d"].forEach((attr) => {
        const key = `data-o-${attr}`;
        if (!el.hasAttribute(key) && el.hasAttribute(attr)) {
          el.setAttribute(key, el.getAttribute(attr));
        }
      });
    });
    return true;
  }

  function reflowChartSvg1to1(svg) {
    if (svg._reflowing) return;
    if (!snapshotChartSvgBase(svg)) return;
    const vbW = parseFloat(svg.getAttribute("data-orig-vbw") || "0");
    const vbH = parseFloat(svg.getAttribute("data-orig-vbh") || "0");
    if (vbW < 300 || vbH < 100) return;
    const host = svg.parentElement;
    if (!host) return;
    const hcs = window.getComputedStyle(host);
    const padX = (parseFloat(hcs.paddingLeft) || 0) + (parseFloat(hcs.paddingRight) || 0)
      + (parseFloat(hcs.borderLeftWidth) || 0) + (parseFloat(hcs.borderRightWidth) || 0);
    const availW = Math.floor(host.getBoundingClientRect().width - padX);
    if (availW < 240) return;

    svg._reflowing = true;
    try {
      const targetW = availW > vbW * 1.01 ? availW : vbW;
      const targetH = availW > vbW * 1.01
        ? Math.round(vbH * Math.min(1.22, 1 + (availW - vbW) / 4200))
        : vbH;
      const padL = vbW <= 600 ? 54 : 46;
      const padR = 20;
      const kx = targetW > vbW ? (targetW - padL - padR) / Math.max(1, vbW - padL - padR) : 1;
      const ky = targetH / vbH;
      const mx = (x) => (x <= padL ? x : padL + (x - padL) * kx);
      const my = (y) => y * ky;

      svg.setAttribute("viewBox", `0 0 ${targetW} ${targetH}`);
      svg.style.width = "100%";
      svg.style.maxWidth = "none";
      svg.style.height = availW > vbW * 1.01 ? `${targetH}px` : "auto";
      svg.style.maxHeight = `${Math.round(targetH * 1.08)}px`;

      svg.querySelectorAll("g.forecast-marker").forEach((g) => {
        const ax = parseFloat(g.getAttribute("data-fg-cx") || "0");
        const ay = parseFloat(g.getAttribute("data-fg-cy") || "0");
        const dx = mx(ax) - ax;
        const dy = my(ay) - ay;
        g.setAttribute("transform", Math.abs(dx) < 0.2 && Math.abs(dy) < 0.2 ? "" : `translate(${dx.toFixed(1)}, ${dy.toFixed(1)})`);
      });

      svg.querySelectorAll("line").forEach((el) => {
        if (el.closest("defs") || el.closest("g.forecast-marker") || el.hasAttribute("data-ut-overlay")) return;
        const x1 = el.getAttribute("data-o-x1"), x2 = el.getAttribute("data-o-x2");
        const y1 = el.getAttribute("data-o-y1"), y2 = el.getAttribute("data-o-y2");
        if (x1 !== null) el.setAttribute("x1", mx(parseFloat(x1)).toFixed(1));
        if (x2 !== null) el.setAttribute("x2", mx(parseFloat(x2)).toFixed(1));
        if (y1 !== null) el.setAttribute("y1", my(parseFloat(y1)).toFixed(1));
        if (y2 !== null) el.setAttribute("y2", my(parseFloat(y2)).toFixed(1));
      });

      svg.querySelectorAll("circle").forEach((el) => {
        if (el.closest("defs") || el.closest("g.forecast-marker") || el.hasAttribute("data-ut-overlay")) return;
        const cx = el.getAttribute("data-o-cx"), cy = el.getAttribute("data-o-cy");
        if (cx !== null) el.setAttribute("cx", mx(parseFloat(cx)).toFixed(1));
        if (cy !== null) el.setAttribute("cy", my(parseFloat(cy)).toFixed(1));
      });

      svg.querySelectorAll("rect").forEach((el) => {
        if (el.closest("defs") || el.closest("g.forecast-marker") || el.hasAttribute("data-ut-overlay")) return;
        const ox = el.getAttribute("data-o-x"), oy = el.getAttribute("data-o-y");
        const ow = el.getAttribute("data-o-width"), oh = el.getAttribute("data-o-height");
        if (ox === null || ow === null) return;
        const x = parseFloat(ox), w = parseFloat(ow);
        if (w > vbW * 0.14) {
          const nx = mx(x);
          const nw = Math.max(1, mx(x + w) - nx);
          el.setAttribute("x", nx.toFixed(1));
          el.setAttribute("width", nw.toFixed(1));
        } else {
          const nw = targetW > vbW ? Math.min(Math.round(w * Math.min(1.45, Math.sqrt(kx))), 68) : w;
          const center = mx(x + w / 2);
          el.setAttribute("x", (center - nw / 2).toFixed(1));
          el.setAttribute("width", nw.toFixed(1));
        }
        if (oy !== null) el.setAttribute("y", my(parseFloat(oy)).toFixed(1));
        if (oh !== null) el.setAttribute("height", (parseFloat(oh) * ky).toFixed(1));
      });

      svg.querySelectorAll("text").forEach((el) => {
        if (el.closest("defs") || el.closest("g.forecast-marker") || el.hasAttribute("data-ut-overlay")) return;
        const ox = el.getAttribute("data-o-x"), oy = el.getAttribute("data-o-y");
        if (ox !== null) {
          const x = parseFloat(ox);
          const anchor = el.getAttribute("text-anchor") || "";
          const nx = (anchor === "end" && x <= padL) ? x : mx(x);
          el.setAttribute("x", nx.toFixed(1));
        }
        if (oy !== null) el.setAttribute("y", my(parseFloat(oy)).toFixed(1));
      });

      svg.querySelectorAll("polyline, polygon").forEach((el) => {
        if (el.closest("defs") || el.closest("g.forecast-marker") || el.hasAttribute("data-ut-overlay")) return;
        const op = el.getAttribute("data-o-points");
        if (!op) return;
        const mapped = op.trim().split(/\s+/).map((pair) => {
          const [px, py] = pair.split(",").map(Number);
          if (Number.isNaN(px) || Number.isNaN(py)) return pair;
          return `${mx(px).toFixed(1)},${my(py).toFixed(1)}`;
        }).join(" ");
        el.setAttribute("points", mapped);
      });

      svg.querySelectorAll("path").forEach((el) => {
        if (el.closest("defs") || el.closest("g.forecast-marker") || el.hasAttribute("data-ut-overlay")) return;
        const od = el.getAttribute("data-o-d");
        if (!od) return;
        el.setAttribute("d", mapSvgPathD(od, mx, my));
      });
    } finally {
      svg._reflowing = false;
    }
  }

  function capDiagramSvgScale(svg) {
    const vb = (svg.getAttribute("viewBox") || "").trim().split(/[\s,]+/).map(Number);
    if (vb.length !== 4 || vb[2] < 300 || vb[3] < 100) return;
    if (!svg.hasAttribute("data-orig-vbw")) {
      svg.setAttribute("data-orig-vbw", String(vb[2]));
      svg.setAttribute("data-orig-vbh", String(vb[3]));
    }
    const vbW = parseFloat(svg.getAttribute("data-orig-vbw"));
    const vbH = parseFloat(svg.getAttribute("data-orig-vbh"));
    const zoom = parseFloat(svg.getAttribute("data-zoom") || "1");
    const baseCap = window.innerWidth >= 1680 ? 1.15 : 1.10;
    const cap = baseCap * zoom;
    svg.style.flex = "0 0 auto";
    svg.style.maxWidth = `${Math.round(vbW * cap)}px`;
    svg.style.maxHeight = `${Math.round(vbH * cap)}px`;
    svg.style.minHeight = `${Math.round(vbH * Math.min(1, zoom))}px`;
    svg.style.height = "auto";
    svg.style.margin = "0 auto";
    svg.style.display = "block";
    if (zoom <= 1) svg.style.width = "100%";
  }

  function isReflowableChartSvg(svg) {
    if (svg.classList.contains("main-chart-svg") || svg.classList.contains("sl-cal-svg")) return true;
    const aria = svg.getAttribute("aria-label") || "";
    return aria.includes("추이 차트") || aria.includes("누적 막대") || aria.includes("보정 곡선");
  }

  function initCrispSvgScaleGuard() {
    const chartSvgs = new Set();
    const bindSvg = (svg) => {
      if (!(svg instanceof SVGSVGElement)) return;
      if (svg.classList.contains("kpi-spark")) {
        svg.querySelectorAll("path, polyline, line").forEach((el) => el.setAttribute("vector-effect", "non-scaling-stroke"));
        return;
      }
      const vb = (svg.getAttribute("viewBox") || "").trim().split(/[\s,]+/).map(Number);
      if (vb.length !== 4 || vb[2] < 300 || vb[3] < 100) return;
      if (isReflowableChartSvg(svg)) {
        if (!chartSvgs.has(svg)) {
          chartSvgs.add(svg);
          const mo = new MutationObserver(() => {
            if (svg._reflowing) return;
            window.requestAnimationFrame(() => reflowChartSvg1to1(svg));
          });
          mo.observe(svg, { childList: true });
        }
        reflowChartSvg1to1(svg);
      } else if (svg.querySelector("text")) {
        capDiagramSvgScale(svg);
      }
    };

    const scanAll = () => {
      document.querySelectorAll("svg").forEach(bindSvg);
    };
    scanAll();
    const main = document.getElementById("fdaiMain") || document.body;
    let svgScanTimer = 0;
    const scheduleSvgScan = () => {
      if (svgScanTimer) return;
      svgScanTimer = window.setTimeout(() => {
        svgScanTimer = 0;
        window.requestAnimationFrame(scanAll);
      }, 60);
    };
    const domObs = new MutationObserver((records) => {
      for (let i = 0; i < records.length; i += 1) {
        const added = records[i].addedNodes;
        for (let j = 0; j < added.length; j += 1) {
          const n = added[j];
          if (n instanceof SVGSVGElement || (n instanceof Element && n.querySelector("svg"))) {
            scheduleSvgScan();
            return;
          }
        }
      }
    });
    domObs.observe(main, { childList: true, subtree: true });
    let chartResizeRaf = 0;
    window.addEventListener("resize", () => {
      if (chartResizeRaf) return;
      chartResizeRaf = window.requestAnimationFrame(() => {
        chartResizeRaf = 0;
        chartSvgs.forEach((svg) => reflowChartSvg1to1(svg));
      });
    }, { passive: true });
    const refreshCharts = () => {
      window.requestAnimationFrame(() => {
        scanAll();
        chartSvgs.forEach((svg) => reflowChartSvg1to1(svg));
      });
    };
    window.addEventListener("hashchange", refreshCharts);
    window.addEventListener("popstate", refreshCharts);
    window.addEventListener("fdai:panelchange", refreshCharts);
    document.addEventListener("click", (e) => {
      if (e.target instanceof Element && e.target.closest(".seg-btn, .hub-tab, [data-graph-view-btn], [data-mode-switch-btn], [data-rail-collapse], [data-rail-restore], [data-float-pin]")) {
        window.requestAnimationFrame(() => {
          scanAll();
          chartSvgs.forEach((svg) => reflowChartSvg1to1(svg));
        });
      }
    });
  }

  /* ==========================================================================
     Component-First Ultra-Fast Tooltip Engine (initUltraFastTooltips + fdaiTip)
     - 0ms open latency, singleton GPU translate3d layer, smart viewport clamp
     - First-class SVG chart crosshair/bar/scatter/donut/graph support
     - HTML heatmap/waterfall/bar/hex-tile/badge/icon/KPI/auto-truncation coverage
     ========================================================================== */
  function initUltraFastTooltips() {
    if (window.__fdaiUltraTipReady) return;
    window.__fdaiUltraTipReady = true;
    document.documentElement.classList.add("has-ut-engine");

    const SVG_NS = "http://www.w3.org/2000/svg";
    let tipEl = document.getElementById("fdaiUltraTip");
    if (!tipEl) {
      tipEl = document.createElement("div");
      tipEl.id = "fdaiUltraTip";
      tipEl.className = "cs-ut-tip";
      tipEl.setAttribute("role", "tooltip");
      tipEl.setAttribute("aria-hidden", "true");
      document.body.appendChild(tipEl);
    }

    const escTip = (v) => String(v == null ? "" : v)
      .replace(/&/g, "&amp;")
      .replace(/</g, "&lt;")
      .replace(/>/g, "&gt;")
      .replace(/"/g, "&quot;");

    const GLOSSARY = [
      { re: /\bT0\b/, title: "T0 결정론적 규칙 계층", body: "LLM 호출 없이 검증된 규칙·정책으로 즉시 처리하는 0ms 경로입니다.", tone: "live" },
      { re: /\bT1\b/, title: "T1 경량 분류·요약 계층", body: "저지연 경량 모델로 분류·정규화를 수행하며 위험 변경 권한은 없습니다.", tone: "auto" },
      { re: /\bT2\b/, title: "T2 심층 추론 계층", body: "잔여 모호성 해소에 한해 혼합 모델·검증기·승인 관문을 거쳐 실행됩니다.", tone: "human" },
      { re: /\bA4\b/, title: "A4 금지/즉시 차단 등급", body: "정책 위반 또는 비가역 위험으로 자동 실행이 전면 차단되는 등급입니다.", tone: "sec" },
      { re: /\bA3-H\b|\bA3\b/, title: "A3 고위험 승인 필수 등급", body: "운영자의 명시적 승인 없이는 절대 실행되지 않습니다(미응답 시 자동 거부).", tone: "human" },
      { re: /\bA2\b/, title: "A2 제한적 자동 복구 등급", body: "7대 안전장치와 롤백 검증이 통과된 범위에서만 제한 자동 실행됩니다.", tone: "live" },
      { re: /\bA1\b/, title: "A1 조회·진단 전용 등급", body: "상태 변경 없이 원천 지표·로그·토폴로지만 읽기 전용으로 조사합니다.", tone: "auto" },
      { re: /\bShadow\b|모의 검증/, title: "Shadow (관찰·모의 검증 모드)", body: "실제 인프라 변경 없이 판단·계획만 시뮬레이션하고 감사 기록으로 축적합니다.", tone: "sre" },
      { re: /\bEnforce\b|실제 적용/, title: "Enforce (실제 적용 모드)", body: "승격 심사를 통과한 작업만 7대 안전장치와 독립 효과 검증을 거쳐 적용합니다.", tone: "live" },
      { re: /\bHIL\b|승인 대기|승인 요청/, title: "사람 확인·승인 관문 (HIL)", body: "고위험 조치는 승인자와 실행자 분리 원칙에 따라 명시적 승인이 필요합니다.", tone: "human" },
      { re: /\bEWMA\b/, title: "EWMA 지수 가중 이동 평균", body: "최근 관측값에 높은 가중치를 부여해 +5분 임계치 도달을 선행 예측합니다.", tone: "sre" },
      { re: /\bMTTR\b/, title: "MTTR (평균 복구 시간)", body: "장애 탐지 시점부터 독립 관측으로 서비스 정상 회복이 검증될 때까지의 시간입니다.", tone: "live" },
      { re: /\bECE\b/, title: "ECE (예측 보정 오차)", body: "예측 확률과 실제 발생 빈도의 평균 차이로 0.05 이하를 양호 기준으로 봅니다.", tone: "live" },
      { re: /\bMCSB\b/, title: "MCSB (Microsoft Cloud Security Benchmark)", body: "Azure 보안 통제 표준 프레임워크 기준입니다.", tone: "auto" },
      { re: /\bCAF\b/, title: "CAF (Cloud Adoption Framework)", body: "클라우드 거버넌스·아키텍처 운영 모범 사례 기준입니다.", tone: "auto" },
      { re: /\bWARA\b/, title: "WARA (Well-Architected Reliability)", body: "복원력·가용성·장애 격리 검증 기준입니다.", tone: "auto" },
      { re: /\bMSRC\b/, title: "MSRC 보안 권고", body: "취약점·CVE 대응 보안 패치 및 완화 기준입니다.", tone: "sec" },
      { re: /\bSLO\b/, title: "SLO (서비스 수준 목표)", body: "가용성·응답 지연·오류 예산의 정량적 운영 목표입니다.", tone: "live" },
      { re: /\bRCA\b/, title: "RCA (원인 분석)", body: "검증된 시간·관계 근거를 연결해 근본 원인과 무관 이벤트를 분리합니다.", tone: "sre" },
      { re: /\bFOCUS\b/, title: "FOCUS 원가 표준 스키마", body: "클라우드 비용 귀속·구독별 원가 정산을 위한 표준 데이터 포맷입니다.", tone: "auto" },
      { re: /SHA-256|원장|봉인/, title: "SHA-256 해시 체인 감사 봉인", body: "변조 방지를 위해 이전 기록 해시와 연결된 2단계 감사 증적입니다.", tone: "live" },
      { re: /미수집|데이터 없음|미연결/, title: "미측정 · 데이터 없음 보존 원칙", body: "수집되지 않은 값은 0이나 정상으로 대체하지 않고 미수집 상태로 명시합니다.", tone: "neutral" },
      { re: /조회 전용|읽기 전용|READ-ONLY/i, title: "조회 전용 안전 경계", body: "이 경로는 어떠한 인프라 상태 변경도 수행하지 않는 읽기 전용 관측입니다.", tone: "auto" }
    ];

    const AGENT_ROLES = {
      Odin: ["총괄 오케스트레이터", "전체 제어 루프 조율 및 우선순위 중재", "live"],
      Heimdall: ["실시간 이상 탐지", "메트릭·로그 스트림 감시 및 초기 경보 분류", "live"],
      Huginn: ["원천 관측·수집", "Azure/K8s/비용 원천 텔레메트리 수집", "auto"],
      Freyr: ["예측·용량 선행 추정", "EWMA 포화 예측 및 시계열 보정", "sre"],
      Forseti: ["정책·위험 거버넌스", "Rego/OPA 정책 검증 및 A1~A4 위험 판정", "sre"],
      Njord: ["비용 거버넌스 (FinOps)", "구독 원가·유휴 자원·예산 이상 감시", "auto"],
      Loki: ["카오스·내성 리허설", "격리 실험 환경 장애 주입 및 복원력 검증", "sec"],
      Var: ["승인 관문 관리 (HIL)", "고위험 조치 사람 승인 요청 및 만료·거부 통제", "human"],
      Thor: ["격리 실행기", "승인·7대 안전장치 통과 작업의 멱등 실행 및 롤백", "human"],
      Vidar: ["독립 효과 검증", "실행 후 독립 관측 지표로 실제 회복 여부 확인", "live"],
      Bragi: ["운영 설명·대화", "근거 기반 한국어·영어 자연어 브리핑 생성", "auto"],
      Saga: ["감사 원장·증적", "2단계 SHA-256 해시 체인 감사 기록 및 리플레이", "live"],
      Mimir: ["온톨로지·원인 추론", "관계 그래프 탐색 및 근본 원인(RCA) 상관 분석", "auto"],
      Tyr: ["보안·취약점 통제", "보안 기준선·키 볼트·네트워크 노출 차단", "sec"],
      Freya: ["승격·품질 보증", "Shadow→Enforce 승격 심사 및 회귀 강등 감시", "live"]
    };

    let visible = false;
    let lastPayloadKey = "";
    let tipWidth = 220;
    let tipHeight = 48;

    function parseUtRows(raw) {
      if (!raw) return [];
      return String(raw).split(";").map((pair) => {
        const idx = pair.indexOf("|");
        if (idx < 0) return null;
        const k = pair.slice(0, idx).trim();
        const v = pair.slice(idx + 1).trim();
        return k && v ? { k, v } : null;
      }).filter(Boolean);
    }

    function enrichChartTooltipPayload(el, base) {
      const p = Object.assign({}, base);
      let rows = Array.isArray(p.rows) ? [...p.rows] : [];
      if (!rows.length && el instanceof Element) {
        const attrRows = el.getAttribute("data-ut-rows")
          || el.getAttribute("data-drawer-facts")
          || el.closest(".forecast-marker[data-drawer-facts]")?.getAttribute("data-drawer-facts");
        if (attrRows) rows = parseUtRows(attrRows);
      }

      // Auto-enrich legacy scatter plot points ONLY when structured data-ut-title / data-ut-rows are absent
      const rawTip = (el instanceof Element ? (el.getAttribute("data-tip-text") || "") : "") || p.body || "";
      const hasStructuredUt = el instanceof Element && Boolean(el.getAttribute("data-ut-title")) && (rows.length > 0 || Boolean(el.getAttribute("data-ut-body")));
      if (el instanceof Element && el.classList.contains("scatter-pt") && rawTip && !hasStructuredUt) {
        const parts = rawTip.split("·").map((s) => s.trim()).filter(Boolean);
        const ts = parts[0] || "";
        const cat = parts[1] || "관측 이벤트";
        const detailRaw = parts.slice(2).join(" · ");
        const riskM = detailRaw.match(/\(위험도\s*(\d+)\)/);
        const riskScore = riskM ? riskM[1] : "";
        const detail = detailRaw.replace(/\s*\(위험도\s*\d+\)\s*/, "").trim();
        const resM = detail.match(/([a-z0-9]+-[a-z0-9-]+|HIL-\d+|CVE-\d+-\d+)/i);
        const targetRes = resM ? resM[1] : "구독 전체";
        const isHuman = /사람|HIL|승인/.test(cat);
        const isSec = /보안|취약|CVE|만료/.test(cat);
        const isSre = /SRE|이상|포화|지연/.test(cat);
        const tone = isHuman ? "human" : isSec ? "sec" : isSre ? "sre" : "live";
        const agent = isHuman ? "Var (승인 관문)" : isSec ? "Tyr · Forseti" : isSre ? "Heimdall · Freyr" : "Heimdall (자동 감시)";
        const auth = isHuman ? "승인 후 조치 (HIL)" : isSec ? "감시 · 승인 검토" : isSre ? "감시 전용 · 사전 예측" : "자동 조치 · 알림 억제";
        p.title = `${cat} · ${targetRes}`;
        p.val = riskScore ? `위험도 ${riskScore}` : (p.val || "");
        p.body = detail || rawTip;
        p.tone = tone;
        rows = [
          { k: "관측 시각", v: ts || "실시간" },
          { k: "대상 리소스", v: targetRes },
          { k: "담당 에이전트", v: agent },
          { k: "조치 권한", v: auth, tone }
        ];
        p.meta = "클릭 시 우측 상세 드로어에서 감사 근거와 이동 링크를 확인합니다";
      } else if (el instanceof Element && el.tagName.toLowerCase() === "rect" && el.closest("svg") && !rows.length) {
        const utTitle = el.getAttribute("data-ut-title") || p.title || "";
        const utVal = el.getAttribute("data-ut-val") || p.val || "";
        const utMeta = el.getAttribute("data-ut-meta") || p.meta || "";
        const segParts = utTitle.split("·").map((s) => s.trim());
        const bucket = segParts[0] || "구간";
        const series = segParts[1] || seriesNameFromTone(p.tone);
        const totalM = utMeta.match(/구간 총\s*([\d,]+건)\s*중\s*([\d.]+%)/);
        const suppressM = utMeta.match(/사람 핵심 알림\s*(\d+건)\s*·\s*억제\s*(\d+건)/);
        if (totalM) {
          rows = [
            { k: "시간 구간", v: bucket },
            { k: "이벤트 분류", v: series, tone: p.tone || "auto" },
            { k: "건수 / 점유율", v: `${utVal} (${totalM[2]})` },
            { k: "구간 전체 합계", v: totalM[1] }
          ];
          p.meta = "클릭 시 해당 구간의 상세 분석 드로어를 엽니다";
        } else if (suppressM) {
          rows = [
            { k: "기간 구간", v: bucket },
            { k: "규칙 탐지 문제", v: utVal, tone: "live" },
            { k: "사람 핵심 알림", v: suppressM[1], tone: "human" },
            { k: "노이즈 억제", v: suppressM[2] }
          ];
          p.meta = "클릭 시 해당 기간의 규칙별 상세 드로어를 엽니다";
        }
      } else if (el instanceof Element && el.closest(".domain-bar-row") && !rows.length) {
        const dRow = el.closest(".domain-bar-row");
        const spans = dRow.querySelectorAll(":scope > span");
        const name = spans[0]?.textContent?.trim() || p.title || "운영 영역";
        const total = spans[spans.length - 1]?.textContent?.trim() || "";
        const segs = Array.from(dRow.querySelectorAll(".bar-track > span"));
        p.title = `${name} 이벤트 분해`;
        p.val = total ? (total.endsWith("건") ? `총 ${total}` : `총 ${total}건`) : "";
        rows = segs.map((s) => {
          const t = toneFromColorStr(s.style.background || "");
          return { k: seriesNameFromTone(t), v: s.style.width || "-", tone: t };
        });
        p.meta = "클릭 시 해당 영역 상세 드로어를 엽니다";
      }

      if (rows.length) p.rows = rows;
      return p;
    }

    function normalizePayload(raw) {
      if (!raw) return null;
      if (typeof raw === "string") {
        const s = raw.trim();
        if (!s) return null;
        return { title: s };
      }
      if (!raw.title && !raw.body && !raw.meta && !(raw.rows && raw.rows.length)) return null;
      return raw;
    }

    function renderTipContent(p) {
      const lang = window.fdaiV4I18n?.getLang?.() || document.documentElement.lang || "ko";
      const tTip = (v) =>
        v && window.fdaiV4I18n && typeof window.fdaiV4I18n.t === "function"
          ? window.fdaiV4I18n.t(String(v))
          : String(v ?? "");
      const key = `${lang}|${JSON.stringify(p)}`;
      if (key === lastPayloadKey) return;
      lastPayloadKey = key;
      const parts = [];
      if (p.title || p.val || p.value || p.kbd) {
        const dot = p.tone ? `<span class="cs-ut-dot" data-tone="${escTip(p.tone)}"></span>` : "";
        const val = p.val || p.value ? `<span class="cs-ut-val">${escTip(tTip(p.val || p.value))}</span>` : "";
        const kbd = p.kbd ? `<kbd class="cs-ut-kbd">${escTip(p.kbd)}</kbd>` : "";
        parts.push(
          `<div class="cs-ut-head"><span class="cs-ut-title-wrap">${dot}<span class="cs-ut-title">${escTip(tTip(p.title || ""))}</span></span>${val}${kbd}</div>`
        );
      }
      if (p.body) parts.push(`<div class="cs-ut-body">${escTip(tTip(p.body))}</div>`);
      if (p.rows && p.rows.length) {
        parts.push(
          `<div class="cs-ut-rows">${p.rows.map((r) => {
            const rd = r.tone ? `<span class="cs-ut-dot" data-tone="${escTip(r.tone)}"></span>` : "";
            return `<div class="cs-ut-row"><span class="cs-ut-row-k">${rd}${escTip(tTip(r.k))}</span><span class="cs-ut-row-v">${escTip(tTip(r.v))}</span></div>`;
          }).join("")}</div>`
        );
      }
      if (p.meta) parts.push(`<div class="cs-ut-meta">${escTip(tTip(p.meta))}</div>`);
      tipEl.innerHTML = parts.join("");
      const rect = tipEl.getBoundingClientRect();
      tipWidth = rect.width || 220;
      tipHeight = rect.height || 44;
    }

    function positionTip(x, y, preferAbove = true) {
      const vw = window.innerWidth;
      const vh = window.innerHeight;
      const pad = 10;
      const offset = 14;
      let tx = x + offset;
      let ty = preferAbove ? y - tipHeight - offset : y + offset;
      if (tx + tipWidth + pad > vw) tx = x - tipWidth - offset;
      if (tx < pad) tx = Math.max(pad, Math.min(vw - tipWidth - pad, x - tipWidth / 2));
      if (ty < pad) ty = y + offset + 4;
      if (ty + tipHeight + pad > vh) ty = Math.max(pad, y - tipHeight - offset);
      tipEl.style.transform = `translate3d(${Math.round(tx)}px, ${Math.round(ty)}px, 0)`;
    }

    function showTip(payload, anchor) {
      const p = normalizePayload(payload);
      if (!p) return hideTip();
      renderTipContent(p);
      if (!visible) {
        visible = true;
        tipEl.classList.add("is-visible");
        tipEl.setAttribute("aria-hidden", "false");
        const r = tipEl.getBoundingClientRect();
        tipWidth = r.width || tipWidth;
        tipHeight = r.height || tipHeight;
      }
      if (anchor && typeof anchor.x === "number" && typeof anchor.y === "number") {
        positionTip(anchor.x, anchor.y, true);
      } else if (anchor instanceof Element) {
        const r = anchor.getBoundingClientRect();
        positionTip(r.left + r.width / 2, r.top, true);
      } else if (anchor && typeof anchor.left === "number") {
        positionTip(anchor.left + (anchor.width || 0) / 2, anchor.top, true);
      }
    }

    function moveTip(x, y) {
      if (!visible) return;
      positionTip(x, y, true);
    }

    function hideTip() {
      if (!visible) return;
      visible = false;
      tipEl.classList.remove("is-visible");
      tipEl.setAttribute("aria-hidden", "true");
    }

    function toneFromColorStr(c) {
      const s = (c || "").toLowerCase();
      if (s.includes("sec") || s.includes("a63446") || s.includes("ef4444")) return "sec";
      if (s.includes("sre") || s.includes("c86d18") || s.includes("f59e0b") || s.includes("d97706")) return "sre";
      if (s.includes("human") || s.includes("4a2574") || s.includes("7c3aed")) return "human";
      if (s.includes("live") || s.includes("0f766e") || s.includes("14b8a6")) return "live";
      if (s.includes("auto") || s.includes("5a9a92")) return "auto";
      return "neutral";
    }

    function seriesNameFromTone(t) {
      if (t === "live") return "정상·자동 처리";
      if (t === "auto") return "자동 억제·경량(T1)";
      if (t === "sre") return "SRE 주의·예측";
      if (t === "sec") return "보안·차단";
      if (t === "human") return "사람 확인·심층(T2)";
      return "측정 항목";
    }

    function parsePointsAttr(str) {
      if (!str) return [];
      return str.trim().split(/\s+/).map((pair) => {
        const [x, y] = pair.split(",").map(Number);
        return (Number.isFinite(x) && Number.isFinite(y)) ? { x, y } : null;
      }).filter(Boolean);
    }

    function parseLinePathPoints(d) {
      if (!d) return [];
      const pts = [];
      const re = /([ML])\s*(-?[\d.]+)[,\s]+(-?[\d.]+)/gi;
      let m;
      while ((m = re.exec(d)) !== null) {
        const x = parseFloat(m[2]), y = parseFloat(m[3]);
        if (Number.isFinite(x) && Number.isFinite(y)) pts.push({ x, y });
      }
      return pts;
    }

    function findNearestAxisLabel(svg, targetX) {
      const vb = (svg.getAttribute("viewBox") || "").trim().split(/[\s,]+/).map(Number);
      const vbH = vb[3] || 200;
      let best = null;
      let bestDist = Infinity;
      svg.querySelectorAll("text").forEach((t) => {
        const y = parseFloat(t.getAttribute("y") || "0");
        const x = parseFloat(t.getAttribute("x") || "0");
        if (y < vbH * 0.72) return;
        const txt = (t.textContent || "").trim();
        if (!txt || txt.length > 20) return;
        const dist = Math.abs(x - targetX);
        if (dist < bestDist) { bestDist = dist; best = txt; }
      });
      return bestDist < 120 ? best : null;
    }

    function inferYValue(svg, yVal) {
      const ticks = [];
      svg.querySelectorAll("text").forEach((t) => {
        const anchor = t.getAttribute("text-anchor") || "";
        const x = parseFloat(t.getAttribute("x") || "999");
        if (anchor === "end" || x < 64) {
          const raw = (t.textContent || "").trim();
          const num = parseFloat(raw.replace(/[^0-9.\-]/g, ""));
          const ty = parseFloat(t.getAttribute("y") || "0");
          if (Number.isFinite(num) && Number.isFinite(ty)) {
            ticks.push({ y: ty, val: num, unit: raw.replace(/[-0-9.,\s]/g, "") });
          }
        }
      });
      if (ticks.length < 2) return null;
      ticks.sort((a, b) => a.y - b.y);
      const top = ticks[0], bot = ticks[ticks.length - 1];
      if (Math.abs(bot.y - top.y) < 10) return null;
      const ratio = (bot.y - yVal) / (bot.y - top.y);
      const est = bot.val + ratio * (top.val - bot.val);
      if (!Number.isFinite(est)) return null;
      const decimals = Math.abs(top.val - bot.val) <= 2 ? 2 : Math.abs(top.val - bot.val) <= 20 ? 1 : 0;
      const formatted = est.toFixed(decimals);
      return top.unit === "$" ? `$${formatted}` : `${formatted}${top.unit || ""}`;
    }

    function bindLineSparkCrosshair(svg) {
      if (svg.dataset.utCrosshairBound === "1") return;
      svg.dataset.utCrosshairBound = "1";
      svg.classList.add("cs-ut-interactive-svg");

      const ensureOverlay = () => {
        let line = svg.querySelector("line[data-ut-overlay='1']");
        let halo = svg.querySelector("circle[data-ut-overlay='1']");
        if (!line) {
          line = document.createElementNS(SVG_NS, "line");
          line.setAttribute("data-ut-overlay", "1");
          line.setAttribute("class", "cs-ut-crosshair");
          line.style.display = "none";
          svg.appendChild(line);
        }
        if (!halo) {
          halo = document.createElementNS(SVG_NS, "circle");
          halo.setAttribute("data-ut-overlay", "1");
          halo.setAttribute("class", "cs-ut-halo");
          halo.setAttribute("r", svg.classList.contains("kpi-spark") ? "3.2" : "5.2");
          halo.style.display = "none";
          svg.appendChild(halo);
        }
        return { line, halo };
      };

      const collectPoints = () => {
        const circles = Array.from(svg.querySelectorAll("circle:not([data-ut-overlay])")).filter((c) => {
          const r = parseFloat(c.getAttribute("r") || "0");
          return r >= 2.5 && r <= 9;
        });
        if (circles.length >= 2) {
          return circles.map((c, idx) => ({
            el: c,
            x: parseFloat(c.getAttribute("cx") || "0"),
            y: parseFloat(c.getAttribute("cy") || "0"),
            idx,
            tone: toneFromColorStr(c.getAttribute("fill") || c.getAttribute("stroke") || "live"),
            tip: c.getAttribute("data-ut-tip") || c.getAttribute("data-cal-tip") || c.getAttribute("data-tip-text") || "",
            title: c.getAttribute("data-ut-title") || "",
            val: c.getAttribute("data-ut-val") || "",
            meta: c.getAttribute("data-ut-meta") || ""
          }));
        }
        const poly = svg.querySelector("polyline:not([data-ut-overlay])");
        if (poly) {
          const tone = toneFromColorStr(poly.getAttribute("stroke") || "live");
          return parsePointsAttr(poly.getAttribute("points")).map((pt, idx) => ({ ...pt, idx, tone }));
        }
        const paths = Array.from(svg.querySelectorAll("path:not([data-ut-overlay])")).filter((p) => {
          const f = (p.getAttribute("fill") || "").toLowerCase();
          return f === "none" || !f;
        });
        if (paths.length) {
          const tone = toneFromColorStr(paths[0].getAttribute("stroke") || "live");
          return parseLinePathPoints(paths[0].getAttribute("d")).map((pt, idx) => ({ ...pt, idx, tone }));
        }
        return [];
      };

      svg.addEventListener("pointermove", (e) => {
        const pts = collectPoints();
        if (!pts.length) return;
        const rect = svg.getBoundingClientRect();
        if (rect.width < 10) return;
        const vb = (svg.getAttribute("viewBox") || `0 0 ${rect.width} ${rect.height}`).trim().split(/[\s,]+/).map(Number);
        const vbW = vb[2] || rect.width;
        const vbH = vb[3] || rect.height;
        const svgX = ((e.clientX - rect.left) / rect.width) * vbW;

        let nearest = pts[0];
        let minDx = Math.abs(pts[0].x - svgX);
        for (let i = 1; i < pts.length; i++) {
          const dx = Math.abs(pts[i].x - svgX);
          if (dx < minDx) { minDx = dx; nearest = pts[i]; }
        }

        const { line, halo } = ensureOverlay();
        line.setAttribute("x1", nearest.x.toFixed(1));
        line.setAttribute("x2", nearest.x.toFixed(1));
        line.setAttribute("y1", "4");
        line.setAttribute("y2", String(Math.max(8, vbH - 18)));
        line.style.display = "";
        halo.setAttribute("cx", nearest.x.toFixed(1));
        halo.setAttribute("cy", nearest.y.toFixed(1));
        halo.style.display = "";

        const card = svg.closest(".kpi-card, .cs-kpi, .surface-card, .specimen-box, .card");
        const chartTitle = svg.getAttribute("data-ut-chart-title")
          || card?.querySelector(".kpi-label, .card-title, .specimen-title span:first-child, h3")?.textContent?.trim()
          || svg.getAttribute("aria-label")
          || "시계열 추이";

        if (nearest.el && (nearest.tip || nearest.title || nearest.val)) {
          const enriched = enrichChartTooltipPayload(nearest.el, {
            title: nearest.title || chartTitle,
            body: nearest.tip || "",
            val: nearest.val,
            meta: nearest.meta,
            tone: nearest.tone
          });
          showTip(enriched, { x: e.clientX, y: e.clientY });
          return;
        }
        if (nearest.tip) {
          showTip({ title: nearest.title || chartTitle, body: nearest.tip, val: nearest.val, meta: nearest.meta, tone: nearest.tone }, { x: e.clientX, y: e.clientY });
          return;
        }
        if (nearest.title || nearest.val) {
          showTip({ title: nearest.title || chartTitle, val: nearest.val, meta: nearest.meta, tone: nearest.tone }, { x: e.clientX, y: e.clientY });
          return;
        }

        const axisLabel = findNearestAxisLabel(svg, nearest.x);
        const yEst = inferYValue(svg, nearest.y);
        if (svg.classList.contains("kpi-spark") || vbH <= 70) {
          const kpiVal = card?.querySelector(".kpi-val, .kpi-value, .cs-kpi-val")?.textContent?.trim() || "";
          const kpiFootSpans = card ? Array.from(card.querySelectorAll(".kpi-foot > span")).map((s) => s.textContent.trim()).filter(Boolean) : [];
          const kpiSub = kpiFootSpans.length ? kpiFootSpans.join(" · ") : (card?.querySelector(".kpi-sub, .kpi-delta, .kpi-meta")?.textContent?.trim() || "");
          const relPct = Math.round(((vbH - nearest.y) / Math.max(1, vbH)) * 100);
          const stepLabel = `구간 ${nearest.idx + 1} / ${pts.length}`;
          const prevY = nearest.idx > 0 ? pts[nearest.idx - 1].y : nearest.y;
          const deltaDir = nearest.y < prevY - 1 ? "상승 추세" : nearest.y > prevY + 1 ? "완화 추세" : "안정 유지";
          showTip({
            title: chartTitle,
            val: kpiVal || `지수 ${relPct}%`,
            tone: nearest.tone,
            rows: [
              { k: "관측 구간", v: stepLabel },
              { k: "상대 강도", v: `${relPct}%`, tone: nearest.tone },
              { k: "직전 대비", v: deltaDir },
              { k: "요약 지표", v: kpiSub || "실시간 집계" }
            ],
            meta: "클릭 시 KPI 상세 드로어에서 근거와 연관 화면으로 이동합니다"
          }, { x: e.clientX, y: e.clientY });
        } else {
          showTip({
            title: axisLabel ? `${chartTitle} · ${axisLabel}` : `${chartTitle} · #${nearest.idx + 1}`,
            val: yEst || "",
            tone: nearest.tone,
            rows: [
              { k: "관측 시점", v: axisLabel || `지점 ${nearest.idx + 1} / ${pts.length}` },
              { k: "측정값", v: yEst || "-", tone: nearest.tone }
            ],
            meta: nearest.meta || "클릭 시 해당 차트의 상세 분석 드로어를 엽니다"
          }, { x: e.clientX, y: e.clientY });
        }
      });

      svg.addEventListener("pointerleave", () => {
        svg.querySelectorAll("[data-ut-overlay='1']").forEach((el) => { el.style.display = "none"; });
        hideTip();
      });
    }

    function enhanceSvgChartsAndGraphs(root) {
      root.querySelectorAll("svg").forEach((svg) => {
        if (svg.closest(".topbar, .icon-rail, .rail-btn, .icon-btn, button.cs-btn, .fdai-heartbeat-indicator, .fdai-live-pulse-pill")) return;
        const vb = (svg.getAttribute("viewBox") || "").trim().split(/[\s,]+/).map(Number);
        const vbW = vb[2] || 0;
        const vbH = vb[3] || 0;
        if (vbW < 80 && vbH < 30) return;

        // 1. Donut / ring SVG (100x100)
        if (vbW === 100 && vbH === 100) {
          const wrap = svg.closest(".ov-ring-wrap");
          if (wrap && !wrap.hasAttribute("data-ut-title")) {
            const lbl = wrap.getAttribute("aria-label") || "자동 해결률 링 차트";
            const val = wrap.querySelector(".ov-ring-val")?.textContent?.trim() || "72%";
            wrap.setAttribute("data-ut-title", "자동 해결률 · 기준선 대비");
            wrap.setAttribute("data-ut-val", val);
            wrap.setAttribute("data-ut-body", lbl);
            wrap.setAttribute("data-ut-meta", "검정 눈금선: 기준선 48% · Shadow 62.0% · 정책 위반 0건");
            wrap.setAttribute("data-ut-tone", "live");
          }
          return;
        }

        // 2. Interactive Graph / Topology / Constellation / Org-Tree / Lineage / Schema / Blast-Radius / DAG / RCA
        const isGraph = svg.classList.contains("graph-canvas-svg")
          || svg.classList.contains("ag-svg-stage")
          || svg.classList.contains("ag-org-svg")
          || svg.classList.contains("ev-rca-svg");
        if (isGraph) {
          svg.querySelectorAll("g.graph-node, g[data-ag-node], g[data-org-node], g.ev-rca-node").forEach((node) => {
            if (node.hasAttribute("data-ut-title")) return;
            const agName = node.getAttribute("data-ag-node") || node.getAttribute("data-org-node");
            if (agName) {
              const info = AGENT_ROLES[agName] || ["전담 에이전트", "이벤트 버스 기반 자율 운영 에이전트", "live"];
              node.setAttribute("data-ut-title", `${agName} · ${info[0]}`);
              node.setAttribute("data-ut-body", info[1]);
              node.setAttribute("data-ut-meta", "클릭하여 우측 에이전트 상세·계약 열기");
              node.setAttribute("data-ut-tone", info[2]);
              return;
            }
            const gName = node.getAttribute("data-gnode-name");
            if (gName) {
              const gType = node.getAttribute("data-gnode-type") || "";
              const gStatus = node.getAttribute("data-gnode-status") || "";
              const gLineage = node.getAttribute("data-gnode-lineage") || "";
              const gNote = node.getAttribute("data-gnode-note") || "";
              const tone = /위험|장애|차단|초과|경고/.test(gStatus) ? "sec" : /주의|예측|승인|A3|Shadow/.test(gStatus) ? "sre" : "live";
              node.setAttribute("data-ut-title", gName);
              if (gStatus) node.setAttribute("data-ut-val", gStatus);
              node.setAttribute("data-ut-body", [gType, gNote].filter(Boolean).join(" — "));
              node.setAttribute("data-ut-meta", gLineage ? `${gLineage} · 클릭하여 상세 보기` : "클릭하여 우측 상세 인스펙터 열기");
              node.setAttribute("data-ut-tone", tone);
              return;
            }
            const texts = Array.from(node.querySelectorAll("text")).map((t) => (t.textContent || "").trim()).filter(Boolean);
            if (texts.length) {
              node.setAttribute("data-ut-title", texts[0]);
              if (texts.length > 1) node.setAttribute("data-ut-body", texts.slice(1).join(" · "));
              node.setAttribute("data-ut-meta", "클릭하여 상세 근거 확인");
              node.setAttribute("data-ut-tone", "live");
            }
          });
          svg.querySelectorAll("g.svg-edge-group, line[data-edge], path[data-org-edge]").forEach((edge) => {
            if (edge.hasAttribute("data-ut-title")) return;
            const kind = edge.getAttribute("data-edge-kind");
            const src = edge.getAttribute("data-edge-src");
            const dst = edge.getAttribute("data-edge-dst");
            const pair = edge.getAttribute("data-edge") || edge.getAttribute("data-org-edge");
            if (src && dst) {
              edge.style.cursor = "pointer";
              edge.setAttribute("data-ut-title", `관계 경로: ${src} → ${dst}`);
              edge.setAttribute("data-ut-body", `유형: ${kind || "dependency"} (검증된 방향성 엣지)`);
              edge.setAttribute("data-ut-tone", kind === "alert" ? "sre" : kind === "access" ? "auto" : "live");
            } else if (pair) {
              const [a, b] = pair.split(",");
              edge.style.cursor = "pointer";
              edge.setAttribute("data-ut-title", `협력 버스: ${a} ↔ ${b}`);
              edge.setAttribute("data-ut-body", "스키마 검증 이벤트 버스 pub/sub 경계 (직접 호출 없음)");
              edge.setAttribute("data-ut-tone", "auto");
            }
          });
          return;
        }

        // 3. Scatter Plot SVGs
        const aria = svg.getAttribute("aria-label") || "";
        if (svg.id === "ovScatterSvg" || aria.includes("산점도")) {
          svg.querySelectorAll("circle").forEach((c, idx) => {
            if (c.hasAttribute("data-ut-title") || c.hasAttribute("data-ut-tip") || c.closest("[data-ut-title], [data-ut-tip]")) return;
            const raw = c.getAttribute("data-tip-text");
            const tone = toneFromColorStr(c.getAttribute("fill") || c.getAttribute("stroke") || "");
            c.classList.add("cs-ut-chart-pt");
            if (raw) {
              const segs = raw.split(" · ");
              c.setAttribute("data-ut-title", segs.slice(0, 2).join(" · "));
              c.setAttribute("data-ut-body", segs.slice(2).join(" · ") || raw);
              c.setAttribute("data-ut-tone", tone);
              c.setAttribute("data-ut-meta", "산점도 이벤트 지점");
            } else {
              const r = parseFloat(c.getAttribute("r") || "3");
              if (r >= 8) {
                c.setAttribute("data-ut-title", "SRE 포화 예측 구간 (+5분)");
                c.setAttribute("data-ut-body", "EWMA 신뢰 반경 내 임계치 도달 가능성 표시");
                c.setAttribute("data-ut-tone", "sre");
              } else {
                c.setAttribute("data-ut-title", `${seriesNameFromTone(tone)} #${idx + 1}`);
                c.setAttribute("data-ut-body", "실시간 위험도 분포 관측 지점");
                c.setAttribute("data-ut-tone", tone);
              }
            }
          });
          svg.querySelectorAll("g.forecast-marker, polygon").forEach((el) => {
            if (el.hasAttribute("data-ut-title") || el.closest("[data-ut-title], [data-ut-tip]")) return;
            const lbl = el.getAttribute("aria-label") || "SRE 포화 예측 마커 (+5분)";
            el.setAttribute("data-ut-title", "SRE 선행 예측 마커");
            el.setAttribute("data-ut-body", lbl);
            el.setAttribute("data-ut-tone", "sre");
            el.setAttribute("data-ut-meta", "클릭하여 예측 상세 및 대응 조치 열기");
          });
          return;
        }

        // 4. Stacked Bar / Column Bar SVGs
        const dataRects = Array.from(svg.querySelectorAll("rect:not([data-ut-overlay])")).filter((r) => {
          const w = parseFloat(r.getAttribute("width") || "0");
          const h = parseFloat(r.getAttribute("height") || "0");
          return w >= 8 && w <= 120 && h >= 4 && !r.getAttribute("stroke-dasharray");
        });
        if (dataRects.length >= 4 && (aria.includes("막대") || aria.includes("스택") || aria.includes("알림 노이즈") || svg.id === "ovLlmTrendSvg")) {
          const chartTitle = aria || "막대 차트";
          dataRects.forEach((r) => {
            if (r.hasAttribute("data-ut-title")) return;
            r.classList.add("cs-ut-chart-bar");
            const rx = parseFloat(r.getAttribute("x") || "0") + parseFloat(r.getAttribute("width") || "0") / 2;
            const ry = parseFloat(r.getAttribute("y") || "0");
            const rh = parseFloat(r.getAttribute("height") || "0");
            const bucket = findNearestAxisLabel(svg, rx) || "구간";
            const tone = toneFromColorStr(r.getAttribute("fill") || "");
            let series = seriesNameFromTone(tone);
            let valueStr = "";
            if (svg.id === "ovLlmTrendSvg") {
              series = tone === "human" ? "T2 심층 추론 토큰" : "T1 경량 모델 토큰";
              valueStr = `${Math.max(1, Math.round(rh * 1.4))}k 토큰`;
            } else if (aria.includes("알림 노이즈")) {
              series = tone === "human" ? "사람 알림 전달" : "자동 노이즈 억제";
              valueStr = `${Math.max(1, Math.round(rh * 2))}건`;
            } else {
              const est = inferYValue(svg, ry);
              valueStr = est || `${Math.max(1, Math.round(rh * 0.85))}건`;
            }
            r.setAttribute("data-ut-title", `${bucket} · ${series}`);
            r.setAttribute("data-ut-val", valueStr);
            r.setAttribute("data-ut-meta", chartTitle);
            r.setAttribute("data-ut-tone", tone);
          });
          svg.querySelectorAll("circle:not([data-ut-overlay])").forEach((c) => {
            if (c.hasAttribute("data-ut-title")) return;
            c.classList.add("cs-ut-chart-pt");
            const cx = parseFloat(c.getAttribute("cx") || "0");
            const bucket = findNearestAxisLabel(svg, cx) || "현재";
            c.setAttribute("data-ut-title", `${bucket} · 사람 알림 추이선`);
            c.setAttribute("data-ut-tone", "human");
            c.setAttribute("data-ut-meta", chartTitle);
          });
          return;
        }

        // 5. Line / Area / Calibration / Sparkline SVGs → Crosshair Engine
        const hasLineOrCurve = Boolean(svg.querySelector("polyline, path, circle[data-cal-tip]"));
        if (hasLineOrCurve) {
          bindLineSparkCrosshair(svg);
        }
      });
    }

    function upgradeNativeTitles(root) {
      root.querySelectorAll("[title]").forEach((el) => {
        const t = (el.getAttribute("title") || "").trim();
        if (t && !el.hasAttribute("data-ut-tip") && !el.hasAttribute("data-ut-title")) {
          el.setAttribute("data-ut-tip", t);
        }
        el.removeAttribute("title");
      });
    }

    function enhanceHtmlVisuals(root) {
      // Heatmaps
      root.querySelectorAll(".hm-cell-btn, .sl-hm-btn, .hm-cell, .heatmap-cell, .ag-hm-cell").forEach((el) => {
        if (el.hasAttribute("data-ut-title")) return;
        const lbl = el.getAttribute("data-hm-label") || el.getAttribute("aria-label") || "";
        const peak = el.getAttribute("data-hm-peak") || "";
        if (!lbl) return;
        const cls = el.className || "";
        const tone = cls.includes("hm-4") ? "sec" : cls.includes("hm-3") || cls.includes("hm-fc") ? "sre" : cls.includes("unmeasured") ? "neutral" : "live";
        const parts = lbl.split(/\s*[—·]\s*/);
        el.setAttribute("data-ut-title", parts[0] || "활동 히트맵 셀");
        el.setAttribute("data-ut-body", parts.slice(1).join(" · ") || lbl);
        if (peak) el.setAttribute("data-ut-meta", `주요 대상: ${peak}`);
        el.setAttribute("data-ut-tone", tone);
      });

      // Waterfall rows
      root.querySelectorAll(".wf-row, .ev-wf-row").forEach((row) => {
        if (row.hasAttribute("data-ut-title")) return;
        const lbl = row.querySelector(".ev-wf-label, strong")?.textContent?.trim() || "";
        const time = row.querySelector(".ev-wf-time")?.textContent?.trim() || "";
        const bar = row.querySelector(".wf-bar");
        if (!lbl) return;
        row.setAttribute("data-ut-title", lbl);
        if (time) row.setAttribute("data-ut-val", time);
        row.setAttribute("data-ut-meta", "분산 실행 워터폴 스팬 · 클릭하여 상세 근거 확인");
        row.setAttribute("data-ut-tone", toneFromColorStr(bar?.style.background || ""));
      });

      // Horizontal / stacked / distribution / token / domain bars
      root.querySelectorAll(".ov-bar-row, .domain-bar-row, .sl-token-bar-wrap").forEach((row) => {
        if (row.hasAttribute("data-ut-title")) return;
        const txt = (row.innerText || "").replace(/\s+/g, " ").trim();
        if (!txt) return;
        const parts = txt.split(/\s{2,}|\n/).filter(Boolean);
        row.setAttribute("data-ut-title", parts[0] || txt.slice(0, 48));
        if (parts.length > 1) row.setAttribute("data-ut-body", parts.slice(1).join(" · "));
        row.setAttribute("data-ut-tone", "live");
      });

      root.querySelectorAll(".gov-stack-seg, .dist-bar > span").forEach((seg) => {
        if (seg.hasAttribute("data-ut-title")) return;
        const w = seg.style.width || "";
        const cls = seg.className || "";
        const tone = cls.includes("t0") ? "live" : cls.includes("t1") ? "auto" : cls.includes("t2") ? "human" : toneFromColorStr(seg.style.background || "");
        const label = cls.includes("t0") ? "T0 규칙 자동 처리" : cls.includes("t1") ? "T1 경량 분류" : cls.includes("t2") ? "T2 심층 추론" : seriesNameFromTone(tone);
        seg.setAttribute("data-ut-title", label);
        if (w) seg.setAttribute("data-ut-val", w);
        seg.setAttribute("data-ut-tone", tone);
      });

      root.querySelectorAll(".bar-track").forEach((track) => {
        if (track.hasAttribute("data-ut-title")) return;
        const parentRow = track.closest("tr, .card, .surface-card, .ov-bar-row, div");
        const fill = track.querySelector(".bar-fill, [style*='width']");
        const pct = fill?.style?.width || "";
        const lbl = parentRow?.querySelector("strong, .card-title, td:first-child, span:first-child")?.textContent?.trim() || "진행률 지표";
        track.setAttribute("data-ut-title", lbl);
        if (pct) track.setAttribute("data-ut-val", pct);
        track.setAttribute("data-ut-tone", toneFromColorStr(fill?.style?.background || "live"));
      });

      // Hex tiles & resource tiles
      root.querySelectorAll(".ov-hex-tile").forEach((tile) => {
        if (tile.hasAttribute("data-ut-title")) return;
        const name = tile.querySelector(".ov-hex-tile-name")?.textContent?.trim() || "";
        const rawMeta = tile.querySelector(".ov-hex-tile-sub, .ov-hex-tile-meta")?.textContent?.trim() || tile.getAttribute("aria-label") || "";
        const meta = rawMeta.replace(new RegExp(`^${name.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")}[,\\s·-]*`), "").trim();
        if (!name) return;
        tile.setAttribute("data-ut-title", name);
        if (meta && meta !== name) tile.setAttribute("data-ut-body", meta);
        tile.setAttribute("data-ut-meta", "클릭하여 리소스 상세 사이드바 열기");
        tile.setAttribute("data-ut-tone", /보안|취약|차단/.test(meta) ? "sec" : /주의|예측/.test(meta) ? "sre" : /승인|사람/.test(meta) ? "human" : "live");
      });

      // ? inline help buttons (.ov-tip-btn)
      root.querySelectorAll(".ov-tip-btn").forEach((btn) => {
        if (btn.hasAttribute("data-ut-title")) return;
        const pop = btn.parentElement?.querySelector(".ov-tip-pop")?.textContent?.trim() || "";
        const aria = btn.getAttribute("aria-label") || "용어 설명";
        btn.setAttribute("data-ut-title", aria.replace(/\s*뜻 보기$/, ""));
        if (pop) btn.setAttribute("data-ut-body", pop);
        btn.setAttribute("data-ut-tone", "auto");
      });

      // KPI cards
      root.querySelectorAll(".kpi-card, .cs-kpi").forEach((card) => {
        if (card.hasAttribute("data-ut-kpi-ready")) return;
        card.setAttribute("data-ut-kpi-ready", "1");
        const head = card.querySelector(".kpi-head, .kpi-label, .cs-kpi-label");
        if (head && !head.hasAttribute("data-ut-title")) {
          const lbl = card.querySelector(".kpi-label, .cs-kpi-label")?.textContent?.trim() || "";
          const val = card.querySelector(".kpi-val, .kpi-value, .cs-kpi-val")?.textContent?.trim() || "";
          const sub = card.querySelector(".kpi-sub, .kpi-delta, .kpi-meta")?.textContent?.trim() || "";
          if (lbl) {
            head.setAttribute("data-ut-title", lbl);
            if (val) head.setAttribute("data-ut-val", val);
            if (sub) head.setAttribute("data-ut-body", sub);
            head.setAttribute("data-ut-meta", "실시간 집계 KPI · 클릭 또는 스파크라인 호버로 추이 확인");
            head.setAttribute("data-ut-tone", "live");
          }
        }
      });

      // Topbar & Chrome icon controls shortcut hints
      const shortcutMap = [
        ["#fdaiThemeToggle", "라이트 / 다크 테마 전환", "순수 무채색 라이트·다크 테마 즉시 전환", ""],
        ["#fdaiChatTrigger", "AI 운영 어시스턴트 채팅", "현재 화면 컨텍스트와 연동된 우측 AI 채팅 패널 토글", "Ctrl+J"],
        ["#fdaiQuickJumpBtn", "전체 메뉴 빠른 검색", "63개 메뉴·리소스·규칙을 키보드로 즉시 이동", "Ctrl+K"],
        ["#railLabsBtn", "실험실 · 격리 검증", "개발 전용 카오스·예측 학습·대화 품질 실험실", ""],
        ["#railSettingsBtn", "시스템 설정 오버레이", "일반·실행 환경·모델·권한·연동·진단·메모 설정", ""],
        ["[data-data-mode='live']", "Live 실시간 데이터 모드", "실제 수집기·권위 소스 기준 관측 상태를 표시합니다.", ""],
        ["[data-data-mode='sample']", "Sample 시연 데이터 모드", "데모·교육용 경계 배너를 표시하고 샘플 시나리오를 확인합니다.", ""]
      ];
      shortcutMap.forEach(([sel, title, body, kbd]) => {
        const el = document.querySelector(sel);
        if (el && !el.hasAttribute("data-ut-title")) {
          el.setAttribute("data-ut-title", title);
          if (body) el.setAttribute("data-ut-body", body);
          if (kbd) el.setAttribute("data-ut-kbd", kbd);
          el.setAttribute("data-ut-tone", "auto");
        }
      });
    }

    function resolveTooltipForTarget(startEl) {
      let el = startEl;
      for (let depth = 0; el && el !== document.body && depth < 6; depth++, el = el.parentElement) {
        if (!(el instanceof Element)) break;
        if (el.id === "fdaiUltraTip") return null;

        // Explicit structured attributes (with rich multi-row chart enrichment)
        const utTitle = el.getAttribute("data-ut-title");
        const utTip = el.getAttribute("data-ut-tip") || el.getAttribute("data-tip") || el.getAttribute("data-tip-text") || el.getAttribute("data-cal-tip");
        if (utTitle || utTip || el.classList.contains("domain-bar-row")) {
          const base = {
            title: utTitle || utTip || "",
            val: el.getAttribute("data-ut-val") || "",
            body: utTitle ? (el.getAttribute("data-ut-body") || utTip || "") : (el.getAttribute("data-ut-body") || ""),
            meta: el.getAttribute("data-ut-meta") || "",
            kbd: el.getAttribute("data-ut-kbd") || "",
            tone: el.getAttribute("data-ut-tone") || ""
          };
          return {
            el,
            payload: enrichChartTooltipPayload(el, base)
          };
        }

        // Icon-only buttons or controls with aria-label
        if ((el.tagName === "BUTTON" || el.tagName === "A") && !el.closest("svg")) {
          const txt = (el.textContent || "").trim();
          const aria = (el.getAttribute("aria-label") || "").trim();
          if (aria && (txt.length <= 2 || el.classList.contains("icon-btn") || el.classList.contains("topbar-icon-btn") || el.classList.contains("page-help-btn") || el.classList.contains("cs-rail-collapse-btn"))) {
            const kbdMatch = aria.match(/\((Ctrl\+[A-Z]|Esc)\)/i);
            return {
              el,
              payload: {
                title: aria.replace(/\s*\((Ctrl\+[A-Z]|Esc)\)/i, "").trim(),
                kbd: kbdMatch ? kbdMatch[1] : "",
                tone: "auto"
              }
            };
          }
        }

        // Domain glossary badges / pills
        if (el.matches(".cs-badge, .badge, .pill, .tag, .tier-pill, .status-pill")) {
          const txt = (el.textContent || "").trim();
          for (const g of GLOSSARY) {
            if (g.re.test(txt)) {
              return { el, payload: { title: g.title, body: g.body, tone: g.tone } };
            }
          }
        }

        // Automatic overflow / ellipsis truncation detection on leaf text
        if (depth === 0 && el.children.length === 0) {
          const txt = (el.textContent || "").trim();
          if (txt.length > 4 && el.scrollWidth > el.clientWidth + 2) {
            const cs = window.getComputedStyle(el);
            if (cs.overflowX === "hidden" || cs.textOverflow === "ellipsis" || cs.whiteSpace === "nowrap") {
              return { el, payload: { title: txt, meta: "말줄임 전체 원문" } };
            }
          }
        }
      }
      return null;
    }

    let activeHoverEl = null;

    document.addEventListener("pointerover", (e) => {
      if (!(e.target instanceof Element)) return;
      if (e.target.closest("canvas#fdaiOntologyKgCanvas")) return;
      if (e.target.closest("svg.cs-ut-interactive-svg") && !e.target.closest("[data-ut-title], [data-ut-tip], [data-tip-text]")) return;
      const found = resolveTooltipForTarget(e.target);
      if (found) {
        activeHoverEl = found.el;
        showTip(found.payload, { x: e.clientX, y: e.clientY });
      } else if (activeHoverEl) {
        activeHoverEl = null;
        hideTip();
      }
    }, true);

    document.addEventListener("pointermove", (e) => {
      if (!activeHoverEl || !visible) return;
      if (e.target instanceof Element && e.target.closest("canvas#fdaiOntologyKgCanvas")) return;
      if (e.target instanceof Element && e.target.closest("svg.cs-ut-interactive-svg") && !e.target.closest("[data-ut-title], [data-ut-tip], [data-tip-text]")) return;
      moveTip(e.clientX, e.clientY);
    }, { passive: true });

    document.addEventListener("pointerout", (e) => {
      if (!activeHoverEl) return;
      const rel = e.relatedTarget;
      if (rel instanceof Node && activeHoverEl.contains(rel)) return;
      activeHoverEl = null;
      hideTip();
    }, true);

    // Focus tooltips are a keyboard affordance. Programmatic focus (a panel moving focus to its close
    // button) and pointer focus must not pop a tooltip over the content.
    let tipKeyNavAt = 0;
    document.addEventListener("keydown", (e) => {
      if (e.key === "Tab" || String(e.key || "").startsWith("Arrow")) tipKeyNavAt = Date.now();
    }, true);
    document.addEventListener("focusin", (e) => {
      if (!(e.target instanceof Element)) return;
      if (Date.now() - tipKeyNavAt > 600) return;
      const found = resolveTooltipForTarget(e.target);
      if (found) {
        activeHoverEl = found.el;
        showTip(found.payload, found.el);
      }
    }, true);

    document.addEventListener("focusout", () => {
      activeHoverEl = null;
      hideTip();
    }, true);

    window.addEventListener("scroll", hideTip, { capture: true, passive: true });
    window.addEventListener("keydown", (e) => { if (e.key === "Escape") hideTip(); });

    let enhanceScheduled = false;
    const runEnhance = (root = document) => {
      upgradeNativeTitles(root);
      enhanceSvgChartsAndGraphs(root);
      enhanceHtmlVisuals(root);
    };
    const scheduleEnhance = () => {
      if (enhanceScheduled) return;
      enhanceScheduled = true;
      window.requestAnimationFrame(() => {
        enhanceScheduled = false;
        runEnhance(document);
      });
    };

    runEnhance(document);
    const obsRoot = document.getElementById("fdaiMain") || document.body;
    const utObs = new MutationObserver((muts) => {
      for (const m of muts) {
        if (m.target instanceof Element && (m.target.id === "fdaiUltraTip" || m.target.hasAttribute("data-ut-overlay"))) continue;
        if (m.addedNodes && m.addedNodes.length) {
          scheduleEnhance();
          return;
        }
      }
    });
    utObs.observe(obsRoot, { childList: true, subtree: true });
    window.addEventListener("hashchange", scheduleEnhance);
    document.addEventListener("click", (e) => {
      if (e.target instanceof Element && e.target.closest(".seg-btn, .hub-tab, [data-graph-view-btn], [data-mode-switch-btn], [data-subtab], [data-ont-view], [data-view-tab]")) {
        scheduleEnhance();
      }
    });

    function refreshTipForElement(el) {
      if (!visible || !activeHoverEl || !(el instanceof Element)) return;
      if (activeHoverEl !== el && !el.contains(activeHoverEl)) return;
      const found = resolveTooltipForTarget(activeHoverEl);
      if (found) renderTipContent(found.payload);
    }

    window.fdaiTip = {
      show: showTip,
      move: moveTip,
      hide: hideTip,
      refresh: refreshTipForElement,
      enhance: runEnhance
    };
  }

  /* ==========================================================================
     Component-First Diagram Canvas UX (Google Maps Ctrl+Scroll Zoom & Deselect)
     ========================================================================== */
  const zoomHintTimers = new WeakMap();
  const isMacPlatform = typeof navigator !== "undefined" && /Mac|iPhone|iPad/i.test(navigator.platform || navigator.userAgent || "");

  function showCanvasZoomHint(host) {
    if (!(host instanceof Element)) return;
    host.classList.add("cs-zoom-host");
    let layer = host.querySelector(":scope > .cs-zoom-hint-layer");
    if (!layer) {
      layer = document.createElement("div");
      layer.className = "cs-zoom-hint-layer";
      layer.setAttribute("role", "status");
      layer.setAttribute("aria-live", "polite");
      const keyLbl = isMacPlatform ? "⌘" : "Ctrl";
      layer.innerHTML = `<div class="cs-zoom-hint-pill"><kbd>${keyLbl}</kbd> + 스크롤로 다이어그램을 확대 · 축소할 수 있습니다</div>`;
      host.appendChild(layer);
    }
    layer.classList.add("is-visible");
    const prev = zoomHintTimers.get(host);
    if (prev) window.clearTimeout(prev);
    const tid = window.setTimeout(() => {
      layer?.classList.remove("is-visible");
    }, 1700);
    zoomHintTimers.set(host, tid);
  }

  function hideCanvasZoomHint(host) {
    if (!(host instanceof Element)) return;
    const prev = zoomHintTimers.get(host);
    if (prev) window.clearTimeout(prev);
    host.querySelector(":scope > .cs-zoom-hint-layer")?.classList.remove("is-visible");
  }
  window.fdaiShowCanvasZoomHint = showCanvasZoomHint;
  window.fdaiHideCanvasZoomHint = hideCanvasZoomHint;

  function releaseDiagramSelection(container, skipDrawerClose) {
    const scope = container instanceof Element ? container : document;
    scope.querySelectorAll(".graph-node.is-selected, [data-ag-node].is-selected, [data-org-node].is-selected, .ev-rca-node.is-selected").forEach((el) => {
      el.classList.remove("is-selected");
      if (el.hasAttribute("aria-pressed")) el.setAttribute("aria-pressed", "false");
    });
    scope.querySelectorAll(".is-connected, .is-dimmed, .is-highlighted").forEach((el) => {
      el.classList.remove("is-connected", "is-dimmed", "is-highlighted");
    });
    scope.querySelectorAll(".svg-graph-stage.has-focus").forEach((st) => st.classList.remove("has-focus"));
    if (scope.classList?.contains("svg-graph-stage")) scope.classList.remove("has-focus");
    if (!skipDrawerClose && !(drawerPinned && canDockInspector())) closeFloatingDrawer(true);
    window.fdaiTip?.hide?.();
  }

  function initDiagramCanvasUx() {
    if (window.__fdaiDiagramCanvasUxReady) return;
    window.__fdaiDiagramCanvasUxReady = true;

    const NODE_INTERACTIVE_SEL = "g.graph-node, g[data-ag-node], g[data-org-node], g.ev-rca-node, .svg-edge-group, button, a, input, select, textarea, details, summary, .svg-graph-controls, .graph-toolbar, .inst-timeline, .inst-coverage, .cs-zoom-badge, .cs-canvas-hud, .cs-canvas-popover, .onto-inst-overlay-top, .onto-kg-toolbar, .lin-stage-bar, #ontoSchemaControlBar";

    const applySvgTransform = (host, svg) => {
      const z = parseFloat(svg.getAttribute("data-zoom") || "1");
      const px = parseFloat(svg.getAttribute("data-pan-x") || "0");
      const py = parseFloat(svg.getAttribute("data-pan-y") || "0");
      svg.classList.add("cs-pan-target");
      if (Math.abs(z - 1) < 0.005 && Math.abs(px) < 0.5 && Math.abs(py) < 0.5) {
        svg.style.transform = "";
      } else {
        svg.style.transform = `translate3d(${px.toFixed(1)}px, ${py.toFixed(1)}px, 0) scale(${z.toFixed(4)})`;
      }
      updateZoomBadge(host, svg);
    };

    const resetSvgView = (host, svg) => {
      svg.setAttribute("data-zoom", "1");
      svg.setAttribute("data-pan-x", "0");
      svg.setAttribute("data-pan-y", "0");
      applySvgTransform(host, svg);
    };

    const updateZoomBadge = (host, svg) => {
      const z = parseFloat(svg.getAttribute("data-zoom") || "1");
      const px = parseFloat(svg.getAttribute("data-pan-x") || "0");
      const py = parseFloat(svg.getAttribute("data-pan-y") || "0");
      let badge = host.querySelector(":scope > .cs-zoom-badge");
      if (Math.abs(z - 1) < 0.03 && Math.abs(px) < 4 && Math.abs(py) < 4) {
        if (badge) badge.hidden = true;
        return;
      }
      if (!badge) {
        badge = document.createElement("button");
        badge.type = "button";
        badge.className = "cs-zoom-badge";
        badge.setAttribute("data-ut-tip", "클릭하여 위치·배율 100%로 초기화");
        badge.addEventListener("click", (ev) => {
          ev.stopPropagation();
          resetSvgView(host, svg);
        });
        host.appendChild(badge);
      }
      badge.hidden = false;
      badge.textContent = `${Math.round(z * 100)}% · 위치 초기화`;
    };

    const bindDiagramSvg = (svg) => {
      if (!(svg instanceof SVGSVGElement) || svg.dataset.utCanvasUx === "1") return;
      const isDiagram = svg.classList.contains("graph-canvas-svg")
        || svg.classList.contains("ag-svg-stage")
        || svg.classList.contains("ag-org-svg")
        || svg.classList.contains("ev-rca-svg");
      if (!isDiagram) return;
      svg.dataset.utCanvasUx = "1";
      if (!svg.hasAttribute("data-zoom")) svg.setAttribute("data-zoom", "1");
      if (!svg.hasAttribute("data-pan-x")) svg.setAttribute("data-pan-x", "0");
      if (!svg.hasAttribute("data-pan-y")) svg.setAttribute("data-pan-y", "0");

      const host = svg.closest(".svg-graph-scroll, .ag-org-svg-wrap, #evRcaSvgWrap, .graph-canvas-stage") || svg.parentElement;
      if (!host) return;
      host.classList.add("cs-zoom-host");

      let panState = null;
      host.addEventListener("pointerdown", (e) => {
        if (e.button !== 0) return;
        if (e.target instanceof Element && e.target.closest("button, a, input, select, textarea, .svg-graph-controls, .graph-toolbar, .inst-timeline, .inst-coverage, .cs-zoom-badge")) return;
        const onNode = e.target instanceof Element && Boolean(e.target.closest("g.graph-node, g[data-ag-node], g[data-org-node], g.ev-rca-node, .svg-edge-group"));
        const px = parseFloat(svg.getAttribute("data-pan-x") || "0");
        const py = parseFloat(svg.getAttribute("data-pan-y") || "0");
        panState = { pointerId: e.pointerId, x: e.clientX, y: e.clientY, px, py, moved: false, onNode };
      });
      host.addEventListener("pointermove", (e) => {
        if (!panState) return;
        const dx = e.clientX - panState.x;
        const dy = e.clientY - panState.y;
        if (!panState.moved && Math.hypot(dx, dy) > 4) {
          panState.moved = true;
          host.classList.add("is-panning");
          window.fdaiTip?.hide?.();
          try { host.setPointerCapture(panState.pointerId); } catch (_err) { if (window.__fdaiReportDiag) window.__fdaiReportDiag("shell", _err); }
        }
        if (panState.moved) {
          svg.setAttribute("data-pan-x", String(+(panState.px + dx).toFixed(1)));
          svg.setAttribute("data-pan-y", String(+(panState.py + dy).toFixed(1)));
          applySvgTransform(host, svg);
        }
      });
      const endPan = () => {
        if (!panState) return;
        const wasMoved = panState.moved;
        const pid = panState.pointerId;
        panState = null;
        host.classList.remove("is-panning");
        try { if (host.hasPointerCapture(pid)) host.releasePointerCapture(pid); } catch (_err) { if (window.__fdaiReportDiag) window.__fdaiReportDiag("shell", _err); }
        if (wasMoved) host.dataset.recentPan = String(Date.now());
      };
      host.addEventListener("pointerup", endPan);
      host.addEventListener("pointercancel", endPan);

      // Prevent accidental node click immediately after drag-pan
      host.addEventListener("click", (e) => {
        if (e.target instanceof Element && e.target.closest(".cs-zoom-badge")) return;
        const recentPan = Number(host.dataset.recentPan || "0");
        if (Date.now() - recentPan < 180) {
          e.stopPropagation();
          e.preventDefault();
          return;
        }
        if (e.target instanceof Element && e.target.closest(NODE_INTERACTIVE_SEL)) return;
        const stage = svg.closest(".svg-graph-stage, .graph-canvas-wrap, .panel-view") || host;
        releaseDiagramSelection(stage, false);
      }, true);

      host.addEventListener("dblclick", (e) => {
        if (e.target instanceof Element && e.target.closest(NODE_INTERACTIVE_SEL)) return;
        resetSvgView(host, svg);
      });

      host.addEventListener("wheel", (e) => {
        if (!(e.ctrlKey || e.metaKey)) {
          showCanvasZoomHint(host);
          return;
        }
        e.preventDefault();
        hideCanvasZoomHint(host);
        const curZ = parseFloat(svg.getAttribute("data-zoom") || "1");
        const curPx = parseFloat(svg.getAttribute("data-pan-x") || "0");
        const curPy = parseFloat(svg.getAttribute("data-pan-y") || "0");
        const factor = e.deltaY < 0 ? 1.14 : 0.88;
        const nextZ = Math.max(0.5, Math.min(2.8, +(curZ * factor).toFixed(4)));
        // Anchor zoom around cursor position relative to SVG's unscaled origin
        const svgRect = svg.getBoundingClientRect();
        const originX = svgRect.left - curPx;
        const originY = svgRect.top - curPy;
        const cursorRelX = e.clientX - originX;
        const cursorRelY = e.clientY - originY;
        const ratio = nextZ / curZ;
        const nextPx = cursorRelX - (cursorRelX - curPx) * ratio;
        const nextPy = cursorRelY - (cursorRelY - curPy) * ratio;
        svg.setAttribute("data-zoom", String(nextZ));
        svg.setAttribute("data-pan-x", String(+nextPx.toFixed(1)));
        svg.setAttribute("data-pan-y", String(+nextPy.toFixed(1)));
        applySvgTransform(host, svg);
      }, { passive: false });
    };

    const scanDiagrams = () => {
      document.querySelectorAll("svg").forEach(bindDiagramSvg);
    };
    scanDiagrams();
    const obsRoot = document.getElementById("fdaiMain") || document.body;
    let diagScanTimer = 0;
    const scheduleDiagScan = () => {
      if (diagScanTimer) return;
      diagScanTimer = window.setTimeout(() => {
        diagScanTimer = 0;
        window.requestAnimationFrame(scanDiagrams);
      }, 80);
    };
    const obs = new MutationObserver((records) => {
      for (let i = 0; i < records.length; i += 1) {
        const added = records[i].addedNodes;
        for (let j = 0; j < added.length; j += 1) {
          const n = added[j];
          if (n instanceof SVGSVGElement || (n instanceof Element && n.querySelector("svg"))) {
            scheduleDiagScan();
            return;
          }
        }
      }
    });
    obs.observe(obsRoot, { childList: true, subtree: true });
    document.addEventListener("keydown", (e) => {
      if (e.key === "Escape") {
        const active = document.querySelector(".panel-view[data-panel-id]:not([hidden])");
        if (active) releaseDiagramSelection(active);
      }
    });

    window.fdaiReleaseDiagramSelection = releaseDiagramSelection;

    // Collapsible Ontology Instance Timeline (default collapsed to maximize canvas height)
    document.querySelectorAll(".inst-timeline").forEach((tl) => {
      if (tl.dataset.tlEnhanced === "1") return;
      tl.dataset.tlEnhanced = "1";
      tl.classList.add("is-collapsed");
      const head = tl.firstElementChild;
      if (head) {
        const btn = document.createElement("button");
        btn.type = "button";
        btn.className = "inst-timeline-toggle";
        btn.setAttribute("aria-expanded", "false");
        btn.textContent = "타임라인 펼치기 ▾";
        btn.addEventListener("click", (ev) => {
          ev.stopPropagation();
          const nextCollapsed = !tl.classList.contains("is-collapsed");
          tl.classList.toggle("is-collapsed", nextCollapsed);
          btn.setAttribute("aria-expanded", String(!nextCollapsed));
          btn.textContent = nextCollapsed ? "타임라인 펼치기 ▾" : "타임라인 접기 ▴";
          window.requestAnimationFrame(() => window.dispatchEvent(new Event("resize")));
        });
        head.appendChild(btn);
      }
    });

    // Enhance Semantic Map with top flow summary + clickable concept badges -> Right Detail Drawer
    document.querySelectorAll('[data-graph-view-pane="semantic"]').forEach((pane) => {
      if (pane.dataset.semEnhanced === "1") return;
      pane.dataset.semEnhanced = "1";
      const flow = document.createElement("div");
      flow.className = "semantic-flow-strip";
      flow.innerHTML = `
        <div class="semantic-flow-step"><span>1. 비즈니스 · 운영 맥락</span><span>4개 개념 →</span></div>
        <div class="semantic-flow-step"><span>2. 인프라 · 런타임 리소스</span><span>6개 개념 →</span></div>
        <div class="semantic-flow-step"><span>3. 관측 · 데이터 계통</span><span>4개 개념 →</span></div>
        <div class="semantic-flow-step"><span>4. 정책 · 안전 · 감사</span><span>4개 개념</span></div>
      `;
      pane.prepend(flow);
      pane.querySelectorAll(".semantic-pills .cs-badge").forEach((badge) => {
        badge.setAttribute("role", "button");
        badge.setAttribute("tabindex", "0");
        const openConcept = () => {
          const concept = (badge.textContent || "").trim();
          const bandTitle = badge.closest(".semantic-band")?.querySelector(".semantic-band-head span:first-child")?.textContent?.trim() || "시맨틱 계층";
          openFloatingDrawer({
            title: concept,
            meta: `${bandTitle} · FDAI 정규 운영 온톨로지`,
            body: `${concept} 개념은 온톨로지 의미 계층에 등록되어 리소스·관측·정책·감사 근거를 정규화합니다. 온톨로지는 의미와 관계만 검증하며 실행 권한을 부여하지 않습니다.`,
            facts: [
              ["소속 계층", bandTitle],
              ["정규 개념", concept],
              ["권한 경계", "의미 검증 전용 (권한 부여 불가)"],
              ["연계 근거", "데이터 계통 · 2단계 SHA-256 감사 원장"]
            ],
            href: panelUrl("rules"),
            hrefLabel: "연계 운영 규칙 보기 →"
          }, badge);
        };
        badge.addEventListener("click", openConcept);
        badge.addEventListener("keydown", (ev) => {
          if (ev.key === "Enter" || ev.key === " ") { ev.preventDefault(); openConcept(); }
        });
      });
    });
  }

  /* ==========================================================================
     Component-First Universal Chart Click -> Right Detail Drawer & Drilldown
     ========================================================================== */
  function initChartDrilldown() {
    if (window.__fdaiChartDrilldownReady) return;
    window.__fdaiChartDrilldownReady = true;

    const drilldownForContext = (svgOrEl, titleText) => {
      const id = svgOrEl?.id || "";
      const txt = (titleText || "").toLowerCase();
      if (id === "ovLlmTrendSvg" || txt.includes("토큰") || txt.includes("t1") || txt.includes("t2")) {
        return { href: panelUrl("settings-models"), label: "AI 모델 바인딩 설정 →" };
      }
      if (id === "ovCostTrendSvg" || txt.includes("비용") || txt.includes("예산")) {
        return { href: panelUrl("cost-governance"), label: "비용 거버넌스 상세 →" };
      }
      if (id === "ovOutcomeTrendSvg" || txt.includes("해결률") || txt.includes("mttr") || txt.includes("성과")) {
        return { href: panelUrl("audit"), label: "감사 원장 근거 보기 →" };
      }
      if (txt.includes("보안") || txt.includes("cve") || txt.includes("취약점")) {
        return { href: panelUrl("code-security"), label: "코드 보안 화면 열기 →" };
      }
      if (txt.includes("승인") || txt.includes("hil") || txt.includes("사람")) {
        return { href: panelUrl("hil-queue"), label: "승인 요청 검토하기 →" };
      }
      if (txt.includes("알림") || txt.includes("억제") || txt.includes("노이즈")) {
        return { href: panelUrl("rules"), label: "관련 운영 규칙 보기 →" };
      }
      if (txt.includes("보정") || txt.includes("예측") || txt.includes("sre") || txt.includes("위험")) {
        return { href: panelUrl("incidents"), label: "장애 대응 화면 열기 →" };
      }
      return { href: panelUrl("live"), label: "실시간 모니터링 열기 →" };
    };

    document.addEventListener("click", (e) => {
      if (!(e.target instanceof Element)) return;
      if (e.target.closest("a, [data-drawer-title], [data-jump-panel], [data-gnode-name], [data-ag-node], [data-org-node], .ev-rca-node, .cs-zoom-badge")) return;

      // 1. Direct clickable SVG chart points/bars/segments (scatter, stacked bar, LLM stack, alert quality, calibration)
      const shape = e.target.closest("svg circle[data-ut-title], svg circle[data-tip-text], svg circle[data-cal-tip], svg rect[data-ut-title], svg g.ov-llm-bar");
      if (shape) {
        const svg = shape.closest("svg");
        const title = shape.getAttribute("data-ut-title")
          || shape.getAttribute("data-tip-text")
          || shape.getAttribute("data-cal-tip")
          || shape.getAttribute("data-llm-msg")
          || svg?.getAttribute("aria-label")
          || "차트 항목 상세";
        const val = shape.getAttribute("data-ut-val") || "";
        const body = shape.getAttribute("data-ut-body")
          || shape.getAttribute("data-tip-text")
          || shape.getAttribute("data-cal-tip")
          || shape.getAttribute("data-llm-msg")
          || "선택한 차트 지점의 측정 근거와 드릴다운 경로입니다.";
        const meta = shape.getAttribute("data-ut-meta") || svg?.getAttribute("aria-label") || "실시간 관측 차트";
        const dd = drilldownForContext(svg, `${title} ${body} ${meta}`);
        const facts = [["차트", svg?.getAttribute("aria-label") || "운영 차트"], ["선택 항목", title]];
        if (val) facts.push(["측정값", val]);
        if (meta) facts.push(["상세 기준", meta]);
        openFloatingDrawer({
          title,
          meta,
          body,
          facts,
          href: dd.href,
          hrefLabel: dd.label
        }, shape);
        return;
      }

      // 2. Interactive Line / Area / Calibration SVG click (snap to nearest data point on crosshair chart)
      const lineSvg = e.target.closest("svg.cs-ut-interactive-svg:not(.kpi-spark)");
      if (lineSvg) {
        const circles = Array.from(lineSvg.querySelectorAll("circle:not([data-ut-overlay])")).filter((c) => {
          const r = parseFloat(c.getAttribute("r") || "0");
          return r >= 2.5 && r <= 9;
        });
        if (circles.length) {
          const rect = lineSvg.getBoundingClientRect();
          const vb = (lineSvg.getAttribute("viewBox") || `0 0 ${rect.width} ${rect.height}`).trim().split(/[\s,]+/).map(Number);
          const svgX = ((e.clientX - rect.left) / Math.max(1, rect.width)) * (vb[2] || rect.width);
          let nearest = circles[0];
          let minD = Math.abs(parseFloat(nearest.getAttribute("cx") || "0") - svgX);
          circles.forEach((c) => {
            const d = Math.abs(parseFloat(c.getAttribute("cx") || "0") - svgX);
            if (d < minD) { minD = d; nearest = c; }
          });
          const title = nearest.getAttribute("data-ut-title") || lineSvg.getAttribute("aria-label") || "시계열 지점";
          const val = nearest.getAttribute("data-ut-val") || "";
          const body = nearest.getAttribute("data-ut-body") || nearest.getAttribute("data-cal-tip") || nearest.getAttribute("data-ut-meta") || "선택한 시계열 지점의 실측·예측 상세 정보입니다.";
          const meta = nearest.getAttribute("data-ut-meta") || lineSvg.getAttribute("aria-label") || "시계열 차트";
          const dd = drilldownForContext(lineSvg, `${title} ${body} ${meta}`);
          const facts = [["차트", lineSvg.getAttribute("aria-label") || "시계열 추이"], ["선택 지점", title]];
          if (val) facts.push(["측정값", val]);
          if (meta) facts.push(["기준 비교", meta]);
          openFloatingDrawer({ title, meta, body, facts, href: dd.href, hrefLabel: dd.label }, lineSvg);
          return;
        }
      }

      // 3. Posture Donut Ring (.ov-ring-wrap) & HTML Bar/Distribution Charts
      const htmlChart = e.target.closest(".ov-ring-wrap, .ov-bar-row, .domain-bar-row, .gov-stack-seg, .dist-bar > span");
      if (htmlChart) {
        const title = htmlChart.getAttribute("data-ut-title") || htmlChart.getAttribute("aria-label") || "지표 상세";
        const val = htmlChart.getAttribute("data-ut-val") || "";
        const body = htmlChart.getAttribute("data-ut-body") || (htmlChart.textContent || "").replace(/\s+/g, " ").trim();
        const meta = htmlChart.getAttribute("data-ut-meta") || "운영 분포 · 비율 지표";
        const dd = drilldownForContext(htmlChart, `${title} ${body}`);
        const facts = [["항목", title]];
        if (val) facts.push(["값/비율", val]);
        if (meta) facts.push(["근거", meta]);
        openFloatingDrawer({ title, meta, body, facts, href: dd.href, hrefLabel: dd.label }, htmlChart);
      }
    });
  }

  /* ==========================================================================
     UX Auto-Close Drawers/Sidebars on Navigation + WCAG 2.1 AA Invariants
     ========================================================================== */
  function closeSidebarAndDrawersOnNav() {
    if (window.__fdaiAutoCloseNavWired) return;
    window.__fdaiAutoCloseNavWired = true;
    document.addEventListener("click", (e) => {
      if (!(e.target instanceof Element)) return;
      const link = e.target.closest("#fdaiDrawerBackdrop a[href], #fdaiFloatDrawer a[href], [data-float-inspector='panel'] a[href], #fdaiChatSidebar a[href], #evAuditDrawer a[href]");
      if (!link) return;
      const rawHref = (link.getAttribute("href") || "").trim();
      closeDrawer();
      closeFloatingDrawer(false);
      document.getElementById("evAuditDrawer")?.classList.remove("is-open");
      if (chatOpen) toggleChatSidebar(false);
      if (!rawHref || rawHref.startsWith("http") || rawHref.startsWith("mailto:")) return;
      let targetPanel = "";
      const hm = rawHref.match(/#tab=([a-z0-9-]+)/i);
      if (hm) {
        targetPanel = hm[1];
      } else if (rawHref.startsWith("/")) {
        const clean = rawHref.replace(/\/+$/, "");
        if (clean.startsWith("/settings/")) targetPanel = `settings-${clean.slice("/settings/".length)}`;
        else if (clean.startsWith("/labs/")) targetPanel = clean.slice("/labs/".length);
        else if (!clean.slice(1).includes("/")) targetPanel = clean.slice(1);
      }
      if (targetPanel && document.querySelector(`.panel-view[data-panel-id="${targetPanel}"]`)) {
        e.preventDefault();
        navigatePanel(targetPanel, false);
      }
    }, true);
  }

  function ensureAccessibilityInvariants() {
    // 1. WCAG 2.4.1 Skip-to-main-content link
    const root = document.getElementById("fdaiShellRoot") || document.body;
    const main = document.getElementById("fdaiMain") || document.querySelector("main");
    if (main && !main.hasAttribute("tabindex")) main.setAttribute("tabindex", "-1");
    if (root && main && !document.querySelector("a.skip-link")) {
      const skip = document.createElement("a");
      skip.className = "skip-link";
      skip.href = `#${main.id || "fdaiMain"}`;
      skip.textContent = "본문으로 바로가기";
      root.prepend(skip);
    }

    // 2. WCAG 1.3.1 / 2.4.6 Semantic <h1> landmark (promote .page-breadcrumb h2 -> h1, zero visual change)
    if (!document.querySelector("h1")) {
      const bc = document.querySelector("h2.page-breadcrumb");
      if (bc && bc.parentElement) {
        const h1 = document.createElement("h1");
        Array.from(bc.attributes).forEach((attr) => h1.setAttribute(attr.name, attr.value));
        while (bc.firstChild) h1.appendChild(bc.firstChild);
        bc.parentElement.replaceChild(h1, bc);
      }
    }

    // 3. WCAG 2.1.1 Keyboard access on clickable table rows & visual chart bars
    const enhanceKeyboard = (scope = document) => {
      scope.querySelectorAll("tr.row-active, tr[data-rule-id], tr[data-doc-id], tr[data-vuln-id], tr[data-code-id], tr[data-base-id], tr[data-conv-id], .gov-stack-seg, .ov-ring-wrap, .ov-bar-row, .domain-bar-row").forEach((el) => {
        if (el.dataset.a11yKb === "1") return;
        el.dataset.a11yKb = "1";
        if (!el.hasAttribute("tabindex")) el.setAttribute("tabindex", "0");
        if (!el.hasAttribute("role") && el.tagName !== "TR") el.setAttribute("role", "button");
        el.addEventListener("keydown", (ev) => {
          if (ev.key === "Enter" || ev.key === " ") {
            if (ev.target instanceof Element && ev.target.closest("button, a, input, select, textarea")) return;
            ev.preventDefault();
            el.click();
          }
        });
      });
    };
    enhanceKeyboard(document);
    if (!window.__fdaiA11yObs && main) {
      let a11yTimer = 0;
      const a11yQueue = new Set();
      window.__fdaiA11yObs = new MutationObserver((records) => {
        for (let i = 0; i < records.length; i += 1) {
          const added = records[i].addedNodes;
          for (let j = 0; j < added.length; j += 1) {
            if (added[j] instanceof Element) a11yQueue.add(added[j]);
          }
        }
        if (a11yQueue.size > 0 && !a11yTimer) {
          a11yTimer = window.setTimeout(() => {
            a11yTimer = 0;
            window.requestAnimationFrame(() => {
              const items = Array.from(a11yQueue);
              a11yQueue.clear();
              if (items.length > 20) {
                enhanceKeyboard(main);
              } else {
                for (let k = 0; k < items.length; k += 1) {
                  if (items[k].isConnected) enhanceKeyboard(items[k]);
                }
              }
            });
          }, 80);
        }
      });
      window.__fdaiA11yObs.observe(main, { childList: true, subtree: true });
    }
  }

  function initViewportFitDisclosures() {
    const sync = () => {
      document.querySelectorAll("details[data-auto-fit-disclosure]").forEach((el) => {
        if (el.dataset.afWired !== "1") {
          el.dataset.afWired = "1";
          const sum = el.querySelector(":scope > summary");
          sum?.addEventListener("click", () => { el.dataset.userToggled = "1"; });
        }
        const panel = el.closest(".panel-view");
        if (panel && panel.hidden) return;
        const scroller = el.closest(".main-canvas") || document.documentElement;
        const bentoMin = parseInt(el.getAttribute("data-auto-fit-bento") || "0", 10) || 0;
        const mainW = scroller === document.documentElement ? window.innerWidth : scroller.clientWidth;
        const inBentoSide = bentoMin > 0 && mainW >= bentoMin;
        if (el.dataset.lastBentoSide !== String(inBentoSide)) {
          el.dataset.lastBentoSide = String(inBentoSide);
          delete el.dataset.userToggled;
        }
        if (el.dataset.userToggled === "1") return;
        if (inBentoSide) {
          el.open = true;
          return;
        }
        const sRect = scroller === document.documentElement ? { top: 0 } : scroller.getBoundingClientRect();
        const viewH = scroller === document.documentElement ? window.innerHeight : scroller.clientHeight;
        const scrollTop = scroller === document.documentElement ? window.scrollY : scroller.scrollTop;
        const topInFlow = el.getBoundingClientRect().top - sRect.top + scrollTop;
        const remaining = Math.round(viewH - topInFlow);
        const minSpace = parseInt(el.getAttribute("data-auto-fit-disclosure") || "220", 10) || 220;
        el.open = remaining >= minSpace;
      });
    };
    let rafId = 0;
    const schedule = () => {
      if (rafId) cancelAnimationFrame(rafId);
      rafId = requestAnimationFrame(() => { rafId = 0; sync(); });
    };
    schedule();
    window.setTimeout(sync, 120);
    window.addEventListener("resize", schedule, { passive: true });
    if (typeof window.ResizeObserver === "function") {
      const main = document.getElementById("fdaiMain");
      if (main) new ResizeObserver(schedule).observe(main);
    }
    window.addEventListener("fdai:panelchange", () => {
      document.querySelectorAll("details[data-auto-fit-disclosure]").forEach((el) => {
        delete el.dataset.userToggled;
      });
      schedule();
    });
  }

  /* ==========================================================================
     Component-First Skeleton Pre-Render & Container ResizeObserver Chart Engine
     ========================================================================== */
  const prefersReducedMotion = () =>
    typeof window.matchMedia === "function" && window.matchMedia("(prefers-reduced-motion: reduce)").matches;

  function showPanelSkeleton(panelEl, durationMs) {
    if (!panelEl || prefersReducedMotion()) return;
    const prev = panelEl.querySelector(":scope > .cs-skel-overlay");
    if (prev) prev.remove();
    const ov = document.createElement("div");
    ov.className = "cs-skel-overlay";
    ov.setAttribute("aria-hidden", "true");
    ov.innerHTML = `
      <div class="cs-skel-kpi-row">
        <div class="cs-skel-kpi-cell"><span class="cs-skeleton cs-skel-line is-short"></span><span class="cs-skeleton cs-skel-line is-med" style="height:22px"></span></div>
        <div class="cs-skel-kpi-cell"><span class="cs-skeleton cs-skel-line is-short"></span><span class="cs-skeleton cs-skel-line is-med" style="height:22px"></span></div>
        <div class="cs-skel-kpi-cell"><span class="cs-skeleton cs-skel-line is-short"></span><span class="cs-skeleton cs-skel-line is-med" style="height:22px"></span></div>
        <div class="cs-skel-kpi-cell"><span class="cs-skeleton cs-skel-line is-short"></span><span class="cs-skeleton cs-skel-line is-med" style="height:22px"></span></div>
      </div>
      <span class="cs-skeleton cs-skel-chart"></span>
    `;
    panelEl.setAttribute("aria-busy", "true");
    panelEl.appendChild(ov);
    window.setTimeout(() => {
      ov.classList.add("is-fading");
      window.setTimeout(() => {
        ov.remove();
        panelEl.removeAttribute("aria-busy");
      }, 140);
    }, Math.max(80, durationMs || 140));
  }

  function showChartSkeleton(chartBox, durationMs) {
    if (!chartBox || prefersReducedMotion()) return;
    const prev = chartBox.querySelector(":scope > .cs-skel-chart-overlay");
    if (prev) prev.remove();
    const ov = document.createElement("div");
    ov.className = "cs-skel-chart-overlay";
    ov.setAttribute("aria-hidden", "true");
    ov.innerHTML = `
      <span class="cs-skeleton cs-skel-line is-short"></span>
      <span class="cs-skeleton" style="width:100%;height:100%"></span>
      <span class="cs-skeleton cs-skel-line is-med"></span>
    `;
    chartBox.appendChild(ov);
    window.setTimeout(() => {
      ov.classList.add("is-fading");
      window.setTimeout(() => ov.remove(), 120);
    }, Math.max(70, durationMs || 110));
  }

  window.fdaiSkeleton = {
    showPanel: showPanelSkeleton,
    showChart: showChartSkeleton
  };

  function initResponsiveChartEngine() {
    if (window.__fdaiResponsiveChartEngine) return;
    window.__fdaiResponsiveChartEngine = true;

    const compactAxisTicks = (svg) => {
      const w = svg.getBoundingClientRect().width;
      if (w <= 0) return;
      const texts = Array.from(svg.querySelectorAll("text"));
      // Group bottom X-axis labels (near maximum Y) and hide odd ticks on narrow containers
      let maxY = -Infinity;
      texts.forEach((t) => {
        const y = parseFloat(t.getAttribute("y") || "0");
        if (y > maxY) maxY = y;
      });
      const xTicks = texts.filter((t) => {
        const y = parseFloat(t.getAttribute("y") || "0");
        return maxY > 80 && Math.abs(y - maxY) <= 14;
      });
      if (xTicks.length >= 6) {
        xTicks.forEach((t, idx) => {
          const hide = w < 620 && idx % 2 === 1 && idx !== xTicks.length - 1;
          t.classList.toggle("is-tick-hidden", hide);
        });
      }
    };

    const reflowAllVisibleCharts = () => {
      document.querySelectorAll(".panel-view:not([hidden]) svg").forEach((svg) => {
        if (!(svg instanceof SVGSVGElement)) return;
        if (svg.classList.contains("kpi-spark")) return;
        const vb = (svg.getAttribute("viewBox") || "").trim().split(/[\s,]+/).map(Number);
        if (vb.length !== 4 || vb[2] < 300 || vb[3] < 100) return;
        if (isReflowableChartSvg(svg)) {
          reflowChartSvg1to1(svg);
          compactAxisTicks(svg);
        }
      });
    };

    if (typeof window.ResizeObserver === "function") {
      let roRaf = 0;
      const scheduleReflow = () => {
        if (roRaf) cancelAnimationFrame(roRaf);
        roRaf = requestAnimationFrame(() => {
          roRaf = 0;
          reflowAllVisibleCharts();
        });
      };
      const ro = new ResizeObserver(scheduleReflow);
      const main = document.getElementById("fdaiMain");
      if (main) ro.observe(main);
      document.querySelectorAll(".chart-box").forEach((box) => ro.observe(box));
    }

    // Brief skeleton pre-render feedback on panel transitions & chart mode/timeframe toggles
    let lastSkelPanel = currentPanelId;
    window.addEventListener("fdai:panelchange", (ev) => {
      const pid = ev?.detail?.panelId;
      if (pid && pid !== lastSkelPanel) {
        lastSkelPanel = pid;
        const panelEl = document.querySelector(`.panel-view[data-panel-id="${pid}"]`);
        if (panelEl && !panelEl.closest('[data-layout-tier="fullbleed"]')) {
          showPanelSkeleton(panelEl, 130);
        }
      }
    });

    document.addEventListener("click", (e) => {
      if (!(e.target instanceof Element)) return;
      const ctl = e.target.closest(".seg-btn, [role='tab']");
      if (!ctl) return;
      const card = ctl.closest(".surface-card, section");
      const chartBox = card?.querySelector(".chart-box");
      if (chartBox) {
        showChartSkeleton(chartBox, 110);
        window.requestAnimationFrame(reflowAllVisibleCharts);
      }
    });
  }

  function initOntologyInstanceSearch() {
    const inp = document.getElementById("ontoInstSearch");
    const listbox = document.getElementById("ontoInstListbox");
    const resetBtn = document.getElementById("ontoInstResetRoot");
    const countEl = document.getElementById("ontoInstSearchCount");
    const pane = inp?.closest("[data-graph-view-pane='instance']");
    if (!inp || !listbox || !pane || inp.dataset.searchWired === "1") return;
    inp.dataset.searchWired = "1";

    const nodes = Array.from(pane.querySelectorAll("g.graph-node[data-gnode-name]"));
    const edges = Array.from(pane.querySelectorAll("g.svg-edge-group"));
    const centerNode = pane.querySelector('g.graph-node[data-gnode-id="aks"]');
    const origCenterSnapshot = centerNode ? {
      name: centerNode.getAttribute("data-gnode-name") || "prod-aks-02",
      type: centerNode.getAttribute("data-gnode-type") || "",
      status: centerNode.getAttribute("data-gnode-status") || "",
      lineage: centerNode.getAttribute("data-gnode-lineage") || "",
      note: centerNode.getAttribute("data-gnode-note") || "",
      icon: centerNode.querySelector("image")?.getAttribute("href") || "/azure-icons/kubernetes-services.svg",
      t1: centerNode.querySelectorAll("text")[0]?.textContent || "prod-aks-02",
      t2: centerNode.querySelectorAll("text")[1]?.textContent || "AKS · prod-core-kr · 18노드"
    } : null;

    const iconForType = (typeStr) => {
      const s = (typeStr || "").toLowerCase();
      if (s.includes("kubernetes") || s.includes("aks")) return "/azure-icons/kubernetes-services.svg";
      if (s.includes("postgres")) return "/azure-icons/postgresql.svg";
      if (s.includes("cosmos")) return "/azure-icons/cosmos-db.svg";
      if (s.includes("sql")) return "/azure-icons/sql-database.svg";
      if (s.includes("redis")) return "/azure-icons/cache-redis.svg";
      if (s.includes("key vault") || s.includes("keyvault")) return "/azure-icons/key-vault.svg";
      if (s.includes("service bus") || s.includes("servicebus")) return "/azure-icons/service-bus.svg";
      if (s.includes("event hub")) return "/azure-icons/event-hubs.svg";
      if (s.includes("storage")) return "/azure-icons/storage-account.svg";
      if (s.includes("registry") || s.includes("acr")) return "/azure-icons/container-registry.svg";
      if (s.includes("application gateway") || s.includes("gateway")) return "/azure-icons/application-gateway.svg";
      if (s.includes("load balancer")) return "/azure-icons/load-balancer.svg";
      if (s.includes("firewall")) return "/azure-icons/firewall.svg";
      if (s.includes("bastion")) return "/azure-icons/bastion.svg";
      if (s.includes("network security") || s.includes("nsg")) return "/azure-icons/network-security-group.svg";
      if (s.includes("virtual network") || s.includes("vnet")) return "/azure-icons/virtual-network.svg";
      if (s.includes("public ip") || s.includes("waf")) return "/azure-icons/public-ip.svg";
      if (s.includes("identity")) return "/azure-icons/managed-identity.svg";
      if (s.includes("container app")) return "/azure-icons/container-apps.svg";
      if (s.includes("scale set") || s.includes("vmss")) return "/azure-icons/vm-scale-sets.svg";
      if (s.includes("openai")) return "/azure-icons/azure-openai.svg";
      if (s.includes("foundry")) return "/azure-icons/ai-foundry.svg";
      if (s.includes("disk")) return "/azure-icons/disks.svg";
      if (s.includes("virtual machine") || s.includes("gpu") || s.includes("vm")) return "/azure-icons/virtual-machine.svg";
      return "/azure-icons/monitor.svg";
    };

    // Full multi-subscription Azure resource directory (canvas nodes + all off-canvas subscription resources)
    const FULL_INVENTORY_FALLBACK = [
      { id: "prod-aks-02", gnodeId: "aks", name: "prod-aks-02", type: "Azure Kubernetes Service", sub: "prod-core-kr", rg: "rg-orders-prod", status: "CPU 예측 +5m", tone: "sre", icon: "/azure-icons/kubernetes-services.svg", note: "기록 상태 3축: 운영 running · 가용성 주의(Freyr CPU 91% 예측) · 구성 변경 없음." },
      { id: "pg-orders-kr", gnodeId: "pg", name: "pg-orders-kr", type: "Azure PostgreSQL Flexible", sub: "prod-core-kr", rg: "rg-orders-prod", status: "연결 풀 92% 주의", tone: "sre", icon: "/azure-icons/postgresql.svg", note: "Private Endpoint 1.8ms 경로. 연결 풀 138/150 포화로 HIL-8841 승인 대기 중." },
      { id: "kv-prod-kr", gnodeId: "kv", name: "kv-prod-kr", type: "Azure Key Vault", sub: "sec-shared-hub", rg: "rg-sec-vault", status: "임시 예외 2건 만료", tone: "sec", icon: "/azure-icons/key-vault.svg", note: "Managed Identity 비밀키 접근 관계. 만료된 임시 IP 2건 회수 대기 중." },
      { id: "prod-gw-kr", gnodeId: "gw", name: "prod-gw-kr", type: "Application Gateway", sub: "prod-core-kr", rg: "rg-edge-kr", status: "정상 · 2.4k RPS", tone: "live", icon: "/azure-icons/application-gateway.svg", note: "외부 TLS 1.3 종단 및 WAF 통과 후 검증된 트래픽 경로로 AKS에 전달합니다." },
      { id: "kr-central-redis", gnodeId: "redis", name: "kr-central-redis", type: "Azure Cache for Redis", sub: "prod-core-kr", rg: "rg-orders-prod", status: "정상 · 적중 98.4%", tone: "live", icon: "/azure-icons/cache-redis.svg", note: "19:41 일시적 지연 142ms 후 자동 회복 검증 완료." },
      { id: "sb-orders-events", gnodeId: "sb", name: "sb-orders-events", type: "Azure Service Bus", sub: "prod-core-kr", rg: "rg-orders-prod", status: "정상 · 180/s", tone: "live", icon: "/azure-icons/service-bus.svg", note: "주문·결제 비동기 이벤트 브로커. Dead-letter 0건 유지 중." },
      { id: "acr-prod-kr", gnodeId: "acr", name: "acr-prod-kr", type: "Azure Container Registry", sub: "prod-core-kr", rg: "rg-platform-shared", status: "서명 이미지 검증됨", tone: "live", icon: "/azure-icons/container-registry.svg", note: "다이제스트 고정 서명 이미지만 Pull 허용." },
      { id: "law-prod-monitor", gnodeId: "law", name: "law-prod-monitor", type: "Azure Monitor / Log Analytics", sub: "prod-core-kr", rg: "rg-observability", status: "지연 12s · 정상", tone: "live", icon: "/azure-icons/monitor.svg", note: "Heimdall과 Huginn의 관측 시계열 및 진단 로그 수집 대상입니다." },
      { id: "mi-orders-workload", gnodeId: "mi", name: "mi-orders-workload", type: "Managed Identity", sub: "prod-core-kr", rg: "rg-orders-prod", status: "최소 권한 검증", tone: "live", icon: "/azure-icons/managed-identity.svg", note: "OIDC 워크로드 자격 증명으로 Key Vault와 ACR에 인증합니다." },
      { id: "vnet-prod-kr", gnodeId: "vnet", name: "vnet-prod-kr", type: "Virtual Network", sub: "prod-core-kr", rg: "rg-network-kr", status: "10.24.0.0/16 Private", tone: "live", icon: "/azure-icons/virtual-network.svg", note: "사설 네트워크 경계 및 NSG 정책 적용 중." },
      { id: "public-ip-gw", gnodeId: "pip", name: "public-ip-gw · waf-policy", type: "Public IP + WAF Policy", sub: "prod-core-kr", rg: "rg-edge-kr", status: "WAF 14규칙 활성", tone: "live", icon: "/azure-icons/public-ip.svg", note: "유일한 공용 진입 IP이며 WAF 14개 규칙이 적용되어 있습니다." },
      { id: "cosmos-catalog-kr", name: "cosmos-catalog-kr", type: "Azure Cosmos DB", sub: "prod-data-platform", rg: "rg-catalog-data", status: "정상 · RU 42%", tone: "live", icon: "/azure-icons/cosmos-db.svg", note: "상품 카탈로그 다중 리전 읽기 복제본. orders-api 및 search-api가 참조합니다." },
      { id: "sql-billing-prod", name: "sql-billing-prod", type: "Azure SQL Database", sub: "prod-data-platform", rg: "rg-billing-data", status: "정상 · DTU 38%", tone: "live", icon: "/azure-icons/sql-database.svg", note: "정산 원장 DB. Private Endpoint 전용 접근 및 TDE 고객 관리 키 적용." },
      { id: "eh-telemetry-ingest", name: "eh-telemetry-ingest", type: "Azure Event Hubs", sub: "prod-data-platform", rg: "rg-streaming-kr", status: "정상 · 4.2k msg/s", tone: "live", icon: "/azure-icons/event-hubs.svg", note: "실시간 텔레메트리 수집 허브. Huginn·Heimdall 컨슈머 그룹 연결." },
      { id: "st-orders-archive", name: "st-orders-archive", type: "Storage Account", sub: "prod-data-platform", rg: "rg-audit-archive", status: "정상 · 불변 WORM", tone: "live", icon: "/azure-icons/storage-account.svg", note: "감사 증적 및 장기 로그 보관용 불변 스토리지(Private Endpoint 전용)." },
      { id: "azfw-hub-kr", name: "azfw-hub-kr", type: "Azure Firewall", sub: "sec-shared-hub", rg: "rg-hub-network", status: "정상 · IDPS 활성", tone: "live", icon: "/azure-icons/firewall.svg", note: "전 구독 이그레스 중앙 통제 방화벽. 허용 목록 외 외부 통신 차단." },
      { id: "bas-ops-kr", name: "bas-ops-kr", type: "Azure Bastion", sub: "sec-shared-hub", rg: "rg-hub-network", status: "정상 · JIT 연동", tone: "live", icon: "/azure-icons/bastion.svg", note: "공인 IP 없는 사설 관리 접속 전용 Bastion 호스트." },
      { id: "lb-internal-orders", name: "lb-internal-orders", type: "Azure Load Balancer", sub: "prod-core-kr", rg: "rg-network-kr", status: "정상 · 헬스 100%", tone: "live", icon: "/azure-icons/load-balancer.svg", note: "사설 서브넷 내부 트래픽 분산용 표준 로드 밸런서." },
      { id: "aoai-fdai-kr", name: "aoai-fdai-kr", type: "Azure OpenAI", sub: "prod-core-kr", rg: "rg-ai-platform", status: "정상 · T1/T2 모델", tone: "live", icon: "/azure-icons/azure-openai.svg", note: "잔여 모호성 T1/T2 추론 전용 Private Endpoint 모델 배포." },
      { id: "foundry-eval-kr", name: "foundry-eval-kr", type: "Azure AI Foundry", sub: "prod-core-kr", rg: "rg-ai-platform", status: "정상 · 평가 파이프라인", tone: "live", icon: "/azure-icons/ai-foundry.svg", note: "대화 품질 및 예측 보정 평가용 AI Foundry 프로젝트." },
      { id: "ca-orders-worker", name: "ca-orders-worker", type: "Azure Container Apps", sub: "prod-core-kr", rg: "rg-orders-prod", status: "정상 · 4 레플리카", tone: "live", icon: "/azure-icons/container-apps.svg", note: "비동기 주문 후처리 워커. sb-orders-events 큐 기반 오토스케일." },
      { id: "kr-batch-gpu01", name: "kr-batch-gpu01", type: "Azure Virtual Machine (GPU)", sub: "prod-data-platform", rg: "rg-ml-batch", status: "유휴 14일 · 비용 주의", tone: "sre", icon: "/azure-icons/virtual-machine.svg", note: "14일 이상 GPU 사용률 5% 미만. 월 $1,420 절감 권고 대상." },
      { id: "disk-orphan-east-09", name: "disk-orphan-east-09", type: "Managed Disk (Premium P30)", sub: "prod-data-platform", rg: "rg-ml-batch", status: "미연결 · 승인 대기", tone: "human", icon: "/azure-icons/disks.svg", note: "30일 이상 미연결 고아 디스크. 스냅샷 후 회수 승인 요청 연결." },
      { id: "nsg-prod-edge", name: "nsg-prod-edge", type: "Network Security Group", sub: "sec-shared-hub", rg: "rg-hub-network", status: "포트 변경 감지", tone: "sec", icon: "/azure-icons/network-security-group.svg", note: "기준선 외 포트 개방 변경이 감지되어 보안 담당자에게 알림 전송됨." },
      { id: "pg-analytics-dev-02", name: "pg-analytics-dev-02", type: "Azure PostgreSQL Flexible", sub: "prod-data-platform", rg: "rg-analytics-dev", status: "과프로비저닝 권고", tone: "sre", icon: "/azure-icons/postgresql.svg", note: "E8ds_v4 → D4ds_v4 축소 시 월 $940 절감 가능." },
      { id: "aks-batch-pool-03", name: "aks-batch-pool-03", type: "AKS Node Pool (VMSS)", sub: "prod-data-platform", rg: "rg-ml-batch", status: "사용률 14% · 권고", tone: "sre", icon: "/azure-icons/vm-scale-sets.svg", note: "야간 배치 외 저활용 노드 풀. 8→2 축소 권고." },
      { id: "kv-sec-shared", name: "kv-sec-shared", type: "Azure Key Vault", sub: "sec-shared-hub", rg: "rg-sec-vault", status: "정상 · RBAC 전용", tone: "live", icon: "/azure-icons/key-vault.svg", note: "중앙 인증서·HSM 키 관리용 공용 Key Vault." },
      { id: "redis-dev-cache-01", name: "redis-dev-cache-01", type: "Azure Cache for Redis", sub: "prod-data-platform", rg: "rg-analytics-dev", status: "검증 완료 · 절감", tone: "live", icon: "/azure-icons/cache-redis.svg", note: "Premium P2 → Standard C2 하향 조정 검증 완료." },
      { id: "vnet-hub-sec", name: "vnet-hub-sec", type: "Virtual Network", sub: "sec-shared-hub", rg: "rg-hub-network", status: "10.10.0.0/16 Hub", tone: "live", icon: "/azure-icons/virtual-network.svg", note: "중앙 보안 허브 VNet. 전 구독 피어링 및 방화벽 라우팅 관문." },
      { id: "law-sec-sentinel", name: "law-sec-sentinel", type: "Azure Monitor / Log Analytics", sub: "sec-shared-hub", rg: "rg-observability", status: "미관측 2건 분리", tone: "neutral", icon: "/azure-icons/monitor.svg", note: "보안 감사 전용 워크스페이스. 미수집 커넥터 2건은 0 대체 없이 분리 표기." }
    ];

    let liveInventory = null;
    let liveSourceLabel = "전체 인벤토리 (30개 대표 · Live 오프라인 프리뷰)";
    let activeIdx = -1;
    let currentItems = [];
    let fetchTimer = 0;

    function normalizeLiveRecords(payload) {
      const data = payload && (payload.data || payload);
      const arr = Array.isArray(data?.resources) ? data.resources
        : Array.isArray(data?.items) ? data.items
        : Array.isArray(data) ? data : [];
      return arr.map((r) => {
        const id = String(r.id || r.resource_id || r.name || "");
        const name = String(r.name || r.display_name || id.split("/").pop() || id);
        const type = String(r.resource_type || r.type || r.kind || "Azure Resource");
        const sub = String(r.subscription_name || r.subscription_id || r.subscription || "Azure");
        const rg = String(r.resource_group || r.rg || "");
        const st = String(r.operational_state || r.status || r.availability_state || "관측됨");
        const tone = /fail|err|crit|차단|이상|만료/i.test(st) ? "sec" : /warn|degrad|주의|예측|지연/i.test(st) ? "sre" : /unknown|unmeas|미관측/i.test(st) ? "neutral" : "live";
        return {
          id: id || name,
          gnodeId: nodes.find((n) => (n.getAttribute("data-gnode-name") || "").toLowerCase() === name.toLowerCase())?.getAttribute("data-gnode-id") || "",
          name,
          type,
          sub,
          rg,
          status: st,
          tone,
          icon: iconForType(type),
          note: r.summary || `${sub}${rg ? ` / ${rg}` : ""} 소속 ${type} 실측 온톨로지 인스턴스입니다.`
        };
      }).filter((x) => x.name);
    }

    async function queryLiveInventory(q) {
      if (IS_STATIC_MOCK) return;
      const isLive = window.fdaiV4Live && typeof window.fdaiV4Live.isLiveMode === "function" ? window.fdaiV4Live.isLiveMode() : true;
      if (!isLive) { liveInventory = null; liveSourceLabel = "전체 인벤토리 (Sample 모드)"; return; }
      const url = `/api/v4/governance/ontology/instances?limit=200${q ? `&search=${encodeURIComponent(q)}` : ""}`;
      try {
        const resp = await fetch(url, { headers: { Accept: "application/json" } });
        if (!resp.ok) return;
        const json = await resp.json();
        if (json && (json.measurement_state === "measured" || json.measurement_state === "partial")) {
          const parsed = normalizeLiveRecords(json);
          if (parsed.length) {
            liveInventory = parsed;
            liveSourceLabel = `Live 전체 인벤토리 (${parsed.length}건 응답)`;
            renderListbox(inp.value || "");
          }
        }
      } catch (_e) { if (window.__fdaiReportDiag) window.__fdaiReportDiag("shell", _e); }
    }

    function filterInventory(rawQ) {
      const q = (rawQ || "").trim().toLowerCase();
      const isLive = isShellLiveMode();
      const src = isLive ? (Array.isArray(liveInventory) ? liveInventory : []) : FULL_INVENTORY_FALLBACK;
      if (!q) return src.slice(0, 24);
      return src.filter((item) =>
        [item.name, item.id, item.type, item.sub, item.rg, item.status].join(" ").toLowerCase().includes(q)
      ).slice(0, 30);
    }

    function closeListbox() {
      listbox.hidden = true;
      inp.setAttribute("aria-expanded", "false");
      activeIdx = -1;
    }

    function selectInventoryItem(item) {
      if (!item) return;
      inp.value = item.name;
      closeListbox();
      nodes.forEach((n) => n.classList.remove("is-search-match", "is-search-dim"));
      edges.forEach((e) => e.classList.remove("is-search-dim"));

      const matchNode = (item.gnodeId && pane.querySelector(`g.graph-node[data-gnode-id="${item.gnodeId}"]`))
        || nodes.find((n) => (n.getAttribute("data-gnode-name") || "").toLowerCase() === item.name.toLowerCase());

      const syncInspectorText = (nodeEl) => {
        if (!nodeEl) return;
        pane.querySelectorAll("g.graph-node").forEach((n) => n.classList.toggle("is-selected", n === nodeEl));
        const setT = (id, v) => { const e = document.getElementById(id); if (e && v) e.textContent = v; };
        setT("govGraphInspName", nodeEl.getAttribute("data-gnode-name"));
        setT("govGraphInspType", nodeEl.getAttribute("data-gnode-type"));
        setT("govGraphInspStatus", nodeEl.getAttribute("data-gnode-status"));
        setT("govGraphInspLineage", nodeEl.getAttribute("data-gnode-lineage"));
        setT("govGraphInspNote", nodeEl.getAttribute("data-gnode-note"));
      };

      if (matchNode) {
        matchNode.classList.add("is-search-match");
        syncInspectorText(matchNode);
        if (countEl) { countEl.hidden = false; countEl.textContent = `캔버스 포커스: ${item.name}`; }
        return;
      }

      // Off-canvas resource selected -> dynamically refocus center root & inspector without blocking canvas!
      if (centerNode) {
        centerNode.setAttribute("data-gnode-name", item.name);
        centerNode.setAttribute("data-gnode-type", `${item.type} (검색 중심)`);
        centerNode.setAttribute("data-gnode-status", item.status);
        centerNode.setAttribute("data-gnode-lineage", `${item.sub}${item.rg ? ` / ${item.rg}` : ""} → ${item.name}`);
        centerNode.setAttribute("data-gnode-note", item.note || `${item.type} 리소스 중심 탐색 뷰입니다.`);
        const img = centerNode.querySelector("image");
        if (img && item.icon) img.setAttribute("href", item.icon);
        const texts = centerNode.querySelectorAll("text");
        if (texts[0]) texts[0].textContent = item.name;
        if (texts[1]) texts[1].textContent = `${item.type} · ${item.sub}`;
        centerNode.classList.add("is-search-match");
        syncInspectorText(centerNode);
      }
      if (resetBtn) resetBtn.hidden = false;
      if (countEl) { countEl.hidden = false; countEl.textContent = `중심 전환: ${item.name}`; }

      // Trigger live explore query when connected
      if (!IS_STATIC_MOCK) {
        fetch(`/api/v4/governance/ontology/instances/explore?root=${encodeURIComponent(item.id)}&depth=8&limit=200&activity_limit=30`, { headers: { Accept: "application/json" } }).catch(() => {});
      }
    }

    function renderListbox(rawQ) {
      const src = liveInventory && liveInventory.length ? liveInventory : FULL_INVENTORY_FALLBACK;
      currentItems = filterInventory(rawQ);
      activeIdx = currentItems.length ? 0 : -1;
      const head = `<div class="cs-res-listbox-head"><span>${liveSourceLabel}</span><strong>${currentItems.length} / ${src.length}건</strong></div>`;
      if (!currentItems.length) {
        listbox.innerHTML = `${head}<div class="cs-res-empty">"${(rawQ || "").replace(/</g, "&lt;")}"에 일치하는 리소스가 없습니다.</div>`;
      } else {
        listbox.innerHTML = head + currentItems.map((it, i) => {
          const onCanvas = Boolean(it.gnodeId);
          const badge = onCanvas ? `<span class="cs-badge tone-live">현재 캔버스</span>` : `<span class="cs-badge tone-${it.tone || "neutral"}">${it.status}</span>`;
          return `<button type="button" class="cs-res-opt${i === activeIdx ? " is-active" : ""}" role="option" aria-selected="${i === activeIdx}" data-res-opt-idx="${i}">
            <img src="${it.icon}" alt="" aria-hidden="true">
            <span style="display:grid;min-width:0">
              <span class="cs-res-opt-name">${it.name.replace(/</g, "&lt;")}</span>
              <span class="cs-res-opt-meta">${it.type.replace(/</g, "&lt;")} · ${it.sub.replace(/</g, "&lt;")}${it.rg ? ` / ${it.rg.replace(/</g, "&lt;")}` : ""}</span>
            </span>
            ${badge}
          </button>`;
        }).join("");
      }
      listbox.hidden = false;
      inp.setAttribute("aria-expanded", "true");
    }

    listbox.addEventListener("mousedown", (e) => {
      if (!(e.target instanceof Element)) return;
      const opt = e.target.closest("[data-res-opt-idx]");
      if (!opt) return;
      e.preventDefault();
      const idx = parseInt(opt.getAttribute("data-res-opt-idx") || "-1", 10);
      if (idx >= 0 && currentItems[idx]) selectInventoryItem(currentItems[idx]);
    });

    inp.addEventListener("focus", () => {
      renderListbox(inp.value || "");
      queryLiveInventory(inp.value || "");
    });
    inp.addEventListener("input", () => {
      const q = (inp.value || "").trim();
      renderListbox(q);
      // Also live-highlight matching nodes already on canvas
      if (!q) {
        nodes.forEach((n) => n.classList.remove("is-search-match", "is-search-dim"));
        edges.forEach((e) => e.classList.remove("is-search-dim"));
        if (countEl) countEl.hidden = true;
      } else {
        const ql = q.toLowerCase();
        const mIds = new Set();
        nodes.forEach((n) => {
          const hit = [n.getAttribute("data-gnode-name"), n.getAttribute("data-gnode-type"), n.getAttribute("data-gnode-status"), n.textContent].join(" ").toLowerCase().includes(ql);
          n.classList.toggle("is-search-match", hit);
          n.classList.toggle("is-search-dim", !hit);
          if (hit && n.getAttribute("data-gnode-id")) mIds.add(n.getAttribute("data-gnode-id"));
        });
        edges.forEach((e) => {
          e.classList.toggle("is-search-dim", !(mIds.has(e.getAttribute("data-edge-src") || "") || mIds.has(e.getAttribute("data-edge-dst") || "")));
        });
      }
      if (fetchTimer) window.clearTimeout(fetchTimer);
      fetchTimer = window.setTimeout(() => queryLiveInventory(q), 160);
    });
    inp.addEventListener("keydown", (e) => {
      if (e.key === "ArrowDown") {
        e.preventDefault();
        if (listbox.hidden) renderListbox(inp.value || "");
        if (currentItems.length) {
          activeIdx = (activeIdx + 1) % currentItems.length;
          listbox.querySelectorAll(".cs-res-opt").forEach((o, i) => {
            o.classList.toggle("is-active", i === activeIdx);
            o.setAttribute("aria-selected", String(i === activeIdx));
          });
          listbox.querySelector(".cs-res-opt.is-active")?.scrollIntoView({ block: "nearest" });
        }
      } else if (e.key === "ArrowUp") {
        e.preventDefault();
        if (currentItems.length) {
          activeIdx = (activeIdx - 1 + currentItems.length) % currentItems.length;
          listbox.querySelectorAll(".cs-res-opt").forEach((o, i) => {
            o.classList.toggle("is-active", i === activeIdx);
            o.setAttribute("aria-selected", String(i === activeIdx));
          });
          listbox.querySelector(".cs-res-opt.is-active")?.scrollIntoView({ block: "nearest" });
        }
      } else if (e.key === "Enter") {
        e.preventDefault();
        if (currentItems.length) selectInventoryItem(currentItems[Math.max(0, activeIdx)]);
      } else if (e.key === "Escape") {
        closeListbox();
      }
    });
    document.addEventListener("click", (e) => {
      if (e.target instanceof Element && !e.target.closest(".cs-res-combo")) closeListbox();
    });
    resetBtn?.addEventListener("click", () => {
      if (centerNode && origCenterSnapshot) {
        centerNode.setAttribute("data-gnode-name", origCenterSnapshot.name);
        centerNode.setAttribute("data-gnode-type", origCenterSnapshot.type);
        centerNode.setAttribute("data-gnode-status", origCenterSnapshot.status);
        centerNode.setAttribute("data-gnode-lineage", origCenterSnapshot.lineage);
        centerNode.setAttribute("data-gnode-note", origCenterSnapshot.note);
        const img = centerNode.querySelector("image");
        if (img) img.setAttribute("href", origCenterSnapshot.icon);
        const texts = centerNode.querySelectorAll("text");
        if (texts[0]) texts[0].textContent = origCenterSnapshot.t1;
        if (texts[1]) texts[1].textContent = origCenterSnapshot.t2;
        pane.querySelectorAll("g.graph-node").forEach((n) => n.classList.toggle("is-selected", n === centerNode));
      }
      inp.value = "";
      nodes.forEach((n) => n.classList.remove("is-search-match", "is-search-dim"));
      edges.forEach((e) => e.classList.remove("is-search-dim"));
      resetBtn.hidden = true;
      if (countEl) countEl.hidden = true;
    });
  }

  function initArchitectureResourceSearch() {
    const inp = document.getElementById("archResSearch");
    const listbox = document.getElementById("archResListbox");
    const countEl = document.getElementById("archResSearchCount");
    const pane = inp?.closest("[data-graph-view-pane='topo']");
    if (!inp || !listbox || !pane || inp.dataset.searchWired === "1") return;
    inp.dataset.searchWired = "1";

    const collectArchNodes = () => {
      const curNodes = Array.from(pane.querySelectorAll("g.graph-node[data-gnode-name]"));
      const curEdges = Array.from(pane.querySelectorAll("g.svg-edge-group"));
      const curItems = curNodes.map((n) => ({
        node: n,
        id: n.getAttribute("data-gnode-id") || "",
        name: n.getAttribute("data-gnode-name") || "",
        type: n.getAttribute("data-gnode-type") || "",
        status: n.getAttribute("data-gnode-status") || "",
        lineage: n.getAttribute("data-gnode-lineage") || "",
        icon: n.querySelector("image")?.getAttribute("href") || "/azure-icons/monitor.svg",
        tone: /만료|차단|이상/.test(n.getAttribute("data-gnode-status") || "") ? "sec" : /예측|주의|92%/.test(n.getAttribute("data-gnode-status") || "") ? "sre" : "live"
      }));
      return { nodes: curNodes, edges: curEdges, items: curItems };
    };
    let { nodes, edges, items } = collectArchNodes();
    let filtered = items;
    let activeIdx = -1;

    const close = () => { listbox.hidden = true; inp.setAttribute("aria-expanded", "false"); activeIdx = -1; };
    const selectItem = (it) => {
      if (!it) return;
      ({ nodes, edges, items } = collectArchNodes());
      inp.value = it.name;
      close();
      nodes.forEach((n) => {
        n.classList.remove("is-search-dim");
        n.classList.toggle("is-search-match", n === it.node);
        n.classList.toggle("is-selected", n === it.node);
      });
      edges.forEach((e) => {
        const conn = e.getAttribute("data-edge-src") === it.id || e.getAttribute("data-edge-dst") === it.id;
        e.classList.toggle("is-search-dim", !conn);
        e.classList.toggle("is-connected", conn);
      });
      if (countEl) { countEl.hidden = false; countEl.textContent = `포커스: ${it.name}`; }
    };
    const render = (rawQ) => {
      ({ nodes, edges, items } = collectArchNodes());
      const q = (rawQ || "").trim().toLowerCase();
      filtered = !q ? items : items.filter((it) => [it.name, it.type, it.status, it.lineage, it.node.textContent].join(" ").toLowerCase().includes(q));
      activeIdx = filtered.length ? 0 : -1;
      const head = `<div class="cs-res-listbox-head"><span>구성도 리소스 · 서브넷 전체</span><strong>${filtered.length} / ${items.length}건</strong></div>`;
      listbox.innerHTML = filtered.length ? head + filtered.map((it, i) => `
        <button type="button" class="cs-res-opt${i === activeIdx ? " is-active" : ""}" role="option" aria-selected="${i === activeIdx}" data-arch-opt="${i}">
          <img src="${it.icon}" alt="" aria-hidden="true">
          <span style="display:grid;min-width:0">
            <span class="cs-res-opt-name">${it.name.replace(/</g, "&lt;")}</span>
            <span class="cs-res-opt-meta">${it.type.replace(/</g, "&lt;")} · ${it.lineage.replace(/</g, "&lt;")}</span>
          </span>
          <span class="cs-badge tone-${it.tone}">${it.status.replace(/</g, "&lt;")}</span>
        </button>`).join("") : `${head}<div class="cs-res-empty">일치하는 구성도 리소스가 없습니다.</div>`;
      listbox.hidden = false;
      inp.setAttribute("aria-expanded", "true");
    };

    listbox.addEventListener("mousedown", (e) => {
      if (!(e.target instanceof Element)) return;
      const btn = e.target.closest("[data-arch-opt]");
      if (!btn) return;
      e.preventDefault();
      const idx = parseInt(btn.getAttribute("data-arch-opt") || "-1", 10);
      if (idx >= 0 && filtered[idx]) selectItem(filtered[idx]);
    });
    inp.addEventListener("focus", () => render(inp.value || ""));
    inp.addEventListener("input", () => {
      const q = (inp.value || "").trim().toLowerCase();
      render(q);
      if (!q) {
        nodes.forEach((n) => n.classList.remove("is-search-match", "is-search-dim"));
        edges.forEach((e) => e.classList.remove("is-search-dim"));
        if (countEl) countEl.hidden = true;
      } else {
        const hitIds = new Set(filtered.map((f) => f.id));
        nodes.forEach((n) => {
          const hit = hitIds.has(n.getAttribute("data-gnode-id") || "");
          n.classList.toggle("is-search-match", hit);
          n.classList.toggle("is-search-dim", !hit);
        });
        edges.forEach((e) => e.classList.toggle("is-search-dim", !(hitIds.has(e.getAttribute("data-edge-src") || "") || hitIds.has(e.getAttribute("data-edge-dst") || ""))));
      }
    });
    inp.addEventListener("keydown", (e) => {
      if (e.key === "ArrowDown" && filtered.length) {
        e.preventDefault();
        activeIdx = (activeIdx + 1) % filtered.length;
        listbox.querySelectorAll(".cs-res-opt").forEach((o, i) => o.classList.toggle("is-active", i === activeIdx));
      } else if (e.key === "ArrowUp" && filtered.length) {
        e.preventDefault();
        activeIdx = (activeIdx - 1 + filtered.length) % filtered.length;
        listbox.querySelectorAll(".cs-res-opt").forEach((o, i) => o.classList.toggle("is-active", i === activeIdx));
      } else if (e.key === "Enter" && filtered.length) {
        e.preventDefault();
        selectItem(filtered[Math.max(0, activeIdx)]);
      } else if (e.key === "Escape") {
        close();
      }
    });
    document.addEventListener("click", (e) => {
      if (e.target instanceof Element && !e.target.closest("#archResSearch, #archResListbox")) close();
    });
  }

  /* ==========================================================================
     End-to-End Forensic Data Lineage Workbench (Palantir Foundry+ Grade)
     5-Stage Source -> Snapshot -> FDAI Pipeline -> Ontology Instance -> Audit/Events
     ========================================================================== */
  function initForensicDataLineage() {
    const searchInp = document.getElementById("linResSearch");
    const typeSel = document.getElementById("linTypeFilter");
    const statusSel = document.getElementById("linStatusFilter");
    const listEl = document.getElementById("linInstanceList");
    const svg = document.getElementById("linStageSvg");
    const inspBody = document.getElementById("linInspBody");
    if (!searchInp || !listEl || !svg || !inspBody || searchInp.dataset.linWired === "1") return;
    searchInp.dataset.linWired = "1";

    const esc = (v) => String(v ?? "").replace(/[&<>"']/g, (m) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", "\"": "&quot;", "'": "&#39;" }[m]));

    const LINEAGE_INSTANCES = [
      {
        id: "prod-aks-02", name: "prod-aks-02", typeKey: "kubernetes-cluster", typeLabel: "Resource / kubernetes-cluster",
        sub: "prod-core-kr", rg: "rg-orders-prod", state: "stopped", rev: "rev #19", tone: "sec", statusBucket: "alert", hasMissing: true,
        icon: "/azure-icons/kubernetes-services.svg",
        propsKeywords: "powerState operational_state availability managedClusters/stop cpu_utilization",
        summary: "14:02:11 Activity Log의 managedClusters/stop 호출과 14:02:19 Resource Graph powerState=Stopped를 Huginn·Heimdall이 교차 검증하여 rev #19(stopped)로 갱신했습니다.",
        sources: [
          { id: "src-arg", title: "Azure Resource Graph", sub: "클라우드 인벤토리", icon: "/azure-icons/subscriptions.svg", snap: "powerState=Stopped", snapSub: "14:02:19 · g42", fresh: "fresh", owner: "Huginn", edge: "수집 8s" },
          { id: "src-act", title: "Azure Activity Log", sub: "제어 평면 감사", icon: "/azure-icons/monitor.svg", snap: "managedClusters/stop", snapSub: "14:02:11 · a904", fresh: "fresh", owner: "Huginn", edge: "원천 발생" },
          { id: "src-k8s", title: "Kubernetes API", sub: "AKS Observer", icon: "/azure-icons/kubernetes-services.svg", snap: "노드 18/18 미응답", snapSub: "14:02:22 · s19", fresh: "warn", owner: "Heimdall", edge: "교차 확인" },
          { id: "src-law", title: "Log Analytics", sub: "컨테이너 로그", icon: "/azure-icons/monitor.svg", snap: "로그 윈도우 미수집", snapSub: "Unavailable (0 대체 금지)", fresh: "missing", owner: "Heimdall", edge: "결손 분리", missing: true }
        ],
        pipes: [
          { id: "p-huginn", title: "Huginn 정규화", sub: "ARM ID · UID 결합 (#h412)", icon: "/agent-icons/huginn.svg", owner: "Huginn", fresh: "fresh", ts: "14:02:21" },
          { id: "p-heimdall", title: "Heimdall 자격 검증", sub: "Stop 교차 일치 · 결손 분리", icon: "/agent-icons/heimdall.svg", owner: "Heimdall", fresh: "warn", ts: "14:02:24" },
          { id: "p-muninn", title: "Muninn 온톨로지 갱신", sub: "Resource@1.0 rev #18→#19", icon: "/agent-icons/muninn.svg", owner: "Muninn", fresh: "fresh", ts: "14:02:25" }
        ],
        downstream: [
          { id: "d-rule", title: "AKS 클러스터 중지 감지", sub: "Rule · 감시 전용 · 발동", icon: "/agent-icons/mimir.svg", owner: "Mimir", tone: "sec", ts: "14:02:26" },
          { id: "d-alert", title: "Teams · Pager 핵심 알림", sub: "운영자 확인 완료 (2분)", icon: "/agent-icons/forseti.svg", owner: "Forseti", tone: "sre", ts: "14:02:27" },
          { id: "d-saga", title: "Saga 감사 원장 #86712", sub: "sha256:9f4a…c10e 봉인", icon: "/agent-icons/saga.svg", owner: "Saga", tone: "live", ts: "14:02:28" }
        ],
        diffs: [
          { raw: 'properties.powerState.code = "Stopped"', canon: 'recorded_state.operational = "stopped"', rule: "normalize_arm_aks_power_state@1.4" },
          { raw: 'k8s.apiserver.ready_nodes = 0 / 18', canon: 'recorded_state.availability = "unavailable"', rule: "qualify_k8s_cross_check@1.2" },
          { raw: 'log_analytics.window = null (timeout)', canon: 'evidence_gaps = ["log_window_unavailable"]', rule: "preserve_missing_no_zero@1.0" }
        ],
        code: `// Huginn -> Heimdall -> Muninn 정제 변환 규칙 (Pure-Rust)
fn project_aks_state(arg: &ArmSnapshot, act: &ActivityEvent) -> RecordedState {
  let op = match arg.power_state_code.as_str() {
    "Stopped" | "Deallocated" => OperationalState::Stopped,
    _ => OperationalState::Running,
  };
  RecordedState { operational: op, revision: 19, source_event: act.operation_id }
}`,
        history: [
          { ts: "14:02:11", stage: "① 원천 발생", actor: "Azure Activity Log", desc: "Microsoft.ContainerService/managedClusters/stop/action (호출 주체: ops-maint-sp)" },
          { ts: "14:02:19", stage: "② 원천 수집", actor: "Resource Graph (Huginn)", desc: "ARM 인벤토리 스냅샷 g42에서 powerState.code=\"Stopped\" 포착 (수집 지연 8초)" },
          { ts: "14:02:21", stage: "③ 정규화", actor: "Huginn (#h412)", desc: "ARM Resource ID와 AKS 클러스터 UID 결합 → Resource@1.0.0 표준 스키마 변환" },
          { ts: "14:02:24", stage: "③ 교차 검증", actor: "Heimdall (#e09)", desc: "K8s API 미응답과 ARM Stopped 일치 검증 · Log Analytics 미수집 공백은 0 대체 없이 보존" },
          { ts: "14:02:25", stage: "④ 온톨로지 갱신", actor: "Muninn", desc: "prod-aks-02 인스턴스 rev #18(running) → rev #19(stopped) 원자적 커밋 완료" }
        ],
        events: [
          { ts: "14:02:11", kind: "Activity Log", tone: "sec", title: "managedClusters/stop 실행", meta: "caller=ops-maint-sp · sub=prod-core-kr · status=Succeeded" },
          { ts: "14:02:26", kind: "규칙 탐지", tone: "sec", title: "AKS 클러스터 중지 감지 발동", meta: "rule.aks.cluster_stopped · 조치 권한: 감시 전용" },
          { ts: "14:02:27", kind: "핵심 알림", tone: "sre", title: "Teams · Pager 운영자 에스컬레이션", meta: "2분 내 확인 완료 · 영향 서비스 orders-api/billing-api" }
        ],
        audits: [
          { id: "#86712", ts: "14:02:28", hash: "sha256:9f4a…c10e", title: "온톨로지 상태 전이 봉인 (running → stopped)", detail: "원천 3건 일치 + 미수집 1건 명시 · 조회 전용(변경 실행 없음)" },
          { id: "#86641", ts: "19:36:14", hash: "sha256:3b18…77d2", title: "이전 정상 상태 rev #18 스냅샷 기록", detail: "CPU 포화 예측 +5m · HIL-8841 승인 대기 연계" }
        ]
      },
      {
        id: "nsg-prod-edge", name: "nsg-prod-edge", typeKey: "network-security-group", typeLabel: "Resource / network-security-group",
        sub: "sec-shared-hub", rg: "rg-hub-network", state: "포트 변경 감지", rev: "rev #42", tone: "sec", statusBucket: "alert", hasMissing: false,
        icon: "/azure-icons/network-security-group.svg",
        propsKeywords: "nsg securityRules inboundRules port 22 ssh open_port_drift firewall",
        summary: "18:44:05 Activity Log에서 TCP 22 인바운드 규칙 추가가 포착되어 Huginn·Heimdall·Mimir 정제를 거쳐 방화벽 개방 포트 변경 감지 알림과 감사 원장 #86694에 기록되었습니다.",
        sources: [
          { id: "src-arg", title: "Azure Resource Graph", sub: "NSG 규칙 구성", icon: "/azure-icons/network-security-group.svg", snap: "securityRules[14]: Allow-SSH", snapSub: "18:44:12 · g51", fresh: "fresh", owner: "Huginn", edge: "규칙 수집" },
          { id: "src-act", title: "Azure Activity Log", sub: "NSG 변경 이벤트", icon: "/azure-icons/monitor.svg", snap: "securityRules/write (22)", snapSub: "18:44:05 · a918", fresh: "fresh", owner: "Huginn", edge: "변경 포착" },
          { id: "src-cat", title: "운영 규칙 카탈로그", sub: "MCSB-NS-01 기준선", icon: "/agent-icons/mimir.svg", snap: "DenyPublicSSH@v7", snapSub: "버전 고정", fresh: "fresh", owner: "Mimir", edge: "기준 대조" }
        ],
        pipes: [
          { id: "p-huginn", title: "Huginn 정규화", sub: "NSG 5-Tuple 규칙 파싱", icon: "/agent-icons/huginn.svg", owner: "Huginn", fresh: "fresh", ts: "18:44:14" },
          { id: "p-heimdall", title: "Heimdall 기준선 대조", sub: "기준선 외 포트 22 드리프트", icon: "/agent-icons/heimdall.svg", owner: "Heimdall", fresh: "warn", ts: "18:44:16" },
          { id: "p-muninn", title: "Muninn 온톨로지 갱신", sub: "Resource@1.0 rev #41→#42", icon: "/agent-icons/muninn.svg", owner: "Muninn", fresh: "fresh", ts: "18:44:17" }
        ],
        downstream: [
          { id: "d-rule", title: "방화벽 개방 포트 변경 감지", sub: "Rule · 감시 전용 · 보안", icon: "/agent-icons/mimir.svg", owner: "Mimir", tone: "sec", ts: "18:44:18" },
          { id: "d-alert", title: "Slack 보안 담당자 알림", sub: "변경 이력 첨부 전송됨", icon: "/agent-icons/forseti.svg", owner: "Forseti", tone: "sre", ts: "18:44:19" },
          { id: "d-saga", title: "Saga 감사 원장 #86694", sub: "sha256:7d12…e409 봉인", icon: "/agent-icons/saga.svg", owner: "Saga", tone: "live", ts: "18:44:20" }
        ],
        diffs: [
          { raw: 'securityRules[14].destinationPortRange = "22"', canon: 'exposure.public_mgmt_ports = [22]', rule: "normalize_nsg_inbound_rules@1.3" },
          { raw: 'sourceAddressPrefix = "*" (Any)', canon: 'recorded_state.configuration = "drifted"', rule: "check_mcsb_ns_01@2.1" }
        ],
        code: `// Huginn NSG 규칙 정규화 + MCSB-NS-01 드리프트 판정
fn evaluate_nsg_rule(rule: &NsgRule) -> ConfigDrift {
  if rule.access == "Allow" && rule.src == "*" && matches!(rule.dst_port, 22 | 3389) {
    return ConfigDrift::PublicManagementPortExposed;
  }
  ConfigDrift::Compliant
}`,
        history: [
          { ts: "18:44:05", stage: "① 원천 발생", actor: "Azure Activity Log", desc: "networkSecurityGroups/securityRules/write (TCP 22 Allow 규칙 추가)" },
          { ts: "18:44:12", stage: "② 원천 수집", actor: "Resource Graph", desc: "nsg-prod-edge 전체 15개 보안 규칙 스냅샷 g51 수집" },
          { ts: "18:44:14", stage: "③ 정규화", actor: "Huginn", desc: "NSG 5-Tuple 및 연결 서브넷(snet-hub-edge) 관계 매핑" },
          { ts: "18:44:17", stage: "④ 온톨로지 갱신", actor: "Muninn", desc: "nsg-prod-edge rev #42 반영 (configuration: drifted)" }
        ],
        events: [
          { ts: "18:44:05", kind: "Activity Log", tone: "sec", title: "Allow-Temp-SSH (TCP 22) 규칙 생성", meta: "actor=net-temp-admin · rg=rg-hub-network" },
          { ts: "18:44:18", kind: "규칙 탐지", tone: "sec", title: "방화벽 개방 포트 변경 감지 발동", meta: "rule.nsg.open_port_drift · MCSB-NS-01 위반" },
          { ts: "18:44:19", kind: "핵심 알림", tone: "sre", title: "Slack #sec-ops 핵심 알림 전송", meta: "담당자 확인 중 · 회수 초안 준비됨" }
        ],
        audits: [
          { id: "#86694", ts: "18:44:20", hash: "sha256:7d12…e409", title: "NSG 기준선 이탈 탐지 · 알림 감사 봉인", detail: "Activity Log a918 + ARM 스냅샷 g51 연결" },
          { id: "#86510", ts: "09:00:02", hash: "sha256:1c88…04ab", title: "일일 기준선 일치 확인 (rev #41)", detail: "개방 관리 포트 0건 정상 검증" }
        ]
      },
      {
        id: "nsg-aks-nodes", name: "nsg-aks-nodes", typeKey: "network-security-group", typeLabel: "Resource / network-security-group",
        sub: "prod-core-kr", rg: "rg-orders-prod", state: "정상 · DenyPublic", rev: "rev #17", tone: "live", statusBucket: "healthy", hasMissing: false,
        icon: "/azure-icons/network-security-group.svg",
        propsKeywords: "nsg aks subnet DenyPublic inboundRules",
        summary: "AKS 노드 풀 서브넷에 바인딩된 NSG로 공용 인바운드 0건·기준선 일치 상태가 rev #17로 검증 유지 중입니다."
      },
      {
        id: "nsg-ingress", name: "nsg-ingress", typeKey: "network-security-group", typeLabel: "Resource / network-security-group",
        sub: "prod-core-kr", rg: "rg-edge-kr", state: "정상 · 443 Only", rev: "rev #12", tone: "live", statusBucket: "healthy", hasMissing: false,
        icon: "/azure-icons/network-security-group.svg",
        propsKeywords: "nsg ingress 443 https waf",
        summary: "App Gateway 진입 서브넷 전용 NSG로 443/HTTPS 외 모든 인바운드 차단 기준선을 유지하고 있습니다."
      },
      {
        id: "nsg-pe-data", name: "nsg-pe-data", typeKey: "network-security-group", typeLabel: "Resource / network-security-group",
        sub: "prod-data-platform", rg: "rg-catalog-data", state: "정상 · Private Link", rev: "rev #9", tone: "live", statusBucket: "healthy", hasMissing: false,
        icon: "/azure-icons/network-security-group.svg",
        propsKeywords: "nsg private endpoint data subnet",
        summary: "데이터 플랫폼 Private Endpoint 전용 NSG로 내부 VNet 대역(10.24.0.0/16)만 허용합니다."
      },
      {
        id: "pg-orders-kr", name: "pg-orders-kr", typeKey: "postgresql-flexible", typeLabel: "Resource / postgresql-flexible",
        sub: "prod-core-kr", rg: "rg-orders-prod", state: "연결 풀 92% 주의", rev: "rev #31", tone: "sre", statusBucket: "alert", hasMissing: false,
        icon: "/azure-icons/postgresql.svg",
        propsKeywords: "postgresql pool_pct active_connections hil-8841",
        summary: "Azure Monitor 메트릭(active_connections=138/150)과 Resource Graph 구성을 결합해 연결 풀 포화(92%) 상태를 rev #31로 갱신하고 승인 요청 HIL-8841을 연결했습니다."
      },
      {
        id: "kv-prod-kr", name: "kv-prod-kr", typeKey: "key-vault", typeLabel: "Resource / key-vault",
        sub: "sec-shared-hub", rg: "rg-sec-vault", state: "임시 예외 2건 만료", rev: "rev #26", tone: "sec", statusBucket: "alert", hasMissing: false,
        icon: "/azure-icons/key-vault.svg",
        propsKeywords: "key vault firewall ipRules expiry secret",
        summary: "Key Vault 방화벽 임시 IP 예외 2건의 만료 시각 초과를 정제·탐지해 보안 알림과 회수 승인 요청(HIL-8839)으로 연결했습니다."
      },
      {
        id: "kr-central-redis", name: "kr-central-redis", typeKey: "cache-redis", typeLabel: "Resource / cache-redis",
        sub: "prod-core-kr", rg: "rg-orders-prod", state: "자동 회복 · 정상", rev: "rev #14", tone: "live", statusBucket: "healthy", hasMissing: false,
        icon: "/azure-icons/cache-redis.svg",
        propsKeywords: "redis latency hit_rate auto_recovery",
        summary: "일시적 응답 지연(142ms) 후 자동 회복이 독립 관측으로 검증되어 정상 상태로 갱신되었습니다."
      },
      {
        id: "azfw-hub-kr", name: "azfw-hub-kr", typeKey: "firewall", typeLabel: "Resource / firewall",
        sub: "sec-shared-hub", rg: "rg-hub-network", state: "정상 · IDPS 활성", rev: "rev #22", tone: "live", statusBucket: "healthy", hasMissing: false,
        icon: "/azure-icons/firewall.svg",
        propsKeywords: "firewall idps egress peering hub",
        summary: "중앙 허브 방화벽의 IDPS 정책 48개 및 Egress 로그 수집 파이프라인이 정상 동기화 중입니다."
      },
      {
        id: "aks-batch-pool-03", name: "aks-batch-pool-03", typeKey: "kubernetes-cluster", typeLabel: "Resource / kubernetes-cluster",
        sub: "prod-data-platform", rg: "rg-ml-batch", state: "저활용 14% · 권고", rev: "rev #11", tone: "sre", statusBucket: "alert", hasMissing: false,
        icon: "/azure-icons/kubernetes-services.svg",
        propsKeywords: "aks batch idle finops cpu",
        summary: "14일 평균 CPU 사용률 14% 측정 근거로 유휴 축소 권고 후보로 분류되었습니다."
      },
      {
        id: "pg-analytics-dev-02", name: "pg-analytics-dev-02", typeKey: "postgresql-flexible", typeLabel: "Resource / postgresql-flexible",
        sub: "prod-data-platform", rg: "rg-analytics-dev", state: "정상 · 과프로비저닝", rev: "rev #8", tone: "live", statusBucket: "healthy", hasMissing: false,
        icon: "/azure-icons/postgresql.svg",
        propsKeywords: "postgresql sku finops",
        summary: "E8ds_v4 대비 평균 사용률 18%로 관측되어 우측 사이징 후보로 연결되었습니다."
      },
      {
        id: "kv-sec-shared", name: "kv-sec-shared", typeKey: "key-vault", typeLabel: "Resource / key-vault",
        sub: "sec-shared-hub", rg: "rg-sec-vault", state: "정상 · RBAC 전용", rev: "rev #15", tone: "live", statusBucket: "healthy", hasMissing: false,
        icon: "/azure-icons/key-vault.svg",
        propsKeywords: "key vault rbac hsm cert",
        summary: "중앙 인증서·HSM 키 관리 Key Vault. 공용 접근 차단 및 RBAC 전용 경계 유지 중."
      },
      {
        id: "cosmos-catalog-kr", name: "cosmos-catalog-kr", typeKey: "data-storage", typeLabel: "Resource / cosmos-db",
        sub: "prod-data-platform", rg: "rg-catalog-data", state: "정상 · RU 42%", rev: "rev #19", tone: "live", statusBucket: "healthy", hasMissing: false,
        icon: "/azure-icons/cosmos-db.svg",
        propsKeywords: "cosmos db ru partition catalog",
        summary: "상품 카탈로그 Cosmos DB의 RU 사용률 및 다중 리전 복제 지연이 정상 범위로 수집되고 있습니다."
      },
      {
        id: "st-orders-archive", name: "st-orders-archive", typeKey: "data-storage", typeLabel: "Resource / storage-account",
        sub: "prod-data-platform", rg: "rg-audit-archive", state: "비용 원천 미수집", rev: "rev #7", tone: "neutral", statusBucket: "missing", hasMissing: true,
        icon: "/azure-icons/storage-account.svg",
        propsKeywords: "storage worm archive focus cost missing",
        summary: "불변 WORM 스토리지 구성은 정상이나 FOCUS 원가 내보내기가 미연결되어 비용 속성은 0 대체 없이 미수집으로 분리되었습니다."
      }
    ];

    function buildDefaultProfile(inst) {
      if (inst.sources && inst.pipes && inst.downstream) return inst;
      const isAlert = inst.tone === "sec" || inst.tone === "sre";
      const isMiss = Boolean(inst.hasMissing);
      return Object.assign({}, inst, {
        sources: [
          { id: "src-arg", title: "Azure Resource Graph", sub: "구성 인벤토리", icon: inst.icon, snap: `${inst.name} 구성 스냅샷`, snapSub: `19:40:12 · ${inst.rev}`, fresh: "fresh", owner: "Huginn", edge: "인벤토리 수집" },
          { id: "src-mon", title: "Azure Monitor", sub: "상태 · 메트릭", icon: "/azure-icons/monitor.svg", snap: inst.state, snapSub: "19:40:30 · 지연 18s", fresh: isAlert ? "warn" : "fresh", owner: "Heimdall", edge: "관측 수집" },
          isMiss
            ? { id: "src-cost", title: "FOCUS Cost Export", sub: "원가 귀속 (미연결)", icon: "/azure-icons/storage-account.svg", snap: "원가 데이터 미수집", snapSub: "Unavailable (0 대체 금지)", fresh: "missing", owner: "Njord", edge: "결손 분리", missing: true }
            : { id: "src-act", title: "Azure Activity Log", sub: "변경 이력 스트림", icon: "/azure-icons/monitor.svg", snap: "최근 변경 검증됨", snapSub: "19:38:04 · 정상", fresh: "fresh", owner: "Huginn", edge: "변경 추적" }
        ],
        pipes: [
          { id: "p-huginn", title: "Huginn 정규화", sub: "ARM ID · 속성 스키마 변환", icon: "/agent-icons/huginn.svg", owner: "Huginn", fresh: "fresh", ts: "19:40:32" },
          { id: "p-heimdall", title: "Heimdall 신선도 검증", sub: isMiss ? "결손 분리 · 가용 증적 통과" : "신선도 18s · 완전성 통과", icon: "/agent-icons/heimdall.svg", owner: "Heimdall", fresh: isMiss || isAlert ? "warn" : "fresh", ts: "19:40:34" },
          { id: "p-muninn", title: "Muninn 온톨로지 갱신", sub: `${inst.typeLabel.split("/")[0].trim()}@1.0 ${inst.rev}`, icon: "/agent-icons/muninn.svg", owner: "Muninn", fresh: "fresh", ts: "19:40:35" }
        ],
        downstream: [
          { id: "d-rule", title: isAlert ? "관련 운영 규칙 발동" : "기준선 정상 검증", sub: isAlert ? "감시/승인 정책 대조" : "위반 0건 유지", icon: "/agent-icons/mimir.svg", owner: "Mimir", tone: inst.tone, ts: "19:40:36" },
          { id: "d-saga", title: `Saga 감사 원장 (${inst.rev})`, sub: "sha256 해시 체인 봉인", icon: "/agent-icons/saga.svg", owner: "Saga", tone: "live", ts: "19:40:37" }
        ],
        diffs: [
          { raw: `arm.id = "/subscriptions/${inst.sub}/.../providers/${inst.typeKey}/${inst.name}"`, canon: `ontology.resource_id = "${inst.id}"`, rule: "canonical_arm_identity@1.0" },
          { raw: `observed.status = "${inst.state}"`, canon: `recorded_state.summary = "${inst.state}"`, rule: "project_recorded_state@1.2" }
        ],
        code: `// ${inst.name} (${inst.typeLabel}) 정제 투영 파이프라인
fn project_instance(raw: &ArmSnapshot) -> OntologyInstance {
  OntologyInstance::from_arm(raw)
    .with_revision("${inst.rev}")
    .preserve_missing_without_zero()
}`,
        history: [
          { ts: "19:40:12", stage: "② 원천 수집", actor: "Resource Graph", desc: `${inst.name} 최신 구성 스냅샷 수집 (${inst.sub}/${inst.rg})` },
          { ts: "19:40:32", stage: "③ 정규화", actor: "Huginn", desc: `${inst.typeLabel} 표준 속성 스키마 정규화 완료` },
          { ts: "19:40:35", stage: "④ 온톨로지 갱신", actor: "Muninn", desc: `${inst.rev} 커밋 (${inst.state})` }
        ],
        events: [
          { ts: "19:40:30", kind: "관측 수집", tone: inst.tone, title: `${inst.name} 상태 갱신 (${inst.state})`, meta: `${inst.sub} · ${inst.rg}` },
          { ts: "19:40:36", kind: "규칙 평가", tone: isAlert ? "sre" : "live", title: isAlert ? "주의/보안 규칙 매칭 · 핵심 알림 연계" : "기준선 정책 위반 0건 확인", meta: "조회 전용 · 안전 경계 준수" }
        ],
        audits: [
          { id: "#86680", ts: "19:40:37", hash: "sha256:5e21…9a4c", title: `${inst.name} ${inst.rev} 계통 스냅샷 봉인`, detail: `출처: Resource Graph + Azure Monitor · 정책 위반 0건` }
        ]
      });
    }

    function buildFleetInventory(targetTotal) {
      const fleet = LINEAGE_INSTANCES.map((it) => Object.assign({}, it));
      const blueprints = [
        { typeKey: "kubernetes-cluster", typeLabel: "Resource / kubernetes-cluster", prefix: "aks-prod-kr", target: 24, icon: "/azure-icons/kubernetes-services.svg", subs: ["prod-core-kr", "prod-data-platform"], rgs: ["rg-orders-prod", "rg-ml-batch"], kw: "aks kubernetes cluster node pod cpu" },
        { typeKey: "network-security-group", typeLabel: "Resource / network-security-group", prefix: "nsg-prod-kr", target: 318, icon: "/azure-icons/network-security-group.svg", subs: ["prod-core-kr", "sec-shared-hub", "prod-data-platform"], rgs: ["rg-network-kr", "rg-hub-network", "rg-edge-kr"], kw: "nsg security group firewall inboundRules subnet" },
        { typeKey: "postgresql-flexible", typeLabel: "Resource / postgresql-flexible", prefix: "pg-svc-kr", target: 86, icon: "/azure-icons/postgresql.svg", subs: ["prod-core-kr", "prod-data-platform"], rgs: ["rg-orders-prod", "rg-analytics-dev"], kw: "postgresql database pool_pct sql" },
        { typeKey: "key-vault", typeLabel: "Resource / key-vault", prefix: "kv-svc-kr", target: 142, icon: "/azure-icons/key-vault.svg", subs: ["sec-shared-hub", "prod-core-kr"], rgs: ["rg-sec-vault", "rg-platform-shared"], kw: "key vault secret cert rbac" },
        { typeKey: "cache-redis", typeLabel: "Resource / cache-redis", prefix: "redis-svc-kr", target: 94, icon: "/azure-icons/cache-redis.svg", subs: ["prod-core-kr", "prod-data-platform"], rgs: ["rg-orders-prod", "rg-catalog-data"], kw: "redis cache latency hit_rate" },
        { typeKey: "firewall", typeLabel: "Resource / firewall", prefix: "azfw-edge-kr", target: 28, icon: "/azure-icons/firewall.svg", subs: ["sec-shared-hub"], rgs: ["rg-hub-network"], kw: "firewall idps egress peering" },
        { typeKey: "data-storage", typeLabel: "Resource / storage-cosmos-data", prefix: "st-data-kr", target: targetTotal - (24 + 318 + 86 + 142 + 94 + 28), icon: "/azure-icons/storage-account.svg", subs: ["prod-data-platform", "prod-core-kr", "sec-shared-hub"], rgs: ["rg-audit-archive", "rg-catalog-data", "rg-ml-batch"], kw: "storage cosmos disk blob worm focus" }
      ];
      const counts = {};
      fleet.forEach((it) => { counts[it.typeKey] = (counts[it.typeKey] || 0) + 1; });
      blueprints.forEach((bp) => {
        const have = counts[bp.typeKey] || 0;
        const need = Math.max(0, bp.target - have);
        for (let i = 1; i <= need; i++) {
          const num = String(i).padStart(4, "0");
          const isMissing = (i % 157 === 0);
          const isWarn = !isMissing && (i % 73 === 0);
          const sub = bp.subs[i % bp.subs.length];
          const rg = bp.rgs[i % bp.rgs.length];
          fleet.push({
            id: `${bp.prefix}-${num}`,
            name: `${bp.prefix}-${num}`,
            typeKey: bp.typeKey,
            typeLabel: bp.typeLabel,
            sub,
            rg,
            state: isMissing ? "원천 미수집" : isWarn ? "주의 · 지연 감지" : "정상 관측",
            rev: `rev #${(i % 24) + 3}`,
            tone: isMissing ? "neutral" : isWarn ? "sre" : "live",
            statusBucket: isMissing ? "missing" : isWarn ? "alert" : "healthy",
            hasMissing: isMissing,
            icon: bp.icon,
            propsKeywords: bp.kw,
            summary: `${sub}/${rg} 소속 ${bp.typeLabel} 온톨로지 인스턴스입니다. Resource Graph와 Azure Monitor 원천이 Huginn·Heimdall 파이프라인으로 정제되었습니다.`
          });
        }
      });
      // Pre-compute flat search string once for <2ms filtering across 2,213+ resources
      fleet.forEach((it) => {
        it._hay = [it.name, it.id, it.typeKey, it.typeLabel, it.sub, it.rg, it.state, it.propsKeywords || ""].join(" ").toLowerCase();
      });
      return fleet;
    }

    let activeId = "__all__";
    let activeTab = "transform";
    let activeScope = "all";
    let colorMode = "default";
    let showAncestors = true;
    let showDescendants = true;
    let selectedStageNode = null;
    let sampleInstancesCache = null;
    let liveInstancesCache = [];
    let liveInstancesLoaded = false;
    let allInstances = isShellLiveMode() ? [] : (sampleInstancesCache = buildFleetInventory(2213));
    let virtualRows = [];
    const ROW_H = 44;
    const OVERSCAN = 8;

    function mapLiveTypeKey(rawType) {
      const s = String(rawType || "").toLowerCase();
      if (s.includes("kubernetes") || s.includes("aks")) return "kubernetes-cluster";
      if (s.includes("network-security") || s.includes("nsg")) return "network-security-group";
      if (s.includes("postgres") || s.includes("sql")) return "postgresql-flexible";
      if (s.includes("key-vault") || s.includes("vault")) return "key-vault";
      if (s.includes("redis") || s.includes("cache")) return "cache-redis";
      if (s.includes("firewall")) return "firewall";
      return "data-storage";
    }

    function iconForLineageType(tk) {
      if (tk === "kubernetes-cluster") return "/azure-icons/kubernetes-services.svg";
      if (tk === "network-security-group") return "/azure-icons/network-security-group.svg";
      if (tk === "postgresql-flexible") return "/azure-icons/postgresql.svg";
      if (tk === "key-vault") return "/azure-icons/key-vault.svg";
      if (tk === "cache-redis") return "/azure-icons/cache-redis.svg";
      if (tk === "firewall") return "/azure-icons/firewall.svg";
      return "/azure-icons/storage-account.svg";
    }

    async function loadLiveLineageInstances() {
      if (!isShellLiveMode() || IS_STATIC_MOCK) return;
      try {
        const resp = await fetch("/api/v4/governance/ontology/instances?limit=250", { headers: { Accept: "application/json" } });
        if (!resp.ok) { liveInstancesLoaded = true; allInstances = []; renderAll(); return; }
        const data = await resp.json().catch(() => null);
        const rows = Array.isArray(data?.items) ? data.items : Array.isArray(data?.instances) ? data.instances : [];
        liveInstancesCache = rows.map((r, idx) => {
          const id = String(r.id || r.resource_id || r.subject_ref || `live-${idx}`);
          const name = String(r.name || r.display_name || id.split("/").pop() || id);
          const rawType = String(r.resource_type || r.object_type || "Resource");
          const tk = mapLiveTypeKey(rawType);
          const sub = String(r.subscription || r.subscription_id || "미측정");
          const rg = String(r.resource_group || "미측정");
          const st = String(r.operational_state || r.status || r.availability || "관측됨");
          const isMiss = /미수집|unknown|unmeasured|unavailable/i.test(st);
          const isAlert = /stopped|degraded|failed|critical|warning|위반|장애/i.test(st);
          const inst = {
            id,
            name,
            typeKey: tk,
            typeLabel: `Resource / ${rawType}`,
            sub,
            rg,
            state: st,
            rev: r.revision ? `rev #${r.revision}` : "실측 원장",
            tone: isMiss ? "neutral" : isAlert ? "sre" : "live",
            statusBucket: isMiss ? "missing" : isAlert ? "alert" : "healthy",
            hasMissing: isMiss,
            icon: iconForLineageType(tk),
            propsKeywords: `${rawType} ${sub} ${rg} ${st}`,
            summary: r.summary || `${name} (${rawType}) 실측 온톨로지 인스턴스입니다.`,
            sources: [
              { id: "src-pg", title: "PostgreSQL 실측 원장", sub: "ontology_resource", icon: iconForLineageType(tk), snap: st, snapSub: String(r.updated_at || "실측"), fresh: isMiss ? "missing" : "fresh", owner: "Huginn", edge: "실측 조회", missing: isMiss }
            ],
            pipes: [
              { id: "p-huginn", title: "Huginn 수집", sub: rawType, icon: "/agent-icons/huginn.svg", owner: "Huginn", fresh: "fresh", ts: "실측" },
              { id: "p-muninn", title: "Muninn 온톨로지", sub: id, icon: "/agent-icons/muninn.svg", owner: "Muninn", fresh: isMiss ? "warn" : "fresh", ts: "실측" }
            ],
            downstream: [
              { id: "d-saga", title: "Saga 감사 원장", sub: "실측 계통 추적", icon: "/agent-icons/saga.svg", owner: "Saga", tone: "live", ts: "실측" }
            ],
            diffs: [
              { raw: `resource_id = "${id}"`, canon: `object_type = "${rawType}" · state = "${st}"`, rule: "live_ontology_projection" }
            ],
            code: `// Live PostgreSQL 실측 인스턴스 (${id})\n// resource_type: ${rawType}\n// operational_state: ${st}`,
            history: [
              { ts: String(r.updated_at || "실측"), stage: "실측 원장", actor: "PostgreSQL", desc: `${name} (${st}) 관측 기록` }
            ],
            events: [],
            audits: []
          };
          inst._hay = [inst.name, inst.id, inst.typeKey, inst.typeLabel, inst.sub, inst.rg, inst.state, inst.propsKeywords].join(" ").toLowerCase();
          return inst;
        });
        liveInstancesLoaded = true;
        if (isShellLiveMode()) {
          allInstances = liveInstancesCache;
          renderAll();
        }
      } catch (_e) {
        liveInstancesLoaded = true;
        if (isShellLiveMode()) { allInstances = []; renderAll(); }
      }
    }

    try {
      const sp = new URLSearchParams(location.search);
      const tParam = sp.get("lineage_target");
      if (tParam && (tParam === "__all__" || allInstances.some((x) => x.id === tParam))) activeId = tParam;
    } catch (_e) { if (window.__fdaiReportDiag) window.__fdaiReportDiag("shell", _e); }

    function buildFleetOverviewProfile() {
      const counts = { "kubernetes-cluster": 0, "network-security-group": 0, "postgresql-flexible": 0, "key-vault": 0, "cache-redis": 0, "firewall": 0, "data-storage": 0 };
      let alertCnt = 0, missingCnt = 0;
      allInstances.forEach((it) => {
        counts[it.typeKey] = (counts[it.typeKey] || 0) + 1;
        if (it.statusBucket === "alert") alertCnt++;
        if (it.hasMissing) missingCnt++;
      });
      const total = allInstances.length;
      if (isShellLiveMode()) {
        const subSet = new Set(allInstances.map((it) => it.sub).filter((s) => s && s !== "미측정"));
        return {
          isFleet: true,
          id: "__all__",
          name: total > 0 ? `실측 ${total.toLocaleString()}개 온톨로지 통합 계통 (Live)` : (liveInstancesLoaded ? "실측 온톨로지 계통 데이터 없음 (미측정)" : "실측 온톨로지 계통 불러오는 중..."),
          typeLabel: total > 0 ? `실측 원장 · 구독 ${subSet.size || "미측정"}` : "Live PostgreSQL 조회",
          sub: subSet.size ? `연결 구독 ${subSet.size}개` : "미측정",
          rg: "실측 리소스 그룹",
          state: total > 0 ? `관측 ${total - missingCnt} · 미수집 ${missingCnt}` : "미측정",
          rev: "PostgreSQL 실측",
          tone: total > 0 ? "live" : "neutral",
          icon: "/azure-icons/subscriptions.svg",
          summary: total > 0
            ? `PostgreSQL 실측 원장에서 조회된 ${total.toLocaleString()}개 온톨로지 리소스의 계통 요약입니다. 좌측 목록에서 개별 리소스를 클릭해 실측 계통을 확인하세요.`
            : "현재 Live 모드에서 표시할 실측 온톨로지 계통 데이터가 없습니다. 예제 데이터(prod-aks-02 등)로 대체하지 않습니다.",
          sources: [
            { id: "src-pg", title: "PostgreSQL 실측 원장", sub: `인벤토리 ${total.toLocaleString()}개`, icon: "/azure-icons/subscriptions.svg", snap: total > 0 ? `${total.toLocaleString()}건 관측` : "미측정", snapSub: "Live 조회", fresh: total > 0 ? "fresh" : "missing", owner: "Huginn", missing: total === 0 }
          ],
          pipes: [
            { id: "p-huginn", title: "Huginn 정규화", sub: `${total.toLocaleString()}건 실측`, icon: "/agent-icons/huginn.svg", owner: "Huginn", fresh: total > 0 ? "fresh" : "missing", ts: "Live" },
            { id: "p-heimdall", title: "Heimdall 결손 분리", sub: `미수집 ${missingCnt}건`, icon: "/agent-icons/heimdall.svg", owner: "Heimdall", fresh: missingCnt > 0 ? "warn" : "fresh", ts: "Live" },
            { id: "p-muninn", title: "Muninn 온톨로지", sub: `${total.toLocaleString()}개`, icon: "/agent-icons/muninn.svg", owner: "Muninn", fresh: total > 0 ? "fresh" : "missing", ts: "Live" }
          ],
          fleetClusters: [
            { id: "fc-aks", filterType: "kubernetes-cluster", title: `AKS (${counts["kubernetes-cluster"]})`, sub: "실측 집계", icon: "/azure-icons/kubernetes-services.svg", tone: "live" },
            { id: "fc-nsg", filterType: "network-security-group", title: `NSG (${counts["network-security-group"]})`, sub: "실측 집계", icon: "/azure-icons/network-security-group.svg", tone: "live" },
            { id: "fc-db", filterType: "postgresql-flexible", title: `DB · 캐시 (${counts["postgresql-flexible"] + counts["cache-redis"]})`, sub: "실측 집계", icon: "/azure-icons/postgresql.svg", tone: "live" },
            { id: "fc-sec", filterType: "key-vault", title: `KV · 방화벽 (${counts["key-vault"] + counts["firewall"]})`, sub: "실측 집계", icon: "/azure-icons/key-vault.svg", tone: "live" },
            { id: "fc-st", filterType: "data-storage", title: `스토리지 · 기타 (${counts["data-storage"].toLocaleString()})`, sub: `미수집 ${missingCnt}건`, icon: "/azure-icons/storage-account.svg", tone: "neutral" }
          ],
          downstream: [
            { id: "d-saga", title: "Saga 감사 원장", sub: "Live 실측 연결", icon: "/agent-icons/saga.svg", owner: "Saga", tone: total > 0 ? "live" : "neutral", ts: "Live" }
          ],
          diffs: total > 0 ? [{ raw: `ontology_resource (${total} rows)`, canon: `live_observed=${total - missingCnt}, missing=${missingCnt}`, rule: "live_postgres_snapshot" }] : [],
          code: `// Live PostgreSQL 실측 통합 계통\n// observed_rows = ${total}, alert_rows = ${alertCnt}, missing_rows = ${missingCnt}`,
          history: [],
          events: [],
          audits: []
        };
      }
      return {
        isFleet: true,
        id: "__all__",
        name: `전체 ${total.toLocaleString()}개 Azure 온톨로지 통합 계통`,
        typeLabel: `7개 표준 리소스 유형 · 3개 구독`,
        sub: "전체 구독 (3)",
        rg: "전 리소스 그룹",
        state: `관측 ${total - missingCnt} · 미수집 ${missingCnt}`,
        rev: "스냅샷 rev #4812",
        tone: "live",
        icon: "/azure-icons/subscriptions.svg",
        summary: `전체 ${total.toLocaleString()}개 Azure 리소스가 4대 원천 수집기에서 Huginn(정규화)·Heimdall(신선도·결손 검증)·Muninn(온톨로지 갱신) 파이프라인을 거쳐 7개 리소스 유형 인스턴스로 정제되는 전체 계통입니다. 좌측 목록이나 유형 노드를 클릭하면 개별 리소스 단위로 즉시 드릴다운됩니다.`,
        sources: [
          { id: "src-arg", title: "Azure Resource Graph", sub: `인벤토리 ${total.toLocaleString()}개`, icon: "/azure-icons/subscriptions.svg", snap: `ARM 구성 ${total.toLocaleString()}건`, snapSub: "최신 · 지연 14s", fresh: "fresh", owner: "Huginn" },
          { id: "src-act", title: "Azure Activity Log", sub: "제어 평면 변경 1,284/일", icon: "/azure-icons/monitor.svg", snap: "Stop·NSG 변경 스트림", snapSub: "실시간 · 18s 전", fresh: "fresh", owner: "Huginn" },
          { id: "src-k8s", title: "Kubernetes · Monitor", sub: `AKS ${counts["kubernetes-cluster"]} · 메트릭`, icon: "/azure-icons/kubernetes-services.svg", snap: `주의·중지 ${alertCnt}건 포착`, snapSub: "교차 검증 활성", fresh: "warn", owner: "Heimdall" },
          { id: "src-miss", title: "Log · FOCUS 원천", sub: `미수집 ${missingCnt}건 분리`, icon: "/azure-icons/storage-account.svg", snap: `결손 ${missingCnt}건 (0 대체 금지)`, snapSub: "Unavailable 보존", fresh: "missing", owner: "Heimdall", missing: true }
        ],
        pipes: [
          { id: "p-huginn", title: "Huginn 정규화 엔진", sub: `${total.toLocaleString()}건 ARM·UID 매칭`, icon: "/agent-icons/huginn.svg", owner: "Huginn", fresh: "fresh", ts: "상시" },
          { id: "p-heimdall", title: "Heimdall 자격·신선도", sub: `커버리지 99.2% · 결손 ${missingCnt}`, icon: "/agent-icons/heimdall.svg", owner: "Heimdall", fresh: "warn", ts: "상시" },
          { id: "p-muninn", title: "Muninn 온톨로지 갱신", sub: `Resource@1.0 ${total.toLocaleString()}개`, icon: "/agent-icons/muninn.svg", owner: "Muninn", fresh: "fresh", ts: "rev #4812" }
        ],
        fleetClusters: [
          { id: "fc-aks", filterType: "kubernetes-cluster", title: `AKS (${counts["kubernetes-cluster"]})`, sub: "prod-aks-02 stopped", icon: "/azure-icons/kubernetes-services.svg", tone: "sec" },
          { id: "fc-nsg", filterType: "network-security-group", title: `NSG (${counts["network-security-group"]})`, sub: "nsg-prod-edge 변경", icon: "/azure-icons/network-security-group.svg", tone: "sec" },
          { id: "fc-db", filterType: "postgresql-flexible", title: `DB · 캐시 (${counts["postgresql-flexible"] + counts["cache-redis"]})`, sub: "PG 86 · Redis 94", icon: "/azure-icons/postgresql.svg", tone: "sre" },
          { id: "fc-sec", filterType: "key-vault", title: `KV · 방화벽 (${counts["key-vault"] + counts["firewall"]})`, sub: "KV 142 · FW 28", icon: "/azure-icons/key-vault.svg", tone: "live" },
          { id: "fc-st", filterType: "data-storage", title: `스토리지 (${counts["data-storage"].toLocaleString()})`, sub: `미수집 ${missingCnt}건 분리`, icon: "/azure-icons/storage-account.svg", tone: "neutral" }
        ],
        downstream: [
          { id: "d-rule", title: "활성 운영 규칙 52개", sub: "T0 결정론 95.2% · 위반 0", icon: "/agent-icons/mimir.svg", owner: "Mimir", tone: "live", ts: "상시" },
          { id: "d-alert", title: "핵심 알림 25건 (30일)", sub: "노이즈 88.1% 자동 억제", icon: "/agent-icons/forseti.svg", owner: "Forseti", tone: "sre", ts: "실시간" },
          { id: "d-saga", title: "Saga 감사 원장 #86712", sub: "SHA-256 해시 체인 봉인", icon: "/agent-icons/saga.svg", owner: "Saga", tone: "live", ts: "연속" }
        ],
        diffs: [
          { raw: `ARM Resource Graph (${total.toLocaleString()} raw objects)`, canon: `Ontology Resource@1.0.0 (${total.toLocaleString()} instances)`, rule: "batch_arm_projection@2.0" },
          { raw: `Uncollected log/cost sources (${missingCnt} gaps)`, canon: `evidence_gaps preserved (0-substitution forbidden)`, rule: "preserve_missing_no_zero@1.0" }
        ],
        code: `// 대규모 2,213+ 리소스 스트리밍 정제 파이프라인 (Pure-Rust)
// 좌측 가상 스크롤 목록(Windowed Virtualizer)에서 개별 리소스를 클릭하면
// 해당 리소스의 원천 이벤트 -> 가공 Diff -> 감사 원장 상세로 즉시 전환됩니다.
stream::iter(arm_inventory_pages) // 2,213+ Azure Resources
  .map(Huginn::normalize_identity)
  .map(Heimdall::verify_freshness_and_gaps)
  .for_each(Muninn::commit_ontology_revision).await;`,
        history: [
          { ts: "14:02:25", stage: "④ 상태 전이", actor: "prod-aks-02", desc: "rev #18(running) → rev #19(stopped) 반영 (Activity Log 교차검증)" },
          { ts: "18:44:17", stage: "④ 구성 드리프트", actor: "nsg-prod-edge", desc: "rev #41 → rev #42 반영 (TCP 22 Allow 규칙 감지)" },
          { ts: "19:40:35", stage: "③ 배치 동기화", actor: "Huginn · Muninn", desc: `전체 ${total.toLocaleString()}개 리소스 인벤토리 신선도 99.2% 동기화 완료` }
        ],
        events: [
          { ts: "14:02:11", kind: "Activity Log", tone: "sec", title: "prod-aks-02 · managedClusters/stop 실행", meta: "클릭 시 prod-aks-02 상세 계통 확인 가능" },
          { ts: "18:44:05", kind: "보안 드리프트", tone: "sec", title: "nsg-prod-edge · Allow-Temp-SSH (TCP 22)", meta: "MCSB-NS-01 기준선 위반 · Slack 알림 전송" },
          { ts: "19:36:14", kind: "승인 요청", tone: "sre", title: "pg-orders-kr · 연결 풀 92% 포화 (HIL-8841)", meta: "읽기 복제본 분산 / 풀 증설 승인 대기" }
        ],
        audits: [
          { id: "#86712", ts: "14:02:28", hash: "sha256:9f4a…c10e", title: "prod-aks-02 상태 전이(stopped) 감사 봉인", detail: "Activity Log + Resource Graph 교차 일치" },
          { id: "#86694", ts: "18:44:20", hash: "sha256:7d12…e409", title: "nsg-prod-edge 포트 변경 감지 감사 봉인", detail: "MCSB-NS-01 위반 알림 증적" }
        ]
      };
    }

    function getActiveInst() {
      if (activeId === "__all__") return buildFleetOverviewProfile();
      const found = allInstances.find((x) => x.id === activeId) || allInstances[0];
      return buildDefaultProfile(found);
    }

    let vSpacer = null;
    let vWindow = null;
    function ensureVirtualDom() {
      if (!vSpacer || !listEl.contains(vSpacer)) {
        listEl.innerHTML = `<div class="lin-vscroll-spacer"><div class="lin-vscroll-window"></div></div>`;
        vSpacer = listEl.querySelector(".lin-vscroll-spacer");
        vWindow = listEl.querySelector(".lin-vscroll-window");
      }
    }

    function renderVirtualSlice() {
      ensureVirtualDom();
      const totalRows = virtualRows.length;
      if (!totalRows) {
        vSpacer.style.height = "64px";
        vWindow.style.transform = "translate3d(0,0,0)";
        vWindow.innerHTML = `<div class="cs-res-empty">조건에 일치하는 온톨로지 인스턴스가 없습니다.</div>`;
        return;
      }
      const viewH = listEl.clientHeight || 520;
      const scrollTop = listEl.scrollTop || 0;
      const start = Math.max(0, Math.floor(scrollTop / ROW_H) - OVERSCAN);
      const end = Math.min(totalRows, Math.ceil((scrollTop + viewH) / ROW_H) + OVERSCAN);
      vSpacer.style.height = `${totalRows * ROW_H}px`;
      vWindow.style.transform = `translate3d(0, ${start * ROW_H}px, 0)`;

      const parts = [];
      for (let i = start; i < end; i++) {
        const row = virtualRows[i];
        if (row.kind === "all") {
          const on = activeId === "__all__";
          parts.push(`<div class="lin-vrow"><button type="button" class="lin-inst-btn${on ? " is-active" : ""}" role="option" aria-selected="${on}" data-lin-pick="__all__">
            <img src="/azure-icons/subscriptions.svg" alt="" aria-hidden="true">
            <span style="display:grid;min-width:0"><span class="lin-inst-name">전체 통합 계통 (${allInstances.length.toLocaleString()}개)</span><span class="lin-inst-sub">7개 유형 · 전체 파이프라인 요약</span></span>
            <span class="cs-dot" style="background:var(--sig-live)"></span>
          </button></div>`);
        } else if (row.kind === "group") {
          parts.push(`<div class="lin-vrow"><div class="lin-type-head"><span>${esc(row.label)}</span><span>${row.count.toLocaleString()}</span></div></div>`);
        } else {
          const it = row.item;
          const on = it.id === activeId;
          parts.push(`<div class="lin-vrow"><button type="button" class="lin-inst-btn${on ? " is-active" : ""}" role="option" aria-selected="${on}" data-lin-pick="${esc(it.id)}">
            <img src="${esc(it.icon)}" alt="" aria-hidden="true">
            <span style="display:grid;min-width:0"><span class="lin-inst-name">${esc(it.name)}</span><span class="lin-inst-sub">${esc(it.sub)} · ${esc(it.state)}</span></span>
            <span class="cs-dot" style="background:var(--sig-${it.tone === "neutral" ? "auto" : it.tone})"></span>
          </button></div>`);
        }
      }
      vWindow.innerHTML = parts.join("");
    }

    function renderExplorer() {
      const q = (searchInp.value || "").trim().toLowerCase();
      const tf = typeSel?.value || "all";
      const sf = statusSel?.value || "all";
      const filtered = [];
      for (let i = 0; i < allInstances.length; i++) {
        const it = allInstances[i];
        if (tf !== "all" && it.typeKey !== tf) continue;
        if (sf !== "all") {
          if (sf === "missing" && !it.hasMissing) continue;
          if (sf === "alert" && it.statusBucket !== "alert") continue;
          if (sf === "healthy" && it.statusBucket !== "healthy") continue;
        }
        if (q && !it._hay.includes(q)) continue;
        filtered.push(it);
      }
      const countEl = document.getElementById("linInstanceCount");
      if (countEl) countEl.textContent = `${filtered.length.toLocaleString()} / ${allInstances.length.toLocaleString()}개`;

      const groups = new Map();
      for (let i = 0; i < filtered.length; i++) {
        const it = filtered[i];
        let arr = groups.get(it.typeLabel);
        if (!arr) { arr = []; groups.set(it.typeLabel, arr); }
        arr.push(it);
      }

      virtualRows = [];
      if (!q && tf === "all" && sf === "all") virtualRows.push({ kind: "all" });
      groups.forEach((items, label) => {
        virtualRows.push({ kind: "group", label, count: items.length });
        for (let j = 0; j < items.length; j++) virtualRows.push({ kind: "item", item: items[j] });
      });
      listEl.scrollTop = 0;
      renderVirtualSlice();
    }

    function nodeAccentColor(n) {
      if (colorMode === "freshness") {
        if (n.missing || n.fresh === "missing") return "var(--sig-sec)";
        if (n.fresh === "warn") return "var(--sig-sre)";
        return "var(--sig-live)";
      }
      if (colorMode === "health") {
        if (n.missing || n.tone === "sec") return "var(--sig-sec)";
        if (n.tone === "sre" || n.fresh === "warn") return "var(--sig-sre)";
        return "var(--sig-live)";
      }
      if (colorMode === "owner") {
        if (n.owner === "Huginn") return "var(--sig-live)";
        if (n.owner === "Heimdall") return "var(--sig-sre)";
        if (n.owner === "Muninn" || n.owner === "Mimir") return "var(--sig-human)";
        if (n.owner === "Saga" || n.owner === "Forseti") return "var(--sig-sec)";
        return "var(--sig-auto)";
      }
      return n.missing ? "var(--sig-sec)" : n.tone ? `var(--sig-${n.tone === "neutral" ? "auto" : n.tone})` : n.fresh === "warn" ? "var(--sig-sre)" : "var(--sig-live)";
    }

    function renderStageSvg() {
      const inst = getActiveInst();
      const badge = document.getElementById("linActiveTargetBadge");
      if (badge) {
        badge.className = `cs-badge tone-${inst.tone === "neutral" ? "neutral" : inst.tone}`;
        badge.innerHTML = inst.isFleet
          ? `<span class="cs-dot"></span>전체 ${allInstances.length.toLocaleString()}개 · ${esc(inst.state)}`
          : `<span class="cs-dot"></span>${esc(inst.name)} · ${esc(inst.state)} (${esc(inst.rev)})`;
      }

      const colX = [16, 256, 502, 748, 992];
      const nodeW = 192;
      const nodeH = 62;
      const placeCol = (arr, x) => {
        const gap = Math.min(26, Math.max(12, Math.floor((408 - arr.length * nodeH) / Math.max(1, arr.length + 1))));
        const totalH = arr.length * nodeH + (arr.length - 1) * gap;
        const startY = Math.max(18, Math.round((436 - totalH) / 2));
        return arr.map((item, i) => ({ ...item, x, y: startY + i * (nodeH + gap), cy: startY + i * (nodeH + gap) + nodeH / 2 }));
      };

      const s1 = showAncestors ? placeCol(inst.sources.map((s) => ({ id: s.id, title: s.title, sub: s.sub, icon: s.icon, owner: s.owner, fresh: s.fresh, missing: s.missing, stage: 1, detail: `${s.title} 원천 소스 (${s.sub})` })), colX[0]) : [];
      const s2 = showAncestors ? placeCol(inst.sources.map((s) => ({ id: `snap-${s.id}`, srcId: s.id, title: s.snap, sub: s.snapSub, icon: s.icon, owner: s.owner, fresh: s.fresh, missing: s.missing, edgeLbl: s.edge, stage: 2, detail: `${s.title} → ${s.snap} (${s.snapSub})` })), colX[1]) : [];
      const s3 = placeCol(inst.pipes.map((p) => ({ id: p.id, title: p.title, sub: `${p.sub}`, icon: p.icon, owner: p.owner, fresh: p.fresh, stage: 3, detail: `${p.title} (${p.ts}) — ${p.sub}` })), colX[2]);
      const s4 = inst.isFleet && Array.isArray(inst.fleetClusters)
        ? placeCol(inst.fleetClusters.map((c) => ({
            id: c.id, title: c.title, sub: c.sub, icon: c.icon, owner: "Muninn",
            tone: c.tone, fresh: c.tone === "sec" ? "warn" : "fresh",
            stage: 4, isCenter: true, filterType: c.filterType,
            detail: `${c.title} — 클릭하여 좌측 목록을 해당 유형으로 필터링합니다.`
          })), colX[3])
        : [{
            id: "onto-root", title: inst.name, sub: `${inst.typeLabel.replace("Resource / ", "")} · ${inst.state}`,
            icon: inst.icon, owner: "Muninn", tone: inst.tone, fresh: inst.tone === "sec" ? "warn" : "fresh",
            x: colX[3], y: 174, cy: 218, h: 88, stage: 4, isCenter: true, detail: inst.summary
          }];
      const s5 = showDescendants ? placeCol(inst.downstream.map((d) => ({ id: d.id, title: d.title, sub: `${d.sub}`, icon: d.icon, owner: d.owner, tone: d.tone, stage: 5, detail: `${d.title} (${d.ts}) — ${d.sub}` })), colX[4]) : [];

      const edges = [];
      if (showAncestors) {
        s1.forEach((n, i) => {
          const t = s2[i];
          if (t) edges.push({ from: n, to: t, dashed: n.missing, tone: n.missing ? "sec" : "auto", kind: n.missing ? "missing" : "state" });
        });
        s2.forEach((n) => {
          const tgt = n.owner === "Heimdall" ? (s3[1] || s3[0]) : s3[0];
          if (tgt) edges.push({ from: n, to: tgt, dashed: n.missing, tone: n.missing ? "sec" : "live", kind: n.missing ? "missing" : "state" });
        });
      }
      for (let i = 0; i < s3.length - 1; i++) {
        edges.push({ from: s3[i], to: s3[i + 1], vertical: true, tone: "live", kind: "state" });
      }
      if (s3.length) {
        s4.forEach((cNode) => {
          edges.push({ from: s3[s3.length - 1], to: cNode, tone: cNode.tone === "sec" ? "sec" : "live", kind: "state" });
        });
      }
      if (showDescendants) {
        if (inst.isFleet) {
          s4.forEach((cNode, idx) => {
            const d = s5[idx % s5.length];
            if (d) edges.push({ from: cNode, to: d, tone: d.tone || "live", kind: "downstream" });
          });
        } else {
          s5.forEach((d) => {
            edges.push({ from: s4[0], to: d, tone: d.tone || "live", kind: "downstream" });
          });
        }
      }

      const allNodes = [...s1, ...s2, ...s3, ...s4, ...s5];
      const dimForScope = (item) => {
        if (activeScope === "missing") return !item.missing && !item.isCenter && item.owner !== "Heimdall";
        if (activeScope === "state") return item.missing || item.stage === 5;
        return false;
      };

      const markerFor = (t) => t === "sec" ? "linf-arr-sec" : t === "sre" ? "linf-arr-sre" : t === "auto" ? "linf-arr-auto" : "linf-arr-live";
      const strokeFor = (t) => t === "sec" ? "var(--sig-sec)" : t === "sre" ? "var(--sig-sre)" : t === "auto" ? "var(--sig-auto)" : "var(--sig-live)";

      const edgesHtml = edges.map((e) => {
        const isDim = (selectedStageNode && e.from.id !== selectedStageNode && e.to.id !== selectedStageNode)
          || (activeScope === "missing" && !e.dashed)
          || (activeScope === "state" && (e.dashed || e.kind === "downstream"));
        let d;
        if (e.vertical) {
          const vx = e.from.x + nodeW / 2;
          d = `M${vx} ${e.from.y + nodeH} L${vx} ${e.to.y - 8}`;
        } else {
          const x1 = e.from.x + nodeW;
          const y1 = e.from.cy;
          const x2 = e.to.x - 8;
          const y2 = e.to.cy;
          const midX = (x1 + x2) / 2;
          d = Math.abs(y1 - y2) < 2 ? `M${x1} ${y1} L${x2} ${y2}` : `M${x1} ${y1} C${midX} ${y1}, ${midX} ${y2}, ${x2} ${y2}`;
        }
        return `<g class="lin-edge svg-edge-group${isDim ? " is-dim" : ""}">
          <path d="${d}" fill="none" stroke="${strokeFor(e.tone)}" stroke-width="1.2" stroke-opacity="0.78"${e.dashed ? ' stroke-dasharray="4 3"' : ""} marker-end="url(#${markerFor(e.tone)})"/>
        </g>`;
      }).join("");

      const nodesHtml = allNodes.map((n) => {
        const h = n.h || nodeH;
        const accent = nodeAccentColor(n);
        const sel = selectedStageNode ? n.id === selectedStageNode : n.isCenter;
        const isDim = (selectedStageNode && n.id !== selectedStageNode && !edges.some((e) => (e.from.id === selectedStageNode && e.to.id === n.id) || (e.to.id === selectedStageNode && e.from.id === n.id)))
          || dimForScope(n);
        const bgTint = colorMode !== "default" ? `fill="${accent}" fill-opacity="0.06"` : `fill="var(--cs-card)"`;
        const strokeAttr = colorMode !== "default" ? `stroke="${accent}"` : (sel ? `stroke="var(--sig-live)"` : `stroke="var(--cs-hairline)"`);
        return `<g class="lin-node graph-node${sel ? " is-selected" : ""}${n.missing ? " is-missing" : ""}${isDim ? " is-dim" : ""}" tabindex="0" role="button" data-lin-node="${esc(n.id)}"${n.filterType ? ` data-lin-filter-type="${esc(n.filterType)}"` : ""} data-ut-title="${esc(n.title)}" data-ut-val="${esc(n.owner || "")}" data-ut-body="${esc(n.detail || n.sub)}" data-ut-meta="${n.filterType ? "클릭하여 해당 유형 리소스 필터링" : "클릭하여 우측 포렌식 상세 고정"}">
          <rect x="${n.x}" y="${n.y}" width="${nodeW}" height="${h}" rx="5" ${bgTint} ${strokeAttr} stroke-width="${sel ? "1.6" : "1"}"/>
          <circle cx="${n.x + nodeW - 11}" cy="${n.y + 12}" r="3.4" fill="${accent}"/>
          <image href="${esc(n.icon)}" x="${n.x + 10}" y="${n.y + Math.round((h - 24) / 2)}" width="24" height="24"/>
          <text x="${n.x + 42}" y="${n.y + (h > 70 ? 32 : 26)}" font-size="12.5" font-weight="700" fill="var(--cs-text)">${esc(n.title.length > 18 ? `${n.title.slice(0, 17)}…` : n.title)}</text>
          <text x="${n.x + 42}" y="${n.y + (h > 70 ? 52 : 46)}" font-size="12" fill="${n.missing ? "var(--sig-sec-text)" : "var(--cs-text-soft)"}">${esc(n.sub.length > 20 ? `${n.sub.slice(0, 19)}…` : n.sub)}</text>
          ${h > 70 ? `<text x="${n.x + 42}" y="${n.y + 72}" font-size="12" font-weight="600" fill="var(--sig-live-text)">${esc(inst.rev)} · ${esc(inst.sub)}</text>` : ""}
        </g>`;
      }).join("");

      svg.innerHTML = `
        <defs>
          <marker id="linf-arr-live" markerUnits="userSpaceOnUse" markerWidth="10" markerHeight="10" refX="1.2" refY="5" orient="auto"><path d="M0 1.4 L8.6 5 L0 8.6 L1.6 5 Z" fill="var(--sig-live)"/></marker>
          <marker id="linf-arr-sre" markerUnits="userSpaceOnUse" markerWidth="10" markerHeight="10" refX="1.2" refY="5" orient="auto"><path d="M0 1.4 L8.6 5 L0 8.6 L1.6 5 Z" fill="var(--sig-sre)"/></marker>
          <marker id="linf-arr-sec" markerUnits="userSpaceOnUse" markerWidth="10" markerHeight="10" refX="1.2" refY="5" orient="auto"><path d="M0 1.4 L8.6 5 L0 8.6 L1.6 5 Z" fill="var(--sig-sec)"/></marker>
          <marker id="linf-arr-auto" markerUnits="userSpaceOnUse" markerWidth="10" markerHeight="10" refX="1.2" refY="5" orient="auto"><path d="M0 1.4 L8.6 5 L0 8.6 L1.6 5 Z" fill="var(--sig-auto)"/></marker>
        </defs>
        ${edgesHtml}
        ${nodesHtml}
      `;
    }

    function renderInspector() {
      const inst = getActiveInst();
      const tEl = document.getElementById("linInspTitle");
      const bEl = document.getElementById("linInspBadge");
      const sEl = document.getElementById("linInspSub");
      if (tEl) tEl.textContent = inst.name;
      if (bEl) {
        bEl.className = `cs-badge tone-${inst.tone === "neutral" ? "neutral" : inst.tone}`;
        bEl.innerHTML = `<span class="cs-dot"></span>${esc(inst.state)} · ${esc(inst.rev)}`;
      }
      if (sEl) sEl.textContent = `${inst.typeLabel} · ${inst.sub} / ${inst.rg}`;

      if (activeTab === "transform") {
        inspBody.innerHTML = `
          <div style="font-size:12.5px;color:var(--cs-text);line-height:1.5">${esc(inst.summary)}</div>
          <div class="lin-diff-card">
            <strong style="font-size:12.5px">원본 소스 → 온톨로지 속성 가공 Diff</strong>
            ${inst.diffs.map((d) => `
              <div class="lin-diff-row">
                <span class="cell-mono" style="color:var(--cs-text-soft)">원본: ${esc(d.raw)}</span>
                <span class="cell-mono" style="color:var(--sig-live-text);font-weight:600">정제: ${esc(d.canon)}</span>
                <span style="font-size:12px;color:var(--cs-text-soft)">매핑 규칙: ${esc(d.rule)}</span>
              </div>
            `).join("")}
          </div>
          <div style="display:grid;gap:5px">
            <strong style="font-size:12.5px">변환 파이프라인 로직 (정제 코드)</strong>
            <pre class="lin-code-pre">${esc(inst.code)}</pre>
          </div>
        `;
      } else if (activeTab === "history") {
        inspBody.innerHTML = `
          <strong style="font-size:12.5px">언제 · 어느 원천에서 갱신되었는가 (${esc(inst.rev)})</strong>
          ${inst.history.map((h) => `
            <div class="lin-tl-item">
              <div class="lin-tl-head"><span class="cs-badge tone-live">${esc(h.stage)}</span><span class="cell-mono">${esc(h.ts)}</span></div>
              <strong>${esc(h.actor)}</strong>
              <span style="color:var(--cs-text-soft)">${esc(h.desc)}</span>
            </div>
          `).join("")}
        `;
      } else if (activeTab === "events") {
        inspBody.innerHTML = `
          <strong style="font-size:12.5px">연결된 Activity Log · 탐지 · 알림 이벤트 (${inst.events.length}건)</strong>
          ${inst.events.map((ev) => `
            <div class="lin-tl-item">
              <div class="lin-tl-head"><span class="cs-badge tone-${ev.tone}">${esc(ev.kind)}</span><span class="cell-mono">${esc(ev.ts)}</span></div>
              <strong>${esc(ev.title)}</strong>
              <span class="cell-mono" style="color:var(--cs-text-soft)">${esc(ev.meta)}</span>
            </div>
          `).join("")}
        `;
      } else {
        inspBody.innerHTML = `
          <strong style="font-size:12.5px">Saga 2단계 SHA-256 감사 원장 (${inst.audits.length}건)</strong>
          ${inst.audits.map((a) => `
            <div class="lin-tl-item">
              <div class="lin-tl-head"><span class="cs-badge tone-live">${esc(a.id)}</span><span class="cell-mono">${esc(a.ts)}</span></div>
              <strong>${esc(a.title)}</strong>
              <span class="cell-mono" style="color:var(--sig-live-text)">${esc(a.hash)}</span>
              <span style="color:var(--cs-text-soft)">${esc(a.detail)}</span>
            </div>
          `).join("")}
        `;
      }
    }

    function renderAll() {
      renderExplorer();
      renderStageSvg();
      renderInspector();
      const allBtn = document.getElementById("linShowAllFleetBtn");
      if (allBtn) {
        allBtn.textContent = `전체 ${allInstances.length.toLocaleString()}개 통합`;
        allBtn.classList.toggle("is-active", activeId === "__all__");
      }
    }

    let vScrollRaf = 0;
    listEl.addEventListener("scroll", () => {
      if (vScrollRaf) return;
      vScrollRaf = requestAnimationFrame(() => {
        vScrollRaf = 0;
        renderVirtualSlice();
      });
    }, { passive: true });

    listEl.addEventListener("click", (e) => {
      if (!(e.target instanceof Element)) return;
      const btn = e.target.closest("[data-lin-pick]");
      if (!btn) return;
      activeId = btn.getAttribute("data-lin-pick") || activeId;
      selectedStageNode = null;
      renderVirtualSlice();
      renderStageSvg();
      renderInspector();
      const allBtn = document.getElementById("linShowAllFleetBtn");
      if (allBtn) allBtn.classList.toggle("is-active", activeId === "__all__");
      if (!IS_STATIC_MOCK && activeId !== "__all__") {
        fetch(`/api/v4/governance/ontology/lineage?resource_id=${encodeURIComponent(activeId)}&include_audit=true`, { headers: { Accept: "application/json" } }).catch(() => {});
      }
    });
    document.getElementById("linShowAllFleetBtn")?.addEventListener("click", () => {
      activeId = "__all__";
      selectedStageNode = null;
      if (searchInp) searchInp.value = "";
      if (typeSel) typeSel.value = "all";
      if (statusSel) statusSel.value = "all";
      renderAll();
    });
    svg.addEventListener("click", (e) => {
      if (!(e.target instanceof Element)) return;
      const g = e.target.closest("[data-lin-node]");
      const ft = g?.getAttribute("data-lin-filter-type");
      if (ft && typeSel) {
        typeSel.value = ft;
        if (searchInp) searchInp.value = "";
        renderExplorer();
        showToast(`${g.getAttribute("data-ut-title") || ft} 유형으로 좌측 가상 목록을 필터링했습니다. 개별 리소스를 클릭해 계통을 추적하세요.`);
        return;
      }
      selectedStageNode = g ? (selectedStageNode === g.getAttribute("data-lin-node") ? null : g.getAttribute("data-lin-node")) : null;
      renderStageSvg();
    });
    searchInp.addEventListener("input", renderExplorer);
    typeSel?.addEventListener("change", renderExplorer);
    statusSel?.addEventListener("change", renderExplorer);
    document.querySelectorAll("[data-lin-scope]").forEach((btn) => {
      btn.addEventListener("click", () => {
        activeScope = btn.getAttribute("data-lin-scope") || "all";
        document.querySelectorAll("[data-lin-scope]").forEach((b) => {
          const on = b === btn;
          b.classList.toggle("is-active", on);
          b.setAttribute("aria-pressed", String(on));
        });
        renderStageSvg();
      });
    });
    document.getElementById("linColorMode")?.addEventListener("change", (e) => {
      colorMode = e.target.value || "default";
      renderStageSvg();
    });
    document.getElementById("linToggleAncestors")?.addEventListener("click", (e) => {
      showAncestors = !showAncestors;
      e.currentTarget.setAttribute("aria-pressed", String(showAncestors));
      renderStageSvg();
    });
    document.getElementById("linToggleDescendants")?.addEventListener("click", (e) => {
      showDescendants = !showDescendants;
      e.currentTarget.setAttribute("aria-pressed", String(showDescendants));
      renderStageSvg();
    });
    document.getElementById("linCopySnapshot")?.addEventListener("click", () => {
      const shareUrl = `${location.origin}${location.pathname}?lineage_target=${encodeURIComponent(activeId)}&color=${encodeURIComponent(colorMode)}${location.hash}`;
      if (navigator.clipboard?.writeText) navigator.clipboard.writeText(shareUrl).catch(() => {});
      showToast(`데이터 계통 스냅샷 링크를 복사했습니다 (${activeId}).`);
    });
    document.querySelectorAll("[data-lin-tab]").forEach((btn) => {
      btn.addEventListener("click", () => {
        activeTab = btn.getAttribute("data-lin-tab") || "transform";
        document.querySelectorAll("[data-lin-tab]").forEach((b) => {
          const on = b === btn;
          b.classList.toggle("is-active", on);
          b.setAttribute("aria-selected", String(on));
        });
        renderInspector();
      });
    });
    document.getElementById("linJumpInstance")?.addEventListener("click", () => {
      document.querySelector('[data-graph-view-btn="instance"]')?.click();
    });

    renderAll();
    if (isShellLiveMode()) loadLiveLineageInstances().catch(() => {});
    window.addEventListener("fdai:data-mode-change", () => {
      activeId = "__all__";
      selectedStageNode = null;
      if (isShellLiveMode()) {
        allInstances = liveInstancesCache;
        renderAll();
        if (!liveInstancesLoaded) loadLiveLineageInstances().catch(() => {});
      } else {
        if (!sampleInstancesCache) sampleInstancesCache = buildFleetInventory(2213);
        allInstances = sampleInstancesCache;
        renderAll();
      }
    });
  }

  function initGlobalAsyncJobMonitor() {
    const pill = document.getElementById("fdaiGlobalJobPill");
    if (!pill) return;
    const spinner = document.getElementById("fdaiGlobalJobSpinner");
    const dot = document.getElementById("fdaiGlobalJobDot");
    const labelEl = document.getElementById("fdaiGlobalJobLabel");
    const metaEl = document.getElementById("fdaiGlobalJobMeta");
    const barFill = document.getElementById("fdaiGlobalJobBarFill");

    const STATUS_KO = {
      running: ["실행 중", "tone-sre"],
      cancelling: ["중지 중", "tone-sre"],
      completed_verified: ["완료 · 동작 확인됨", "tone-live"],
      completed_dry_run: ["사전 검증 완료", "tone-live"],
      completed_needs_attention: ["완료 · 확인 필요", "tone-sre"],
      needs_attention: ["사전 조치 필요", "tone-sre"],
      failed: ["실행 실패", "tone-sec"],
      cancelled: ["작업 중지됨", "tone-neutral"],
    };

    const STEP_ICON = {
      completed: "✓",
      running: "",
      pending: "○",
      skipped: "–",
      needs_attention: "!",
      failed: "✕",
      cancelled: "■",
    };

    let latestJobs = [];
    let pollTimer = null;
    let tickTimer = null;
    let drawerOpenForJobs = false;
    const prevStatusById = new Map();
    let toastTimer = null;

    function fmtElapsed(startedUnixS, finishedUnixS) {
      if (!startedUnixS) return "";
      const endS = finishedUnixS || Math.floor(Date.now() / 1000);
      const diff = Math.max(0, endS - startedUnixS);
      const mm = String(Math.floor(diff / 60)).padStart(2, "0");
      const ss = String(diff % 60).padStart(2, "0");
      return `${mm}:${ss}`;
    }

    function isActiveStatus(st) {
      return st === "running" || st === "cancelling";
    }

    function mkEl(tag, cls, txt) {
      const n = document.createElement(tag);
      if (cls) n.className = cls;
      if (txt !== undefined) n.textContent = txt;
      return n;
    }

    function showCompletionToast(job) {
      let toast = document.getElementById("fdaiGlobalJobToast");
      if (!toast) {
        toast = mkEl("div", "cs-job-toast");
        toast.id = "fdaiGlobalJobToast";
        toast.setAttribute("role", "status");
        toast.setAttribute("aria-live", "polite");
        document.body.appendChild(toast);
      }
      toast.textContent = "";
      const [stText, tone] = STATUS_KO[job.status] || [job.status, "tone-neutral"];
      const dotSpan = mkEl("span", `cs-badge ${tone}`);
      const d = mkEl("span", "cs-dot");
      dotSpan.appendChild(d);
      dotSpan.appendChild(document.createTextNode(stText));
      const body = mkEl("div", "cs-job-toast-body");
      body.appendChild(mkEl("strong", "", job.title || job.cluster_name || "백그라운드 작업"));
      body.appendChild(mkEl("span", "", job.verification_summary || "작업이 종료되었습니다."));
      const openBtn = mkEl("button", "cs-btn cs-btn-sm", "상세 보기");
      openBtn.type = "button";
      openBtn.addEventListener("click", () => {
        toast.hidden = true;
        openJobMonitorDrawer();
      });
      const closeBtn = mkEl("button", "cs-btn cs-btn-sm", "닫기");
      closeBtn.type = "button";
      closeBtn.addEventListener("click", () => { toast.hidden = true; });
      toast.appendChild(dotSpan);
      toast.appendChild(body);
      toast.appendChild(openBtn);
      toast.appendChild(closeBtn);
      toast.hidden = false;
      if (toastTimer) clearTimeout(toastTimer);
      toastTimer = setTimeout(() => { toast.hidden = true; }, 12000);
    }

    function renderPill() {
      const nowS = Math.floor(Date.now() / 1000);
      const visibleJobs = latestJobs.filter((j) => {
        if (isActiveStatus(j.status)) return true;
        const fin = j.finished_unix_s || j.updated_unix_s || 0;
        return fin > 0 && (nowS - fin) <= 1800;
      });
      if (visibleJobs.length === 0) {
        pill.hidden = true;
        return;
      }
      const primary = visibleJobs[0];
      const active = isActiveStatus(primary.status);
      const pct = typeof primary.progress_pct === "number" ? primary.progress_pct : (active ? 10 : 100);
      const [stText, tone] = STATUS_KO[primary.status] || [primary.status, "tone-neutral"];
      const elapsed = fmtElapsed(primary.started_unix_s, active ? 0 : primary.finished_unix_s);

      pill.hidden = false;
      if (spinner) spinner.hidden = !active;
      if (dot) {
        dot.hidden = active;
        dot.className = "cs-dot";
        dot.style.background = tone === "tone-live"
          ? "var(--sig-live)"
          : tone === "tone-sec"
            ? "var(--sig-sec)"
            : tone === "tone-sre"
              ? "var(--sig-sre)"
              : "var(--cs-text-soft)";
      }
      if (labelEl) {
        const prefix = primary.title || primary.cluster_name || "백그라운드 작업";
        labelEl.textContent = active
          ? `${prefix} · ${primary.current_step || 1}/${primary.total_steps || 5}단계`
          : `${prefix} · ${stText}`;
      }
      if (metaEl) {
        metaEl.textContent = active
          ? `${pct}% · ${elapsed}`
          : (elapsed ? `${pct}% · ${elapsed}` : `${pct}%`);
      }
      if (barFill) {
        barFill.style.width = `${Math.max(4, Math.min(100, pct))}%`;
        barFill.classList.toggle("is-running", active);
      }
    }

    function renderJobDrawerContents() {
      const drawer = document.getElementById("fdaiFloatDrawer");
      if (!drawer || drawer.hidden || !drawerOpenForJobs) return;
      const bodyEl = document.getElementById("fdaiFloatDrawerBody");
      const footEl = document.getElementById("fdaiFloatDrawerFoot");
      const titleEl = document.getElementById("fdaiFloatDrawerTitle");
      const subEl = document.getElementById("fdaiFloatDrawerSub");
      if (!bodyEl) return;

      if (titleEl) titleEl.textContent = "실시간 백그라운드 작업";
      const activeCnt = latestJobs.filter((j) => isActiveStatus(j.status)).length;
      if (subEl) {
        subEl.textContent = activeCnt > 0
          ? `현재 ${activeCnt}건이 서버에서 실행 중입니다 · 새로고침하거나 다른 화면으로 이동해도 유지됩니다.`
          : "최근 실행된 자동화 작업 이력과 검증 결과입니다.";
      }

      bodyEl.textContent = "";
      if (latestJobs.length === 0) {
        bodyEl.appendChild(mkEl("p", "ops-muted", "실행 중이거나 최근 완료된 백그라운드 작업이 없습니다."));
      } else {
        latestJobs.forEach((job, idx) => {
          const card = mkEl("div");
          card.style.display = "grid";
          card.style.gap = "10px";
          if (idx > 0) {
            card.style.borderTop = "1px solid var(--cs-hairline)";
            card.style.paddingTop = "14px";
            card.style.marginTop = "14px";
          }

          const active = isActiveStatus(job.status);
          const pct = typeof job.progress_pct === "number" ? job.progress_pct : (active ? 10 : 100);
          const [stText, tone] = STATUS_KO[job.status] || [job.status, "tone-neutral"];
          const elapsed = fmtElapsed(job.started_unix_s, active ? 0 : job.finished_unix_s);

          const head = mkEl("div", "card-head");
          head.style.flexWrap = "wrap";
          head.style.gap = "6px 8px";
          head.appendChild(mkEl("strong", "", job.title || job.cluster_name || "백그라운드 작업"));
          const badge = mkEl("span", `cs-badge ${tone}`, `${stText} · ${pct}%`);
          head.appendChild(badge);
          card.appendChild(head);

          const track = mkEl("div", "ops-meter-track");
          const fill = mkEl("div", active ? "ops-meter-fill is-running" : "ops-meter-fill");
          fill.style.width = `${Math.max(4, Math.min(100, pct))}%`;
          track.appendChild(fill);
          card.appendChild(track);

          if (active) {
            const reass = mkEl("div", "cs-job-reassure");
            reass.appendChild(mkEl("span", "cs-spinner"));
            const msg = mkEl("span");
            msg.appendChild(mkEl("strong", "", "서버 백그라운드 실행 중"));
            msg.appendChild(document.createTextNode(` · 새로고침·화면 이동해도 유지됩니다 · 경과 ${elapsed}`));
            reass.appendChild(msg);
            card.appendChild(reass);
          } else if (job.verification_summary) {
            card.appendChild(mkEl("p", "ops-muted", `${job.verification_summary}${elapsed ? ` (총 ${elapsed})` : ""}`));
          }

          const steps = Array.isArray(job.steps) ? job.steps : [];
          if (steps.length > 0) {
            const list = mkEl("div");
            list.style.display = "grid";
            list.style.gap = "6px";
            steps.forEach((s) => {
              const sRunning = s.status === "running";
              const row = mkEl("div", sRunning ? "cs-step-row is-running" : "cs-step-row");
              const top = mkEl("div");
              top.style.display = "flex";
              top.style.justifyContent = "space-between";
              top.style.alignItems = "center";
              top.style.gap = "8px";
              const left = mkEl("span");
              left.style.display = "inline-flex";
              left.style.alignItems = "center";
              left.style.gap = "6px";
              if (sRunning) {
                left.appendChild(mkEl("span", "cs-spinner"));
              } else {
                left.appendChild(mkEl("span", "", STEP_ICON[s.status] || "○"));
              }
              left.appendChild(mkEl("strong", "", s.title || s.id));
              top.appendChild(left);
              const metaTxt = s.duration_ms != null
                ? `${(s.duration_ms / 1000).toFixed(1)}초`
                : (sRunning ? "진행 중" : s.status === "pending" ? "대기" : "");
              if (metaTxt) top.appendChild(mkEl("span", "ops-mono", metaTxt));
              row.appendChild(top);
              if (s.summary) row.appendChild(mkEl("span", "ops-muted", s.summary));
              if (s.detail_log) {
                const det = document.createElement("details");
                const sum = mkEl("summary", "ops-muted", "실행 로그 보기");
                sum.style.cursor = "pointer";
                const pre = mkEl("pre", "ops-mono", s.detail_log);
                pre.style.fontSize = "11px";
                pre.style.whiteSpace = "pre-wrap";
                pre.style.margin = "4px 0 0";
                det.appendChild(sum);
                det.appendChild(pre);
                row.appendChild(det);
              }
              list.appendChild(row);
            });
            card.appendChild(list);
          }

          if (active && job.cancel_url) {
            const act = mkEl("div", "toolbar-inline");
            act.style.gap = "8px";
            const cancelBtn = mkEl("button", "cs-btn cs-btn-sm", "작업 중지");
            cancelBtn.type = "button";
            cancelBtn.addEventListener("click", async () => {
              cancelBtn.disabled = true;
              try {
                await fetch(job.cancel_url, { method: "POST", credentials: "same-origin" });
                await pollJobs();
              } finally {
                cancelBtn.disabled = false;
              }
            });
            act.appendChild(cancelBtn);
            card.appendChild(act);
          }
          bodyEl.appendChild(card);
        });
      }

      if (footEl) {
        footEl.textContent = "";
        const link = mkEl("a", "cs-btn cs-btn-sm", "운영 · 배포 관리에서 보기 →");
        link.href = "/operations/provision";
        footEl.appendChild(link);
      }
    }

    function openJobMonitorDrawer() {
      const { scrim, drawer } = ensureFloatDrawer();
      drawerOpenForJobs = true;
      if (scrim) scrim.hidden = false;
      drawer.hidden = false;
      renderJobDrawerContents();
      const closeBtn = document.getElementById("fdaiFloatDrawerClose");
      if (closeBtn) {
        closeBtn.addEventListener("click", () => { drawerOpenForJobs = false; }, { once: true });
      }
      if (scrim) {
        scrim.addEventListener("click", () => { drawerOpenForJobs = false; }, { once: true });
      }
    }

    function syncTickTimer() {
      const hasActive = latestJobs.some((j) => isActiveStatus(j.status));
      if (hasActive && !tickTimer) {
        tickTimer = setInterval(() => {
          renderPill();
          if (drawerOpenForJobs) renderJobDrawerContents();
        }, 1000);
      } else if (!hasActive && tickTimer) {
        clearInterval(tickTimer);
        tickTimer = null;
      }
    }

    async function pollJobs() {
      if (pollTimer) { clearTimeout(pollTimer); pollTimer = null; }
      try {
        const res = await fetch("/api/v4/operations/jobs/active", { credentials: "same-origin" });
        if (res.ok) {
          const data = await res.json();
          const jobs = Array.isArray(data.jobs) ? data.jobs : [];
          jobs.forEach((j) => {
            const key = j.job_id || j.cluster_ref;
            if (!key) return;
            const prev = prevStatusById.get(key);
            if (prev && isActiveStatus(prev) && !isActiveStatus(j.status)) {
              showCompletionToast(j);
            }
            prevStatusById.set(key, j.status);
          });
          latestJobs = jobs;
          renderPill();
          renderJobDrawerContents();
          syncTickTimer();
        }
      } catch (_e) {
        // silent retry on transient network error
      }
      const nextDelay = latestJobs.some((j) => isActiveStatus(j.status)) ? 2000 : 15000;
      pollTimer = setTimeout(pollJobs, nextDelay);
    }

    pill.addEventListener("click", openJobMonitorDrawer);
    window.fdaiOpenJobDrawer = openJobMonitorDrawer;
    window.addEventListener("fdai:job-started", () => { pollJobs(); });
    pollJobs();
  }

  renderTopbar();
  initGlobalAsyncJobMonitor();
  renderRailAndExplorer();
  renderChatSidebar();
  wirePageInteractions();
  initFloatingInspectors();
  initCollapsibleLeftRails();
  window.fdaiV4Table.initAll();
  initCrispSvgScaleGuard();
  initDiagramCanvasUx();
  initUltraFastTooltips();
  initChartDrilldown();
  closeSidebarAndDrawersOnNav();
  ensureAccessibilityInvariants();
  initViewportFitDisclosures();
  initResponsiveChartEngine();
  initOntologyInstanceSearch();
  initArchitectureResourceSearch();
  initForensicDataLineage();
  // Raise clicked SVG graph nodes or scatter points AFTER click dispatch completes.
  // Doing appendChild during pointerdown detaches the node before mousedown and swallows the click!
  document.addEventListener("click", (ev) => {
    if (!(ev.target instanceof Element)) return;
    const svgTarget = ev.target.closest("g.graph-node, circle.scatter-pt");
    if (!svgTarget) return;
    window.requestAnimationFrame(() => {
      if (svgTarget.isConnected && svgTarget.parentNode && svgTarget.parentNode.lastElementChild !== svgTarget) {
        try { svgTarget.parentNode.appendChild(svgTarget); } catch (_e) { if (window.__fdaiReportDiag) window.__fdaiReportDiag("shell", _e); }
      }
    });
  });
  /* ==========================================================================
     Shared Calm Slate Syntax Highlighter & Code Block Component (Component-First)
     Pure DOM API (createElement + textContent only; zero innerHTML).
     ========================================================================== */
  const FDAI_HL_MAX_CHARS = 32000;
  const FDAI_HL_WORD = /[\w\uAC00-\uD7A3]/;

  function fdaiScanTokens(text, rules) {
    const out = [];
    const push = (type, value) => {
      if (!value) return;
      const last = out[out.length - 1];
      if (!type && last && !last[0]) last[1] += value;
      else out.push([type, value]);
    };
    const len = text.length;
    let pos = 0;
    while (pos < len) {
      let consumed = 0;
      for (let r = 0; r < rules.length && !consumed; r += 1) {
        const re = rules[r][0];
        re.lastIndex = pos;
        const m = re.exec(text);
        if (!m || !m[0]) continue;
        const kind = rules[r][1];
        const res = typeof kind === "function" ? kind(m, text, pos) : kind;
        if (res === null) continue;
        if (Array.isArray(res)) res.forEach((part) => push(part[0], part[1]));
        else push(res, m[0]);
        consumed = m[0].length;
      }
      if (!consumed) {
        push("", text[pos]);
        consumed = 1;
      }
      pos += consumed;
    }
    return out;
  }

  const FDAI_IQL_KW = new Set(["sort", "where", "limit", "project", "and", "or", "not", "in", "by"]);
  const FDAI_SQL_LIT = new Set(["TRUE", "FALSE", "NULL"]);
  const FDAI_SQL_KW = new Set(
    (
      "SELECT FROM WHERE AND OR NOT IN IS AS ON JOIN LEFT RIGHT INNER OUTER FULL CROSS GROUP BY ORDER HAVING " +
      "LIMIT OFFSET ASC DESC DISTINCT CASE WHEN THEN ELSE END LIKE ILIKE ESCAPE BETWEEN EXISTS UNION ALL WITH " +
      "FILTER OVER PARTITION AT TIME ZONE INTERVAL NULLS FIRST LAST LATERAL USING VALUES"
    ).split(" ")
  );
  const FDAI_BICEP_KW = new Set(
    "param var resource module output targetScope existing metadata type import func for in if true false null".split(" ")
  );
  const FDAI_HCL_KW = new Set(
    "resource data variable output locals module provider terraform backend lifecycle dynamic for_each count depends_on true false null".split(" ")
  );
  const FDAI_REGO_KW = new Set(
    "package import default allow deny violation warn if contains in every some as with not else true false null".split(" ")
  );
  const FDAI_BASH_KW = new Set(
    "if then else elif fi for do done while case esac function export local set unset echo printf return exit true false".split(" ")
  );
  const FDAI_CODE_KW = new Set(
    "fn pub struct enum impl trait match let mut const use mod async await return if else for while loop in true false None Some Ok Err function var class import from export def pass raise try except finally with as yield lambda".split(" ")
  );

  const FDAI_HL_RULES = {
    iql: [
      [/\s+/y, ""],
      [/(?:#|\/\/|--)[^\n]*/y, "com"],
      [/'(?:[^'\\\n]|\\.)*'?|"(?:[^"\\\n]|\\.)*"?/y, "str"],
      [/[A-Za-z_][\w.]*/y, (m) => {
        const w = m[0].toLowerCase();
        if (FDAI_IQL_KW.has(w)) return "kw";
        if (w === "asc" || w === "desc") return "dir";
        if (w === "true" || w === "false" || w === "null") return "bool";
        return "field";
      }],
      [/\d+(?:\.\d+)?/y, "num"],
      [/\|/y, "pipe"],
      [/==|!=|>=|<=|=~|!~|~|>|<|=/y, "op"],
      [/[(),*]/y, "punct"],
    ],
    sql: [
      [/\s+/y, ""],
      [/--[^\n]*|\/\*[\s\S]*?(?:\*\/|$)/y, "com"],
      [/'(?:[^']|'')*'?/y, "str"],
      [/"(?:[^"]|"")*"?/y, "ident"],
      [/[A-Za-z_][\w$]*/y, (m, text, pos) => {
        const up = m[0].toUpperCase();
        if (FDAI_SQL_LIT.has(up)) return "bool";
        if (FDAI_SQL_KW.has(up)) return "kw";
        return text[pos + m[0].length] === "(" ? "fn" : "ident";
      }],
      [/\d+(?:\.\d+)?/y, "num"],
      [/->>|->|::|<>|!=|>=|<=|\|\||[=<>+\-*\/%]/y, "op"],
      [/[(),.;]/y, "punct"],
    ],
    json: [
      [/\s+/y, ""],
      [/"(?:[^"\\\n]|\\.)*"?/y, (m, text, pos) => (/^\s*:/.test(text.slice(pos + m[0].length, pos + m[0].length + 16)) ? "key" : "str")],
      [/-?\d+(?:\.\d+)?(?:[eE][+-]?\d+)?/y, "num"],
      [/(?:true|false|null)\b/y, "bool"],
      [/[{}\[\]:,]/y, "punct"],
    ],
    toml: [
      [/\s+/y, ""],
      [/#[^\n]*/y, "com"],
      [/"""[\s\S]*?(?:"""|$)|'''[\s\S]*?(?:'''|$)/y, "str"],
      [/"(?:[^"\\\n]|\\.)*"?|'[^'\n]*'?/y, (m, text, pos) =>
        (/^\s*=/.test(text.slice(pos + m[0].length)) ? "key" : "str")],
      [/^\[\[?[^\]\n]+\]\]?/my, "head"],
      [/[A-Za-z0-9_.-]+(?=\s*=)/y, "key"],
      [/(?:true|false)\b/y, "bool"],
      [/[+-]?\d[\d_]*(?:\.\d[\d_]*)?(?:[eE][+-]?\d[\d_]*)?/y, "num"],
      [/=/y, "op"],
      [/[{}[\],.]/y, "punct"],
    ],
    bicep: [
      [/\s+/y, ""],
      [/\/\/[^\n]*|\/\*[\s\S]*?(?:\*\/|$)/y, "com"],
      [/@[A-Za-z_][\w.]*/y, "fn"],
      [/'(?:[^'\\\n]|\\.)*'?|"(?:[^"\\\n]|\\.)*"?/y, "str"],
      [/[A-Za-z_][\w-]*/y, (m, text, pos) => {
        if (FDAI_BICEP_KW.has(m[0])) return m[0] === "true" || m[0] === "false" || m[0] === "null" ? "bool" : "kw";
        const after = text.slice(pos + m[0].length, pos + m[0].length + 12);
        if (/^\s*:/.test(after)) return "field";
        if (text[pos + m[0].length] === "(") return "fn";
        return "ident";
      }],
      [/-?\d+(?:\.\d+)?/y, "num"],
      [/=>|==|!=|>=|<=|[=?:+\-*]/y, "op"],
      [/[{}\[\](),.:]/y, "punct"],
    ],
    hcl: [
      [/\s+/y, ""],
      [/(?:#|\/\/)[^\n]*|\/\*[\s\S]*?(?:\*\/|$)/y, "com"],
      [/"(?:[^"\\\n]|\\.)*"?/y, "str"],
      [/[A-Za-z_][\w-]*/y, (m, text, pos) => {
        if (FDAI_HCL_KW.has(m[0])) return m[0] === "true" || m[0] === "false" || m[0] === "null" ? "bool" : "kw";
        const after = text.slice(pos + m[0].length, pos + m[0].length + 12);
        if (/^\s*=/.test(after)) return "field";
        if (text[pos + m[0].length] === "(") return "fn";
        return "ident";
      }],
      [/-?\d+(?:\.\d+)?/y, "num"],
      [/=>|==|!=|>=|<=|[=?:+\-*]/y, "op"],
      [/[{}\[\](),.:]/y, "punct"],
    ],
    yaml: [
      [/[ \t]+|\n/y, ""],
      [/#[^\n]*/y, "com"],
      [/^(\s*)(-\s+)/my, (m) => [["", m[1]], ["bullet", m[2]]]],
      [/([A-Za-z0-9_.\-/]+)(:)([ \t]|$)/y, (m) => [["key", m[1]], ["punct", m[2]], ["", m[3]]]],
      [/"(?:[^"\\\n]|\\.)*"?|'(?:[^'\\\n]|\\.)*'?/y, "str"],
      [/\b(?:true|false|null|yes|no)\b/yi, "bool"],
      [/-?\d+(?:\.\d+)?%?/y, "num"],
      [/[{}\[\],|>]/y, "punct"],
    ],
    bash: [
      [/\s+/y, ""],
      [/#[^\n]*/y, "com"],
      [/"(?:[^"\\\n]|\\.)*"?|'(?:[^'\\\n]|\\.)*'?/y, "str"],
      [/\$\{[^}\n]+\}|\$[A-Za-z_]\w*/y, "field"],
      [/--?[A-Za-z0-9][\w-]*/y, "op"],
      [/\b(?:az|kubectl|helm|terraform|bicep|curl|jq|git|cargo|docker|gh)\b/y, "fn"],
      [/[A-Za-z_][\w-]*/y, (m) => (FDAI_BASH_KW.has(m[0]) ? "kw" : "ident")],
      [/\d+(?:\.\d+)?/y, "num"],
      [/&&|\|\||>>|>|<|\||=/y, "op"],
      [/[();\[\]{}\\]/y, "punct"],
    ],
    rego: [
      [/\s+/y, ""],
      [/#[^\n]*/y, "com"],
      [/"(?:[^"\\\n]|\\.)*"?|`[^`\n]*`?/y, "str"],
      [/[A-Za-z_][\w.]*/y, (m, text, pos) => {
        if (FDAI_REGO_KW.has(m[0])) return m[0] === "true" || m[0] === "false" || m[0] === "null" ? "bool" : "kw";
        if (text[pos + m[0].length] === "(") return "fn";
        return "field";
      }],
      [/-?\d+(?:\.\d+)?/y, "num"],
      [/:=|==|!=|>=|<=|[=<>+\-*\/]/y, "op"],
      [/[{}\[\](),.;]/y, "punct"],
    ],
    code: [
      [/\s+/y, ""],
      [/(?:\/\/|#)[^\n]*|\/\*[\s\S]*?(?:\*\/|$)/y, "com"],
      [/"(?:[^"\\\n]|\\.)*"?|'(?:[^'\\\n]|\\.)*'?|`(?:[^`\\\n]|\\.)*`?/y, "str"],
      [/[A-Za-z_]\w*/y, (m, text, pos) => {
        if (FDAI_CODE_KW.has(m[0])) return "kw";
        if (text[pos + m[0].length] === "(") return "fn";
        return "ident";
      }],
      [/-?\d+(?:\.\d+)?/y, "num"],
      [/=>|->|::|==|!=|>=|<=|&&|\|\||[=<>+\-*\/!&|]/y, "op"],
      [/[{}\[\](),.;:]/y, "punct"],
    ],
  };

  function fdaiTokenizeDiff(text) {
    const out = [];
    const lines = text.split("\n");
    lines.forEach((line, idx) => {
      if (line.startsWith("+++") || line.startsWith("---") || line.startsWith("@@")) out.push(["head", line]);
      else if (line.startsWith("+")) out.push(["add", line]);
      else if (line.startsWith("-")) out.push(["del", line]);
      else out.push(["", line]);
      if (idx < lines.length - 1) out.push(["", "\n"]);
    });
    return out;
  }

  function fdaiTokenizePrompt(text) {
    const notMidWord = (type) => (m, src, pos) => (pos > 0 && FDAI_HL_WORD.test(src[pos - 1]) ? null : type);
    const inlineRules = [
      [/\s+/y, ""],
      [/`[^`\n]+`/y, "code"],
      [/\[\d{1,3}\]/y, "num"],
      [/"[^"\n]{1,160}"|'[^'\n]{1,160}'/y, notMidWord("str")],
      [/([A-Za-z_][\w.\-]*)(=)([^\s,;)\]]*)/y, (m) => [["key", m[1]], ["op", m[2]], ["val", m[3]]]],
      [/\/[A-Za-z][\w.\-]*(?:\/[\w.\-{}:]+)*\/?/y, notMidWord("path")],
      [/[A-Za-z][A-Za-z0-9]*(?:[_.][A-Za-z0-9]+)+/y, "code"],
      [/\d+(?:[.,]\d+)*%?/y, "num"],
      [/[A-Za-z0-9_\uAC00-\uD7A3]+/y, ""],
    ];
    const out = [];
    const lines = text.split("\n");
    lines.forEach((line, idx) => {
      let rest = line;
      let m = rest.match(/^(\s*)(\[(?!\d+\])[^\]\n]{1,80}\])/);
      if (m) {
        if (m[1]) out.push(["", m[1]]);
        out.push(["head", m[2]]);
        rest = rest.slice(m[0].length);
      } else if ((m = rest.match(/^(\s*)(#{1,6}\s.*)$/))) {
        if (m[1]) out.push(["", m[1]]);
        out.push(["head", m[2]]);
        rest = "";
      } else if ((m = rest.match(/^(\s*)([-*\u2022]|\d{1,2}[.)])(\s+)/))) {
        if (m[1]) out.push(["", m[1]]);
        out.push(["bullet", m[2]]);
        out.push(["", m[3]]);
        rest = rest.slice(m[0].length);
      }
      if (rest) {
        const lead = rest.match(/^([^\s:=\[`'"\/][^:=\n]{0,27}):(?=\s|$)/);
        if (lead) {
          out.push(["key", lead[1]]);
          out.push(["punct", ":"]);
          rest = rest.slice(lead[0].length);
        }
        fdaiScanTokens(rest, inlineRules).forEach((tok) => out.push(tok));
      }
      if (idx < lines.length - 1) out.push(["", "\n"]);
    });
    return out;
  }

  function fdaiResolveCodeLang(hint, text) {
    const h = String(hint || "").trim().toLowerCase();
    if (h === "iql" || h === "kql") return { key: "iql", label: h.toUpperCase() };
    if (/^(sql|psql|pgsql|postgres|postgresql)$/.test(h)) return { key: "sql", label: "SQL" };
    if (/^(json|jsonc|json5)$/.test(h)) return { key: "json", label: "JSON" };
    if (/^(toml|cargo)$/.test(h)) return { key: "toml", label: "TOML" };
    if (h === "prompt") return { key: "prompt", label: "PROMPT" };
    if (h === "bicep") return { key: "bicep", label: "BICEP" };
    if (/^(tf|hcl|terraform)$/.test(h)) return { key: "hcl", label: "TERRAFORM" };
    if (/^(yml|yaml)$/.test(h)) return { key: "yaml", label: "YAML" };
    if (/^(sh|bash|zsh|shell|cli|az)$/.test(h)) return { key: "bash", label: "BASH" };
    if (h === "rego") return { key: "rego", label: "REGO" };
    if (h === "diff" || h === "patch") return { key: "diff", label: "DIFF" };
    if (/^(rs|rust)$/.test(h)) return { key: "rust", label: "RUST" };
    if (/^(js|ts|jsx|tsx|javascript|typescript)$/.test(h)) return { key: "js", label: h.toUpperCase() };
    if (/^(py|python)$/.test(h)) return { key: "py", label: "PYTHON" };
    if (h && h !== "code" && h !== "text" && h !== "txt" && h !== "plain") {
      return { key: "plain", label: h.slice(0, 14).toUpperCase() };
    }
    const head = String(text || "").trimStart().slice(0, 4000);
    const body = head.replace(/^(?:\s*(?:#|\/\/)[^\n]*(?:\n|$))+/u, "").trimStart();
    const probe = body || head;
    if (/^(?:\+\+\+|---|@@\s)/m.test(head)) return { key: "diff", label: "DIFF" };
    if (/^[{\[]/.test(probe) && /"\s*:|^\[\s*[\[{"\d\]]/.test(probe)) return { key: "json", label: "JSON" };
    if (/^\s*#\s*METADATA\b/m.test(head) && (/^\s*package\s+[a-z0-9_.]+/m.test(head) || /^\s*import\s+rego\.v1\b/m.test(head))) return { key: "rego", label: "REGO" };
    if (/^\s*package\s+[a-z0-9_.]+/m.test(head) && (/\b(?:allow|deny|violation|findings?|default|import\s+rego\.v1|contains|if)\b/.test(head) || /:=/m.test(probe))) return { key: "rego", label: "REGO" };
    if (/^\s*(?:resource|param|targetScope)\s+[A-Za-z_][\w]*\s+'/m.test(probe)) return { key: "bicep", label: "BICEP" };
    if (/^\s*(?:resource|data|variable|terraform|provider|module)\s+"[^"]+"/m.test(probe)) return { key: "hcl", label: "TERRAFORM" };
    if (/^(?:select|with|explain)\b/i.test(probe)) return { key: "sql", label: "SQL" };
    if (/(?:^|\n)\s*(?:\$\s+)?(?:az|kubectl|helm|terraform|curl|gh|cargo)\s+/m.test(probe)) return { key: "bash", label: "BASH" };
    if (/(==|!=)\s*['"\w]|\|\s*sort\b/.test(probe)) return { key: "iql", label: "IQL" };
    if (/^[A-Za-z0-9_.-]+:\s*(?:\S|\n\s+)/m.test(probe) && !/[{};]/.test(probe.slice(0, 220))) return { key: "yaml", label: "YAML" };
    if (/^\s*(?:pub\s+)?(?:fn|struct|enum|impl)\b/m.test(probe)) return { key: "rust", label: "RUST" };
    if (/(?:^|\n)\s*[A-Za-z_][\w.-]*=\S+/.test(probe) || /^(?:NAME\s+READY|namespace\/|serviceaccount\/|Success!)/m.test(probe)) return { key: "prompt", label: "LOG" };
    return { key: "plain", label: "CODE" };
  }

  function fdaiTokenizeByLang(text, langKey) {
    if (langKey === "diff") return fdaiTokenizeDiff(text);
    if (langKey === "prompt") return fdaiTokenizePrompt(text);
    if (langKey === "rust" || langKey === "js" || langKey === "py") return fdaiScanTokens(text, FDAI_HL_RULES.code);
    const rules = FDAI_HL_RULES[langKey];
    if (!rules) return null;
    return fdaiScanTokens(text, rules);
  }

  function fdaiPaintHighlight(codeEl, text, langHint) {
    if (!codeEl) return { key: "plain", label: "CODE" };
    const src = String(text ?? "");
    const resolved = fdaiResolveCodeLang(langHint, src);
    if (src.length > FDAI_HL_MAX_CHARS) {
      codeEl.textContent = src;
      return resolved;
    }
    const tokens = fdaiTokenizeByLang(src, resolved.key);
    if (!tokens) {
      codeEl.textContent = src;
      return resolved;
    }
    const frag = document.createDocumentFragment();
    let plain = "";
    const flush = () => {
      if (!plain) return;
      frag.appendChild(document.createTextNode(plain));
      plain = "";
    };
    tokens.forEach((tok) => {
      if (!tok[0]) {
        plain += tok[1];
        return;
      }
      flush();
      const span = document.createElement("span");
      span.className = `hl-${tok[0]}`;
      span.textContent = tok[1];
      frag.appendChild(span);
    });
    flush();
    codeEl.replaceChildren(frag);
    return resolved;
  }

  function fdaiCreateCodeBlock(text, langHint, opts) {
    const o = opts && typeof opts === "object" ? opts : {};
    const src = String(text ?? "");
    const resolved = fdaiResolveCodeLang(langHint, src);

    const wrap = document.createElement("div");
    wrap.className = "cs-code-block";
    wrap.setAttribute("data-lang", resolved.key);

    const head = document.createElement("div");
    head.className = "cs-code-head";
    const left = document.createElement("div");
    left.className = "cs-code-head-left";

    const badge = document.createElement("span");
    badge.className = "ed-lang";
    badge.setAttribute("data-lang", resolved.key);
    badge.textContent = resolved.label;
    left.appendChild(badge);

    if (o.title) {
      const title = document.createElement("span");
      title.className = "cs-code-title";
      title.textContent = String(o.title);
      left.appendChild(title);
    }
    head.appendChild(left);

    if (o.copyable !== false) {
      const copyBtn = document.createElement("button");
      copyBtn.type = "button";
      copyBtn.className = "cs-btn cs-btn-sm cs-code-copy";
      copyBtn.textContent = "복사";
      copyBtn.setAttribute("aria-label", `${o.title || resolved.label} 코드 복사`);
      copyBtn.addEventListener("click", async (ev) => {
        ev.stopPropagation();
        try {
          if (navigator.clipboard && typeof navigator.clipboard.writeText === "function") {
            await navigator.clipboard.writeText(src);
          }
          copyBtn.textContent = "복사됨 ✓";
          window.setTimeout(() => { copyBtn.textContent = "복사"; }, 1400);
        } catch (_e) {
          copyBtn.textContent = "복사 실패";
          window.setTimeout(() => { copyBtn.textContent = "복사"; }, 1400);
        }
      });
      head.appendChild(copyBtn);
    }

    const pre = document.createElement("pre");
    pre.className = "cs-code-pre ed-hl";
    if (o.maxHeight) pre.style.maxHeight = String(o.maxHeight);
    const code = document.createElement("code");
    fdaiPaintHighlight(code, src, resolved.key);
    pre.appendChild(code);

    wrap.append(head, pre);
    return wrap;
  }

  function fdaiEnhanceCodeBlocks(root) {
    const scope = root instanceof Element || root instanceof Document ? root : document;
    scope.querySelectorAll("pre.adv-code-box, pre[data-code-lang], pre.cs-code-enhance").forEach((pre) => {
      if (pre.dataset.hlDone === "1") return;
      const src = pre.textContent || "";
      if (!src.trim()) return;
      const hint = pre.getAttribute("data-code-lang") || "";
      const title = pre.getAttribute("data-code-title") || "";
      const block = fdaiCreateCodeBlock(src, hint, { title });
      block.querySelector("pre").dataset.hlDone = "1";
      pre.replaceWith(block);
    });
  }

  function fdaiRenderInlineCodeText(targetEl, rawText) {
    if (!(targetEl instanceof Element)) return;
    const text = String(rawText ?? "");
    const frag = document.createDocumentFragment();
    const re = /`([^`\n]+)`/g;
    let last = 0;
    let m;
    while ((m = re.exec(text)) !== null) {
      if (m.index > last) frag.appendChild(document.createTextNode(text.slice(last, m.index)));
      const code = document.createElement("code");
      code.className = "cs-inline-code";
      code.textContent = m[1];
      frag.appendChild(code);
      last = m.index + m[0].length;
    }
    if (last < text.length) frag.appendChild(document.createTextNode(text.slice(last)));
    targetEl.replaceChildren(frag);
  }

  window.fdaiCodeHighlight = {
    resolveLang: fdaiResolveCodeLang,
    paint: fdaiPaintHighlight,
    createBlock: fdaiCreateCodeBlock,
    enhanceAll: fdaiEnhanceCodeBlocks,
    renderInlineCode: fdaiRenderInlineCodeText,
  };
  window.fdaiRenderInlineCodeText = fdaiRenderInlineCodeText;

  window.fdaiOpenChatWithPrompt = function fdaiOpenChatWithPrompt(promptText) {
    const clean = String(promptText || "").trim();
    const trigger = document.getElementById("fdaiChatTrigger") || document.querySelector("[data-open-chat-context]");
    if (typeof toggleChatSidebar === "function" && document.getElementById("chatInput")) {
      toggleChatSidebar(true);
      window.setTimeout(() => {
        const input = document.getElementById("chatInput") || document.querySelector("textarea[data-chat-input]");
        if (input) {
          if (clean) input.value = clean;
          input.dispatchEvent(new Event("input", { bubbles: true }));
          input.focus();
        }
      }, 90);
      return true;
    }
    if (trigger) {
      trigger.click();
      window.setTimeout(() => {
        const input = document.getElementById("chatInput") || document.querySelector("textarea[data-chat-input]");
        if (input) {
          if (clean) input.value = clean;
          input.dispatchEvent(new Event("input", { bubbles: true }));
          input.focus();
        }
      }, 120);
      return true;
    }
    location.href = clean ? `/chat?prompt=${encodeURIComponent(clean)}` : "/chat";
    return false;
  };

  window.activatePanel = activatePanel;
  if (STENCIL_ACTIVE) {
    document.querySelectorAll(".panel-view[data-panel-id]").forEach((el) => {
      const pid = el.getAttribute("data-panel-id");
      if (pid && !isStencilPanelEnabled(pid)) el.hidden = true;
    });
    document.querySelectorAll("[data-tab], [data-panel], [data-target-panel]").forEach((el) => {
      const pid = el.getAttribute("data-tab") || el.getAttribute("data-panel") || el.getAttribute("data-target-panel");
      if (pid && !isStencilPanelEnabled(pid)) el.hidden = true;
    });
  }
  const initialPanel = panelFromLocation();
  if (initialPanel && isStencilPanelEnabled(initialPanel) && document.querySelector(`.panel-view[data-panel-id="${initialPanel}"]`)) {
    navigatePanel(initialPanel, true);
  } else {
    const first = Array.from(document.querySelectorAll(".panel-view[data-panel-id]"))
      .find((el) => isStencilPanelEnabled(el.getAttribute("data-panel-id")));
    if (first) navigatePanel(first.getAttribute("data-panel-id"), true);
  }
  fdaiEnhanceCodeBlocks(document);

  /* === FDAI Console v4 Global 112-Upgrade Suite (C100-007..016) === */
  (() => {
    const tUi = (ko, en) => (window.fdaiV4I18n && typeof window.fdaiV4I18n.t === "function" ? window.fdaiV4I18n.t(ko, en) : ko);

    // Fallback diagnostic ring buffer if shell loads before live.js
    if (typeof window.__fdaiReportDiag !== "function") {
      const ring = (window.__fdaiLastLiveErrors = window.__fdaiLastLiveErrors || []);
      window.__fdaiReportDiag = function (scope, err) {
        try {
          const msg = err && typeof err === "object" && err.message ? String(err.message) : String(err || "unknown");
          ring.push({ ts: new Date().toISOString(), scope: String(scope || "shell"), message: msg.slice(0, 240) });
          if (ring.length > 20) ring.shift();
        } catch (_e) { if (window.__fdaiReportDiag) window.__fdaiReportDiag("shell", _e); }
      };
    }

    // C100-011: Record recent visited panels in sessionStorage (max 5)
    const recordRecentPanel = (pid) => {
      if (!pid || typeof pid !== "string") return;
      try {
        const key = "fdai_recent_panels_v1";
        const prev = JSON.parse(sessionStorage.getItem(key) || "[]");
        const next = [pid, ...(Array.isArray(prev) ? prev.filter((x) => x !== pid && typeof x === "string") : [])].slice(0, 5);
        sessionStorage.setItem(key, JSON.stringify(next));
      } catch (err) {
        window.__fdaiReportDiag("recent-panels", err);
      }
    };
    recordRecentPanel(panelFromLocation());
    window.addEventListener("fdai:panel-change", (ev) => {
      const pid = ev && ev.detail && ev.detail.panelId;
      if (pid) recordRecentPanel(pid);
    });

    // C100-016: Skip to main content accessibility link
    if (!document.getElementById("fdaiSkipMainLink")) {
      const mainEl = document.getElementById("fdaiMain");
      if (mainEl) {
        if (!mainEl.hasAttribute("tabindex")) mainEl.setAttribute("tabindex", "-1");
        const skip = document.createElement("a");
        skip.id = "fdaiSkipMainLink";
        skip.className = "fdai-skip-link";
        skip.href = "#fdaiMain";
        skip.textContent = tUi("본문으로 바로가기", "Skip to main content");
        document.body.insertBefore(skip, document.body.firstChild);
      }
    }

    // C100-015: Accessible global toast helper with duplicate debounce
    let lastToastMsg = "";
    let lastToastAt = 0;
    const origToast = typeof window.fdaiToast === "function" ? window.fdaiToast : null;
    window.fdaiToast = function fdaiAccessibleToast(msg) {
      const text = String(msg || "").trim();
      if (!text) return;
      const now = Date.now();
      if (text === lastToastMsg && (now - lastToastAt) < 800) return;
      lastToastMsg = text;
      lastToastAt = now;
      if (origToast) {
        origToast(text);
      } else {
        let el = document.getElementById("fdaiToast");
        if (!el) {
          el = document.createElement("div");
          el.id = "fdaiToast";
          el.className = "cs-toast";
          document.body.appendChild(el);
        }
        el.textContent = text;
        el.classList.add("show");
        window.setTimeout(() => el.classList.remove("show"), 3200);
      }
      const toastEl = document.getElementById("fdaiToast");
      if (toastEl) {
        toastEl.setAttribute("role", "status");
        toastEl.setAttribute("aria-live", "polite");
      }
    };

    // C100-013: FdaiUrlState.copyCanonicalLink() helper
    if (window.FdaiUrlState && typeof window.FdaiUrlState.copyCanonicalLink !== "function") {
      window.FdaiUrlState.copyCanonicalLink = async function copyCanonicalLink(extraPatch) {
        try {
          const url = new URL(location.href);
          if (extraPatch && typeof extraPatch === "object") {
            Object.entries(extraPatch).forEach(([k, v]) => {
              if (v === null || v === undefined || v === "") url.searchParams.delete(k);
              else url.searchParams.set(k, String(v));
            });
          }
          const finalUrl = url.toString();
          if (navigator.clipboard && typeof navigator.clipboard.writeText === "function") {
            await navigator.clipboard.writeText(finalUrl);
          }
          window.fdaiToast(tUi("현재 화면 딥링크가 복사되었습니다.", "Deep link copied to clipboard."));
          return finalUrl;
        } catch (err) {
          window.__fdaiReportDiag("copy-link", err);
          return location.href;
        }
      };
    }

    // C100-014: Safe CSV Export utility with UTF-8 BOM & Formula Injection defense
    const sanitizeCsvCell = (raw) => {
      let s = String(raw == null ? "" : raw).replace(/\r?\n/g, " ").trim();
      if (/^[=+\-@\t\r]/.test(s)) s = "'" + s;
      if (/[",]/.test(s)) s = '"' + s.replace(/"/g, '""') + '"';
      return s;
    };
    window.fdaiExportTableCsv = function fdaiExportTableCsv(tableOrRows, filename) {
      try {
        const lines = [];
        if (Array.isArray(tableOrRows)) {
          tableOrRows.forEach((row) => {
            if (Array.isArray(row)) lines.push(row.map(sanitizeCsvCell).join(","));
          });
        } else {
          const tableEl = typeof tableOrRows === "string" ? document.querySelector(tableOrRows) : tableOrRows;
          if (!tableEl) return false;
          tableEl.querySelectorAll("tr").forEach((tr) => {
            if (tr.hidden || tr.style.display === "none") return;
            const cells = Array.from(tr.querySelectorAll("th, td"))
              .filter((c) => !c.hasAttribute("data-csv-skip"))
              .map((c) => sanitizeCsvCell(c.textContent || ""));
            if (cells.length) lines.push(cells.join(","));
          });
        }
        if (!lines.length) {
          window.fdaiToast(tUi("내보낼 데이터가 없습니다.", "No rows available to export."));
          return false;
        }
        const blob = new Blob(["\uFEFF" + lines.join("\r\n")], { type: "text/csv;charset=utf-8;" });
        const href = URL.createObjectURL(blob);
        const a = document.createElement("a");
        a.href = href;
        a.download = String(filename || "fdai-export.csv").replace(/[^a-zA-Z0-9._-]/g, "_");
        document.body.appendChild(a);
        a.click();
        a.remove();
        window.setTimeout(() => URL.revokeObjectURL(href), 2000);
        window.fdaiToast(tUi("CSV 파일을 내보냈습니다.", "CSV exported."));
        return true;
      } catch (err) {
        window.__fdaiReportDiag("csv-export", err);
        return false;
      }
    };

    // C100-009: Network offline/online resilience banner
    let connBanner = null;
    const ensureConnBanner = () => {
      if (connBanner) return connBanner;
      connBanner = document.createElement("div");
      connBanner.id = "fdaiConnBanner";
      connBanner.className = "fdai-conn-banner";
      connBanner.setAttribute("role", "status");
      connBanner.setAttribute("aria-live", "polite");
      connBanner.hidden = true;
      const left = document.createElement("div");
      left.className = "fdai-conn-banner-left";
      const dot = document.createElement("span");
      dot.className = "cs-dot";
      dot.setAttribute("aria-hidden", "true");
      const text = document.createElement("span");
      text.id = "fdaiConnBannerText";
      text.textContent = tUi("네트워크 연결이 일시적으로 끊겼습니다. 복구되면 자동으로 재연결됩니다.", "Network connection lost. Reconnecting automatically once restored.");
      left.append(dot, text);
      const retryBtn = document.createElement("button");
      retryBtn.type = "button";
      retryBtn.className = "cs-btn cs-btn-sm";
      retryBtn.textContent = tUi("지금 다시 연결", "Reconnect now");
      retryBtn.addEventListener("click", () => {
        window.dispatchEvent(new CustomEvent("fdai:visibility-sync", { detail: { reason: "manual-reconnect" } }));
        fetch("/healthz", { cache: "no-store" })
          .then((r) => {
            if (r.ok) {
              connBanner.hidden = true;
              window.fdaiToast(tUi("콘솔 서버에 다시 연결되었습니다.", "Reconnected to console server."));
            }
          })
          .catch((err) => window.__fdaiReportDiag("reconnect", err));
      });
      connBanner.append(left, retryBtn);
      const topbar = document.getElementById("fdaiTopbar");
      if (topbar && topbar.parentElement) {
        topbar.insertAdjacentElement("afterend", connBanner);
      } else {
        document.body.insertBefore(connBanner, document.body.firstChild);
      }
      return connBanner;
    };
    window.addEventListener("offline", () => {
      const b = ensureConnBanner();
      b.hidden = false;
    });
    window.addEventListener("online", () => {
      if (connBanner) connBanner.hidden = true;
      window.dispatchEvent(new CustomEvent("fdai:visibility-sync", { detail: { reason: "online" } }));
    });

    // C100-010: Tab visibility sleep/resume sync
    document.addEventListener("visibilitychange", () => {
      if (document.visibilityState === "visible") {
        window.dispatchEvent(new CustomEvent("fdai:visibility-sync", { detail: { reason: "tab-visible" } }));
      }
    });

    // C100-012: the shared drawer focus trap and trigger focus restoration live in one place:
    // FdaiDetailPanelKit.trapTabKey (document keydown) plus openDrawerFrom/closeDrawer. A second
    // observer here used to move the initial focus off the close button and re-focus a hidden one.

    // C100-007 & C100-008: Keyboard shortcuts modal (?) & Vim-style 2-key jump (g + o/p/a/v/e/s/l)
    let kbdBackdrop = null;
    let lastFocusBeforeKbd = null;
    const isTypingTarget = (el) => {
      if (!(el instanceof Element)) return false;
      const tag = el.tagName;
      if (tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT") return true;
      return Boolean(el.closest("[contenteditable='true']"));
    };
    const closeKbdModal = () => {
      if (!kbdBackdrop || kbdBackdrop.hidden) return;
      kbdBackdrop.hidden = true;
      if (lastFocusBeforeKbd && document.contains(lastFocusBeforeKbd)) {
        lastFocusBeforeKbd.focus();
      }
      lastFocusBeforeKbd = null;
    };
    const openKbdModal = () => {
      if (!kbdBackdrop) {
        kbdBackdrop = document.createElement("div");
        kbdBackdrop.id = "fdaiKbdBackdrop";
        kbdBackdrop.className = "fdai-kbd-backdrop";
        kbdBackdrop.hidden = true;
        const modal = document.createElement("div");
        modal.className = "fdai-kbd-modal";
        modal.setAttribute("role", "dialog");
        modal.setAttribute("aria-modal", "true");
        modal.setAttribute("aria-labelledby", "fdaiKbdTitle");
        const head = document.createElement("div");
        head.className = "fdai-kbd-head";
        const h3 = document.createElement("h3");
        h3.id = "fdaiKbdTitle";
        h3.textContent = tUi("키보드 단축키 가이드", "Keyboard Shortcuts");
        const closeBtn = document.createElement("button");
        closeBtn.type = "button";
        closeBtn.className = "cs-btn cs-btn-sm";
        closeBtn.textContent = tUi("닫기 (Esc)", "Close (Esc)");
        closeBtn.addEventListener("click", closeKbdModal);
        head.append(h3, closeBtn);
        const grid = document.createElement("div");
        grid.className = "fdai-kbd-grid";
        const shortcuts = [
          [tUi("전체 메뉴 빠른 이동", "Command Palette"), ["Ctrl", "K"]],
          [tUi("AI 채팅 열기/닫기", "Toggle AI Chat"), ["Ctrl", "J"]],
          [tUi("설정 열기", "Open Settings"), ["Ctrl", ","]],
          [tUi("단축키 가이드 열기/닫기", "Keyboard Shortcuts"), ["?"]],
          [tUi("전체 현황으로 이동", "Go to Overview"), ["g", "o"]],
          [tUi("운영으로 이동", "Go to Operations"), ["g", "p"]],
          [tUi("에이전트로 이동", "Go to Agents"), ["g", "a"]],
          [tUi("거버넌스로 이동", "Go to Governance"), ["g", "v"]],
          [tUi("감사 · 이력으로 이동", "Go to Evidence"), ["g", "e"]],
          [tUi("설정으로 이동", "Go to Settings"), ["g", "s"]],
          [tUi("실험실로 이동", "Go to Labs"), ["g", "l"]],
          [tUi("글로벌 진단 콘솔", "Runtime Diagnostics"), ["Ctrl", "Shift", "D"]],
          [tUi("통합 알림 센터", "Notification Center"), ["Ctrl", "Shift", "N"]],
          [tUi("현재 화면 핀 고정/해제", "Pin Current View"), ["Ctrl", "Shift", "P"]],
          [tUi("현재 화면 딥링크 복사", "Copy Deep Link"), ["Ctrl", "Shift", "C"]],
          [tUi("보기 밀도 전환", "Toggle View Density"), ["Ctrl", "Shift", "M"]],
          [tUi("운영자 빠른 메모장", "Operator Scratchpad"), ["Ctrl", "Shift", "S"]],
          [tUi("집중 · 프레젠테이션 모드", "Focus / Presentation Mode"), ["Ctrl", "Shift", "F"]],
          [tUi("교대근무 핸드오버 리포트", "Shift Handover Report"), ["Ctrl", "Shift", "H"]],
          [tUi("시간대 전환 (KST ↔ UTC)", "Toggle Timezone (KST/UTC)"), ["Ctrl", "Shift", "T"]],
          [tUi("온콜 워룸 상단 바", "On-Call War Room Bar"), ["Ctrl", "Shift", "W"]],
          [tUi("운영 체크리스트", "Runbook Checklist"), ["Ctrl", "Shift", "L"]],
          [tUi("열린 모달/드로어 닫기", "Close Modal / Drawer"), ["Esc"]],
        ];
        shortcuts.forEach(([label, keys]) => {
          const row = document.createElement("div");
          row.className = "fdai-kbd-row";
          const lbl = document.createElement("span");
          lbl.textContent = label;
          const kwrap = document.createElement("span");
          kwrap.className = "fdai-kbd-keys";
          keys.forEach((k) => {
            const kbd = document.createElement("kbd");
            kbd.className = "fdai-kbd-key";
            kbd.textContent = k;
            kwrap.appendChild(kbd);
          });
          row.append(lbl, kwrap);
          grid.appendChild(row);
        });
        modal.append(head, grid);
        kbdBackdrop.appendChild(modal);
        kbdBackdrop.addEventListener("click", (e) => {
          if (e.target === kbdBackdrop) closeKbdModal();
        });
        document.body.appendChild(kbdBackdrop);
      }
      if (!kbdBackdrop.hidden) {
        closeKbdModal();
        return;
      }
      lastFocusBeforeKbd = document.activeElement instanceof HTMLElement ? document.activeElement : null;
      kbdBackdrop.hidden = false;
      const closeEl = kbdBackdrop.querySelector("button");
      if (closeEl instanceof HTMLElement) closeEl.focus();
    };
    window.fdaiOpenShortcutsModal = openKbdModal;

    let gChordTimer = null;
    let gChordArmed = false;
    const G_DESTS = {
      o: "/overview/dashboard",
      p: "/operations/live",
      a: "/agents",
      v: "/governance/rules",
      e: "/evidence/audit",
      s: "/settings/general",
      l: "/labs",
    };
    document.addEventListener("keydown", (e) => {
      if (e.key === "Escape" && kbdBackdrop && !kbdBackdrop.hidden) {
        e.preventDefault();
        closeKbdModal();
        return;
      }
      if (e.ctrlKey || e.metaKey || e.altKey || isTypingTarget(e.target)) return;
      if (e.key === "?") {
        e.preventDefault();
        openKbdModal();
        return;
      }
      const low = String(e.key || "").toLowerCase();
      if (gChordArmed && G_DESTS[low]) {
        e.preventDefault();
        gChordArmed = false;
        if (gChordTimer) window.clearTimeout(gChordTimer);
        location.href = G_DESTS[low];
        return;
      }
      if (low === "g") {
        gChordArmed = true;
        if (gChordTimer) window.clearTimeout(gChordTimer);
        gChordTimer = window.setTimeout(() => { gChordArmed = false; }, 1000);
      } else {
        gChordArmed = false;
      }
    });

    /* === FDAI Console v4 Wave 2 Enterprise Suite (W2-001..016) === */
    // W2-005: Safe clipboard text copy with HTTP fallback
    window.fdaiCopyText = async function fdaiCopyText(text, label) {
      const clean = String(text == null ? "" : text);
      try {
        if (navigator.clipboard && typeof navigator.clipboard.writeText === "function") {
          await navigator.clipboard.writeText(clean);
        } else {
          const ta = document.createElement("textarea");
          ta.value = clean;
          ta.setAttribute("readonly", "");
          ta.style.cssText = "position:fixed;left:-9999px;top:0";
          document.body.appendChild(ta);
          ta.select();
          document.execCommand("copy");
          ta.remove();
        }
        window.fdaiToast(
          label
            ? tUi(`${label} 복사 완료`, `${label} copied`)
            : tUi("클립보드에 복사되었습니다.", "Copied to clipboard.")
        );
        return true;
      } catch (err) {
        window.__fdaiReportDiag("copy-text", err);
        return false;
      }
    };

    // W2-006: Secret-redacted JSON copy utility
    const SECRET_KEY_RE = /(?:token|secret|password|passwd|authorization|api[_-]?key|bearer|cookie|credential|private[_-]?key|connection[_-]?string|dsn)/i;
    function redactForCopy(val, depth) {
      if (depth > 8 || val == null) return val;
      if (typeof val === "string") {
        return /^Bearer\s+[A-Za-z0-9._-]{12,}/i.test(val) ? "Bearer ***REDACTED***" : val;
      }
      if (Array.isArray(val)) return val.map((x) => redactForCopy(x, depth + 1));
      if (typeof val === "object") {
        const out = {};
        Object.keys(val).forEach((k) => {
          out[k] = SECRET_KEY_RE.test(k) ? "***REDACTED***" : redactForCopy(val[k], depth + 1);
        });
        return out;
      }
      return val;
    }
    window.fdaiCopyJson = function fdaiCopyJson(obj, label) {
      try {
        const safe = redactForCopy(obj, 0);
        return window.fdaiCopyText(JSON.stringify(safe, null, 2), label || "JSON");
      } catch (err) {
        window.__fdaiReportDiag("copy-json", err);
        return Promise.resolve(false);
      }
    };

    // W2-002: View density toggle (comfortable <-> compact) persisted in localStorage
    const DENSITY_KEY = "fdai_console_density_v1";
    const applyDensity = (mode) => {
      const m = mode === "compact" ? "compact" : "comfortable";
      const root = document.getElementById("fdaiShellRoot");
      if (root) root.setAttribute("data-density", m);
      document.documentElement.setAttribute("data-fdai-density", m);
      try { localStorage.setItem(DENSITY_KEY, m); } catch (err) { window.__fdaiReportDiag("density", err); }
      return m;
    };
    try {
      const savedDensity = localStorage.getItem(DENSITY_KEY);
      if (savedDensity === "compact") applyDensity("compact");
    } catch (err) {
      window.__fdaiReportDiag("density-init", err);
    }
    window.fdaiToggleDensity = function fdaiToggleDensity() {
      const cur = document.getElementById("fdaiShellRoot")?.getAttribute("data-density") || "comfortable";
      const next = applyDensity(cur === "compact" ? "comfortable" : "compact");
      window.fdaiToast(
        next === "compact"
          ? tUi("조밀(Compact) 보기 밀도로 전환되었습니다.", "Switched to Compact density.")
          : tUi("기본(Comfortable) 보기 밀도로 전환되었습니다.", "Switched to Comfortable density.")
      );
      return next;
    };

    // W2-007: Global pin bookmark toggle (max 8 in localStorage)
    window.fdaiTogglePinCurrentPanel = function fdaiTogglePinCurrentPanel() {
      const pid = panelFromLocation();
      if (!pid) return false;
      try {
        const key = "fdai_pinned_panels_v1";
        const prev = JSON.parse(localStorage.getItem(key) || "[]");
        const arr = Array.isArray(prev) ? prev.filter((x) => typeof x === "string") : [];
        const exists = arr.includes(pid);
        const next = exists ? arr.filter((x) => x !== pid) : [pid, ...arr].slice(0, 8);
        localStorage.setItem(key, JSON.stringify(next));
        window.fdaiToast(
          exists
            ? tUi("현재 화면 핀 고정을 해제했습니다.", "Unpinned current view.")
            : tUi("현재 화면을 커맨드 팔레트 상단에 고정했습니다.", "Pinned current view to Command Palette.")
        );
        return !exists;
      } catch (err) {
        window.__fdaiReportDiag("pin-toggle", err);
        return false;
      }
    };

    // W2-008: Relative time updater engine (30s tick + KST tooltip)
    function formatRelTimeKo(iso) {
      const ts = Date.parse(String(iso || ""));
      if (!Number.isFinite(ts)) return "";
      const diffSec = Math.max(0, Math.floor((Date.now() - ts) / 1000));
      if (diffSec < 45) return tUi("방금 전", "just now");
      const min = Math.floor(diffSec / 60);
      if (min < 60) return tUi(`${min}분 전`, `${min}m ago`);
      const hr = Math.floor(min / 60);
      if (hr < 24) return tUi(`${hr}시간 전`, `${hr}h ago`);
      const d = Math.floor(hr / 24);
      return tUi(`${d}일 전`, `${d}d ago`);
    }
    function refreshRelativeTimes() {
      document.querySelectorAll("[data-live-reltime]").forEach((el) => {
        const iso = el.getAttribute("data-live-reltime");
        const rel = formatRelTimeKo(iso);
        if (!rel) return;
        el.textContent = rel;
        if (!el.getAttribute("title") && iso) el.setAttribute("title", iso);
      });
    }
    refreshRelativeTimes();
    const relTimeIntervalId = window.setInterval(() => {
      if (document.visibilityState !== "hidden") {
        refreshRelativeTimes();
        if (window.fdaiRelTime && typeof window.fdaiRelTime.refresh === "function") {
          window.fdaiRelTime.refresh();
        }
      }
    }, 30000);
    window.addEventListener("pagehide", () => { try { window.clearInterval(relTimeIntervalId); } catch (_e) {} });
    window.fdaiRefreshRelativeTimes = refreshRelativeTimes;

    // W2-004, W2-009, W2-010: Global a11y/security DOM hygiene (aria-sort, target=_blank rel, button type, img fallback)
    function applyGlobalDomHygiene(root) {
      const scope = root || document;
      scope.querySelectorAll('a[target="_blank"]').forEach((a) => {
        const cur = String(a.getAttribute("rel") || "");
        if (!cur.includes("noopener")) {
          a.setAttribute("rel", (cur ? cur + " " : "") + "noopener noreferrer");
        }
      });
      scope.querySelectorAll("button:not([type])").forEach((b) => {
        if (!b.closest("form")) b.setAttribute("type", "button");
      });
      scope.querySelectorAll("select:not([aria-label])").forEach((s) => {
        s.setAttribute("aria-label", s.getAttribute("name") || "선택");
      });
      scope.querySelectorAll("svg:not([aria-hidden]):not([aria-label]):not([role])").forEach((svg) => {
        svg.setAttribute("aria-hidden", "true");
      });
      scope.querySelectorAll("table:not([aria-label]):not([aria-labelledby])").forEach((tbl) => {
        tbl.setAttribute("aria-label", "운영 데이터 표");
      });
      scope.querySelectorAll('input[type="search"]:not([maxlength]), input[type="text"]:not([maxlength])').forEach((inp) => {
        inp.setAttribute("maxlength", "200");
      });
      scope.querySelectorAll('input[type="search"]:not([autocomplete])').forEach((inp) => {
        inp.setAttribute("autocomplete", "off");
        inp.setAttribute("spellcheck", "false");
      });
      scope.querySelectorAll("img:not([decoding])").forEach((img) => {
        img.setAttribute("decoding", "async");
        if (!img.hasAttribute("loading")) img.setAttribute("loading", "lazy");
      });
      scope.querySelectorAll("button:not([aria-label]):not([aria-labelledby])").forEach((b) => {
        if (!(b.textContent || "").trim()) {
          b.setAttribute("aria-label", b.getAttribute("title") || b.getAttribute("data-tip") || "작업 버튼");
        }
      });
      scope.querySelectorAll("table[data-sortable] th[data-sort-key]").forEach((th) => {
        if (!th.hasAttribute("scope")) th.setAttribute("scope", "col");
        if (!th.hasAttribute("tabindex")) th.setAttribute("tabindex", "0");
        if (!th.hasAttribute("aria-sort")) th.setAttribute("aria-sort", "none");
        if (!th.dataset.fdaiSortKeyWired) {
          th.dataset.fdaiSortKeyWired = "1";
          th.addEventListener("keydown", (e) => {
            if (e.key === "Enter" || e.key === " ") {
              e.preventDefault();
              th.click();
            }
          });
        }
      });
    }
    applyGlobalDomHygiene(document);

    // W2-016: Global runtime error & unhandledrejection diagnostic boundary
    if (!window.__fdaiGlobalErrBoundaryWired) {
      window.__fdaiGlobalErrBoundaryWired = true;
      window.addEventListener("error", (ev) => {
        if (ev && ev.message) window.__fdaiReportDiag("window-error", ev.message);
      });
      window.addEventListener("unhandledrejection", (ev) => {
        window.__fdaiReportDiag("unhandled-rejection", ev && ev.reason ? ev.reason : "rejected");
      });
    }

    // W2-001: Global Diagnostics Console Modal (Ctrl+Shift+D, 100% DOM API)
    let diagBd = null;
    const closeDiagModal = () => {
      if (diagBd) diagBd.hidden = true;
    };
    const openDiagModal = async () => {
      if (!diagBd) {
        diagBd = document.createElement("div");
        diagBd.id = "fdaiDiagBackdrop";
        diagBd.className = "fdai-kbd-backdrop";
        diagBd.hidden = true;
        const modal = document.createElement("div");
        modal.className = "fdai-diag-modal";
        modal.setAttribute("role", "dialog");
        modal.setAttribute("aria-modal", "true");
        modal.setAttribute("aria-labelledby", "fdaiDiagTitle");
        const head = document.createElement("div");
        head.className = "fdai-kbd-head";
        const h3 = document.createElement("h3");
        h3.id = "fdaiDiagTitle";
        h3.textContent = tUi("글로벌 런타임 진단 콘솔", "Global Runtime Diagnostics");
        const actions = document.createElement("div");
        actions.className = "toolbar-inline";
        const copyBtn = document.createElement("button");
        copyBtn.type = "button";
        copyBtn.id = "fdaiDiagCopyBtn";
        copyBtn.className = "cs-btn cs-btn-sm";
        copyBtn.textContent = tUi("진단 JSON 복사", "Copy Diagnostics JSON");
        const closeBtn = document.createElement("button");
        closeBtn.type = "button";
        closeBtn.className = "cs-btn cs-btn-sm";
        closeBtn.textContent = tUi("닫기 (Esc)", "Close (Esc)");
        closeBtn.addEventListener("click", closeDiagModal);
        actions.append(copyBtn, closeBtn);
        head.append(h3, actions);
        const kpis = document.createElement("div");
        kpis.id = "fdaiDiagKpis";
        kpis.className = "fdai-diag-kpis";
        const pre = document.createElement("pre");
        pre.id = "fdaiDiagPre";
        pre.className = "fdai-diag-pre";
        modal.append(head, kpis, pre);
        diagBd.appendChild(modal);
        diagBd.addEventListener("click", (e) => { if (e.target === diagBd) closeDiagModal(); });
        document.body.appendChild(diagBd);
      }
      if (!diagBd.hidden) {
        closeDiagModal();
        return;
      }
      diagBd.hidden = false;
      let serverSnap = null;
      try {
        const r = await fetch("/api/v4/health/diagnostics", { headers: { Accept: "application/json" } });
        if (r.ok) serverSnap = await r.json();
      } catch (err) {
        window.__fdaiReportDiag("diag-fetch", err);
      }
      const perf = window.__fdaiPerfMetrics || { p50Ms: 0, maxMs: 0, slowCount: 0, samples: [] };
      const errs = Array.isArray(window.__fdaiLastLiveErrors) ? window.__fdaiLastLiveErrors : [];
      const payload = {
        captured_at: new Date().toISOString(),
        panel: panelFromLocation(),
        density: document.getElementById("fdaiShellRoot")?.getAttribute("data-density") || "comfortable",
        online: navigator.onLine,
        api_latency: { p50_ms: perf.p50Ms, max_ms: perf.maxMs, slow_over_3s: perf.slowCount, samples: perf.samples.length },
        server: serverSnap || { status: "unreachable" },
        recent_diagnostics: errs.slice(-10),
      };
      const kpisEl = document.getElementById("fdaiDiagKpis");
      if (kpisEl) {
        kpisEl.replaceChildren();
        const items = [
          [tUi("서버 상태", "Server"), serverSnap ? `OK (${serverSnap.uptime_seconds}s)` : tUi("미연결", "Offline")],
          [tUi("API p50 지연", "API p50"), `${perf.p50Ms}ms`],
          [tUi("최대 지연", "Max Latency"), `${perf.maxMs}ms`],
          [tUi("최근 진단 로그", "Diagnostics"), `${errs.length}건`],
        ];
        items.forEach(([lbl, val]) => {
          const box = document.createElement("div");
          box.className = "fdai-diag-kpi";
          const s = document.createElement("span");
          s.textContent = lbl;
          const st = document.createElement("strong");
          st.textContent = val;
          box.append(s, st);
          kpisEl.appendChild(box);
        });
      }
      const preEl = document.getElementById("fdaiDiagPre");
      if (preEl) preEl.textContent = JSON.stringify(payload, null, 2);
      const cpBtn = document.getElementById("fdaiDiagCopyBtn");
      if (cpBtn) cpBtn.onclick = () => window.fdaiCopyJson(payload, tUi("진단 리포트", "Diagnostics"));
    };
    window.fdaiOpenDiagnosticsModal = openDiagModal;
    document.addEventListener("keydown", (e) => {
      if (e.key === "Escape" && diagBd && !diagBd.hidden) {
        e.preventDefault();
        closeDiagModal();
      } else if ((e.ctrlKey || e.metaKey) && e.shiftKey && String(e.key || "").toLowerCase() === "d") {
        e.preventDefault();
        openDiagModal();
      } else if ((e.ctrlKey || e.metaKey) && e.shiftKey && String(e.key || "").toLowerCase() === "p") {
        e.preventDefault();
        window.fdaiTogglePinCurrentPanel();
      } else if ((e.ctrlKey || e.metaKey) && e.shiftKey && String(e.key || "").toLowerCase() === "m") {
        e.preventDefault();
        window.fdaiToggleDensity();
      } else if ((e.ctrlKey || e.metaKey) && e.shiftKey && String(e.key || "").toLowerCase() === "c" && !isTypingTarget(e.target)) {
        e.preventDefault();
        if (window.FdaiUrlState && typeof window.FdaiUrlState.copyCanonicalLink === "function") {
          window.FdaiUrlState.copyCanonicalLink();
        }
      }
    });

    /* === FDAI Console v4 Wave 3 Enterprise Suite (W3-001..008, W3-019) === */
    // W3-007: Session Activity Feed (max 30 items) & Modal
    const activityLog = [];
    window.__fdaiActivityLog = activityLog;
    window.fdaiPushActivity = function fdaiPushActivity(title, detail, href) {
      try {
        activityLog.unshift({
          ts: new Date().toISOString(),
          title: String(title || "활동"),
          detail: String(detail || ""),
          href: String(href || (location.pathname + location.search)),
        });
        if (activityLog.length > 30) activityLog.length = 30;
      } catch (err) {
        window.__fdaiReportDiag("activity-push", err);
      }
    };
    let actBd = null;
    window.fdaiOpenActivityModal = function fdaiOpenActivityModal() {
      if (!actBd) {
        actBd = document.createElement("div");
        actBd.id = "fdaiActivityBackdrop";
        actBd.className = "fdai-kbd-backdrop";
        actBd.hidden = true;
        const modal = document.createElement("div");
        modal.className = "fdai-diag-modal";
        modal.setAttribute("role", "dialog");
        modal.setAttribute("aria-modal", "true");
        modal.setAttribute("aria-labelledby", "fdaiActTitle");
        const head = document.createElement("div");
        head.className = "fdai-kbd-head";
        const h3 = document.createElement("h3");
        h3.id = "fdaiActTitle";
        h3.textContent = tUi("최근 세션 활동 로그", "Recent Session Activity");
        const closeBtn = document.createElement("button");
        closeBtn.type = "button";
        closeBtn.className = "cs-btn cs-btn-sm";
        closeBtn.textContent = tUi("닫기 (Esc)", "Close (Esc)");
        closeBtn.addEventListener("click", () => { actBd.hidden = true; });
        head.append(h3, closeBtn);
        const list = document.createElement("div");
        list.id = "fdaiActivityList";
        list.className = "fdai-activity-list";
        modal.append(head, list);
        actBd.appendChild(modal);
        actBd.addEventListener("click", (e) => { if (e.target === actBd) actBd.hidden = true; });
        document.body.appendChild(actBd);
      }
      if (!actBd.hidden) { actBd.hidden = true; return; }
      const listEl = document.getElementById("fdaiActivityList");
      if (listEl) {
        listEl.replaceChildren();
        if (!activityLog.length) {
          const empty = document.createElement("div");
          empty.className = "fdai-activity-meta";
          empty.textContent = tUi("아직 기록된 세션 활동이 없습니다.", "No session activity recorded yet.");
          listEl.appendChild(empty);
        } else {
          activityLog.forEach((it) => {
            const row = document.createElement("div");
            row.className = "fdai-activity-item";
            const left = document.createElement("div");
            const strong = document.createElement("strong");
            strong.textContent = it.title;
            left.appendChild(strong);
            if (it.detail) {
              const sub = document.createElement("div");
              sub.className = "fdai-activity-meta";
              sub.textContent = it.detail;
              left.appendChild(sub);
            }
            const right = document.createElement("span");
            right.className = "fdai-activity-meta";
            right.textContent = formatRelTimeKo(it.ts) || it.ts.slice(11, 19);
            row.append(left, right);
            listEl.appendChild(row);
          });
        }
      }
      actBd.hidden = false;
    };
    document.addEventListener("keydown", (e) => {
      if (e.key === "Escape" && actBd && !actBd.hidden) {
        e.preventDefault();
        actBd.hidden = true;
      }
    });

    // W3-001: Saved Views engine (localStorage max 16)
    const SAVED_VIEWS_KEY = "fdai_saved_views_v1";
    const readSavedViews = () => {
      try {
        const parsed = JSON.parse(localStorage.getItem(SAVED_VIEWS_KEY) || "[]");
        return Array.isArray(parsed) ? parsed.filter((x) => x && typeof x.id === "string" && typeof x.url === "string").slice(0, 16) : [];
      } catch (err) { window.__fdaiReportDiag("saved-views-read", err); return []; }
    };
    const writeSavedViews = (arr) => {
      try { localStorage.setItem(SAVED_VIEWS_KEY, JSON.stringify(arr.slice(0, 16))); } catch (err) { window.__fdaiReportDiag("saved-views-write", err); }
    };
    window.fdaiSavedViews = {
      list() { return readSavedViews(); },
      save(name, customUrl) {
        const cleanName = String(name || "").trim() || `${panelFromLocation() || "view"} (${new Date().toLocaleTimeString("ko-KR", { hour: "2-digit", minute: "2-digit" })})`;
        const url = String(customUrl || (location.pathname + location.search));
        const item = {
          id: "sv-" + Date.now().toString(36),
          name: cleanName.slice(0, 64),
          url,
          panel: panelFromLocation(),
          density: document.getElementById("fdaiShellRoot")?.getAttribute("data-density") || "comfortable",
          savedAt: new Date().toISOString(),
        };
        const next = [item, ...readSavedViews().filter((x) => x.name !== item.name)].slice(0, 16);
        writeSavedViews(next);
        window.fdaiPushActivity(tUi("보기 프리셋 저장", "Saved View"), `${item.name} (${url})`, url);
        window.fdaiToast(tUi(`보기 프리셋 '${item.name}' 저장됨`, `Saved view '${item.name}'`));
        return item;
      },
      promptSave() {
        const defaultName = `${document.getElementById("activePanelTitle")?.textContent?.trim() || panelFromLocation() || "화면"} 보기`;
        const entered = typeof window.prompt === "function" ? window.prompt(tUi("저장할 보기 프리셋 이름을 입력하세요:", "Enter a name for this saved view:"), defaultName) : defaultName;
        if (entered === null) return null;
        return this.save(entered || defaultName);
      },
      apply(id) {
        const target = readSavedViews().find((x) => x.id === id);
        if (!target) return false;
        const safeUrl = (typeof target.url === "string" && target.url.startsWith("/") && !target.url.startsWith("//"))
          ? target.url
          : "/overview/dashboard";
        if (target.density) applyDensity(target.density);
        window.fdaiPushActivity(tUi("보기 프리셋 적용", "Applied Saved View"), target.name, safeUrl);
        location.href = safeUrl;
        return true;
      },
      remove(id) {
        const next = readSavedViews().filter((x) => x.id !== id);
        writeSavedViews(next);
        return true;
      },
    };

    // W3-002: Table Column Visibility Picker (100% DOM API, localStorage persisted)
    window.fdaiAttachColumnPicker = function fdaiAttachColumnPicker(tableOrSel, storageKey, mountHost) {
      try {
        const tbl = typeof tableOrSel === "string" ? document.querySelector(tableOrSel) : tableOrSel;
        if (!tbl || tbl.dataset.fdaiColPickerAttached === "1") return null;
        const headers = Array.from(tbl.querySelectorAll("thead th"));
        if (headers.length < 2) return null;
        tbl.dataset.fdaiColPickerAttached = "1";
        const key = "fdai_colvis_" + String(storageKey || tbl.id || panelFromLocation() || "tbl").replace(/[^a-zA-Z0-9_-]/g, "_");
        let hiddenCols = new Set();
        try {
          const saved = JSON.parse(localStorage.getItem(key) || "[]");
          if (Array.isArray(saved)) hiddenCols = new Set(saved.map(Number).filter(Number.isFinite));
        } catch (err) { window.__fdaiReportDiag("col-picker-read", err); }
        const syncCols = () => {
          tbl.querySelectorAll("tr").forEach((tr) => {
            Array.from(tr.children).forEach((cell, idx) => {
              cell.style.display = hiddenCols.has(idx) ? "none" : "";
            });
          });
          try { localStorage.setItem(key, JSON.stringify(Array.from(hiddenCols))); } catch (err) { window.__fdaiReportDiag("col-picker-save", err); }
        };
        const wrap = document.createElement("span");
        wrap.className = "fdai-col-picker-wrap";
        const btn = document.createElement("button");
        btn.type = "button";
        btn.className = "cs-btn cs-btn-sm";
        btn.setAttribute("aria-expanded", "false");
        btn.textContent = tUi("컬럼 표시", "Columns");
        const pop = document.createElement("div");
        pop.className = "fdai-col-picker-pop";
        pop.hidden = true;
        headers.forEach((th, idx) => {
          const lbl = document.createElement("label");
          lbl.className = "fdai-col-picker-item";
          const cb = document.createElement("input");
          cb.type = "checkbox";
          cb.checked = !hiddenCols.has(idx);
          cb.addEventListener("change", () => {
            if (cb.checked) hiddenCols.delete(idx);
            else if (headers.length - hiddenCols.size > 1) hiddenCols.add(idx);
            else cb.checked = true;
            syncCols();
          });
          const span = document.createElement("span");
          span.textContent = (th.textContent || "").trim() || `Col ${idx + 1}`;
          lbl.append(cb, span);
          pop.appendChild(lbl);
        });
        btn.addEventListener("click", (e) => {
          e.stopPropagation();
          const open = pop.hidden;
          pop.hidden = !open;
          btn.setAttribute("aria-expanded", open ? "true" : "false");
        });
        document.addEventListener("click", (e) => {
          if (!pop.hidden && !wrap.contains(e.target)) {
            pop.hidden = true;
            btn.setAttribute("aria-expanded", "false");
          }
        });
        wrap.append(btn, pop);
        const host = mountHost || tbl.closest(".surface-card")?.querySelector(".toolbar-inline");
        if (host) host.appendChild(wrap);
        if (hiddenCols.size) syncCols();
        return { wrap, syncCols };
      } catch (err) {
        window.__fdaiReportDiag("col-picker", err);
        return null;
      }
    };

    // W3-003: Safe DOM text highlighter (100% DocumentFragment, zero innerHTML)
    window.fdaiHighlightText = function fdaiHighlightText(el, query) {
      if (!el) return;
      const rawText = el.dataset.fdaiOrigText != null ? el.dataset.fdaiOrigText : (el.textContent || "");
      if (el.dataset.fdaiOrigText == null) el.dataset.fdaiOrigText = rawText;
      const q = String(query || "").trim();
      if (!q) {
        el.textContent = rawText;
        return;
      }
      const low = rawText.toLowerCase();
      const qLow = q.toLowerCase();
      let pos = 0;
      let idx = low.indexOf(qLow, pos);
      if (idx === -1) {
        el.textContent = rawText;
        return;
      }
      const frag = document.createDocumentFragment();
      while (idx !== -1) {
        if (idx > pos) frag.appendChild(document.createTextNode(rawText.slice(pos, idx)));
        const mk = document.createElement("mark");
        mk.className = "fdai-hl";
        mk.textContent = rawText.slice(idx, idx + q.length);
        frag.appendChild(mk);
        pos = idx + q.length;
        idx = low.indexOf(qLow, pos);
      }
      if (pos < rawText.length) frag.appendChild(document.createTextNode(rawText.slice(pos)));
      el.replaceChildren(frag);
    };

    // W3-004: Global aria-busy helper
    window.fdaiSetBusy = function fdaiSetBusy(target, busy) {
      const el = typeof target === "string" ? document.querySelector(target) : target;
      if (!el) return;
      el.setAttribute("aria-busy", busy ? "true" : "false");
    };

    // W3-005: Global Unsaved Changes Guard
    const dirtyKeys = new Set();
    window.fdaiUnsavedGuard = {
      markDirty(key) { if (key) dirtyKeys.add(String(key)); },
      clear(key) { if (key) dirtyKeys.delete(String(key)); else dirtyKeys.clear(); },
      isDirty() { return dirtyKeys.size > 0; },
      keys() { return Array.from(dirtyKeys); },
    };
    window.addEventListener("beforeunload", (e) => {
      if (dirtyKeys.size > 0) {
        e.preventDefault();
        e.returnValue = "";
      }
    });

    // W3-006: Global Theme Controller (light | dark | system)
    const THEME_KEY = "fdai_console_theme_v1";
    function resolveEffectiveTheme(mode) {
      if (mode === "dark" || mode === "light") return mode;
      try {
        return window.matchMedia && window.matchMedia("(prefers-color-scheme: dark)").matches ? "dark" : "light";
      } catch (_e) { return "light"; }
    }
    window.fdaiSetTheme = function fdaiSetTheme(mode) {
      const m = (mode === "dark" || mode === "light" || mode === "system") ? mode : "light";
      const eff = resolveEffectiveTheme(m);
      document.documentElement.setAttribute("data-theme", eff);
      document.documentElement.setAttribute("data-theme-pref", m);
      try { localStorage.setItem(THEME_KEY, m); } catch (err) { window.__fdaiReportDiag("theme-save", err); }
      return eff;
    };
    window.fdaiToggleTheme = function fdaiToggleTheme() {
      const cur = document.documentElement.getAttribute("data-theme") || "light";
      const next = window.fdaiSetTheme(cur === "dark" ? "light" : "dark");
      window.fdaiPushActivity(tUi("테마 전환", "Theme switched"), next);
      window.fdaiToast(next === "dark" ? tUi("다크 모드로 전환되었습니다.", "Switched to Dark mode.") : tUi("라이트 모드로 전환되었습니다.", "Switched to Light mode."));
      return next;
    };
    try {
      const savedTheme = localStorage.getItem(THEME_KEY);
      if (savedTheme === "dark" || savedTheme === "light" || savedTheme === "system") {
        window.fdaiSetTheme(savedTheme);
      }
    } catch (err) {
      window.__fdaiReportDiag("theme-init", err);
    }

    // W3-008: Table Multi-Row Selection helper (with Shift range selection)
    window.fdaiTableSelection = function fdaiTableSelection(tableOrSel) {
      const tbl = typeof tableOrSel === "string" ? document.querySelector(tableOrSel) : tableOrSel;
      if (!tbl) return null;
      let lastIdx = -1;
      const boxes = () => Array.from(tbl.querySelectorAll('tbody input[type="checkbox"]'));
      tbl.addEventListener("click", (e) => {
        const cb = e.target;
        if (!(cb instanceof HTMLInputElement) || cb.type !== "checkbox" || !cb.closest("tbody")) return;
        const all = boxes();
        const curIdx = all.indexOf(cb);
        if (e.shiftKey && lastIdx !== -1 && curIdx !== -1) {
          const [lo, hi] = [Math.min(lastIdx, curIdx), Math.max(lastIdx, curIdx)];
          for (let i = lo; i <= hi; i += 1) all[i].checked = cb.checked;
        }
        lastIdx = curIdx;
      });
      return {
        selectedValues: () => boxes().filter((c) => c.checked).map((c) => c.value),
        clear: () => boxes().forEach((c) => { c.checked = false; }),
      };
    };

    // W3-019: Wrap fdaiExportTableCsv to log session activity automatically
    if (typeof window.fdaiExportTableCsv === "function" && !window.fdaiExportTableCsv.__w3Wrapped) {
      const origCsv = window.fdaiExportTableCsv;
      const wrappedCsv = function (tableOrRows, filename) {
        const ok = origCsv(tableOrRows, filename);
        if (ok) window.fdaiPushActivity(tUi("CSV 내보내기", "CSV Export"), String(filename || "fdai-export.csv"));
        return ok;
      };
      wrappedCsv.__w3Wrapped = true;
      window.fdaiExportTableCsv = wrappedCsv;
    }

    /* === FDAI Console v4 Wave 4 Enterprise Suite (W4-004..019) === */
    // W4-018: Common byte & duration formatters
    window.fdaiFormatBytes = function fdaiFormatBytes(bytes) {
      const n = Number(bytes);
      if (!Number.isFinite(n) || n < 0) return tUi("미측정", "Not measured");
      if (n < 1024) return `${Math.round(n)} B`;
      const units = ["KB", "MB", "GB", "TB"];
      let v = n / 1024;
      let u = 0;
      while (v >= 1024 && u < units.length - 1) { v /= 1024; u += 1; }
      return `${v >= 100 ? v.toFixed(0) : v.toFixed(1)} ${units[u]}`;
    };
    window.fdaiFormatDurationMs = function fdaiFormatDurationMs(ms) {
      const n = Number(ms);
      if (!Number.isFinite(n) || n < 0) return tUi("미측정", "Not measured");
      if (n < 1000) return `${Math.round(n)}ms`;
      if (n < 60000) return `${(n / 1000).toFixed(2)}s`;
      const m = Math.floor(n / 60000);
      const s = Math.round((n % 60000) / 1000);
      return `${m}m ${s}s`;
    };

    // W4-006: Global Font Scale Accessibility Controller (100% / 110% / 120%)
    const FONT_SCALE_KEY = "fdai_font_scale_v1";
    const FONT_SCALES = ["100", "110", "120"];
    const applyFontScale = (scale) => {
      const s = FONT_SCALES.includes(String(scale)) ? String(scale) : "100";
      if (s === "100") document.documentElement.removeAttribute("data-font-scale");
      else document.documentElement.setAttribute("data-font-scale", s);
      try { localStorage.setItem(FONT_SCALE_KEY, s); } catch (err) { window.__fdaiReportDiag("font-scale-save", err); }
      return s;
    };
    try {
      const savedFs = localStorage.getItem(FONT_SCALE_KEY);
      if (savedFs && FONT_SCALES.includes(savedFs)) applyFontScale(savedFs);
    } catch (err) { window.__fdaiReportDiag("font-scale-init", err); }
    window.fdaiFontScale = {
      get() { return document.documentElement.getAttribute("data-font-scale") || "100"; },
      set(val) {
        const next = applyFontScale(val);
        window.fdaiPushActivity(tUi("폰트 크기 변경", "Font scale changed"), `${next}%`);
        window.fdaiToast(tUi(`글꼴 크기가 ${next}%로 설정되었습니다.`, `Font scale set to ${next}%.`));
        return next;
      },
      cycle() {
        const cur = this.get();
        const idx = FONT_SCALES.indexOf(cur);
        return this.set(FONT_SCALES[(idx + 1) % FONT_SCALES.length]);
      },
    };

    // W4-005: Global Auto-Refresh Interval Controller (15s / 30s / 60s / paused)
    const REFRESH_KEY = "fdai_refresh_interval_v1";
    const REFRESH_MODES = ["30s", "15s", "60s", "paused"];
    window.fdaiRefreshControl = {
      get() {
        try {
          const v = localStorage.getItem(REFRESH_KEY);
          return REFRESH_MODES.includes(v) ? v : "30s";
        } catch (err) { window.__fdaiReportDiag("refresh-read", err); return "30s"; }
      },
      getMs() {
        const m = this.get();
        if (m === "15s") return 15000;
        if (m === "30s") return 30000;
        if (m === "60s") return 60000;
        return 0;
      },
      set(mode) {
        const next = REFRESH_MODES.includes(String(mode)) ? String(mode) : "30s";
        try { localStorage.setItem(REFRESH_KEY, next); } catch (err) { window.__fdaiReportDiag("refresh-save", err); }
        window.dispatchEvent(new CustomEvent("fdai:refresh-interval-change", { detail: { mode: next, ms: this.getMs() } }));
        window.fdaiPushActivity(tUi("새로고침 주기 변경", "Refresh interval changed"), next);
        window.fdaiToast(
          next === "paused"
            ? tUi("자동 새로고침이 일시정지되었습니다.", "Auto-refresh paused.")
            : tUi(`자동 새로고침 주기가 ${next}로 설정되었습니다.`, `Auto-refresh interval set to ${next}.`)
        );
        return next;
      },
      cycle() {
        const cur = this.get();
        const idx = REFRESH_MODES.indexOf(cur);
        return this.set(REFRESH_MODES[(idx + 1) % REFRESH_MODES.length]);
      },
    };

    // W4-007 & W4-015 & W5-008: Secret-Redacted JSONL Export utility (defensive argument-order normalization)
    window.fdaiExportJsonl = function fdaiExportJsonl(rowsOrTable, filename) {
      try {
        if (typeof rowsOrTable === "string" && Array.isArray(filename)) {
          const tmp = rowsOrTable;
          rowsOrTable = filename;
          filename = tmp;
        }
        let records = [];
        if (Array.isArray(rowsOrTable)) {
          records = rowsOrTable.map((r) => redactForCopy(r, 0));
        } else {
          const tbl = typeof rowsOrTable === "string" ? document.querySelector(rowsOrTable) : rowsOrTable;
          if (tbl) {
            const headers = Array.from(tbl.querySelectorAll("thead th")).map((th, i) => (th.textContent || "").trim() || `col_${i + 1}`);
            tbl.querySelectorAll("tbody tr").forEach((tr) => {
              if (tr.hidden || tr.style.display === "none") return;
              const cells = Array.from(tr.querySelectorAll("td"));
              if (!cells.length) return;
              const obj = {};
              cells.forEach((td, i) => { obj[headers[i] || `col_${i + 1}`] = (td.textContent || "").trim(); });
              records.push(redactForCopy(obj, 0));
            });
          }
        }
        if (!records.length) {
          window.fdaiToast(tUi("내보낼 JSONL 항목이 없습니다.", "No items available to export as JSONL."));
          return false;
        }
        const text = records.map((r) => JSON.stringify(r)).join("\n") + "\n";
        const blob = new Blob([text], { type: "application/x-ndjson;charset=utf-8;" });
        const href = URL.createObjectURL(blob);
        const a = document.createElement("a");
        a.href = href;
        const safeName = String(filename || `${panelFromLocation() || "fdai"}-export.jsonl`).replace(/[^a-zA-Z0-9._-]/g, "_");
        a.download = safeName.endsWith(".jsonl") ? safeName : `${safeName}.jsonl`;
        document.body.appendChild(a);
        a.click();
        a.remove();
        window.setTimeout(() => URL.revokeObjectURL(href), 2000);
        window.fdaiPushActivity(tUi("JSONL 내보내기", "JSONL Export"), `${safeName} (${records.length}건)`);
        window.fdaiToast(tUi(`JSONL 파일(${records.length}건)을 내보냈습니다.`, `Exported ${records.length} rows to JSONL.`));
        return true;
      } catch (err) {
        window.__fdaiReportDiag("jsonl-export", err);
        return false;
      }
    };

    // W4-008: Executive Brief Markdown Export for current view
    window.fdaiExportExecutiveBrief = function fdaiExportExecutiveBrief() {
      try {
        const title = (document.getElementById("activePanelTitle")?.textContent || document.title || "FDAI Console").trim();
        const sub = (document.getElementById("activePanelSubtitle")?.textContent || "").trim();
        const activePanel = document.querySelector(".panel-view:not([hidden])") || document.getElementById("fdaiMain");
        const lines = [
          `# ${title} — Executive Operations Brief`,
          "",
          `- **Captured At**: ${new Date().toISOString()}`,
          `- **Canonical Path**: \`${location.pathname}${location.search}\``,
          sub ? `- **Summary**: ${sub}` : "",
          "",
          "## Key Signals & KPIs",
        ].filter((l) => l !== "");
        const kpis = activePanel ? Array.from(activePanel.querySelectorAll(".kpi-card, .sl-venue-item, .insp-kv")).slice(0, 12) : [];
        if (kpis.length) {
          kpis.forEach((k) => {
            const txt = (k.textContent || "").replace(/\s+/g, " ").trim();
            if (txt) lines.push(`- ${txt}`);
          });
        } else {
          lines.push("- (No summary KPI cards visible in current panel)");
        }
        const md = lines.join("\n") + "\n";
        const blob = new Blob([md], { type: "text/markdown;charset=utf-8;" });
        const href = URL.createObjectURL(blob);
        const a = document.createElement("a");
        a.href = href;
        const fname = `${(panelFromLocation() || "console").replace(/[^a-zA-Z0-9_-]/g, "_")}-brief.md`;
        a.download = fname;
        document.body.appendChild(a);
        a.click();
        a.remove();
        window.setTimeout(() => URL.revokeObjectURL(href), 2000);
        window.fdaiPushActivity(tUi("Executive Brief 내보내기", "Executive Brief Export"), fname);
        window.fdaiToast(tUi("현재 화면 브리핑(.md)을 내보냈습니다.", "Executive Brief (.md) exported."));
        return md;
      } catch (err) {
        window.__fdaiReportDiag("brief-export", err);
        return "";
      }
    };

    // W4-004 & W4-019: Global Notification Center with deduplication clustering (Ctrl+Shift+N)
    const notifStore = [];
    let notifBd = null;
    const renderNotifModalBody = () => {
      const host = document.getElementById("fdaiNotifList");
      if (!host) return;
      host.replaceChildren();
      if (!notifStore.length) {
        const empty = document.createElement("div");
        empty.className = "fdai-activity-meta";
        empty.textContent = tUi("새로운 알림이 없습니다.", "No notifications yet.");
        host.appendChild(empty);
        return;
      }
      notifStore.forEach((n) => {
        const row = document.createElement("div");
        row.className = "fdai-notif-item" + (n.unread ? " is-unread" : "");
        const body = document.createElement("div");
        body.className = "fdai-notif-body";
        const title = document.createElement("div");
        title.className = "fdai-notif-title";
        const dot = document.createElement("span");
        dot.className = "cs-dot";
        dot.setAttribute("aria-hidden", "true");
        const tSpan = document.createElement("span");
        tSpan.textContent = n.count > 1 ? `${n.title} (×${n.count})` : n.title;
        title.append(dot, tSpan);
        body.appendChild(title);
        if (n.body) {
          const desc = document.createElement("div");
          desc.className = "fdai-notif-desc";
          desc.textContent = n.body;
          body.appendChild(desc);
        }
        const meta = document.createElement("span");
        meta.className = "fdai-activity-meta";
        meta.textContent = formatRelTimeKo(n.updatedAt) || n.updatedAt.slice(11, 19);
        row.append(body, meta);
        if (n.href && n.href.startsWith("/") && !n.href.startsWith("//")) {
          row.style.cursor = "pointer";
          row.addEventListener("click", () => {
            n.unread = false;
            if (notifBd) notifBd.hidden = true;
            location.href = n.href;
          });
        }
        host.appendChild(row);
      });
    };
    window.fdaiNotifications = {
      push(input) {
        const obj = typeof input === "string" ? { title: input } : (input || {});
        const title = String(obj.title || "").trim();
        if (!title) return null;
        const nowIso = new Date().toISOString();
        const existing = notifStore.find((x) => x.title === title && x.body === String(obj.body || ""));
        if (existing) {
          existing.count += 1;
          existing.unread = true;
          existing.updatedAt = nowIso;
          if (notifBd && !notifBd.hidden) renderNotifModalBody();
          return existing;
        }
        const entry = {
          id: "ntf-" + Date.now().toString(36),
          title: title.slice(0, 120),
          body: String(obj.body || "").slice(0, 280),
          tone: String(obj.tone || "neutral"),
          href: typeof obj.href === "string" && obj.href.startsWith("/") && !obj.href.startsWith("//") ? obj.href : "",
          count: 1,
          unread: true,
          updatedAt: nowIso,
        };
        notifStore.unshift(entry);
        if (notifStore.length > 40) notifStore.length = 40;
        if (notifBd && !notifBd.hidden) renderNotifModalBody();
        return entry;
      },
      list() { return notifStore.slice(); },
      unreadCount() { return notifStore.filter((x) => x.unread).length; },
      markAllRead() {
        notifStore.forEach((x) => { x.unread = false; });
        renderNotifModalBody();
      },
      clear() {
        notifStore.length = 0;
        renderNotifModalBody();
      },
      openModal() {
        if (!notifBd) {
          notifBd = document.createElement("div");
          notifBd.id = "fdaiNotifBackdrop";
          notifBd.className = "fdai-kbd-backdrop";
          notifBd.hidden = true;
          const modal = document.createElement("div");
          modal.className = "fdai-diag-modal";
          modal.setAttribute("role", "dialog");
          modal.setAttribute("aria-modal", "true");
          modal.setAttribute("aria-labelledby", "fdaiNotifTitle");
          const head = document.createElement("div");
          head.className = "fdai-kbd-head";
          const h3 = document.createElement("h3");
          h3.id = "fdaiNotifTitle";
          h3.textContent = tUi("통합 알림 센터", "Notification Center");
          const acts = document.createElement("div");
          acts.className = "toolbar-inline";
          const readBtn = document.createElement("button");
          readBtn.type = "button";
          readBtn.className = "cs-btn cs-btn-sm";
          readBtn.textContent = tUi("모두 읽음", "Mark all read");
          readBtn.addEventListener("click", () => window.fdaiNotifications.markAllRead());
          const closeBtn = document.createElement("button");
          closeBtn.type = "button";
          closeBtn.className = "cs-btn cs-btn-sm";
          closeBtn.textContent = tUi("닫기 (Esc)", "Close (Esc)");
          closeBtn.addEventListener("click", () => { notifBd.hidden = true; });
          acts.append(readBtn, closeBtn);
          head.append(h3, acts);
          const list = document.createElement("div");
          list.id = "fdaiNotifList";
          list.className = "fdai-notif-list";
          modal.append(head, list);
          notifBd.appendChild(modal);
          notifBd.addEventListener("click", (e) => { if (e.target === notifBd) notifBd.hidden = true; });
          document.body.appendChild(notifBd);
        }
        if (!notifBd.hidden) { notifBd.hidden = true; return; }
        renderNotifModalBody();
        notifBd.hidden = false;
      },
    };
    window.addEventListener("offline", () => {
      window.fdaiNotifications.push({
        title: tUi("네트워크 연결 단절", "Network Disconnected"),
        body: tUi("콘솔 서버와의 연결이 끊겼습니다. 복구 시 자동 재연결됩니다.", "Lost connection to console server."),
        tone: "sre",
      });
    });
    window.addEventListener("online", () => {
      window.fdaiNotifications.push({
        title: tUi("네트워크 연결 복구", "Network Reconnected"),
        body: tUi("실시간 스트림과 운영 데이터를 다시 동기화합니다.", "Resyncing live telemetry."),
        tone: "live",
      });
    });
    document.addEventListener("keydown", (e) => {
      if (e.key === "Escape" && notifBd && !notifBd.hidden) {
        e.preventDefault();
        notifBd.hidden = true;
      } else if ((e.ctrlKey || e.metaKey) && e.shiftKey && String(e.key || "").toLowerCase() === "n") {
        e.preventDefault();
        window.fdaiNotifications.openModal();
      }
    });

    // W4-010: Universal Server Search helper wired for /api/v4/console/search
    window.fdaiUniversalSearch = async function fdaiUniversalSearch(query, limit) {
      try {
        const q = String(query || "").trim().slice(0, 128);
        const r = await fetch(`/api/v4/console/search?q=${encodeURIComponent(q)}&limit=${Number(limit) || 12}`, {
          headers: { Accept: "application/json" },
        });
        if (!r.ok) return { query: q, count: 0, items: [] };
        return await r.json();
      } catch (err) {
        window.__fdaiReportDiag("universal-search", err);
        return { query: "", count: 0, items: [] };
      }
    };

    /* === FDAI Console v4 Wave 5 Enterprise Suite (W5-004..016) === */
    // W5-007: Locale-aware number / percent / currency formatters (never fabricate 0 for unmeasured)
    const activeLocTag = () => (window.fdaiV4I18n && typeof window.fdaiV4I18n.isEn === "function" && window.fdaiV4I18n.isEn() ? "en-US" : "ko-KR");
    window.fdaiFormatNumber = function fdaiFormatNumber(val, maxFrac) {
      if (val === null || val === undefined || val === "") return tUi("미측정", "Not measured");
      const n = Number(val);
      if (!Number.isFinite(n)) return tUi("미측정", "Not measured");
      try {
        return new Intl.NumberFormat(activeLocTag(), { maximumFractionDigits: maxFrac == null ? 2 : maxFrac }).format(n);
      } catch (_e) { return String(n); }
    };
    window.fdaiFormatPercent = function fdaiFormatPercent(val, decimals) {
      if (val === null || val === undefined || val === "") return tUi("미측정", "Not measured");
      const n = Number(val);
      if (!Number.isFinite(n)) return tUi("미측정", "Not measured");
      const d = decimals == null ? 1 : decimals;
      return `${n.toFixed(d)}%`;
    };
    window.fdaiFormatCurrency = function fdaiFormatCurrency(val, currency) {
      if (val === null || val === undefined || val === "") return tUi("미측정", "Not measured");
      const n = Number(val);
      if (!Number.isFinite(n)) return tUi("미측정", "Not measured");
      const cur = String(currency || "USD").toUpperCase();
      try {
        return new Intl.NumberFormat(activeLocTag(), { style: "currency", currency: cur, maximumFractionDigits: cur === "KRW" ? 0 : 2 }).format(n);
      } catch (_e) { return `${cur} ${n.toFixed(2)}`; }
    };

    // W5-015: Wrap fdaiCopyText to record copy activity in session log
    if (typeof window.fdaiCopyText === "function" && !window.fdaiCopyText.__w5Wrapped) {
      const origCopy = window.fdaiCopyText;
      const wrappedCopy = async function (text, label) {
        const ok = await origCopy(text, label);
        if (ok) window.fdaiPushActivity(tUi("클립보드 복사", "Copied to Clipboard"), String(label || "text").slice(0, 80));
        return ok;
      };
      wrappedCopy.__w5Wrapped = true;
      window.fdaiCopyText = wrappedCopy;
    }

    // W5-014: Global clean print helper
    window.fdaiPrintView = function fdaiPrintView() {
      ["fdaiCmdBackdrop", "fdaiKbdBackdrop", "fdaiDiagBackdrop", "fdaiActivityBackdrop", "fdaiNotifBackdrop", "fdaiScratchBackdrop"].forEach((id) => {
        const el = document.getElementById(id);
        if (el) el.hidden = true;
      });
      window.fdaiPushActivity(tUi("화면 인쇄", "Print View"), document.getElementById("activePanelTitle")?.textContent?.trim() || panelFromLocation());
      if (typeof window.print === "function") window.print();
    };

    // W5-006: Focus / Presentation Mode (Ctrl+Shift+F)
    let focusExitBtn = null;
    const ensureFocusExitBtn = () => {
      if (focusExitBtn) return focusExitBtn;
      focusExitBtn = document.createElement("button");
      focusExitBtn.type = "button";
      focusExitBtn.id = "fdaiFocusExitBtn";
      focusExitBtn.className = "fdai-focus-exit-btn";
      focusExitBtn.hidden = true;
      focusExitBtn.textContent = tUi("집중 모드 종료 (Esc)", "Exit Focus Mode (Esc)");
      focusExitBtn.addEventListener("click", () => window.fdaiFocusMode.exit());
      document.body.appendChild(focusExitBtn);
      return focusExitBtn;
    };
    window.fdaiFocusMode = {
      isActive() { return document.getElementById("fdaiShellRoot")?.getAttribute("data-focus-mode") === "1"; },
      enter() {
        const root = document.getElementById("fdaiShellRoot");
        if (root) root.setAttribute("data-focus-mode", "1");
        ensureFocusExitBtn().hidden = false;
        window.fdaiPushActivity(tUi("집중 모드 시작", "Entered Focus Mode"), panelFromLocation());
        window.fdaiToast(tUi("집중 모드가 활성화되었습니다. Esc로 종료할 수 있습니다.", "Focus mode enabled. Press Esc to exit."));
        return true;
      },
      exit() {
        const root = document.getElementById("fdaiShellRoot");
        if (root) root.removeAttribute("data-focus-mode");
        if (focusExitBtn) focusExitBtn.hidden = true;
        return false;
      },
      toggle() { return this.isActive() ? this.exit() : this.enter(); },
    };

    // W5-005: Operator Scratchpad (Ctrl+Shift+S, localStorage persisted, snapshot append + .md export)
    const SCRATCH_KEY = "fdai_operator_scratchpad_v1";
    let scratchBd = null;
    const readScratch = () => {
      try { return String(localStorage.getItem(SCRATCH_KEY) || ""); } catch (err) { window.__fdaiReportDiag("scratch-read", err); return ""; }
    };
    const writeScratch = (text) => {
      try { localStorage.setItem(SCRATCH_KEY, String(text || "").slice(0, 32000)); } catch (err) { window.__fdaiReportDiag("scratch-write", err); }
    };
    window.fdaiScratchpad = {
      getText() { return readScratch(); },
      setText(txt) {
        writeScratch(txt);
        const ta = document.getElementById("fdaiScratchTa");
        if (ta && ta.value !== txt) ta.value = txt;
      },
      appendSnapshot(customTitle, customSummary) {
        const title = String(customTitle || document.getElementById("activePanelTitle")?.textContent?.trim() || panelFromLocation() || "Snapshot");
        const stamp = new Date().toISOString();
        const block = `\n## [${stamp}] ${title}\n- Path: \`${location.pathname}${location.search}\`\n${customSummary ? `- Summary: ${String(customSummary).trim()}\n` : ""}`;
        const next = (readScratch().trimEnd() + "\n" + block).trimStart();
        this.setText(next);
        window.fdaiPushActivity(tUi("메모장 스냅샷 추가", "Scratchpad Snapshot"), title);
        window.fdaiToast(tUi("운영자 메모장에 스냅샷을 추가했습니다.", "Snapshot added to Operator Scratchpad."));
        return next;
      },
      exportMarkdown() {
        const content = readScratch().trim() || `# FDAI Operator Scratchpad\n\n- Captured: ${new Date().toISOString()}\n`;
        const blob = new Blob([content + "\n"], { type: "text/markdown;charset=utf-8;" });
        const href = URL.createObjectURL(blob);
        const a = document.createElement("a");
        a.href = href;
        a.download = "fdai-operator-scratchpad.md";
        document.body.appendChild(a);
        a.click();
        a.remove();
        window.setTimeout(() => URL.revokeObjectURL(href), 2000);
        window.fdaiPushActivity(tUi("메모장 마크다운 내보내기", "Scratchpad Export"), "fdai-operator-scratchpad.md");
        window.fdaiToast(tUi("메모장을 마크다운(.md)으로 내보냈습니다.", "Scratchpad exported as Markdown."));
        return true;
      },
      openModal() {
        if (!scratchBd) {
          scratchBd = document.createElement("div");
          scratchBd.id = "fdaiScratchBackdrop";
          scratchBd.className = "fdai-kbd-backdrop";
          scratchBd.hidden = true;
          const modal = document.createElement("div");
          modal.className = "fdai-diag-modal";
          modal.setAttribute("role", "dialog");
          modal.setAttribute("aria-modal", "true");
          modal.setAttribute("aria-labelledby", "fdaiScratchTitle");
          const head = document.createElement("div");
          head.className = "fdai-kbd-head";
          const h3 = document.createElement("h3");
          h3.id = "fdaiScratchTitle";
          h3.textContent = tUi("운영자 빠른 메모장", "Operator Scratchpad");
          const acts = document.createElement("div");
          acts.className = "toolbar-inline";
          const snapBtn = document.createElement("button");
          snapBtn.type = "button";
          snapBtn.className = "cs-btn cs-btn-sm";
          snapBtn.textContent = tUi("현재 화면 스냅샷 삽입", "Insert Page Snapshot");
          snapBtn.addEventListener("click", () => window.fdaiScratchpad.appendSnapshot());
          const expBtn = document.createElement("button");
          expBtn.type = "button";
          expBtn.className = "cs-btn cs-btn-sm";
          expBtn.textContent = tUi(".md 내보내기", "Export .md");
          expBtn.addEventListener("click", () => window.fdaiScratchpad.exportMarkdown());
          const closeBtn = document.createElement("button");
          closeBtn.type = "button";
          closeBtn.className = "cs-btn cs-btn-sm";
          closeBtn.textContent = tUi("닫기 (Esc)", "Close (Esc)");
          closeBtn.addEventListener("click", () => { scratchBd.hidden = true; });
          acts.append(snapBtn, expBtn, closeBtn);
          head.append(h3, acts);
          const ta = document.createElement("textarea");
          ta.id = "fdaiScratchTa";
          ta.className = "fdai-scratchpad-ta";
          ta.setAttribute("aria-label", tUi("운영자 메모 입력", "Operator scratchpad notes"));
          ta.setAttribute("maxlength", "32000");
          ta.placeholder = tUi("장애 조사 메모, 승인 확인 사항, 추적 ID 등을 기록하세요 (브라우저 자동 저장)...", "Record triage notes, approval checks, trace IDs (auto-saved locally)...");
          const meta = document.createElement("div");
          meta.className = "fdai-scratchpad-meta";
          const charLbl = document.createElement("span");
          charLbl.id = "fdaiScratchChars";
          const clrBtn = document.createElement("button");
          clrBtn.type = "button";
          clrBtn.className = "cs-btn cs-btn-sm";
          clrBtn.textContent = tUi("비우기", "Clear");
          clrBtn.addEventListener("click", () => { window.fdaiScratchpad.setText(""); charLbl.textContent = "0 / 32,000"; });
          meta.append(charLbl, clrBtn);
          ta.addEventListener("input", () => {
            writeScratch(ta.value);
            charLbl.textContent = `${ta.value.length} / 32,000`;
          });
          modal.append(head, ta, meta);
          scratchBd.appendChild(modal);
          scratchBd.addEventListener("click", (e) => { if (e.target === scratchBd) scratchBd.hidden = true; });
          document.body.appendChild(scratchBd);
        }
        if (!scratchBd.hidden) { scratchBd.hidden = true; return; }
        const ta = document.getElementById("fdaiScratchTa");
        const ch = document.getElementById("fdaiScratchChars");
        const cur = readScratch();
        if (ta) ta.value = cur;
        if (ch) ch.textContent = `${cur.length} / 32,000`;
        scratchBd.hidden = false;
        if (ta) ta.focus();
      },
    };

    // W5-004: Workspace Profile Backup / Restore with strict schema & open-redirect validation
    window.fdaiWorkspaceProfile = {
      buildSnapshot() {
        return {
          schema: "fdai-console-workspace-profile/v1",
          exported_at: new Date().toISOString(),
          theme: localStorage.getItem("fdai_console_theme_v1") || "light",
          density: localStorage.getItem("fdai_console_density_v1") || "comfortable",
          font_scale: window.fdaiFontScale ? window.fdaiFontScale.get() : "100",
          refresh_interval: window.fdaiRefreshControl ? window.fdaiRefreshControl.get() : "30s",
          pinned_panels: (() => { try { return JSON.parse(localStorage.getItem("fdai_pinned_panels_v1") || "[]"); } catch (_e) { return []; } })(),
          saved_views: window.fdaiSavedViews ? window.fdaiSavedViews.list() : [],
        };
      },
      exportProfile() {
        const snap = this.buildSnapshot();
        const blob = new Blob([JSON.stringify(snap, null, 2) + "\n"], { type: "application/json;charset=utf-8;" });
        const href = URL.createObjectURL(blob);
        const a = document.createElement("a");
        a.href = href;
        a.download = "fdai-workspace-profile.json";
        document.body.appendChild(a);
        a.click();
        a.remove();
        window.setTimeout(() => URL.revokeObjectURL(href), 2000);
        window.fdaiPushActivity(tUi("워크스페이스 설정 백업", "Workspace Profile Backup"), "fdai-workspace-profile.json");
        window.fdaiToast(tUi("워크스페이스 환경설정을 JSON으로 백업했습니다.", "Workspace profile exported as JSON."));
        return snap;
      },
      importProfile(rawJson) {
        try {
          const parsed = typeof rawJson === "string" ? JSON.parse(rawJson) : rawJson;
          if (!parsed || typeof parsed !== "object" || parsed.schema !== "fdai-console-workspace-profile/v1") {
            return { ok: false, reason: "invalid_schema" };
          }
          if (["light", "dark", "system"].includes(parsed.theme) && typeof window.fdaiSetTheme === "function") {
            window.fdaiSetTheme(parsed.theme);
          }
          if (["comfortable", "compact"].includes(parsed.density)) {
            applyDensity(parsed.density);
          }
          if (["100", "110", "120"].includes(String(parsed.font_scale)) && window.fdaiFontScale) {
            applyFontScale(String(parsed.font_scale));
          }
          if (["15s", "30s", "60s", "paused"].includes(parsed.refresh_interval)) {
            localStorage.setItem("fdai_refresh_interval_v1", parsed.refresh_interval);
          }
          if (Array.isArray(parsed.pinned_panels)) {
            const safePins = parsed.pinned_panels.filter((p) => typeof p === "string" && /^[a-z0-9-]+$/.test(p)).slice(0, 8);
            localStorage.setItem("fdai_pinned_panels_v1", JSON.stringify(safePins));
          }
          if (Array.isArray(parsed.saved_views)) {
            const safeViews = parsed.saved_views
              .filter((v) => v && typeof v.id === "string" && typeof v.name === "string" && typeof v.url === "string" && v.url.startsWith("/") && !v.url.startsWith("//"))
              .slice(0, 16)
              .map((v) => ({ id: v.id.slice(0, 32), name: v.name.slice(0, 64), url: v.url.slice(0, 512), panel: String(v.panel || "").slice(0, 64), density: v.density === "compact" ? "compact" : "comfortable", savedAt: String(v.savedAt || "") }));
            localStorage.setItem("fdai_saved_views_v1", JSON.stringify(safeViews));
          }
          window.fdaiPushActivity(tUi("워크스페이스 설정 복원", "Workspace Profile Restored"), parsed.exported_at || "imported");
          window.fdaiToast(tUi("워크스페이스 환경설정이 복원되었습니다.", "Workspace profile restored."));
          return { ok: true };
        } catch (err) {
          window.__fdaiReportDiag("profile-import", err);
          return { ok: false, reason: "parse_error" };
        }
      },
      promptImport() {
        const inp = document.createElement("input");
        inp.type = "file";
        inp.accept = ".json,application/json";
        inp.addEventListener("change", () => {
          const f = inp.files && inp.files[0];
          if (!f) return;
          const reader = new FileReader();
          reader.onload = () => {
            const res = window.fdaiWorkspaceProfile.importProfile(String(reader.result || ""));
            if (!res.ok) window.fdaiToast(tUi("유효하지 않은 환경설정 파일입니다.", "Invalid workspace profile file."));
          };
          reader.readAsText(f);
        });
        inp.click();
      },
    };

    document.addEventListener("keydown", (e) => {
      if (e.key === "Escape") {
        if (scratchBd && !scratchBd.hidden) { e.preventDefault(); scratchBd.hidden = true; return; }
        if (window.fdaiFocusMode.isActive()) { e.preventDefault(); window.fdaiFocusMode.exit(); return; }
      }
      if ((e.ctrlKey || e.metaKey) && e.shiftKey) {
        const k = String(e.key || "").toLowerCase();
        if (k === "s") { e.preventDefault(); window.fdaiScratchpad.openModal(); }
        else if (k === "f") { e.preventDefault(); window.fdaiFocusMode.toggle(); }
      }
    });

    // W5-016 & W6-004..018: Wave 6 Multi-Tab Sync, Shift Handover, Timezone, High Contrast & Unified Console API
    // W6-006: Global Timezone Controller (KST <-> UTC, localStorage persisted)
    const TZ_KEY = "fdai_console_tz_v1";
    const readTz = () => {
      try { return localStorage.getItem(TZ_KEY) === "UTC" ? "UTC" : "Asia/Seoul"; } catch (_e) { return "Asia/Seoul"; }
    };
    window.fdaiTimezone = {
      get() { return readTz(); },
      label() { return readTz() === "UTC" ? "UTC" : "KST"; },
      set(tz, opts) {
        const next = String(tz || "").toUpperCase() === "UTC" ? "UTC" : "Asia/Seoul";
        try { localStorage.setItem(TZ_KEY, next); } catch (err) { window.__fdaiReportDiag("tz-save", err); }
        document.documentElement.setAttribute("data-fdai-tz", next);
        window.dispatchEvent(new CustomEvent("fdai:timezone-change", { detail: { timezone: next, label: next === "UTC" ? "UTC" : "KST" } }));
        if (typeof window.fdaiRefreshRelativeTimes === "function") window.fdaiRefreshRelativeTimes();
        if (!(opts && opts.silent)) {
          if (window.fdaiTabSync) window.fdaiTabSync.post({ kind: "tz", value: next });
          window.fdaiPushActivity(tUi("시간대 전환", "Timezone Changed"), next);
          window.fdaiToast(next === "UTC" ? tUi("표시 시간대가 UTC로 전환되었습니다.", "Timezone switched to UTC.") : tUi("표시 시간대가 KST (Asia/Seoul)로 전환되었습니다.", "Timezone switched to KST (Asia/Seoul)."));
        }
        return next;
      },
      toggle() { return this.set(readTz() === "UTC" ? "Asia/Seoul" : "UTC"); },
      format(isoOrMs, opts) {
        if (isoOrMs === null || isoOrMs === undefined || isoOrMs === "") return tUi("미측정", "Not measured");
        const d = typeof isoOrMs === "number" ? new Date(isoOrMs) : new Date(String(isoOrMs));
        if (Number.isNaN(d.getTime())) return String(isoOrMs);
        const tz = readTz();
        const timeOnly = Boolean(opts && opts.timeOnly);
        try {
          const fmtOpts = timeOnly
            ? { timeZone: tz, hour: "2-digit", minute: "2-digit", second: "2-digit", hour12: false }
            : { timeZone: tz, year: "numeric", month: "2-digit", day: "2-digit", hour: "2-digit", minute: "2-digit", second: "2-digit", hour12: false };
          const formatted = new Intl.DateTimeFormat(activeLocTag(), fmtOpts).format(d);
          return `${formatted} ${tz === "UTC" ? "UTC" : "KST"}`;
        } catch (_e) {
          return d.toISOString();
        }
      },
    };
    document.documentElement.setAttribute("data-fdai-tz", readTz());

    // W6-007: Global High Contrast Controller (normal <-> high, WCAG AAA)
    const CONTRAST_KEY = "fdai_console_contrast_v1";
    const applyContrast = (mode, opts) => {
      const m = mode === "high" ? "high" : "normal";
      if (m === "high") document.documentElement.setAttribute("data-contrast", "high");
      else document.documentElement.removeAttribute("data-contrast");
      try { localStorage.setItem(CONTRAST_KEY, m); } catch (err) { window.__fdaiReportDiag("contrast-save", err); }
      if (!(opts && opts.silent)) {
        if (window.fdaiTabSync) window.fdaiTabSync.post({ kind: "contrast", value: m });
        window.fdaiPushActivity(tUi("대비 모드 전환", "Contrast Changed"), m);
        window.fdaiToast(m === "high" ? tUi("고대비 모드(WCAG AAA)가 활성화되었습니다.", "High Contrast mode (WCAG AAA) enabled.") : tUi("표준 대비 모드로 복귀했습니다.", "Switched to Standard contrast."));
      }
      return m;
    };
    try {
      if (localStorage.getItem(CONTRAST_KEY) === "high") applyContrast("high", { silent: true });
    } catch (err) { window.__fdaiReportDiag("contrast-init", err); }
    window.fdaiContrast = {
      get() { return document.documentElement.getAttribute("data-contrast") === "high" ? "high" : "normal"; },
      set(mode) { return applyContrast(mode); },
      toggle() { return applyContrast(this.get() === "high" ? "normal" : "high"); },
    };

    // W6-004 & W6-011 & W6-018: Multi-Tab Real-Time Sync (BroadcastChannel + storage fallback)
    const TAB_SYNC_CH = "fdai_console_sync_v1";
    const TAB_ID = "tab-" + Math.random().toString(36).slice(2, 10);
    let bc = null;
    try {
      if (typeof window.BroadcastChannel === "function") {
        bc = new BroadcastChannel(TAB_SYNC_CH);
      }
    } catch (err) { window.__fdaiReportDiag("broadcast-init", err); }
    const handleSyncMsg = (msg) => {
      if (!msg || typeof msg !== "object" || msg.sender === TAB_ID) return;
      if (msg.kind === "theme" && typeof window.fdaiSetTheme === "function") window.fdaiSetTheme(msg.value);
      else if (msg.kind === "density") applyDensity(msg.value);
      else if (msg.kind === "fontScale") applyFontScale(msg.value);
      else if (msg.kind === "contrast") applyContrast(msg.value, { silent: true });
      else if (msg.kind === "tz") window.fdaiTimezone.set(msg.value, { silent: true });
      window.dispatchEvent(new CustomEvent("fdai:tab-sync", { detail: msg }));
    };
    if (bc) {
      bc.onmessage = (ev) => handleSyncMsg(ev && ev.data);
      window.addEventListener("pagehide", () => { try { bc.close(); } catch (_e) {} });
    }
    window.addEventListener("storage", (ev) => {
      if (!ev || !ev.key) return;
      if (ev.key === THEME_KEY && ev.newValue) handleSyncMsg({ kind: "theme", value: ev.newValue, sender: "storage" });
      else if (ev.key === DENSITY_KEY && ev.newValue) handleSyncMsg({ kind: "density", value: ev.newValue, sender: "storage" });
      else if (ev.key === FONT_SCALE_KEY && ev.newValue) handleSyncMsg({ kind: "fontScale", value: ev.newValue, sender: "storage" });
      else if (ev.key === CONTRAST_KEY && ev.newValue) handleSyncMsg({ kind: "contrast", value: ev.newValue, sender: "storage" });
      else if (ev.key === TZ_KEY && ev.newValue) handleSyncMsg({ kind: "tz", value: ev.newValue, sender: "storage" });
    });
    window.fdaiTabSync = {
      channelName: TAB_SYNC_CH,
      tabId: TAB_ID,
      supported: Boolean(bc),
      post(payload) {
        const msg = Object.assign({ sender: TAB_ID, ts: Date.now() }, payload || {});
        if (bc) {
          try { bc.postMessage(msg); } catch (err) { window.__fdaiReportDiag("broadcast-post", err); }
        }
        return msg;
      },
      broadcastPreferences() {
        const snap = {
          kind: "preferences_bundle",
          theme: document.documentElement.getAttribute("data-theme-pref") || "light",
          density: document.getElementById("fdaiShellRoot")?.getAttribute("data-density") || "comfortable",
          fontScale: window.fdaiFontScale ? window.fdaiFontScale.get() : "100",
          contrast: window.fdaiContrast.get(),
          tz: window.fdaiTimezone.get(),
        };
        this.post(snap);
        window.fdaiToast(tUi("열려있는 모든 콘솔 탭에 환경설정을 동기화했습니다.", "Preferences synced across all open console tabs."));
        return snap;
      },
    };

    // W6-005 & W6-017: Shift Handover Package Generator (.md, secret-redacted)
    const redactMarkdownSecrets = (raw) => String(raw || "")
      .replace(/Bearer\s+[A-Za-z0-9._-]{12,}/gi, "Bearer ***REDACTED***")
      .replace(/((?:token|secret|password|api[_-]?key)\s*[:=]\s*)([^\s,;]+)/gi, "$1***REDACTED***");
    window.fdaiShiftHandover = {
      generateMarkdown() {
        const tzNow = window.fdaiTimezone.format(Date.now());
        const notifs = window.fdaiNotifications ? window.fdaiNotifications.list() : [];
        const acts = Array.isArray(window.__fdaiActivityLog) ? window.__fdaiActivityLog.slice(0, 15) : [];
        const perf = window.__fdaiPerfMetrics || { p50Ms: 0, maxMs: 0, slowCount: 0 };
        const errs = Array.isArray(window.__fdaiLastLiveErrors) ? window.__fdaiLastLiveErrors.slice(-5) : [];
        const scratch = window.fdaiScratchpad ? window.fdaiScratchpad.getText().trim() : "";
        let pins = [];
        try { pins = JSON.parse(localStorage.getItem("fdai_pinned_panels_v1") || "[]"); } catch (_e) {}
        const lines = [
          "# FDAI Shift Handover Package",
          "",
          `- **Generated At**: ${tzNow}`,
          `- **Active Screen**: \`${location.pathname}${location.search}\``,
          `- **Runtime Latency**: p50 ${perf.p50Ms}ms · max ${perf.maxMs}ms · slow(>3s) ${perf.slowCount}`,
          `- **Pinned Views**: ${Array.isArray(pins) && pins.length ? pins.map((p) => `\`${p}\``).join(", ") : "(none)"}`,
          "",
          "## 1. Active Notifications (" + notifs.length + ")",
          ...(notifs.length ? notifs.map((n) => `- [${n.unread ? "UNREAD" : "read"}] **${n.title}**${n.count > 1 ? ` (×${n.count})` : ""}${n.body ? ` — ${n.body}` : ""}`) : ["- (No active notifications)"]),
          "",
          "## 2. Operator Scratchpad Notes",
          scratch ? scratch : "_(No scratchpad notes recorded)_",
          "",
          "## 3. Recent Session Activity (" + acts.length + ")",
          ...(acts.length ? acts.map((a) => `- \`${window.fdaiTimezone.format(a.ts)}\` **${a.title}**${a.detail ? ` — ${a.detail}` : ""}`) : ["- (No recorded session actions)"]),
          "",
          "## 4. Recent Runtime Diagnostics (" + errs.length + ")",
          ...(errs.length ? errs.map((e) => `- \`${e.scope}\`: ${e.message}`) : ["- 0 recent runtime diagnostics"]),
        ];
        return redactMarkdownSecrets(lines.join("\n") + "\n");
      },
      download() {
        const md = this.generateMarkdown();
        const blob = new Blob([md], { type: "text/markdown;charset=utf-8;" });
        const href = URL.createObjectURL(blob);
        const a = document.createElement("a");
        a.href = href;
        const stamp = new Date().toISOString().slice(0, 16).replace(/[:T]/g, "-");
        a.download = `fdai-shift-handover-${stamp}.md`;
        document.body.appendChild(a);
        a.click();
        a.remove();
        window.setTimeout(() => URL.revokeObjectURL(href), 2000);
        window.fdaiPushActivity(tUi("교대근무 핸드오버 생성", "Shift Handover Generated"), a.download);
        window.fdaiToast(tUi("교대근무 핸드오버 패키지(.md)를 다운로드했습니다.", "Shift Handover package (.md) downloaded."));
        return md;
      },
    };

    // W6-012: Extend workspaceProfile snapshot/import with contrast & timezone
    if (window.fdaiWorkspaceProfile) {
      const origSnap = window.fdaiWorkspaceProfile.buildSnapshot.bind(window.fdaiWorkspaceProfile);
      const origImp = window.fdaiWorkspaceProfile.importProfile.bind(window.fdaiWorkspaceProfile);
      window.fdaiWorkspaceProfile.buildSnapshot = () => Object.assign(origSnap(), {
        contrast: window.fdaiContrast.get(),
        timezone: window.fdaiTimezone.get(),
      });
      window.fdaiWorkspaceProfile.importProfile = (raw) => {
        const res = origImp(raw);
        if (res && res.ok) {
          try {
            const p = typeof raw === "string" ? JSON.parse(raw) : raw;
            if (p && (p.contrast === "high" || p.contrast === "normal")) applyContrast(p.contrast, { silent: true });
            if (p && (p.timezone === "UTC" || p.timezone === "Asia/Seoul")) window.fdaiTimezone.set(p.timezone, { silent: true });
          } catch (_e) {}
        }
        return res;
      };
    }

    document.addEventListener("keydown", (e) => {
      if ((e.ctrlKey || e.metaKey) && e.shiftKey) {
        const k = String(e.key || "").toLowerCase();
        if (k === "h") { e.preventDefault(); window.fdaiShiftHandover.download(); }
        else if (k === "t" && !isTypingTarget(e.target)) { e.preventDefault(); window.fdaiTimezone.toggle(); }
      }
    });

    /* === FDAI Console v4 Wave 7 On-Call War Room, Checklist, Storage Doctor & Clipboard History === */
    // W7-007 & W7-017: Redacted Clipboard History (max 10 items)
    const clipHistory = [];
    let clipBd = null;
    const renderClipModalBody = () => {
      const host = document.getElementById("fdaiClipList");
      if (!host) return;
      host.replaceChildren();
      if (!clipHistory.length) {
        const empty = document.createElement("div");
        empty.className = "fdai-activity-meta";
        empty.textContent = tUi("최근 복사한 항목이 없습니다.", "No clipboard history yet.");
        host.appendChild(empty);
        return;
      }
      clipHistory.forEach((item) => {
        const row = document.createElement("div");
        row.className = "fdai-clip-item";
        const top = document.createElement("div");
        top.style.cssText = "display:flex;align-items:center;justify-content:space-between;gap:8px";
        const lbl = document.createElement("strong");
        lbl.textContent = `${item.label} · ${window.fdaiTimezone.format(item.ts, { timeOnly: true })}`;
        const recopy = document.createElement("button");
        recopy.type = "button";
        recopy.className = "cs-btn cs-btn-sm";
        recopy.textContent = tUi("다시 복사", "Copy again");
        recopy.addEventListener("click", () => window.fdaiCopyText(item.text, item.label));
        top.append(lbl, recopy);
        const prev = document.createElement("div");
        prev.className = "fdai-clip-preview";
        prev.textContent = item.text.slice(0, 260);
        row.append(top, prev);
        host.appendChild(row);
      });
    };
    window.fdaiClipboardHistory = {
      record(text, label) {
        const safe = redactMarkdownSecrets(String(text || "")).slice(0, 4000);
        if (!safe.trim()) return;
        clipHistory.unshift({ ts: Date.now(), label: String(label || "text").slice(0, 60), text: safe });
        if (clipHistory.length > 10) clipHistory.length = 10;
        if (clipBd && !clipBd.hidden) renderClipModalBody();
      },
      list() { return clipHistory.slice(); },
      clear() { clipHistory.length = 0; renderClipModalBody(); },
      openModal() {
        if (!clipBd) {
          clipBd = document.createElement("div");
          clipBd.id = "fdaiClipBackdrop";
          clipBd.className = "fdai-kbd-backdrop";
          clipBd.hidden = true;
          const modal = document.createElement("div");
          modal.className = "fdai-diag-modal";
          modal.setAttribute("role", "dialog");
          modal.setAttribute("aria-modal", "true");
          modal.setAttribute("aria-labelledby", "fdaiClipTitle");
          const head = document.createElement("div");
          head.className = "fdai-kbd-head";
          const h3 = document.createElement("h3");
          h3.id = "fdaiClipTitle";
          h3.textContent = tUi("최근 복사 이력 (시크릿 자동 마스킹)", "Clipboard History (Secret Redacted)");
          const closeBtn = document.createElement("button");
          closeBtn.type = "button";
          closeBtn.className = "cs-btn cs-btn-sm";
          closeBtn.textContent = tUi("닫기 (Esc)", "Close (Esc)");
          closeBtn.addEventListener("click", () => { clipBd.hidden = true; });
          head.append(h3, closeBtn);
          const list = document.createElement("div");
          list.id = "fdaiClipList";
          list.className = "fdai-activity-list";
          modal.append(head, list);
          clipBd.appendChild(modal);
          clipBd.addEventListener("click", (e) => { if (e.target === clipBd) clipBd.hidden = true; });
          document.body.appendChild(clipBd);
        }
        if (!clipBd.hidden) { clipBd.hidden = true; return; }
        renderClipModalBody();
        clipBd.hidden = false;
      },
    };
    if (typeof window.fdaiCopyText === "function" && !window.fdaiCopyText.__w7Wrapped) {
      const prevCopy = window.fdaiCopyText;
      const wrappedCopyW7 = async function (text, label) {
        const ok = await prevCopy(text, label);
        if (ok) window.fdaiClipboardHistory.record(text, label);
        return ok;
      };
      wrappedCopyW7.__w7Wrapped = true;
      window.fdaiCopyText = wrappedCopyW7;
    }

    // W7-006 & W7-016: Browser Storage Hygiene & Quota Doctor
    let storBd = null;
    window.fdaiStorageDoctor = {
      inspect() {
        const scan = (store) => {
          const items = [];
          let totalBytes = 0;
          try {
            for (let i = 0; i < store.length; i += 1) {
              const k = store.key(i);
              if (!k || !k.toLowerCase().includes("fdai")) continue;
              const v = store.getItem(k) || "";
              const bytes = (k.length + v.length) * 2;
              totalBytes += bytes;
              items.push({ key: k, bytes });
            }
          } catch (err) { window.__fdaiReportDiag("storage-inspect", err); }
          items.sort((a, b) => b.bytes - a.bytes);
          return { count: items.length, bytes: totalBytes, items };
        };
        const loc = scan(localStorage);
        const ses = scan(sessionStorage);
        return {
          local: loc,
          session: ses,
          total_keys: loc.count + ses.count,
          total_bytes: loc.bytes + ses.bytes,
          total_human: window.fdaiFormatBytes(loc.bytes + ses.bytes),
        };
      },
      clearTransientCaches() {
        let removed = 0;
        const transientKeys = ["fdai_recent_panels_v1", "fdai_v4_live_wave_v1"];
        transientKeys.forEach((k) => {
          try {
            if (sessionStorage.getItem(k) !== null) { sessionStorage.removeItem(k); removed += 1; }
          } catch (_e) {}
        });
        window.fdaiPushActivity(tUi("임시 캐시 정리", "Cleared Transient Caches"), `${removed} keys`);
        window.fdaiToast(tUi(`임시 세션 캐시 ${removed}건을 정리했습니다.`, `Cleared ${removed} transient cache entries.`));
        return removed;
      },
      openModal() {
        if (!storBd) {
          storBd = document.createElement("div");
          storBd.id = "fdaiStorBackdrop";
          storBd.className = "fdai-kbd-backdrop";
          storBd.hidden = true;
          const modal = document.createElement("div");
          modal.className = "fdai-diag-modal";
          modal.setAttribute("role", "dialog");
          modal.setAttribute("aria-modal", "true");
          modal.setAttribute("aria-labelledby", "fdaiStorTitle");
          const head = document.createElement("div");
          head.className = "fdai-kbd-head";
          const h3 = document.createElement("h3");
          h3.id = "fdaiStorTitle";
          h3.textContent = tUi("브라우저 스토리지 진단 · 캐시 관리", "Browser Storage Doctor");
          const acts = document.createElement("div");
          acts.className = "toolbar-inline";
          const clrBtn = document.createElement("button");
          clrBtn.type = "button";
          clrBtn.className = "cs-btn cs-btn-sm";
          clrBtn.textContent = tUi("임시 캐시 정리", "Clear Transient Caches");
          clrBtn.addEventListener("click", () => {
            window.fdaiStorageDoctor.clearTransientCaches();
            const pre = document.getElementById("fdaiStorPre");
            if (pre) pre.textContent = JSON.stringify(window.fdaiStorageDoctor.inspect(), null, 2);
          });
          const closeBtn = document.createElement("button");
          closeBtn.type = "button";
          closeBtn.className = "cs-btn cs-btn-sm";
          closeBtn.textContent = tUi("닫기 (Esc)", "Close (Esc)");
          closeBtn.addEventListener("click", () => { storBd.hidden = true; });
          acts.append(clrBtn, closeBtn);
          head.append(h3, acts);
          const pre = document.createElement("pre");
          pre.id = "fdaiStorPre";
          pre.className = "fdai-diag-pre";
          modal.append(head, pre);
          storBd.appendChild(modal);
          storBd.addEventListener("click", (e) => { if (e.target === storBd) storBd.hidden = true; });
          document.body.appendChild(storBd);
        }
        if (!storBd.hidden) { storBd.hidden = true; return; }
        const pre = document.getElementById("fdaiStorPre");
        if (pre) pre.textContent = JSON.stringify(window.fdaiStorageDoctor.inspect(), null, 2);
        storBd.hidden = false;
      },
    };

    // W7-005 & W7-011: Runbook Checklist (Ctrl+Shift+L, localStorage persisted, integrated into Shift Handover)
    const CHECKLIST_KEY = "fdai_runbook_checklist_v1";
    let chkBd = null;
    const readChecklist = () => {
      try {
        const arr = JSON.parse(localStorage.getItem(CHECKLIST_KEY) || "[]");
        return Array.isArray(arr) ? arr.filter((x) => x && typeof x.id === "string" && typeof x.title === "string").slice(0, 40) : [];
      } catch (_e) { return []; }
    };
    const writeChecklist = (arr) => {
      try { localStorage.setItem(CHECKLIST_KEY, JSON.stringify(arr.slice(0, 40))); } catch (err) { window.__fdaiReportDiag("checklist-save", err); }
    };
    const renderChecklistModal = () => {
      const host = document.getElementById("fdaiChecklistBody");
      const summary = document.getElementById("fdaiChecklistSummary");
      if (!host) return;
      const items = readChecklist();
      const doneCnt = items.filter((x) => x.done).length;
      if (summary) summary.textContent = `${doneCnt} / ${items.length} (${items.length ? Math.round((doneCnt / items.length) * 100) : 0}%)`;
      host.replaceChildren();
      if (!items.length) {
        const empty = document.createElement("div");
        empty.className = "fdai-activity-meta";
        empty.textContent = tUi("등록된 운영 체크리스트 항목이 없습니다.", "No runbook checklist items yet.");
        host.appendChild(empty);
        return;
      }
      items.forEach((it) => {
        const row = document.createElement("div");
        row.className = "fdai-checklist-item" + (it.done ? " is-done" : "");
        const left = document.createElement("label");
        left.style.cssText = "display:inline-flex;align-items:center;gap:8px;cursor:pointer;min-width:0";
        const cb = document.createElement("input");
        cb.type = "checkbox";
        cb.checked = Boolean(it.done);
        cb.addEventListener("change", () => window.fdaiRunbookChecklist.toggle(it.id));
        const sp = document.createElement("span");
        sp.textContent = it.title;
        left.append(cb, sp);
        const del = document.createElement("button");
        del.type = "button";
        del.className = "cs-btn cs-btn-sm";
        del.textContent = tUi("삭제", "Remove");
        del.addEventListener("click", () => window.fdaiRunbookChecklist.remove(it.id));
        row.append(left, del);
        host.appendChild(row);
      });
    };
    window.fdaiRunbookChecklist = {
      list() { return readChecklist(); },
      progress() {
        const items = readChecklist();
        const done = items.filter((x) => x.done).length;
        return { total: items.length, done, pct: items.length ? Math.round((done / items.length) * 100) : 0 };
      },
      add(title, href) {
        const clean = String(title || "").trim().slice(0, 160);
        if (!clean) return null;
        const safeHref = typeof href === "string" && href.startsWith("/") && !href.startsWith("//") ? href : (location.pathname + location.search);
        const entry = { id: "chk-" + Date.now().toString(36) + Math.random().toString(36).slice(2, 5), title: clean, href: safeHref, done: false, createdAt: new Date().toISOString() };
        const next = [entry, ...readChecklist()].slice(0, 40);
        writeChecklist(next);
        if (chkBd && !chkBd.hidden) renderChecklistModal();
        if (window.fdaiWarRoom) window.fdaiWarRoom.syncCounts();
        window.fdaiPushActivity(tUi("체크리스트 추가", "Checklist Added"), clean, safeHref);
        window.fdaiToast(tUi("운영 체크리스트에 항목을 추가했습니다.", "Added item to Runbook Checklist."));
        return entry;
      },
      toggle(id) {
        const next = readChecklist().map((x) => (x.id === id ? Object.assign({}, x, { done: !x.done }) : x));
        writeChecklist(next);
        renderChecklistModal();
        if (window.fdaiWarRoom) window.fdaiWarRoom.syncCounts();
        return true;
      },
      remove(id) {
        writeChecklist(readChecklist().filter((x) => x.id !== id));
        renderChecklistModal();
        if (window.fdaiWarRoom) window.fdaiWarRoom.syncCounts();
        return true;
      },
      clear() {
        writeChecklist([]);
        renderChecklistModal();
        if (window.fdaiWarRoom) window.fdaiWarRoom.syncCounts();
      },
      openModal() {
        if (!chkBd) {
          chkBd = document.createElement("div");
          chkBd.id = "fdaiChecklistBackdrop";
          chkBd.className = "fdai-kbd-backdrop";
          chkBd.hidden = true;
          const modal = document.createElement("div");
          modal.className = "fdai-diag-modal";
          modal.setAttribute("role", "dialog");
          modal.setAttribute("aria-modal", "true");
          modal.setAttribute("aria-labelledby", "fdaiChkTitle");
          const head = document.createElement("div");
          head.className = "fdai-kbd-head";
          const h3 = document.createElement("h3");
          h3.id = "fdaiChkTitle";
          h3.textContent = tUi("운영 체크리스트 (Runbook Checklist)", "Runbook Checklist");
          const sum = document.createElement("span");
          sum.id = "fdaiChecklistSummary";
          sum.className = "fdai-activity-meta";
          const closeBtn = document.createElement("button");
          closeBtn.type = "button";
          closeBtn.className = "cs-btn cs-btn-sm";
          closeBtn.textContent = tUi("닫기 (Esc)", "Close (Esc)");
          closeBtn.addEventListener("click", () => { chkBd.hidden = true; });
          const right = document.createElement("div");
          right.className = "toolbar-inline";
          right.append(sum, closeBtn);
          head.append(h3, right);
          const form = document.createElement("form");
          form.noValidate = true;
          form.style.cssText = "display:flex;gap:8px";
          const inp = document.createElement("input");
          inp.type = "text";
          inp.id = "fdaiChecklistInput";
          inp.className = "cs-input";
          inp.maxLength = 160;
          inp.style.flex = "1";
          inp.setAttribute("aria-label", tUi("체크리스트 항목 입력", "Checklist item"));
          inp.placeholder = tUi("점검할 운영 항목을 입력하고 Enter...", "Add an operational check and press Enter...");
          const addBtn = document.createElement("button");
          addBtn.type = "submit";
          addBtn.className = "cs-btn cs-btn-sm";
          addBtn.textContent = tUi("추가", "Add");
          form.append(inp, addBtn);
          form.addEventListener("submit", (e) => {
            e.preventDefault();
            if (inp.value.trim()) {
              window.fdaiRunbookChecklist.add(inp.value.trim());
              inp.value = "";
            }
          });
          const body = document.createElement("div");
          body.id = "fdaiChecklistBody";
          body.className = "fdai-checklist-list";
          modal.append(head, form, body);
          chkBd.appendChild(modal);
          chkBd.addEventListener("click", (e) => { if (e.target === chkBd) chkBd.hidden = true; });
          document.body.appendChild(chkBd);
        }
        if (!chkBd.hidden) { chkBd.hidden = true; return; }
        renderChecklistModal();
        chkBd.hidden = false;
        document.getElementById("fdaiChecklistInput")?.focus();
      },
    };

    // W7-011: Append Runbook Checklist section into Shift Handover markdown
    if (window.fdaiShiftHandover) {
      const origGen = window.fdaiShiftHandover.generateMarkdown.bind(window.fdaiShiftHandover);
      window.fdaiShiftHandover.generateMarkdown = () => {
        const base = origGen();
        const items = window.fdaiRunbookChecklist.list();
        const prog = window.fdaiRunbookChecklist.progress();
        const lines = [
          "",
          `## 5. Runbook Checklist (${prog.done}/${prog.total} · ${prog.pct}%)`,
          ...(items.length ? items.map((x) => `- [${x.done ? "x" : " "}] ${x.title}`) : ["- (No checklist items)"]),
        ];
        return redactMarkdownSecrets(base.trimEnd() + "\n" + lines.join("\n") + "\n");
      };
    }

    // W7-004 & W7-012: Global On-Call War Room Bar (Ctrl+Shift+W, Calm Slate neutral, pagehide timer cleanup)
    const WARROOM_KEY = "fdai_war_room_v1";
    let warBar = null;
    let warClockId = null;
    const ensureWarBar = () => {
      if (warBar) return warBar;
      warBar = document.createElement("div");
      warBar.id = "fdaiWarRoomBar";
      warBar.className = "fdai-warroom-bar";
      warBar.setAttribute("role", "region");
      warBar.setAttribute("aria-label", tUi("온콜 워룸 상단 바", "On-Call War Room Bar"));
      warBar.hidden = true;
      const left = document.createElement("div");
      left.className = "fdai-warroom-group";
      const tag = document.createElement("span");
      tag.className = "cs-badge tone-neutral";
      tag.textContent = tUi("온콜 워룸", "War Room");
      const clock = document.createElement("strong");
      clock.id = "fdaiWarClock";
      clock.className = "cell-mono";
      const stats = document.createElement("span");
      stats.id = "fdaiWarStats";
      left.append(tag, clock, stats);
      const right = document.createElement("div");
      right.className = "fdai-warroom-group";
      const mkLink = (lbl, href) => {
        const a = document.createElement("a");
        a.className = "cs-btn cs-btn-sm";
        a.href = href;
        a.textContent = lbl;
        return a;
      };
      const chkBtn = document.createElement("button");
      chkBtn.type = "button";
      chkBtn.className = "cs-btn cs-btn-sm";
      chkBtn.textContent = tUi("체크리스트", "Checklist");
      chkBtn.addEventListener("click", () => window.fdaiRunbookChecklist.openModal());
      const hoBtn = document.createElement("button");
      hoBtn.type = "button";
      hoBtn.className = "cs-btn cs-btn-sm";
      hoBtn.textContent = tUi("핸드오버 (.md)", "Handover (.md)");
      hoBtn.addEventListener("click", () => window.fdaiShiftHandover.download());
      const exitBtn = document.createElement("button");
      exitBtn.type = "button";
      exitBtn.className = "cs-btn cs-btn-sm";
      exitBtn.textContent = tUi("종료", "Exit");
      exitBtn.addEventListener("click", () => window.fdaiWarRoom.disable());
      right.append(mkLink(tUi("장애 대응", "Incidents"), "/operations/incidents"), mkLink(tUi("승인 요청", "Approvals"), "/operations/hil-queue"), chkBtn, hoBtn, exitBtn);
      warBar.append(left, right);
      const topbar = document.getElementById("fdaiTopbar");
      if (topbar && topbar.parentElement) topbar.insertAdjacentElement("afterend", warBar);
      else document.body.insertBefore(warBar, document.body.firstChild);
      return warBar;
    };
    const updateWarClock = () => {
      const c = document.getElementById("fdaiWarClock");
      if (c) c.textContent = window.fdaiTimezone.format(Date.now(), { timeOnly: true });
    };
    window.fdaiWarRoom = {
      isActive() { return document.getElementById("fdaiShellRoot")?.getAttribute("data-war-room") === "1"; },
      syncCounts() {
        const s = document.getElementById("fdaiWarStats");
        if (!s) return;
        const unread = window.fdaiNotifications ? window.fdaiNotifications.unreadCount() : 0;
        const prog = window.fdaiRunbookChecklist.progress();
        s.textContent = tUi(`미읽음 알림 ${unread}건 · 체크리스트 ${prog.done}/${prog.total}`, `${unread} unread · Checklist ${prog.done}/${prog.total}`);
      },
      enable(opts) {
        ensureWarBar().hidden = false;
        document.getElementById("fdaiShellRoot")?.setAttribute("data-war-room", "1");
        try { localStorage.setItem(WARROOM_KEY, "1"); } catch (_e) {}
        updateWarClock();
        this.syncCounts();
        if (!warClockId) warClockId = window.setInterval(() => { if (document.visibilityState !== "hidden") updateWarClock(); }, 1000);
        if (!(opts && opts.silent)) {
          window.fdaiPushActivity(tUi("온콜 워룸 활성화", "War Room Enabled"), panelFromLocation());
          window.fdaiToast(tUi("온콜 워룸 상단 바가 활성화되었습니다.", "On-Call War Room bar enabled."));
        }
        return true;
      },
      disable() {
        if (warBar) warBar.hidden = true;
        document.getElementById("fdaiShellRoot")?.removeAttribute("data-war-room");
        try { localStorage.removeItem(WARROOM_KEY); } catch (_e) {}
        if (warClockId) { window.clearInterval(warClockId); warClockId = null; }
        return false;
      },
      toggle() { return this.isActive() ? this.disable() : this.enable(); },
    };
    window.addEventListener("pagehide", () => { if (warClockId) { window.clearInterval(warClockId); warClockId = null; } });
    try {
      if (localStorage.getItem(WARROOM_KEY) === "1") window.fdaiWarRoom.enable({ silent: true });
    } catch (_e) {}

    // W7-013: Extend workspaceProfile with runbook_checklist & war_room
    if (window.fdaiWorkspaceProfile) {
      const origSnapW6 = window.fdaiWorkspaceProfile.buildSnapshot.bind(window.fdaiWorkspaceProfile);
      const origImpW6 = window.fdaiWorkspaceProfile.importProfile.bind(window.fdaiWorkspaceProfile);
      window.fdaiWorkspaceProfile.buildSnapshot = () => Object.assign(origSnapW6(), {
        war_room: window.fdaiWarRoom.isActive(),
        runbook_checklist: window.fdaiRunbookChecklist.list(),
      });
      window.fdaiWorkspaceProfile.importProfile = (raw) => {
        const res = origImpW6(raw);
        if (res && res.ok) {
          try {
            const p = typeof raw === "string" ? JSON.parse(raw) : raw;
            if (p && typeof p.war_room === "boolean") {
              if (p.war_room) window.fdaiWarRoom.enable({ silent: true });
              else window.fdaiWarRoom.disable();
            }
            if (p && Array.isArray(p.runbook_checklist)) {
              const safeChk = p.runbook_checklist
                .filter((x) => x && typeof x.id === "string" && typeof x.title === "string")
                .slice(0, 40)
                .map((x) => ({ id: x.id.slice(0, 32), title: x.title.slice(0, 160), href: typeof x.href === "string" && x.href.startsWith("/") && !x.href.startsWith("//") ? x.href : "/", done: Boolean(x.done), createdAt: String(x.createdAt || "") }));
              writeChecklist(safeChk);
            }
          } catch (_e) {}
        }
        return res;
      };
    }

    document.addEventListener("keydown", (e) => {
      if (e.key === "Escape") {
        if (chkBd && !chkBd.hidden) { e.preventDefault(); chkBd.hidden = true; return; }
        if (storBd && !storBd.hidden) { e.preventDefault(); storBd.hidden = true; return; }
        if (clipBd && !clipBd.hidden) { e.preventDefault(); clipBd.hidden = true; return; }
      }
      if ((e.ctrlKey || e.metaKey) && e.shiftKey) {
        const k = String(e.key || "").toLowerCase();
        if (k === "w" && !isTypingTarget(e.target)) { e.preventDefault(); window.fdaiWarRoom.toggle(); }
        else if (k === "l" && !isTypingTarget(e.target)) { e.preventDefault(); window.fdaiRunbookChecklist.openModal(); }
      }
    });

    // === FDAI Console v4 Wave 8 Perfection & Elegance Runtime (W8-021..W8-029) ===
    (() => {
      // W8-027: Global screen-reader polite live announcer
      const ensureAnnouncer = () => {
        let node = document.getElementById("fdaiSrAnnouncer");
        if (!node && document.body) {
          node = document.createElement("div");
          node.id = "fdaiSrAnnouncer";
          node.className = "fdai-sr-announcer";
          node.setAttribute("role", "status");
          node.setAttribute("aria-live", "polite");
          node.setAttribute("aria-atomic", "true");
          document.body.appendChild(node);
        }
        return node;
      };
      let w8AnnounceClearId = null;
      window.fdaiAnnounce = function fdaiAnnounce(message) {
        const msg = String(message || "").trim();
        if (!msg) return;
        const node = ensureAnnouncer();
        if (!node) return;
        node.textContent = "";
        window.requestAnimationFrame(() => {
          node.textContent = msg;
        });
        if (w8AnnounceClearId) window.clearTimeout(w8AnnounceClearId);
        w8AnnounceClearId = window.setTimeout(() => {
          if (node) node.textContent = "";
        }, 4000);
      };

      // W8-026: DOM-only Empty State & Copy Chip factories (zero innerHTML)
      window.fdaiEmptyState = {
        create(opts) {
          const cfg = opts || {};
          const wrap = document.createElement("div");
          wrap.className = cfg.error ? "fdai-error-recover" : "fdai-empty-elegant";
          wrap.setAttribute("role", cfg.error ? "alert" : "status");
          const title = document.createElement("p");
          title.className = cfg.error ? "fdai-error-recover-title" : "fdai-empty-elegant-title";
          title.textContent = cfg.title || tUi("아직 수집되지 않은 항목", "No measured items yet");
          wrap.appendChild(title);
          if (cfg.description) {
            const desc = document.createElement("p");
            desc.className = cfg.error ? "fdai-error-recover-desc" : "fdai-empty-elegant-desc";
            desc.textContent = String(cfg.description);
            wrap.appendChild(desc);
          }
          if (typeof cfg.onRetry === "function") {
            const btn = document.createElement("button");
            btn.type = "button";
            btn.className = "cs-btn cs-btn-sm";
            btn.textContent = cfg.retryLabel || tUi("다시 조회", "Retry");
            btn.addEventListener("click", cfg.onRetry);
            wrap.appendChild(btn);
          }
          return wrap;
        },
      };

      window.fdaiCopyChip = {
        create(opts) {
          const cfg = opts || {};
          const btn = document.createElement("button");
          btn.type = "button";
          btn.className = "fdai-copy-chip";
          const val = String(cfg.value || "");
          btn.setAttribute("data-copy-value", val);
          btn.setAttribute("aria-label", cfg.ariaLabel || tUi("값 복사", "Copy value"));
          btn.textContent = cfg.label || val;
          return btn;
        },
      };
      document.addEventListener("click", (ev) => {
        const target = ev.target && ev.target.closest ? ev.target.closest(".fdai-copy-chip[data-copy-value]") : null;
        if (!target) return;
        const val = target.getAttribute("data-copy-value") || "";
        if (!val) return;
        if (typeof window.fdaiCopyText === "function") {
          window.fdaiCopyText(val, tUi("식별자를 클립보드에 복사했습니다.", "Copied identifier to clipboard."));
        } else if (navigator.clipboard && navigator.clipboard.writeText) {
          navigator.clipboard.writeText(val).catch(() => {});
        }
        target.classList.add("is-copied");
        window.fdaiAnnounce(tUi("복사되었습니다.", "Copied to clipboard."));
        window.setTimeout(() => target.classList.remove("is-copied"), 1500);
      });

      // W8-021: Global Keyboard Table Row Navigation (j / k / Enter / Home / End / Esc)
      let w8ActiveTableRow = null;
      const isRowVisible = (tr) => {
        if (!tr || !tr.isConnected) return false;
        const panel = tr.closest(".panel-view, section[data-panel], [data-panel-view]");
        if (panel && (panel.hidden || panel.classList.contains("hidden") || getComputedStyle(panel).display === "none")) return false;
        const rect = tr.getBoundingClientRect();
        return rect.width > 0 && rect.height > 0;
      };
      const collectNavRows = () => {
        const explicit = Array.from(document.querySelectorAll("tbody tr[data-fdai-nav-row='1']")).filter(isRowVisible);
        if (explicit.length > 0) return explicit;
        return Array.from(document.querySelectorAll(".table-wrap table tbody tr, table.cs-table tbody tr")).filter(isRowVisible);
      };
      const focusTableRow = (row) => {
        if (w8ActiveTableRow && w8ActiveTableRow !== row) w8ActiveTableRow.classList.remove("fdai-row-focused");
        w8ActiveTableRow = row || null;
        if (!w8ActiveTableRow) return false;
        w8ActiveTableRow.classList.add("fdai-row-focused");
        if (!w8ActiveTableRow.hasAttribute("tabindex")) w8ActiveTableRow.setAttribute("tabindex", "0");
        try { w8ActiveTableRow.scrollIntoView({ block: "nearest", behavior: "auto" }); } catch (_e) {}
        try { w8ActiveTableRow.focus({ preventScroll: true }); } catch (_e) {}
        return true;
      };
      window.fdaiTableNav = {
        step(delta) {
          const rows = collectNavRows();
          if (rows.length === 0) return false;
          const idx = w8ActiveTableRow ? rows.indexOf(w8ActiveTableRow) : -1;
          const nextIdx = idx < 0 ? (delta > 0 ? 0 : rows.length - 1) : Math.max(0, Math.min(rows.length - 1, idx + delta));
          return focusTableRow(rows[nextIdx]);
        },
        focusFirst() {
          const rows = collectNavRows();
          return rows.length > 0 ? focusTableRow(rows[0]) : false;
        },
        focusLast() {
          const rows = collectNavRows();
          return rows.length > 0 ? focusTableRow(rows[rows.length - 1]) : false;
        },
        activate() {
          if (!w8ActiveTableRow || !w8ActiveTableRow.isConnected) return false;
          const primary = w8ActiveTableRow.querySelector("button:not(:disabled), a[href]");
          if (primary) { primary.click(); return true; }
          w8ActiveTableRow.click();
          return true;
        },
        clear() {
          if (w8ActiveTableRow) w8ActiveTableRow.classList.remove("fdai-row-focused");
          w8ActiveTableRow = null;
        },
        getActiveRow: () => w8ActiveTableRow,
      };

      // W8-022: Two-Stroke Domain Quick Chords (g + o/p/a/g/e/c/l/s)
      const CHORD_ROUTES = [
        { key: "o", labelKo: "전체 현황", labelEn: "Overview", path: "/overview/dashboard" },
        { key: "p", labelKo: "운영", labelEn: "Operations", path: "/operations/live" },
        { key: "a", labelKo: "에이전트", labelEn: "Agents", path: "/agents" },
        { key: "g", labelKo: "거버넌스", labelEn: "Governance", path: "/governance/rules" },
        { key: "e", labelKo: "감사 · 이력", labelEn: "Evidence", path: "/evidence/audit" },
        { key: "c", labelKo: "채팅", labelEn: "Chat", path: "/chat" },
        { key: "l", labelKo: "실험실", labelEn: "Labs", path: "/labs" },
        { key: "s", labelKo: "설정", labelEn: "Settings", path: "/settings/general" },
      ];
      let w8ChordArmed = false;
      let w8ChordTimerId = null;
      let w8ChordHud = null;
      const ensureChordHud = () => {
        if (w8ChordHud && w8ChordHud.isConnected) return w8ChordHud;
        if (!document.body) return null;
        const hud = document.createElement("div");
        hud.id = "fdaiChordHud";
        hud.className = "fdai-chord-hud";
        hud.hidden = true;
        hud.setAttribute("role", "status");
        const head = document.createElement("div");
        head.style.fontWeight = "600";
        head.textContent = tUi("빠른 도메인 이동 (g + 키)", "Quick Domain Jump (g + key)");
        hud.appendChild(head);
        const grid = document.createElement("div");
        grid.className = "fdai-chord-grid";
        for (const item of CHORD_ROUTES) {
          const row = document.createElement("div");
          row.className = "fdai-chord-item";
          const k = document.createElement("kbd");
          k.className = "fdai-chord-key";
          k.textContent = item.key;
          const lbl = document.createElement("span");
          lbl.textContent = tUi(item.labelKo, item.labelEn);
          row.appendChild(k);
          row.appendChild(lbl);
          grid.appendChild(row);
        }
        hud.appendChild(grid);
        document.body.appendChild(hud);
        w8ChordHud = hud;
        return hud;
      };
      const disarmChord = () => {
        w8ChordArmed = false;
        if (w8ChordTimerId) { window.clearTimeout(w8ChordTimerId); w8ChordTimerId = null; }
        if (w8ChordHud) w8ChordHud.hidden = true;
      };
      window.fdaiQuickChord = {
        routes: CHORD_ROUTES.slice(),
        arm() {
          w8ChordArmed = true;
          const hud = ensureChordHud();
          if (hud) hud.hidden = false;
          if (w8ChordTimerId) window.clearTimeout(w8ChordTimerId);
          w8ChordTimerId = window.setTimeout(disarmChord, 1900);
        },
        disarm: disarmChord,
        isArmed: () => w8ChordArmed,
      };

      // W8-023: Smart Relative Time auto-updater (<time data-fdai-reltime="...">)
      const formatRelativeTimeKoEn = (isoStr) => {
        const ts = Date.parse(String(isoStr || ""));
        if (!Number.isFinite(ts)) return null;
        const diffSec = Math.round((Date.now() - ts) / 1000);
        if (Math.abs(diffSec) < 45) return tUi("방금 전", "just now");
        const absMin = Math.round(Math.abs(diffSec) / 60);
        if (absMin < 60) return diffSec >= 0 ? tUi(`${absMin}분 전`, `${absMin}m ago`) : tUi(`${absMin}분 후`, `in ${absMin}m`);
        const absHr = Math.round(absMin / 60);
        if (absHr < 24) return diffSec >= 0 ? tUi(`${absHr}시간 전`, `${absHr}h ago`) : tUi(`${absHr}시간 후`, `in ${absHr}h`);
        const absDay = Math.round(absHr / 24);
        return diffSec >= 0 ? tUi(`${absDay}일 전`, `${absDay}d ago`) : tUi(`${absDay}일 후`, `in ${absDay}d`);
      };
      const refreshRelTimes = () => {
        const nodes = document.querySelectorAll("[data-fdai-reltime]");
        for (const el of nodes) {
          const iso = el.getAttribute("data-fdai-reltime") || el.getAttribute("datetime") || "";
          const label = formatRelativeTimeKoEn(iso);
          if (!label) continue;
          if (el.textContent !== label) el.textContent = label;
          const exact = window.fdaiTimezone && typeof window.fdaiTimezone.format === "function" ? window.fdaiTimezone.format(iso) : iso;
          if (exact && el.getAttribute("title") !== exact) el.setAttribute("title", exact);
        }
      };
      window.fdaiRelTime = {
        refresh: refreshRelTimes,
        format: formatRelativeTimeKoEn,
      };
      refreshRelTimes();

      // W8-024: Connection Resilience & Offline Recovery Guard
      let w8ConnBanner = null;
      const ensureConnBanner = () => {
        if (w8ConnBanner && w8ConnBanner.isConnected) return w8ConnBanner;
        const topbar = document.querySelector(".topbar");
        if (!topbar || !topbar.parentNode) return null;
        const bar = document.createElement("div");
        bar.id = "fdaiConnBanner";
        bar.className = "fdai-conn-banner";
        bar.hidden = true;
        bar.setAttribute("role", "status");
        bar.setAttribute("aria-live", "polite");
        const left = document.createElement("div");
        left.style.display = "inline-flex";
        left.style.alignItems = "center";
        left.style.gap = "8px";
        const dot = document.createElement("span");
        dot.className = "fdai-conn-dot";
        dot.setAttribute("aria-hidden", "true");
        const msg = document.createElement("span");
        msg.id = "fdaiConnMsg";
        left.appendChild(dot);
        left.appendChild(msg);
        const retry = document.createElement("button");
        retry.type = "button";
        retry.className = "cs-btn cs-btn-xs";
        retry.textContent = tUi("지금 다시 연결", "Reconnect now");
        retry.addEventListener("click", () => { window.fdaiConnectionGuard.checkNow(); });
        bar.appendChild(left);
        bar.appendChild(retry);
        topbar.parentNode.insertBefore(bar, topbar.nextSibling);
        w8ConnBanner = bar;
        return bar;
      };
      const setConnBannerState = (state, message) => {
        const bar = ensureConnBanner();
        if (!bar) return;
        const msgEl = document.getElementById("fdaiConnMsg");
        bar.setAttribute("data-state", state);
        if (state === "online") {
          bar.hidden = true;
        } else {
          if (msgEl) msgEl.textContent = message;
          bar.hidden = false;
        }
      };
      window.fdaiConnectionGuard = {
        getState: () => (navigator.onLine ? "online" : "offline"),
        setState: setConnBannerState,
        async checkNow() {
          try {
            const res = await fetch("/healthz", { cache: "no-store" });
            if (res.ok) {
              setConnBannerState("online", "");
              window.fdaiAnnounce(tUi("콘솔 서버 연결이 정상입니다.", "Console server connection is healthy."));
              if (typeof window.fdaiToast === "function") window.fdaiToast(tUi("콘솔 서버 연결 정상", "Console server connected"));
              return true;
            }
          } catch (_e) {}
          setConnBannerState("degraded", tUi("콘솔 서버와 연결이 일시적으로 불안정합니다. 자동 재연결을 시도합니다.", "Connection to console server is degraded. Retrying automatically."));
          return false;
        },
      };
      window.addEventListener("offline", () => {
        setConnBannerState("offline", tUi("네트워크 오프라인 상태입니다. 연결이 복구되면 자동으로 동기화됩니다.", "You are offline. Live updates will resume automatically."));
        window.fdaiAnnounce(tUi("네트워크 연결이 끊어졌습니다.", "Network offline."));
      });
      window.addEventListener("online", () => {
        setConnBannerState("online", "");
        window.fdaiAnnounce(tUi("네트워크 연결이 복구되었습니다.", "Network connection restored."));
      });
      window.addEventListener("fdai:connection-state", (ev) => {
        const d = (ev && ev.detail) || {};
        if (d.state === "degraded") {
          setConnBannerState("degraded", d.message || tUi("실시간 스트림 재연결 중입니다.", "Reconnecting live stream."));
        } else if (d.state === "online") {
          setConnBannerState("online", "");
        }
      });

      // W8-025: Subtle Top Workspace Scroll Progress Indicator
      let w8ScrollProgressBar = null;
      let w8ScrollProgressRaf = 0;
      const ensureScrollProgress = () => {
        if (w8ScrollProgressBar && w8ScrollProgressBar.isConnected) return w8ScrollProgressBar;
        if (!document.body) return null;
        const track = document.createElement("div");
        track.className = "fdai-scroll-progress";
        track.setAttribute("aria-hidden", "true");
        const fill = document.createElement("div");
        fill.className = "fdai-scroll-progress-bar";
        track.appendChild(fill);
        document.body.appendChild(track);
        w8ScrollProgressBar = fill;
        return fill;
      };
      const updateScrollProgressFor = (scroller) => {
        const fill = ensureScrollProgress();
        if (!fill || !scroller) return;
        const maxScroll = Math.max(0, scroller.scrollHeight - scroller.clientHeight);
        const pct = maxScroll > 40 ? Math.min(100, Math.max(0, (scroller.scrollTop / maxScroll) * 100)) : 0;
        fill.style.width = `${pct.toFixed(1)}%`;
      };
      const bindScrollProgress = () => {
        const scroller = document.querySelector(".workspace, main.main-stage, #fdaiMain, .content-scroll") || document.scrollingElement;
        if (!scroller) return;
        const onScroll = () => {
          if (w8ScrollProgressRaf) return;
          w8ScrollProgressRaf = window.requestAnimationFrame(() => {
            w8ScrollProgressRaf = 0;
            updateScrollProgressFor(scroller);
          });
        };
        scroller.addEventListener("scroll", onScroll, { passive: true });
        updateScrollProgressFor(scroller);
      };
      if (document.readyState === "loading") document.addEventListener("DOMContentLoaded", bindScrollProgress, { once: true });
      else bindScrollProgress();
      window.fdaiScrollProgress = { refresh: bindScrollProgress };

      // W8-028: Recent Panels MRU History (up to 8 entries)
      const RECENT_PANELS_KEY = "fdai-console-recent-panels-v8";
      const readRecentPanels = () => {
        try {
          const raw = JSON.parse(localStorage.getItem(RECENT_PANELS_KEY) || "[]");
          return Array.isArray(raw) ? raw.filter((x) => x && typeof x.path === "string" && x.path.startsWith("/") && !x.path.startsWith("//")).slice(0, 8) : [];
        } catch (_e) { return []; }
      };
      const recordCurrentPanelVisit = () => {
        try {
          const path = location.pathname;
          if (!path || !path.startsWith("/") || path.startsWith("//")) return;
          const title = (document.querySelector(".page-title, h1")?.textContent || document.title || path).trim().slice(0, 80);
          const list = readRecentPanels().filter((x) => x.path !== path);
          list.unshift({ path, title, visitedAt: new Date().toISOString() });
          localStorage.setItem(RECENT_PANELS_KEY, JSON.stringify(list.slice(0, 8)));
        } catch (_e) {}
      };
      recordCurrentPanelVisit();
      window.fdaiRecentPanels = {
        list: readRecentPanels,
        record: recordCurrentPanelVisit,
        openModal() {
          const items = readRecentPanels();
          if (items.length === 0) {
            if (typeof window.fdaiToast === "function") window.fdaiToast(tUi("최근 방문 기록이 없습니다.", "No recent panel visits yet."));
            return;
          }
          let bd = document.getElementById("fdaiRecentPanelsModal");
          if (!bd) {
            bd = document.createElement("div");
            bd.id = "fdaiRecentPanelsModal";
            bd.className = "fdai-modal-backdrop";
            const dlg = document.createElement("section");
            dlg.className = "fdai-modal";
            dlg.setAttribute("role", "dialog");
            dlg.setAttribute("aria-modal", "true");
            const h = document.createElement("h3");
            h.textContent = tUi("최근 방문 패널 (MRU)", "Recently Visited Panels");
            const ul = document.createElement("div");
            ul.id = "fdaiRecentPanelsList";
            ul.className = "fdai-checklist-list";
            const closeBtn = document.createElement("button");
            closeBtn.type = "button";
            closeBtn.className = "cs-btn cs-btn-sm";
            closeBtn.style.marginTop = "12px";
            closeBtn.textContent = tUi("닫기", "Close");
            closeBtn.addEventListener("click", () => { bd.hidden = true; });
            dlg.appendChild(h);
            dlg.appendChild(ul);
            dlg.appendChild(closeBtn);
            bd.appendChild(dlg);
            bd.addEventListener("click", (ev) => { if (ev.target === bd) bd.hidden = true; });
            document.body.appendChild(bd);
          }
          const ul = document.getElementById("fdaiRecentPanelsList");
          if (ul) {
            ul.textContent = "";
            for (const it of items) {
              const a = document.createElement("a");
              a.className = "fdai-checklist-item";
              a.href = it.path;
              const left = document.createElement("span");
              left.textContent = it.title || it.path;
              const right = document.createElement("time");
              right.setAttribute("data-fdai-reltime", it.visitedAt || "");
              right.textContent = formatRelativeTimeKoEn(it.visitedAt) || it.path;
              a.appendChild(left);
              a.appendChild(right);
              ul.appendChild(a);
            }
          }
          bd.hidden = false;
        },
      };

      // Keyboard wiring for Table Nav (j/k/Enter/Esc) & Two-Stroke Domain Chord (g+key)
      document.addEventListener("keydown", (e) => {
        if (e.ctrlKey || e.metaKey || e.altKey) return;
        if (isTypingTarget(e.target)) return;
        if (typeof window.fdaiIsChatOpen === "function" && window.fdaiIsChatOpen()) return;
        const openModal = document.querySelector(".fdai-modal-backdrop:not([hidden]), .cmd-backdrop:not([hidden])");
        if (openModal) {
          if (e.key === "Escape") {
            const rbd = document.getElementById("fdaiRecentPanelsModal");
            if (rbd && !rbd.hidden) { e.preventDefault(); rbd.hidden = true; }
          }
          return;
        }
        const key = String(e.key || "");
        const lower = key.toLowerCase();
        if (w8ChordArmed) {
          const hit = CHORD_ROUTES.find((r) => r.key === lower);
          disarmChord();
          if (hit) {
            e.preventDefault();
            location.assign(hit.path);
            return;
          }
        }
        if (lower === "g" && !e.shiftKey) {
          e.preventDefault();
          window.fdaiQuickChord.arm();
          return;
        }
        if (lower === "j" && !e.shiftKey) {
          if (window.fdaiTableNav.step(1)) e.preventDefault();
        } else if (lower === "k" && !e.shiftKey) {
          if (window.fdaiTableNav.step(-1)) e.preventDefault();
        } else if (key === "Enter" && w8ActiveTableRow && document.activeElement === w8ActiveTableRow) {
          if (window.fdaiTableNav.activate()) e.preventDefault();
        } else if (key === "Escape" && w8ActiveTableRow) {
          window.fdaiTableNav.clear();
        }
      });

      window.addEventListener("pagehide", () => {
        disarmChord();
        if (w8RelTimeIntervalId) { window.clearInterval(w8RelTimeIntervalId); w8RelTimeIntervalId = null; }
        if (w8AnnounceClearId) { window.clearTimeout(w8AnnounceClearId); w8AnnounceClearId = null; }
        if (w8ScrollProgressRaf) { window.cancelAnimationFrame(w8ScrollProgressRaf); w8ScrollProgressRaf = 0; }
      });
    })();

    window.fdaiConsoleApi = {
      version: "v4-wave8",
      savedViews: window.fdaiSavedViews,
      notifications: window.fdaiNotifications,
      refreshControl: window.fdaiRefreshControl,
      fontScale: window.fdaiFontScale,
      scratchpad: window.fdaiScratchpad,
      focusMode: window.fdaiFocusMode,
      workspaceProfile: window.fdaiWorkspaceProfile,
      unsavedGuard: window.fdaiUnsavedGuard,
      tabSync: window.fdaiTabSync,
      shiftHandover: window.fdaiShiftHandover,
      timezone: window.fdaiTimezone,
      contrast: window.fdaiContrast,
      warRoom: window.fdaiWarRoom,
      runbookChecklist: window.fdaiRunbookChecklist,
      storageDoctor: window.fdaiStorageDoctor,
      clipboardHistory: window.fdaiClipboardHistory,
      tableNav: window.fdaiTableNav,
      quickChord: window.fdaiQuickChord,
      relTime: window.fdaiRelTime,
      connectionGuard: window.fdaiConnectionGuard,
      scrollProgress: window.fdaiScrollProgress,
      emptyState: window.fdaiEmptyState,
      copyChip: window.fdaiCopyChip,
      announce: window.fdaiAnnounce,
      recentPanels: window.fdaiRecentPanels,
      exportCsv: window.fdaiExportTableCsv,
      exportJsonl: window.fdaiExportJsonl,
      exportBrief: window.fdaiExportExecutiveBrief,
      copyText: window.fdaiCopyText,
      copyJson: window.fdaiCopyJson,
      highlightText: window.fdaiHighlightText,
      attachColumnPicker: window.fdaiAttachColumnPicker,
      setBusy: window.fdaiSetBusy,
      setTheme: window.fdaiSetTheme,
      toggleDensity: window.fdaiToggleDensity,
      printView: window.fdaiPrintView,
      universalSearch: window.fdaiUniversalSearch,
      format: {
        number: window.fdaiFormatNumber,
        percent: window.fdaiFormatPercent,
        currency: window.fdaiFormatCurrency,
        bytes: window.fdaiFormatBytes,
        durationMs: window.fdaiFormatDurationMs,
        timestamp: window.fdaiTimezone.format,
        relativeTime: window.fdaiRelTime.format,
      },
    };
  })();
})();
