// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

/* FDAI Console v1 - Settings: Azure scope onboarding (subscriptions and resource groups).
 *
 * Saved model, one entry per subscription:
 *   { subscriptionId, mode: "all" | "resourceGroups", resourceGroups: [] }
 * "all" also covers resource groups created later, so it is an explicit mode and not a
 * fully checked list. Every list comes from the server's authoritative read; a failed or
 * missing source renders an unavailable state and is never replaced with sample rows.
 */
(() => {
  "use strict";

  const API = "/api/v1/settings/azure-scope";
  const MODE_ALL = "all";
  const MODE_RG = "resourceGroups";
  const t = (ko, en) => (window.fdaiV1I18n?.t ? window.fdaiV1I18n.t(ko, en) : ko);
  const isEn = () => {
    if (window.fdaiV1I18n && typeof window.fdaiV1I18n.getLang === "function") {
      return window.fdaiV1I18n.getLang() === "en";
    }
    return String(document.documentElement.lang || "ko").toLowerCase().startsWith("en");
  };
  const byId = (id) => document.getElementById(id);

  /* Static markup catalog: every `data-i18n*` key used by the Azure scope card, readiness card and dialog.
   * Each entry is [ko, en]. Keys are applied on load and on every locale change, and the
   * same pairs are registered with the Console i18n catalog. */
  const STATIC_TEXT = {
    "azureScope.card.title": ["Azure 범위", "Azure scope"],
    "azureScope.card.desc": [
      "FDAI가 관측할 구독과 리소스 그룹을 지정합니다. 범위 저장은 Azure 권한을 부여하거나 리소스를 변경하지 않습니다.",
      "Choose the subscriptions and resource groups FDAI observes. Saving a scope grants no Azure access and changes no resource.",
    ],
    "azureScope.card.checking": ["확인 중", "Checking"],
    "azureScope.card.identities": ["배포 계정 · 실권한 확인", "Deployment Identities & RBAC"],
    "azureScope.card.open": ["범위 설정", "Set scope"],
    "azureScope.card.disconnect": ["연결 해제", "Disconnect"],
    "azureScope.card.loading": ["Azure 범위 불러오는 중", "Loading Azure scope"],
    "azureScope.card.showDetails": ["세부 정보 표시", "Show details"],
    "azureScope.readiness.title": ["수집 준비 상태", "Collection readiness"],
    "azureScope.disconnect.title": ["Azure 범위 연결을 해제할까요?", "Disconnect the Azure scope?"],
    "azureScope.disconnect.body": [
      "저장된 구독과 리소스 그룹 선택이 지워지고 미연결 상태로 돌아갑니다. Azure 역할 할당이나 리소스는 변경되지 않습니다.",
      "The saved subscription and resource-group selection is cleared and the scope returns to not connected. No Azure role assignment or resource is changed.",
    ],
    "azureScope.disconnect.confirm": ["연결 해제 확인", "Confirm disconnect"],
    "azureScope.common.cancel": ["취소", "Cancel"],
    "azureScope.common.back": ["이전", "Back"],
    "azureScope.common.next": ["다음", "Next"],
    "azureScope.dialog.title": ["Azure 범위 설정", "Set Azure scope"],
    "azureScope.dialog.desc": [
      "구독을 고른 뒤 구독마다 전체 또는 특정 리소스 그룹으로 범위를 지정합니다.",
      "Pick subscriptions, then scope each one to the whole subscription or to specific resource groups.",
    ],
    "azureScope.dialog.close": ["Azure 범위 설정 닫기", "Close Azure scope setup"],
    "azureScope.dialog.steps": ["설정 단계", "Setup steps"],
    "azureScope.step.subscriptions": ["구독 선택", "Select subscriptions"],
    "azureScope.step.scope": ["범위 지정", "Set scope"],
    "azureScope.step.review": ["검토", "Review"],
    "azureScope.subs.count": ["0개 선택됨", "0 selected"],
    "azureScope.subs.search": ["구독 이름 또는 ID 검색", "Search by subscription name or ID"],
    "azureScope.subs.colSubscription": ["구독", "Subscription"],
    "azureScope.subs.colRole": ["역할", "Role"],
    "azureScope.subs.colState": ["상태", "Status"],
    "azureScope.subs.list": ["구독 목록", "Subscriptions"],
    "azureScope.auto.label": ["모든 구독을 자동으로 관제", "Observe all subscriptions automatically"],
    "azureScope.auto.hint": [
      "새로 만든 구독을 포함해 FDAI가 읽을 수 있는 구독을 모두 관제합니다. 선택한 구독은 다음 단계에서 리소스 그룹으로 좁힐 수 있습니다.",
      "Observes every subscription FDAI can read, including ones created later. You can narrow the selected subscriptions to resource groups in the next step.",
    ],
    "azureScope.scope.title": ["구독별 범위 지정", "Scope per subscription"],
    "azureScope.scope.allWhole": ["모두 구독 전체로", "Set all to whole subscription"],
    "azureScope.scope.hint": [
      "\"구독 전체\"는 이후에 생성되는 리소스 그룹까지 포함합니다. \"특정 리소스 그룹\"은 선택한 그룹만 포함합니다.",
      "\"Whole subscription\" also covers resource groups created later. \"Specific resource groups\" covers only the groups you select.",
    ],
  };
  const STATIC_ATTRS = ["aria-label", "placeholder", "title"];

  function staticText(key) {
    const pair = STATIC_TEXT[key];
    if (!pair) return "";
    return t(pair[0], pair[1]);
  }

  /* Resolves every keyed node of the Azure scope card, readiness card and dialog for the active locale. */
  function applyStaticText(root) {
    const scope = root && typeof root.querySelectorAll === "function" ? root : document;
    scope.querySelectorAll("[data-i18n]").forEach((node) => {
      const key = node.getAttribute("data-i18n");
      if (!key || !key.startsWith("azureScope.")) return;
      const text = staticText(key);
      if (text && node.textContent !== text) node.textContent = text;
    });
    STATIC_ATTRS.forEach((attr) => {
      scope.querySelectorAll("[data-i18n-" + attr + "]").forEach((node) => {
        const key = node.getAttribute("data-i18n-" + attr);
        if (!key || !key.startsWith("azureScope.")) return;
        const text = staticText(key);
        if (text && node.getAttribute(attr) !== text) node.setAttribute(attr, text);
      });
    });
  }

  /* Adds the pairs the Console catalog does not already translate; existing entries win so a
   * shared word keeps one English form across the Console. */
  function registerStaticCatalog() {
    const i18n = window.fdaiV1I18n;
    if (!i18n || typeof i18n.registerCatalog !== "function") return 0;
    const entries = {};
    Object.values(STATIC_TEXT).forEach(([ko, en]) => {
      let exists = false;
      try {
        exists = typeof i18n.translate === "function" && i18n.translate(ko) !== ko;
      } catch (_lookupError) {
        exists = false;
      }
      if (!exists) entries[ko] = en;
    });
    return i18n.registerCatalog(entries) || 0;
  }

  const state = {
    saved: { status: "loading", scopes: [], autoInclude: false },
    autoInclude: false,
    subs: { status: "idle", items: [], reason: "" },
    rg: new Map(),
    draft: new Map(),
    subQuery: "",
    step: 1,
    validationVisited: false,
    open: false,
    saving: false,
    result: null,
    detailsOpen: false,
    lastFocus: null,
    disconnect: { confirming: false, busy: false, tone: "", message: null },
    readiness: null,
  };

  function el(tag, attrs, children) {
    const node = document.createElement(tag);
    Object.entries(attrs || {}).forEach(([key, value]) => {
      if (value === null || value === undefined || value === false) return;
      if (key === "class") node.className = value;
      else if (key === "text") node.textContent = value;
      else if (value === true) node.setAttribute(key, "");
      else node.setAttribute(key, String(value));
    });
    (children || []).forEach((child) => {
      if (child) node.appendChild(child);
    });
    return node;
  }

  function clear(node) {
    while (node && node.firstChild) node.removeChild(node.firstChild);
  }

  async function fetchJson(url, options) {
    try {
      const resp = await fetch(url, {
        cache: "no-store",
        ...(options || {}),
        headers: { Accept: "application/json", ...((options && options.headers) || {}) },
      });
      let data = null;
      try {
        data = await resp.json();
      } catch (_parseError) {
        data = null;
      }
      return { ok: resp.ok, status: resp.status, data };
    } catch (_networkError) {
      return { ok: false, status: 0, data: null };
    }
  }

  // Refused changes carry `reason`; sign-in and role refusals only carry `error`.
  function refusalReason(data) {
    return data && (data.reason || data.error);
  }

  function reasonText(reason) {
    switch (reason) {
      case "azure_cli_unavailable":
        return t("서버에서 Azure CLI 세션을 사용할 수 없습니다.", "The server has no usable Azure CLI session.");
      case "azure_cli_timeout":
        return t("Azure 응답 시간이 초과되었습니다.", "The Azure request timed out.");
      case "azure_cli_failed":
        return t("Azure 조회가 거부되었거나 실패했습니다. 로그인 상태와 읽기 권한을 확인하세요.", "The Azure read was denied or failed. Check sign-in and read access.");
      case "azure_cli_output_too_large":
      case "azure_cli_output_invalid":
        return t("Azure 응답을 해석할 수 없습니다.", "The Azure response could not be read.");
      case "resource_group_required":
        return t("특정 리소스 그룹 범위에는 리소스 그룹이 1개 이상 필요합니다.", "A resource-group scope needs at least one resource group.");
      case "subscription_required":
        return t("구독을 1개 이상 선택하세요.", "Select at least one subscription.");
      case "runtime_5432_write_guard":
      case "db_unconfigured":
        return t("상태 저장소 쓰기 보호로 저장되지 않았습니다.", "The state store write guard blocked the save.");
      case "pg_mutation_timeout":
        return t("저장 시간이 초과되어 변경이 저장되었는지 알 수 없습니다. 페이지를 새로고침해 확인한 뒤 다시 시도하세요.", "The save timed out, so it is unknown whether the change was stored. Reload the page and check before retrying.");
      case "db_semaphore_closed":
      case "database_write_failed":
        return t("상태 저장소가 변경을 저장하지 못했습니다. 잠시 후 다시 시도하고, 계속 실패하면 관리자에게 문의하세요.", "The state store could not save the change. Retry shortly, then contact an administrator if it still fails.");
      case "too_many_subscriptions":
      case "too_many_resource_groups":
      case "scope_payload_too_large":
        return t("선택한 항목이 너무 많습니다. 구독은 256개, 구독별 리소스 그룹은 200개까지입니다. 선택을 줄인 뒤 다시 저장하세요.", "Too many items are selected. The limits are 256 subscriptions and 200 resource groups per subscription. Reduce the selection and save again.");
      case "invalid_subscription_id":
      case "invalid_resource_group_name":
        return t("선택한 항목의 형식이 올바르지 않습니다. 목록을 새로고침한 뒤 다시 선택하세요.", "A selected item has an invalid format. Refresh the list and select it again.");
      case "duplicate_subscription":
      case "duplicate_resource_group":
        return t("같은 항목이 두 번 선택되었습니다. 하나를 제거한 뒤 다시 저장하세요.", "The same item was selected twice. Remove one and save again.");
      case "operator_authenticator_unconfigured":
        return t("이 콘솔에 로그인 설정이 없어 변경하는 사람을 확인할 수 없습니다. 관리자에게 로그인 설정을 요청하세요.", "Sign-in is not set up on this console, so it cannot tell who is making the change. Ask an administrator to set up sign-in.");
      case "authentication_required":
      case "operator_authentication_required":
      case "invalid_authorization_header":
      case "invalid_operator_control_token":
        return t("로그인을 확인하지 못했습니다. 다시 로그인한 뒤 시도하세요.", "Your sign-in could not be confirmed. Sign in again and retry.");
      case "access_role_required":
      case "insufficient_operator_role":
        return t("승인자 또는 소유자 역할이 있어야 변경할 수 있습니다.", "Changing this needs the Approver or Owner role.");
      case "cross_origin_mutation_denied":
        return t("다른 주소에서 보낸 요청이라 거부되었습니다. 콘솔을 직접 열어 다시 시도하세요.", "The request came from another address and was refused. Open the console directly and retry.");
      default:
        return reason
          ? t("요청을 완료하지 못했습니다", "The request did not complete") + " (" + reason + ")"
          : t("요청을 완료하지 못했습니다. 잠시 후 다시 시도해 주세요.", "The request did not complete. Retry shortly.");
    }
  }

  // A timed-out write may still have been stored, so it must not be announced as not done.
  function failureText(lead, reason) {
    return reason === "pg_mutation_timeout" ? reasonText(reason) : lead + " " + reasonText(reason);
  }

  function sanitizeScopes(raw) {
    if (!Array.isArray(raw)) return [];
    const out = [];
    raw.forEach((item) => {
      if (!item || typeof item.subscriptionId !== "string") return;
      if (item.mode !== MODE_ALL && item.mode !== MODE_RG) return;
      const groups = Array.isArray(item.resourceGroups)
        ? item.resourceGroups.filter((g) => typeof g === "string" && g)
        : [];
      out.push({ subscriptionId: item.subscriptionId, mode: item.mode, resourceGroups: item.mode === MODE_ALL ? [] : groups });
    });
    return out;
  }

  function subscriptionOf(subId) {
    return state.subs.items.find((s) => s.subscriptionId === subId) || null;
  }

  function nameOf(subId) {
    const sub = subscriptionOf(subId);
    return sub ? sub.displayName : t("구독", "Subscription");
  }

  function summaryText(scopes, autoInclude) {
    const whole = scopes.filter((s) => s.mode === MODE_ALL).length;
    const groups = scopes.reduce((sum, s) => sum + s.resourceGroups.length, 0);
    const parts = [t(`구독 ${scopes.length}개`, `${scopes.length} ${scopes.length === 1 ? "subscription" : "subscriptions"}`)];
    if (whole > 0) parts.push(t(`구독 전체 ${whole}개`, `${whole} whole`));
    if (groups > 0) parts.push(t(`리소스 그룹 ${groups}개`, `${groups} ${groups === 1 ? "resource group" : "resource groups"}`));
    if (autoInclude) parts.push(staticText("azureScope.auto.label"));
    return parts.join(" · ");
  }

  function draftScopes() {
    return Array.from(state.draft.entries()).map(([subscriptionId, entry]) => ({
      subscriptionId,
      mode: entry.mode,
      resourceGroups: entry.mode === MODE_RG ? Array.from(entry.groups) : [],
    }));
  }

  function invalidSubscriptions() {
    return Array.from(state.draft.entries()).filter(([, e]) => e.mode === MODE_RG && e.groups.size === 0).map(([id]) => id);
  }

  function collectValidationIssues() {
    const issues = [];
    if (state.draft.size === 0) {
      issues.push({
        step: 1,
        title: t("1단계 · 구독 선택 누락", "Step 1 · Subscription missing"),
        detail: t("관측할 구독을 1개 이상 선택해야 합니다.", "Select at least one subscription to observe."),
        cta: t("구독 선택으로 이동", "Go to subscriptions"),
      });
      return issues;
    }
    const missingSubs = invalidSubscriptions();
    if (missingSubs.length > 0) {
      const sampleNames = missingSubs.slice(0, 2).map((id) => nameOf(id)).join(", ");
      const extra = missingSubs.length > 2 ? ` +${missingSubs.length - 2}` : "";
      issues.push({
        step: 2,
        subIds: missingSubs,
        title: t("2단계 · 리소스 그룹 범위 누락", "Step 2 · Resource group scope missing"),
        detail: t(
          `특정 리소스 그룹으로 지정한 구독 ${missingSubs.length}개(${sampleNames}${extra})에 리소스 그룹이 선택되지 않았습니다.`,
          `${missingSubs.length} subscription(s) (${sampleNames}${extra}) require at least one resource group or Whole subscription.`
        ),
        cta: t("범위 지정으로 이동", "Go to scope setup"),
      });
    }
    return issues;
  }

  function announce(text) {
    const live = byId("slAzScopeLive");
    if (live) live.textContent = text;
  }

  function setCount(node, text) {
    if (!node || node.textContent === text) return;
    node.textContent = text;
    node.classList.remove("is-rolling");
    void node.offsetWidth;
    node.classList.add("is-rolling");
  }

  function skeletonState(label, rows, kind) {
    const wrap = el("div", { class: "az-scope-skel-wrap", role: "status", "aria-busy": "true", "aria-label": label });
    const list = el("div", { class: "az-scope-skel-list", "aria-hidden": "true" });
    const count = Math.max(1, rows || 3);
    for (let i = 0; i < count; i += 1) {
      if (kind === "subscriptions") {
        list.appendChild(
          el("div", { class: "az-scope-skel-row az-scope-skel-sub-row" }, [
            el("span", { class: "cs-skeleton az-scope-skel-check" }),
            el("div", { class: "az-scope-skel-stack" }, [
              el("span", { class: "cs-skeleton cs-skel-line" + (i % 2 ? " is-med" : "") }),
              el("span", { class: "cs-skeleton cs-skel-line is-short" }),
            ]),
            el("span", { class: "cs-skeleton az-scope-skel-pill" }),
            el("span", { class: "cs-skeleton az-scope-skel-pill is-narrow" }),
          ])
        );
      } else if (kind === "resourceGroups") {
        list.appendChild(
          el("div", { class: "az-scope-skel-row az-scope-skel-rg-row" }, [
            el("span", { class: "cs-skeleton az-scope-skel-check" }),
            el("span", { class: "cs-skeleton cs-skel-line" + (i % 2 ? " is-med" : "") }),
            el("span", { class: "cs-skeleton az-scope-skel-pill is-narrow" }),
          ])
        );
      } else {
        list.appendChild(el("span", { class: "cs-skeleton cs-skel-line" + (i % 2 ? " is-med" : "") }));
      }
    }
    wrap.appendChild(list);
    return wrap;
  }

  function messageState(kind, title, body, actions) {
    const wrap = el("div", { class: "az-scope-state" + (kind === "error" ? " is-error" : ""), role: kind === "error" ? "alert" : null, "data-az-state": kind });
    wrap.appendChild(el("strong", { text: title }));
    if (body) wrap.appendChild(el("span", { text: body }));
    (actions || []).forEach(([label, handler, key]) => {
      const btn = el("button", { type: "button", class: "cs-btn cs-btn-sm", "data-action-surface": "none", "data-az-action": key, text: label });
      btn.addEventListener("click", handler);
      wrap.appendChild(btn);
    });
    return wrap;
  }

  /* ---------- Summary card ---------- */

  async function hydrateCard() {
    const result = await fetchJson(API);
    const data = result.data;
    if (!result.ok || !data) {
      state.saved = { status: "unavailable", scopes: [], autoInclude: false };
    } else {
      const status = data.measurement_status === "measured" ? "ready" : String(data.measurement_status || "unavailable");
      state.saved = { status, scopes: sanitizeScopes(data.scopes), autoInclude: data.auto_include === true };
    }
    renderCard();
    if (state.subs.status === "idle") {
      loadSubscriptions().catch(() => {});
    }
    return state.saved;
  }

  function renderCard() {
    const card = byId("slAzScopeCard");
    if (!card) return;
    const { status, scopes } = state.saved;
    const connected = status === "ready" && scopes.length > 0;
    card.setAttribute("data-az-scope-state", connected ? "connected" : status === "ready" ? "disconnected" : status);
    const loading = byId("slAzScopeLoading");
    if (loading) loading.hidden = status !== "loading";

    const badge = byId("slAzScopeBadge");
    const badgeText = byId("slAzScopeBadgeText");
    const tone = connected ? "tone-live" : status === "unavailable" || status === "invalid-record" ? "tone-sre" : "tone-neutral";
    if (badge) badge.className = "cs-badge " + tone;
    if (badgeText) {
      badgeText.textContent = connected
        ? t("연결됨", "Connected")
        : status === "ready"
          ? t("미연결", "Not connected")
          : status === "loading"
            ? t("확인 중", "Checking")
            : status === "not-measured"
              ? t("미측정", "Not measured")
              : t("확인 불가", "Unavailable");
    }

    const summary = byId("slAzScopeSummary");
    if (summary) {
      summary.hidden = status === "loading";
      summary.textContent = connected
        ? summaryText(scopes, state.saved.autoInclude)
        : status === "ready"
          ? t("연결된 Azure 범위가 없습니다.", "No Azure scope is connected.")
          : t("저장된 Azure 범위를 확인하지 못했습니다.", "The saved Azure scope could not be read.");
    }
    const note = byId("slAzScopeNote");
    if (note) {
      const text =
        status === "not-measured"
          ? t("상태 저장소가 구성되지 않아 저장된 범위를 측정하지 못했습니다. 미측정은 0을 뜻하지 않습니다.", "The state store is not configured, so the saved scope is not measured. Not measured does not mean zero.")
          : status === "unavailable"
            ? t("상태 저장소에 연결하지 못했습니다. 연결이 복구되면 다시 확인하세요.", "Could not connect to the saved state. Check again when the connection is back.")
            : status === "invalid-record"
              ? t("저장된 범위 기록이 현재 형식과 맞지 않습니다. 범위를 다시 설정해 저장하세요.", "The saved scope record does not match the current format. Set the scope again.")
              : "";
      note.hidden = !text;
      note.textContent = text;
    }
    const openBtn = byId("slAzScopeOpenBtn");
    if (openBtn) openBtn.textContent = connected ? t("범위 편집", "Edit scope") : t("범위 설정", "Set scope");
    renderDisconnect(connected);

    const wrap = byId("slAzScopeDetailsWrap");
    if (wrap) wrap.hidden = !connected;
    if (!connected) state.detailsOpen = false;
    renderDetails();
    window.fdaiSetupPanels.set("scope", state.saved);
  }

  /* ---------- Disconnect ---------- */

  function renderDisconnect(connected) {
    const btn = byId("slAzScopeDisconnectBtn");
    const panel = byId("slAzScopeDisconnectConfirm");
    const status = byId("slAzScopeDisconnectStatus");
    if (!connected) state.disconnect.confirming = false;
    const { confirming, busy, message, tone } = state.disconnect;
    const open = connected && confirming;
    if (btn) {
      btn.hidden = !connected;
      btn.disabled = busy;
      btn.setAttribute("aria-expanded", open ? "true" : "false");
    }
    if (panel) panel.hidden = !open;
    const confirm = byId("slAzScopeDisconnectConfirmBtn");
    const cancel = byId("slAzScopeDisconnectCancelBtn");
    if (confirm) {
      confirm.disabled = busy;
      confirm.textContent = busy ? t("연결 해제 중", "Disconnecting") : staticText("azureScope.disconnect.confirm");
    }
    if (cancel) cancel.disabled = busy;
    if (status) {
      const text = message ? message() : "";
      status.hidden = !text;
      status.textContent = text;
      status.setAttribute("data-tone", text ? tone || "error" : "");
    }
  }

  function askDisconnect() {
    if (state.disconnect.busy) return;
    state.disconnect = { confirming: !state.disconnect.confirming, busy: false, tone: "", message: null };
    renderCard();
    if (state.disconnect.confirming) byId("slAzScopeDisconnectCancelBtn")?.focus();
  }

  function cancelDisconnect() {
    if (state.disconnect.busy) return;
    state.disconnect = { confirming: false, busy: false, tone: "", message: null };
    renderCard();
    byId("slAzScopeDisconnectBtn")?.focus();
  }

  async function disconnect() {
    if (state.disconnect.busy) return;
    state.disconnect = { confirming: true, busy: true, tone: "", message: null };
    renderCard();
    const result = await fetchJson(API, {
      method: "DELETE",
      headers: { "Idempotency-Key": `az-scope-disconnect-${Date.now()}-${crypto.getRandomValues(new Uint32Array(2)).join("-")}` },
    });
    const data = result.data;
    if (result.ok && data && data.persisted === true && data.connected === false) {
      state.saved = { status: "ready", scopes: [], autoInclude: false };
      state.autoInclude = false;
      state.draft = new Map();
      state.detailsOpen = false;
      state.disconnect = {
        confirming: false,
        busy: false,
        tone: "ok",
        message: () => t("Azure 범위 연결을 해제했습니다. Azure 역할과 리소스는 변경되지 않았습니다.", "The Azure scope is disconnected. No Azure role or resource was changed."),
      };
      renderCard();
      announce(state.disconnect.message());
      byId("slAzScopeOpenBtn")?.focus();
      return;
    }
    const reason = refusalReason(data);
    const unsaved = result.ok && data && data.persisted === false;
    state.disconnect = {
      confirming: true,
      busy: false,
      tone: unsaved ? "warn" : "error",
      message: unsaved
        ? () => t("연결이 해제되지 않았습니다. 이 환경에서는 설정 쓰기가 비활성화되어 있습니다.", "Not disconnected. Settings writes are disabled in this environment.")
        : () => failureText(t("연결을 해제하지 못했습니다.", "Not disconnected."), reason),
    };
    renderCard();
  }

  function onLocaleChange() {
    registerStaticCatalog();
    applyStaticText();
    renderCard();
    if (state.open) render();
  }

  function scopeChips(subId, groups) {
    const listing = state.rg.get(subId);
    const known = listing && listing.status === "ready" ? new Set(listing.items.map((g) => g.name.toLowerCase())) : null;
    const chips = el("ul", { class: "az-scope-chips" });
    groups.forEach((name) => {
      const missing = known !== null && !known.has(name.toLowerCase());
      const chip = el("li", { class: "az-scope-chip" + (missing ? " is-missing" : ""), "data-az-missing": missing ? "true" : null }, [el("span", { text: name })]);
      if (missing) chip.appendChild(el("span", { class: "az-scope-chip-flag", text: t("찾을 수 없음", "Not found") }));
      chips.appendChild(chip);
    });
    return chips;
  }

  function shortSubId(subId) {
    const raw = String(subId || "").trim();
    const m = raw.match(/^([0-9a-f]{8})-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-([0-9a-f]{12})$/i);
    return m ? `${m[1]}…${m[2].slice(-4)}` : raw;
  }

  function scopeItem(scope, className, index) {
    const item = el("li", { class: className, "data-az-sub": scope.subscriptionId });
    item.style.setProperty("--az-i", String(Math.min(index, 8)));
    const subMissing = state.subs.status === "ready" && !subscriptionOf(scope.subscriptionId);
    const title = el("div", {}, [
      el("span", { class: "az-scope-name", text: nameOf(scope.subscriptionId) + (subMissing ? " (" + t("찾을 수 없음", "Not found") + ")" : "") }),
      el("span", { class: "az-scope-id", title: scope.subscriptionId, "data-ut-title": t("전체 구독 ID", "Full subscription ID"), "data-ut-tip": scope.subscriptionId, text: shortSubId(scope.subscriptionId) }),
    ]);
    const modeText =
      scope.mode === MODE_ALL
        ? t("구독 전체 · 이후 생성되는 리소스 그룹 포함", "Whole subscription, including future resource groups")
        : t(`리소스 그룹 ${scope.resourceGroups.length}개`, `${scope.resourceGroups.length} resource groups`);
    item.appendChild(title);
    item.appendChild(el("span", { class: "az-scope-mode-text", text: modeText }));
    if (scope.mode === MODE_RG) item.appendChild(scopeChips(scope.subscriptionId, scope.resourceGroups));
    return item;
  }

  function renderDetails() {
    const list = byId("slAzScopeDetails");
    const btn = byId("slAzScopeDetailsBtn");
    const btnText = byId("slAzScopeDetailsBtnText");
    if (!list || !btn) return;
    btn.setAttribute("aria-expanded", state.detailsOpen ? "true" : "false");
    if (btnText) btnText.textContent = state.detailsOpen ? t("세부 정보 숨기기", "Hide details") : t("세부 정보 표시", "Show details");
    list.hidden = !state.detailsOpen;
    if (!state.detailsOpen) return clear(list);
    // Listings arrive late. A row that did not change stays, so a click or the focus on it is not lost.
    const old = Array.from(list.children);
    state.saved.scopes.forEach((scope, index) => {
      const item = scopeItem(scope, "az-scope-detail-item", index);
      window.FdaiParts?.drawer.bindRow(item, (node) => openScope(scope.subscriptionId, node));
      const before = old[index];
      if (!before) list.appendChild(item);
      else if (!before.isEqualNode(item)) {
        const focused = before === document.activeElement;
        before.replaceWith(item);
        if (focused) item.focus({ preventScroll: true });
      }
    });
    old.slice(state.saved.scopes.length).forEach((item) => item.remove());
  }

  /* One monitored subscription in the shared detail drawer. False when it is not part of the saved scope. */
  function openScope(subId, trigger) {
    const scope = state.saved.scopes.find((s) => s.subscriptionId.toLowerCase() === String(subId).toLowerCase());
    if (!scope) return false;
    const sub = subscriptionOf(scope.subscriptionId);
    const listed = state.subs.status === "ready";
    const lost = listed && !sub;
    const whole = scope.mode === MODE_ALL;
    const groups = scope.resourceGroups;
    const edit = { label: t("범위 설정 열기", "Open the scope settings"), onClick: () => { window.FdaiParts.drawer.close(); openDialog(); } };
    const detail = {
      id: "subscription:" + scope.subscriptionId,
      title: nameOf(scope.subscriptionId),
      badge: lost ? { text: t("찾을 수 없음", "Not found"), tone: "sre" } : { text: t("관제 중", "Monitored"), tone: "live" },
      meta: t("Azure 구독", "Azure subscription"),
      summary: lost
        ? t("관제 범위에 저장되어 있지만, 지금 로그인한 계정으로는 이 구독이 보이지 않습니다. 구독이 삭제됐거나 읽기 권한이 없어진 경우입니다.", "This subscription is in the saved scope, but the account in use cannot see it. It was deleted, or read access was removed.")
        : whole
          ? t("이 구독의 모든 리소스 그룹을 지켜봅니다. 나중에 만드는 리소스 그룹도 자동으로 들어갑니다.", "Every resource group in this subscription is monitored. Groups created later are included automatically.")
          : t(`이 구독에서 고른 리소스 그룹 ${groups.length}개만 지켜봅니다. 다른 리소스 그룹의 문제는 찾지 않습니다.`, `Only the ${groups.length} selected resource groups are monitored. Problems in other groups are not detected.`),
      facts: [
        [t("범위", "Scope"), whole ? t("구독 전체", "Whole subscription") : t(`리소스 그룹 ${groups.length}개`, `${groups.length} resource groups`)],
        [t("FDAI 계정의 역할", "Role of the FDAI account"), sub && sub.role, listed ? t("역할을 확인하지 못했습니다.", "The role could not be read.") : t("구독 목록을 아직 읽지 못했습니다.", "The subscription list has not been read yet.")],
      ],
      sections: whole ? [] : [{ title: t("리소스 그룹", "Resource groups"), count: groups.length, list: groups.map((name) => ({ name, icon: "/azure-icons/resource-groups.svg" })) }],
      next: lost
        ? { text: t("Azure에서 구독이 있는지 확인하고, 필요 없으면 관제 범위에서 빼세요.", "Check in Azure that the subscription exists. Remove it from the scope if it is no longer needed."), links: [edit] }
        : { text: t("지금 할 일은 없습니다. 지켜볼 범위를 바꿀 때만 설정을 여세요.", "Nothing to do now. Open the settings only to change what is monitored."), links: [edit] },
      refs: [[t("구독 ID", "Subscription ID"), scope.subscriptionId]],
    };
    detail.context = window.fdaiSetupPanels.chatContext(detail.id, detail);
    window.FdaiParts.drawer.open(detail, trigger);
    return true;
  }

  function toggleDetails() {
    state.detailsOpen = !state.detailsOpen;
    renderDetails();
    if (!state.detailsOpen) return;
    if (state.subs.status === "idle") loadSubscriptions();
    state.saved.scopes.forEach((scope) => {
      if (scope.mode === MODE_RG && !state.rg.has(scope.subscriptionId)) loadResourceGroups(scope.subscriptionId);
    });
  }

  /* ---------- Authoritative listings ---------- */

  async function loadSubscriptions(opts) {
    const refresh = Boolean(opts && opts.refresh);
    if (state.subs.status === "loading" && !refresh) return;
    state.subs = { status: "loading", items: [], reason: "" };
    if (state.open && state.step === 1) renderStep1();
    const url = API + "/subscriptions" + (refresh ? "?refresh=1" : "");
    const result = await fetchJson(url);
    const data = result.data;
    if (result.ok && data && data.measurement_status === "measured" && Array.isArray(data.subscriptions)) {
      const items = data.subscriptions
        .filter((s) => s && typeof s.subscriptionId === "string")
        .map((s) => ({
          subscriptionId: s.subscriptionId,
          displayName: typeof s.displayName === "string" && s.displayName ? s.displayName : s.subscriptionId,
          state: typeof s.state === "string" ? s.state : "Unknown",
          selectable: s.selectable === true,
          role: typeof s.role === "string" && s.role ? s.role : null,
          roleLevel: typeof s.roleLevel === "string" ? s.roleLevel : null,
          roleScope: typeof s.roleScope === "string" ? s.roleScope : null,
          roleStatus: s.roleStatus === "measured" ? "measured" : "not-measured",
          unavailableReason: typeof s.unavailableReason === "string" ? s.unavailableReason : null,
        }));
      state.subs = { status: "ready", items, reason: "" };
    } else {
      state.subs = { status: "error", items: [], reason: (data && data.reason) || "" };
    }
    if (state.open) render();
    renderDetails();
  }

  async function loadResourceGroups(subId, opts) {
    const refresh = Boolean(opts && opts.refresh);
    const existing = state.rg.get(subId);
    if (existing && existing.status === "loading" && !refresh) return;
    state.rg.set(subId, { status: "loading", items: [], reason: "" });
    renderRgRegion(subId);
    const url =
      API +
      "/resource-groups?subscription_id=" +
      encodeURIComponent(subId) +
      (refresh ? "&refresh=1" : "");
    const result = await fetchJson(url);
    const data = result.data;
    if (result.ok && data && data.measurement_status === "measured" && Array.isArray(data.resourceGroups)) {
      const items = data.resourceGroups
        .filter((g) => g && typeof g.name === "string" && g.name)
        .map((g) => ({ name: g.name, location: typeof g.location === "string" ? g.location : "" }));
      state.rg.set(subId, { status: "ready", items, reason: "" });
    } else {
      state.rg.set(subId, { status: "error", items: [], reason: (data && data.reason) || "" });
    }
    renderRgRegion(subId);
    renderStepIndicators();
    renderFooter();
    renderDetails();
  }

  /* ---------- Step 1: subscriptions ---------- */

  function renderStep1() {
    const list = byId("slAzScopeSubList");
    if (!list) return;
    clear(list);
    const auto = byId("slAzScopeAuto");
    if (auto) auto.checked = state.autoInclude;
    setCount(byId("slAzScopeSubCount"), t(`${state.draft.size}개 선택됨`, `${state.draft.size} selected`));
    const { status, items, reason } = state.subs;
    if (status === "idle" || status === "loading") {
      list.appendChild(skeletonState(t("구독 목록 불러오는 중", "Loading subscriptions"), 4, "subscriptions"));
      return;
    }
    if (status === "error") {
      list.appendChild(
        messageState("error", t("구독 목록을 불러오지 못했습니다", "Subscriptions could not be loaded"), reasonText(reason), [
          [t("다시 시도", "Retry"), () => loadSubscriptions({ refresh: true }), "retry-subscriptions"],
        ])
      );
      return;
    }
    const orphans = Array.from(state.draft.keys())
      .filter((id) => !subscriptionOf(id))
      .map((id) => ({ subscriptionId: id, displayName: t("구독", "Subscription"), state: "Unknown", selectable: false, role: null, orphan: true }));
    const query = state.subQuery.trim().toLowerCase();
    const rows = orphans.concat(items).filter((s) => !query || s.displayName.toLowerCase().includes(query) || s.subscriptionId.toLowerCase().includes(query));
    if (items.length === 0 && orphans.length === 0) {
      list.appendChild(
        messageState("empty", t("조회할 수 있는 구독이 없습니다", "No subscriptions are visible"), t("서버의 Azure 세션에 구독 읽기 권한이 있는지 확인하세요.", "Check that the server's Azure session can read subscriptions."), [
          [t("다시 시도", "Retry"), () => loadSubscriptions({ refresh: true }), "retry-subscriptions"],
        ])
      );
      return;
    }
    if (rows.length === 0) {
      list.appendChild(messageState("empty", t("검색 결과가 없습니다", "No matches"), t("다른 이름이나 구독 ID로 검색하세요.", "Try another name or subscription ID."), []));
      return;
    }
    rows.forEach((sub) => list.appendChild(subscriptionRow(sub)));
  }

  function needsPermission(sub) {
    return !sub.orphan && !sub.selectable && sub.unavailableReason === "no_role_assignment";
  }

  function unavailableText(sub) {
    const lead = t("선택할 수 없음", "Not selectable") + ": ";
    if (needsPermission(sub)) {
      return t("FDAI가 이 구독을 읽을 수 없습니다. 이 구독에 Reader 역할을 부여하면 선택할 수 있습니다.", "FDAI cannot read this subscription. Grant it the Reader role on this subscription to select it.");
    }
    switch (sub.unavailableReason) {
      case "insufficient_role":
        return lead + t(`역할(${sub.role || "None"})이 관찰 권한 요건을 충족하지 않습니다.`, `role (${sub.role || "None"}) does not satisfy observation access requirements.`);
      case "subscription_not_enabled":
        return lead + t("구독 상태가 사용 가능이 아닙니다", "the subscription is not enabled") + " (" + sub.state + ")";
      default:
        return lead + t("이 구독은 현재 범위에 추가할 수 없습니다.", "this subscription cannot be added to the scope right now.");
    }
  }

  /* Role cell: the measured role as a badge. An unmeasured role is stated as such and is never
   * shown as a role name. Read-only (`reader`) roles are selectable for observation. */
  function roleCell(sub) {
    const cell = el("span", { class: "az-scope-cell-soft az-scope-cell-role" });
    const measured = !sub.orphan && sub.roleStatus === "measured";
    const level = measured ? sub.roleLevel || "other" : "unknown";
    const label = !measured ? t("역할 미확인", "Role not measured") : sub.role || t("역할 없음", "No role");
    const blocked = level === "none";
    cell.appendChild(
      el("span", { class: "az-scope-role" + (blocked ? " is-insufficient" : measured ? " is-sufficient" : " is-unknown"), "data-az-role": level, text: label })
    );
    return cell;
  }

  function subscriptionRow(sub) {
    const selected = state.draft.has(sub.subscriptionId);
    const locked = !sub.selectable && !selected;
    const input = el("input", { type: "checkbox", checked: selected, disabled: locked, "data-az-sub-check": sub.subscriptionId });
    input.checked = selected;
    const title = el("span", {}, [el("span", { class: "az-scope-name", text: sub.displayName }), el("span", { class: "az-scope-id", title: sub.subscriptionId, "data-ut-title": t("전체 구독 ID", "Full subscription ID"), "data-ut-tip": sub.subscriptionId, text: shortSubId(sub.subscriptionId) })]);
    if (sub.orphan) {
      title.appendChild(el("span", { class: "az-scope-reason", text: t("찾을 수 없음: 현재 조회되는 구독 목록에 없습니다.", "Not found in the current subscription list.") }));
    } else if (!sub.selectable) {
      title.appendChild(el("span", { class: "az-scope-reason", "data-az-reason": sub.unavailableReason || "unavailable", text: unavailableText(sub) }));
    } else if (sub.roleScope === "resource-group") {
      title.appendChild(
        el("span", {
          class: "az-scope-reason",
          "data-az-reason": "resource_group_role_only",
          text: t("리소스 그룹 한정: 이 역할은 일부 리소스 그룹에만 부여되어 있어 해당 그룹만 관찰할 수 있습니다.", "Resource group only: this role is granted on some resource groups, so FDAI can observe only those groups."),
        })
      );
    } else if (sub.readOnlyObservation || sub.roleLevel === "reader") {
      title.appendChild(
        el("span", {
          class: "az-scope-reason",
          "data-az-reason": "read_only_observation",
          text: t("관찰 전용(Reader): 리소스 탐지·진단은 가능하며 자동 조치에는 별도 실행 권한이 필요합니다.", "Read-only observation (Reader): discovery and diagnostics enabled; remediation requires separate write permissions."),
        })
      );
    }
    const stateBadge = el("span", { class: "az-scope-cell-state" }, [
      el("span", { class: "cs-badge " + (sub.selectable ? "tone-live" : "tone-neutral") }, [
        el("span", { class: "cs-dot" }),
        el("span", { text: sub.orphan ? t("찾을 수 없음", "Not found") : sub.selectable ? t("사용 가능", "Enabled") : needsPermission(sub) ? t("권한 필요", "Permission needed") : t("사용 불가", "Unavailable") }),
      ]),
    ]);
    const row = el("label", { class: "az-scope-sub-row" + (selected ? " is-selected" : "") + (locked ? " is-disabled" : "") }, [
      input,
      title,
      roleCell(sub),
      stateBadge,
    ]);
    input.addEventListener("change", () => {
      if (input.checked) {
        state.draft.set(sub.subscriptionId, { mode: MODE_ALL, groups: new Set(), query: "" });
      } else {
        state.draft.delete(sub.subscriptionId);
        if (!sub.selectable) {
          renderStep1();
          renderStepIndicators();
          renderFooter();
          return;
        }
      }
      row.classList.toggle("is-selected", input.checked);
      setCount(byId("slAzScopeSubCount"), t(`${state.draft.size}개 선택됨`, `${state.draft.size} selected`));
      renderStepIndicators();
      renderFooter();
    });
    return row;
  }

  /* ---------- Step 2: scope per subscription ---------- */

  function countText(entry) {
    return entry.mode === MODE_ALL ? t("모든 리소스 그룹 포함", "All resource groups included") : t(`${entry.groups.size}개 선택됨`, `${entry.groups.size} selected`);
  }

  function cardOf(subId) {
    return Array.from(document.querySelectorAll("#slAzScopeCards .az-scope-sub-card")).find((c) => c.getAttribute("data-az-sub") === subId) || null;
  }

  function setMode(subId, mode) {
    const entry = state.draft.get(subId);
    if (!entry) return;
    entry.mode = mode;
    const card = cardOf(subId);
    if (card) {
      const toggle = card.querySelector(".az-scope-toggle");
      if (toggle) toggle.setAttribute("data-mode", mode);
      card.querySelectorAll("input[type=radio]").forEach((radio) => {
        radio.checked = radio.value === mode;
      });
      const region = card.querySelector(".az-scope-rg-region");
      if (region) region.hidden = mode !== MODE_RG;
    }
    if (mode === MODE_RG) {
      const listing = state.rg.get(subId);
      if (!listing || listing.status === "error") loadResourceGroups(subId);
      else renderRgRegion(subId);
    }
    syncCard(subId);
    renderStepIndicators();
    renderFooter();
  }

  function syncCard(subId) {
    const entry = state.draft.get(subId);
    const card = cardOf(subId);
    if (!entry || !card) return;
    setCount(card.querySelector(".az-scope-count"), countText(entry));
    const listing = state.rg.get(subId);
    const invalid = entry.mode === MODE_RG && entry.groups.size === 0 && Boolean(listing) && listing.status === "ready" && listing.items.length > 0;
    card.classList.toggle("is-invalid", invalid);
    const error = card.querySelector(".az-scope-inline-error");
    if (error) error.hidden = !invalid;
  }

  function renderStep2() {
    const cards = byId("slAzScopeCards");
    if (!cards) return;
    clear(cards);
    const allBtn = byId("slAzScopeAllBtn");
    if (allBtn) allBtn.hidden = state.draft.size < 2;
    if (state.draft.size === 0) {
      cards.appendChild(
        messageState(
          "error",
          t("선택된 구독이 없습니다", "No subscriptions selected"),
          t("범위를 지정하려면 먼저 1단계에서 관측할 구독을 1개 이상 선택하세요.", "Select at least one subscription in step 1 before configuring scopes."),
          [[t("구독 선택으로 이동", "Go to subscriptions"), () => goTo(1, "back"), "jump-step-1"]]
        )
      );
      return;
    }
    Array.from(state.draft.entries()).forEach(([subId, entry], index) => {
      const errorId = "slAzScopeErr" + index;
      const toggle = el("div", { class: "az-scope-toggle", role: "radiogroup", "aria-label": nameOf(subId) + " " + t("범위", "scope"), "aria-describedby": errorId, "data-mode": entry.mode }, [
        el("span", { class: "az-scope-toggle-thumb", "aria-hidden": "true" }),
      ]);
      [[MODE_ALL, t("구독 전체", "Whole subscription")], [MODE_RG, t("특정 리소스 그룹", "Specific resource groups")]].forEach(([value, label]) => {
        const radio = el("input", { type: "radio", name: "slAzScopeMode" + index, value });
        radio.checked = entry.mode === value;
        radio.addEventListener("change", () => {
          if (radio.checked) setMode(subId, value);
        });
        toggle.appendChild(el("label", { class: "az-scope-toggle-option" }, [radio, el("span", { text: label })]));
      });
      const card = el("section", { class: "az-scope-sub-card", "data-az-sub": subId, "aria-label": nameOf(subId) }, [
        el("div", { class: "az-scope-sub-card-head" }, [
          el("div", {}, [el("span", { class: "az-scope-name", text: nameOf(subId) }), el("span", { class: "az-scope-id", title: subId, "data-ut-title": t("전체 구독 ID", "Full subscription ID"), "data-ut-tip": subId, text: shortSubId(subId) })]),
          el("span", { class: "az-scope-count", text: countText(entry) }),
        ]),
        toggle,
        el("div", { class: "az-scope-rg-region", hidden: entry.mode !== MODE_RG }, [el("div", { class: "az-scope-rg-inner" })]),
        el("p", { class: "az-scope-inline-error", id: errorId, role: "alert", hidden: true, text: t("리소스 그룹을 1개 이상 선택하세요. 선택하지 않으려면 \"구독 전체\"로 전환하세요.", "Select at least one resource group, or switch to Whole subscription.") }),
      ]);
      cards.appendChild(card);
      if (entry.mode === MODE_RG) {
        const listing = state.rg.get(subId);
        if (!listing || listing.status === "error") loadResourceGroups(subId);
        else renderRgRegion(subId);
      }
      syncCard(subId);
    });
  }

  function renderRgRegion(subId) {
    const card = cardOf(subId);
    const entry = state.draft.get(subId);
    const inner = card ? card.querySelector(".az-scope-rg-inner") : null;
    if (!inner || !entry) return;
    clear(inner);
    const listing = state.rg.get(subId) || { status: "loading", items: [], reason: "" };
    if (listing.status === "loading") {
      inner.appendChild(skeletonState(t("리소스 그룹 불러오는 중", "Loading resource groups"), 4, "resourceGroups"));
    } else if (listing.status === "error") {
      inner.appendChild(
        messageState("error", t("리소스 그룹을 불러오지 못했습니다", "Resource groups could not be loaded"), reasonText(listing.reason), [
          [t("다시 시도", "Retry"), () => loadResourceGroups(subId, { refresh: true }), "retry-resource-groups"],
        ])
      );
    } else if (listing.items.length === 0 && entry.groups.size === 0) {
      inner.appendChild(
        messageState("empty", t("이 구독에는 리소스 그룹이 없습니다", "This subscription has no resource groups"), t("\"구독 전체\"로 전환하면 이후 생성되는 리소스 그룹도 포함됩니다.", "Switch to Whole subscription to include resource groups created later."), [
          [t("구독 전체로 전환", "Switch to whole subscription"), () => setMode(subId, MODE_ALL), "switch-to-all"],
        ])
      );
    } else {
      const search = el("input", { type: "search", maxlength: "90", autocomplete: "off", spellcheck: "false", placeholder: t("리소스 그룹 검색", "Search resource groups"), "aria-label": nameOf(subId) + " " + t("리소스 그룹 검색", "resource group search") });
      search.value = entry.query;
      const list = el("div", { class: "az-scope-rg-list", role: "group", "aria-label": nameOf(subId) + " " + t("리소스 그룹", "resource groups") });
      const selectAll = el("button", { type: "button", class: "cs-btn cs-btn-sm", "data-action-surface": "none", "data-az-action": "select-visible", text: t("표시 항목 모두 선택", "Select shown") });
      const clearAll = el("button", { type: "button", class: "cs-btn cs-btn-sm", "data-action-surface": "none", "data-az-action": "clear-selection", text: t("선택 해제", "Clear") });
      const visibleRows = () => {
        const known = new Set(listing.items.map((g) => g.name.toLowerCase()));
        const missing = Array.from(entry.groups).filter((name) => !known.has(name.toLowerCase())).map((name) => ({ name, location: "", missing: true }));
        const query = entry.query.trim().toLowerCase();
        return missing.concat(listing.items).filter((g) => !query || g.name.toLowerCase().includes(query));
      };
      const paint = () => {
        clear(list);
        const rows = visibleRows();
        if (rows.length === 0) {
          list.appendChild(messageState("empty", t("검색 결과가 없습니다", "No matches"), "", []));
          return;
        }
        rows.forEach((group, index) => {
          const checked = entry.groups.has(group.name);
          const box = el("input", { type: "checkbox", "data-az-rg-check": group.name });
          box.checked = checked;
          const row = el("label", { class: "az-scope-rg-row" + (checked ? " is-selected" : "") }, [
            box,
            el("span", { class: "az-scope-name", text: group.name }),
            group.missing
              ? el("span", { class: "az-scope-chip is-missing" }, [el("span", { class: "az-scope-chip-flag", text: t("찾을 수 없음", "Not found") })])
              : el("span", { class: "az-scope-cell-soft", text: group.location }),
          ]);
          row.style.setProperty("--az-i", String(Math.min(index, 8)));
          box.addEventListener("change", () => {
            if (box.checked) entry.groups.add(group.name);
            else entry.groups.delete(group.name);
            row.classList.toggle("is-selected", box.checked);
            syncCard(subId);
            renderStepIndicators();
            renderFooter();
          });
          list.appendChild(row);
        });
      };
      search.addEventListener("input", () => {
        entry.query = search.value;
        paint();
      });
      selectAll.addEventListener("click", () => {
        visibleRows().forEach((g) => entry.groups.add(g.name));
        paint();
        syncCard(subId);
        renderStepIndicators();
        renderFooter();
      });
      clearAll.addEventListener("click", () => {
        entry.groups.clear();
        paint();
        syncCard(subId);
        renderStepIndicators();
        renderFooter();
      });
      const searchWrap = el("label", { class: "az-scope-search" }, [search]);
      inner.appendChild(el("div", { class: "az-scope-rg-tools" }, [searchWrap, selectAll, clearAll]));
      inner.appendChild(list);
      paint();
    }
    syncCard(subId);
  }

  /* ---------- Step 3: review and save ---------- */

  function resultText() {
    if (!state.result) return "";
    return typeof state.result.text === "function" ? state.result.text() : String(state.result.text || "");
  }

  function renderStep3() {
    const review = byId("slAzScopeReview");
    if (!review) return;
    clear(review);
    const scopes = draftScopes();
    const issues = collectValidationIssues();
    const valBox = byId("slAzScopeValidation");
    if (valBox) {
      clear(valBox);
      valBox.hidden = issues.length === 0;
      if (issues.length > 0) {
        valBox.appendChild(
          el("p", {
            class: "az-scope-validation-head",
            text: t("저장을 진행하려면 아래 누락된 단계를 보완하세요.", "Complete the missing steps below before saving."),
          })
        );
        const ul = el("ul", { class: "az-scope-validation-list" });
        issues.forEach((issue) => {
          const btn = el("button", {
            type: "button",
            class: "cs-btn cs-btn-sm",
            "data-action-surface": "none",
            "data-az-fix-step": String(issue.step),
            text: issue.cta,
          });
          btn.addEventListener("click", () => {
            goTo(issue.step, "back");
            if (issue.step === 2 && issue.subIds && issue.subIds.length > 0) {
              const target = cardOf(issue.subIds[0]);
              if (target) target.scrollIntoView({ block: "nearest" });
            }
          });
          ul.appendChild(
            el("li", { class: "az-scope-validation-item" }, [
              el("div", { class: "az-scope-validation-copy" }, [
                el("strong", { text: issue.title }),
                el("span", { text: issue.detail }),
              ]),
              btn,
            ])
          );
        });
        valBox.appendChild(ul);
      }
    }
    scopes.forEach((scope, index) => {
      const item = scopeItem(scope, "az-scope-review-item", index);
      if (scope.mode === MODE_RG && scope.resourceGroups.length === 0) {
        item.classList.add("is-incomplete");
        const fixBtn = el("button", {
          type: "button",
          class: "cs-btn cs-btn-sm",
          "data-action-surface": "none",
          "data-az-fix-sub": scope.subscriptionId,
          text: t("리소스 그룹 선택", "Select resource groups"),
        });
        fixBtn.addEventListener("click", () => {
          goTo(2, "back");
          const target = cardOf(scope.subscriptionId);
          if (target) target.scrollIntoView({ block: "nearest" });
        });
        item.appendChild(
          el("div", { class: "az-scope-review-missing" }, [
            el("span", { text: t("설정 누락: 리소스 그룹을 1개 이상 선택하거나 구독 전체로 전환하세요.", "Missing: select at least one resource group or switch to Whole subscription.") }),
            fixBtn,
          ])
        );
      }
      review.appendChild(item);
    });
    const total = byId("slAzScopeReviewTotal");
    if (total) {
      total.textContent =
        scopes.length > 0 ? summaryText(scopes, state.autoInclude) : t("선택된 구독 없음", "No subscriptions selected");
    }
    const box = byId("slAzScopeResult");
    const text = byId("slAzScopeResultText");
    if (box && text) {
      box.hidden = !state.result;
      if (state.result) {
        box.setAttribute("data-tone", state.result.tone);
        text.textContent = resultText();
      }
    }
  }

  async function save() {
    if (state.saving) return;
    if (collectValidationIssues().length > 0) {
      state.validationVisited = true;
      renderStepIndicators();
      renderStep3();
      renderFooter();
      return;
    }
    state.saving = true;
    state.result = null;
    renderStep3();
    renderFooter();
    const scopes = draftScopes();
    const result = await fetchJson(API, {
      method: "PUT",
      headers: { "Content-Type": "application/json", "Idempotency-Key": `az-scope-${Date.now()}-${crypto.getRandomValues(new Uint32Array(2)).join("-")}` },
      body: JSON.stringify({ scopes, autoInclude: state.autoInclude }),
    });
    state.saving = false;
    const data = result.data;
    if (result.ok && data && data.persisted === true) {
      state.saved = { status: "ready", scopes: sanitizeScopes(data.scopes), autoInclude: data.auto_include === true };
      state.result = { tone: "ok", done: true, text: () => t("Azure 범위를 저장했습니다.", "Azure scope saved.") + " " + summaryText(state.saved.scopes, state.saved.autoInclude) };
      renderCard();
    } else if (result.ok && data && data.validated === true) {
      state.result = { tone: "warn", done: true, text: () => t("선택은 검증되었지만 저장되지 않았습니다. 이 환경에서는 설정 쓰기가 비활성화되어 있습니다.", "The selection is valid but was not saved. Settings writes are disabled in this environment.") };
    } else {
      const reason = refusalReason(data);
      state.result = { tone: "error", done: false, text: () => failureText(t("저장하지 못했습니다.", "Not saved."), reason) };
    }
    announce(resultText());
    renderStep3();
    renderFooter();
  }

  /* ---------- Dialog shell ---------- */

  function renderFooter() {
    const hint = byId("slAzScopeFootHint");
    const next = byId("slAzScopeNextBtn");
    const back = byId("slAzScopeBackBtn");
    const cancel = byId("slAzScopeCancelBtn");
    if (!hint || !next || !back || !cancel) return;
    const done = Boolean(state.result && state.result.done);
    back.hidden = state.step === 1 || done;
    back.disabled = state.saving;
    cancel.hidden = done;
    let text = "";
    let disabled = false;
    let label = t("다음", "Next");
    if (state.step === 1) {
      disabled = state.draft.size === 0;
      text = disabled ? t("구독을 1개 이상 선택하세요.", "Select at least one subscription.") : t(`구독 ${state.draft.size}개 선택됨`, `${state.draft.size} subscriptions selected`);
    } else if (state.step === 2) {
      const invalid = invalidSubscriptions();
      if (state.draft.size === 0) {
        disabled = true;
        text = t("먼저 1단계에서 구독을 1개 이상 선택하세요.", "Select at least one subscription in step 1 first.");
      } else {
        disabled = invalid.length > 0;
        text = disabled ? t(`리소스 그룹을 선택하지 않은 구독이 ${invalid.length}개 있습니다.`, `${invalid.length} subscriptions have no resource group selected.`) : "";
      }
    } else {
      const issues = collectValidationIssues();
      label = done ? t("완료", "Done") : state.saving ? t("저장 중", "Saving") : t("범위 저장", "Save scope");
      disabled = state.saving || (!done && issues.length > 0);
      text = done
        ? ""
        : issues.length > 0
          ? t("누락된 단계의 설정을 완료해야 저장할 수 있습니다.", "Complete the missing step settings before saving.")
          : t("저장은 관측 범위 기록만 변경하며 Azure 리소스나 권한을 변경하지 않습니다.", "Saving changes only the recorded scope, not Azure resources or access.");
    }
    next.textContent = label;
    next.disabled = disabled;
    hint.textContent = text;
  }

  function renderStepIndicators() {
    const step1Missing = state.draft.size === 0 && (state.step > 1 || state.validationVisited);
    const step2Missing = state.draft.size > 0 && invalidSubscriptions().length > 0 && (state.step > 2 || state.validationVisited);
    document.querySelectorAll("#slAzScopeSteps [data-az-step-ind]").forEach((item) => {
      const index = Number(item.getAttribute("data-az-step-ind"));
      const isCurrent = index === state.step;
      const isInvalid = (index === 1 && step1Missing) || (index === 2 && step2Missing);
      const isDone =
        !isInvalid &&
        ((index === 1 && state.draft.size > 0 && index < state.step) ||
          (index === 2 && state.draft.size > 0 && invalidSubscriptions().length === 0 && index < state.step));
      if (isCurrent) item.setAttribute("aria-current", "step");
      else item.removeAttribute("aria-current");
      item.classList.toggle("is-done", isDone);
      item.classList.toggle("is-invalid", isInvalid);
      if (isInvalid) item.setAttribute("data-az-step-invalid", "true");
      else item.removeAttribute("data-az-step-invalid");
      item.disabled = state.saving;
      const issueBadge = item.querySelector("[data-az-step-issue]");
      if (issueBadge) {
        issueBadge.hidden = !isInvalid;
        issueBadge.textContent = isInvalid ? t("누락", "Missing") : "";
      }
    });
  }

  function render() {
    const dialog = byId("slAzScopeDialog");
    if (!dialog) return;
    dialog.setAttribute("data-az-step", String(state.step));
    renderStepIndicators();
    document.querySelectorAll("#slAzScopeBody [data-az-pane]").forEach((pane) => {
      pane.hidden = Number(pane.getAttribute("data-az-pane")) !== state.step;
    });
    if (state.step === 1) renderStep1();
    else if (state.step === 2) renderStep2();
    else renderStep3();
    renderFooter();
  }

  function goTo(step, direction) {
    const dialog = byId("slAzScopeDialog");
    if (step > 1 && state.draft.size === 0) state.validationVisited = true;
    if (step > 2 && invalidSubscriptions().length > 0) state.validationVisited = true;
    state.step = step;
    state.result = null;
    if (dialog) dialog.setAttribute("data-az-dir", direction);
    render();
    const body = byId("slAzScopeBody");
    if (body) body.scrollTop = 0;
    const title = byId("slAzScopePane" + step + "Title");
    if (title) {
      title.setAttribute("tabindex", "-1");
      title.focus();
      announce(t(`3단계 중 ${step}단계: `, `Step ${step} of 3: `) + title.textContent);
    }
  }

  function openDialog() {
    const modal = byId("slAzScopeModal");
    if (!modal) return;
    state.lastFocus = document.activeElement;
    state.autoInclude = state.saved.autoInclude === true;
    state.draft = new Map(state.saved.scopes.map((s) => [s.subscriptionId, { mode: s.mode, groups: new Set(s.resourceGroups), query: "" }]));
    state.step = 1;
    state.validationVisited = false;
    state.result = null;
    state.saving = false;
    state.subQuery = "";
    state.open = true;
    const search = byId("slAzScopeSubSearch");
    if (search) search.value = "";
    modal.hidden = false;
    render();
    if (state.subs.status === "idle" || state.subs.status === "error") loadSubscriptions();
    (search || byId("slAzScopeDialog"))?.focus();
  }

  function closeDialog() {
    const modal = byId("slAzScopeModal");
    if (!modal || modal.hidden) return;
    modal.hidden = true;
    state.open = false;
    const target = state.lastFocus && document.contains(state.lastFocus) ? state.lastFocus : byId("slAzScopeOpenBtn");
    target?.focus();
  }

  function trapFocus(event) {
    const dialog = byId("slAzScopeDialog");
    if (!dialog) return;
    const focusable = Array.from(dialog.querySelectorAll("button, input, [tabindex='0']")).filter((node) => !node.disabled && !node.closest("[hidden]"));
    if (focusable.length === 0) return;
    const first = focusable[0];
    const last = focusable[focusable.length - 1];
    const active = document.activeElement;
    if (event.shiftKey && (active === first || !dialog.contains(active))) {
      event.preventDefault();
      last.focus();
    } else if (!event.shiftKey && (active === last || !dialog.contains(active))) {
      event.preventDefault();
      first.focus();
    }
  }

  function bind() {
    byId("slAzScopeOpenBtn")?.addEventListener("click", openDialog);
    byId("slAzScopeDetailsBtn")?.addEventListener("click", toggleDetails);
    byId("slAzScopeDisconnectBtn")?.addEventListener("click", askDisconnect);
    byId("slAzScopeDisconnectCancelBtn")?.addEventListener("click", cancelDisconnect);
    byId("slAzScopeDisconnectConfirmBtn")?.addEventListener("click", disconnect);
    window.addEventListener("fdai:locale-change", onLocaleChange);
    // This script can run before the language engine on a load that starts in English.
    window.addEventListener("fdai:i18n-ready", onLocaleChange);
    byId("slAzScopeCloseBtn")?.addEventListener("click", closeDialog);
    byId("slAzScopeCancelBtn")?.addEventListener("click", closeDialog);
    byId("slAzScopeBackBtn")?.addEventListener("click", () => {
      if (state.step > 1 && !state.saving) goTo(state.step - 1, "back");
    });
    byId("slAzScopeNextBtn")?.addEventListener("click", () => {
      if (state.step === 1 && state.draft.size > 0) goTo(2, "forward");
      else if (state.step === 2 && state.draft.size > 0 && invalidSubscriptions().length === 0) goTo(3, "forward");
      else if (state.step === 3 && state.result && state.result.done) closeDialog();
      else if (state.step === 3) save();
    });
    document.querySelectorAll("#slAzScopeSteps [data-az-step-ind]").forEach((btn) => {
      btn.addEventListener("click", () => {
        if (state.saving) return;
        const target = Number(btn.getAttribute("data-az-step-ind"));
        if (!target || target === state.step) return;
        goTo(target, target < state.step ? "back" : "forward");
      });
    });
    byId("slAzScopeAllBtn")?.addEventListener("click", () => {
      Array.from(state.draft.keys()).forEach((subId) => setMode(subId, MODE_ALL));
      announce(t("모든 구독을 구독 전체로 설정했습니다.", "All subscriptions set to whole subscription."));
    });
    byId("slAzScopeAuto")?.addEventListener("change", (event) => {
      state.autoInclude = event.target.checked;
    });
    byId("slAzScopeSubSearch")?.addEventListener("input", (event) => {
      state.subQuery = event.target.value;
      renderStep1();
    });
    document.addEventListener(
      "keydown",
      (event) => {
        if (!state.open) return;
        if (event.key === "Escape") {
          event.preventDefault();
          event.stopImmediatePropagation();
          closeDialog();
        } else if (event.key === "Tab") {
          trapFocus(event);
        }
      },
      true
    );
    registerStaticCatalog();
    applyStaticText();
    hydrateCard();
    hydrateDiscoveryReadiness();
  }

  // 00e-setup-panels.js draws the answer, or the failure with a retry.
  async function hydrateDiscoveryReadiness() {
    if (!byId("slAzReadinessCard")) return;
    const res = await fetchJson("/api/v1/settings/discovery-readiness", { method: "GET" });
    if (res.ok && res.data && Array.isArray(res.data.domains)) window.fdaiSetupPanels.set("readiness", res.data);
    else window.fdaiSetupPanels.fail("readiness", { status: res.status }, hydrateDiscoveryReadiness);
  }

  if (document.readyState === "loading") document.addEventListener("DOMContentLoaded", bind, { once: true });
  else bind();

  window.fdaiSettingsAzureScope = { hydrate: hydrateCard, open: openDialog, openScope, close: closeDialog, disconnect, applyStaticText, staticKeys: () => Object.keys(STATIC_TEXT) };
})();
