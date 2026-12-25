(function () {
  "use strict";

  // Deduplicate redundant concurrent/burst GET /api/v1/* calls during page boot & hydration (B9)
  if (typeof window !== "undefined" && typeof window.fetch === "function" && !window.__fdaiGetDedupInstalled) {
    window.__fdaiGetDedupInstalled = true;
    const origFetch = window.fetch.bind(window);
    const inflight = new Map();
    const recentOk = new Map();
    const DEDUP_TTL_MS = 4000;
    window.fetch = function (input, init) {
      const rawUrl = typeof input === "string" ? input : (input && typeof input.url === "string" ? input.url : "");
      const method = String((init && init.method) || (input && input.method) || "GET").toUpperCase();
      const apiIdx = rawUrl.indexOf("/api/v1/");
      const key = apiIdx >= 0 ? rawUrl.slice(apiIdx) : "";
      const cacheable = method === "GET"
        && key.length > 0
        && !/\/(stream|events|health|ping)/.test(key)
        && !init?.signal
        && !(init && init.cache === "reload");
      if (key && method !== "GET" && method !== "HEAD") {
        // A write can change any answer, so the next read must not reuse an older one.
        const forget = () => { recentOk.clear(); inflight.clear(); window.__fdaiLastApiWriteAt = Date.now(); };
        forget();
        return origFetch(input, init).finally(forget);
      }
      if (!cacheable) return origFetch(input, init);
      const now = Date.now();
      const cached = recentOk.get(key);
      if (cached && now - cached.ts < DEDUP_TTL_MS) {
        return Promise.resolve(cached.resp.clone());
      }
      if (inflight.has(key)) {
        return inflight.get(key).then((r) => r.clone());
      }
      const p = origFetch(input, init).then((r) => {
        if (r && r.ok && inflight.get(key) === p) {
          recentOk.set(key, { ts: Date.now(), resp: r.clone() });
          if (recentOk.size > 64) {
            const k0 = recentOk.keys().next().value;
            if (k0) recentOk.delete(k0);
          }
        }
        return r;
      }).finally(() => {
        if (inflight.get(key) === p) inflight.delete(key);
      });
      inflight.set(key, p);
      return p.then((r) => r.clone());
    };
  }

  function tUi(ko, en) {
    if (window.fdaiV1I18n && typeof window.fdaiV1I18n.t === "function") {
      return window.fdaiV1I18n.t(ko, en);
    }
    let lang = "";
    try {
      const parsed = JSON.parse(localStorage.getItem("fdai-console-browser-prefs") || "{}");
      if (parsed && (parsed.lang === "en" || parsed.lang === "ko")) lang = parsed.lang;
    } catch (_e) { /* ignore storage restrictions */ }
    if (!lang) {
      lang = (window.fdaiV1Prefs && window.fdaiV1Prefs.lang) ||
        (document.documentElement && document.documentElement.lang) || "ko";
    }
    return String(lang).toLowerCase().startsWith("en") ? en : ko;
  }

  const ICONS = {
    chat: `<svg width="15" height="15" viewBox="0 0 20 20" fill="none" stroke="currentColor" stroke-width="1.7" aria-hidden="true"><path d="M4 5.5A2.5 2.5 0 016.5 3h7A2.5 2.5 0 0116 5.5v5A2.5 2.5 0 0113.5 13H9l-3.5 3v-3H6.5A2.5 2.5 0 014 10.5v-5z"/></svg>`,
    bell: `<svg width="15" height="15" viewBox="0 0 20 20" fill="none" stroke="currentColor" stroke-width="1.55" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M4 14h12l-1.6-2V8a4.4 4.4 0 0 0-8.8 0v4zM8.5 16.5a1.6 1.6 0 0 0 3 0"/></svg>`,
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
        { id: "resources", label: "리소스 현황", sub: true },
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
        { id: "vulnerability-risk", label: "취약점 · 노출 위험" },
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
        { id: "settings-scope", label: "관제 범위" },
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
        { id: "agent-gateway", label: "MCP · A2A 에이전트 연동", sub: true },
        { id: "threat-map", label: "실시간 해킹 탐지", sub: true },
        { id: "components-overview", label: "컴포넌트 카탈로그" },
        { id: "components-drawer", label: "우측 사이드바 (1:1)", sub: true },
        { id: "components-actions", label: "버튼 · 액션 예고", sub: true },
        { id: "components-data", label: "카드 · 테이블", sub: true },
        { id: "components-chat", label: "채팅 · 코드블록", sub: true },
        { id: "components-visuals", label: "모니터링 · 시각화", sub: true }
      ]
    }
  ];

  const STENCIL_CFG = (typeof window !== "undefined" && window.__FDAI_V1_STENCIL__) || null;
  const STENCIL_ACTIVE = Boolean(STENCIL_CFG && STENCIL_CFG.active);
  const STENCIL_ENABLED_SET = STENCIL_ACTIVE && Array.isArray(STENCIL_CFG.enabledPanels)
    ? new Set(STENCIL_CFG.enabledPanels)
    : null;
  function isStencilPanelEnabled(panelId) {
    if (!STENCIL_ACTIVE || !STENCIL_ENABLED_SET || !panelId) return true;
    return STENCIL_ENABLED_SET.has(panelId);
  }

  // <fdai-edition-link-kit>
  // Pure helpers mirroring stencil.rs `resolve_route_target`: which panel owns a console path, and
  // whether the running edition turned that panel off. Unknown paths never count as disabled.
  function panelIdForConsolePath(pathname) {
    const clean = String(pathname || "").replace(/\/+$/, "") || "/";
    const roots = {
      "/": "dashboard", "/overview": "dashboard", "/operations": "live", "/agents": "agents",
      "/governance": "rules", "/evidence": "audit", "/settings": "settings-general", "/labs": "labs",
      "/chat": "command-deck-chat", "/components": "components-overview", "/components-v2": "components-overview",
      "/changes": "change-requests", "/changes/requests": "change-requests",
      "/changes/calendar": "change-calendar", "/changes/policies": "change-policies",
      "/api/v1/advisor/export": "reports"
    };
    if (Object.prototype.hasOwnProperty.call(roots, clean)) return roots[clean];
    if (clean.startsWith("/chat/sessions/")) return "command-deck-chat";
    if (clean === "/agents/deliberations" || clean.startsWith("/agents/deliberations/")) return "agent-activity";
    if (/^\/(overview\/resources\/|overview\/dashboard-v2\/)?resource\//.test(clean)) return "resources";
    const parts = clean.slice(1).split("/");
    if (parts.length === 1) return parts[0];
    if (parts.length !== 2) return "";
    if (parts[0] === "settings") return `settings-${parts[1]}`;
    return ["overview", "operations", "agents", "governance", "evidence", "labs"].includes(parts[0]) ? parts[1] : "";
  }
  function isConsoleHrefDisabled(href, origin, disabledSet) {
    if (!href || !disabledSet || !disabledSet.size) return false;
    try {
      const url = new URL(href, origin);
      return url.origin === origin && disabledSet.has(panelIdForConsolePath(url.pathname));
    } catch (_e) {
      return false;
    }
  }
  // </fdai-edition-link-kit>
  const STENCIL_DISABLED_SET = new Set(STENCIL_ACTIVE && Array.isArray(STENCIL_CFG.disabledPanels) ? STENCIL_CFG.disabledPanels : []);
  window.fdaiIsPanelDisabled = (panelId) => STENCIL_DISABLED_SET.has(panelId);
  window.fdaiIsHrefDisabled = (href) => isConsoleHrefDisabled(href, location.origin, STENCIL_DISABLED_SET);

  const LAB_SUBPANELS = new Set([
    "aks-commerce",
    "assurance-twin",
    "forecast-learning",
    "conversation-assurance",
    "context-selection-comparisons",
    "agent-gateway",
    "threat-map",
    "components-overview",
    "components-drawer",
    "components-actions",
    "components-data",
    "components-chat",
    "components-visuals"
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
    ["code-security", "vulnerability-risk"],
    ["configuration-baselines", "vulnerability-risk"],
    ["processes", "workflow-apps"],
    ["scheduler-runs", "workflow-apps"],
    ["background-tasks", "workflow-apps"],
    ["change-calendar", "change-requests"],
    ["detection-readiness", "alert-quality"],
    ["automation-blueprints", "workflow-builder"],
    ["provision", "settings-provision"],
    ["onboarding", "settings-scope"],
    ["conversation-delivery", "settings-integrations"]
  ]);

  // <fdai-nav-child-panels>
  // Subtab-only panels stay discoverable: the explorer lists them as child links of their hub
  // and the command palette can search them. Labels mirror the hub tab's data-panel-title.
  const NAV_CHILD_PANELS = [
    { id: "gpu", parent: "live", label: "GPU 현황" },
    { id: "code-security", parent: "vulnerability-risk", label: "코드 보안" },
    { id: "configuration-baselines", parent: "vulnerability-risk", label: "설정 기준선" },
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
  function filterDomainItemsForStencil(items, isEnabled) {
    const allow = typeof isEnabled === "function" ? isEnabled : () => true;
    const out = [];
    const seen = new Set();
    (items || []).forEach((it) => {
      if (allow(it.id) === true) {
        if (!seen.has(it.id)) {
          seen.add(it.id);
          out.push(it);
        }
        return;
      }
      // Promote enabled child panels when their parent hub is excluded by stencil policy
      // (for example, `configuration-baselines` in the Lite edition when `vulnerability-risk` is disabled).
      navChildPanelsFor(it.id, allow).forEach((c) => {
        if (!seen.has(c.id)) {
          seen.add(c.id);
          out.push({ id: c.id, label: c.label, sub: Boolean(it.sub) });
        }
      });
    });
    return out;
  }
  // Session-scoped disclosure state for the explorer's collapsed sub menus.
  const EXPLORER_SUB_STORAGE_KEY = "fdai_explorer_sub_collapsed_v1";
  function parseExplorerSubCollapsed(raw) {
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

  if (STENCIL_ACTIVE && STENCIL_ENABLED_SET) {
    for (let i = NAV_DOMAINS.length - 1; i >= 0; i -= 1) {
      NAV_DOMAINS[i].items = filterDomainItemsForStencil(NAV_DOMAINS[i].items, isStencilPanelEnabled);
      if (NAV_DOMAINS[i].items.length === 0) {
        NAV_DOMAINS.splice(i, 1);
      }
    }
  }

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
      "code-security",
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
    NAV_CHILD_PANELS.forEach((c) => {
      if (!map.has(c.id) && map.has(c.parent)) {
        map.set(c.id, map.get(c.parent));
      }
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
      return `${file}#tab=${encodeURIComponent(panelId)}`;
    }
    if (!panelId) return "/overview/dashboard";
    if (panelId === "command-deck-chat") return "/chat";
    if (panelId === "agents") return "/agents";
    if (panelId === "labs") return "/labs";
    if (panelId === "provision" || panelId === "settings-provision") return "/settings/provision";
    if (panelId === "onboarding" || panelId === "settings-scope") return "/settings/scope";
    if (panelId === "conversation-delivery") return "/settings/integrations?tab=delivery";
    if (panelId === "automation-blueprints") return "/governance/automation-blueprints";
    if (panelId === "scheduled-continuations") return "/operations/workflow-apps";
    if (LAB_SUBPANELS.has(panelId)) return `/labs/${encodeURIComponent(panelId)}`;
    if (panelId.startsWith("settings-")) return `/settings/${encodeURIComponent(panelId.slice("settings-".length))}`;
    const dom = PANEL_DOMAIN_MAP.get(panelId);
    if (dom) return `/${encodeURIComponent(dom)}/${encodeURIComponent(panelId)}`;
    return `/${encodeURIComponent(panelId)}`;
  }

  // <fdai-resource-url-kit>
  // Pure helpers for Azure Portal-style clean hierarchical resource URLs:
  // /overview/resources/resource/scope-.../resource-group/.../managedclusters/aks-store-demo
  const OVERVIEW_RESOURCES_PREFIX = "/overview/resources/resource/";
  const LEGACY_DASHBOARD_V2_RESOURCE_PREFIX = "/overview/dashboard-v2/resource/";

  function isCleanResourceItemId(itemId) {
    const clean = itemId == null ? "" : String(itemId).trim();
    if (!clean || clean.length > 512 || !clean.includes("/")) return false;
    const normalized = clean.replace(/^\/+/, "").replace(/\/+$/, "");
    if (!normalized) return false;
    const segs = normalized.split("/");
    if (segs.some((s) => !s || s === "." || s === ".." || /[\u0000-\u001f\u007f?#\\]/.test(s))) {
      return false;
    }
    return true;
  }

  function encodeCleanResourcePath(itemId) {
    const normalized = String(itemId || "").trim().replace(/^\/+/, "").replace(/\/+$/, "");
    return OVERVIEW_RESOURCES_PREFIX + normalized
      .split("/")
      .map((seg) => encodeURIComponent(seg))
      .join("/");
  }

  function extractCleanResourceItemFromPath(pathname) {
    const p = String(pathname || "");
    let rest = "";
    if (p.startsWith(OVERVIEW_RESOURCES_PREFIX)) {
      rest = p.slice(OVERVIEW_RESOURCES_PREFIX.length);
    } else if (p.startsWith(LEGACY_DASHBOARD_V2_RESOURCE_PREFIX)) {
      rest = p.slice(LEGACY_DASHBOARD_V2_RESOURCE_PREFIX.length);
    } else if (p.startsWith("/resource/")) {
      rest = p.slice("/resource/".length);
    } else {
      return "";
    }
    rest = rest.replace(/^\/+/, "").replace(/\/+$/, "");
    if (!rest) return "";
    try {
      return rest.split("/").map((seg) => decodeURIComponent(seg)).join("/");
    } catch (_e) {
      return rest;
    }
  }
  // </fdai-resource-url-kit>

  function panelFromLocation() {
    const hashMatch = (location.hash || "").match(/tab=([a-z0-9-]+)/i);
    if (hashMatch) return hashMatch[1] === "dashboard-v2" ? "resources" : hashMatch[1];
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
    if (
      clean.startsWith(OVERVIEW_RESOURCES_PREFIX)
      || clean.startsWith(LEGACY_DASHBOARD_V2_RESOURCE_PREFIX)
      || clean.startsWith("/resource/")
      || clean === "/overview/dashboard-v2"
      || clean === "/dashboard-v2"
    ) return "resources";
    if (clean === "/settings/provision") {
      try {
        const view = (new URLSearchParams(location.search || "").get("view") || "").trim().toLowerCase();
        if (view === "onboarding") return "settings-scope";
      } catch (_e) { /* ignore malformed search */ }
    }
    if (clean.startsWith("/settings/")) return `settings-${clean.slice("/settings/".length)}`;
    if (clean.startsWith("/labs/")) return clean.slice("/labs/".length);
    const parts = clean.slice(1).split("/").filter(Boolean);
    if (parts.length === 2 && ["overview", "operations", "agents", "governance", "evidence"].includes(parts[0])) {
      return parts[1];
    }
    if (parts.length === 1) return parts[0];
    const boot = window.__FDAI_V1_BOOTSTRAP__;
    if (boot && typeof boot.defaultPanel === "string" && boot.defaultPanel) return boot.defaultPanel;
    return "";
  }

  const FdaiUrlState = {
    get() {
      const out = {};
      try {
        const sp = new URLSearchParams(location.search || "");
        sp.forEach((v, k) => { out[k] = v; });
        if (!out.item) {
          const pathItem = extractCleanResourceItemFromPath(location.pathname);
          if (pathItem) out.item = pathItem;
        }
      } catch (_e) { if (window.__fdaiReportDiag) window.__fdaiReportDiag("shell", _e); }
      return out;
    },
    getParam(key, fallback = "") {
      try {
        const v = new URLSearchParams(location.search || "").get(key);
        if (v !== null && v !== "") return v;
        if (key === "item") {
          const pathItem = extractCleanResourceItemFromPath(location.pathname);
          if (pathItem) return pathItem;
        }
        return fallback;
      } catch (_e) {
        return fallback;
      }
    },
    set(patch, opts) {
      if (IS_STATIC_MOCK || !patch || typeof patch !== "object") return;
      try {
        const sp = new URLSearchParams(location.search || "");
        let changed = false;
        const activePanel = panelFromLocation();
        let targetPath = (opts && typeof opts.pathname === "string" && opts.pathname.startsWith("/"))
          ? opts.pathname
          : location.pathname;
        Object.keys(patch).forEach((k) => {
          const v = patch[k];
          if (k === "item" && activePanel === "resources") {
            const cleanItem = v == null ? "" : String(v).trim();
            if (!cleanItem) {
              if (targetPath.startsWith(OVERVIEW_RESOURCES_PREFIX) || targetPath.startsWith(LEGACY_DASHBOARD_V2_RESOURCE_PREFIX)) {
                targetPath = "/overview/resources";
              }
              if (sp.has("item")) {
                sp.delete("item");
                changed = true;
              }
              return;
            }
            if (isCleanResourceItemId(cleanItem)) {
              targetPath = encodeCleanResourcePath(cleanItem);
              ["item", "resource_id", "resource"].forEach((ck) => {
                if (sp.has(ck)) {
                  sp.delete(ck);
                  changed = true;
                }
              });
              return;
            }
            if (targetPath.startsWith(OVERVIEW_RESOURCES_PREFIX) || targetPath.startsWith(LEGACY_DASHBOARD_V2_RESOURCE_PREFIX)) {
              targetPath = "/overview/resources";
            }
          }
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
        const pathChanged = targetPath !== location.pathname;
        if (!changed && !pathChanged) return;
        const qs = sp.toString().replace(/(^|&)(item=)([^&]*)/gi, (_m, sep, key, val) => `${sep}${key}${val.replace(/%2f/gi, "/")}`);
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
      const isOverviewResourcePath =
        panelId === "resources" &&
        /^\/overview\/resources\/resource\/.+$/.test(location.pathname || "");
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
      } else if ((isChatSessionPath || isAgentDelibPath || isOverviewResourcePath) && replace) {
        // Preserve canonical subpath deep links (/chat/sessions/<id>#turn-N, /agents/deliberations/<id>, /overview/resources/resource/<path>) during initial shell boot
      } else if (panelId === "resources" && replace && location.search) {
        // Silently canonicalize legacy ?item=<scope/...> URLs into clean /overview/resources/resource/... paths on boot
        try {
          const sp = new URLSearchParams(location.search || "");
          const legacyItem = (sp.get("item") || sp.get("resource_id") || sp.get("resource") || "").trim();
          if (legacyItem && isCleanResourceItemId(legacyItem)) {
            sp.delete("item");
            sp.delete("resource_id");
            sp.delete("resource");
            const qs = sp.toString();
            const cleanPath = encodeCleanResourcePath(legacyItem);
            const nextUrl = `${qs ? `${cleanPath}?${qs}` : cleanPath}${location.hash || ""}`;
            history.replaceState({ panelId, itemId: legacyItem }, "", nextUrl);
          } else if (location.pathname !== targetUrl) {
            const nextUrl = `${targetUrl}${location.search}`;
            history.replaceState({ panelId }, "", nextUrl);
          }
        } catch (_e) { if (window.__fdaiReportDiag) window.__fdaiReportDiag("shell", _e); }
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
  window.fdaiV1NavigatePanel = navigatePanel;
  window.fdaiV1ActivatePanel = (panelId, pushHistory) => navigatePanel(panelId, !pushHistory);
  window.fdaiNavigatePanel = navigatePanel;

  const SELECTION_COMPAT_KEYS = [
    "item", "seq", "corr", "incident", "hil", "rule", "resource_id", "resource",
    "agent", "session", "trace", "rca", "doc", "lineage_target", "setting", "id"
  ];

  function getSelectedItemFromUrl() {
    try {
      const pathItem = extractCleanResourceItemFromPath(location.pathname);
      if (pathItem) return pathItem;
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
      const prev = getSelectedItemFromUrl() || "";
      const activePanel = currentPanelId || panelFromLocation();
      const useCleanResourcePath = !IS_STATIC_MOCK && activePanel === "resources";
      if (clean) {
        if (useCleanResourcePath && isCleanResourceItemId(clean)) {
          url.pathname = encodeCleanResourcePath(clean);
          url.searchParams.delete("item");
          url.searchParams.delete("resource_id");
          url.searchParams.delete("resource");
        } else {
          if (useCleanResourcePath && (url.pathname.startsWith(OVERVIEW_RESOURCES_PREFIX) || url.pathname.startsWith(LEGACY_DASHBOARD_V2_RESOURCE_PREFIX))) {
            url.pathname = "/overview/resources";
          }
          url.searchParams.set("item", clean);
        }
        if (opts.extraParams && typeof opts.extraParams === "object") {
          Object.entries(opts.extraParams).forEach(([k, v]) => {
            if (v == null || v === "") url.searchParams.delete(k);
            else url.searchParams.set(k, String(v));
          });
        }
      } else {
        if (url.pathname.startsWith(OVERVIEW_RESOURCES_PREFIX) || url.pathname.startsWith(LEGACY_DASHBOARD_V2_RESOURCE_PREFIX)) {
          url.pathname = "/overview/resources";
        }
        url.searchParams.delete("item");
        if (opts.clearCompat) {
          SELECTION_COMPAT_KEYS.forEach((k) => url.searchParams.delete(k));
        }
      }
      const cleanSearch = url.search.replace(/([?&]item=)([^&]*)/gi, (_m, p, v) => `${p}${v.replace(/%2f/gi, "/")}`);
      const next = `${url.pathname}${cleanSearch}${url.hash}`;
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
    let base = panelUrl(panelId);
    const params = new URLSearchParams();
    const clean = itemId == null ? "" : String(itemId).trim();
    if (clean) {
      if ((panelId === "resources" || panelId === "dashboard-v2") && isCleanResourceItemId(clean)) {
        base = encodeCleanResourcePath(clean);
      } else {
        params.set("item", clean);
      }
    }
    if (extraParams && typeof extraParams === "object") {
      Object.entries(extraParams).forEach(([k, v]) => {
        if (v != null && v !== "") params.set(k, String(v));
      });
    }
    const qs = params.toString().replace(/(^|&)(item=)([^&]*)/gi, (_m, sep, key, val) => `${sep}${key}${val.replace(/%2f/gi, "/")}`);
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

  window.fdaiV1Selection = {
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
  let explorerSubCollapsed = (() => {
    try { return parseExplorerSubCollapsed(window.sessionStorage.getItem(EXPLORER_SUB_STORAGE_KEY)); } catch (_e) { return {}; }
  })();
  function persistExplorerSubCollapsed() {
    try { window.sessionStorage.setItem(EXPLORER_SUB_STORAGE_KEY, JSON.stringify(explorerSubCollapsed)); } catch (_e) { /* storage unavailable: keep in-memory state */ }
  }
  let explorerReturnFocusEl = null;

  const SAMPLE_MENU_BADGES = {
    incidents: "3",
    "vulnerability-risk": "6",
    "hil-queue": "12"
  };
  let liveMenuBadges = {};

  function isShellLiveMode() {
    if (window.fdaiV1Live && typeof window.fdaiV1Live.isLiveMode === "function") {
      return window.fdaiV1Live.isLiveMode();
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
  let stagedFileObj = null;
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
        <button type="button" class="top-pill" id="fdaiQuickJumpBtn" aria-label="통합 검색 (Ctrl+K)"><span>검색</span><span class="count-num">⌘K</span></button>
        <div class="seg-group" role="group" aria-label="데이터 모드">
          <button type="button" class="seg-btn is-active" aria-pressed="true" data-data-mode="live">${tUi("실시간", "Live")}</button>
          <button type="button" class="seg-btn" aria-pressed="false" data-data-mode="sample">${tUi("샘플", "Sample")}</button>
        </div>
        ${isStencilPanelEnabled("command-deck-chat") ? `<button type="button" class="chat-header-trigger" id="fdaiChatTrigger" aria-expanded="${chatOpen}" aria-label="AI 채팅 열기 (Ctrl+J)">
          ${ICONS.chat}<span>채팅</span>
        </button>` : ""}
        <button type="button" class="icon-btn fdai-notif-trigger" id="fdaiNotifTrigger" popovertarget="fdaiNotifPreview" aria-label="${tUi("알림", "Notifications")}" title="${tUi("알림", "Notifications")}">
          ${ICONS.bell}<span class="fdai-notif-count" id="fdaiNotifCount" aria-hidden="true" hidden></span>
        </button>
        <section class="fdai-notif-preview" id="fdaiNotifPreview" popover="auto" aria-labelledby="fdaiNotifPreviewTitle">
          <div class="fdai-notif-preview-head">
            <h2 id="fdaiNotifPreviewTitle" tabindex="-1" autofocus>${tUi("알림", "Notifications")}</h2>
            <button type="button" class="cs-btn cs-btn-sm" id="fdaiNotifOpenCenter">${tUi("전체 알림", "All notifications")}</button>
          </div>
          <div class="fdai-notif-list" id="fdaiNotifPreviewList"></div>
        </section>
        <button type="button" class="top-pill fdai-lang-toggle" id="fdaiLangToggle" aria-label="${tUi("언어 전환 (한국어 / English)", "Switch language (Korean / English)")}" title="${tUi("언어 전환 (한국어 / English)", "Switch language (Korean / English)")}">${String(document.documentElement.lang || "ko").toLowerCase().startsWith("en") ? "EN" : "KO"}</button>
        <button type="button" class="icon-btn" id="fdaiThemeToggle" aria-label="라이트 다크 테마 전환">${ICONS.theme}</button>
        <button type="button" class="fdai-account-trigger" id="fdaiAccountTrigger" popovertarget="fdaiAccountPanel"></button>
        <section class="fdai-account-panel" id="fdaiAccountPanel" popover="auto" aria-labelledby="fdaiAccountTitle"></section>
      </div>
    `;
    document.getElementById("fdaiQuickJumpBtn")?.addEventListener("click", () => openCommandPalette());
    document.getElementById("fdaiChatTrigger")?.addEventListener("click", () => toggleChatSidebar());
    const langToggleBtn = document.getElementById("fdaiLangToggle");
    const syncLangToggleLabel = () => {
      if (!langToggleBtn) return;
      const cur = (window.fdaiV1I18n && typeof window.fdaiV1I18n.getLang === "function")
        ? window.fdaiV1I18n.getLang()
        : (String(document.documentElement.lang || "ko").toLowerCase().startsWith("en") ? "en" : "ko");
      langToggleBtn.textContent = cur === "en" ? "EN" : "KO";
      langToggleBtn.setAttribute("aria-pressed", String(cur === "en"));
      const liveBtn = document.querySelector('[data-data-mode="live"]');
      const sampleBtn = document.querySelector('[data-data-mode="sample"]');
      if (liveBtn) liveBtn.textContent = cur === "en" ? "Live" : "실시간";
      if (sampleBtn) sampleBtn.textContent = cur === "en" ? "Sample" : "샘플";
    };
    syncLangToggleLabel();
    langToggleBtn?.addEventListener("click", () => {
      const cur = (window.fdaiV1I18n && typeof window.fdaiV1I18n.getLang === "function")
        ? window.fdaiV1I18n.getLang()
        : (String(document.documentElement.lang || "ko").toLowerCase().startsWith("en") ? "en" : "ko");
      const next = cur === "en" ? "ko" : "en";
      if (window.fdaiV1I18n && typeof window.fdaiV1I18n.setLang === "function") {
        window.fdaiV1I18n.setLang(next);
      } else {
        document.documentElement.lang = next;
        try { window.localStorage.setItem("fdai-lang", next); } catch (_e) {}
      }
      syncLangToggleLabel();
    });
    window.addEventListener("fdai:lang-change", syncLangToggleLabel);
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
    const tExp = (ko) => (window.fdaiV1I18n && typeof window.fdaiV1I18n.t === "function" ? window.fdaiV1I18n.t(ko) : ko);
    const activeParentId = PANEL_NAV_PARENT_MAP.get(currentPanelId);
    const isChild = it.child === true;
    const isCurrent = it.id === currentPanelId;
    const isActive = isCurrent || (!isChild && it.id === activeParentId);
    const badge = isChild ? "" : resolveMenuBadge(it.id);
    const dot = isCurrent ? `<span class="explorer-active-dot" aria-hidden="true"></span>` : "";
    const badgeHtml = badge ? `<span class="explorer-badge">${escapeShellHtml(tExp(badge))}</span>` : "";
    // The exact panel is the current page; a hub whose child panel is open is only marked as its ancestor.
    const ariaCur = isCurrent ? ` aria-current="page"` : (isActive ? ` aria-current="true"` : "");
    const childHtml = isChild
      ? ""
      : navChildPanelsFor(it.id, isStencilPanelEnabled).map((c) => renderExplorerLink({ id: c.id, label: c.label, child: true }, domId)).join("");
    return `<a class="explorer-link${it.sub ? " is-sub" : ""}${isChild ? " is-child" : ""}${isActive ? " is-active" : ""}" href="${panelUrl(it.id)}"${ariaCur} data-exp-domain="${escapeShellHtml(domId)}" data-exp-panel="${escapeShellHtml(it.id)}"><span class="explorer-link-label">${dot}${escapeShellHtml(tExp(it.label))}</span>${badgeHtml}</a>${childHtml}`;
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
    const tExp = (ko) => (window.fdaiV1I18n && typeof window.fdaiV1I18n.t === "function" ? window.fdaiV1I18n.t(ko) : ko);
    const totalVisibleMenus = Number(NAV_DOMAINS.reduce((acc, d) => acc + (d.items ? d.items.length : 0), 0)) + (isStencilPanelEnabled("command-deck-chat") ? 1 : 0);
    const headTitle = explorerShowAll
      ? tExp(`전체 메뉴 (${totalVisibleMenus})`)
      : `${tExp(curDom.label)} (${curDom.items.length})`;
    explorer.classList.toggle("is-pinned", explorerPinned);

    const renderDomainSection = (d) => {
      const primary = d.items.filter((it) => !it.sub);
      const secondary = d.items.filter((it) => it.sub);
      const activeHubId = PANEL_NAV_PARENT_MAP.get(currentPanelId);
      const hasActiveSub = secondary.some((it) => it.id === currentPanelId || it.id === activeHubId);
      // Secondary menus are expanded by default so sibling screens stay discoverable while the
      // top-of-page tabs remain hidden; only an explicit user collapse is remembered.
      const showSub = explorerShowAll || hasActiveSub || !explorerSubCollapsed[d.id];
      const primaryHtml = primary.map((it) => renderExplorerLink(it, d.id)).join("");
      const secondaryHtml = secondary.length
        ? `<button type="button" class="explorer-more-btn" data-exp-more="${escapeShellHtml(d.id)}" aria-expanded="${showSub}"><span>${tExp(`${showSub ? "▾" : "▸"} 세부 메뉴 (${secondary.length})`)}</span></button>${showSub ? secondary.map((it) => renderExplorerLink(it, d.id)).join("") : ""}`
        : "";
      return `
        <div class="explorer-section">
          ${explorerShowAll ? `<div class="explorer-group-title">${escapeShellHtml(tExp(d.label))} <span>${d.items.length}</span></div>` : ""}
          ${primaryHtml}
          ${secondaryHtml}
        </div>
      `;
    };

    explorer.innerHTML = `
      <div class="explorer-head">
        <span>${escapeShellHtml(headTitle)}</span>
        <div class="chat-head-actions">
          <button type="button" class="icon-btn" id="explorerScopeBtn" aria-label="${tExp("전체 메뉴 보기 전환")}">${tExp(explorerShowAll ? "현재" : "전체")}</button>
          <button type="button" class="icon-btn" id="closeExplorerBtn" aria-label="${tExp("메뉴 닫기")}">${ICONS.close}</button>
        </div>
      </div>
      ${domainsToShow.map(renderDomainSection).join("")}
    `;
    if (window.fdaiV1I18n && typeof window.fdaiV1I18n.applyLocale === "function") {
      try { window.fdaiV1I18n.applyLocale(undefined, explorer); } catch (_e) { if (window.__fdaiReportDiag) window.__fdaiReportDiag("shell", _e); }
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
          if (explorerSubCollapsed[k]) delete explorerSubCollapsed[k];
          else explorerSubCollapsed[k] = true;
          persistExplorerSubCollapsed();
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
        fetch("/api/v1/chat/sessions", { headers: { Accept: "application/json" } }).then((r) => r.ok ? r.json() : null).catch(() => null),
      ]);
      liveChatReadySummary = readyRes;
      const items = Array.isArray(sessRes?.items) ? sessRes.items
        : Array.isArray(sessRes?.sessions) ? sessRes.sessions
        : Array.isArray(sessRes?.data?.sessions) ? sessRes.data.sessions
        : [];
      const fmtTs = (iso) => {
        if (!iso) return "로컬 DB 실측";
        if (window.fdaiV1Humanize && typeof window.fdaiV1Humanize.timestamp === "function") {
          return window.fdaiV1Humanize.timestamp(iso);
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
      const resp = await fetch(`/api/v1/chat/sessions/${encodeURIComponent(safeSid)}/turns`, {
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
        <strong data-i18n-skip>${escapeShellHtml(t.title)}</strong>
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
        ${kpis.map(([k, v]) => `<div class="chat-kpi-cell"><span>${escapeShellHtml(k)}</span><strong>${escapeShellHtml(v)}</strong></div>`).join("")}
      </div>
      <details class="cs-disclosure" style="width:100%">
        <summary><span>5단계 확인 파이프라인 · 282ms</span><span class="disc-meta">출처 4건 · 정책 위반 0건</span></summary>
        <div class="disc-body">1. 의도 해석(T0 · 18ms) → 2. 온톨로지 2-Hop 탐색(42ms) → 3. 관측·감사 대조(64ms) → 4. Forseti 7대 안전장치 판정(38ms) → 5. Bragi 요약 생성(120ms)</div>
      </details>
      <div class="agent-prose"><p>${escapeShellHtml(opts.prose)}</p></div>
      <section class="deck-agent-discussion" aria-label="에이전트 협력 분석 기록">
        <div class="deck-discussion-head">
          <span>멀티 에이전트 협력 · 교차 검증 (${discussion.length}개 에이전트)</span>
          <span class="cs-badge tone-live"><span class="cs-dot"></span>교차 검증 일치 (consistent)</span>
        </div>
        <div class="deck-discussion-list">
          ${discussion.map((d) => `
            <div class="deck-discussion-row">
              <img src="${escapeShellHtml(d.icon)}" alt="${escapeShellHtml(d.agent)}">
              <div>
                <div class="deck-discussion-meta"><strong>${escapeShellHtml(d.agent)}</strong><span>${escapeShellHtml(d.role)} · ${escapeShellHtml(d.status)}</span><code>${escapeShellHtml(d.ref)}</code></div>
                <div>${escapeShellHtml(d.text)}</div>
              </div>
            </div>
          `).join("")}
        </div>
      </section>
      <div class="chat-impact-row" aria-label="영향 리소스 바로가기">
        ${resources.map((r) => `<a class="chat-impact-chip" href="${escapeShellHtml(r.href)}"><img src="${escapeShellHtml(r.icon)}" alt=""><span>${escapeShellHtml(r.name)}</span><span style="color:var(--cs-text-soft);font-weight:500">${escapeShellHtml(r.kind)}</span></a>`).join("")}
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
          <strong style="font-size:13.5px">${escapeShellHtml(opts.proposalTitle || "작업 제안 초안 · 승인 요청 #8841")}</strong>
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
          <a class="cs-btn cs-btn-sm cs-btn-accent" href="${escapeShellHtml(primaryHref)}">${escapeShellHtml(primaryLabel)}</a>
          <a class="cs-btn cs-btn-sm" href="${escapeShellHtml(secondaryHref)}">${escapeShellHtml(secondaryLabel)}</a>
        </div>
      </div>
      <div class="chat-reply-actions">
        <button type="button" class="cs-btn cs-btn-sm" data-chat-copy>답변 복사</button>
        <button type="button" class="cs-btn cs-btn-sm" data-chat-fb="up">도움됨</button>
        <button type="button" class="cs-btn cs-btn-sm" data-chat-fb="down">보완 필요</button>
      </div>
      <div class="chat-followups">
        ${followups.map((q) => `<button type="button" class="signal-chip" data-quick-ask="${escapeShellHtml(q)}">${escapeShellHtml(q)}</button>`).join("")}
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
        showToast(kind === "up" ? "도움됨으로 표시했습니다. 예제 화면이라 저장되지 않습니다." : "보완 필요로 표시했습니다. 예제 화면이라 저장되지 않습니다.");
      });
    });
  }

  function renderActiveThread(thread) {
    if (activeDomain === "chat") return;
    const inner = document.getElementById("chatTranscriptInner");
    if (!inner) return;
    if (isShellLiveMode()) {
      if (!thread || (!thread.user && !(thread.messages && thread.messages.length))) {
        const pulse = window.fdaiV1Live && typeof window.fdaiV1Live.getLastPulse === "function" ? window.fdaiV1Live.getLastPulse() : null;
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
      <div class="chat-turn-user"><div class="chat-turn-meta"><span>운영자</span><span>${escapeShellHtml(m.ts)}</span></div><div class="chat-bubble-user">${escapeShellHtml(m.user)}</div></div>
      <div class="chat-turn-agent"><div class="chat-turn-meta"><strong>Bragi · 운영 에이전트</strong><span class="cs-badge tone-live"><span class="cs-dot"></span>출처 확인됨</span></div>${buildRichAgentReplyHtml({ prose: m.agent })}</div>
    `).join("");
    inner.innerHTML = (thread.user ? `
      <div class="chat-turn-user">
        <div class="chat-turn-meta"><span>운영자</span><span>19:40</span></div>
        <div class="chat-bubble-user">${escapeShellHtml(thread.user)}</div>
      </div>
      <div class="chat-turn-agent">
        <div class="chat-turn-meta"><strong>Bragi · 운영 에이전트</strong><span class="cs-badge tone-live"><span class="cs-dot"></span>${escapeShellHtml(chatTier.toUpperCase())} · ${chatMode === "operator" ? "운영자" : "에이전트 토론"}</span></div>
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
        const pulse = window.fdaiV1Live && typeof window.fdaiV1Live.getLastPulse === "function" ? window.fdaiV1Live.getLastPulse() : null;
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
      const pulseForSig = liveMode && window.fdaiV1Live && typeof window.fdaiV1Live.getLastPulse === "function" ? window.fdaiV1Live.getLastPulse() : null;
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
        const pulse = window.fdaiV1Live && typeof window.fdaiV1Live.getLastPulse === "function" ? window.fdaiV1Live.getLastPulse() : null;
        const measured = pulse && pulse.measurement_status === "measured";
        const resTxt = measured && pulse.azure_resources_total != null ? `${Number(pulse.azure_resources_total).toLocaleString()}개 실측` : "미측정";
        const syncTxt = measured ? "실시간 연결됨" : "미측정";
        const summaryTxt = measured
          ? `로컬 운영 원장 기준 관측 리소스 ${resTxt}, 진행 인시던트 ${pulse.open_incidents ?? "미측정"}건, 승인 대기 ${pulse.hil_pending ?? "미측정"}건을 관측 중입니다.`
          : "실측 펄스 또는 대화 세션 자료가 아직 수집되지 않았습니다. 미수집 값은 0이나 예제 값으로 대체하지 않습니다.";
        inspPane.innerHTML = `
          <div class="insp-card">
            <div class="insp-title">대화 정보 (Live)</div>
            <div class="insp-kv"><span>대상 화면</span><strong id="chatInspContext">${escapeShellHtml(currentPanelTitle === activeDomainLabel ? currentPanelTitle : `${activeDomainLabel} / ${currentPanelTitle}`)}</strong></div>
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
            <div class="insp-kv"><span>대상 화면</span><strong id="chatInspContext">${escapeShellHtml(currentPanelTitle === activeDomainLabel ? currentPanelTitle : `${activeDomainLabel} / ${currentPanelTitle}`)}</strong></div>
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

