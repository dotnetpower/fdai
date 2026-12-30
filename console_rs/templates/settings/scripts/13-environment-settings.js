// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

/* Settings > Runtime environment: change the registered environment variables of the services.
 * A secret can be entered but never read back; the API returns only whether it is saved.
 */
(function () {
  "use strict";

  const ENDPOINT = "/api/v1/settings/environment/variables";
  const PANEL_PATHS = { "settings-azure-scope": "/settings/scope" };
  const state = { payload: null, dirty: new Set(), openGroups: new Set() };

  function t(ko, en) {
    if (window.fdaiV1I18n?.t) return window.fdaiV1I18n.t(ko, en);
    return document.documentElement.lang === "en" ? en : ko;
  }

  function el(tag, className, text) {
    const node = document.createElement(tag);
    if (className) node.className = className;
    if (text != null) node.textContent = String(text);
    return node;
  }

  const byId = (id) => document.getElementById(id);
  const label = (item) => t(item.label_ko, item.label_en) || item.name;
  const isSecret = (item) => item.class === "secret";

  function badge(tone, text) {
    const node = el("span", `cs-status-inline tone-${tone}`);
    node.append(el("span", "cs-dot"), document.createTextNode(text));
    return node;
  }

  function sourceBadge(item) {
    if (item.lock === "locked_by_deployment") return badge("neutral", t("배포 설정이 고정함", "Locked by deployment"));
    if (item.lock === "outbound_off_outside_deployment" && item.saved) {
      return badge("sre", t("저장됨 · 로컬에서는 꺼짐", "Saved · off on a local machine"));
    }
    if (item.lock === "off_on_database_copy") return badge("sre", t("시험용 DB 사본에서는 꺼짐", "Off on a copy of the database"));
    if (item.source === "saved") return badge("live", isSecret(item) ? t("저장됨 (값은 표시하지 않음)", "Saved (value hidden)") : t("저장값 사용", "Uses the saved value"));
    if (item.source === "deployment") return badge("live", isSecret(item) ? t("배포값 있음 (값은 표시하지 않음)", "Set by deployment (value hidden)") : t("배포값 사용", "Uses the deployment value"));
    return badge("neutral", t("설정 안 됨", "Not set"));
  }

  function applyText(item) {
    if (item.apply === "restart") return t("서비스를 다시 시작하면 적용", "Applies after a service restart");
    const seconds = state.payload?.refresh_seconds ?? 30;
    return t(`${seconds}초 안에 적용`, `Applies within ${seconds} seconds`);
  }

  function serviceText(item) {
    const names = { console: t("콘솔", "Console"), core: t("코어", "Core"), operator: t("운영 API", "Operator API") };
    return (item.services || []).map((id) => names[id] || id).join(", ");
  }

  function onOff(value) {
    return ["1", "true", "on", "yes"].includes(String(value).toLowerCase()) ? t("켜짐", "On") : t("꺼짐", "Off");
  }

  function optionText(value) {
    const names = {
      auto: t("자동", "Automatic"),
      rich: t("표가 있는 서식", "With tables"),
      basic: t("기본 서식", "Basic"),
      anywhere: t("어디서나 열림", "Opens anywhere"),
      private: t("사내망이나 VPN에서만 열림", "Company network or VPN only"),
    };
    return names[value] || value;
  }

  function fallbackText(item) {
    const show = (value) => (item.kind === "bool" ? onOff(value) : item.kind === "enum" ? optionText(value) : value);
    if (item.deployment_value) return t(`배포값: ${show(item.deployment_value)}`, `Deployment: ${show(item.deployment_value)}`);
    if (item.default) return t(`기본값: ${show(item.default)}`, `Default: ${show(item.default)}`);
    return t("값 없음", "No value");
  }

  function buildControl(item) {
    let control;
    if (item.kind === "bool" || item.kind === "enum") {
      control = el("select", "cs-select");
      const options = item.kind === "bool" ? [["1", t("켜짐", "On")], ["0", t("꺼짐", "Off")]] : (item.options || []).map((o) => [o, optionText(o)]);
      for (const [value, text] of [["", fallbackText(item)], ...options]) {
        const option = el("option", "", text);
        option.value = value;
        control.append(option);
      }
      const saved = item.saved_value ?? "";
      control.value = item.kind === "bool" && saved !== "" ? (["1", "true", "on", "yes"].includes(saved.toLowerCase()) ? "1" : "0") : saved;
    } else if (item.kind === "json_object") {
      control = el("textarea", "sl-textarea");
      control.rows = 3;
      control.value = item.saved_value ?? "";
      control.placeholder = fallbackText(item);
    } else {
      control = el("input", "cs-input");
      control.type = isSecret(item) ? "password" : item.kind === "int" ? "number" : "text";
      if (item.kind === "int") {
        if (item.min != null) control.min = item.min;
        if (item.max != null) control.max = item.max;
      }
      control.autocomplete = isSecret(item) ? "new-password" : "off";
      control.spellcheck = false;
      control.value = isSecret(item) ? "" : item.saved_value ?? "";
      control.placeholder = isSecret(item) ? t("새 값 입력", "Enter a new value") : fallbackText(item);
    }
    control.setAttribute("aria-label", label(item));
    control.dataset.initial = control.value;
    return control;
  }

  function errorText(res) {
    if (res.status === 401 || res.status === 403) {
      return t("소유자(Owner) 권한으로 로그인해야 저장할 수 있습니다.", "Sign in with the Owner role to save.");
    }
    const data = res.data || {};
    return t(data.message_ko, data.message_en) || t("저장하지 못했습니다. 연결을 확인한 뒤 다시 시도하세요.", "Not saved. Check the connection and try again.");
  }

  async function send(body) {
    try {
      const resp = await fetch(ENDPOINT, {
        method: "PATCH",
        headers: { Accept: "application/json", "Content-Type": "application/json" },
        body: JSON.stringify(body)
      });
      return { ok: resp.ok, status: resp.status, data: await resp.json().catch(() => null) };
    } catch (_err) {
      return { ok: false, status: 0, data: null };
    }
  }

  function buildRow(item) {
    const row = el("div", "settings-row sl-envvar-row");
    row.dataset.slItemId = `env:${item.name}`;
    const about = el("div", "sl-envvar-about");
    const title = el("div", "sl-envvar-title");
    title.append(el("strong", "", label(item)), sourceBadge(item));
    about.append(title);
    const help = t(item.help_ko, item.help_en);
    if (help) about.append(el("div", "wb-item-sub", help));
    const meta = el("div", "wb-item-sub");
    meta.append(el("code", "cell-mono", item.name), document.createTextNode(` · ${applyText(item)} · ${serviceText(item)}`));
    const result = el("div", "wb-item-sub");
    result.setAttribute("role", "status");
    about.append(meta, result);

    const control = buildControl(item);
    const save = el("button", "cs-btn cs-btn-sm cs-btn-accent", t("저장", "Save"));
    const reset = el("button", "cs-btn cs-btn-sm", isSecret(item) ? t("저장한 값 지우기", "Clear saved value") : t("저장값 지우기", "Clear saved value"));
    save.type = reset.type = "button";
    save.dataset.actionRisk = reset.dataset.actionRisk = "write";
    const locked = !state.payload.writable || item.lock === "locked_by_deployment"
      || (isSecret(item) && Boolean(state.payload.secret_store?.error));
    control.disabled = locked;
    reset.disabled = locked;
    reset.hidden = !item.saved;
    save.disabled = true;
    const actions = el("div", "sl-envvar-actions");
    actions.append(control, save, reset);
    row.append(about, actions);

    const markDirty = () => {
      const dirty = control.value !== control.dataset.initial;
      save.disabled = locked || !dirty;
      if (dirty) state.dirty.add(item.name);
      else state.dirty.delete(item.name);
    };
    control.addEventListener("input", markDirty);
    control.addEventListener("change", markDirty);

    const submit = async (value) => {
      control.disabled = save.disabled = reset.disabled = true;
      result.classList.remove("sl-hint-err");
      result.textContent = t("저장 중...", "Saving...");
      const res = await send({ name: item.name, value });
      if (isSecret(item)) control.value = "";
      if (!res.ok) {
        control.disabled = reset.disabled = false;
        result.classList.add("sl-hint-err");
        result.textContent = errorText(res);
        markDirty();
        return;
      }
      state.dirty.delete(item.name);
      const fresh = await load();
      const updated = fresh?.settings.find((s) => s.name === item.name) || item;
      const next = buildRow(updated);
      row.replaceWith(next);
      const note = next.querySelector('[role="status"]');
      note.textContent = `${value === null ? t("저장값을 지웠습니다.", "Cleared the saved value.") : t("저장했습니다.", "Saved.")} ${applyText(updated)}.`;
      renderSummary();
    };
    save.addEventListener("click", () => submit(control.value.trim() === "" ? null : control.value));
    reset.addEventListener("click", () => submit(null));
    return row;
  }

  function matches(item, query) {
    if (!query) return true;
    return [item.name, item.label_ko, item.label_en, item.help_ko, item.help_en].some((s) => String(s || "").toLowerCase().includes(query));
  }

  function buildGroup(group, items, open) {
    const box = el("details", "cs-disclosure");
    box.open = open || state.openGroups.has(group.id);
    const saved = items.filter((item) => item.saved).length;
    const summary = el("summary");
    summary.append(
      el("span", "", t(group.label_ko, group.label_en)),
      el("span", "disc-meta", saved ? t(`${items.length}개 · 저장됨 ${saved}개`, `${items.length} items · ${saved} saved`) : t(`${items.length}개`, `${items.length} items`))
    );
    const body = el("div", "disc-body");
    // Build the rows only when the group opens; there are more than a hundred of them.
    const fill = () => {
      if (!body.childElementCount) body.append(...items.map(buildRow));
    };
    if (box.open) fill();
    box.addEventListener("toggle", () => {
      if (box.open) {
        state.openGroups.add(group.id);
        fill();
      } else state.openGroups.delete(group.id);
    });
    box.append(summary, body);
    return box;
  }

  function buildStatusGroup(query) {
    const items = (state.payload.status || []).filter((item) => matches(item, query));
    const managed = (state.payload.managed || []).filter((item) => matches(item, query));
    if (!items.length && !managed.length) return null;
    const box = el("details", "cs-disclosure");
    box.open = Boolean(query);
    const summary = el("summary");
    summary.append(
      el("span", "", t("배포할 때만 바꾸는 값 · 다른 화면에서 바꾸는 값", "Values set at deployment or on another screen")),
      el("span", "disc-meta", t(`${items.length + managed.length}개 · 조회만 가능`, `${items.length + managed.length} items · read only`))
    );
    const body = el("div", "disc-body");
    for (const item of items) {
      const line = el("div", "insp-kv insp-kv-wrap");
      line.append(el("code", "cell-mono", item.name), el("strong", "", item.value ?? t("설정 안 됨", "Not set")));
      body.append(line);
    }
    for (const item of managed) {
      const line = el("div", "insp-kv insp-kv-wrap");
      const link = el("a", "", t("해당 설정 화면 열기", "Open its settings screen"));
      link.href = PANEL_PATHS[item.panel] || `/settings/${String(item.panel).replace(/^settings-/, "")}`;
      line.append(el("code", "cell-mono", item.name), link);
      body.append(line);
    }
    box.append(summary, body);
    return box;
  }

  function renderSummary() {
    const { settings, writable, deployed, secret_store: store } = state.payload;
    const parts = [t(`변경 가능 ${settings.length}개`, `${settings.length} settings`), t(`저장됨 ${settings.filter((s) => s.saved).length}개`, `${settings.filter((s) => s.saved).length} saved`)];
    byId("slEnvVarSummary").textContent = parts.join(" · ");
    const notes = [];
    if (state.payload.measurement_status !== "measured") {
      notes.push(t("데이터베이스에 연결하지 못해 저장된 값을 확인할 수 없습니다.", "The database is not connected, so saved values are unknown."));
    } else if (!writable) {
      notes.push(t("이 콘솔은 조회 전용이라 저장할 수 없습니다.", "This console is read only, so nothing can be saved."));
    }
    if (store?.error) notes.push(t(store.error.message_ko, store.error.message_en));
    if (!deployed) {
      notes.push(t(
        "로컬 실행 환경에서는 저장값으로 외부 전송이나 AI 호출을 새로 켤 수 없습니다. 끄는 것은 됩니다.",
        "On a local machine, a saved value cannot turn on external sending or AI calls. It can turn them off."
      ));
    }
    byId("slEnvVarNotes").replaceChildren(...notes.map((text) => el("div", "wb-item-sub", text)));
  }

  function render() {
    const list = byId("slEnvVarList");
    if (!list || !state.payload) return;
    state.dirty.clear();
    const query = (byId("slEnvVarSearch")?.value || "").trim().toLowerCase();
    const advanced = byId("slEnvVarAdvanced")?.checked || Boolean(query);
    const nodes = [];
    for (const group of state.payload.groups) {
      const items = state.payload.settings.filter((s) => s.group === group.id && (advanced || !s.advanced || s.saved) && matches(s, query));
      if (items.length) nodes.push(buildGroup(group, items, Boolean(query)));
    }
    const status = buildStatusGroup(query);
    if (status) nodes.push(status);
    if (!nodes.length) nodes.push(el("div", "wb-item-sub", t("검색어와 맞는 항목이 없습니다.", "Nothing matches the search.")));
    list.replaceChildren(...nodes);
    renderSummary();
  }

  async function load(signal) {
    try {
      const resp = await fetch(ENDPOINT, { headers: { Accept: "application/json" }, signal });
      if (!resp.ok) return null;
      state.payload = await resp.json();
      return state.payload;
    } catch (_err) {
      return null;
    }
  }

  async function hydrate(opts) {
    if (!byId("slEnvVarList")) return;
    // A refresh must not throw away what the operator is typing.
    if (opts?.fromPulse && (state.dirty.size || byId("slEnvVarList").contains(document.activeElement))) return;
    const payload = await load(opts?.signal);
    if (payload) {
      if (!state.dirty.size) render();
    } else if (!opts?.signal?.aborted && !state.payload) {
      byId("slEnvVarSummary").textContent = t("설정 목록을 불러오지 못했습니다.", "The settings could not be loaded.");
    }
  }

  let searchTimer = 0;
  byId("slEnvVarSearch")?.addEventListener("input", () => {
    window.clearTimeout(searchTimer);
    searchTimer = window.setTimeout(render, 150);
  });
  byId("slEnvVarAdvanced")?.addEventListener("change", render);
  window.addEventListener("fdai:locale-change", () => {
    if (!state.dirty.size) render();
  });

  window.fdaiSettingsEnvironmentVariables = { hydrate };
})();
