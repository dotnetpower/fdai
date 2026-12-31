// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

/* FDAI Console v1 - Settings Provision, Onboarding & Delivery History Module
 * 100% DOM API rendering, URL = View State SSOT.
 */
(function () {
  "use strict";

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

  // The rows on the screen (00e-setup-panels.js); exports and checklists send the same rows.
  const setup = () => window.fdaiSetupPanels.state();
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
          ? list.gateway?.relay
            ? "관측기가 접속할 주소가 없습니다. 설치 프로그램을 --custom-domain 옵션에 Console 주소를 지정해 다시 실행해 주세요."
            : "관측기가 접속할 주소가 없습니다. 설치 프로그램을 --observer-relay on 옵션으로 다시 실행해 주세요."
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
          card.appendChild(mkKv("권장 연결 경로", EXPOSURE_LABEL_KO[rec.detected_exposure] || rec.detected_exposure));
        }

        const chanLabel = el("label", "sl-field-stack");
        chanLabel.appendChild(el("span", "wb-item-sub", "설치 · 연결 방식"));
        const chanSel = document.createElement("select");
        chanSel.className = "cs-select";
        options.forEach((opt) => {
          const o = document.createElement("option");
          o.value = opt.option_id;
          const prefix = opt.recommended ? "[권장] " : opt.eligible ? "" : "[사용 불가] ";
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
    const signal = opts?.signal;
    const read = async (name) => {
      await window.fdaiSetupPanels.ready;
      try {
        const data = await window.FdaiParts.fetchJson(`/api/v1/operations/${name}`, { signal });
        window.fdaiSetupPanels.set(name, data);
      } catch (err) {
        // A background refresh that fails keeps the last answer on the screen.
        if (signal?.aborted || err?.name === "AbortError" || opts?.fromPulse) return;
        window.fdaiSetupPanels.fail(name, err, () => read(name));
      }
    };
    await Promise.allSettled([read("provision"), read("onboarding"), hydratePrivateAks(signal)]);
  }

  // =========================================================================
  // 2. Settings Integrations - tabs and the list of sent alerts
  // =========================================================================

  const INT_TABS = ["status", "channels", "mail", "intake", "tools", "delivery"];
  const DELIV_PAGE = 20;
  const dt = (ko, en) => (window.FdaiParts ? window.FdaiParts.tx(ko, en) : ko);
  let delivChannelFilter = "all";
  let delivSearchQuery = "";
  let delivShown = DELIV_PAGE;
  let liveDelivRows = null;
  let delivFailed = false;
  let lastNotifiedDlqCount = 0;

  const intTabOf = (id) => (/^[\w-]+$/.test(id || "") ? document.getElementById(id)?.closest("[data-int-tab-panel]")?.getAttribute("data-int-tab-panel") || "" : "");

  function setIntegrationsTab(next, opts) {
    const tab = INT_TABS.includes(next) ? next : "status";
    document.querySelectorAll("#slIntSubtabs [data-int-tab]").forEach((btn) => {
      const on = btn.getAttribute("data-int-tab") === tab;
      btn.classList.toggle("is-active", on);
      btn.setAttribute("aria-selected", String(on));
      btn.tabIndex = on ? 0 : -1;
    });
    document.querySelectorAll("[data-int-tab-panel]").forEach((panel) => {
      panel.hidden = panel.getAttribute("data-int-tab-panel") !== tab;
    });
    if (!opts?.skipUrlSync) {
      landedTab = "";
      setUrlParam({ tab: tab === "status" ? "" : tab }, { push: opts?.push !== false });
      // A card named in the address belongs to the tab that was left.
      const hashTab = intTabOf(location.hash.slice(1));
      if (hashTab && hashTab !== tab) history.replaceState(history.state, "", location.pathname + location.search);
    }
    if (tab === "delivery" && liveDelivRows) renderDeliveryTab();
  }

  let integrationsTabRead = false;
  let landedTab = ""; // the tab a link opened; it stays until another tab is chosen

  // The tab an address asks for: named, or the one that holds the card or the item it points to.
  function integrationsTabFromUrl(firstLoad) {
    const params = new URLSearchParams(location.search);
    const named = (params.get("tab") || "").trim().toLowerCase();
    if (INT_TABS.includes(named)) return named;
    // The page drops the card name and the approval answer from the address while it starts.
    const opened = firstLoad ? performance.getEntriesByType?.("navigation")?.[0]?.name || "" : "";
    const card = intTabOf(location.hash.slice(1)) || intTabOf(opened.split("#")[1]) || (/[?&]mail_approval=/.test(location.search + opened) ? "mail" : "");
    if (card) landedTab = card;
    if (landedTab) return landedTab;
    if (params.has("slack_oauth")) return "channels";
    const item = (params.get("item") || "").toLowerCase();
    if (/^(deliv:|integration:delivery:)/.test(item)) return "delivery";
    return item.startsWith("integration:webhook:") ? "channels" : "status";
  }

  function syncIntegrationsTabFromUrl() {
    setIntegrationsTab(integrationsTabFromUrl(!integrationsTabRead), { skipUrlSync: true });
    integrationsTabRead = true;
  }

  function visibleDeliveries() {
    const q = delivSearchQuery.trim().toLowerCase();
    return (liveDelivRows || []).filter((r) => {
      if (delivChannelFilter === "DLQ" ? r.sent : delivChannelFilter !== "all" && r.channel_kind !== delivChannelFilter.toLowerCase()) return false;
      const rec = r.record;
      return !q || [r.channel, r.name, r.status, r.reason, rec.delivery_id, rec.conversation_id, rec.last_error_code, rec.error_detail].join(" ").toLowerCase().includes(q);
    });
  }

  // The wording follows the display language, so the rows are written again at every draw.
  function readDelivery(record) {
    const { channelName, alertName, tookMs, isSent, isFailed } = window.fdaiPeoplePanels.integrations;
    const text = window.fdaiSettingsFacts.deliveryText(record);
    const say = (pair) => (Array.isArray(pair) ? dt(pair[0], pair[1]) : "");
    const kind = String(record.channel_kind || "web").toLowerCase();
    return {
      id: record.delivery_id || "deliv", record, channel_kind: kind, channel: channelName(kind), name: alertName(record),
      sent: isSent(record), tone: text.tone, status: say(text.state),
      reason: isFailed(record) ? say(text.summary) : "",
      latency: window.fdaiPeoplePanels.duration(tookMs(record)) || (isSent(record) ? dt("재지 않음", "Not measured") : "-"),
      created_at: record.created_at || "",
    };
  }

  function renderDeliveryTab() {
    const tbody = document.getElementById("slDelivTableBody");
    if (!tbody || (!liveDelivRows && !delivFailed)) return;
    const parts = window.FdaiParts;
    liveDelivRows = liveDelivRows && liveDelivRows.map((r) => readDelivery(r.record));
    const all = liveDelivRows || [];
    const rows = visibleDeliveries();

    const summaryEl = document.getElementById("slDelivFilterSummary");
    if (summaryEl) summaryEl.textContent = delivFailed ? "" : rows.length === all.length ? dt(`${fmtNumber(all.length)}건`, fmtNumber(all.length)) : dt(`${fmtNumber(all.length)}건 중 ${fmtNumber(rows.length)}건`, `${fmtNumber(rows.length)} of ${fmtNumber(all.length)}`);

    // An address that names an alert further down the list shows its row too.
    const asked = (new URLSearchParams(location.search).get("item") || "").toLowerCase();
    const at = asked.startsWith("deliv:") ? rows.findIndex((r) => `deliv:${r.id}`.toLowerCase() === asked) : -1;
    if (at >= delivShown) delivShown = Math.ceil((at + 1) / DELIV_PAGE) * DELIV_PAGE;

    const more = document.getElementById("slDelivMore");
    more?.replaceChildren();
    if (!rows.length) {
      const td = document.createElement("td");
      td.colSpan = 5;
      td.appendChild(delivFailed
        ? parts.failure(delivFailed, () => hydrateDeliveryTab())
        : parts.state("empty", all.length
          ? { title: dt("조건에 맞는 알림이 없습니다", "No alert matches") }
          : { title: dt("아직 보낸 알림이 없습니다", "No alert was sent yet"), text: dt("채널을 연결하면 보낸 알림과 결과가 여기에 쌓입니다.", "After a channel is connected, every alert and its result is listed here.") }));
      const row = document.createElement("tr");
      row.appendChild(td);
      tbody.replaceChildren(row);
      return;
    }
    tbody.replaceChildren(...rows.slice(0, delivShown).map((r) => {
      const tr = document.createElement("tr");
      tr.className = "sl-selectable";
      tr.setAttribute("data-deliv-id", r.id);
      tr.setAttribute("data-sl-item-id", `deliv:${r.id}`);
      tr.tabIndex = 0;
      const time = document.createElement("time");
      if (r.created_at) time.setAttribute("data-fdai-reltime", String(r.created_at));
      time.textContent = r.created_at ? shortWhen(r.created_at) : "-";
      const channel = el("td", "", r.channel);
      const name = el("strong", "", r.name);
      const reason = r.reason ? el("small", "", r.reason) : null;
      [channel, name, reason].forEach((node) => node && delivSearchQuery.trim() && safeHighlightNode(node, delivSearchQuery));
      const twoLine = el("div", "sl-two-line");
      twoLine.append(...[name, reason].filter(Boolean));
      const cell = (cls, ...kids) => { const td = document.createElement("td"); td.className = cls; td.append(...kids.filter(Boolean)); return td; };
      tr.append(cell("sl-nowrap", time), channel, cell("", twoLine), cell("", parts.badge(r.status, r.tone)), cell("cell-num sl-nowrap", r.latency));
      return tr;
    }));
    if (rows.length > delivShown && more) {
      const next = fmtNumber(Math.min(DELIV_PAGE, rows.length - delivShown));
      const button = el("button", "fp-more", dt(`${next}건 더 보기`, `Show ${next} more`));
      button.type = "button";
      button.addEventListener("click", () => { delivShown += DELIV_PAGE; renderDeliveryTab(); });
      more.append(button);
    }
  }

  async function hydrateDeliveryTab(opts) {
    try {
      const raw = await window.FdaiParts.fetchJson("/api/v1/operations/conversation-delivery", { signal: opts?.signal });
      const d = raw && raw.data && typeof raw.data === "object" ? raw.data : raw;
      const items = Array.isArray(d?.items) ? d.items : [];
      const breakers = Array.isArray(d?.breakers) ? d.breakers : [];
      delivFailed = false;
      liveDelivRows = items.map((record) => ({ record }));
      window.fdaiPeoplePanels.set("delivery", { items, breakers });
      const failedCount = items.filter(window.fdaiPeoplePanels.integrations.isFailed).length;
      if (failedCount > 0 && lastNotifiedDlqCount !== failedCount) {
        lastNotifiedDlqCount = failedCount;
        pushSettingsNotification("warn", dt("전달되지 않은 알림이 있습니다", "Some alerts did not arrive"), dt(`최근 알림 ${fmtNumber(items.length)}건 중 ${fmtNumber(failedCount)}건이 전달되지 않았습니다.`, `${fmtNumber(failedCount)} of the last ${fmtNumber(items.length)} alerts did not arrive.`));
      }
    } catch (err) {
      if (opts?.signal?.aborted || err?.name === "AbortError") return;
      window.fdaiPeoplePanels.fail("delivery", err, () => hydrateDeliveryTab());
      // The last list stays when only a later read failed.
      if (!liveDelivRows) delivFailed = err || {};
    }
    renderDeliveryTab();
  }

  // =========================================================================
  // 3. Event Wiring & Public Hooks
  // =========================================================================

  function bindEvents() {
    // Private AKS refresh
    document.getElementById("slPrivAksRefreshBtn")?.addEventListener("click", () => {
      hydratePrivateAks().catch(() => {});
    });

    // Integrations tabs
    const intTabs = Array.from(document.querySelectorAll("#slIntSubtabs [data-int-tab]"));
    intTabs.forEach((btn, i) => {
      btn.addEventListener("click", () => {
        setIntegrationsTab(btn.getAttribute("data-int-tab"), { push: true });
      });
      btn.addEventListener("keydown", (ev) => {
        const step = { ArrowRight: 1, ArrowLeft: -1 }[ev.key];
        if (!step) return;
        ev.preventDefault();
        const next = intTabs[(i + step + intTabs.length) % intTabs.length];
        next.click();
        next.focus();
      });
    });
    // A link to a card shows the tab that holds it.
    window.addEventListener("hashchange", () => {
      const id = location.hash.slice(1);
      const tab = intTabOf(id);
      if (!tab) return;
      setIntegrationsTab(tab, { push: false });
      document.getElementById(id).scrollIntoView({ block: "start" });
    });
    ["fdai:locale-change", "fdai:i18n-ready"].forEach((name) => window.addEventListener(name, () => renderDeliveryTab()));

    // Delivery channel filter chips
    document.querySelectorAll("#slDelivChannelFilter [data-deliv-ch]").forEach((btn) => {
      btn.addEventListener("click", () => {
        delivChannelFilter = btn.getAttribute("data-deliv-ch") || "all";
        delivShown = DELIV_PAGE;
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
    // A test is a sent alert, too. It decides whether the channel still counts as blocked.
    window.addEventListener("fdai:test-alert-sent", () => void hydrateDeliveryTab());

    // Delivery CSV export (C100-110, safe CSV formula neutralization)
    document.getElementById("slDelivExportCsvBtn")?.addEventListener("click", () => {
      const rows = visibleDeliveries();
      if (!rows.length) {
        showToast(dt("내보낼 알림이 없습니다.", "There is no alert to export."));
        return;
      }
      downloadCsvFile(
        `fdai-delivery-history-${delivChannelFilter.toLowerCase()}.csv`,
        [dt("전송 ID", "Delivery ID"), dt("채널", "Channel"), dt("알림", "Alert"), dt("대화 ID", "Conversation ID"), dt("결과", "Result"), dt("이유", "Reason"), dt("걸린 시간", "Time taken"), dt("보낸 시각", "Sent")],
        rows.map((r) => [r.id, r.channel, r.name, r.record.conversation_id || "", r.status, r.reason, r.latency, r.created_at])
      );
      showToast(dt(`보낸 알림 ${rows.length}건을 CSV로 내보냈습니다.`, `Exported ${rows.length} alerts as CSV.`));
    });

    // Environment collector CSV export + one-click block reason copy (C100-105)
    document.getElementById("slCollectorExportCsvBtn")?.addEventListener("click", () => {
      const rows = window.fdaiSetupPanels.visibleCollectors();
      if (!rows.length) {
        showToast("내보낼 수집기 항목이 없습니다.");
        return;
      }
      const csvRows = rows.map((r) => [r.raw.id, r.title, r.badge.text, r.raw.about, r.raw.reason]);
      downloadCsvFile(
        "fdai-collectors.csv",
        ["수집기 ID", "이름", "상태", "설명", "차단 사유"],
        csvRows
      );
      showToast(`수집기 ${csvRows.length}건을 CSV로 내보냈습니다.`);
    });

