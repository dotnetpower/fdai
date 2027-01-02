// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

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
  const wantedItem = kept.item || asked.get("item");
  const item = ["activity", "resources", "flow", "budget", "defender", "policy", "access", "software"].includes(wantedItem) ? wantedItem : "entra";
  const undoing = kept.undo ?? asked.get("do") === "undo";
  const language = kept.language || asked.get("lang") || "";
  // Which plan of which subscription, for a Defender plan. For a permission the plan is its key.
  const only = { scope: kept.scope ?? asked.get("scope") ?? "", plan: kept.plan ?? asked.get("plan") ?? "" };
  // The chat asks for the sign-in of this person, for one question. Nothing is changed here.
  const lendTo = /^[0-9a-f]{32}$/.test(kept.once ?? asked.get("once") ?? "") ? kept.once ?? asked.get("once") : "";
  const homeAddress = `/setup/logs?item=${item}${only.plan ? `&scope=${encodeURIComponent(only.scope)}&plan=${encodeURIComponent(only.plan)}` : ""}${undoing ? "&do=undo" : ""}${language ? `&lang=${encodeURIComponent(language)}` : ""}`;
  if (cameBack) history.replaceState(null, "", homeAddress);

  const saved = name => { try { return localStorage.getItem(name); } catch { return null; } };
  const chosen = (() => { try { return JSON.parse(saved("fdai-console-browser-prefs") || "{}").lang; } catch { return ""; } })();
  const english = (language || chosen || navigator.language || "").toLowerCase().startsWith("en");
  const T = (ko, en) => (english ? en : ko);
  document.documentElement.lang = english ? "en" : "ko";
  if (saved("fdai-mockup-theme") === "dark") document.documentElement.dataset.theme = "dark";

  // Budgets, plans and policies bring their own texts and steps. A kit only uses what is ready when it is asked.
  const KITS = { budget: window.fdaiBudgetSetup, defender: window.fdaiDefenderSetup, policy: window.fdaiPolicySetup, access: window.fdaiAccessSetup, software: window.fdaiSoftwareSetup };
  const kit = KITS[item]?.({ T, esc, same: (a, b) => same(a, b), azure: (...a) => azure(...a), own: (...a) => own(...a), refused: r => refused(r), plan: () => plan, asked: { ...only, undoing }, record: (...a) => record(...a), step: text => show(`<p role="status">${esc(text)}</p>`) }) || null;
  const TITLE = kit ? kit.title : item === "entra"
    ? T("로그인 · 관리자 기록 받기", "Receive sign-in and admin logs")
    : item === "activity" ? T("구독 활동 로그 받기", "Receive the activity log of subscriptions")
    : item === "flow" ? T("네트워크 흐름 기록 받기", "Receive network flow logs")
      : T("앱 · Key Vault · AI 서비스 기록 받기", "Receive app, Key Vault and AI service logs");
  const HEADING = lendTo ? T("이번 한 번만 내 권한으로 읽기", "Read once with my rights") : !undoing ? TITLE : kit?.undoTitle || T(`${TITLE} 되돌리기`, `Undo: ${TITLE}`);
  document.title = `${HEADING} · FDAI`;
  const GROUP = {
    audit: [T("관리자 기록", "Admin activity"), T("관리자 역할 부여, MFA 수단 등록, 앱 자격 증명 변경. 무료 버전에서도 받습니다.", "Admin role grants, MFA method changes, app credential changes. Works with the free edition.")],
    sign_in: [T("로그인 기록", "Sign-ins"), T("사람, 앱, 관리 ID의 로그인. Entra ID P1 이상이 필요합니다.", "Sign-ins of people, apps and managed identities. Needs Entra ID P1 or higher.")],
    risk: [T("위험 사용자와 위험 이벤트", "Risky users and risk events"), T("Microsoft가 위험하다고 판단한 계정. Entra ID P2가 필요합니다.", "Accounts that Microsoft rates as risky. Needs Entra ID P2.")],
  };
  const KIND = {
    entra: T("테넌트 전체", "Whole tenant"),
    subscription: T("구독", "Subscription"),
    "microsoft.web/sites": T("앱", "App"),
    "microsoft.keyvault/vaults": "Key Vault",
    "microsoft.cognitiveservices/accounts": T("AI 서비스", "AI service"),
    "microsoft.network/virtualnetworks": T("가상 네트워크", "Virtual network"),
  };
  const ROLE = kit ? kit.role : item === "entra"
    ? T("Entra 보안 관리자, 그리고 작업 영역의 Log Analytics 기여자", "Security Administrator in Entra, and Log Analytics Contributor on the workspace")
    : item === "flow" ? T("네트워크가 있는 구독의 기여자, 그리고 작업 영역이 있는 리소스 그룹의 기여자", "Contributor on the subscription of the networks and on the resource group of the workspace")
    : T("구독의 모니터링 기여자, 그리고 작업 영역의 Log Analytics 기여자", "Monitoring Contributor on the subscription, and Log Analytics Contributor on the workspace");

  let plan = null;
  let token = "", tokenEnds = 0;
  let account = "";
  let states = [];
  let workspace = 0;
  // Flow logs cost money for each network, and a subscription can send its log elsewhere already, so
  // the person picks.
  const picks = ["activity", "flow", "budget", "policy", "access", "software"].includes(item);
  const picked = new Set();
  let dropStorage = false;
  const left = new Set(kept.left || []);

  const say = (code, status) => ({
    writes_disabled: T("이 콘솔은 저장이 꺼져 있습니다. 바꾼 사람을 기록할 수 없어 아무것도 바꾸지 않았습니다.", "Saving is turned off in this Console. The change cannot be recorded, so nothing was changed."),
    log_setup_not_recorded: T("바꾸는 사람을 기록하지 못해 아무것도 바꾸지 않았습니다.", "The change could not be recorded, so nothing was changed."),
    azure_cli_not_signed_in: T("이 컴퓨터의 Azure CLI에 로그인되어 있지 않습니다. az login을 실행한 뒤 다시 여세요.", "The Azure CLI on this computer is not signed in. Run az login and open this page again."),
    azure_not_reached: T("Azure에 연결하지 못했습니다. 네트워크를 확인하고 다시 시도하세요.", "Azure was not reached. Check the network and try again."),
    access_denied: T("Microsoft 로그인에서 권한을 허용하지 않았습니다. 바뀐 것은 없습니다.", "The permission was not granted in the Microsoft sign-in. Nothing was changed."),
    needs_consent: T("회사 정책이 이 로그인 앱의 Azure 접근을 막고 있습니다. Entra 관리자의 동의를 받거나 아래 명령을 쓰세요.", "A company policy blocks Azure access for this sign-in app. Ask an Entra administrator for consent, or use the command below."),
    no_role: T(`이 계정에는 필요한 역할이 없습니다. 바뀐 것은 없습니다. 필요한 역할: ${ROLE}`, `This account does not have the needed role. Nothing was changed. Needed: ${ROLE}`),
    too_many: T("이 구독에는 진단 설정이 이미 최대 개수만큼 있습니다. 쓰지 않는 설정을 Azure 포털에서 지운 뒤 다시 시도하세요.", "This subscription already has the largest number of diagnostic settings. Delete one that is not used in the Azure portal and try again."),
    no_watcher: T("이 지역에는 Network Watcher가 없습니다. Azure 포털의 Network Watcher에서 이 지역을 켠 뒤 다시 여세요.", "This region has no Network Watcher. Turn the region on under Network Watcher in the Azure portal, then open this page again."),
    flow_in_use: T("다른 흐름 기록이 이미 있어 그대로 둡니다. 한 네트워크에는 흐름 기록을 하나만 둘 수 있습니다.", "Another flow log exists, so it is kept. A network can have only one."),
    storage_not_ours: T("저장 계정이 다른 용도로 쓰이고 있어 지우지 않았습니다.", "The storage account is used by something else, so it was not deleted."),
    access_needed: T("좁은 권한 4개를 먼저 준 뒤에 회수할 수 있습니다. 먼저 회수하면 업데이트가 멈춥니다.", "It can be taken back after the four narrow permissions are given. Without them updates stop."),
    access_only_one: T("같은 권한을 좁은 범위에 먼저 준 뒤에 회수할 수 있습니다.", "It can be taken back after the same permission is given on the narrower scope."),
    access_changed: T("Azure의 권한이 화면에서 본 것과 달라 그대로 두었습니다. 화면을 새로 고친 뒤 다시 여세요.", "The permission in Azure is not the one on the screen, so it was kept. Reload the screen and try again."),
    policy_partly: T("일부만 할당되었고 되돌리지 못했습니다. 이 창에서 되돌리기를 하거나 상태를 다시 확인하세요.", "Only a part was assigned, and it could not be taken back. Undo it here or check the state again."),
    not_confirmed: T("Azure에서 결과를 확인하지 못했습니다. 잠시 뒤 상태를 다시 확인하세요.", "The result could not be confirmed in Azure. Check the state again in a moment."),
    disk_locked: T("디스크가 암호화되어 있어 사본에서 읽을 수 없습니다. 가상 머신을 켠 뒤 다시 읽으세요.", "The disk is encrypted, so its copy cannot be read. Start the virtual machine and read it again."),
    copy_failed: T("임시 환경을 만들지 못해 읽지 않았습니다. 만들던 것은 지웠습니다. 디스크의 종류나 지역의 남은 용량 때문일 수 있습니다.", "The temporary environment could not be made, so nothing was read. What was made is deleted. The kind of disk or the capacity of the region can be the reason."),
    copy_policy: T("회사의 Azure 정책이 임시 환경을 만드는 것을 막았습니다. 만들던 것은 지웠습니다. 가상 머신을 켜면 안에서 읽을 수 있습니다.", "An Azure policy of your company does not allow the temporary environment. What was made is deleted. If you start the virtual machine, it can be read from inside."),
    copy_left: T("임시 리소스가 지워졌는지 확인하지 못했습니다. 취약점 화면의 안내에서 다시 지우세요.", "It is not confirmed that the temporary resources are deleted. Delete them again from the notice on the vulnerability screen."),
    copy_not_ours: T("같은 이름의 리소스 그룹이 이미 있는데 FDAI가 만든 것이 아니어서 그대로 두었습니다.", "A resource group with the same name exists, but FDAI did not make it, so it was left alone."),
    vm_stopped: T("가상 머신이 꺼져 있어 읽지 못했습니다. 켠 뒤 다시 시도하세요.", "The virtual machine is not running. Start it and try again."),
    vm_busy: T("이 가상 머신에서 다른 명령이 실행 중입니다. 끝난 뒤 다시 시도하세요.", "Another command is running in this virtual machine. Try again when it is done."),
    vm_agent: T("Azure 가상 머신 에이전트가 응답하지 않아 안을 읽지 못했습니다.", "The Azure virtual machine agent does not answer, so the machine could not be read."),
    not_supported: T("이 App Service는 안을 읽는 방법을 지원하지 않습니다. 배포한 소스 저장소나 이미지를 검사하세요.", "This App Service does not support reading its files. Check its source repository or image instead."),
    not_readable: T("목록을 끝까지 받지 못했습니다. 잠시 뒤 다시 시도하세요.", "The list did not arrive complete. Try again in a moment."),
    timeout: T("정해진 시간 안에 끝나지 않았습니다. 잠시 뒤 다시 시도하세요.", "It did not finish in time. Try again in a moment."),
    software_list_refused: T("받은 목록이 올바르지 않아 저장하지 않았습니다.", "The list was not valid, so it was not stored."),
    software_not_approved: T("이 대상의 승인을 찾지 못해 목록을 저장하지 않았습니다. 다시 시작하세요.", "No approval was found for this target, so its list was not stored. Start again."),
    no_licence: T("이 테넌트의 라이선스로는 고른 기록 중 일부를 받을 수 없습니다. 관리자 기록만 골라 다시 시도하세요.", "The licence of this tenant does not cover all selected logs. Select only admin activity and try again."),
  })[code] || (status === 401 || code === "operator_role_required"
    ? kit ? T("콘솔에 로그인한 소유자만 할 수 있습니다.", "Only a signed-in Owner can do this.") : T("콘솔에 로그인한 기여자 이상만 할 수 있습니다.", "Only a signed-in Contributor or higher can do this.")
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
  async function azure(method, path, body, query) {
    if (plan.cli_sign_in) return own("/azure", { method, path, body: body || null, query: query || "" });
    const version = `api-version=${path.includes("/Microsoft.Storage/") ? plan.storage_api_version : plan.api_version}`;
    const response = await fetch(`${ARM}${path}?${query || version}`, {
      method, body: body ? JSON.stringify(body) : undefined,
      headers: { authorization: `Bearer ${token}`, "content-type": "application/json" },
    }).catch(() => { throw new Stop("azure_not_reached"); });
    // Where Azure tells how far a long request is.
    const progress = response.headers.get("azure-asyncoperation") || response.headers.get("location");
    return { status: response.status, body: await response.json().catch(() => null), progress };
  }

  const base64url = bytes => btoa(String.fromCharCode(...new Uint8Array(bytes))).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
  const secureToken = () => base64url(crypto.getRandomValues(new Uint8Array(32)));
  const returnAddress = () => `${location.origin}/setup/logs`;

  async function signIn() {
    const verifier = secureToken();
    const state = secureToken();
    const challenge = base64url(await crypto.subtle.digest("SHA-256", new TextEncoder().encode(verifier)));
    sessionStorage.setItem(KEEP, JSON.stringify({ item, once: lendTo, undo: undoing, language, verifier, state, left: [...left], workspace, ...only }));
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
    // A minute less, so a request that starts before the end also arrives before it.
    tokenEnds = Date.now() + (Number(data.expires_in) || 3600) * 1000 - 60e3;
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
    if (item === "flow") return inspectFlow(target);
    if (kit) return kit.inspect(target, undoing);
    const list = await azure("GET", target.path);
    if (list.status === 401 || list.status === 403) return { target, problem: "no_role" };
    if (list.status !== 200) return { target, problem: `azure_${list.status}` };
    const all = list.body?.value || [];
    const here = all.filter(s => same(s.properties?.workspaceId, place().id));
    const ours = here.find(s => s.name.toLowerCase().startsWith(plan.setting_name));
    // FDAI reads the activity log in every workspace of the plan.
    const read = item === "activity" ? all.filter(s => plan.workspaces.some(w => same(w.id, s.properties?.workspaceId))) : here;
    const others = read.filter(s => s !== ours).flatMap(enabled);
    // Other workspaces that receive the same log. Sending it here too is a choice, not a default.
    const central = item === "activity" ? all.filter(s => s.properties?.workspaceId && !read.includes(s) && enabled(s).some(c => wanted(target).some(w => same(w, c)))).map(s => s.properties.workspaceId) : [];
    const mine = ours ? enabled(ours) : [];
    let need = wanted(target).filter(c => !others.some(o => same(o, c)));
    if (item === "resources" && need.length) {
      const known = await azure("GET", `${target.path}Categories`);
      const names = (known.body?.value || []).map(c => c.name);
      if (known.status === 200) need = need.filter(c => names.some(n => same(n, c)));
    }
    const name = ours?.name
      || (all.some(s => same(s.name, plan.setting_name)) ? `${plan.setting_name}-${place().customer_id.slice(0, 8)}` : plan.setting_name);
    return { target, name, ours: !!ours, mine, other: others.length > 0, central, missing: need.filter(c => !mine.some(m => same(m, c))) };
  }

  // Expected volume of a day in bytes, from what the resources did last week. null when it is not known.
  const volumes = new Map();
  async function volumeOf(target) {
    const parts = await each(target.usage || [], async u => {
      const read = await azure("GET", u.path, null, u.query).catch(() => ({}));
      if (read.status !== 200) return null;
      const points = (read.body?.value || []).flatMap(m => m.timeseries || []).flatMap(t => t.data || []);
      return points.reduce((sum, p) => sum + (p[u.aggregation] || 0), 0) * u.daily_bytes;
    });
    return parts.length && parts.every(p => p !== null) ? parts.reduce((a, b) => a + b, 0) : null;
  }

  // What the chosen logs cost in a month at list prices, before anything is turned on.
  const PRICE = item === "flow" ? 0.5 + 2.3 : 3;
  function expected(chosen) {
    if (undoing || !chosen.length || kit) return "";
    if (item === "activity") return note(T("예상 요금: 0달러. Azure는 활동 로그를 Log Analytics로 받는 요금을 받지 않습니다.", "Expected cost: $0. Azure does not charge for receiving the activity log in Log Analytics."));
    if (item === "entra") return note(T("요금은 로그인 수에 따라 달라집니다. 하루 로그인이 1만 건이면 한 달에 약 1GB, 3달러 정도입니다.", "The cost depends on the number of sign-ins. With 10,000 sign-ins a day it is about 1 GB and $3 a month."));
    const known = chosen.map(s => volumes.get(s.target.path)).filter(v => v !== null && v !== undefined);
    const unknown = chosen.length - known.length;
    const missing = unknown ? T(` ${unknown}개는 ${item === "flow" ? "가상 머신이 없거나 " : ""}사용량을 읽지 못해 넣지 못했습니다.`, ` ${unknown} not included: ${item === "flow" ? "no virtual machine, or " : ""}usage not readable.`) : "";
    if (!known.length) return note(T("지난주 사용량을 읽지 못해 예상 요금을 계산하지 못했습니다. 켠 뒤 며칠 동안 Azure 비용을 확인하세요.", "Last week's usage could not be read, so there is no estimate. Check the Azure cost for a few days after turning this on."));
    const gb = known.reduce((a, b) => a + b, 0) * 30 / 1e9;
    const size = gb < 0.1 ? T("0.1GB 미만", "less than 0.1 GB") : T(`약 ${gb.toFixed(1)}GB`, `about ${gb.toFixed(1)} GB`);
    const cost = gb * PRICE < 1 ? T("1달러 미만", "less than $1") : T(`약 ${Math.ceil(gb * PRICE).toLocaleString()}달러`, `about $${Math.ceil(gb * PRICE).toLocaleString()}`);
    const basis = item === "flow" ? T("지난주 가상 머신의 연결 수로 어림한 값입니다.", "Estimated from the connections of the virtual machines last week.")
      : T("지난주 요청 수로 어림한 값입니다.", "Estimated from the requests of last week.");
    return note(`${T(`한 달 예상: 기록 ${size}, 요금 ${cost}. ${basis}`, `Expected each month: ${size} of logs, ${cost}. ${basis}`)}${missing}`);
  }

  async function each(list, work, workers = 4) {
    const results = [];
    const queue = list.map((value, index) => [value, index]);
    const worker = async () => {
      for (let next = queue.shift(); next; next = queue.shift()) results[next[1]] = await work(next[0], next[1]);
    };
    await Promise.all(Array.from({ length: workers }, worker));
    return results;
  }

  const refused = result => {
    const code = result.body?.error?.code || result.body?.code || "";
    const text = result.body?.error?.message || result.body?.message || "";
    if (/licen[cs]e|premium/i.test(`${code} ${text}`)) return "no_licence";
    if (/diagnostic settings?\b.*\b(limit|maximum|exceed)|(limit|maximum|exceed).*\bdiagnostic setting/i.test(text)) return "too_many";
    return result.status === 401 || result.status === 403 ? "no_role" : code || `azure_${result.status}`;
  };

  const settingBody = (state) => ({
    properties: {
      workspaceId: place().id,
      logs: [...state.mine, ...state.missing].map(category => ({ category, enabled: true })),
    },
  });

  // ---- network flow logs ----
  const PURPOSE = "flow-logs";
  const seen = new Map();
  const once = (key, work) => { if (!seen.has(key)) seen.set(key, work()); return seen.get(key); };
  const pause = () => new Promise(done => setTimeout(done, plan.poll_ms || 3000));
  const place_ = text => String(text || "").toLowerCase().replace(/ /g, "");
  const analytics = log => log.properties?.flowAnalyticsConfiguration?.networkWatcherFlowAnalyticsConfiguration || {};

  // Azure answers before it is done, so the state is read until it settles.
  async function settle(path) {
    for (let i = 0; i < 60; i += 1) {
      const now = await azure("GET", path);
      const phase = now.body?.properties?.provisioningState;
      if (now.status === 404) return "gone";
      if (now.status >= 300) return refused(now);
      if (phase === "Succeeded" || phase === "Failed") return phase;
      await pause();
    }
    return "not_confirmed";
  }

  async function inspectFlow(target) {
    const watchers = await once(target.path.split("/")[2], () => azure("GET", `/subscriptions/${target.path.split("/")[2]}/providers/Microsoft.Network/networkWatchers`));
    if (watchers.status !== 200) return { target, problem: refused(watchers) };
    const watcher = (watchers.body?.value || []).find(w => place_(w.location) === target.region);
    if (!watcher) return { target, problem: "no_watcher" };
    const logs = await once(watcher.id, () => azure("GET", `${watcher.id}/flowLogs`));
    if (logs.status !== 200) return { target, problem: refused(logs) };
    const here = (logs.body?.value || []).filter(l => same(l.properties?.targetResourceId, target.path));
    const works = l => l.properties.enabled && analytics(l).enabled && same(analytics(l).workspaceResourceId, place().id);
    const ours = here.find(l => same(l.name, target.log_name) && same(analytics(l).workspaceResourceId, place().id));
    const other = here.find(l => l !== ours);
    const on = here.some(works);
    if (other && !on && !undoing) return { target, problem: "flow_in_use" };
    return { target, name: target.log_name, path: `${watcher.id}/flowLogs/${target.log_name}`, ours: !!ours, mine: ours ? ["flow"] : [], other: !!other, missing: on ? [] : ["flow"] };
  }

  // One account for each region holds the raw records, closed to the internet and emptied after a week.
  const storageFor = region => once(`storage ${region}`, async () => {
    const path = place().storage[region];
    const found = await azure("GET", path);
    if (found.status === 200) return found.body?.tags?.["fdai-purpose"] === PURPOSE ? "" : "storage_not_ours";
    if (found.status !== 404) return refused(found);
    const made = await azure("PUT", path, {
      location: region, sku: { name: "Standard_LRS" }, kind: "StorageV2", tags: { "fdai-purpose": PURPOSE },
      properties: { minimumTlsVersion: "TLS1_2", supportsHttpsTrafficOnly: true, allowBlobPublicAccess: false, networkAcls: { defaultAction: "Deny", bypass: "AzureServices" } },
    });
    if (made.status >= 300) return refused(made);
    const end = await settle(path);
    return end === "Succeeded" ? "" : end === "gone" || end === "Failed" ? "not_confirmed" : end;
  });

  async function turnOnFlow({ target, path }) {
    const blocked = await storageFor(target.region);
    if (blocked) return blocked;
    const put = await azure("PUT", path, {
      location: target.region,
      properties: {
        targetResourceId: target.path, storageId: place().storage[target.region], enabled: true,
        format: { type: "JSON", version: 2 }, retentionPolicy: { enabled: true, days: 7 },
        flowAnalyticsConfiguration: { networkWatcherFlowAnalyticsConfiguration: {
          enabled: true, trafficAnalyticsInterval: 60, workspaceId: place().customer_id,
          workspaceRegion: place().region, workspaceResourceId: place().id,
        } },
      },
    });
    if (put.status >= 300) return refused(put);
    const end = await settle(path);
    return end === "Succeeded" ? "" : end === "gone" || end === "Failed" ? "not_confirmed" : end;
  }

  async function turnOffFlow({ path }) {
    const gone = await azure("DELETE", path);
    if (gone.status >= 300 && gone.status !== 404) return refused(gone);
    for (let i = 0; i < 60; i += 1) {
      if ((await azure("GET", path)).status === 404) return "";
      await pause();
    }
    return "not_confirmed";
  }

  // Deletes the accounts of these regions, except one that a flow log still uses.
  async function deleteStorage(regions) {
    seen.clear();
    const now = await each(plan.targets, inspectFlow);
    const lists = await Promise.all([...seen.values()]);
    const problems = [];
    for (const region of regions) {
      const path = place().storage[region];
      const unread = now.some(s => s.target.region === region && s.problem && !["no_watcher", "flow_in_use"].includes(s.problem));
      const used = lists.some(l => (l.body?.value || []).some(log => same(log.properties?.storageId, path)));
      const found = await azure("GET", path);
      if (found.status === 404) continue;
      if (unread || used || found.body?.tags?.["fdai-purpose"] !== PURPOSE) { problems.push("storage_not_ours"); continue; }
      const gone = await azure("DELETE", path);
      if (gone.status >= 300) problems.push(refused(gone));
    }
    return problems;
  }

  async function turnOn(state) {
    if (item === "flow") return turnOnFlow(state);
    if (kit) return kit.turnOn(state);
    const path = `${state.target.path}/${state.name}`;
    const put = await azure("PUT", path, settingBody(state));
    if (put.status >= 300) return refused(put);
    const after = await azure("GET", path);
    const on = after.status === 200 ? enabled(after.body) : [];
    return state.missing.every(c => on.some(o => same(o, c))) ? "" : "not_confirmed";
  }

  async function turnOff(state) {
    if (item === "flow") return turnOffFlow(state);
    if (kit) return kit.turnOff(state);
    const gone = await azure("DELETE", `${state.target.path}/${state.name}`);
    return gone.status < 300 || gone.status === 404 ? "" : refused(gone);
  }

  const channel = window.BroadcastChannel ? new BroadcastChannel(KEEP) : null;
  const tell = phase => channel?.postMessage({ item, phase });
  const record = (phase, changed, failed, details = []) =>
    own("/record", { phase, workspace: place()?.id || "", account, changed, failed, details });

  function command() {
    const cats = plan.groups.filter(g => !left.has(g.name)).flatMap(g => g.categories);
    const body = { properties: { workspaceId: place().id, logs: cats.map(category => ({ category, enabled: true })) } };
    // A subscription without the role is in the command too, for the person who has it.
    const able_ = [...work(), ...states.filter(s => s.problem === "no_role")], chosen = item !== "activity" ? plan.targets.slice(0, 1) : able_.length ? able_.map(s => s.target) : plan.targets;
    const each_ = make => chosen.map(t => make(`"${ARM}${t.path}/${plan.setting_name}?api-version=${plan.api_version}"`)).join("\n");
    return {
      on: each_(url => `az rest --method put --url ${url} --headers "Content-Type=application/json" --body '${JSON.stringify(body)}'`),
      off: each_(url => `az rest --method delete --url ${url}`),
    };
  }

  const button = (act, text, main) => `<button type="button" data-act="${act}"${main ? ' class="main"' : ""}>${esc(text)}</button>`;
  const note = (text, tone = "") => `<div class="ls-note ${tone}" role="status">${esc(text)}</div>`;
  const commandText = () => (kit?.commands ? kit.commands(undoing) : undoing ? command().off : command().on);
  const commandPart = () => {
    if (!kit?.commands && (!["entra", "activity"].includes(item) || !plan?.workspaces.length)) return "";
    const text = commandText();
    if (!text) return "";
    return `<details><summary>${T("콘솔 대신 명령으로 하기", "Use a command instead of the Console")}</summary><pre>${esc(text)}</pre>
      <button type="button" class="ls-copy" data-act="copy">${T("복사", "Copy")}</button></details>`;
  };
  // fdai-ignore: fdai.js.inner-html reason=every caller escapes its values with esc
  const show = html => { box.innerHTML = `<h1>${esc(HEADING)}</h1>${html}`; };

  function flowFacts() {
    return `<h2>${T("알아 둘 것", "Good to know")}</h2><dl class="ls-facts">
      <dt>${T("필요한 역할", "Needed role")}</dt><dd>${esc(ROLE)}</dd>
      <dt>${T("받는 곳", "Sent to")}</dt><dd>${esc(place().name)}</dd>
      <dt>${T("새로 생기는 것", "What is created")}</dt><dd>${T("네트워크마다 흐름 기록 1개, 지역마다 저장 계정 1개. 저장 계정은 인터넷에서 열리지 않고 원본 기록은 7일 뒤 지워집니다. Azure가 작업 영역 옆에 NWTA로 시작하는 수집 규칙도 만듭니다.", "One flow log for each network and one storage account for each region. The account is closed to the internet and raw records are deleted after 7 days. Azure also adds collection rules starting with NWTA next to the workspace.")}</dd>
      <dt>${T("비용", "Cost")}</dt><dd>${T("기록을 모으고, 분석하고, 저장하는 요금이 통신량만큼 나옵니다. 정가는 1GB에 수집 0.5달러(구독마다 매달 5GB 무료), 분석 2.3달러 정도이고 지역마다 다릅니다.", "Collecting, analysing and storing are charged by traffic. List prices are about $0.5 per GB collected (5 GB free per subscription each month) and $2.3 per GB analysed, and differ by region.")} <a href="https://azure.microsoft.com/pricing/details/network-watcher/" target="_blank" rel="noreferrer">${T("현재 요금 보기", "Current prices")}</a></dd>
      <dt>${T("되돌리기", "Undo")}</dt><dd>${T("FDAI가 만든 흐름 기록만 지웁니다. 저장 계정을 지울지는 따로 묻습니다.", "Only the flow logs that FDAI made are deleted. The storage accounts are asked about separately.")}</dd></dl>`;
  }

  function facts() {
    if (item === "flow") return flowFacts();
    if (kit) return kit.facts(ROLE);
    const cost = item === "activity" ? T("없습니다. Azure는 활동 로그를 Log Analytics로 받는 요금을 받지 않습니다. 작업 영역의 보존 기간을 90일보다 길게 정했다면 보관 요금은 나올 수 있습니다.", "None. Azure does not charge for receiving the activity log in Log Analytics. If the workspace keeps logs longer than 90 days, keeping them can cost money.") : T(`Log Analytics 저장 요금. ${item === "entra" ? "기록 1건이 약 2~4 KB라서 로그인이 많을수록 늘어납니다." : "요청이 많은 앱과 AI 서비스일수록 늘어납니다."}`,
      `Log Analytics storage. ${item === "entra" ? "One record is about 2 to 4 KB, so it grows with the number of sign-ins." : "It grows with the requests of the apps and AI services."}`);
    return `<h2>${T("알아 둘 것", "Good to know")}</h2><dl class="ls-facts">
      <dt>${T("필요한 역할", "Needed role")}</dt><dd>${esc(ROLE)}</dd>
      <dt>${T("받는 곳", "Sent to")}</dt><dd>${esc(place().name)}</dd>
      ${item === "activity" ? `<dt>${T("보내는 기록", "What is sent")}</dt><dd>${T("탐지에 필요한 관리 작업(Administrative) 한 종류만 보냅니다. 원본은 Azure에 남고 FDAI에 쌓이지 않습니다.", "Only the one kind that detection needs, Administrative. The originals stay in Azure and do not pile up in FDAI.")}</dd>` : ""}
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

  function first(problem, tone = "bad") {
    const what = kit ? kit.first(undoing)
      : item === "flow"
      ? undoing
        ? T("FDAI가 만든 흐름 기록을 지웁니다. 지우면 허용하지 않은 인터넷 통신을 이 기록으로 찾을 수 없습니다.", "This deletes the flow logs that FDAI made. Traffic to the internet that is not allowed can then no longer be found with them.")
        : T("고른 네트워크에서 인터넷으로 나가는 통신을 기록해, 허용하지 않은 주소와의 통신을 찾습니다. 요금이 나오므로 필요한 네트워크만 고르세요.", "This records the traffic of the networks you pick, to find traffic to addresses that are not allowed. It costs money, so pick only the networks that need it.")
      : undoing
      ? T("FDAI가 만든 진단 설정을 지웁니다. 다른 설정은 그대로 둡니다. 지우면 이 기록이 필요한 탐지가 멈춥니다.", "This deletes the diagnostic settings that FDAI made and keeps all others. Detections that need these logs will stop.")
      : item === "activity"
        ? T("구독에서 누가 무엇을 바꿨는지 적는 활동 로그를 FDAI가 읽는 작업 영역으로 보냅니다. 구독 전체에 준 역할과 정책 변경까지 보게 됩니다. 이미 있는 설정은 바꾸지 않습니다.", "This sends the activity log, which records who changed what in a subscription, to the workspace that FDAI reads. Role grants and policy changes on the whole subscription are then seen too. Existing settings are not changed.")
      : item === "entra"
        ? T("Microsoft Entra의 기록을 FDAI가 읽는 작업 영역으로 보냅니다. 이미 있는 설정은 바꾸지 않습니다.", "This sends the logs of Microsoft Entra to the workspace that FDAI reads. Existing settings are not changed.")
        : T("기록이 꺼진 리소스에 진단 설정을 하나씩 만듭니다. 리소스를 다시 시작하지 않고, 이미 있는 설정은 바꾸지 않습니다.", "This adds one diagnostic setting to each resource without logs. Nothing restarts, and existing settings are not changed.");
    show(`<p>${kit ? what : esc(what)}</p>${problem ? note(problem, tone) : ""}${undoing ? "" : choices()}${places()}${facts()}
      <div class="ls-acts">${plan.cli_sign_in
        ? button("check", T("지금 상태 확인", "Check the current state"), true)
        : button("sign", T("Microsoft로 로그인", "Sign in to Microsoft"), true)}</div>
      <p>${plan.cli_sign_in
        ? T("이 컴퓨터에서 az login으로 로그인한 계정을 씁니다. 켜기 전에 바뀌는 내용을 먼저 보여 줍니다.", "This uses the account of az login on this computer. You see the changes before anything is turned on.")
        : T("로그인만으로는 아무것도 바뀌지 않습니다. 로그인 정보는 이 창에만 있고 FDAI에 저장되지 않습니다.", "Signing in changes nothing. Your sign-in stays in this window and is not stored in FDAI.")}</p>${commandPart()}`);
  }

  const stateText = s => {
    if (s.problem) return ["bad", { no_watcher: T("Network Watcher 없음", "No Network Watcher"), flow_in_use: T("다른 흐름 기록 있음", "Another flow log exists") }[s.problem] || say(s.problem).split(". ")[0].slice(0, 60)];
    if (undoing) return s.ours ? ["", kit?.undoState || T("지울 설정", "Will be deleted")] : ["ok", T("지울 것 없음", "Nothing to delete")];
    if (s.missing.length && s.central?.length) return ["", T("다른 곳으로 보내는 중", "Sent elsewhere already")];
    if (s.missing.length) return ["", s.ours ? T(`${s.missing.length}종 추가`, `${s.missing.length} logs added`) : T("새로 만듦", "New")];
    return s.mine.length || s.other ? ["ok", T("이미 켜져 있음", "Already on")] : ["", T("받을 기록 없음", "No such logs")];
  };
  const lines = () => `<div class="ls-card">${states.map(s => {
    const [tone, text] = stateText(s);
    const detail = kit?.undoLine && undoing && !s.problem ? kit.undoLine(s) : item === "flow" ? s.target.region : s.problem ? "" : undoing ? s.name : s.missing.length && s.central?.length ? T(`받는 곳: ${s.central.map(id => id.split("/").pop()).join(", ")}`, `Sent to: ${s.central.map(id => id.split("/").pop()).join(", ")}`) : s.missing.join(", ");
    if (picks && able(s)) return `<label class="ls-line"><input type="checkbox" data-pick="${esc(s.target.path)}"${picked.has(s.target.path) ? " checked" : ""}><span>${esc(s.target.role || s.target.name)}<small>${esc(detail)}</small></span><em>${esc(text)}</em></label>`;
    return `<div class="ls-line"><span>${esc(kit?.lineName ? kit.lineName(s) : s.target.name)}<small>${esc([kit?.lineName ? "" : KIND[s.target.kind], detail].filter(Boolean).join(" · "))}</small></span><em class="${tone}">${esc(text)}</em></div>`;
  }).join("")}</div>`;
  const able = s => !s.problem && (undoing ? s.ours : s.missing.length);
  const work = () => states.filter(s => able(s) && (!picks || picked.has(s.target.path)));

  async function check() {
    show(`<p>${T("지금 설정을 읽고 있습니다.", "Reading the current settings.")}</p>`);
    seen.clear();
    states = await each(kit?.targets?.(undoing) || plan.targets, inspect);
    if (!undoing && !kit) await each(states.filter(able), async s => volumes.set(s.target.path, await volumeOf(s.target)), 3);
    if (kit?.pick) states.filter(able).filter(s => kit.pick(s, undoing)).forEach(s => picked.add(s.target.path));
    else if (picks && (undoing || item === "activity" || kit?.pickAll)) states.filter(able).filter(s => undoing || !s.central?.length).forEach(s => picked.add(s.target.path));
    if (kit && !undoing) return kit.form ? fill() : review();
    preview();
  }

  // Amounts first, then the exact changes. Only the second screen has the button that makes them.
  function fill(problem) {
    const blocked = states.filter(s => s.problem);
    if (blocked.length === states.length) return first(say(blocked[0].problem));
    show(`<p>${T("아직 아무것도 바뀌지 않았습니다.", "Nothing has changed yet.")}</p>${account ? `<p>${T("로그인한 계정", "Signed in as")}: ${esc(account)}</p>` : ""}${problem ? note(problem, "bad") : ""}
      ${kit.form(states, picked, account)}${blocked.length ? note(item === "software" ? T(`${blocked.length}개는 지금 읽을 수 없습니다. `, `${blocked.length} cannot be read now. `) + say(blocked[0].problem) : T(`구독 ${blocked.length}개는 확인하지 못했습니다. `, `${blocked.length} subscription(s) could not be checked. `) + say(blocked[0].problem), "bad") : ""}
      <div class="ls-acts">${button("review", T("바뀔 내용 보기", "Review the changes"), true)}${button("close", T("취소", "Cancel"))}</div>${facts()}`);
  }
  function review() {
    if (states.length === 1 && states[0].problem) return first(say(states[0].problem));
    const problem = kit.wrong(work());
    if (problem) return kit.form ? fill(problem) : first(problem, work().length ? "bad" : "ok");
    show(`<p>${T("아래 내용이 맞는지 확인하세요. 아직 아무것도 바뀌지 않았습니다.", "Check these changes. Nothing has changed yet.")}</p>${account ? `<p>${T("로그인한 계정", "Signed in as")}: ${esc(account)}</p>` : ""}
      <h2>${item === "software" ? T("승인할 내용", "What you approve") : T("바뀌는 내용", "What changes")}</h2>${kit.review(work())}
      <div class="ls-acts">${button("go", item === "software" ? T("승인하고 읽기", "Approve and read") : T("확인하고 적용", "Confirm and apply"), true)}${kit.form ? button("fill", T("고치기", "Edit")) : ""}${button("close", T("취소", "Cancel"))}</div>${kit.form ? "" : facts()}`);
  }

  function preview() {
    const todo = states.filter(able);
    const chosen = work();
    const blocked = states.filter(s => s.problem);
    if (blocked.length === states.length && states.length) return first(say(blocked[0].problem));
    const lead = undoing && kit?.undoLead ? (todo.length ? kit.undoLead : kit.undoNothing)
      : item === "activity" && todo.length
      ? undoing ? T(`구독 ${chosen.length}개의 설정을 지웁니다.`, `The settings of ${chosen.length} subscription(s) will be deleted.`)
        : T(`구독 ${chosen.length}개를 연결합니다. 아직 아무것도 바뀌지 않았습니다.`, `${chosen.length} subscription(s) will be connected. Nothing has changed yet.`)
      : item === "flow" && todo.length
      ? undoing ? T(`흐름 기록 ${chosen.length}개를 지웁니다.`, `${chosen.length} flow log(s) will be deleted.`)
        : T(`켤 네트워크를 고르세요. ${chosen.length}개를 골랐습니다. 아직 아무것도 바뀌지 않았습니다.`, `Pick the networks. ${chosen.length} picked. Nothing has changed yet.`)
      : !todo.length
      ? undoing ? T("FDAI가 만든 설정이 없습니다. 지울 것이 없습니다.", "FDAI made no setting here. There is nothing to delete.")
        : T("이미 모두 켜져 있습니다. 바꿀 것이 없습니다.", "Everything is on already. There is nothing to change.")
      : undoing ? T(`설정 ${todo.length}개를 지웁니다.`, `${todo.length} setting(s) will be deleted.`)
        : T(`설정 ${todo.length}개를 만들거나 보탭니다. 아직 아무것도 바뀌지 않았습니다.`, `${todo.length} setting(s) will be created or extended. Nothing has changed yet.`);
    const cut = plan.target_total > plan.targets.length
      ? note(T(`리소스 ${plan.target_total}개 중 ${plan.targets.length}개를 먼저 보여 줍니다. 끝난 뒤 다시 열면 이어서 합니다.`, `Showing ${plan.targets.length} of ${plan.target_total} resources.`)) : "";
    show(`<p>${esc(lead)}</p>${account ? `<p>${T("로그인한 계정", "Signed in as")}: ${esc(account)}</p>` : ""}${cut}
      <h2>${T("바뀌는 내용", "What changes")}</h2>${item === "activity" && todo.length > 1 ? `<label class="ls-line ls-all"><input type="checkbox" data-all${chosen.length === todo.length ? " checked" : ""}><span>${T(`모두 고르기 (${todo.length}개)`, `Pick all (${todo.length})`)}</span></label>` : ""}${lines()}${undoing ? "" : centralPart()}${item === "activity" && blocked.length ? note(T(`구독 ${blocked.length}개는 확인하지 못했습니다. `, `${blocked.length} subscription(s) could not be checked. `) + say(blocked[0].problem), "bad") : ""}${expected(chosen)}${item === "flow" && undoing && todo.length ? `<div class="ls-card" style="margin-top:12px"><label class="ls-line"><input type="checkbox" data-storage${dropStorage ? " checked" : ""}><span>${T("저장 계정과 그 안의 원본 기록도 지우기", "Also delete the storage accounts and the raw records in them")}<small>${T("되살릴 수 없습니다. 남는 흐름 기록이 쓰는 저장 계정은 지우지 않습니다.", "This cannot be undone. An account that another flow log uses is kept.")}</small></span></label></div>` : ""}${undoing || !todo.length ? "" : facts()}
      <div class="ls-acts">${chosen.length ? button("go", undoing ? kit?.undoButton || T("설정 지우기", "Delete the settings") : T("켜기", "Turn on"), true) : ""}
      ${button("close", todo.length ? T("취소", "Cancel") : T("닫기", "Close"))}</div>${item === "activity" && (blocked.length || todo.length) ? commandPart() : ""}`);
  }

  // A log that goes to a central workspace needs no second copy when FDAI may read it there.
  function centralPart() {
    const found = [...new Set(states.filter(s => s.missing?.length).flatMap(s => s.central || []).map(id => id.toLowerCase()))];
    if (!found.length) return "";
    const group = place().id.split("/")[4];
    const lines = found.map(id => `az role assignment create --assignee-principal-type ServicePrincipal --role "Log Analytics Reader" --scope "${id}" --assignee-object-id "$(az identity list -g "${group}" --query "[?contains(name, 'core')].principalId | [0]" -o tsv)"`);
    return `${note(T("이미 다른 작업 영역으로 보내는 구독은 고르지 않았습니다. 그 작업 영역을 FDAI가 읽게 하면 한 번 더 보내지 않아도 됩니다. 그 작업 영역을 바꿀 수 없다면 골라서 여기로도 보내세요.", "Subscriptions that send the log to another workspace are not picked. If FDAI may read that workspace, no second copy is needed. If you cannot change that workspace, pick them to send the log here too."))}
      <details><summary>${T("FDAI가 그 작업 영역을 읽게 하기", "Let FDAI read that workspace")}</summary>
      <p>${T("필요한 역할: 그 작업 영역의 소유자 또는 사용자 액세스 관리자. 명령을 실행한 뒤 그 작업 영역이 있는 구독을 관제 범위에 넣거나, 판단 서비스의 FDAI_MANDATORY_WORKSPACE_IDS 값에 작업 영역 ID를 더하세요.", "Needed role: Owner or User Access Administrator on that workspace. After the command, add the subscription of that workspace to the monitoring scope, or add the workspace ID to FDAI_MANDATORY_WORKSPACE_IDS of the Core service.")}</p>
      <pre>${esc(lines.join("\n"))}</pre><button type="button" class="ls-copy" data-act="copyNext">${T("복사", "Copy")}</button></details>`;
  }

  async function go() {
    const todo = kit && !undoing ? work().filter(kit.changes) : work();
    show(`<p>${T("먼저 누가 바꾸는지 기록합니다.", "Recording who makes the change.")}</p>`);
    await record(undoing ? "undo_started" : "started", 0, 0, kit?.details(todo, undoing));
    let done = 0;
    const problems = await each(todo, async state => {
      const problem = await (undoing ? turnOff(state) : turnOn(state)).catch(e => e.code || "failed");
      done += 1;
      show(`<p>${T(`${todo.length}개 중 ${done}개를 끝냈습니다. 창을 닫지 마세요.`, `${done} of ${todo.length} done. Keep this window open.`)}</p>`);
      return problem;
    }, item === "flow" ? 1 : 4);
    const failed = problems.filter(Boolean);
    const changed = todo.length - failed.length;
    const stays = picks && !["access", "software"].includes(item) && undoing && states.filter(able).length > changed;
    const phase = !changed ? "failed" : undoing && !stays ? "undone" : "applied";
    const kept = item === "flow" && undoing && dropStorage && changed
      ? await deleteStorage([...new Set(todo.filter((s, i) => !problems[i]).map(s => s.target.region))]).catch(e => [e.code || "failed"]) : [];
    const noted = await record(phase, changed, failed.length, kit?.details(todo.filter((_, i) => !problems[i]), undoing)).then(() => true, () => false);
    tell(phase);
    const unsaved = noted ? "" : note(T("Azure 설정은 바뀌었지만 결과를 FDAI에 기록하지 못했습니다. 시작 기록은 남아 있습니다.", "Azure was changed, but FDAI could not record the result. The start is recorded."), "bad");
    if (!changed) {
      show(`${note(say(failed[0]), "bad")}${unsaved}<div class="ls-acts">${button("back", T("돌아가기", "Back"), true)}</div>${commandPart()}`);
      return;
    }
    if (kit?.waits?.(undoing)) return waitForChange(todo.find((_, i) => !problems[i]), unsaved);
    const some = failed.length ? note(T(`${failed.length}개는 바꾸지 못했습니다. `, `${failed.length} could not be changed. `) + say(failed[0]), "bad") : "";
    const left = kept.length ? note(T(`저장 계정 ${kept.length}개는 지우지 못했습니다. `, `${kept.length} storage account(s) were not deleted. `) + say(kept[0]), "bad") : "";
    const fine = todo.filter((_, i) => !problems[i]);
    show(`${note(kit?.done ? (undoing ? kit.undone(changed) : kit.done(changed)) : undoing
      ? T(`설정 ${changed}개를 지웠습니다.`, `${changed} setting(s) deleted.`)
      : T(`설정 ${changed}개를 켜고 Azure에서 다시 읽어 확인했습니다.`, `${changed} setting(s) turned on and read back from Azure.`), "ok")}${some}${left}${unsaved}
      <p>${kit ? kit.after(undoing, fine)
        : undoing ? T("새 기록은 더 들어오지 않습니다.", "No new logs will arrive.")
        : item === "flow" ? T("첫 기록은 한두 시간 뒤에 들어옵니다. 허용할 인터넷 주소를 등록하지 않았다면 필수 관제 화면에서 등록하세요. 등록하지 않으면 나가는 통신을 모두 알립니다.", "The first records arrive in one to two hours. If no allowed internet addresses are listed yet, list them on the monitoring screen. Without them all outgoing traffic is reported.")
        : item === "activity" ? T("첫 기록은 보통 몇십 분 안에 들어옵니다. 들어오면 구독 전체의 작업을 판단하기 시작하고, 필수 관제의 상태가 저절로 바뀝니다.", "The first records usually arrive within the hour. FDAI then judges the operations of the whole subscription, and the monitoring status changes by itself.")
        : T("첫 기록은 보통 몇십 분 안에 들어오고, Entra 기록은 최대 3일까지 걸릴 수 있습니다. 들어오면 필수 관제의 상태가 저절로 바뀝니다.", "The first logs usually arrive within the hour. Entra logs can take up to three days. The monitoring status then changes by itself.")}</p>
      <div class="ls-acts">${button("close", T("닫기", "Close"), true)}</div>`);
  }

  // A role that was given for one change is taken back as soon as that change has ended, or earlier on a click.
  let waiting = null;
  const clock = at => new Date(at).toLocaleTimeString(T("ko", "en"), { hour: "2-digit", minute: "2-digit" });
  async function waitForChange(state, unsaved) {
    // The time of the server, because the clock of this computer can be wrong.
    let since = 0;
    waiting = { state };
    window.addEventListener("beforeunload", keepOpen);
    let last = "";
    while (waiting && !waiting.now) {
      const change = await kit.change(state, since).catch(() => ({ state: "unread" }));
      if (!waiting || waiting.now) break;
      if (change.state === "ended") { waiting.end = change; break; }
      if (change.since) since = change.since;
      const late = !!tokenEnds && tokenEnds - Date.now() < 5 * 60e3, view = change.state + late;
      if (view !== last) {
        last = view;
        show(`${note(T("권한을 주고 Azure에서 다시 읽어 확인했습니다. 변경이 끝나면 이 창이 권한을 회수합니다.", "The permission is given and read back from Azure. This window takes it back when the change has ended."), "ok")}${unsaved}
          <p>${esc({
            waiting: T("변경이 승인을 기다리고 있습니다.", "The change waits for its approval."),
            running: T("변경을 실행하고 있습니다.", "The change is running."),
            unread: T("변경의 상태를 읽지 못했습니다. 계속 확인합니다.", "The state of the change could not be read. It is checked again."),
          }[change.state] || T("채팅에서 변경을 다시 요청하고 승인하세요. Azure가 권한을 적용하는 데 몇 분 걸릴 수 있습니다.", "Ask for the change again in the chat and approve it. Azure can need some minutes to apply the permission."))}</p>
          <p>${T("이 창을 열어 두세요. 로그인 정보는 이 창에만 있어 창을 닫으면 저절로 회수하지 못합니다.", "Keep this window open. Your sign-in is only in this window, so nothing is taken back by itself after it is closed.")}</p>
          ${late ? `${note(T("로그인이 곧 끝나거나 이미 끝나서 이 창이 권한을 회수하지 못할 수 있습니다. 변경이 끝나면 다시 로그인해서 회수하세요.", "Your sign-in ends soon or has ended, so this window may not be able to take the permission back. Sign in again to take it back when the change has ended."), "bad")}<p><a href="/setup/logs?item=access&do=undo${language ? `&lang=${encodeURIComponent(language)}` : ""}">${T("다시 로그인해서 회수", "Sign in again and take it back")}</a></p>`
            : !tokenEnds ? "" : `<p>${T(`이 로그인은 ${clock(tokenEnds)}까지 쓸 수 있습니다. 변경이 그보다 늦게 끝나면 다시 로그인해서 회수해야 합니다.`, `This sign-in works until ${clock(tokenEnds)}. If the change ends later, you have to sign in again to take it back.`)}</p>`}
          <div class="ls-acts">${button("takeBack", T("지금 회수", "Take it back now"), true)}</div>`);
      }
      await new Promise(done => { waiting.wake = done; setTimeout(done, plan.poll_ms || 5000); });
    }
    const end = waiting?.end;
    show(`<p>${T("권한을 회수하고 있습니다. 창을 닫지 마세요.", "Taking the permission back. Keep this window open.")}</p>`);
    const row = await own("").then(now => { plan = now; return kit.given(state); }).catch(() => null);
    const back = { target: row || state.target };
    const details = row ? kit.details([back]) : [];
    if (row) await record("undo_started", 0, 0, details).catch(() => {});
    const problem = await kit.turnOff(back).catch(e => e.code || "failed");
    const noted = row && await record(problem ? "failed" : "undone", problem ? 0 : 1, problem ? 1 : 0, details).then(() => true, () => false);
    window.removeEventListener("beforeunload", keepOpen);
    waiting = null;
    if (!problem) tell("undone");
    const how = !end ? "" : end.made ? T("변경이 끝났습니다. ", "The change has ended. ") : T("변경하지 않고 끝났습니다. ", "It ended without a change. ");
    const undo = `/setup/logs?item=access&do=undo${row ? `&scope=&plan=${encodeURIComponent(row.key)}` : ""}${language ? `&lang=${encodeURIComponent(language)}` : ""}`;
    show(problem
      ? `${note(T("권한을 회수하지 못했습니다. ", "The permission was not taken back. ") + say(problem), "bad")}<p><a href="${undo}">${T("다시 로그인해서 회수", "Sign in again and take it back")}</a></p>`
      : `${note(how + T("권한을 회수하고 Azure에서 다시 읽어 확인했습니다.", "The permission is taken back, as read back from Azure."), "ok")}${noted ? "" : note(T("Azure에서는 회수했지만 결과를 FDAI에 기록하지 못했습니다.", "It is gone in Azure, but FDAI could not record the result."), "bad")}<div class="ls-acts">${button("close", T("닫기", "Close"), true)}</div>`);
  }
  const keepOpen = event => event.preventDefault();

  const ACT = {
    takeBack: () => { if (waiting) { waiting.now = true; waiting.wake?.(); } },
    sign: signIn, check, go, review, fill: () => fill(),
    back: () => first(),
    close: () => { window.close(); if (!window.closed) location.assign(item === "software" ? "/governance/rules?tab=vuln" : "/governance/rules?tab=watch"); },
    copy: async (el) => {
      await navigator.clipboard.writeText(commandText());
      el.textContent = T("복사했습니다", "Copied");
    },
    copyNext: async (el) => {
      await navigator.clipboard.writeText(el.previousElementSibling.textContent);
      el.textContent = T("복사했습니다", "Copied");
    },
  };
  box.addEventListener("click", async event => {
    const el = event.target.closest("[data-act]");
    if (!el || el.disabled) return;
    if (!el.dataset.act.startsWith("copy")) el.disabled = true;
    try { await ACT[el.dataset.act](el); } catch (error) { plan ? first(error.message) : show(note(error.message, "bad")); }
  });
  box.addEventListener("input", event => {
    const { amount } = event.target.dataset;
    if (item !== "budget" || !(amount || "people" in event.target.dataset)) return;
    kit.set(amount ? { amount, value: event.target.value } : { people: true, value: event.target.value });
    if (amount && !picked.has(amount)) {
      picked.add(amount);
      box.querySelector(`[data-pick="${CSS.escape(amount)}"]`).checked = true;
    }
  });
  box.addEventListener("change", event => {
    if ("amount" in event.target.dataset || "people" in event.target.dataset) return;
    if (event.target.dataset.policy) { kit.set({ policy: event.target.dataset.policy, checked: event.target.checked }); return; }
    if ("hours" in event.target.dataset) { kit.set({ hours: Number(event.target.value) }); return; }
    const { group, pick } = event.target.dataset;
    if ("storage" in event.target.dataset) { dropStorage = event.target.checked; return; }
    if ("all" in event.target.dataset) {
      states.filter(able).forEach(s => (event.target.checked ? picked.add(s.target.path) : picked.delete(s.target.path)));
      preview();
      box.querySelector("[data-all]")?.focus();
      return;
    }
    if (pick) {
      event.target.checked ? picked.add(pick) : picked.delete(pick);
      // A redraw would take the click on the next button away from somebody who just typed an amount.
      if (kit && !undoing) return;
      preview();
      box.querySelector(`[data-pick="${CSS.escape(pick)}"]`)?.focus();
      return;
    }
    if (group) event.target.checked ? left.delete(group) : left.add(group);
    if ("place" in event.target.dataset) workspace = Number(event.target.value);
    if (left.size === plan.groups.length && item === "entra") { left.delete("audit"); }
    first();
    box.querySelector(group ? `[data-group="${group}"]` : "[data-place]")?.focus();
  });

  // The token goes to the page that asked, over a channel with a name that only the two know.
  async function lend() {
    const chat = new BroadcastChannel(`fdai-once-${lendTo}`);
    try {
      if (!plan.sign_in) throw new Error(T("이 콘솔에는 Microsoft 로그인 앱이 없어 본인 권한으로 읽을 수 없습니다.", "This Console has no Microsoft sign-in app, so it cannot read with your rights."));
      if (!cameBack) { show(`<p>${T("Microsoft 로그인으로 이동합니다.", "Going to the Microsoft sign-in.")}</p>`); return await signIn(); }
      await finishSignIn();
      chat.postMessage({ token });
      token = "";
      show(note(T("채팅에서 다시 읽고 있습니다. 이 창은 닫아도 됩니다.", "The chat is reading again. You can close this window.")));
      setTimeout(() => window.close(), 600);
    } catch (error) {
      chat.postMessage({ error: error.message });
      show(note(error.message, "bad"));
    }
  }

  (async () => {
    show(`<p>${T("설정을 읽고 있습니다.", "Reading the setup.")}</p>`);
    try {
      plan = await own("");
      if (lendTo) return await lend();
      if (!plan.workspaces.length && !kit) {
        show(note(plan.workspace_configured
          ? T("FDAI가 읽는 작업 영역을 리소스 목록에서 찾지 못했습니다. 관제 범위에 그 구독이 있는지 확인하세요.", "The workspace that FDAI reads is not in the resource list. Check that its subscription is monitored.")
          : T("기록을 받을 Log Analytics 작업 영역이 아직 정해지지 않았습니다. 환경 설정에서 먼저 정하세요.", "No Log Analytics workspace is set yet. Set it in the environment settings first."), "bad"));
        return;
      }
      if (kit?.targets && !kit.targets(undoing).length) { show(note(kit.none)); return; }
      if (!plan.targets.length) { show(note(T("해당하는 리소스가 없습니다.", "There is no such resource."))); return; }
      workspace = Math.max(0, Math.min(Number(kept.workspace) || 0, plan.workspaces.length - 1));
      if (!plan.may_change) {
        show(note(kit ? kit.ownerOnly : T("콘솔에 로그인한 기여자 이상만 켤 수 있습니다.", "Only a signed-in Contributor or higher can turn this on."), "bad") + commandPart());
        return;
      }
      if (!plan.sign_in && !plan.cli_sign_in) {
        show(note(kit ? kit.noApp : T("이 콘솔에는 Microsoft 로그인 앱이 없습니다. 아래 명령을 쓰세요.", "This Console has no Microsoft sign-in app. Use the command below.")) + commandPart());
        return;
      }
      if (!cameBack) return first();
      await finishSignIn();
      await check();
    } catch (error) { plan ? first(error.message) : show(note(error.message, "bad")); }
  })();
})();
