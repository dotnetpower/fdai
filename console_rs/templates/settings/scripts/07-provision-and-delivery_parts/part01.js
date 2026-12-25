/* FDAI Console v1 - Settings Provision, Onboarding & Delivery History Module
 * 100% DOM API rendering, Live/Sample isolation, URL = View State SSOT.
 */
(function () {
  "use strict";

  function isLiveMode() {
    if (window.fdaiV1Live && typeof window.fdaiV1Live.getMode === "function") {
      return window.fdaiV1Live.getMode() !== "sample";
    }
    return true;
  }

  function tr(text) {
    if (text == null) return "";
    const s = String(text);
    if (window.fdaiV1I18n && typeof window.fdaiV1I18n.t === "function") {
      return window.fdaiV1I18n.t(s);
    }
    return s;
  }

  function showToast(msg) {
    if (typeof window.fdaiToast === "function") {
      window.fdaiToast(tr(msg));
    }
  }

  function el(tag, className, text) {
    const node = document.createElement(tag);
    if (className) node.className = className;
    if (text !== undefined && text !== null) node.textContent = String(text);
    return node;
  }

  function safeTone(tone) {
    return ["live", "sre", "sec", "human", "neutral"].includes(tone) ? tone : "neutral";
  }

  function mkBadge(tone, text) {
    const span = el("span", `cs-badge tone-${safeTone(tone)}`);
    span.appendChild(el("span", "cs-dot"));
    span.appendChild(document.createTextNode(String(text || "-")));
    return span;
  }

  function mkStatusInline(tone, text) {
    const span = el("span", `cs-status-inline tone-${safeTone(tone)}`);
    span.appendChild(el("span", "cs-dot"));
    span.appendChild(document.createTextNode(String(text || "-")));
    return span;
  }

  function mkKv(label, valueOrNode, mono) {
    const strVal = valueOrNode instanceof Node ? "" : (valueOrNode == null ? "미측정" : String(valueOrNode));
    const needsWrap = !(valueOrNode instanceof Node) && (mono || strVal.length >= 20 || /[/:\\]/.test(strVal));
    const row = el("div", needsWrap ? "insp-kv insp-kv-wrap" : "insp-kv");
    row.appendChild(el("span", "", label));
    if (valueOrNode instanceof Node) {
      row.appendChild(valueOrNode);
    } else {
      const strongEl = el("strong", mono ? "cell-mono" : "", strVal);
      if (needsWrap) strongEl.setAttribute("data-ut-tip", strVal);
      row.appendChild(strongEl);
    }
    return row;
  }

  function mkEmptyBox(title, desc) {
    const box = el("div", "sl-unmeasured-box fdai-empty-elegant");
    box.appendChild(el("strong", "", title));
    if (desc) box.appendChild(el("p", "wb-item-sub", desc));
    return box;
  }

  function escapeCsvCell(raw) {
    let s = raw == null ? "" : String(raw).replace(/\r?\n/g, " ").trim();
    if (/^[=+\-@\t\r]/.test(s)) {
      s = `'${s}`;
    }
    if (/[",]/.test(s)) {
      return `"${s.replace(/"/g, '""')}"`;
    }
    return s;
  }

  function downloadCsvFile(filename, headers, rows) {
    const lines = [headers.map(escapeCsvCell).join(",")];
    rows.forEach((row) => {
      lines.push(row.map(escapeCsvCell).join(","));
    });
    const blob = new Blob([`\uFEFF${lines.join("\r\n")}`], { type: "text/csv;charset=utf-8;" });
    const url = URL.createObjectURL(blob);
    const a = document.createElement("a");
    a.href = url;
    a.download = filename;
    a.style.display = "none";
    document.body.appendChild(a);
    a.click();
    window.setTimeout(() => {
      URL.revokeObjectURL(url);
      a.remove();
    }, 1000);
  }

  function fmtNumber(n) {
    const num = Number(n);
    if (!Number.isFinite(num)) return "미측정";
    if (typeof window.fdaiFormatNumber === "function") return window.fdaiFormatNumber(num);
    return num.toLocaleString();
  }

  function fmtPercent(pct) {
    const num = Number(pct);
    if (!Number.isFinite(num)) return "미측정";
    if (typeof window.fdaiFormatPercent === "function") return window.fdaiFormatPercent(num);
    return `${num}%`;
  }

  function fmtBytes(bytes) {
    const num = Number(bytes);
    if (!Number.isFinite(num) || num < 0) return "미측정";
    if (typeof window.fdaiFormatBytes === "function") return window.fdaiFormatBytes(num);
    if (num >= 1024 * 1024) return `${(num / (1024 * 1024)).toFixed(1)} MB`;
    if (num >= 1024) return `${(num / 1024).toFixed(1)} KB`;
    return `${Math.round(num)} B`;
  }

  function appendScratchpadSnapshot(title, bodyText) {
    const entry = `## ${title} (${shortClock(new Date().toISOString())})\n${bodyText}\n`;
    if (window.fdaiScratchpad) {
      try {
        if (typeof window.fdaiScratchpad.append === "function") {
          window.fdaiScratchpad.append(entry);
          showToast(`'${title}' 스냅샷을 메모장에 추가했습니다.`);
          return;
        }
        if (typeof window.fdaiScratchpad.add === "function") {
          window.fdaiScratchpad.add({ title, body: bodyText });
          showToast(`'${title}' 스냅샷을 메모장에 추가했습니다.`);
          return;
        }
      } catch (_e) {
        window.__fdaiReportDiag?.("settings", _e);
      }
    }
    try {
      const key = "fdai-scratchpad-notes";
      const prev = localStorage.getItem(key) || "";
      localStorage.setItem(key, prev ? `${prev}\n${entry}` : entry);
      showToast(`'${title}' 스냅샷을 메모장에 추가했습니다.`);
    } catch (_e) {
      window.__fdaiReportDiag?.("settings", _e);
      showToast("메모장 저장에 실패했습니다.");
    }
  }

  function printCurrentView(title) {
    if (typeof window.fdaiPrintView === "function") {
      try {
        window.fdaiPrintView(title);
        return;
      } catch (_e) {
        window.__fdaiReportDiag?.("settings", _e);
      }
    }
    window.print();
  }

  function addRunbookChecklistItems(domain, items) {
    const arr = Array.isArray(items) ? items.filter(Boolean) : [];
    if (!arr.length) return 0;
    let added = 0;
    arr.forEach((it) => {
      const title = typeof it === "string" ? it : String(it.title || "");
      if (!title) return;
      if (window.fdaiRunbookChecklist && typeof window.fdaiRunbookChecklist.add === "function") {
        try {
          window.fdaiRunbookChecklist.add({
            domain: domain || "settings",
            title,
            detail: typeof it === "object" ? String(it.detail || "") : "",
          });
        } catch (_e) {
          window.__fdaiReportDiag?.("settings", _e);
        }
      } else {
        try {
          const key = "fdai-runbook-checklist";
          const cur = JSON.parse(localStorage.getItem(key) || "[]");
          cur.push({ domain: domain || "settings", title, done: false, created_at: new Date().toISOString() });
          localStorage.setItem(key, JSON.stringify(cur.slice(-100)));
        } catch (_e) {
          window.__fdaiReportDiag?.("settings", _e);
        }
      }
      added += 1;
    });
    return added;
  }

  function safeExportJsonl(filename, items, successMsg) {
    const arr = Array.isArray(items) ? items : [];
    if (!arr.length) {
      showToast("내보낼 항목이 없습니다.");
      return;
    }
    if (typeof window.fdaiExportJsonl === "function") {
      try {
        window.fdaiExportJsonl(filename, arr);
        if (successMsg) showToast(successMsg);
        return;
      } catch (_e) {
        window.__fdaiReportDiag?.("settings", _e);
      }
    }
    const content = arr.map((row) => JSON.stringify(row)).join("\n");
    const blob = new Blob([content], { type: "application/x-ndjson;charset=utf-8;" });
    const url = URL.createObjectURL(blob);
    const a = document.createElement("a");
    a.href = url;
    a.download = filename;
    a.style.display = "none";
    document.body.appendChild(a);
    a.click();
    window.setTimeout(() => {
      URL.revokeObjectURL(url);
      a.remove();
    }, 1000);
    if (successMsg) showToast(successMsg);
  }

  function pushSettingsNotification(level, title, message) {
    if (window.fdaiNotifications && typeof window.fdaiNotifications.push === "function") {
      try {
        window.fdaiNotifications.push({
          level: level || "info",
          domain: "settings",
          title: String(title || "설정 알림"),
          message: String(message || ""),
          at: new Date().toISOString(),
        });
      } catch (_e) {
        window.__fdaiReportDiag?.("settings", _e);
      }
    }
  }

  async function safeCopyText(text, successMsg) {
    if (typeof window.fdaiCopyText === "function") {
      try {
        await window.fdaiCopyText(String(text || ""), successMsg || "텍스트");
        return;
      } catch (_e) {
        window.__fdaiReportDiag?.("settings", _e);
      }
    }
    try {
      await navigator.clipboard.writeText(String(text || ""));
      if (successMsg) showToast(successMsg);
    } catch (_e) {
      window.__fdaiReportDiag?.("settings", _e);
      showToast("클립보드 복사에 실패했습니다. 브라우저 권한을 확인하세요.");
    }
  }

  function safeHighlightNode(node, query) {
    if (!node) return;
    if (!Object.prototype.hasOwnProperty.call(node.dataset, "slOrigText")) {
      node.dataset.slOrigText = node.textContent || "";
    }
    const orig = node.dataset.slOrigText || "";
    const q = String(query || "").trim();
    if (!q) {
      node.textContent = orig;
      return;
    }
    if (typeof window.fdaiHighlightText === "function") {
      try {
        const res = window.fdaiHighlightText(orig, q);
        if (res instanceof Node) {
          node.replaceChildren(res);
          return;
        }
      } catch (_e) {
        window.__fdaiReportDiag?.("settings", _e);
      }
    }
    const lowerOrig = orig.toLowerCase();
    const lowerQ = q.toLowerCase();
    const frag = document.createDocumentFragment();
    let pos = 0;
    let idx = lowerOrig.indexOf(lowerQ, pos);
    while (idx !== -1) {
      if (idx > pos) frag.appendChild(document.createTextNode(orig.slice(pos, idx)));
      const mark = document.createElement("mark");
      mark.className = "sl-hl";
      mark.textContent = orig.slice(idx, idx + q.length);
      frag.appendChild(mark);
      pos = idx + q.length;
      idx = lowerOrig.indexOf(lowerQ, pos);
    }
    if (pos < orig.length) frag.appendChild(document.createTextNode(orig.slice(pos)));
    node.replaceChildren(frag);
  }

  function pushSettingsActivity(title, detail) {
    if (typeof window.fdaiPushActivity === "function") {
      try {
        window.fdaiPushActivity({
          domain: "settings",
          title: String(title || "설정 작업"),
          detail: String(detail || ""),
          at: new Date().toISOString(),
        });
      } catch (_e) {
        window.__fdaiReportDiag?.("settings", _e);
      }
    }
  }

  function attachTableColumnPicker(btnId, menuId, tableId) {
    const btn = document.getElementById(btnId);
    const menu = document.getElementById(menuId);
    const table = document.getElementById(tableId);
    if (!btn || !menu || !table) return;
    const headers = Array.from(table.querySelectorAll("thead th"));
    if (!headers.length) return;
    const hiddenCols = new Set();

    function applyVisibility() {
      table.querySelectorAll("tr").forEach((tr) => {
        Array.from(tr.children).forEach((cell, idx) => {
          cell.hidden = hiddenCols.has(idx);
        });
      });
    }

    function buildMenu() {
      const frag = document.createDocumentFragment();
      headers.forEach((th, idx) => {
        const lbl = document.createElement("label");
        lbl.className = "sl-col-picker-item";
        const cb = document.createElement("input");
        cb.type = "checkbox";
        cb.checked = !hiddenCols.has(idx);
        cb.addEventListener("change", () => {
          if (cb.checked) hiddenCols.delete(idx);
          else hiddenCols.add(idx);
          applyVisibility();
        });
        lbl.appendChild(cb);
        lbl.appendChild(el("span", "", th.textContent?.trim() || `열 ${idx + 1}`));
        frag.appendChild(lbl);
      });
      menu.replaceChildren(frag);
    }

    buildMenu();
    btn.addEventListener("click", (ev) => {
      ev.stopPropagation();
      const nextHidden = !menu.hidden;
      menu.hidden = nextHidden;
      btn.setAttribute("aria-expanded", String(!nextHidden));
    });
    document.addEventListener("click", (ev) => {
      if (!menu.hidden && !menu.contains(ev.target) && ev.target !== btn) {
        menu.hidden = true;
        btn.setAttribute("aria-expanded", "false");
      }
    });
  }

  async function safeCopyJson(payload, successMsg) {
    if (typeof window.fdaiCopyJson === "function") {
      try {
        await window.fdaiCopyJson(payload);
        if (successMsg) showToast(successMsg);
        return;
      } catch (_e) {
        window.__fdaiReportDiag?.("settings", _e);
      }
    }
    const text = JSON.stringify(payload, null, 2);
    try {
      await navigator.clipboard.writeText(text);
      if (successMsg) showToast(successMsg);
    } catch (_e) {
      window.__fdaiReportDiag?.("settings", _e);
      showToast("클립보드 복사에 실패했습니다. 브라우저 권한을 확인하세요.");
    }
  }

  /** Clock of a record of today, or its date and clock when it is older. */
  function shortWhen(iso) {
    const ms = typeof iso === "number" ? iso : Date.parse(String(iso || ""));
    const clock = shortClock(iso);
    if (!Number.isFinite(ms)) return clock;
    const zone = document.documentElement.getAttribute("data-fdai-tz") || "Asia/Seoul";
    const day = (at) => {
      try {
        return new Intl.DateTimeFormat("sv-SE", { timeZone: zone, year: "numeric", month: "2-digit", day: "2-digit" }).format(at);
      } catch (_e) {
        return new Date(at).toISOString().slice(0, 10);
      }
    };
    const own = day(ms);
    const today = day(Date.now());
    if (own === today) return clock;
    return `${own.slice(0, 4) === today.slice(0, 4) ? own.slice(5) : own} ${clock.slice(0, 5)}`;
  }

  function shortClock(iso) {
    if (!iso) return "-";
    if (window.fdaiTimezone && typeof window.fdaiTimezone.format === "function") {
      try {
        const out = window.fdaiTimezone.format(iso, { timeOnly: true });
        if (out) return String(out);
      } catch (_e) {
        window.__fdaiReportDiag?.("settings", _e);
      }
    }
    const d = new Date(String(iso));
    if (Number.isNaN(d.getTime())) return String(iso).slice(11, 19) || String(iso);
    const tzPref = document.documentElement.getAttribute("data-display-tz") || "Asia/Seoul";
    try {
      return new Intl.DateTimeFormat("en-GB", {
        timeZone: tzPref,
        hour: "2-digit",
        minute: "2-digit",
        second: "2-digit",
        hour12: false,
      }).format(d);
    } catch (_e) {
      window.__fdaiReportDiag?.("settings", _e);
      const pad = (n) => String(n).padStart(2, "0");
      return `${pad(d.getHours())}:${pad(d.getMinutes())}:${pad(d.getSeconds())}`;
    }
  }

  function humanMode(code) {
    const k = String(code || "").trim().toLowerCase();
    const map = {
      active: "활성",
      superseded: "이전 스냅샷",
      passed: "통과",
      ok: "정상",
      healthy: "정상",
      closed: "닫힘 (정상)",
      half_open: "반열림 (재시도 중)",
      open: "열림 (차단됨)",
      delivered: "전송 완료",
      sent: "전송 완료",
      pending: "대기 중",
      retrying: "재시도 중",
      failed: "실패",
      configured: "구성됨",
      live: "실시간 확인",
      unconfigured: "미구성",
      measured: "실측",
    };
    return map[k] || String(code || "-");
  }

  function humanProbeName(id, probe) {
    const k = String(id || "").trim();
    const fact = window.fdaiSettingsFacts.probeText(k, probe);
    if (fact) return fact[0][0];
    const map = {
      "audit.append": "감사 로그 기록 점검",
      "db.connection": "PostgreSQL 원장 연결 점검",
      "ontology.ready": "온톨로지 스키마 준비 점검",
      "policy.bundle": "정책 번들 무결성 점검",
      "semantic.catalog": "시맨틱 카탈로그 로드 점검",
    };
    return map[k] || k || "기동 준비 프로브";
  }

  function setUrlParam(patch, opts) {
    if (window.FdaiUrlState && typeof window.FdaiUrlState.set === "function") {
      window.FdaiUrlState.set(patch, { push: opts?.push !== false });
      return;
    }
    const params = new URLSearchParams(location.search);
    Object.entries(patch).forEach(([k, v]) => {
      const s = v == null ? "" : String(v).trim();
      if (!s) params.delete(k);
      else params.set(k, s);
    });
    const qs = params.toString();
    const nextUrl = `${location.pathname}${qs ? `?${qs}` : ""}`;
    if (`${location.pathname}${location.search}` === nextUrl) return;
    if (opts?.push !== false) history.pushState({}, "", nextUrl);
    else history.replaceState({}, "", nextUrl);
  }

  // =========================================================================
  // 1. Settings Provision & Onboarding Panel (settings-provision)
  // =========================================================================

  const PROV_PATHS = {
    hub: {
      title: "Hub 서명 이미지 · 7단계 배포 재생 현황",
      desc: "다이제스트 검증 후 실패 시 임의로 소스 빌드로 우회하지 않습니다.",
    },
    source: {
      title: "로컬 소스 빌드 (--source) · 7단계 배포 재생 현황",
      desc: "Hub 독립적 1줄 소스 배포 경로입니다. 기본 30일 Trial이며 무결성 서명 키 선택 시 전체 권한으로 동작합니다.",
    },
    offline: {
      title: "서명 오프라인 패키지 · 7단계 배포 재생 현황",
      desc: "폐쇄망 반입 서명 번들의 체크섬과 공개키 서명을 검증한 뒤 배포합니다.",
    },
  };

  const SAMPLE_PROV_TABS = {
    stages: [
      { id: "stage-1-entitlement", label: "1단계 · 라이선스 · 사용 권한 검증", detail: "구독·권한 프로젝션 및 실행 범위 경계 확인 (Sample)", tone: "live", badge: "정상 권한 확인" },
      { id: "stage-2-preflight", label: "2단계 · 배포 환경 사전 점검", detail: "필수 인프라·네트워크·정책 선행 조건 검증 (Sample)", tone: "live", badge: "리비전 14 · 09:10:00" },
      { id: "stage-3-signature", label: "3단계 · Hub 공개키 서명 · 다이제스트 검증", detail: "hub.msfdai.com 서명 이미지 검증 · 실패 시 소스 빌드 임의 우회 금지", tone: "live", badge: "서명 일치" },
      { id: "stage-4-db-migration", label: "4단계 · PostgreSQL 원장 스키마 · 기동 프로브", detail: "데이터베이스 스키마·운영 이력·시맨틱 카탈로그 기동 준비 확인", tone: "live", badge: "프로브 6 / 6 통과" },
      { id: "stage-5-inventory", label: "5단계 · Azure Resource Graph 인벤토리 스냅샷", detail: "활성 스냅샷 기준 142개 리소스 · 318개 관계 적재 (Sample)", tone: "live", badge: "활성 · 142개" },
      { id: "stage-6-control-plane", label: "6단계 · 제어 평면 · 관측 수집기 연결", detail: "핵심 제어 루프·관측 에이전트 채널 정상 연결 확인", tone: "sre", badge: "점검 진행 중" },
      { id: "stage-7-effect-verify", label: "7단계 · 독립 효과 검증 · 운영 이력 봉인", detail: "2단계 해시 체인 무결성 및 조회 전용 재생 근거 기록", tone: "neutral", badge: "대기" },
    ],
    readiness: [
      { id: "probe-db", label: "PostgreSQL 원장 연결 점검", tone: "live", badge: "통과 · 4.2ms" },
      { id: "probe-audit", label: "운영 이력 해시 무결성 점검", tone: "live", badge: "통과 · 6.1ms" },
      { id: "probe-onto", label: "온톨로지 스키마 준비 점검", tone: "live", badge: "통과 · 3.8ms" },
      { id: "probe-policy", label: "정책 번들 무결성 점검", tone: "live", badge: "통과 · 2.4ms" },
    ],
    resources: [
      { id: "res-1", label: "Azure Resource Graph 스냅샷 #1 (Sample)", tone: "live", badge: "142개 리소스 / 318개 관계" },
      { id: "res-2", label: "Container Apps 배포 대상 (Sample)", tone: "live", badge: "9개 서비스 정상" },
    ],
  };

  const SAMPLE_ONBOARDING_ITEMS = [
    { id: "onb-1", done: true, title: "구독 읽기 권한(FDAI Reader) 연결", detail: "대상 구독 리소스 그래프 읽기 확인 완료 (Sample)", action: null },
    { id: "onb-2", done: true, title: "관측 수집기 및 기동 프로브 준비", detail: "기동 준비 프로브 6 / 6건 통과 (Sample)", action: "env" },
    { id: "onb-3", done: true, title: "모의 실행 (Shadow) 안전 가드레일 확인", detail: "7대 안전장치 및 승인자·실행자 분리 활성", action: null },
    { id: "onb-4", done: true, title: "알림 채널 연결 (Teams / Slack / Email)", detail: "단방향 알림 채널 2개 구성 완료 (Sample)", action: null },
    { id: "onb-5", done: false, title: "Log Analytics 작업 영역 연결 보완", detail: "누락 리소스: log-analytics-prod-kr (Sample)", action: "provision" },
    { id: "onb-6", done: false, title: "누락 RBAC 역할(Monitoring Reader) 할당", detail: "주체 id-fdai-observer에 Monitoring Reader 할당 필요 (Sample)", action: "iam" },
  ];

  const CHANNEL_LABEL_KO = {
    git_ops_pull: "GitOps 자동 반영 (Flux · Argo)",
    existing_vnet_runner: "사내 망 기존 배포 서버 사용",
    managed_deployment_host: "전용 비공개 배포 도우미 생성",
    one_shot_run_command: "Azure 원격 명령 1회 설치 (비상용)",
  };
  const EXPOSURE_LABEL_KO = {
    internal_load_balancer: "내부 로드밸런서 (같은 사설망)",
    vnet_peering_plus_ilb: "사설망 피어링 + 내부 로드밸런서",
    private_link_service: "Azure Private Link (타 구독·망 분리 안전 연결)",
  };
  const POWER_STATE_KO = {
    Running: "실행 중",
    Stopped: "중지됨",
    Unknown: "상태 미확인",
  };

  let provSection = "provision";
  let provTab = "stages";
  let provPath = "hub";
  let provHasRun = false;
  let provStageStep = 0;
  let onbIncompleteOnly = false;
  let liveProvTabRows = { stages: null, readiness: null, resources: null };
  let liveOnbItems = null;
  let privAksSeq = 0;

  function setProvSection(next, opts) {
    const normalized = next === "onboarding" ? "onboarding" : "provision";
    if (normalized === "onboarding") {
      if (typeof window.fdaiV1NavigatePanel === "function") {
        window.fdaiV1NavigatePanel("settings-scope", opts?.push === false);
      } else {
        location.href = "/settings/scope";
      }
      return;
    }
    provSection = "provision";
    document.querySelectorAll("[data-prov-section-panel]").forEach((panel) => {
      panel.hidden = panel.getAttribute("data-prov-section-panel") !== "provision";
    });
  }

  function syncProvisionFromUrl() {
    const params = new URLSearchParams(location.search);
    const v = (params.get("view") || "").trim().toLowerCase();
    if (v === "onboarding") {
      params.delete("view");
      const qs = params.toString();
      const target = qs ? `/settings/scope?${qs}` : "/settings/scope";
      if (typeof window.fdaiV1NavigatePanel === "function") {
        history.replaceState({ panelId: "settings-scope" }, "", target);
        window.fdaiV1NavigatePanel("settings-scope", true);
      } else {
        location.replace(target);
      }
      return;
    }
    setProvSection("provision", { skipUrlSync: true });
  }

  // The selected path decides only the image stage; the other rows describe this installation now.
  function provTabRows() {
    const rows = isLiveMode() ? liveProvTabRows[provTab] : (SAMPLE_PROV_TABS[provTab] || []);
    if (!Array.isArray(rows) || provTab !== "stages") return rows;
    return rows.map((r) => (r.id === "stage-3-signature" ? { ...r, ...window.fdaiSettingsFacts.signatureStage(provPath) } : r));
  }

  function renderProvisionTab() {
    const body = document.getElementById("slProvTabBody");
    const statusBadge = document.getElementById("slProvStageStatus");
    const progTrack = document.getElementById("slProvProgressTrack");
    const progFill = document.getElementById("slProvProgressFill");
    if (!body) return;

    const rows = provTabRows();

    if (!Array.isArray(rows) || rows.length === 0) {
      body.replaceChildren(
        mkEmptyBox("수집된 배포 근거 없음 (미측정)", "상위 운영 API 또는 PostgreSQL에서 해당 배포 근거 항목이 아직 수집되지 않았습니다.")
      );
      if (statusBadge) {
        statusBadge.className = "cs-badge tone-neutral";
        statusBadge.replaceChildren(el("span", "cs-dot"), document.createTextNode("미측정"));
      }
      if (provTab === "stages" && progTrack && progFill) {
        progTrack.setAttribute("aria-valuenow", "0");
        progFill.style.width = "0%";
      }
      return;
    }

    if (provTab === "stages") {
      // Without a deployment run there is no progress to show, only what is in place now.
      const hasRun = !isLiveMode() || provHasRun;
      const doneCnt = rows.filter((r) => r.tone === "live").length;
      const pct = hasRun ? Math.round((doneCnt / rows.length) * 100) : 0;
      if (progTrack) progTrack.setAttribute("aria-valuenow", String(pct));
      if (progFill) progFill.style.width = `${pct}%`;
      const sumEl = document.getElementById("slProvProgressSummary");
      if (sumEl) {
        sumEl.textContent = hasRun
          ? `${fmtPercent(pct)} (${fmtNumber(doneCnt)} / ${fmtNumber(rows.length)} 단계)`
          : `실행 기록 없음 · 현재 확인 ${fmtNumber(doneCnt)} / ${fmtNumber(rows.length)}`;
      }
    }

    const frag = document.createDocumentFragment();
    rows.forEach((r, idx) => {
      const tone = safeTone(r.tone || "neutral");
      if (r.detail) {
        const sym = tone === "live" ? "✓" : tone === "sre" ? "●" : tone === "sec" ? "×" : "○";
        const row = el("div", "sl-prov-stage-row sl-selectable");
        row.setAttribute("role", "button");
        row.setAttribute("tabindex", "0");
        const rowId = r.id || `${provTab}-${idx + 1}`;
        row.setAttribute("data-prov-row-id", rowId);
        row.setAttribute("data-sl-item-id", rowId.startsWith("stage-") ? rowId : `prov:${rowId}`);
        if (provTab === "stages" && idx === (provStageStep % rows.length)) {
          row.classList.add("is-focused");
        }
        const copy = el("div", "sl-prov-stage-copy");
        copy.appendChild(el("strong", "", `${sym} ${r.label}`));
        copy.appendChild(el("span", "wb-item-sub", r.detail));
        row.appendChild(copy);
        row.appendChild(mkStatusInline(tone, r.badge || "-"));
        row.addEventListener("click", () => {
          provStageStep = idx;
          renderProvisionTab();
        });
        row.addEventListener("keydown", (ev) => {
          if (ev.key === "Enter" || ev.key === " ") {
            ev.preventDefault();
            provStageStep = idx;
            renderProvisionTab();
          }
        });
        frag.appendChild(row);
      } else {
        const kv = mkKv(r.label, mkStatusInline(tone, r.badge || "-"));
        frag.appendChild(kv);
      }
    });
    body.replaceChildren(frag);

    if (statusBadge) {
      if (provTab === "stages") {
        const idx = (provStageStep % rows.length) + 1;
        statusBadge.className = "cs-badge tone-live";
        statusBadge.replaceChildren(el("span", "cs-dot"), document.createTextNode(`단계 ${idx} / ${rows.length}`));
      } else if (provTab === "readiness") {
        statusBadge.className = "cs-badge tone-live";
        statusBadge.replaceChildren(el("span", "cs-dot"), document.createTextNode(`준비 프로브 ${rows.length}건`));
      } else {
        statusBadge.className = "cs-badge tone-live";
        statusBadge.replaceChildren(el("span", "cs-dot"), document.createTextNode(`생성 리소스 ${rows.length}건`));
      }
    }
  }

  function renderOnboardingChecklist() {
    const box = document.getElementById("slOnbChecklist");
    const badge = document.getElementById("slOnbStatusBadge");
    const track = document.getElementById("slOnbProgressTrack");
    const fill = document.getElementById("slOnbProgressFill");
    const pctText = document.getElementById("slOnbPercentText");
    if (!box) return;

    const items = isLiveMode() ? liveOnbItems : SAMPLE_ONBOARDING_ITEMS;
    if (!Array.isArray(items) || items.length === 0) {
      const answered = Array.isArray(items);
      box.replaceChildren(
        mkEmptyBox("초기 설정 점검 데이터 없음 (미측정)", answered
          ? "초기 설정 점검 결과를 기록하는 기능이 아직 없습니다. 위의 준비 상태 카드에서 수집 상태를 확인하세요."
          : "운영 API 응답을 받지 못해 초기 설정 점검 결과를 확인하지 못했습니다.")
      );
      const probeModeEl = document.getElementById("slOnbProbeModeDesc");
      if (probeModeEl && answered) probeModeEl.textContent = "점검 상태: 미측정 (기록 기능 없음)";
      if (badge) {
        badge.className = "cs-badge tone-neutral";
        badge.replaceChildren(el("span", "cs-dot"), document.createTextNode("미측정"));
      }
      if (track) track.setAttribute("aria-valuenow", "0");
      if (fill) fill.style.width = "0%";
      if (pctText) pctText.textContent = "미측정";
      return;
    }

    const doneCount = items.filter((it) => it.done).length;
    const pct = Math.round((doneCount / items.length) * 100);
    if (track) track.setAttribute("aria-valuenow", String(pct));
    if (fill) fill.style.width = `${pct}%`;
    if (pctText) pctText.textContent = `${fmtPercent(pct)} (${fmtNumber(doneCount)} / ${fmtNumber(items.length)})`;
    if (badge) {
      const allDone = doneCount === items.length;
      badge.className = `cs-badge tone-${allDone ? "live" : "sre"}`;
      badge.replaceChildren(
        el("span", "cs-dot"),
        document.createTextNode(allDone ? `준비 완료 · ${doneCount} / ${items.length}` : `보완 필요 · ${doneCount} / ${items.length} 완료`)
      );
    }

    const visibleItems = onbIncompleteOnly ? items.filter((it) => !it.done) : items;
    if (visibleItems.length === 0) {
      box.replaceChildren(
        mkEmptyBox("미완료 초기 설정 항목이 없습니다", "모든 초기 설정 항목이 완료 상태로 표시되어 있습니다.")
      );
      return;
    }

    const frag = document.createDocumentFragment();
    visibleItems.forEach((it, idx) => {
      const row = el("div", "sl-onb-item sl-selectable");
      row.setAttribute("data-sl-item-id", `onb:${it.id || idx + 1}`);
      row.tabIndex = 0;
      const left = el("div", "sl-onb-item-main");
      const toggleBtn = el("button", `sl-onb-check ${it.done ? "is-done" : ""}`, it.done ? "✓" : "○");
      toggleBtn.type = "button";
      toggleBtn.setAttribute("aria-pressed", String(Boolean(it.done)));
      toggleBtn.setAttribute("aria-label", `${it.title} 완료 여부 전환`);
      toggleBtn.addEventListener("click", () => {
        it.done = !it.done;
        renderOnboardingChecklist();
      });
      const copy = el("div", "sl-onb-copy");
      copy.appendChild(el("strong", "", it.title));
      if (it.detail) {
        const rawDetail = String(it.detail);
        const shortDetail = rawDetail.replace(/([0-9a-f]{8})-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-([0-9a-f]{12})/gi, (_, p1, p5) => `${p1}…${p5.slice(-4)}`);
        const detailEl = el("span", "wb-item-sub", shortDetail);
        if (shortDetail !== rawDetail) detailEl.setAttribute("data-ut-tip", rawDetail);
        copy.appendChild(detailEl);
      }
      left.appendChild(toggleBtn);
      left.appendChild(copy);
      row.appendChild(left);

      const right = el("div", "toolbar-inline");
      right.appendChild(mkStatusInline(it.done ? "live" : "sre", it.done ? "완료" : "보완 필요"));
      if (it.action === "iam") {
        const a = el("a", "cs-btn cs-btn-sm", "IAM 설정");
        a.href = "/settings/iam";
        a.setAttribute("data-action-surface", "navigate");
        right.appendChild(a);
      } else if (it.action === "env") {
        const a = el("a", "cs-btn cs-btn-sm", "환경 보기");
        a.href = "/settings/environment";
        a.setAttribute("data-action-surface", "navigate");
        right.appendChild(a);
      } else if (it.action === "provision") {
        const a = el("a", "cs-btn cs-btn-sm", "배포 관리");
        a.href = "/settings/provision";
        a.setAttribute("data-action-surface", "navigate");
        right.appendChild(a);
      }
      row.appendChild(right);
      frag.appendChild(row);
    });
    box.replaceChildren(frag);
    window.fdaiActionAffordance?.enhance?.(box);
  }

  function applySampleProvisionView() {
    const streamEl = document.getElementById("slProvStreamState");
    const runIdEl = document.getElementById("slProvRunId");
    const sumBody = document.getElementById("slProvSummaryBody");
    const privList = document.getElementById("slPrivAksClusterList");
    const privBadge = document.getElementById("slPrivAksStatusBadge");
    if (streamEl) streamEl.textContent = "Sample 시뮬레이션";
    if (runIdEl) runIdEl.textContent = "prov-sample-01";
    if (sumBody) {
      sumBody.replaceChildren(
        mkKv("대상 구독", "prod-core-kr (Sample)", true),
        mkKv("사전 점검 리비전", "리비전 14"),
        mkKv("활성 스냅샷", "142개 리소스 / 318개 관계"),
        mkKv("사용 권한 상태", "정상 권한 (Sample)")
      );
    }
    if (privBadge) {
      privBadge.className = "cs-badge tone-human";
      privBadge.replaceChildren(el("span", "cs-dot"), document.createTextNode("Sample 모드"));
    }
    if (privList) {
      privList.replaceChildren(
        mkEmptyBox("Sample 모드 · 비공개 클러스터 시뮬레이션", "Live 모드에서 구독 내 비공개 AKS 클러스터를 자동 탐지하고 연결 방식을 구성할 수 있습니다.")
      );
    }
    const probeDesc = document.getElementById("slOnbProbeModeDesc");
    const presEl = document.getElementById("slOnbPresentRes");
    const missResEl = document.getElementById("slOnbMissingRes");
    const missRoleEl = document.getElementById("slOnbMissingRole");
    const tupleCard = document.getElementById("slOnbMissingTupleCard");
    if (probeDesc) probeDesc.textContent = "프로브 상태: Sample 표본 모드";
    if (presEl) presEl.textContent = "11개";
    if (missResEl) missResEl.textContent = "1개 (log-analytics-prod-kr)";
    if (missRoleEl) missRoleEl.textContent = "1건";
    if (tupleCard) {
      tupleCard.replaceChildren(
        el("div", "insp-title", "누락 RBAC 3-튜플 (주체 · 역할 · 대상)"),
        mkKv("주체", "id-fdai-observer", true),
        mkKv("필요 역할", "Monitoring Reader"),
        mkKv("대상 범위", "sub/prod-core-kr", true)
      );
    }
    renderProvisionTab();
    renderOnboardingChecklist();
  }

  async function requestObservers(path, body) {
    const res = await fetch(`/api/v1/operations/private-aks/observers${path}`, {
      credentials: "same-origin",
      ...(body && { method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify(body) }),
    });
    const out = await res.json().catch(() => ({}));
    if (!res.ok) throw new Error(out.error || `HTTP ${res.status}`);
    return out;
  }

  function observerSetupCommands(topology, principal) {
    const { observer_namespace: ns, observer_name: name } = topology;
    return [
      `kubectl -n ${ns} create secret generic ${name}-edge-key --from-literal=FDAI_OBSERVER_PRINCIPAL=${principal} --from-file=FDAI_EDGE_HMAC_KEY=/dev/stdin --dry-run=client -o yaml | kubectl -n ${ns} apply -f -`,
      `kubectl -n ${ns} rollout restart deployment/${name}`,
    ].join("\n");
  }

  // Shows whether this cluster's observer may send to Core, and issues or stops its key.
  function observerSection(cl, observersPromise, selectedNamespaces) {
    const topology = cl.topology || {};
    const box = el("details", "sl-field-stack");
    box.appendChild(el("summary", "wb-item-sub", "관측기 등록 · 서명 키"));
    const state = el("div", "toolbar-inline");
    const notice = el("p", "wb-item-sub", "");
    notice.setAttribute("role", "status");
    const label = el("label", "sl-field-stack");
    label.appendChild(el("span", "wb-item-sub", "관측기 ID (entra:테넌트 ID:클라이언트 ID)"));
    const principalInput = el("input", "cs-input");
    principalInput.type = "text";
    principalInput.spellcheck = false;
    principalInput.value = `entra:${topology.target_tenant_id || ""}:${topology.observer_uami_client_id || ""}`;
    label.appendChild(principalInput);
    const actions = el("div", "toolbar-inline");
    const [enrollBtn, revokeBtn] = ["관측기 등록", "등록 해제"].map((text) => {
      const button = el("button", "cs-btn cs-btn-sm", text);
      button.type = "button";
      button.disabled = true;
      button.setAttribute("data-action-risk", "write");
      actions.appendChild(button);
      return button;
    });
    revokeBtn.hidden = true;
    const issued = el("div", "sl-field-stack");
    box.append(state, notice, label, actions, issued);

    let active = null;
    function show(list) {
      active = (list.enrollments || []).find(
        (item) => item.status === "active" && item.enrollment?.cluster_ref === cl.cluster_ref,
      ) || null;
      state.replaceChildren(mkBadge(active ? "live" : "neutral", active ? "등록됨" : "등록 안 됨"));
      if (active) {
        principalInput.value = active.enrollment.principal_ref;
        const at = active.stream?.snapshot_observed_at_epoch_s;
        state.appendChild(el("span", "wb-item-sub", at ? "마지막 수신" : "아직 받은 데이터 없음"));
        if (at) state.appendChild(el("span", "cell-mono", new Date(at * 1000).toLocaleString()));
        state.appendChild(el("span", "wb-item-sub", "만료"));
        state.appendChild(el("span", "cell-mono", new Date(active.enrollment.expires_at_epoch_s * 1000).toLocaleDateString()));
      }
      enrollBtn.textContent = active ? "새 키 발급" : "관측기 등록";
      enrollBtn.disabled = !list.key_configured;
      principalInput.readOnly = Boolean(active);
      revokeBtn.hidden = !active;
      revokeBtn.disabled = !active;
      notice.textContent = !list.key_configured
        ? "Core에 관측기 서명 키가 없어 등록할 수 없습니다. 설치 프로그램을 다시 실행해 주세요."
        : !list.gateway?.origin
          ? "관측기가 접속할 주소가 없습니다. 설치 프로그램을 --observer-relay on 옵션으로 다시 실행해 주세요."
          : "";
    }
    function fail(err) {
      notice.textContent = "관측기 등록 상태를 처리하지 못했습니다.";
      notice.append(" ", el("span", "", err?.message || ""));
    }
    observersPromise.then(show, fail);

    async function run(question, work) {
      const principal = principalInput.value.trim();
      if (!window.confirm(`${cl.cluster_ref} · ${principal}\n\n${tr(question)}`)) return;
      enrollBtn.disabled = true;
      revokeBtn.disabled = true;
      issued.replaceChildren();
      try {
        await work(principal);
        show(await requestObservers(""));
      } catch (err) {
        enrollBtn.disabled = false;
        revokeBtn.disabled = !active;
        fail(err);
      }
    }
    enrollBtn.addEventListener("click", () => run(
      active
        ? "새 서명 키를 발급합니다. 지금 쓰는 키는 바로 차단되므로 클러스터의 Secret도 바꿔야 합니다."
        : "이 관측기가 클러스터의 리소스 목록을 Core로 보낼 수 있게 됩니다. 클러스터 변경 권한은 주지 않습니다.",
      async (principal) => {
        const out = await requestObservers("", {
          principal_ref: principal,
          cluster_ref: cl.cluster_ref,
          allowed_namespaces: selectedNamespaces(),
          replace: Boolean(active),
          auth_profile: principal.startsWith("sha256:") ? "auto_rotated_mtls" : "entra_workload_identity",
        });
        issued.appendChild(el("p", "wb-item-sub", "서명 키는 지금 한 번만 표시됩니다. 첫 명령을 실행하고 키를 붙여 넣은 뒤 Ctrl+D를 두 번 누르세요."));
        for (const [title, text] of [["서명 키", out.observer_key], ["클러스터에서 실행할 명령", observerSetupCommands(topology, principal)]]) {
          const block = window.FdaiCodeBlock?.createBlock?.(text, "bash", { title: tr(title), copyable: true, wrap: true });
          issued.append(...(block ? [block] : [el("strong", "", title), el("pre", "cell-mono", text)]));
        }
      },
    ));
    revokeBtn.addEventListener("click", () => run(
      "이 관측기의 요청을 모든 Core 인스턴스에서 바로 거부합니다. 다시 받으려면 새로 등록해야 합니다.",
      (principal) => requestObservers("/revoke", { principal_ref: principal, reason: "Revoked in the Console" }),
    ));
    return box;
  }

  async function hydratePrivateAks(signal) {
    const listRoot = document.getElementById("slPrivAksClusterList");
    const statusBadge = document.getElementById("slPrivAksStatusBadge");
    if (!listRoot) return;
    if (!isLiveMode()) return;

    const mySeq = ++privAksSeq;
    try {
      const res = await fetch("/api/v1/operations/private-aks/proposals", {
        credentials: "same-origin",
        signal,
      });
      if (mySeq !== privAksSeq) return;
      if (!res.ok) throw new Error(`HTTP ${res.status}`);
      const payload = await res.json();
      if (mySeq !== privAksSeq) return;

      const clusters = Array.isArray(payload.clusters) ? payload.clusters : [];
      listRoot.replaceChildren();

      if (payload.measurement_status !== "measured") {
        if (statusBadge) {
          statusBadge.className = "cs-badge tone-neutral";
          statusBadge.replaceChildren(el("span", "cs-dot"), document.createTextNode("연결 대기"));
        }
        listRoot.appendChild(mkEmptyBox("비공개 클러스터 미측정", "데이터베이스가 연결되면 구독 안의 비공개 클러스터를 자동으로 찾아 보여줍니다."));
        return;
      }

      const approvedCnt = payload.approved_count || 0;
      const pendingCnt = payload.pending_hil_count || 0;
      if (statusBadge) {
        const tone = clusters.length === 0 ? "neutral" : (approvedCnt === clusters.length ? "live" : "sre");
        const label = clusters.length > 0
          ? `${clusters.length}개 발견 · 준비 ${approvedCnt}건 · 대기 ${pendingCnt}건`
          : "비공개 클러스터 없음";
        statusBadge.className = `cs-badge tone-${tone}`;
        statusBadge.replaceChildren(el("span", "cs-dot"), document.createTextNode(label));
      }

      if (clusters.length === 0) {
        listRoot.appendChild(mkEmptyBox("추가 연결 설정 불필요", "현재 추가 연결 설정이 필요한 비공개 클러스터가 없습니다."));
        return;
      }

      const observers = requestObservers("");
      clusters.forEach((cl, idx) => {
        const card = el("div", "sl-priv-aks-item");
        if (idx > 0) card.classList.add("has-divider");

        const head = el("div", "card-head");
        const titleWrap = el("div");
        titleWrap.appendChild(el("strong", "", cl.name || cl.cluster_ref));
        const powerKo = POWER_STATE_KO[cl.power_state] || cl.power_state || "미확인";
        const poolKo = cl.has_user_node_pool ? "작업 노드 풀 있음" : "시스템 노드만 있음";
        titleWrap.appendChild(el("p", "wb-item-sub", `${cl.resource_group || "-"} · ${cl.location || "-"} · ${powerKo} · ${poolKo}`));
        head.appendChild(titleWrap);

        const stTone = cl.observation_status === "approved_for_execution"
          ? "live"
          : cl.observation_status === "approval_pending"
            ? "human"
            : "sre";
        const stLabel = cl.observation_status === "approved_for_execution"
          ? "승인 완료 · 실행 준비됨"
          : cl.observation_status === "approval_pending"
            ? "승인 대기 중"
            : cl.observation_status === "plan_configured"
              ? "설정 저장됨"
              : "설정 필요";
        head.appendChild(mkBadge(stTone, stLabel));
        card.appendChild(head);

        const rec = cl.recommendation || {};
        const options = Array.isArray(rec.options) ? rec.options : [];
        if (rec.detected_exposure) {
          card.appendChild(mkKv("추천 연결 경로", EXPOSURE_LABEL_KO[rec.detected_exposure] || rec.detected_exposure));
        }

        const chanLabel = el("label", "sl-field-stack");
        chanLabel.appendChild(el("span", "wb-item-sub", "설치 · 연결 방식"));
        const chanSel = document.createElement("select");
        chanSel.className = "cs-select";
        options.forEach((opt) => {
          const o = document.createElement("option");
          o.value = opt.option_id;
          const prefix = opt.recommended ? "[추천] " : opt.eligible ? "" : "[사용 불가] ";
          const supCount = Array.isArray(opt.supporting_resources) ? opt.supporting_resources.length : 0;
          o.textContent = `${prefix}${CHANNEL_LABEL_KO[opt.channel] || opt.channel} (추가 리소스 ${supCount}개)`;
          o.disabled = !opt.eligible;
          if (opt.option_id === rec.recommended_option_id) o.selected = true;
          chanSel.appendChild(o);
        });
        chanLabel.appendChild(chanSel);
        card.appendChild(chanLabel);

        const subGrid = el("div", "sl-2col-cards");
        const placeLabel = el("label", "sl-field-stack");
        placeLabel.appendChild(el("span", "wb-item-sub", "관측기 실행 위치"));
        const placeSel = document.createElement("select");
        placeSel.className = "cs-select";
        [
          ["user_or_ops_pool_preferred", "일반 작업 노드 우선 배치 (권장)"],
          ["dedicated_ops_pool", "관측 전용 노드 풀에만 배치"],
          ["explicit_system_fallback", "시스템 노드에 예외 배치 (별도 승인)"],
        ].forEach(([val, lbl]) => {
          const o = document.createElement("option");
          o.value = val;
          o.textContent = lbl;
          placeSel.appendChild(o);
        });
        placeLabel.appendChild(placeSel);
        subGrid.appendChild(placeLabel);

        const rbacLabel = el("label", "sl-field-stack");
        rbacLabel.appendChild(el("span", "wb-item-sub", "클러스터 읽기 권한 범위"));
        const rbacSel = document.createElement("select");
        rbacSel.className = "cs-select";
        [
          ["namespace_scoped_allowlist", "선택한 네임스페이스만 읽기 (권장 · 안전)"],
          ["cluster_wide_read_only", "클러스터 전체 읽기 전용"],
        ].forEach(([val, lbl]) => {
          const o = document.createElement("option");
          o.value = val;
          o.textContent = lbl;
          rbacSel.appendChild(o);
        });
        rbacLabel.appendChild(rbacSel);
        subGrid.appendChild(rbacLabel);
        card.appendChild(subGrid);

        const actionBar = el("div", "toolbar-inline");
        const submitBtn = el("button", "cs-btn cs-btn-sm cs-btn-accent", "설정 저장 및 승인 요청");
        submitBtn.type = "button";
        submitBtn.setAttribute("data-action-risk", "write");
        const statusMsg = el("span", "wb-item-sub", "");
        submitBtn.addEventListener("click", async () => {
          submitBtn.disabled = true;
          statusMsg.textContent = "승인 요청 전송 중...";
          try {
            const resp = await fetch("/api/v1/operations/private-aks/configure", {
              method: "POST",
              credentials: "same-origin",
              headers: { "Content-Type": "application/json" },
              body: JSON.stringify({
                topology: cl.topology,
                selection: {
                  cluster_ref: cl.cluster_ref,
                  selected_option_id: chanSel.value,
                  approve_supporting_provisioning: true,
                  approved_target_subscription_id: cl.subscription_id,
                  explicit_run_command_approval: chanSel.value === "opt-oneshot-run-command",
                  override_placement_profile: placeSel.value,
                  system_fallback_approved: placeSel.value === "explicit_system_fallback",
                  override_rbac_profile: rbacSel.value,
                },
                submit_hil_approval: true,
              }),
            });
            const body = await resp.json().catch(() => ({}));
            if (!resp.ok) {
              statusMsg.textContent = body.message || body.error || `요청 실패 (HTTP ${resp.status})`;
            } else if (!body.hil_persisted) {
              statusMsg.textContent = `설정은 검증되었지만 저장되지 않았습니다 (${body.persist_notice || "쓰기 비활성"}).`;
            } else {
              statusMsg.textContent = "설정이 저장되었고 관리자 승인 요청이 접수되었습니다.";
              showToast("비공개 클러스터 연결 설정 및 승인 요청이 접수되었습니다.");
              hydratePrivateAks();
            }
          } catch (_e) {
            statusMsg.textContent = "네트워크 오류로 요청을 전송하지 못했습니다.";
          } finally {
            submitBtn.disabled = false;
          }
        });
        actionBar.appendChild(submitBtn);
        actionBar.appendChild(statusMsg);
        card.appendChild(actionBar);
        card.appendChild(observerSection(cl, observers, () => (
          rbacSel.value === "cluster_wide_read_only" ? [] : cl.topology?.default_allowed_namespaces || []
        )));
        listRoot.appendChild(card);
      });
    } catch (err) {
      if (err && err.name === "AbortError") return;
      if (statusBadge) {
        statusBadge.className = "cs-badge tone-neutral";
        statusBadge.replaceChildren(el("span", "cs-dot"), document.createTextNode("미측정"));
      }
      listRoot.replaceChildren(
        mkEmptyBox("비공개 클러스터 상태 미측정", "상위 운영 API에 연결되지 않아 비공개 클러스터 목록을 불러오지 못했습니다.")
      );
    }
  }

  async function hydrateProvisionAndOnboarding(opts) {
    if (!isLiveMode()) {
      applySampleProvisionView();
      return;
    }
    const signal = opts?.signal;

    const [provRes, onbRes] = await Promise.allSettled([
      fetch("/api/v1/operations/provision", { credentials: "same-origin", signal }).then((r) => (r.ok ? r.json() : Promise.reject(new Error(`HTTP ${r.status}`)))),
      fetch("/api/v1/operations/onboarding", { credentials: "same-origin", signal }).then((r) => (r.ok ? r.json() : Promise.reject(new Error(`HTTP ${r.status}`)))),
      hydratePrivateAks(signal),
    ]);

    if (signal && signal.aborted) return;

    // Provision payload hydration
    if (provRes.status === "fulfilled" && provRes.value && typeof provRes.value === "object") {
      const rawProv = provRes.value;
      const d = (rawProv.data && typeof rawProv.data === "object") ? rawProv.data : rawProv;
      const probes = Array.isArray(d?.startup_readiness?.payload?.results) ? d.startup_readiness.payload.results : [];
      const passedProbes = probes.filter((p) => p.status === "passed" || p.status === "ok").length;
      const totalProbes = probes.length;
      const snaps = Array.isArray(d?.snapshots) ? d.snapshots : [];
      const pf = Array.isArray(d?.preflight) ? d.preflight : [];
      const ent = d?.entitlement && typeof d.entitlement === "object" ? d.entitlement : null;
      const progRun = (d?.latest_progress_run && typeof d.latest_progress_run === "object")
        ? d.latest_progress_run
        : (d?.progress_run && typeof d.progress_run === "object" ? d.progress_run : null);
      const runId = progRun?.id || progRun?.run_id || "";
      const runLabel = progRun?.name || runId || "미측정";
      const pfRev = pf[0]?.payload?.revision ?? null;
      const auditProbe = probes.find((p) => p.probe_id === "audit.chain") || null;
      const auditLinked = auditProbe?.check === "hash_links" && auditProbe.status === "passed";
      provHasRun = Boolean(progRun);

      const streamEl = document.getElementById("slProvStreamState");
      const runIdEl = document.getElementById("slProvRunId");
      if (streamEl) streamEl.textContent = "실시간 연결됨";
      if (runIdEl) runIdEl.textContent = runId || "기록 없음";

      const sumBody = document.getElementById("slProvSummaryBody");
      if (sumBody) {
        const snapTxt = snaps[0]
          ? `${fmtNumber(snaps[0].resource_count)}개 리소스 / ${fmtNumber(snaps[0].link_count)}개 관계`
          : "미측정";
        const entLabel = ent?.notice && ent.notice !== "none" ? ent.notice : (ent ? "정상 권한" : "미측정");
        const stageLabel = progRun?.stage ? humanMode(progRun.stage) : (progRun?.state ? humanMode(progRun.state) : "확인 대기");
        const recordedAt = progRun?.recorded_at || ent?.observed_at || "";
        const nodes = [
          mkKv("최근 실행 상태", runId ? `${stageLabel} (${runLabel})` : "실행 기록 없음"),
          mkKv("사전 점검 리비전", pfRev != null ? `리비전 ${fmtNumber(pfRev)}` : "미측정"),
          mkKv("활성 스냅샷", snapTxt),
          mkKv("사용 권한 상태", entLabel),
        ];
        if (probes.length > 0) {
          nodes.push(mkKv("기동 준비 프로브", `${passedProbes} / ${totalProbes} 통과`));
        }
        if (recordedAt) {
          nodes.push(mkKv("마지막 관측 시각", shortWhen(recordedAt)));
        }
        sumBody.replaceChildren(...nodes);
      }

      liveProvTabRows.readiness = probes.map((p, idx) => {
        const ok = p.status === "passed" || p.status === "ok";
        const lat = typeof p.latency_ms === "number" ? `${p.latency_ms.toFixed(1)}ms` : "미측정";
        return {
          id: p.probe_id || `probe-${idx + 1}`,
          label: humanProbeName(p.probe_id, p),
          tone: ok ? "live" : "sre",
          badge: `${ok ? "통과" : humanMode(p.status || "점검 필요")} · ${lat}`,
        };
      });

      liveProvTabRows.stages = [
        {
          id: "stage-1-entitlement",
          label: "1단계 · 라이선스 · 사용 권한 검증",
          detail: "구독·권한 프로젝션 및 실행 범위 경계 확인",
          tone: ent ? "live" : "neutral",
          badge: ent ? (ent.notice === "none" ? "정상 권한 확인" : (ent.notice || "확인됨")) : "미측정",
        },
        {
          id: "stage-2-preflight",
          label: "2단계 · 배포 환경 사전 점검",
          detail: "필수 인프라·네트워크·정책 선행 조건 검증",
          tone: pf.length ? "live" : "neutral",
          badge: pf.length ? `리비전 ${pfRev ?? "-"} · ${shortWhen(pf[0]?.updated_at)}` : "기록 대기",
        },
        {
          id: "stage-3-signature",
          label: "3단계 · Hub 공개키 서명 · 다이제스트 검증",
          detail: "hub.msfdai.com 서명 이미지 검증 · 실패 시 소스 빌드 임의 우회 금지",
          tone: "neutral",
          badge: "배포 실행 시 검증",
        },
        {
          id: "stage-4-db-migration",
          label: "4단계 · PostgreSQL 원장 스키마 · 기동 프로브",
          detail: "데이터베이스 스키마·운영 이력·시맨틱 카탈로그 기동 준비 확인",
          tone: totalProbes > 0 && passedProbes === totalProbes ? "live" : (totalProbes > 0 ? "sre" : "neutral"),
          badge: totalProbes > 0 ? `프로브 ${passedProbes} / ${totalProbes} 통과` : "미측정",
        },
        {
          id: "stage-5-inventory",
          label: "5단계 · Azure Resource Graph 인벤토리 스냅샷",
          detail: snaps[0]
            ? `활성 스냅샷 기준 ${snaps[0].resource_count ?? "미측정"}개 리소스 · ${snaps[0].link_count ?? "미측정"}개 관계 적재`
            : "인벤토리 스냅샷 수집 대기",
          tone: snaps[0] && (snaps[0].status === "active" || snaps[0].status === "superseded") ? "live" : "neutral",
          badge: snaps[0] ? `${humanMode(snaps[0].status)} · ${snaps[0].resource_count ?? "미측정"}개` : "미수집",
        },
        {
          id: "stage-6-control-plane",
          label: "6단계 · 제어 평면 · 관측 수집기 연결",
          detail: "핵심 제어 루프·관측 에이전트 채널 정상 연결 확인",
          tone: progRun ? "live" : "neutral",
          badge: progRun ? `${runLabel} 완료` : "실행 기록 대기",
        },
        {
          id: "stage-7-effect-verify",
          label: "7단계 · 독립 효과 검증 · 운영 이력 봉인",
          detail: "최근 운영 이력의 해시 연결만 확인합니다. 배포 효과 검증 기록은 아직 없습니다.",
          tone: auditLinked ? "live" : (auditProbe?.status === "failed" ? "sre" : "neutral"),
          badge: auditLinked
            ? `최근 ${fmtNumber(auditProbe.records_checked)}건 해시 연결 확인`
            : (auditProbe?.status === "failed" ? "운영 이력 점검 실패" : "미측정"),
        },
      ];

      liveProvTabRows.resources = snaps.slice(0, 6).map((s, idx) => ({
        id: s.id || `res-snap-${idx + 1}`,
        label: `${s.source || "인벤토리 스냅샷"} #${idx + 1}`,
        tone: s.status === "active" ? "live" : "neutral",
        badge: `${s.resource_count ?? "미측정"}개 리소스 / ${s.link_count ?? "미측정"}개 관계`,
      }));
    } else {
      liveProvTabRows = { stages: [], readiness: [], resources: [] };
      const streamEl = document.getElementById("slProvStreamState");
      if (streamEl) streamEl.textContent = "미연결 · 미측정";
      const sumBody = document.getElementById("slProvSummaryBody");
      if (sumBody) {
        sumBody.replaceChildren(mkEmptyBox("배포 요약 미측정", "상위 운영 API에서 배포 프로젝션을 가져오지 못했습니다."));
      }
    }
    renderProvisionTab();

    // Onboarding payload hydration
    if (onbRes.status === "fulfilled" && onbRes.value && typeof onbRes.value === "object") {
      const rawOnb = onbRes.value;
      const d = (rawOnb.data && typeof rawOnb.data === "object") ? rawOnb.data : rawOnb;
      const onb = d?.onboarding && typeof d.onboarding === "object" ? d.onboarding : null;
      if (!onb) {
        liveOnbItems = [];
      } else {
        const missingRes = Array.isArray(onb.missing_resources) ? onb.missing_resources : [];
        const missingRoles = Array.isArray(onb.missing_role_assignments) ? onb.missing_role_assignments : [];
        const scopeEntries = Array.isArray(d?.effective_scope?.monitoring?.entries) ? d.effective_scope.monitoring.entries : [];
        const subLabel = scopeEntries.length > 0
          ? scopeEntries.map((e) => e.subscription || e.address).filter(Boolean).join(", ")
          : "미등록";
        const probes = Array.isArray(d?.startup_readiness?.payload?.results) ? d.startup_readiness.payload.results : [];
        const passedProbes = probes.filter((p) => p.status === "passed" || p.status === "ok").length;
        const totalProbes = probes.length;

        const probeDesc = document.getElementById("slOnbProbeModeDesc");
        if (probeDesc) probeDesc.textContent = `프로브 상태: ${humanMode(onb.probe_mode || "unconfigured")} · PostgreSQL 실측`;
        const presEl = document.getElementById("slOnbPresentRes");
        if (presEl) presEl.textContent = onb.present_resource_count != null ? `${onb.present_resource_count}개` : "미측정";
        const missResEl = document.getElementById("slOnbMissingRes");
        if (missResEl) {
          missResEl.textContent = missingRes.length
            ? `${missingRes.length}개 (${missingRes.join(", ")})`
            : "0개 (누락 없음)";
        }
        const missRoleEl = document.getElementById("slOnbMissingRole");
        if (missRoleEl) missRoleEl.textContent = `${missingRoles.length}건`;

        const tupleCard = document.getElementById("slOnbMissingTupleCard");
        if (tupleCard) {
          if (missingRoles.length > 0) {
            const first = missingRoles[0];
            const roleTxt = typeof first === "string" ? first : (first?.role || JSON.stringify(first));
            tupleCard.replaceChildren(
              el("div", "insp-title", "누락 RBAC 3-튜플 (주체 · 역할 · 대상)"),
              mkKv("필요 역할", roleTxt),
              mkKv("대상 범위", subLabel, true)
            );
          } else {
            tupleCard.replaceChildren(
              el("div", "insp-title", "RBAC · 유효 범위 검증 완료"),
              mkKv("확인된 역할", onb.present_role_count != null ? `${onb.present_role_count}개 할당 완료` : "미측정"),
              mkKv("프로브 상태", humanMode(onb.probe_mode || "configured")),
              mkKv("대상 범위", subLabel, true)
            );
          }
        }

        liveOnbItems = [
          {
            id: "onb-db-1",
            done: Boolean(onb.ready && !onb.blocked),
            title: "초기 설정 전체 상태",
            detail: onb.ready ? "초기 설정을 마쳤습니다. 막고 있는 항목이 없습니다." : (onb.error ? `막고 있는 이유: ${onb.error}` : "아직 끝나지 않은 항목이 있습니다."),
            action: null,
          },
          {
            id: "onb-db-2",
            done: missingRes.length === 0,
            title: `필수 Azure 리소스 연결 (${onb.present_resource_count ?? "미측정"}개 확인 · 누락 ${missingRes.length}개)`,
            detail: missingRes.length ? `누락 리소스: ${missingRes.join(", ")}` : "필요한 Azure 리소스를 모두 확인했습니다.",
            action: missingRes.length ? "provision" : null,
          },
          {
            id: "onb-db-3",
            done: missingRoles.length === 0,
            title: `Azure RBAC 역할 할당 (${onb.present_role_count ?? "미측정"}개 확인 · 누락 ${missingRoles.length}건)`,
            detail: missingRoles.length ? `빠진 역할: ${missingRoles.join(", ")}` : "필요한 Azure 역할이 모두 할당되어 있습니다.",
            action: missingRoles.length ? "iam" : null,
          },
          {
            id: "onb-db-4",
            done: scopeEntries.length > 0,
            title: `관제할 Azure 범위 등록 (구독 ${scopeEntries.length}개)`,
            detail: scopeEntries.length > 0 ? `관측 범위: ${subLabel}` : "등록된 관측 구독 범위가 없습니다.",
            action: "env",
          },
          {
            id: "onb-db-5",
            done: totalProbes > 0 && passedProbes === totalProbes,
            title: `서비스 시작 점검 (${totalProbes > 0 ? `${passedProbes} / ${totalProbes} 통과` : "미측정"})`,
            detail: totalProbes > 0 ? "데이터베이스와 핵심 서비스가 제대로 시작했는지 확인합니다." : "점검 결과가 아직 없습니다.",
            action: "env",
          },
        ];
      }
    } else {
      liveOnbItems = null;
      const probeDesc = document.getElementById("slOnbProbeModeDesc");
      if (probeDesc) probeDesc.textContent = "프로브 상태: 미측정 (상위 API 미연결)";
      const tupleCard = document.getElementById("slOnbMissingTupleCard");
      if (tupleCard) {
        tupleCard.replaceChildren(mkEmptyBox("누락 권한 정보 미측정", "온보딩 프로브 응답을 불러오지 못했습니다."));
      }
    }
    renderOnboardingChecklist();
  }

  // =========================================================================
  // 2. Settings Integrations - Delivery History & Breakers Tab
  // =========================================================================

  const SAMPLE_DELIV_ROWS = [
    { id: "deliv-9104", ch: "Teams", ref: "prod-core-kr · 대화 #402", tone: "live", status: "전송 완료 (1회)", latency: "142ms", time: "09:42:11" },
    { id: "deliv-9103", ch: "Slack", ref: "prod-core-kr · 대화 #401", tone: "live", status: "전송 완료 (1회)", latency: "118ms", time: "09:38:04" },
    { id: "deliv-9102", ch: "Webhook", ref: "prod-core-kr · 경보 #88", tone: "sre", status: "재시도 중 (2회)", latency: "310ms", time: "09:31:50" },
    { id: "deliv-9101", ch: "Email", ref: "prod-core-kr · 일일 요약", tone: "live", status: "전송 완료 (1회)", latency: "245ms", time: "09:00:02" },
    { id: "deliv-9100", ch: "Web", ref: "prod-core-kr · 대화 #399", tone: "live", status: "전송 완료 (1회)", latency: "48ms", time: "08:54:19" },
  ];

  const SAMPLE_BREAKERS = [
    { name: "Teams Ops 브레이커", tone: "live", label: "닫힘 (정상)" },
    { name: "Slack SRE 브레이커", tone: "live", label: "닫힘 (정상)" },
    { name: "Webhook Pager 브레이커", tone: "sre", label: "반열림 (재시도 중)" },
    { name: "Email SMTP 브레이커", tone: "live", label: "닫힘 (정상)" },
  ];

  let activeIntTab = "channels";
  let delivChannelFilter = "all";
  let delivSearchQuery = "";
  let liveDelivRows = null;
  let liveDelivBreakers = null;
  let liveDelivMeta = null;
  let lastNotifiedDlqCount = 0;

  function setIntegrationsTab(next, opts) {
    const normalized = next === "delivery" ? "delivery" : "channels";
    activeIntTab = normalized;
    document.querySelectorAll("#slIntSubtabs [data-int-tab]").forEach((btn) => {
      const on = btn.getAttribute("data-int-tab") === normalized;
      btn.classList.toggle("is-active", on);
      btn.setAttribute("aria-selected", String(on));
    });
    document.querySelectorAll("[data-int-tab-panel]").forEach((panel) => {
      panel.hidden = panel.getAttribute("data-int-tab-panel") !== normalized;
    });
    if (!opts?.skipUrlSync) {
      setUrlParam({ tab: normalized === "delivery" ? "delivery" : "" }, { push: opts?.push !== false });
    }
    if (normalized === "delivery") {
      if (isLiveMode() && liveDelivRows === null) {
        hydrateDeliveryTab().catch(() => {});
      } else {
        renderDeliveryTab();
      }
    }
  }

  function syncIntegrationsTabFromUrl() {
    const params = new URLSearchParams(location.search);
    const t = (params.get("tab") || "").trim().toLowerCase();
    setIntegrationsTab(t === "delivery" ? "delivery" : "channels", { skipUrlSync: true });
  }

  function renderDeliveryTab() {
    const tbody = document.getElementById("slDelivTableBody");
    const ratioEl = document.getElementById("slDelivRatioBars");
    const brkEl = document.getElementById("slDelivBreakersBody");
    const summaryEl = document.getElementById("slDelivFilterSummary");
    const retryDlqBadge = document.getElementById("slDelivRetryDlqBadge");
    if (!tbody) return;

    const allRows = isLiveMode() ? (liveDelivRows || []) : SAMPLE_DELIV_ROWS;
    if (retryDlqBadge) {
      const retryOrDlqCnt = allRows.filter((r) => r.tone === "sec" || r.tone === "sre" || Boolean(r.isDlq)).length;
      const measured = !isLiveMode() || Boolean(liveDelivMeta?.measured);
      retryDlqBadge.className = `cs-badge tone-${!measured ? "neutral" : (retryOrDlqCnt > 0 ? "sre" : "live")}`;
      retryDlqBadge.replaceChildren(
        el("span", "cs-dot"),
        document.createTextNode(measured ? `재시도/DLQ: ${retryOrDlqCnt}건` : "재시도/DLQ: 미측정")
      );
    }
    const channelFiltered = delivChannelFilter === "all"
      ? allRows
      : delivChannelFilter === "DLQ"
        ? allRows.filter((r) => r.tone === "sec" || r.tone === "sre" || Boolean(r.isDlq))
        : allRows.filter((r) => String(r.ch || "").toLowerCase() === delivChannelFilter.toLowerCase());
    const qLower = delivSearchQuery.trim().toLowerCase();
    const filtered = qLower
      ? channelFiltered.filter((r) =>
          `${r.id || ""} ${r.ch || ""} ${r.ref || ""} ${r.status || ""} ${r.record?.last_error_code || ""}`.toLowerCase().includes(qLower)
        )
      : channelFiltered;

    if (summaryEl) {
      summaryEl.textContent = delivChannelFilter === "all"
        ? `전체 채널 전송 이력 ${filtered.length}건 표시 중 (채널 버튼으로 필터링)`
        : delivChannelFilter === "DLQ"
          ? `DLQ(실패·재시도) 빠른 필터 적용 중 (${filtered.length} / ${allRows.length}건)`
          : `${delivChannelFilter} 채널 필터 적용 중 (${filtered.length} / ${allRows.length}건)`;
    }

    // Ratio bars
    if (ratioEl) {
      if (!allRows.length) {
        ratioEl.replaceChildren(
          mkEmptyBox("채널별 전송 비율 없음 (미측정)", "수집된 아웃바운드 알림 전송 기록이 아직 없습니다.")
        );
      } else {
        const groups = new Map();
        allRows.forEach((r) => {
          const g = groups.get(r.ch) || { total: 0, ok: 0 };
          g.total += 1;
          if (r.tone === "live") g.ok += 1;
          groups.set(r.ch, g);
        });
        const frag = document.createDocumentFragment();
        groups.forEach((g, ch) => {
          const pct = g.total > 0 ? Math.round((g.ok / g.total) * 1000) / 10 : 0;
          const row = el("div", "sl-ratio-row");
          row.appendChild(el("strong", "", `${ch} 채널`));
          const track = el("div", "sl-meter-track");
          const fill = el("div", `sl-meter-fill ${pct < 95 ? "is-sre" : ""}`);
          fill.style.width = `${pct}%`;
          track.appendChild(fill);
          row.appendChild(track);
          row.appendChild(el("span", "cell-num", `${fmtPercent(pct)} · ${fmtNumber(g.total)}건`));
          frag.appendChild(row);
        });
        ratioEl.replaceChildren(frag);
      }
    }

    // Delivery rows table
    if (!filtered.length) {
      const trEl = document.createElement("tr");
      const td = document.createElement("td");
      td.colSpan = 6;
      td.className = "wb-item-sub";
      td.textContent = allRows.length === 0
        ? "수집된 알림 전송 이력이 없습니다 (미측정)."
        : `${delivChannelFilter} 채널의 전송 이력이 없습니다.`;
      trEl.appendChild(td);
      tbody.replaceChildren(trEl);
    } else {
      const frag = document.createDocumentFragment();
      // The detail panel reads the whole record from here; the row shows only part of it.
      window.fdaiSettingsDeliveryRecords = new Map(filtered.map((r) => [String(r.id), r.record || {
        channel_kind: r.ch,
        state: r.tone === "live" ? "delivered" : "retrying",
        latency_text: r.latency,
        time_text: r.time,
      }]));
      filtered.forEach((r) => {
        const trEl = document.createElement("tr");
        trEl.className = "sl-selectable";
        trEl.setAttribute("data-deliv-id", r.id);
        trEl.setAttribute("data-sl-item-id", `deliv:${r.id}`);
        trEl.tabIndex = 0;
        const tdId = el("td", "cell-mono", r.id);
        const tdCh = el("td", "", r.ch);
        const tdRef = el("td", "", r.ref);
        if (delivSearchQuery.trim()) {
          safeHighlightNode(tdId, delivSearchQuery);
          safeHighlightNode(tdCh, delivSearchQuery);
          safeHighlightNode(tdRef, delivSearchQuery);
        }
        trEl.appendChild(tdId);
        trEl.appendChild(tdCh);
        trEl.appendChild(tdRef);
        const stTd = document.createElement("td");
        stTd.appendChild(mkStatusInline(r.tone, r.status));
        trEl.appendChild(stTd);
        trEl.appendChild(el("td", "cell-mono", r.latency));
        const tdTime = document.createElement("td");
        tdTime.className = "cell-mono";
        const timeEl = document.createElement("time");
        if (r.rawCreatedAt) timeEl.setAttribute("data-fdai-reltime", String(r.rawCreatedAt));
        timeEl.textContent = r.rawCreatedAt ? shortWhen(r.rawCreatedAt) : (r.time || "-");
        tdTime.appendChild(timeEl);
        trEl.appendChild(tdTime);
        frag.appendChild(trEl);
      });
      tbody.replaceChildren(frag);
    }

    // Breakers & latency metrics
    if (brkEl) {
      if (!isLiveMode()) {
        const nodes = SAMPLE_BREAKERS.map((b) => mkKv(b.name, mkBadge(b.tone, b.label)));
        nodes.push(
          mkKv("p95 전송 지연", "310ms"),
          mkKv("중복 전송 위험", "0건"),
          mkKv("전송 실패 보관함(DLQ)", "1건")
        );
        brkEl.replaceChildren(...nodes);
      } else {
        const breakers = Array.isArray(liveDelivBreakers) ? liveDelivBreakers : [];
        const nodes = [];
        if (!breakers.length) {
          nodes.push(mkEmptyBox("등록된 채널 브레이커 없음 (미측정)", "기록된 서킷 브레이커 상태가 없습니다."));
        } else {
          breakers.forEach((b) => {
            const closed = String(b.mode || "").toLowerCase() === "closed";
            const chName = b.channel_kind ? String(b.channel_kind).toUpperCase() : "채널";
            const rawAdapter = String(b.adapter_id || "").replace(/^adapter:/i, "");
            const adapterLabel = rawAdapter.includes("primary") ? "기본 어댑터" : (rawAdapter || "어댑터");
            nodes.push(
              mkKv(
                `${chName} ${adapterLabel}`,
                mkBadge(closed ? "live" : "sre", `${humanMode(b.mode)} · ${humanMode(b.reason || "healthy")}`)
              )
            );
          });
          const latestBrkTs = breakers.map((b) => b.updated_at).filter(Boolean).sort().reverse()[0];
          if (latestBrkTs) {
            nodes.push(mkKv("마지막 검증 시각", shortWhen(latestBrkTs), true));
          }
        }
        const meta = liveDelivMeta || {};
        nodes.push(
          mkKv("실측 전송 건수", meta.measured ? `${fmtNumber(allRows.length)}건` : "미측정"),
          mkKv("p95 전송 지연", meta.p95Text || "미측정"),
          mkKv("중복 전송 위험", meta.measured ? `${fmtNumber(meta.dupRisk ?? 0)}건` : "미측정"),
          mkKv("전송 실패 보관함(DLQ)", meta.measured ? `${fmtNumber(meta.dlqCount ?? 0)}건` : "미측정")
        );
        brkEl.replaceChildren(...nodes);
      }
    }
  }

  async function hydrateDeliveryTab(opts) {
    if (!isLiveMode()) {
      renderDeliveryTab();
      return;
    }
    try {
      const res = await fetch("/api/v1/operations/conversation-delivery", {
        credentials: "same-origin",
        signal: opts?.signal,
      });
      if (!res.ok) throw new Error(`HTTP ${res.status}`);
      const rawDeliv = await res.json();
      const d = (rawDeliv && rawDeliv.data && typeof rawDeliv.data === "object") ? rawDeliv.data : rawDeliv;
      const items = Array.isArray(d?.items) ? d.items : [];
      const breakers = Array.isArray(d?.breakers) ? d.breakers : [];

      const durations = [];
      liveDelivRows = items.map((it) => {
        const chRaw = String(it.channel_kind || "web");
        const ch = chRaw.charAt(0).toUpperCase() + chRaw.slice(1).toLowerCase();
        const ok = it.state === "delivered" || it.state === "sent";
        let latencyText = "미측정";
        const measuredMs = typeof it.duration_ms === "number" && Number.isFinite(it.duration_ms) && it.duration_ms >= 0
          ? it.duration_ms
          : (typeof it.latency_ms === "number" && Number.isFinite(it.latency_ms) && it.latency_ms >= 0 ? it.latency_ms : null);
        if (measuredMs !== null) {
          durations.push(measuredMs);
          latencyText = measuredMs < 1000 ? `${Math.round(measuredMs)}ms` : `${(measuredMs / 1000).toFixed(2)}초`;
        } else if (it.created_at && it.terminal_at) {
          const cMs = Date.parse(String(it.created_at));
          const tMs = Date.parse(String(it.terminal_at));
          if (Number.isFinite(cMs) && Number.isFinite(tMs) && tMs >= cMs) {
            const diff = tMs - cMs;
            durations.push(diff);
            latencyText = diff < 1000 ? `${diff}ms` : `${(diff / 1000).toFixed(1)}초`;
          }
        } else if (!ok) {
          latencyText = "전송 중";
        }
        const convNum = String(it.conversation_id || "").replace(/^conv-local-/i, "#");
        return {
          id: it.delivery_id || "deliv",
          record: it,
          ch,
          ref: `${it.scope_ref || "기본 범위"} · 대화 ${convNum || "-"}`,
          tone: ok ? "live" : (it.last_error_code ? "sec" : "sre"),
          status: ok
            ? `전송 완료 (${it.attempt_count || 1}회)`
            : (it.last_error_code || it.state === "failed" ? "전달 실패" : humanMode(it.state || "pending")),
          latency: latencyText,
          rawCreatedAt: it.created_at || "",
          time: shortWhen(it.created_at),
        };
      });

      let p95Text = "미측정";
      if (durations.length > 0) {
        durations.sort((a, b) => a - b);
        const idx = Math.min(durations.length - 1, Math.floor(durations.length * 0.95));
        p95Text = `${Math.round(durations[idx])}ms`;
      }
      const dlqCount = items.filter((i) => i.last_error_code || i.state === "failed" || i.state === "dlq").length;
      liveDelivBreakers = breakers;
      liveDelivMeta = {
        measured: true,
        p95Text,
        dupRisk: items.filter((i) => i.duplicate_risk).length,
        dlqCount,
      };
      if (dlqCount > 0 && lastNotifiedDlqCount !== dlqCount) {
        lastNotifiedDlqCount = dlqCount;
        pushSettingsNotification("warn", "알림 전송 DLQ 감지", `실패·DLQ 건수 ${dlqCount}건이 감지되었습니다.`);
      }
    } catch (err) {
      if (err && err.name === "AbortError") return;
      liveDelivRows = [];
      liveDelivBreakers = [];
      liveDelivMeta = { measured: false };
    }
    renderDeliveryTab();
  }

  // =========================================================================
  // 3. Event Wiring & Public Hooks
  // =========================================================================

  function bindEvents() {
    // Provision section tabs (배포 관리 | 초기 설정 체크리스트)
    document.querySelectorAll("#slProvSectionTabs [data-prov-section]").forEach((btn) => {
      btn.addEventListener("click", () => {
        setProvSection(btn.getAttribute("data-prov-section"), { push: true });
      });
    });

    // 3 deployment paths radio cards (click + ArrowLeft/ArrowRight keyboard navigation)
    const provPathBtns = Array.from(document.querySelectorAll("#slProvPathGrid [data-prov-path]"));
    function selectProvPathBtn(btn, focusBtn) {
      const key = btn.getAttribute("data-prov-path") || "hub";
      provPathBtns.forEach((x) => {
        const on = x === btn;
        x.classList.toggle("is-selected", on);
        x.setAttribute("aria-checked", String(on));
        x.tabIndex = on ? 0 : -1;
      });
      if (focusBtn) btn.focus();
      provPath = PROV_PATHS[key] ? key : "hub";
      renderProvisionTab();
      const meta = PROV_PATHS[key];
      if (meta) {
        const t = document.getElementById("slProvPathTitle");
        const d = document.getElementById("slProvPathDesc");
        if (t) t.textContent = meta.title;
        if (d) d.textContent = meta.desc;
      }
      showToast(`배포 경로 선택: ${meta ? meta.title : key}`);
    }
    provPathBtns.forEach((btn, idx) => {
      btn.tabIndex = btn.classList.contains("is-selected") ? 0 : -1;
      btn.addEventListener("click", () => selectProvPathBtn(btn, false));
      btn.addEventListener("keydown", (ev) => {
        if (ev.key === "ArrowRight" || ev.key === "ArrowDown") {
          ev.preventDefault();
          selectProvPathBtn(provPathBtns[(idx + 1) % provPathBtns.length], true);
        } else if (ev.key === "ArrowLeft" || ev.key === "ArrowUp") {
          ev.preventDefault();
          selectProvPathBtn(provPathBtns[(idx - 1 + provPathBtns.length) % provPathBtns.length], true);
        }
      });
    });

    // Provision evidence subtabs (단계 진행 | 준비 상태 | 생성 리소스)
    document.querySelectorAll("#slProvEvidenceTabs [data-prov-tab]").forEach((btn) => {
      btn.addEventListener("click", () => {
        provTab = btn.getAttribute("data-prov-tab") || "stages";
        document.querySelectorAll("#slProvEvidenceTabs [data-prov-tab]").forEach((x) => {
          const on = x === btn;
          x.classList.toggle("is-active", on);
          x.setAttribute("aria-selected", String(on));
        });
        renderProvisionTab();
      });
    });

    // Private AKS refresh
    document.getElementById("slPrivAksRefreshBtn")?.addEventListener("click", () => {
      hydratePrivateAks().catch(() => {});
    });

    // Integrations subtabs (외부 채널 연동 설정 | 알림 전송 이력 · 브레이커)
    document.querySelectorAll("#slIntSubtabs [data-int-tab]").forEach((btn) => {
      btn.addEventListener("click", () => {
        setIntegrationsTab(btn.getAttribute("data-int-tab"), { push: true });
      });
    });

    // Delivery channel filter chips
    document.querySelectorAll("#slDelivChannelFilter [data-deliv-ch]").forEach((btn) => {
      btn.addEventListener("click", () => {
        delivChannelFilter = btn.getAttribute("data-deliv-ch") || "all";
        document.querySelectorAll("#slDelivChannelFilter [data-deliv-ch]").forEach((x) => {
          const on = x === btn;
          x.classList.toggle("is-active", on);
          x.setAttribute("aria-pressed", String(on));
        });
        renderDeliveryTab();
      });
    });

    // Delivery refresh button
    document.getElementById("slDelivRefreshBtn")?.addEventListener("click", () => {
      hydrateDeliveryTab().catch(() => {});
    });

    // Delivery CSV export (C100-110, safe CSV formula neutralization)
    document.getElementById("slDelivExportCsvBtn")?.addEventListener("click", () => {
      const allRows = isLiveMode() ? (liveDelivRows || []) : SAMPLE_DELIV_ROWS;
      const filtered = delivChannelFilter === "all"
        ? allRows
        : delivChannelFilter === "DLQ"
          ? allRows.filter((r) => r.tone === "sec" || r.tone === "sre" || Boolean(r.isDlq))
          : allRows.filter((r) => String(r.ch || "").toLowerCase() === delivChannelFilter.toLowerCase());
      if (!filtered.length) {
        showToast("내보낼 알림 전송 이력이 없습니다.");
        return;
      }
      downloadCsvFile(
        `fdai-delivery-history-${delivChannelFilter.toLowerCase()}.csv`,
        ["전송 ID", "채널", "연계 항목", "상태 · 재시도", "지연", "시각"],
        filtered.map((r) => [r.id, r.ch, r.ref, r.status, r.latency, r.time])
      );
      showToast(`알림 전송 이력 ${filtered.length}건을 CSV로 내보냈습니다.`);
    });

    // Environment collector CSV export + one-click block reason copy (C100-105)
    document.getElementById("slCollectorExportCsvBtn")?.addEventListener("click", () => {
      const rows = Array.from(document.querySelectorAll("#slCollectorList [data-collector-row]"))
        .filter((r) => !r.hidden);
      if (!rows.length) {
        showToast("내보낼 수집기 항목이 없습니다.");
        return;
      }
      const csvRows = rows.map((row) => {
        const id = row.getAttribute("data-sl-item-id") || "";
        const status = row.getAttribute("data-collector-status") || "";
        const title = row.querySelector("strong")?.textContent?.trim() || "";
        const desc = row.querySelector(".wb-item-sub")?.textContent?.trim() || "";
        const reason = row.querySelector(".disc-body")?.textContent?.replace(/\s+/g, " ").trim() || "없음";
        return [id, title, status, desc, reason];
      });
      downloadCsvFile(
        "fdai-collectors.csv",
        ["수집기 ID", "이름", "상태", "설명", "차단 사유"],
        csvRows
      );
      showToast(`수집기 ${csvRows.length}건을 CSV로 내보냈습니다.`);
    });

    document.getElementById("slCollectorList")?.addEventListener("click", async (ev) => {
      const copyBtn = ev.target?.closest?.("[data-sl-copy-reason]");
      if (!copyBtn) return;
      ev.stopPropagation();
      const discBody = copyBtn.closest(".disc-body");
      const reasonLines = discBody
        ? Array.from(discBody.querySelectorAll("div:not(.toolbar-inline)"))
            .map((d) => (d.textContent || "").trim())
            .filter(Boolean)
            .join("\n")
        : "";
      if (!reasonLines) return;
      try {
        await navigator.clipboard.writeText(reasonLines);
        showToast("수집기 차단 사유를 클립보드에 복사했습니다.");
      } catch (_e) {
        window.__fdaiReportDiag?.("settings", _e);
        showToast("클립보드 복사에 실패했습니다. 내용을 직접 선택해 복사하세요.");
      }
    });

