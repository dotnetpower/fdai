(() => {
  "use strict";
  const box = document.getElementById("ls");
  const KEEP = "fdai-log-setup";
  const LOGIN = "https://login.microsoftonline.com/";
  const ARM = "https://management.azure.com";
  const esc = v => String(v ?? "").replace(/[&<>"']/g, c => `&#${c.charCodeAt(0)};`);

  // Microsoft sends the person back to this address, so what they were doing is kept in the tab.
  const answer = new URLSearchParams(location.hash.slice(1));
  const cameBack = answer.has("code") || answer.has("error");
  let kept = {};
  try { kept = cameBack ? JSON.parse(sessionStorage.getItem(KEEP) || "{}") : {}; } catch { kept = {}; }
  sessionStorage.removeItem(KEEP);
  const asked = new URLSearchParams(location.search);
  const item = (kept.item || asked.get("item")) === "resources" ? "resources" : "entra";
  const undoing = kept.undo ?? asked.get("do") === "undo";
  const language = kept.language || asked.get("lang") || "";
  const homeAddress = `/setup/logs?item=${item}${undoing ? "&do=undo" : ""}${language ? `&lang=${encodeURIComponent(language)}` : ""}`;
  if (cameBack) history.replaceState(null, "", homeAddress);

  const saved = name => { try { return localStorage.getItem(name); } catch { return null; } };
  const english = (language || saved("fdai-lang") || navigator.language || "").toLowerCase().startsWith("en");
  const T = (ko, en) => (english ? en : ko);
  document.documentElement.lang = english ? "en" : "ko";
  if (saved("fdai-mockup-theme") === "dark") document.documentElement.dataset.theme = "dark";

  const TITLE = item === "entra"
    ? T("로그인 · 관리자 기록 받기", "Receive sign-in and admin logs")
    : T("앱 · Key Vault · AI 서비스 기록 받기", "Receive app, Key Vault and AI service logs");
  document.title = `${TITLE} · FDAI`;
  const GROUP = {
    audit: [T("관리자 기록", "Admin activity"), T("관리자 역할 부여, MFA 수단 등록, 앱 자격 증명 변경. 무료 버전에서도 받습니다.", "Admin role grants, MFA method changes, app credential changes. Works with the free edition.")],
    sign_in: [T("로그인 기록", "Sign-ins"), T("사람, 앱, 관리 ID의 로그인. Entra ID P1 이상이 필요합니다.", "Sign-ins of people, apps and managed identities. Needs Entra ID P1 or higher.")],
    risk: [T("위험 사용자와 위험 이벤트", "Risky users and risk events"), T("Microsoft가 위험하다고 판단한 계정. Entra ID P2가 필요합니다.", "Accounts that Microsoft rates as risky. Needs Entra ID P2.")],
  };
  const KIND = {
    entra: T("테넌트 전체", "Whole tenant"),
    "microsoft.web/sites": T("앱", "App"),
    "microsoft.keyvault/vaults": "Key Vault",
    "microsoft.cognitiveservices/accounts": T("AI 서비스", "AI service"),
  };
  const ROLE = item === "entra"
    ? T("Entra 보안 관리자, 그리고 작업 영역의 Log Analytics 기여자", "Security Administrator in Entra, and Log Analytics Contributor on the workspace")
    : T("구독의 모니터링 기여자, 그리고 작업 영역의 Log Analytics 기여자", "Monitoring Contributor on the subscription, and Log Analytics Contributor on the workspace");

  let plan = null;
  let token = "";
  let account = "";
  let states = [];
  let workspace = 0;
  const left = new Set(kept.left || []);

  const say = (code, status) => ({
    writes_disabled: T("이 콘솔은 저장이 꺼져 있습니다. 바꾼 사람을 기록할 수 없어 아무것도 바꾸지 않았습니다.", "Saving is turned off in this Console. The change cannot be recorded, so nothing was changed."),
    log_setup_not_recorded: T("바꾸는 사람을 기록하지 못해 아무것도 바꾸지 않았습니다.", "The change could not be recorded, so nothing was changed."),
    azure_cli_not_signed_in: T("이 컴퓨터의 Azure CLI에 로그인되어 있지 않습니다. az login을 실행한 뒤 다시 여세요.", "The Azure CLI on this computer is not signed in. Run az login and open this page again."),
    azure_not_reached: T("Azure에 연결하지 못했습니다. 네트워크를 확인하고 다시 시도하세요.", "Azure was not reached. Check the network and try again."),
    access_denied: T("Microsoft 로그인에서 권한을 허용하지 않았습니다. 바뀐 것은 없습니다.", "The permission was not granted in the Microsoft sign-in. Nothing was changed."),
    needs_consent: T("회사 정책이 이 로그인 앱의 Azure 접근을 막고 있습니다. Entra 관리자의 동의를 받거나 아래 명령을 쓰세요.", "A company policy blocks Azure access for this sign-in app. Ask an Entra administrator for consent, or use the command below."),
    no_role: T(`이 계정에는 필요한 역할이 없습니다. 바뀐 것은 없습니다. 필요한 역할: ${ROLE}`, `This account does not have the needed role. Nothing was changed. Needed: ${ROLE}`),
    no_licence: T("이 테넌트의 라이선스로는 고른 기록 중 일부를 받을 수 없습니다. 관리자 기록만 골라 다시 시도하세요.", "The licence of this tenant does not cover all selected logs. Select only admin activity and try again."),
  })[code] || (status === 401 || code === "operator_role_required"
    ? T("콘솔에 로그인한 기여자 이상만 할 수 있습니다.", "Only a signed-in Contributor or higher can do this.")
    : T(`처리하지 못했습니다. (${code})`, `This did not work. (${code})`));

  class Stop extends Error {
    constructor(code, status) { super(say(code, status)); this.code = code; }
  }

  async function own(path, body) {
    const options = body ? { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify(body) } : {};
    const response = await fetch(`/api/v1/settings/logs/${item}${path}`, options).catch(() => null);
    const data = response ? await response.json().catch(() => ({})) : {};
    if (!response?.ok) throw new Stop(data.error?.code || data.error || "console_not_reached", response?.status);
    return data;
  }

  // The answer of Azure as { status, body }.
  async function azure(method, path, body) {
    if (plan.cli_sign_in) return own("/azure", { method, path, body: body || null });
    const response = await fetch(`${ARM}${path}?api-version=${plan.api_version}`, {
      method, body: body ? JSON.stringify(body) : undefined,
      headers: { authorization: `Bearer ${token}`, "content-type": "application/json" },
    }).catch(() => { throw new Stop("azure_not_reached"); });
    return { status: response.status, body: await response.json().catch(() => null) };
  }

  const base64url = bytes => btoa(String.fromCharCode(...new Uint8Array(bytes))).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
  const secureToken = () => base64url(crypto.getRandomValues(new Uint8Array(32)));
  const returnAddress = () => `${location.origin}/setup/logs`;

  async function signIn() {
    const verifier = secureToken();
    const state = secureToken();
    const challenge = base64url(await crypto.subtle.digest("SHA-256", new TextEncoder().encode(verifier)));
    sessionStorage.setItem(KEEP, JSON.stringify({ item, undo: undoing, language, verifier, state, left: [...left], workspace }));
    location.assign(`${LOGIN}${plan.sign_in.tenant_id}/oauth2/v2.0/authorize?${new URLSearchParams({
      client_id: plan.sign_in.client_id, response_type: "code", response_mode: "fragment",
      redirect_uri: returnAddress(), scope: `${ARM}/user_impersonation openid profile`,
      state, code_challenge: challenge, code_challenge_method: "S256", prompt: "select_account",
    })}`);
  }

  async function finishSignIn() {
    if (!kept.state || answer.get("state") !== kept.state) throw new Stop("sign_in_not_started_here");
    if (answer.has("error")) {
      const text = answer.get("error_description") || "";
      const consent = answer.get("error") === "consent_required" || /AADSTS(65001|90094|90095)/.test(text);
      throw new Stop(consent ? "needs_consent" : answer.get("error"));
    }
    const response = await fetch(`${LOGIN}${plan.sign_in.tenant_id}/oauth2/v2.0/token`, {
      method: "POST",
      body: new URLSearchParams({
        client_id: plan.sign_in.client_id, grant_type: "authorization_code", code: answer.get("code"),
        redirect_uri: returnAddress(), code_verifier: kept.verifier, scope: `${ARM}/user_impersonation openid profile`,
      }),
    }).catch(() => { throw new Stop("azure_not_reached"); });
    const data = await response.json().catch(() => ({}));
    if (!data.access_token) throw new Stop(data.error || "sign_in_failed");
    token = data.access_token;
    try {
      const part = data.id_token.split(".")[1].replace(/-/g, "+").replace(/_/g, "/");
      account = JSON.parse(new TextDecoder().decode(Uint8Array.from(atob(part), c => c.charCodeAt(0)))).preferred_username || "";
    } catch { account = ""; }
  }

  const place = () => plan.workspaces[workspace] || plan.workspaces[0];
  const same = (a, b) => String(a || "").toLowerCase() === String(b || "").toLowerCase();
  const enabled = setting => (setting.properties?.logs || []).filter(l => l.enabled && l.category).map(l => l.category);

  function wanted(target) {
    return plan.groups.filter(g => (item === "entra" ? !left.has(g.name) : g.name === target.kind)).flatMap(g => g.categories);
  }

  // What is on already, what is missing, and which name is free. Settings of others are only read.
  async function inspect(target) {
    const list = await azure("GET", target.path);
    if (list.status === 401 || list.status === 403) return { target, problem: "no_role" };
    if (list.status !== 200) return { target, problem: `azure_${list.status}` };
    const all = list.body?.value || [];
    const here = all.filter(s => same(s.properties?.workspaceId, place().id));
    const ours = here.find(s => s.name.toLowerCase().startsWith(plan.setting_name));
    const others = here.filter(s => s !== ours).flatMap(enabled);
    const mine = ours ? enabled(ours) : [];
    let need = wanted(target).filter(c => !others.some(o => same(o, c)));
    if (item === "resources" && need.length) {
      const known = await azure("GET", `${target.path}Categories`);
      const names = (known.body?.value || []).map(c => c.name);
      if (known.status === 200) need = need.filter(c => names.some(n => same(n, c)));
    }
    const name = ours?.name
      || (all.some(s => same(s.name, plan.setting_name)) ? `${plan.setting_name}-${place().customer_id.slice(0, 8)}` : plan.setting_name);
    return { target, name, ours: !!ours, mine, other: others.length > 0, missing: need.filter(c => !mine.some(m => same(m, c))) };
  }

  async function each(list, work) {
    const results = [];
    const queue = list.map((value, index) => [value, index]);
    const worker = async () => {
      for (let next = queue.shift(); next; next = queue.shift()) results[next[1]] = await work(next[0], next[1]);
    };
    await Promise.all(Array.from({ length: 4 }, worker));
    return results;
  }

  const refused = result => {
    const code = result.body?.error?.code || result.body?.code || "";
    const text = result.body?.error?.message || result.body?.message || "";
    if (/licen[cs]e|premium/i.test(`${code} ${text}`)) return "no_licence";
    return result.status === 401 || result.status === 403 ? "no_role" : code || `azure_${result.status}`;
  };

  const settingBody = (state) => ({
    properties: {
      workspaceId: place().id,
      logs: [...state.mine, ...state.missing].map(category => ({ category, enabled: true })),
    },
  });

  async function turnOn(state) {
    const path = `${state.target.path}/${state.name}`;
    const put = await azure("PUT", path, settingBody(state));
    if (put.status >= 300) return refused(put);
    const after = await azure("GET", path);
    const on = after.status === 200 ? enabled(after.body) : [];
    return state.missing.every(c => on.some(o => same(o, c))) ? "" : "not_confirmed";
  }

  async function turnOff(state) {
    const gone = await azure("DELETE", `${state.target.path}/${state.name}`);
    return gone.status < 300 || gone.status === 404 ? "" : refused(gone);
  }

  const channel = window.BroadcastChannel ? new BroadcastChannel(KEEP) : null;
  const tell = phase => channel?.postMessage({ item, phase });
  const record = (phase, changed, failed) =>
    own("/record", { phase, workspace: place().id, account, changed, failed });

  function command() {
    const cats = plan.groups.filter(g => !left.has(g.name)).flatMap(g => g.categories);
    const body = { properties: { workspaceId: place().id, logs: cats.map(category => ({ category, enabled: true })) } };
    const url = `"${ARM}${plan.targets[0].path}/${plan.setting_name}?api-version=${plan.api_version}"`;
    return {
      on: `az rest --method put --url ${url} --headers "Content-Type=application/json" --body '${JSON.stringify(body)}'`,
      off: `az rest --method delete --url ${url}`,
    };
  }

  const button = (act, text, main) => `<button type="button" data-act="${act}"${main ? ' class="main"' : ""}>${esc(text)}</button>`;
  const note = (text, tone = "") => `<div class="ls-note ${tone}" role="status">${esc(text)}</div>`;
  const commandPart = () => {
    if (item !== "entra" || !plan?.workspaces.length) return "";
    const text = undoing ? command().off : command().on;
    return `<details><summary>${T("콘솔 대신 명령으로 하기", "Use a command instead of the Console")}</summary><pre>${esc(text)}</pre>
      <button type="button" class="ls-copy" data-act="copy">${T("복사", "Copy")}</button></details>`;
  };
  // fdai-ignore: fdai.js.inner-html reason=every caller escapes its values with esc
  const show = html => { box.innerHTML = `<h1>${esc(undoing ? T(`${TITLE} 되돌리기`, `Undo: ${TITLE}`) : TITLE)}</h1>${html}`; };

  function facts() {
    const cost = T(`Log Analytics 저장 요금. ${item === "entra" ? "기록 1건이 약 2~4 KB라서 로그인이 많을수록 늘어납니다." : "요청이 많은 앱과 AI 서비스일수록 늘어납니다."}`,
      `Log Analytics storage. ${item === "entra" ? "One record is about 2 to 4 KB, so it grows with the number of sign-ins." : "It grows with the requests of the apps and AI services."}`);
    return `<h2>${T("알아 둘 것", "Good to know")}</h2><dl class="ls-facts">
      <dt>${T("필요한 역할", "Needed role")}</dt><dd>${esc(ROLE)}</dd>
      <dt>${T("받는 곳", "Sent to")}</dt><dd>${esc(place().name)}</dd>
      <dt>${T("비용", "Cost")}</dt><dd>${esc(cost)}</dd>
      <dt>${T("되돌리기", "Undo")}</dt><dd>${T("FDAI가 만든 설정만 지웁니다. 이미 쌓인 기록은 보존 기간까지 남습니다.", "Only the setting that FDAI made is deleted. Stored logs stay until their retention ends.")}</dd></dl>`;
  }

  function choices(locked) {
    if (item !== "entra") return "";
    return `<h2>${T("받을 기록", "Logs to receive")}</h2><div class="ls-card">${plan.groups.map(g => `<label class="ls-line">
      <input type="checkbox" data-group="${g.name}"${left.has(g.name) ? "" : " checked"}${locked ? " disabled" : ""}>
      <span>${esc(GROUP[g.name][0])}<small>${esc(GROUP[g.name][1])}</small></span></label>`).join("")}</div>`;
  }

  function places() {
    if (plan.workspaces.length < 2) return "";
    return `<h2>${T("받는 곳", "Send to")}</h2><select data-place aria-label="${T("받는 곳", "Send to")}">${plan.workspaces.map((w, i) =>
      `<option value="${i}"${i === workspace ? " selected" : ""}>${esc(w.name)}</option>`).join("")}</select>`;
  }

  function first(problem) {
    const what = undoing
      ? T("FDAI가 만든 진단 설정을 지웁니다. 다른 설정은 그대로 둡니다. 지우면 이 기록이 필요한 탐지가 멈춥니다.", "This deletes the diagnostic settings that FDAI made and keeps all others. Detections that need these logs will stop.")
      : item === "entra"
        ? T("Microsoft Entra의 기록을 FDAI가 읽는 작업 영역으로 보냅니다. 이미 있는 설정은 바꾸지 않습니다.", "This sends the logs of Microsoft Entra to the workspace that FDAI reads. Existing settings are not changed.")
        : T("기록이 꺼진 리소스에 진단 설정을 하나씩 만듭니다. 리소스를 다시 시작하지 않고, 이미 있는 설정은 바꾸지 않습니다.", "This adds one diagnostic setting to each resource without logs. Nothing restarts, and existing settings are not changed.");
    show(`<p>${esc(what)}</p>${problem ? note(problem, "bad") : ""}${undoing ? "" : choices()}${places()}${facts()}
      <div class="ls-acts">${plan.cli_sign_in
        ? button("check", T("지금 상태 확인", "Check the current state"), true)
        : button("sign", T("Microsoft로 로그인", "Sign in to Microsoft"), true)}</div>
      <p>${plan.cli_sign_in
        ? T("이 컴퓨터에서 az login으로 로그인한 계정을 씁니다. 켜기 전에 바뀌는 내용을 먼저 보여 줍니다.", "This uses the account of az login on this computer. You see the changes before anything is turned on.")
        : T("로그인만으로는 아무것도 바뀌지 않습니다. 로그인 정보는 이 창에만 있고 FDAI에 저장되지 않습니다.", "Signing in changes nothing. Your sign-in stays in this window and is not stored in FDAI.")}</p>${commandPart()}`);
  }

  const stateText = s => {
    if (s.problem) return ["bad", say(s.problem).split(". ")[0].slice(0, 60)];
    if (undoing) return s.ours ? ["", T("지울 설정", "Will be deleted")] : ["ok", T("지울 것 없음", "Nothing to delete")];
    if (s.missing.length) return ["", s.ours ? T(`${s.missing.length}종 추가`, `${s.missing.length} logs added`) : T("새로 만듦", "New")];
    return s.mine.length || s.other ? ["ok", T("이미 켜져 있음", "Already on")] : ["", T("받을 기록 없음", "No such logs")];
  };
  const lines = () => `<div class="ls-card">${states.map(s => {
    const [tone, text] = stateText(s);
    const detail = s.problem ? "" : undoing ? s.name : s.missing.join(", ");
    return `<div class="ls-line"><span>${esc(s.target.name)}<small>${esc([KIND[s.target.kind], detail].filter(Boolean).join(" · "))}</small></span><em class="${tone}">${esc(text)}</em></div>`;
  }).join("")}</div>`;
  const work = () => states.filter(s => !s.problem && (undoing ? s.ours : s.missing.length));

  async function check() {
    show(`<p>${T("지금 설정을 읽고 있습니다.", "Reading the current settings.")}</p>`);
    states = await each(plan.targets, inspect);
    preview();
  }

  function preview() {
    const todo = work();
    const blocked = states.filter(s => s.problem);
    if (blocked.length === states.length && states.length) return first(say(blocked[0].problem));
    const lead = !todo.length
      ? undoing ? T("FDAI가 만든 설정이 없습니다. 지울 것이 없습니다.", "FDAI made no setting here. There is nothing to delete.")
        : T("이미 모두 켜져 있습니다. 바꿀 것이 없습니다.", "Everything is on already. There is nothing to change.")
      : undoing ? T(`설정 ${todo.length}개를 지웁니다.`, `${todo.length} setting(s) will be deleted.`)
        : T(`설정 ${todo.length}개를 만들거나 보탭니다. 아직 아무것도 바뀌지 않았습니다.`, `${todo.length} setting(s) will be created or extended. Nothing has changed yet.`);
    const cut = plan.target_total > plan.targets.length
      ? note(T(`리소스 ${plan.target_total}개 중 ${plan.targets.length}개를 먼저 보여 줍니다. 끝난 뒤 다시 열면 이어서 합니다.`, `Showing ${plan.targets.length} of ${plan.target_total} resources.`)) : "";
    show(`<p>${esc(lead)}</p>${account ? `<p>${T("로그인한 계정", "Signed in as")}: ${esc(account)}</p>` : ""}${cut}
      <h2>${T("바뀌는 내용", "What changes")}</h2>${lines()}${undoing || !todo.length ? "" : facts()}
      <div class="ls-acts">${todo.length ? button("go", undoing ? T("설정 지우기", "Delete the settings") : T("켜기", "Turn on"), true) : ""}
      ${button("close", todo.length ? T("취소", "Cancel") : T("닫기", "Close"))}</div>`);
  }

  async function go() {
    const todo = work();
    show(`<p>${T("먼저 누가 바꾸는지 기록합니다.", "Recording who makes the change.")}</p>`);
    await record(undoing ? "undo_started" : "started", 0, 0);
    let done = 0;
    const problems = await each(todo, async state => {
      const problem = await (undoing ? turnOff(state) : turnOn(state)).catch(e => e.code || "failed");
      done += 1;
      show(`<p>${T(`${todo.length}개 중 ${done}개를 끝냈습니다. 창을 닫지 마세요.`, `${done} of ${todo.length} done. Keep this window open.`)}</p>`);
      return problem;
    });
    const failed = problems.filter(Boolean);
    const changed = todo.length - failed.length;
    const phase = !changed ? "failed" : undoing ? "undone" : "applied";
    const noted = await record(phase, changed, failed.length).then(() => true, () => false);
    tell(phase);
    const unsaved = noted ? "" : note(T("Azure 설정은 바뀌었지만 결과를 FDAI에 기록하지 못했습니다. 시작 기록은 남아 있습니다.", "Azure was changed, but FDAI could not record the result. The start is recorded."), "bad");
    if (!changed) {
      show(`${note(say(failed[0]), "bad")}${unsaved}<div class="ls-acts">${button("back", T("돌아가기", "Back"), true)}</div>${commandPart()}`);
      return;
    }
    const some = failed.length ? note(T(`${failed.length}개는 바꾸지 못했습니다. `, `${failed.length} could not be changed. `) + say(failed[0]), "bad") : "";
    show(`${note(undoing
      ? T(`설정 ${changed}개를 지웠습니다.`, `${changed} setting(s) deleted.`)
      : T(`설정 ${changed}개를 켜고 Azure에서 다시 읽어 확인했습니다.`, `${changed} setting(s) turned on and read back from Azure.`), "ok")}${some}${unsaved}
      <p>${undoing ? T("새 기록은 더 들어오지 않습니다.", "No new logs will arrive.")
        : T("첫 기록은 보통 몇십 분 안에 들어오고, Entra 기록은 최대 3일까지 걸릴 수 있습니다. 들어오면 필수 관제의 상태가 저절로 바뀝니다.", "The first logs usually arrive within the hour. Entra logs can take up to three days. The monitoring status then changes by itself.")}</p>
      <div class="ls-acts">${button("close", T("닫기", "Close"), true)}</div>`);
  }

  const ACT = {
    sign: signIn, check, go,
    back: () => first(),
    close: () => { window.close(); if (!window.closed) location.assign("/governance/rules?tab=watch"); },
    copy: async (el) => {
      await navigator.clipboard.writeText(undoing ? command().off : command().on);
      el.textContent = T("복사했습니다", "Copied");
    },
  };
  box.addEventListener("click", async event => {
    const el = event.target.closest("[data-act]");
    if (!el || el.disabled) return;
    if (el.dataset.act !== "copy") el.disabled = true;
    try { await ACT[el.dataset.act](el); } catch (error) { plan ? first(error.message) : show(note(error.message, "bad")); }
  });
  box.addEventListener("change", event => {
    const { group } = event.target.dataset;
    if (group) event.target.checked ? left.delete(group) : left.add(group);
    if ("place" in event.target.dataset) workspace = Number(event.target.value);
    if (left.size === plan.groups.length && item === "entra") { left.delete("audit"); }
    first();
    box.querySelector(group ? `[data-group="${group}"]` : "[data-place]")?.focus();
  });

  (async () => {
    show(`<p>${T("설정을 읽고 있습니다.", "Reading the setup.")}</p>`);
    try {
      plan = await own("");
      if (!plan.workspaces.length) {
        show(note(plan.workspace_configured
          ? T("FDAI가 읽는 작업 영역을 리소스 목록에서 찾지 못했습니다. 관제 범위에 그 구독이 있는지 확인하세요.", "The workspace that FDAI reads is not in the resource list. Check that its subscription is monitored.")
          : T("기록을 받을 Log Analytics 작업 영역이 아직 정해지지 않았습니다. 환경 설정에서 먼저 정하세요.", "No Log Analytics workspace is set yet. Set it in the environment settings first."), "bad"));
        return;
      }
      if (!plan.targets.length) { show(note(T("해당하는 리소스가 없습니다.", "There is no such resource."))); return; }
      workspace = Math.min(Number(kept.workspace) || 0, plan.workspaces.length - 1);
      if (!plan.may_change) {
        show(note(T("콘솔에 로그인한 기여자 이상만 켤 수 있습니다.", "Only a signed-in Contributor or higher can turn this on."), "bad") + commandPart());
        return;
      }
      if (!plan.sign_in && !plan.cli_sign_in) {
        show(note(T("이 콘솔에는 Microsoft 로그인 앱이 없습니다. 아래 명령을 쓰세요.", "This Console has no Microsoft sign-in app. Use the command below.")) + commandPart());
        return;
      }
      if (!cameBack) return first();
      await finishSignIn();
      await check();
    } catch (error) { plan ? first(error.message) : show(note(error.message, "bad")); }
  })();
})();
