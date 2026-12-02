/* FDAI Console v4 - Settings Provision, Onboarding & Delivery History Module
 * 100% DOM API rendering, Live/Sample isolation, URL = View State SSOT.
 */
(function () {
  "use strict";

  function isLiveMode() {
    if (window.fdaiV4Live && typeof window.fdaiV4Live.getMode === "function") {
      return window.fdaiV4Live.getMode() !== "sample";
    }
    return true;
  }

  function tr(text) {
    if (text == null) return "";
    const s = String(text);
    if (window.fdaiV4I18n && typeof window.fdaiV4I18n.translate === "function") {
      return window.fdaiV4I18n.translate(s);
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
    const row = el("div", "insp-kv");
    row.appendChild(el("span", "", label));
    if (valueOrNode instanceof Node) {
      row.appendChild(valueOrNode);
    } else {
      row.appendChild(el("strong", mono ? "cell-mono" : "", valueOrNode == null ? "미측정" : String(valueOrNode)));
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

  function humanProbeName(id) {
    const k = String(id || "").trim();
    const map = {
      "audit.append": "감사 로그 기록 점검",
      "audit.chain": "운영 이력 해시 무결성 점검",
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
  let provStageStep = 0;
  let onbIncompleteOnly = false;
  let liveProvTabRows = { stages: null, readiness: null, resources: null };
  let liveOnbItems = null;
  let privAksSeq = 0;

  function setProvSection(next, opts) {
    const normalized = next === "onboarding" ? "onboarding" : "provision";
    provSection = normalized;
    document.querySelectorAll("#slProvSectionTabs [data-prov-section]").forEach((btn) => {
      const on = btn.getAttribute("data-prov-section") === normalized;
      btn.classList.toggle("is-active", on);
      btn.setAttribute("aria-selected", String(on));
    });
    document.querySelectorAll("[data-prov-section-panel]").forEach((panel) => {
      panel.hidden = panel.getAttribute("data-prov-section-panel") !== normalized;
    });
    if (!opts?.skipUrlSync) {
      setUrlParam({ view: normalized === "onboarding" ? "onboarding" : "" }, { push: opts?.push !== false });
    }
  }

  function syncProvisionFromUrl() {
    const params = new URLSearchParams(location.search);
    const v = (params.get("view") || "").trim().toLowerCase();
    setProvSection(v === "onboarding" ? "onboarding" : "provision", { skipUrlSync: true });
  }

  function renderProvisionTab() {
    const body = document.getElementById("slProvTabBody");
    const statusBadge = document.getElementById("slProvStageStatus");
    const progTrack = document.getElementById("slProvProgressTrack");
    const progFill = document.getElementById("slProvProgressFill");
    if (!body) return;

    const rows = isLiveMode()
      ? liveProvTabRows[provTab]
      : (SAMPLE_PROV_TABS[provTab] || []);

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
      const doneCnt = rows.filter((r) => r.tone === "live").length;
      const pct = Math.round((doneCnt / rows.length) * 100);
      if (progTrack) progTrack.setAttribute("aria-valuenow", String(pct));
      if (progFill) progFill.style.width = `${pct}%`;
      const sumEl = document.getElementById("slProvProgressSummary");
      if (sumEl) sumEl.textContent = `${fmtPercent(pct)} (${fmtNumber(doneCnt)} / ${fmtNumber(rows.length)} 단계)`;
    }

    const frag = document.createDocumentFragment();
    rows.forEach((r, idx) => {
      const tone = safeTone(r.tone || "neutral");
      if (r.detail) {
        const sym = tone === "live" ? "✓" : tone === "sre" ? "●" : tone === "sec" ? "×" : "○";
        const row = el("div", "sl-prov-stage-row");
        row.setAttribute("role", "button");
        row.setAttribute("tabindex", "0");
        row.setAttribute("data-prov-row-id", r.id || `${provTab}-${idx + 1}`);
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
      box.replaceChildren(
        mkEmptyBox("초기 설정 점검 데이터 없음 (미측정)", "상위 운영 API 또는 PostgreSQL에서 온보딩 프로젝션이 아직 수집되지 않았습니다.")
      );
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
    visibleItems.forEach((it) => {
      const row = el("div", "sl-onb-item");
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
      if (it.detail) copy.appendChild(el("span", "wb-item-sub", it.detail));
      left.appendChild(toggleBtn);
      left.appendChild(copy);
      row.appendChild(left);

      const right = el("div", "toolbar-inline");
      right.appendChild(mkStatusInline(it.done ? "live" : "sre", it.done ? "완료" : "보완 필요"));
      if (it.action === "iam") {
        const a = el("a", "cs-btn cs-btn-sm", "IAM 설정 →");
        a.href = "/settings/iam";
        right.appendChild(a);
      } else if (it.action === "env") {
        const a = el("a", "cs-btn cs-btn-sm", "환경 보기 →");
        a.href = "/settings/environment";
        right.appendChild(a);
      } else if (it.action === "provision") {
        const b = el("button", "cs-btn cs-btn-sm", "배포 관리 →");
        b.type = "button";
        b.addEventListener("click", () => setProvSection("provision", { push: true }));
        right.appendChild(b);
      }
      row.appendChild(right);
      frag.appendChild(row);
    });
    box.replaceChildren(frag);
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
        mkKv("사전 점검 리비전", "리비전 14", true),
        mkKv("활성 스냅샷", "142개 리소스 / 318개 관계", true),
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

  async function hydratePrivateAks(signal) {
    const listRoot = document.getElementById("slPrivAksClusterList");
    const statusBadge = document.getElementById("slPrivAksStatusBadge");
    if (!listRoot) return;
    if (!isLiveMode()) return;

    const mySeq = ++privAksSeq;
    try {
      const res = await fetch("/api/v4/operations/private-aks/proposals", {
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
        const tone = clusters.length === 0 || approvedCnt === clusters.length ? "live" : "sre";
        const label = clusters.length > 0
          ? `${clusters.length}개 발견 · 준비 ${approvedCnt}건 · 대기 ${pendingCnt}건`
          : "모두 연결됨";
        statusBadge.className = `cs-badge tone-${tone}`;
        statusBadge.replaceChildren(el("span", "cs-dot"), document.createTextNode(label));
      }

      if (clusters.length === 0) {
        listRoot.appendChild(mkEmptyBox("추가 연결 설정 불필요", "현재 추가 연결 설정이 필요한 비공개 클러스터가 없습니다."));
        return;
      }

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
        const statusMsg = el("span", "wb-item-sub", "");
        submitBtn.addEventListener("click", async () => {
          submitBtn.disabled = true;
          statusMsg.textContent = "승인 요청 전송 중...";
          try {
            const resp = await fetch("/api/v4/operations/private-aks/configure", {
              method: "POST",
              credentials: "same-origin",
              headers: { "Content-Type": "application/json" },
              body: JSON.stringify({
                cluster_ref: cl.cluster_ref,
                option_id: chanSel.value,
                placement_mode: placeSel.value,
                rbac_scope: rbacSel.value,
                request_hil_approval: true,
              }),
            });
            const body = await resp.json().catch(() => ({}));
            if (!resp.ok) {
              statusMsg.textContent = body.message || body.error || `요청 실패 (HTTP ${resp.status})`;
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
      fetch("/api/v4/operations/provision", { credentials: "same-origin", signal }).then((r) => (r.ok ? r.json() : Promise.reject(new Error(`HTTP ${r.status}`)))),
      fetch("/api/v4/operations/onboarding", { credentials: "same-origin", signal }).then((r) => (r.ok ? r.json() : Promise.reject(new Error(`HTTP ${r.status}`)))),
      hydratePrivateAks(signal),
    ]);

    if (signal && signal.aborted) return;

    // Provision payload hydration
    if (provRes.status === "fulfilled" && provRes.value && typeof provRes.value === "object") {
      const d = provRes.value;
      const probes = Array.isArray(d?.startup_readiness?.payload?.results) ? d.startup_readiness.payload.results : [];
      const passedProbes = probes.filter((p) => p.status === "passed" || p.status === "ok").length;
      const totalProbes = probes.length;
      const snaps = Array.isArray(d?.snapshots) ? d.snapshots : [];
      const pf = Array.isArray(d?.preflight) ? d.preflight : [];
      const ent = d?.entitlement && typeof d.entitlement === "object" ? d.entitlement : null;
      const progRun = d?.progress_run && typeof d.progress_run === "object" ? d.progress_run : null;
      const runId = progRun?.id || progRun?.run_id || "";
      const runLabel = progRun?.name || runId || "미측정";
      const pfRev = pf[0]?.payload?.revision ?? null;

      const streamEl = document.getElementById("slProvStreamState");
      const runIdEl = document.getElementById("slProvRunId");
      if (streamEl) streamEl.textContent = "GET /api/v4/operations/provision 연결됨";
      if (runIdEl) runIdEl.textContent = runId || "-";

      const sumBody = document.getElementById("slProvSummaryBody");
      if (sumBody) {
        const snapTxt = snaps[0]
          ? `${snaps[0].resource_count ?? "미측정"}개 리소스 / ${snaps[0].link_count ?? "미측정"}개 관계`
          : "미측정";
        const entLabel = ent?.notice && ent.notice !== "none" ? ent.notice : (ent ? "정상 권한" : "미측정");
        const nodes = [
          mkKv("최근 실행", runLabel),
          mkKv("사전 점검 리비전", pfRev != null ? `리비전 ${pfRev}` : "미측정", true),
          mkKv("활성 스냅샷", snapTxt, true),
          mkKv("사용 권한 상태", entLabel),
        ];
        if (probes.length > 0) {
          nodes.push(mkKv("기동 준비 프로브", `${passedProbes} / ${totalProbes} 통과`, true));
        }
        sumBody.replaceChildren(...nodes);
      }

      liveProvTabRows.readiness = probes.map((p, idx) => {
        const ok = p.status === "passed" || p.status === "ok";
        const lat = typeof p.latency_ms === "number" ? `${p.latency_ms.toFixed(1)}ms` : "미측정";
        return {
          id: p.probe_id || `probe-${idx + 1}`,
          label: humanProbeName(p.probe_id),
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
          badge: pf.length ? `리비전 ${pfRev ?? "-"} · ${shortClock(pf[0]?.updated_at)}` : "기록 대기",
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
          detail: "2단계 해시 체인 무결성 및 조회 전용 재생 근거 기록",
          tone: totalProbes > 0 && passedProbes === totalProbes ? "live" : "neutral",
          badge: totalProbes > 0 && passedProbes === totalProbes ? "감사 체인 정상" : "검증 대기",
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
      const d = onbRes.value;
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
            title: `온보딩 사전 점검 · ${humanMode(onb.probe_mode || "configured")}`,
            detail: onb.ready ? "실측 온보딩 준비 완료 · 차단 항목 없음" : `차단 사유: ${onb.error || "점검 필요"}`,
            action: null,
          },
          {
            id: "onb-db-2",
            done: missingRes.length === 0,
            title: `필수 Azure 리소스 연결 (${onb.present_resource_count ?? "미측정"}개 확인 · 누락 ${missingRes.length}개)`,
            detail: missingRes.length ? `누락 리소스: ${missingRes.join(", ")}` : "모든 필수 운영 리소스 확인 완료",
            action: missingRes.length ? "provision" : null,
          },
          {
            id: "onb-db-3",
            done: missingRoles.length === 0,
            title: `Azure RBAC 역할 할당 (${onb.present_role_count ?? "미측정"}개 확인 · 누락 ${missingRoles.length}건)`,
            detail: missingRoles.length ? "IAM 접근 권한 요청 화면에서 누락 역할을 검토하세요." : "필수 RBAC 역할 할당 검증 완료",
            action: missingRoles.length ? "iam" : null,
          },
          {
            id: "onb-db-4",
            done: scopeEntries.length > 0,
            title: `유효 관측 범위 등록 (${scopeEntries.length}개 구독)`,
            detail: scopeEntries.length > 0 ? `관측 범위: ${subLabel}` : "등록된 관측 구독 범위가 없습니다.",
            action: "env",
          },
          {
            id: "onb-db-5",
            done: totalProbes > 0 && passedProbes === totalProbes,
            title: `기동 준비 프로브 (${totalProbes > 0 ? `${passedProbes} / ${totalProbes} 통과` : "미측정"})`,
            detail: totalProbes > 0 ? "PostgreSQL 원장 및 핵심 제어 평면 기동 프로브 상태" : "기동 프로브 결과가 아직 수집되지 않았습니다.",
            action: "env",
          },
        ];
      }
    } else {
      liveOnbItems = [];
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
          `${r.id || ""} ${r.ch || ""} ${r.ref || ""} ${r.status || ""}`.toLowerCase().includes(qLower)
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
          row.appendChild(el("span", "cell-mono", `${fmtPercent(pct)} · ${fmtNumber(g.total)}건`));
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
      filtered.forEach((r) => {
        const trEl = document.createElement("tr");
        trEl.setAttribute("data-deliv-id", r.id);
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
        timeEl.textContent = r.rawCreatedAt ? shortClock(r.rawCreatedAt) : (r.time || "-");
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
          mkKv("p95 전송 지연", "310ms", true),
          mkKv("중복 전송 위험", "0건", true),
          mkKv("전송 실패 보관함(DLQ)", "1건", true)
        );
        brkEl.replaceChildren(...nodes);
      } else {
        const breakers = Array.isArray(liveDelivBreakers) ? liveDelivBreakers : [];
        const nodes = [];
        if (!breakers.length) {
          nodes.push(mkEmptyBox("등록된 채널 브레이커 없음 (미측정)", "PostgreSQL에 기록된 서킷 브레이커 상태가 없습니다."));
        } else {
          breakers.forEach((b) => {
            const closed = String(b.mode || "").toLowerCase() === "closed";
            const chName = b.channel_kind ? String(b.channel_kind).toUpperCase() : "채널";
            nodes.push(
              mkKv(
                `${chName} 어댑터 (${b.adapter_id || "-"})`,
                mkBadge(closed ? "live" : "sre", `${humanMode(b.mode)} · ${humanMode(b.reason || "healthy")}`)
              )
            );
          });
        }
        const meta = liveDelivMeta || {};
        nodes.push(
          mkKv("실측 전송 건수", meta.measured ? `${allRows.length}건` : "미측정", true),
          mkKv("p95 전송 지연", meta.p95Text || "미측정", true),
          mkKv("중복 전송 위험", meta.measured ? `${meta.dupRisk ?? 0}건` : "미측정", true),
          mkKv("전송 실패 보관함(DLQ)", meta.measured ? `${meta.dlqCount ?? 0}건` : "미측정", true)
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
      const res = await fetch("/api/v4/operations/conversation-delivery", {
        credentials: "same-origin",
        signal: opts?.signal,
      });
      if (!res.ok) throw new Error(`HTTP ${res.status}`);
      const d = await res.json();
      const items = Array.isArray(d?.items) ? d.items : [];
      const breakers = Array.isArray(d?.breakers) ? d.breakers : [];

      const durations = [];
      liveDelivRows = items.map((it) => {
        const chRaw = String(it.channel_kind || "web");
        const ch = chRaw.charAt(0).toUpperCase() + chRaw.slice(1).toLowerCase();
        const ok = it.state === "delivered" || it.state === "sent";
        let latencyText = "미측정";
        if (typeof it.duration_ms === "number" && Number.isFinite(it.duration_ms) && it.duration_ms >= 0) {
          durations.push(it.duration_ms);
          latencyText = `${Math.round(it.duration_ms)}ms`;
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
          ch,
          ref: `${it.scope_ref || "기본 범위"} · 대화 ${convNum || "-"}`,
          tone: ok ? "live" : (it.last_error_code ? "sec" : "sre"),
          status: ok
            ? `전송 완료 (${it.attempt_count || 1}회)`
            : `${humanMode(it.state || "pending")}${it.last_error_code ? ` · ${it.last_error_code}` : ""}`,
          latency: latencyText,
          rawCreatedAt: it.created_at || "",
          time: shortClock(it.created_at),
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

    // Onboarding -> Provision jump button
    document.getElementById("slOnbJumpProvisionBtn")?.addEventListener("click", () => {
      setProvSection("provision", { push: true });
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

    // Runtime autonomy profile risk checklist & safety boundary guide (C100-108)
    const autonomySel = document.getElementById("slAutonomyProfile");
    const riskBox = document.getElementById("slRuntimeRiskChecklist");
    const riskBadge = document.getElementById("slRuntimeRiskBadge");
    const riskDesc = document.getElementById("slRuntimeRiskDesc");
    const AUTONOMY_RISK_META = {
      "multi-operator-shadow": {
        tone: "live",
        badge: "표준 안전 (시범 관찰)",
        desc: "신규 자동화는 제안만 기록하며 실제 변경 전 다중 운영자 승인과 7대 안전장치를 강제합니다.",
      },
      "single-operator-prod": {
        tone: "sre",
        badge: "고영향 · 단일 운영자 승인",
        desc: "단일 지정 운영자가 승인 요건을 충족할 수 있으나 A4 비승인 차단, 승인자≠실행자 분리, 7대 안전장치는 그대로 유지됩니다.",
      },
      "strict-readonly": {
        tone: "neutral",
        badge: "엄격 조회 전용",
        desc: "모든 인프라 변경 실행이 차단되며 관측·분석·제안 기능만 동작합니다.",
      },
    };
    function syncRuntimeRiskChecklist() {
      if (!autonomySel || !riskBox) return;
      const val = autonomySel.value || "multi-operator-shadow";
      const initVal = autonomySel.getAttribute("data-initial-value") || "multi-operator-shadow";
      const changed = val !== initVal;
      riskBox.hidden = !changed && val === "multi-operator-shadow";
      const meta = AUTONOMY_RISK_META[val] || AUTONOMY_RISK_META["multi-operator-shadow"];
      if (riskBadge) {
        riskBadge.className = `cs-badge tone-${meta.tone}`;
        riskBadge.replaceChildren(el("span", "cs-dot"), document.createTextNode(meta.badge));
      }
      if (riskDesc) riskDesc.textContent = meta.desc;
      const diffBox = document.getElementById("slRuntimeAutonomyDiff");
      const diffBefore = document.getElementById("slRuntimeDiffBefore");
      const diffAfter = document.getElementById("slRuntimeDiffAfter");
      if (diffBox && diffBefore && diffAfter) {
        diffBox.hidden = !changed;
        diffBefore.textContent = initVal;
        diffAfter.textContent = val;
      }
    }
    autonomySel?.addEventListener("change", syncRuntimeRiskChecklist);
    syncRuntimeRiskChecklist();

    // W2-099: General settings display/account JSON safe copy
    document.getElementById("slGeneralCopyJsonBtn")?.addEventListener("click", () => {
      const payload = {
        panel: "settings-general",
        mode: isLiveMode() ? "live" : "sample",
        theme: document.documentElement.getAttribute("data-theme") === "dark" ? "dark" : "light",
        locale: document.getElementById("slLocaleSelect")?.value || "ko",
        reduced_motion: document.getElementById("slReducedMotionSwitch")?.getAttribute("aria-checked") === "true",
        collapse_chat_trace: document.getElementById("slCollapseTraceSwitch")?.getAttribute("aria-checked") === "true",
        show_token_usage: document.getElementById("slShowTokenSwitch")?.getAttribute("aria-checked") === "true",
        capture_model_trace: document.getElementById("slCaptureTraceSwitch")?.getAttribute("aria-checked") === "true",
        timezone: (document.getElementById("slTzInput")?.value || "Asia/Seoul").trim(),
        briefing_hour: Number(document.getElementById("slBriefingHour")?.value ?? 9),
        copied_at: new Date().toISOString(),
      };
      safeCopyJson(payload, "현재 표시 환경설정 JSON을 클립보드에 복사했습니다.");
    });

    // W2-100: Environment collector toolbar reset button
    document.getElementById("slCollectorToolbarResetBtn")?.addEventListener("click", () => {
      const resetBtn = document.getElementById("slCollectorResetBtn");
      if (resetBtn) {
        resetBtn.click();
        return;
      }
      const s = document.getElementById("slCollectorSearch");
      const f = document.getElementById("slCollectorFilter");
      if (s) { s.value = ""; s.dispatchEvent(new Event("input", { bubbles: true })); }
      if (f) { f.value = "all"; f.dispatchEvent(new Event("change", { bubbles: true })); }
      showToast("수집기 필터를 초기화했습니다.");
    });

    // W2-101: Provision summary JSON copy & Onboarding incomplete-only filter toggle
    document.getElementById("slProvCopyJsonBtn")?.addEventListener("click", () => {
      const selectedPath = document.querySelector("#slProvPathGrid [data-prov-path].is-selected")?.getAttribute("data-prov-path") || "hub";
      const rows = isLiveMode() ? (liveProvTabRows[provTab] || []) : (SAMPLE_PROV_TABS[provTab] || []);
      const payload = {
        panel: "settings-provision",
        mode: isLiveMode() ? "live" : "sample",
        section: provSection,
        deployment_path: selectedPath,
        run_id: document.getElementById("slProvRunId")?.textContent?.trim() || "-",
        progress: document.getElementById("slProvProgressSummary")?.textContent?.trim() || "미측정",
        active_tab: provTab,
        stages: rows.map((r) => ({ id: r.id, label: r.label, tone: r.tone, badge: r.badge })),
        copied_at: new Date().toISOString(),
      };
      safeCopyJson(payload, "배포 단계 요약 JSON을 클립보드에 복사했습니다.");
    });

    document.getElementById("slOnbIncompleteToggleBtn")?.addEventListener("click", (ev) => {
      onbIncompleteOnly = !onbIncompleteOnly;
      const btn = ev.currentTarget;
      btn.setAttribute("aria-pressed", String(onbIncompleteOnly));
      btn.classList.toggle("is-active", onbIncompleteOnly);
      renderOnboardingChecklist();
    });

    // W2-104: IAM 3-Tier group table CSV export & IAM search Esc clear
    document.getElementById("slIamAzureExportCsvBtn")?.addEventListener("click", () => {
      const table = document.getElementById("slIamAzureGroupsTable");
      if (!table) return;
      if (typeof window.fdaiExportTableCsv === "function") {
        window.fdaiExportTableCsv(table, "fdai-iam-azure-groups.csv");
        showToast("Azure 권한 그룹 비교 표를 CSV로 내보냈습니다.");
        return;
      }
      const headerCells = Array.from(table.querySelectorAll("thead th")).map((th) => th.textContent?.trim() || "");
      const bodyRows = Array.from(table.querySelectorAll("tbody tr")).map((tr) =>
        Array.from(tr.children).map((td) => td.textContent?.trim() || "")
      );
      downloadCsvFile("fdai-iam-azure-groups.csv", headerCells, bodyRows);
      showToast("Azure 권한 그룹 비교 표를 CSV로 내보냈습니다.");
    });

    const iamSearchEl = document.getElementById("slIamUserSearch");
    iamSearchEl?.addEventListener("keydown", (ev) => {
      if (ev.key === "Escape" && iamSearchEl.value) {
        ev.preventDefault();
        ev.stopPropagation();
        iamSearchEl.value = "";
        iamSearchEl.dispatchEvent(new Event("input", { bubbles: true }));
      }
    });

    // W2-105: Delivery history JSON safe copy
    document.getElementById("slDelivCopyJsonBtn")?.addEventListener("click", () => {
      const allRows = isLiveMode() ? (liveDelivRows || []) : SAMPLE_DELIV_ROWS;
      const filtered = delivChannelFilter === "all"
        ? allRows
        : delivChannelFilter === "DLQ"
          ? allRows.filter((r) => r.tone === "sec" || r.tone === "sre" || Boolean(r.isDlq))
          : allRows.filter((r) => String(r.ch || "").toLowerCase() === delivChannelFilter.toLowerCase());
      const payload = {
        panel: "settings-integrations-delivery",
        mode: isLiveMode() ? "live" : "sample",
        filter: delivChannelFilter,
        total_count: allRows.length,
        filtered_count: filtered.length,
        items: filtered,
        copied_at: new Date().toISOString(),
      };
      safeCopyJson(payload, `알림 전송 이력 ${filtered.length}건 JSON을 클립보드에 복사했습니다.`);
    });

    // W2-106: Diagnostics 6-service report JSON safe copy
    document.getElementById("slDiagCopyReportJsonBtn")?.addEventListener("click", () => {
      const rows = Array.from(document.querySelectorAll("#slDiagServiceTbody tr")).map((tr) => {
        const cells = Array.from(tr.children).map((td) => td.textContent?.trim() || "");
        return {
          service_id: tr.getAttribute("data-diag-service") || "",
          name: cells[0] || "",
          port: cells[1] || "",
          http_status: cells[2] || "",
          p95_latency: cells[3] || "",
          memory_rss: cells[4] || "",
          uptime: cells[5] || "",
          status: cells[6] || "",
        };
      });
      const payload = {
        panel: "settings-diagnostics",
        mode: isLiveMode() ? "live" : "sample",
        healthy_summary: document.getElementById("slDiagHealthyCount")?.textContent?.trim() || "미측정",
        checked_at: document.getElementById("slDiagTimestamp")?.textContent?.trim() || "미측정",
        services: rows,
        redacted: true,
        secrets_included: false,
        copied_at: new Date().toISOString(),
      };
      safeCopyJson(payload, `6대 서비스 진단 리포트 JSON(${rows.length}건)을 클립보드에 복사했습니다.`);
    });

    // W3-101: Collector search safe highlight + collector field column picker
    const colSearchEl = document.getElementById("slCollectorSearch");
    function applyCollectorHighlight() {
      const q = (colSearchEl?.value || "").trim();
      document.querySelectorAll("#slCollectorList [data-collector-row]").forEach((row) => {
        row.querySelectorAll("strong, .wb-item-sub").forEach((n) => safeHighlightNode(n, q));
      });
    }
    colSearchEl?.addEventListener("input", applyCollectorHighlight);
    document.getElementById("slCollectorToolbarResetBtn")?.addEventListener("click", () => {
      window.setTimeout(applyCollectorHighlight, 20);
    });
    const colPickerBtn = document.getElementById("slCollectorColPickerBtn");
    const colPickerMenu = document.getElementById("slCollectorColPickerMenu");
    if (colPickerBtn && colPickerMenu) {
      const fields = [
        { key: "sub", label: "세부 설명", selector: ".wb-item-sub" },
        { key: "status", label: "상태 배지", selector: ".cs-status-inline" },
        { key: "reason", label: "차단 사유", selector: ".cs-disclosure" },
      ];
      const hiddenFields = new Set();
      const frag = document.createDocumentFragment();
      fields.forEach((f) => {
        const lbl = document.createElement("label");
        lbl.className = "sl-col-picker-item";
        const cb = document.createElement("input");
        cb.type = "checkbox";
        cb.checked = true;
        cb.addEventListener("change", () => {
          if (cb.checked) hiddenFields.delete(f.key);
          else hiddenFields.add(f.key);
          document.querySelectorAll(`#slCollectorList [data-collector-row] ${f.selector}`).forEach((node) => {
            node.hidden = hiddenFields.has(f.key);
          });
        });
        lbl.appendChild(cb);
        lbl.appendChild(el("span", "", f.label));
        frag.appendChild(lbl);
      });
      colPickerMenu.replaceChildren(frag);
      colPickerBtn.addEventListener("click", (ev) => {
        ev.stopPropagation();
        const nextHidden = !colPickerMenu.hidden;
        colPickerMenu.hidden = nextHidden;
        colPickerBtn.setAttribute("aria-expanded", String(!nextHidden));
      });
      document.addEventListener("click", (ev) => {
        if (!colPickerMenu.hidden && !colPickerMenu.contains(ev.target) && ev.target !== colPickerBtn) {
          colPickerMenu.hidden = true;
          colPickerBtn.setAttribute("aria-expanded", "false");
        }
      });
    }

    // W3-102: Onboarding checklist Markdown summary copy
    document.getElementById("slOnbCopyMdBtn")?.addEventListener("click", () => {
      const items = isLiveMode() ? (liveOnbItems || []) : SAMPLE_ONBOARDING_ITEMS;
      const doneCnt = items.filter((it) => it.done).length;
      const pct = items.length ? Math.round((doneCnt / items.length) * 100) : 0;
      const lines = [
        `# FDAI 초기 설정 체크리스트 (${doneCnt} / ${items.length} 완료 · ${pct}%)`,
        "",
        ...items.map((it) => `- [${it.done ? "x" : " "}] **${it.title}**${it.detail ? ` - ${it.detail}` : ""}`),
      ];
      safeCopyText(lines.join("\n"), "초기 설정 체크리스트 마크다운 요약을 복사했습니다.");
    });

    // W3-103: T1 latency table column picker
    attachTableColumnPicker("slT1ColPickerBtn", "slT1ColPickerMenu", "slT1LatencyTable");

    // W3-104: Runtime policy Markdown summary copy + fdaiPushActivity log
    document.getElementById("slRuntimeCopyMdBtn")?.addEventListener("click", () => {
      const profile = document.getElementById("slAutonomyProfile")?.value || "multi-operator-shadow";
      const expiry = document.getElementById("slApprovalExpiry")?.value || "15";
      const turnBudget = document.getElementById("slTurnBudget")?.value || "60";
      const batchConc = document.getElementById("slBatchConcurrency")?.value || "2";
      const rev = document.getElementById("slRuntimeRevBadge")?.textContent?.trim() || "rev";
      const md = [
        `# FDAI 운영 정책 요약 (${rev})`,
        "",
        `- 자율성 프로필: \`${profile}\``,
        `- 승인 요청 만료 시간: ${expiry}분`,
        `- 조사 턴 최대 예산: ${turnBudget}초`,
        `- 배치 동시 실행 상한: ${batchConc}`,
        "- 고정 보호: Shadow 시작 · 7대 안전장치 · 승인자≠실행자 · 침묵 자동 거부",
      ].join("\n");
      safeCopyText(md, "운영 정책 마크다운 요약을 복사했습니다.");
      pushSettingsActivity("운영 정책 요약 복사", `프로필 ${profile} · 만료 ${expiry}분`);
    });
    autonomySel?.addEventListener("change", () => {
      pushSettingsActivity("자율성 프로필 선택 변경", `선택값: ${autonomySel.value}`);
    });

    // W3-105: IAM 3-Tier permission group search safe highlight + column picker
    const iamGroupSearchEl = document.getElementById("slIamGroupSearch");
    iamGroupSearchEl?.addEventListener("input", () => {
      const q = (iamGroupSearchEl.value || "").trim();
      const qLow = q.toLowerCase();
      document.querySelectorAll("#slIamAzureGroupsTbody tr").forEach((tr) => {
        const text = (tr.textContent || "").toLowerCase();
        tr.hidden = Boolean(qLow) && !text.includes(qLow);
        tr.querySelectorAll("td").forEach((td) => safeHighlightNode(td, q));
      });
    });
    iamGroupSearchEl?.addEventListener("keydown", (ev) => {
      if (ev.key === "Escape" && iamGroupSearchEl.value) {
        ev.preventDefault();
        ev.stopPropagation();
        iamGroupSearchEl.value = "";
        iamGroupSearchEl.dispatchEvent(new Event("input", { bubbles: true }));
      }
    });
    attachTableColumnPicker("slIamGroupColPickerBtn", "slIamGroupColPickerMenu", "slIamAzureGroupsTable");

    // W3-106: Delivery history search safe highlight + Saved Views (fdaiSavedViews)
    const delivSearchEl = document.getElementById("slDelivSearchInput");
    delivSearchEl?.addEventListener("input", () => {
      delivSearchQuery = delivSearchEl.value || "";
      renderDeliveryTab();
    });
    delivSearchEl?.addEventListener("keydown", (ev) => {
      if (ev.key === "Escape" && delivSearchEl.value) {
        ev.preventDefault();
        ev.stopPropagation();
        delivSearchEl.value = "";
        delivSearchQuery = "";
        renderDeliveryTab();
      }
    });
    document.getElementById("slDelivSaveViewBtn")?.addEventListener("click", () => {
      const viewSpec = {
        domain: "settings-integrations",
        tab: "delivery",
        channel: delivChannelFilter,
        q: delivSearchQuery.trim(),
        saved_at: new Date().toISOString(),
      };
      if (window.fdaiSavedViews && typeof window.fdaiSavedViews.save === "function") {
        try {
          window.fdaiSavedViews.save("settings-delivery", `전송 이력 (${delivChannelFilter})`, viewSpec);
          showToast(`현재 알림 전송 이력 보기(${delivChannelFilter})를 저장했습니다.`);
          pushSettingsActivity("알림 전송 이력 보기 저장", `채널=${delivChannelFilter}, 검색=${viewSpec.q || "없음"}`);
          return;
        } catch (_e) {
          window.__fdaiReportDiag?.("settings", _e);
        }
      }
      try {
        localStorage.setItem("fdai-settings-delivery-saved-view", JSON.stringify(viewSpec));
        showToast(`현재 알림 전송 이력 보기(${delivChannelFilter})를 브라우저에 저장했습니다.`);
        pushSettingsActivity("알림 전송 이력 보기 저장", `채널=${delivChannelFilter}`);
      } catch (_e) {
        window.__fdaiReportDiag?.("settings", _e);
        showToast("보기 저장에 실패했습니다.");
      }
    });

    // W4-099: Font scale (100%/110%/120%, fdaiFontScale) & Auto-refresh interval (15s/30s/60s/pause, fdaiRefreshControl)
    const fontScaleBtns = Array.from(document.querySelectorAll("[data-sl-font-scale]"));
    function applyFontScale(pct) {
      const val = ["100", "110", "120"].includes(String(pct)) ? String(pct) : "100";
      fontScaleBtns.forEach((b) => b.classList.toggle("is-active", b.getAttribute("data-sl-font-scale") === val));
      if (window.fdaiFontScale && typeof window.fdaiFontScale.set === "function") {
        window.fdaiFontScale.set(Number(val));
      } else {
        document.documentElement.setAttribute("data-font-scale", val);
        document.documentElement.style.fontSize = val === "100" ? "" : `${val}%`;
        try { localStorage.setItem("fdai-font-scale", val); } catch (_e) { window.__fdaiReportDiag?.("settings", _e); }
      }
    }
    fontScaleBtns.forEach((btn) => {
      btn.addEventListener("click", () => {
        const val = btn.getAttribute("data-sl-font-scale") || "100";
        applyFontScale(val);
        const msg = `폰트 스케일이 ${val}%로 즉시 적용되었습니다.`;
        const hint = document.getElementById("slBrowserSavedHint");
        if (hint) { hint.textContent = msg; hint.hidden = false; }
        window.fdaiAnnounce?.(msg);
        showToast(msg);
      });
    });

    const refreshBtns = Array.from(document.querySelectorAll("[data-sl-refresh-sec]"));
    function applyRefreshSec(secRaw) {
      const sec = Number(secRaw);
      const val = [0, 15, 30, 60].includes(sec) ? sec : 30;
      refreshBtns.forEach((b) => b.classList.toggle("is-active", Number(b.getAttribute("data-sl-refresh-sec")) === val));
      if (window.fdaiRefreshControl) {
        if (val === 0 && typeof window.fdaiRefreshControl.pause === "function") {
          window.fdaiRefreshControl.pause();
        } else if (typeof window.fdaiRefreshControl.setIntervalSec === "function") {
          window.fdaiRefreshControl.setIntervalSec(val);
        } else if (typeof window.fdaiRefreshControl.set === "function") {
          window.fdaiRefreshControl.set(val);
        }
      } else {
        document.documentElement.setAttribute("data-refresh-sec", String(val));
        try { localStorage.setItem("fdai-refresh-sec", String(val)); } catch (_e) { window.__fdaiReportDiag?.("settings", _e); }
      }
    }
    refreshBtns.forEach((btn) => {
      btn.addEventListener("click", () => {
        const sec = Number(btn.getAttribute("data-sl-refresh-sec") || 30);
        applyRefreshSec(sec);
        showToast(sec === 0 ? "자동 새로고침을 일시정지했습니다." : `자동 새로고침 주기를 ${sec}초로 설정했습니다.`);
      });
    });

    // W4-100: Collector status list JSONL export
    document.getElementById("slCollectorExportJsonlBtn")?.addEventListener("click", () => {
      const items = Array.from(document.querySelectorAll("#slCollectorList [data-collector-row]"))
        .filter((r) => !r.hidden)
        .map((row) => ({
          id: row.getAttribute("data-sl-item-id") || "",
          status: row.getAttribute("data-collector-status") || "",
          name: row.querySelector("strong")?.textContent?.trim() || "",
          summary: row.querySelector(".wb-item-sub")?.textContent?.trim() || "",
          block_reason: row.querySelector(".disc-body")?.textContent?.replace(/\s+/g, " ").trim() || "",
        }));
      safeExportJsonl("fdai-collectors.jsonl", items, `수집기 상태 ${items.length}건을 JSONL로 내보냈습니다.`);
    });

    // W4-101: Provision / Onboarding checklist JSONL export
    document.getElementById("slProvExportJsonlBtn")?.addEventListener("click", () => {
      const stageRows = (isLiveMode() ? (liveProvTabRows[provTab] || []) : (SAMPLE_PROV_TABS[provTab] || []))
        .map((r) => ({ kind: `provision:${provTab}`, id: r.id, label: r.label, tone: r.tone, badge: r.badge, detail: r.detail || "" }));
      const onbRows = (isLiveMode() ? (liveOnbItems || []) : SAMPLE_ONBOARDING_ITEMS)
        .map((it) => ({ kind: "onboarding", id: it.id, done: Boolean(it.done), title: it.title, detail: it.detail || "" }));
      const items = [...stageRows, ...onbRows];
      safeExportJsonl("fdai-provision-onboarding.jsonl", items, `배포·초기설정 항목 ${items.length}건을 JSONL로 내보냈습니다.`);
    });

    // W4-104: IAM 3-Tier permission group list JSONL export
    document.getElementById("slIamAzureExportJsonlBtn")?.addEventListener("click", () => {
      const items = Array.from(document.querySelectorAll("#slIamAzureGroupsTbody tr"))
        .filter((tr) => !tr.hidden)
        .map((tr) => {
          const cells = Array.from(tr.children).map((td) => td.textContent?.trim() || "");
          return {
            permission_group: cells[0] || "",
            allowed_operations: cells[1] || "",
            assigned_agents: cells[2] || "",
            default_scope: cells[3] || "",
          };
        });
      safeExportJsonl("fdai-iam-azure-groups.jsonl", items, `Azure 권한 그룹 ${items.length}건을 JSONL로 내보냈습니다.`);
    });

    // W4-105: Delivery history JSONL export
    document.getElementById("slDelivExportJsonlBtn")?.addEventListener("click", () => {
      const allRows = isLiveMode() ? (liveDelivRows || []) : SAMPLE_DELIV_ROWS;
      const chFiltered = delivChannelFilter === "all"
        ? allRows
        : delivChannelFilter === "DLQ"
          ? allRows.filter((r) => r.tone === "sec" || r.tone === "sre" || Boolean(r.isDlq))
          : allRows.filter((r) => String(r.ch || "").toLowerCase() === delivChannelFilter.toLowerCase());
      const qLow = delivSearchQuery.trim().toLowerCase();
      const items = qLow
        ? chFiltered.filter((r) => `${r.id || ""} ${r.ch || ""} ${r.ref || ""} ${r.status || ""}`.toLowerCase().includes(qLow))
        : chFiltered;
      safeExportJsonl(`fdai-delivery-history-${delivChannelFilter.toLowerCase()}.jsonl`, items, `알림 전송 이력 ${items.length}건을 JSONL로 내보냈습니다.`);
    });

    // W4-106: Diagnostics & Memory JSONL export
    document.getElementById("slDiagExportJsonlBtn")?.addEventListener("click", () => {
      const items = Array.from(document.querySelectorAll("#slDiagServiceTbody tr")).map((tr) => {
        const cells = Array.from(tr.children).map((td) => td.textContent?.trim() || "");
        return {
          service_id: tr.getAttribute("data-diag-service") || "",
          name: cells[0] || "",
          port: cells[1] || "",
          http_status: cells[2] || "",
          p95_latency: cells[3] || "",
          memory_rss: cells[4] || "",
          uptime: cells[5] || "",
          status: cells[6] || "",
        };
      });
      safeExportJsonl("fdai-diagnostics-services.jsonl", items, `서비스 진단 ${items.length}건을 JSONL로 내보냈습니다.`);
    });

    document.getElementById("slMemoryExportJsonlBtn")?.addEventListener("click", () => {
      const memRows = Array.from(document.querySelectorAll("#slMemoryList [data-mem-row], #slMemoryList [data-mem-ref-row]"))
        .filter((row) => !row.hidden);
      const items = memRows.map((row) => ({
        id: row.getAttribute("data-mem-id") || row.getAttribute("data-sl-item-id") || "",
        scope: row.getAttribute("data-mem-scope") || "",
        days_remaining: row.getAttribute("data-mem-days") || "",
        title: row.querySelector("strong")?.textContent?.trim() || "",
        summary: row.querySelector(".wb-item-sub")?.textContent?.trim() || "",
      }));
      safeExportJsonl("fdai-operational-memory.jsonl", items, `운영 메모 ${items.length}건을 JSONL로 내보냈습니다.`);
    });

    // W5-099: Workspace profile backup (.json) & import (fdaiWorkspaceProfile + fallback)
    document.getElementById("slGeneralExportProfileBtn")?.addEventListener("click", () => {
      if (window.fdaiWorkspaceProfile && typeof window.fdaiWorkspaceProfile.exportProfile === "function") {
        try {
          window.fdaiWorkspaceProfile.exportProfile();
          showToast("워크스페이스 환경설정 프로파일(.json)을 백업했습니다.");
          return;
        } catch (_e) {
          window.__fdaiReportDiag?.("settings", _e);
        }
      }
      const profile = {
        schema: "fdai.workspace.profile.v1",
        exported_at: new Date().toISOString(),
        theme: document.documentElement.getAttribute("data-theme") === "dark" ? "dark" : "light",
        density: (document.getElementById("fdaiShellRoot") || document.querySelector(".console-app"))?.getAttribute("data-density") || "comfortable",
        font_scale: document.documentElement.getAttribute("data-font-scale") || "100",
        refresh_sec: Number(document.documentElement.getAttribute("data-refresh-sec") || 30),
        locale: document.getElementById("slLocaleSelect")?.value || "ko",
      };
      const blob = new Blob([JSON.stringify(profile, null, 2)], { type: "application/json;charset=utf-8;" });
      const url = URL.createObjectURL(blob);
      const a = document.createElement("a");
      a.href = url;
      a.download = "fdai-workspace-profile.json";
      a.style.display = "none";
      document.body.appendChild(a);
      a.click();
      window.setTimeout(() => { URL.revokeObjectURL(url); a.remove(); }, 1000);
      showToast("워크스페이스 환경설정 프로파일(.json)을 백업했습니다.");
    });

    const importFileEl = document.getElementById("slGeneralImportProfileFile");
    document.getElementById("slGeneralImportProfileBtn")?.addEventListener("click", () => {
      if (window.fdaiWorkspaceProfile && typeof window.fdaiWorkspaceProfile.promptImport === "function") {
        try {
          window.fdaiWorkspaceProfile.promptImport();
          return;
        } catch (_e) {
          window.__fdaiReportDiag?.("settings", _e);
        }
      }
      importFileEl?.click();
    });
    importFileEl?.addEventListener("change", async () => {
      const file = importFileEl.files?.[0];
      if (!file) return;
      try {
        const text = await file.text();
        const parsed = JSON.parse(text);
        if (!parsed || typeof parsed !== "object") throw new Error("invalid_profile");
        if (parsed.font_scale) applyFontScale(parsed.font_scale);
        if (parsed.refresh_sec != null) applyRefreshSec(parsed.refresh_sec);
        if (parsed.theme === "dark" || parsed.theme === "light" || parsed.theme === "system") {
          document.querySelector(`[data-sl-theme="${parsed.theme}"]`)?.click();
        }
        if (parsed.density === "compact" || parsed.density === "comfortable") {
          document.querySelector(`[data-sl-density="${parsed.density}"]`)?.click();
        }
        showToast("워크스페이스 환경설정 프로파일을 가져와 적용했습니다.");
      } catch (_e) {
        window.__fdaiReportDiag?.("settings", _e);
        showToast("유효한 환경설정 JSON 파일이 아닙니다.");
      } finally {
        importFileEl.value = "";
      }
    });

    // W5-100: Environment collector stats fdaiFormatNumber & scratchpad snapshot
    document.getElementById("slEnvScratchpadBtn")?.addEventListener("click", () => {
      const venue = document.getElementById("slEnvVenue")?.textContent?.trim() || "미측정";
      const rows = Array.from(document.querySelectorAll("#slCollectorList [data-collector-row]"));
      const liveCnt = rows.filter((r) => r.getAttribute("data-collector-status") === "live").length;
      const body = [
        `- 실행 환경: ${venue}`,
        `- 수집기 현황: 정상 ${fmtNumber(liveCnt)} / 전체 ${fmtNumber(rows.length)}건`,
        `- 마지막 점검: ${document.getElementById("slEnvCheckedAt")?.textContent?.trim() || "미측정"}`,
      ].join("\n");
      appendScratchpadSnapshot("실행 환경 · 수집기 스냅샷", body);
    });

    // W5-101: Provision print support
    document.getElementById("slProvPrintBtn")?.addEventListener("click", () => {
      printCurrentView("FDAI 배포 · 초기 설정 현황");
    });

    // W5-103: Runtime policy scratchpad snapshot
    document.getElementById("slRuntimeScratchpadBtn")?.addEventListener("click", () => {
      const profile = document.getElementById("slAutonomyProfile")?.value || "multi-operator-shadow";
      const expiry = document.getElementById("slApprovalExpiry")?.value || "15";
      const turnBudget = document.getElementById("slTurnBudget")?.value || "60";
      const batchConc = document.getElementById("slBatchConcurrency")?.value || "2";
      const body = [
        `- 자율성 프로필: ${profile}`,
        `- 승인 만료: ${fmtNumber(expiry)}분`,
        `- 턴 예산: ${fmtNumber(turnBudget)}초 · 배치 동시성: ${fmtNumber(batchConc)}`,
      ].join("\n");
      appendScratchpadSnapshot("운영 정책 스냅샷", body);
    });

    // W5-104: IAM summary print support
    document.getElementById("slIamPrintBtn")?.addEventListener("click", () => {
      printCurrentView("FDAI 사용자 · 권한 요약");
    });

    // W5-105: Delivery history scratchpad snapshot
    document.getElementById("slDelivScratchpadBtn")?.addEventListener("click", () => {
      const allRows = isLiveMode() ? (liveDelivRows || []) : SAMPLE_DELIV_ROWS;
      const okCnt = allRows.filter((r) => r.tone === "live").length;
      const pct = allRows.length ? Math.round((okCnt / allRows.length) * 1000) / 10 : 0;
      const body = [
        `- 필터: ${delivChannelFilter}`,
        `- 전송 건수: ${fmtNumber(allRows.length)}건 (성공률 ${allRows.length ? fmtPercent(pct) : "미측정"})`,
        `- 재시도/DLQ: ${document.getElementById("slDelivRetryDlqBadge")?.textContent?.trim() || "미측정"}`,
      ].join("\n");
      appendScratchpadSnapshot("알림 전송 이력 스냅샷", body);
    });

    // W5-106: Diagnostics & Memory scratchpad snapshot + memory size fdaiFormatBytes
    function updateMemorySizeBadge() {
      const badge = document.getElementById("slMemorySizeBadge");
      if (!badge) return;
      const rows = Array.from(document.querySelectorAll("#slMemoryList [data-mem-row], #slMemoryList [data-mem-ref-row]"));
      const totalBytes = rows.reduce((acc, row) => acc + new TextEncoder().encode(row.textContent || "").length, 0);
      badge.textContent = `크기: ${fmtBytes(totalBytes)} (${fmtNumber(rows.length)}건)`;
    }
    updateMemorySizeBadge();

    document.getElementById("slDiagScratchpadBtn")?.addEventListener("click", () => {
      const healthy = document.getElementById("slDiagHealthyCount")?.textContent?.trim() || "미측정";
      const checkedAt = document.getElementById("slDiagTimestamp")?.textContent?.trim() || "미측정";
      const rows = Array.from(document.querySelectorAll("#slDiagServiceTbody tr"));
      const bytes = new TextEncoder().encode(rows.map((r) => r.textContent || "").join("\n")).length;
      const body = [
        `- 핵심 서비스: ${healthy}`,
        `- 최근 진단: ${checkedAt}`,
        `- 진단 스냅샷 크기: ${fmtBytes(bytes)}`,
      ].join("\n");
      appendScratchpadSnapshot("시스템 상태 진단 리포트", body);
    });

    document.getElementById("slMemoryScratchpadBtn")?.addEventListener("click", () => {
      updateMemorySizeBadge();
      const rows = Array.from(document.querySelectorAll("#slMemoryList [data-mem-row], #slMemoryList [data-mem-ref-row]"))
        .filter((r) => !r.hidden);
      const totalBytes = rows.reduce((acc, r) => acc + new TextEncoder().encode(r.textContent || "").length, 0);
      const body = [
        `- 표시 메모: ${fmtNumber(rows.length)}건 (${fmtBytes(totalBytes)})`,
        ...rows.slice(0, 5).map((r) => `- ${r.querySelector("strong")?.textContent?.trim() || "메모"}`),
      ].join("\n");
      appendScratchpadSnapshot("저장된 운영 메모 스냅샷", body);
    });

    // W6-098..106: High contrast mode (fdaiContrast) & Display timezone (fdaiTimezone + fdai:timezone-change)
    const contrastBtns = Array.from(document.querySelectorAll("[data-sl-contrast]"));
    function applyContrastMode(modeRaw) {
      const mode = modeRaw === "high" ? "high" : "standard";
      contrastBtns.forEach((b) => b.classList.toggle("is-active", b.getAttribute("data-sl-contrast") === mode));
      if (window.fdaiContrast && typeof window.fdaiContrast.set === "function") {
        window.fdaiContrast.set(mode);
      } else {
        if (mode === "high") document.documentElement.setAttribute("data-contrast", "high");
        else document.documentElement.removeAttribute("data-contrast");
        try { localStorage.setItem("fdai-contrast", mode); } catch (_e) { window.__fdaiReportDiag?.("settings", _e); }
      }
    }
    contrastBtns.forEach((btn) => {
      btn.addEventListener("click", () => {
        const mode = btn.getAttribute("data-sl-contrast") || "standard";
        applyContrastMode(mode);
        const msg = mode === "high" ? "고대비 모드가 즉시 적용되었습니다." : "표준 대비 모드로 전환되었습니다.";
        const hint = document.getElementById("slBrowserSavedHint");
        if (hint) { hint.textContent = msg; hint.hidden = false; }
        window.fdaiAnnounce?.(msg);
        showToast(msg);
      });
    });

    const tzBtns = Array.from(document.querySelectorAll("[data-sl-tz-mode]"));
    function syncTzButtons(tzRaw) {
      const tz = tzRaw === "UTC" ? "UTC" : "Asia/Seoul";
      tzBtns.forEach((b) => b.classList.toggle("is-active", b.getAttribute("data-sl-tz-mode") === tz));
    }
    tzBtns.forEach((btn) => {
      btn.addEventListener("click", () => {
        const tz = btn.getAttribute("data-sl-tz-mode") === "UTC" ? "UTC" : "Asia/Seoul";
        syncTzButtons(tz);
        document.documentElement.setAttribute("data-display-tz", tz);
        if (window.fdaiTimezone && typeof window.fdaiTimezone.set === "function") {
          window.fdaiTimezone.set(tz);
        } else {
          try { localStorage.setItem("fdai-display-tz", tz); } catch (_e) { window.__fdaiReportDiag?.("settings", _e); }
          window.dispatchEvent(new CustomEvent("fdai:timezone-change", { detail: { timezone: tz } }));
        }
        const tzLabel = tz === "UTC" ? "UTC" : "KST (Asia/Seoul)";
        const msg = `표시 시간대가 ${tzLabel} 기준으로 즉시 적용되었습니다.`;
        const hint = document.getElementById("slBrowserSavedHint");
        if (hint) { hint.textContent = msg; hint.hidden = false; }
        const envTzLegend = document.getElementById("slEnvTzLegend");
        if (envTzLegend) envTzLegend.textContent = tz === "UTC" ? "· 표시 기준 시각: UTC (협정 세계시)" : "· 표시 기준 시각: KST (한국 표준시)";
        window.fdaiAnnounce?.(msg);
        showToast(msg);
      });
    });

    window.addEventListener("fdai:timezone-change", (ev) => {
      const nextTz = ev?.detail?.timezone
        || (window.fdaiTimezone && typeof window.fdaiTimezone.get === "function" ? window.fdaiTimezone.get() : "")
        || document.documentElement.getAttribute("data-display-tz")
        || "Asia/Seoul";
      document.documentElement.setAttribute("data-display-tz", nextTz);
      syncTzButtons(nextTz);
      const envTzLegend = document.getElementById("slEnvTzLegend");
      if (envTzLegend) envTzLegend.textContent = nextTz === "UTC" ? "· 표시 기준 시각: UTC (협정 세계시)" : "· 표시 기준 시각: KST (한국 표준시)";
      renderProvisionTab();
      renderDeliveryTab();
    });

    // W8-116: Provision run ID & model deployment ID one-click copy chips (DOM API / textContent only)
    document.querySelectorAll(".fdai-copy-chip[data-copy-target], .fdai-copy-chip[data-copy-value]").forEach((chip) => {
      chip.addEventListener("click", () => {
        const targetId = chip.getAttribute("data-copy-target");
        const rawVal = targetId
          ? (document.getElementById(targetId)?.textContent || "").trim()
          : (chip.getAttribute("data-copy-value") || "").trim();
        if (!rawVal || rawVal === "-" || rawVal === "미측정") {
          const emptyMsg = "복사할 식별자가 아직 수집되지 않았습니다.";
          window.fdaiAnnounce?.(emptyMsg);
          showToast(emptyMsg);
          return;
        }
        const origLabel = chip.textContent;
        const done = () => {
          chip.textContent = "복사됨";
          const okMsg = `식별자 ${rawVal}을(를) 클립보드에 복사했습니다.`;
          window.fdaiAnnounce?.(okMsg);
          showToast(okMsg);
          window.setTimeout(() => { chip.textContent = origLabel; }, 1400);
        };
        if (navigator.clipboard && typeof navigator.clipboard.writeText === "function") {
          navigator.clipboard.writeText(rawVal).then(done).catch(done);
        } else {
          done();
        }
      });
    });

    // W7-099: Browser storage doctor (fdaiStorageDoctor) summary + temp cache cleanup
    function renderStorageDoctorSummary() {
      const elSum = document.getElementById("slStorageDoctorSummary");
      if (!elSum) return;
      if (window.fdaiStorageDoctor && typeof window.fdaiStorageDoctor.inspect === "function") {
        try {
          const info = window.fdaiStorageDoctor.inspect();
          if (info && typeof info === "object") {
            elSum.textContent = `로컬 스토리지 ${fmtNumber(info.localKeys ?? 0)}개 키 (${fmtBytes(info.localBytes ?? 0)}) · 세션 ${fmtNumber(info.sessionKeys ?? 0)}개 키`;
            return;
          }
        } catch (_e) {
          window.__fdaiReportDiag?.("settings", _e);
        }
      }
      try {
        let localBytes = 0;
        for (let i = 0; i < localStorage.length; i++) {
          const k = localStorage.key(i) || "";
          const v = localStorage.getItem(k) || "";
          localBytes += new TextEncoder().encode(k + v).length;
        }
        elSum.textContent = `로컬 스토리지 ${fmtNumber(localStorage.length)}개 키 (${fmtBytes(localBytes)}) · 세션 ${fmtNumber(sessionStorage.length)}개 키`;
      } catch (_e) {
        window.__fdaiReportDiag?.("settings", _e);
        elSum.textContent = "브라우저 스토리지 상태를 읽을 수 없습니다.";
      }
    }
    renderStorageDoctorSummary();
    document.getElementById("slStorageDoctorScanBtn")?.addEventListener("click", () => {
      renderStorageDoctorSummary();
      showToast("브라우저 스토리지 진단을 완료했습니다.");
    });
    document.getElementById("slStorageDoctorCleanBtn")?.addEventListener("click", () => {
      let removed = 0;
      if (window.fdaiStorageDoctor && typeof window.fdaiStorageDoctor.cleanTemp === "function") {
        try {
          const res = window.fdaiStorageDoctor.cleanTemp();
          removed = typeof res === "number" ? res : Number(res?.removed || 0);
        } catch (_e) {
          window.__fdaiReportDiag?.("settings", _e);
        }
      } else {
        try {
          const toRemove = [];
          for (let i = 0; i < localStorage.length; i++) {
            const k = localStorage.key(i) || "";
            if (/^(fdai-tmp-|fdai-cache-|fdai_cache_)/i.test(k)) toRemove.push(k);
          }
          toRemove.forEach((k) => { localStorage.removeItem(k); removed += 1; });
        } catch (_e) {
          window.__fdaiReportDiag?.("settings", _e);
        }
      }
      renderStorageDoctorSummary();
      showToast(`임시 캐시 ${fmtNumber(removed)}건을 정리했습니다.`);
    });

    // W7-100: Environment unmeasured collector recovery checklist
    document.getElementById("slEnvAddChecklistBtn")?.addEventListener("click", () => {
      const unmeasured = Array.from(document.querySelectorAll('#slCollectorList [data-collector-row][data-collector-status="unmeasured"]'))
        .map((row) => ({
          title: `[수집기 복구] ${row.querySelector("strong")?.textContent?.trim() || "미수집 수집기"}`,
          detail: row.querySelector(".disc-body")?.textContent?.replace(/\s+/g, " ").trim() || "",
        }));
      const items = unmeasured.length ? unmeasured : [{ title: "[수집기 점검] 전체 수집기 상태 재확인" }];
      const cnt = addRunbookChecklistItems("settings-environment", items);
      showToast(`운영 체크리스트에 수집기 복구 항목 ${fmtNumber(cnt)}건을 추가했습니다.`);
    });

    // W7-101: Provision batch send incomplete onboarding items to runbook checklist
    document.getElementById("slOnbSendChecklistBtn")?.addEventListener("click", () => {
      const items = (isLiveMode() ? (liveOnbItems || []) : SAMPLE_ONBOARDING_ITEMS)
        .filter((it) => !it.done)
        .map((it) => ({ title: `[초기 설정] ${it.title}`, detail: it.detail || "" }));
      if (!items.length) {
        showToast("전송할 미완료 초기 설정 항목이 없습니다.");
        return;
      }
      const cnt = addRunbookChecklistItems("settings-provision", items);
      showToast(`미완료 초기 설정 ${fmtNumber(cnt)}건을 운영 체크리스트로 일괄 전송했습니다.`);
    });

    // W7-103: Runtime safety policy review checklist
    document.getElementById("slRuntimeAddChecklistBtn")?.addEventListener("click", () => {
      const profile = document.getElementById("slAutonomyProfile")?.value || "multi-operator-shadow";
      const expiry = document.getElementById("slApprovalExpiry")?.value || "15";
      const cnt = addRunbookChecklistItems("settings-runtime", [
        { title: `[운영 정책 검토] 자율성 프로필(${profile}) 및 승인 만료(${expiry}분) 안전 경계 검증` },
      ]);
      showToast(`운영 체크리스트에 안전 정책 검토 항목 ${fmtNumber(cnt)}건을 추가했습니다.`);
    });

    // W7-104: IAM missing RBAC permission request checklist
    document.getElementById("slIamAddChecklistBtn")?.addEventListener("click", () => {
      const pending = Array.from(document.querySelectorAll("#slIamInboxList [data-iam-req-badge]"))
        .map((b) => b.closest(".sl-flat-item")?.querySelector("strong")?.textContent?.trim())
        .filter(Boolean)
        .map((name) => ({ title: `[IAM 검토] ${name}` }));
      const items = pending.length ? pending : [{ title: "[IAM 점검] 누락 RBAC 권한 요청 및 3-Tier 권한 그룹 검토" }];
      const cnt = addRunbookChecklistItems("settings-iam", items);
      showToast(`운영 체크리스트에 RBAC 점검 항목 ${fmtNumber(cnt)}건을 추가했습니다.`);
    });

    // W7-105: Integrations DLQ failed item recovery checklist
    document.getElementById("slDelivAddChecklistBtn")?.addEventListener("click", () => {
      const allRows = isLiveMode() ? (liveDelivRows || []) : SAMPLE_DELIV_ROWS;
      const dlqRows = allRows
        .filter((r) => r.tone === "sec" || r.tone === "sre" || Boolean(r.isDlq))
        .map((r) => ({ title: `[DLQ 복구] ${r.ch} · ${r.id} (${r.status})`, detail: r.ref || "" }));
      const items = dlqRows.length ? dlqRows : [{ title: "[알림 전송 점검] 서킷 브레이커 및 DLQ 보관함 상태 확인" }];
      const cnt = addRunbookChecklistItems("settings-integrations", items);
      showToast(`운영 체크리스트에 DLQ 복구 항목 ${fmtNumber(cnt)}건을 추가했습니다.`);
    });

    // W7-106: Diagnostics unhealthy service inspection checklist
    document.getElementById("slDiagAddChecklistBtn")?.addEventListener("click", () => {
      const badRows = Array.from(document.querySelectorAll("#slDiagServiceTbody tr"))
        .filter((tr) => !tr.querySelector(".tone-live"))
        .map((tr) => {
          const name = tr.children[0]?.textContent?.trim() || tr.getAttribute("data-diag-service") || "서비스";
          const port = tr.children[1]?.textContent?.trim() || "";
          return { title: `[서비스 점검] ${name} (${port}) 응답 상태 확인` };
        });
      const items = badRows.length ? badRows : [{ title: "[진단 점검] 6대 핵심 서비스 및 4종 인프라 헬스 상태 재확인" }];
      const cnt = addRunbookChecklistItems("settings-diagnostics", items);
      showToast(`운영 체크리스트에 서비스 점검 항목 ${fmtNumber(cnt)}건을 추가했습니다.`);
    });

    // React to Live/Sample mode toggles
    window.addEventListener("fdai:data-mode-change", () => {
      if (isLiveMode()) {
        liveDelivRows = null;
        const activePanel = document.querySelector(".panel-view[data-panel-id]:not([hidden])")?.getAttribute("data-panel-id");
        if (activePanel === "settings-provision") {
          hydrateProvisionAndOnboarding().catch(() => {});
        } else if (activePanel === "settings-integrations") {
          hydrateDeliveryTab().catch(() => {});
        }
      } else {
        applySampleProvisionView();
        renderDeliveryTab();
      }
    });

    // Sync URL state on popstate / fdai:urlstatechange
    const syncFromLocation = () => {
      const path = location.pathname.replace(/\/+$/, "");
      if (path === "/settings/provision") syncProvisionFromUrl();
      if (path === "/settings/integrations") syncIntegrationsTabFromUrl();
    };
    window.addEventListener("popstate", syncFromLocation);
    window.addEventListener("fdai:urlstatechange", syncFromLocation);
  }

  window.fdaiSettingsProvision = {
    hydrate: hydrateProvisionAndOnboarding,
    setSection: setProvSection,
    syncFromUrl: syncProvisionFromUrl,
    applySample: applySampleProvisionView,
  };

  window.fdaiSettingsDelivery = {
    hydrate: hydrateDeliveryTab,
    setTab: setIntegrationsTab,
    syncFromUrl: syncIntegrationsTabFromUrl,
    render: renderDeliveryTab,
  };

  if (document.readyState === "loading") {
    document.addEventListener("DOMContentLoaded", () => {
      bindEvents();
      syncProvisionFromUrl();
      syncIntegrationsTabFromUrl();
      if (!isLiveMode()) {
        applySampleProvisionView();
        renderDeliveryTab();
      }
    });
  } else {
    bindEvents();
    syncProvisionFromUrl();
    syncIntegrationsTabFromUrl();
    if (!isLiveMode()) {
      applySampleProvisionView();
      renderDeliveryTab();
    }
  }
})();
