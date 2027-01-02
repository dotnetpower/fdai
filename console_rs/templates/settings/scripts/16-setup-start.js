// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

/* FDAI Console v1 - Settings: "FDAI 준비하기", the second tab of the monitoring scope.
 *
 * One card for each connection: what it is for, its state, the accounts and permissions it uses, what it costs and
 * which addresses a firewall must let through. Simple connections are made in the card. Logs open the setup
 * window, because Azure asks for the person's own sign-in. The accounts are those of the screen "사용자 · 권한".
 */
(function () {
  "use strict";

/* @include: shared/repository-problems.js */

  const PANEL = "settings-scope";
  const LIGHT = ["logs", "alerts"]; // worth doing first
  const MAX_FILE = 4 * 1024 * 1024;
  const MAX_FILES = 10;
  const FILES = ".pdf,.docx,.pptx,.md,.markdown,.txt";
  const P = window.fdaiPeoplePanels;
  const { t, el } = P;
  const parts = () => P.parts();
  const kit = () => window.fdaiSetupStart;
  const byId = (id) => document.getElementById(id);
  const list = (v) => (Array.isArray(v) ? v : []);
  const low = (v) => String(v || "").toLowerCase();
  const isEn = () => low(document.documentElement.lang).startsWith("en");

  let got = null; // the last answers
  let accounts = null; // GET /settings/iam/identities
  let states = null;
  let open = "";
  let run = 0;
  const forms = {}; // key: the form, kept while the page lives so nothing typed is lost
  const notes = {}; // key: what the last step said
  const ui = { channel: "", service: "github", files: [] };

  /* ---------- Words ---------- */

  const ICONS = {
    sub: "M8 18a4 4 0 1 1 0-8 4 4 0 0 1 0 8Zm3-7 8-8M16 6l3 3", logs: "M5 3h14v18H5zM9 8h6M9 12h6M9 16h3", alerts: "M6 16v-5a6 6 0 0 1 12 0v5l2 2H4zM10 21h4",
    docs: "M4 5c3-1.500 6-1 8 1 2-2 5-2.500 8-1v14c-3-1.500-6-1-8 1-2-2-5-2.500-8-1zM12 6v14", repo: "m8 7-5 5 5 5M16 7l5 5-5 5M14 4l-4 16",
  };
  const LOG_TEXT = {
    resources: [["앱 · Key Vault · AI 서비스 기록", "App, Key Vault and AI service logs"], ["앱 오류로 원인을 찾고 비밀 조회 이상을 알아챕니다", "Finds causes in app errors and notices unusual reads of secrets"], ["기록 양만큼 저장 요금", "Charged by the amount stored"]],
    entra: [["로그인 · 관리자 기록", "Sign-in and admin logs"], ["이상한 로그인과 관리자 역할 부여를 알아챕니다", "Notices unusual sign-ins and new administrators"], ["기록 양만큼 저장 요금", "Charged by the amount stored"]],
    activity: [["구독 활동 로그", "Activity log of the subscriptions"], ["누가 무엇을 바꿨는지 바로 알고 오래 찾아봅니다", "Shows at once who changed what, and keeps it"], ["추가 요금 없음", "No extra cost"]],
  };
  const LOG_STATE = {
    on: ["live", "켜짐", "On"], waiting: ["live", "첫 기록 대기", "Waiting for logs"], part: ["sre", "일부만", "Partly"], off: ["neutral", "꺼짐", "Off"], unknown: ["neutral", "미측정", "Not measured"],
  };
  const CARD_STATE = { on: ["live", "연결됨", "Connected"], part: ["sre", "일부만", "Partly"], off: ["neutral", "연결 안 함", "Not connected"], unknown: ["neutral", "미측정", "Not measured"] };
  const mark = (s) => parts().badge(t(s[1], s[2]), s[0]);

  /* ---------- Accounts and permissions ---------- */

  const onComputer = () => accounts?.own?.sign_in === "azure_cli";
  const PART_NAME = { core: ["판단 서비스", "core service"], console: ["콘솔", "console"] };
  const SCOPE_NAME = { watched_scope: ["관제하는 범위", "Watched scope"], key_vault_secret: ["Key Vault 비밀값 하나", "One Key Vault secret"], mail_connection: ["메일 연결 하나", "One mail connection"] };

  /** The managed identity of one part of this installation, from the same answer as the accounts screen. */
  function identity(part) {
    const place = low(accounts?.own?.place);
    if (!place) return null;
    for (const item of list(accounts.deployment_identities?.identities)) {
      if (item.entry_id !== `installed-${part}`) continue;
      const i = list(item.observed_instances).find((x) => low(x.resource_id).startsWith(`${place}/`));
      if (i) return { item, i };
    }
    return null;
  }

  // Every role that a connection needs, with whether Azure has it. A gap of the access screen wins,
  // because it also knows a role that is missing on only some of the subscriptions.
  function rolesOf(found, wanted) {
    const gaps = window.fdaiAccessGaps?.missing() || [];
    return wanted.map((name) => {
      const row = list(found.item.role_diff_rows).find((r) => low(r.role_name) === low(name) && r.kind === "expected");
      const gap = gaps.find((g) => low(g.role) === low(name) && (low(g.name) === low(found.i.name) || list(g.parts).some((p) => low(p.principal) === low(found.i.principal_id))));
      return { name, gap, where: row?.expected_scope_kind, state: gap || row?.status === "missing_required" ? "missing" : ["satisfied", "scope_escalated"].includes(row?.status) ? "has" : row?.status === "optional_not_assigned" ? "later" : "unknown" };
    });
  }

  const managed = (job, part, roles, note) => ({ job, part, roles, note });
  const other = (job, name, note) => ({ job, name, note });
  const SECRET = () => t("Key Vault에 보관하고 화면에는 다시 나오지 않습니다", "Kept in Key Vault and never shown again");

  function uses(key) {
    if (key === "sub") return [managed(t("읽기", "Reading"), "core", ["Reader", "Monitoring Reader", "Cost Management Reader", "Security Reader"])];
    if (key === "logs") return [
      managed(t("원인과 이상 찾기", "Finding causes"), "core", ["Log Analytics Reader"]),
      managed(t("화면과 채팅", "Screens and chat"), "console", ["Log Analytics Reader"]),
      other(t("기록 켜기", "Turning on"), t("내 Azure 로그인", "Your own Azure sign-in"), t("켤 때 한 번만 씁니다. 관리 ID에는 설정을 바꾸는 권한을 주지 않습니다", "Used once. The managed identities get no right to change settings")),
    ];
    if (key === "alerts" && channel() === "mail") return [
      managed(t("메일 요청", "Asking for mail"), "core", [], t("역할 대신, 메일을 보내는 Logic App이 이 계정만 받습니다", "No role: the Logic App that sends mail accepts only this account")),
      managed(t("메일 연결 관리", "Managing the connection"), "console", ["Logic App Contributor"]),
      other(t("보내는 사람", "Sender"), t("로그인한 메일 계정", "The mail account that signs in"), t("로그인은 Azure가 보관하며 FDAI는 볼 수 없습니다", "Azure keeps the sign-in and FDAI cannot see it")),
    ];
    if (key === "alerts") {
      const what = channel() === "teams" ? t("웹훅 주소", "webhook address") : t("봇 토큰", "bot token");
      return [
        other(t("보내기", "Sending"), t("관리 ID를 쓰지 않음", "No managed identity"), t(`${what}로 보냅니다`, `Sent with the ${what}`)),
        managed(t(`${what} 보관`, `Keeping the ${what}`), "console", ["Key Vault Secrets Officer"], SECRET()),
        managed(t("꺼내 쓰기", "Using it"), "core", ["Key Vault Secrets User"]),
      ];
    }
    if (key === "docs") return [other(t("보관", "Keeping"), t("관리 ID를 쓰지 않음", "No managed identity"), t("FDAI 데이터베이스에 저장하고 거기서 찾습니다", "Stored in the FDAI database and searched there"))];
    return [
      other(t("읽기", "Reading"), t("관리 ID를 쓰지 않음", "No managed identity"), t("공개 저장소는 로그인 없이, 비공개 저장소는 읽기 토큰으로 읽습니다", "A public repository needs no sign-in, a private one a read token")),
      managed(t("토큰 보관", "Keeping the token"), "console", ["Key Vault Secrets Officer"], t("비공개 저장소를 연결할 때만 씁니다", "Only for a private repository")),
    ];
  }

  // What a row can show: a real account, the sign-in of this computer, or that it is not known.
  function resolve(use) {
    if (!use.part) return { ...use, kind: "other" };
    if (!accounts || accounts.failed) return { ...use, kind: "unread" };
    if (onComputer()) return { ...use, kind: "computer" };
    const found = identity(use.part);
    return found ? { ...use, kind: "managed", found, rows: rolesOf(found, use.roles) } : { ...use, kind: "unknown" };
  }
  const lacking = (key) => uses(key).map(resolve).some((u) => list(u.rows).some((r) => r.state === "missing"));

  // What the connected places use, or the one that is chosen now.
  function keysOfAlerts() {
    const kinds = states.alerts.places.length ? states.alerts.places.map((p) => p.kind) : [channel()];
    const used = [kinds.includes("teams") && t("웹훅 주소", "a webhook address"), kinds.some((k) => ["slack", "telegram"].includes(k)) && t("봇 토큰", "a bot token")].filter(Boolean);
    return t(`관리 ID 대신 ${used.join(", ")}`, `Uses ${used.join(" and ")}, no managed identity`);
  }

  /** One line for the closed card. */
  function usedBy(key) {
    const rows = uses(key).map(resolve);
    if (rows[0].kind === "other") return { alerts: keysOfAlerts(), docs: t("관리 ID를 쓰지 않음", "No managed identity"), repo: t("관리 ID 대신 공개 접근이나 읽기 토큰", "Public access or a read token, no managed identity") }[key];
    const names = [...new Set(rows.filter((u) => u.kind === "managed").map((u) => u.found.i.name))];
    if (names.length) return t(`관리 ID ${names.join(", ")}`, `Managed identity ${names.join(", ")}`);
    return rows[0].kind === "computer" ? t("관리 ID 대신 이 컴퓨터의 Azure 로그인", "The Azure sign-in of this computer, no managed identity") : accounts ? t("관리 ID 확인 못 함", "Managed identity not known") : "";
  }

  function accountRow(u) {
    const text = el("div", "ss-who-text"), end = el("div", "ss-who-end");
    const say = (name, ...lines) => text.append(el("strong", "", name), ...lines.filter(Boolean).map((l) => el("small", "", l)));
    if (u.kind === "managed") {
      const { item, i } = u.found;
      const roles = el("div", "ss-roles", ...u.rows.map((r) => el("span", r.state === "missing" ? "is-missing" : "", r.state === "missing" ? t(`${r.name} 없음`, `${r.name} missing`) : r.state === "later" ? t(`${r.name} 아직 없음`, `${r.name} not yet`) : r.state === "unknown" ? t(`${r.name} 미측정`, `${r.name} not measured`) : r.name)));
      const where = SCOPE_NAME[u.rows[0]?.where];
      const sub = window.fdaiSubscriptionName?.(i.resource_id) || "";
      say(i.name, [t(`${PART_NAME[u.part][0]}의 관리 ID`, `Managed identity of the ${PART_NAME[u.part][1]}`), sub].filter(Boolean).join(" · "));
      if (u.rows.length) text.append(roles);
      if (where || u.note) text.append(el("small", "", [where && t(...where), u.note].filter(Boolean).join(" · ")));
      const gone = u.rows.filter((r) => r.state === "missing");
      if (gone.length) {
        end.append(mark(["sre", "권한 없음", "Missing"]));
        const gap = gone.map((r) => r.gap).find(Boolean);
        if (gap) end.append(parts().button({ label: t("권한 주기", "Give it"), onClick: (ev) => window.fdaiAccessGaps.openRow(gap, ev.currentTarget) }));
      } else if (u.rows.length && u.rows.every((r) => r.state === "has")) end.append(mark(["live", "권한 있음", "Granted"]));
      else if (u.rows.some((r) => r.state === "later")) end.append(mark(["neutral", "쓸 때 필요", "Needed for this"]));
      const portal = parts().portal(i.resource_id, "overview", P.data("iam")?.data?.self?.principal?.tenant_id);
      if (portal) {
        const link = parts().button({ label: "Azure Portal", kind: "quiet", href: portal, hint: t("열린 화면의 'Azure 역할 할당'에서 모든 권한을 봅니다", "“Azure role assignments” on that page lists every permission") });
        link.target = "_blank";
        link.rel = "noopener noreferrer";
        link.setAttribute("aria-label", t(`${i.name}을 Azure Portal에서 열기`, `Open ${i.name} in the Azure portal`));
        end.append(link);
      }
      if (item.verification_status === "over_privileged") end.prepend(mark(["sec", "금지된 권한 있음", "Forbidden permission"]));
    } else if (u.kind === "computer") {
      say(t("이 컴퓨터의 Azure 로그인", "The Azure sign-in of this computer"), t("FDAI가 이 컴퓨터에서 실행되어 관리 ID를 쓰지 않습니다. 로그인한 사람의 권한으로 읽습니다.", "FDAI runs on this computer and uses no managed identity. It reads with the rights of the signed-in person."));
      if (u.roles[0]?.startsWith("Key Vault")) text.replaceChildren(el("strong", "", t("이 컴퓨터의 설정 파일", "The settings file of this computer")), el("small", "", t("FDAI가 이 컴퓨터에서 실행되어 Key Vault와 관리 ID를 쓰지 않습니다.", "FDAI runs on this computer and uses neither Key Vault nor a managed identity.")));
      else if (u.roles.length) text.append(el("small", "", t(`Azure에 설치하면 쓰는 역할: ${u.roles.join(", ")}`, `Roles used when installed in Azure: ${u.roles.join(", ")}`)));
    } else if (u.kind === "other") say(u.name, u.note);
    else if (u.kind === "unread") say(accounts ? t("읽지 못함", "Could not be read") : t("확인하는 중", "Checking"), t("계정 목록을 읽은 뒤 표시합니다.", "Shown once the list of accounts is read."));
    else {
      say(t(`${PART_NAME[u.part][0]}의 관리 ID`, `Managed identity of the ${PART_NAME[u.part][1]}`), t("리소스 목록에서 아직 찾지 못했습니다. FDAI가 설치된 구독을 관제 범위에 넣으면 나옵니다.", "Not found in the inventory yet. It appears once the subscription of FDAI is in the scope."), u.roles.length ? t(`필요한 역할: ${u.roles.join(", ")}`, `Needed roles: ${u.roles.join(", ")}`) : u.note);
      end.append(mark(["neutral", "미측정", "Not measured"]));
    }
    return el("li", "", el("span", "ss-who-job", u.job), text, end);
  }

  function accountsBox(key) {
    const rows = uses(key).map(resolve);
    // On a computer two parts of FDAI use the same sign-in, so it is shown once.
    const seen = new Set();
    const shown = rows.filter((u) => {
      const id = u.kind === "computer" && !u.roles[0]?.startsWith("Key Vault") ? "cli" : u.kind === "computer" ? "file" : "";
      if (id && seen.has(id)) return false;
      if (id) seen.add(id);
      return true;
    });
    const head = el("div", "ss-h", el("h4", "", t("연결에 쓰는 계정과 권한", "Accounts and permissions")));
    if (rows.some((u) => u.part)) head.append(parts().button({ label: t("모든 계정 보기", "All accounts"), kind: "quiet", href: "/settings/iam?tab=iam-identities" }));
    return el("div", "", head, el("ul", "ss-who", ...shown.map(accountRow)));
  }

  /* ---------- Cost and firewall ---------- */

  const NETWORK = { teams: ["teams"], slack: ["slack"], telegram: ["telegram"], mail: ["mail-logic-app"], github: ["code-github"], gitlab: ["code-gitlab"], "azure-devops": ["code-azure-devops"] };
  function needs(key) {
    const cost = key === "logs" ? t("기록마다 다릅니다. 켜기 전에 한 달 예상 요금을 보여 줍니다", "Differs for each kind. The expected cost of a month is shown before you turn it on") : t("없음", "None");
    const box = el("dl", "ss-need", el("div", "", el("dt", "", t("비용", "Cost")), el("dd", "", cost)));
    const feature = key === "alerts" ? NETWORK[channel()] : key === "repo" ? NETWORK[ui.service] : null;
    const dd = el("dd", "", feature ? parts().loading(1) : t("더 열 주소가 없습니다", "No further address"));
    box.append(el("div", "", el("dt", "", t("방화벽에서 열 주소", "Addresses to open in the firewall")), dd));
    if (feature) {
      window.fdaiFirewallNeeds.pick(...feature).then(
        (f) => dd.replaceChildren(el("code", "cell-mono", f.lines.join("\n")), f.network === "this_computer" ? el("small", "", t("이 컴퓨터에서 실행 중이라 회사 방화벽이 막을 때만 엽니다.", "FDAI runs on this computer, so open them only if a company firewall blocks them.")) : "", f.actions),
        () => dd.replaceChildren(t("주소를 불러오지 못했습니다", "The addresses could not be read")),
      );
    }
    return box;
  }

  /* ---------- Talking to the server ---------- */

  async function send(path, body, method = "POST") {
    const headers = { ...(window.fdaiV1Live?.getAuthHeaders?.() || {}), "Content-Type": "application/json", "Idempotency-Key": `setup-start-${crypto.randomUUID?.() || Date.now()}` };
    const res = await fetch(`/api/v1${path}`, { method, credentials: "same-origin", headers, body: JSON.stringify(body || {}) }).catch(() => null);
    return { ok: Boolean(res?.ok), status: res?.status || 0, data: await res?.json().catch(() => null) };
  }
  const codeOf = (r) => String(r.data?.error?.code || r.data?.error || "");
  function refused(r) {
    if (!r.status) return t("서버에 연결하지 못했습니다. 잠시 후 다시 시도해 주세요.", "The server could not be reached. Try again in a moment.");
    if (r.status === 401) return t("로그인이 끝났습니다. 다시 로그인하세요.", "Your sign-in has ended. Sign in again.");
    if (r.status === 403) return codeOf(r) === "settings_writes_disabled" ? t("이 콘솔은 읽기 전용이라 저장할 수 없습니다.", "This console is read only, so nothing was saved.") : t("소유자만 연결할 수 있습니다.", "Only an owner can connect this.");
    return t("저장하지 못했습니다. 넣은 내용은 그대로 두었습니다. 잠시 후 다시 시도해 주세요.", "Not saved. What you entered is still here. Try again in a moment.");
  }
  const note = (key, ...nodes) => {
    const box = el("div", "ss-note", ...nodes);
    box.setAttribute("role", "status");
    notes[key] = box;
    drawCard(key);
  };
  const clear = (key) => { delete notes[key]; };

  function field(label, control, hint) {
    const id = `ss-${Math.random().toString(36).slice(2, 9)}`;
    const name = el("label", "", label), small = el("small", "", hint || "");
    name.htmlFor = id;
    Object.assign(control, { id });
    small.id = `${id}-hint`;
    control.setAttribute("aria-describedby", small.id);
    const box = el("div", "ss-field", name, control, small);
    box.say = (text, bad) => {
      small.textContent = text || hint || "";
      small.classList.toggle("is-bad", Boolean(text && bad));
      control.toggleAttribute("aria-invalid", Boolean(text && bad));
    };
    return box;
  }
  const input = (props) => Object.assign(el("input", "cs-input"), { type: "text", autocomplete: "off", spellcheck: false, ...props });
  function choice(name, options, chosen, onPick) {
    return el("div", "ss-pick", ...options.map(([id, label]) => {
      const radio = Object.assign(el("input", ""), { type: "radio", name, value: id, checked: id === chosen });
      radio.addEventListener("change", () => onPick(id));
      return el("label", "", radio, label);
    }));
  }
  function form(submitLabel, onSubmit, ...kids) {
    const button = Object.assign(el("button", "cs-btn cs-btn-accent", submitLabel), { type: "submit" });
    button.setAttribute("data-action-surface", "none");
    const node = el("form", "ss-form", ...kids, el("div", "ss-acts", button));
    node.noValidate = true;
    node.addEventListener("submit", async (ev) => {
      ev.preventDefault();
      if (button.disabled) return;
      button.disabled = true;
      button.textContent = t("확인하는 중", "Checking");
      try { await onSubmit(node); } finally { button.disabled = false; button.textContent = submitLabel; }
    });
    return node;
  }

  /* ---------- Logs ---------- */

  function openLogs(item) {
    const url = `/setup/logs?item=${item}&lang=${isEn() ? "en" : "ko"}`;
    if (!window.open(url, "fdai-log-setup", "popup,width=740,height=880")) location.assign(url);
  }
  function logsBody() {
    return el("div", "", el("h4", "", t("받을 기록", "Logs to receive")), el("ul", "ss-rows", ...kit().LOGS.map((id) => {
      const s = states.logs.logs[id], [title, why, cost] = LOG_TEXT[id].map((x) => t(...x));
      const end = el("div", "ss-who-end", mark(LOG_STATE[s]));
      end.append(parts().button({ label: s === "on" || s === "waiting" ? t("설정 보기", "See the setting") : t("켜기", "Turn on"), kind: s === "on" || s === "waiting" ? "quiet" : "normal", onClick: () => openLogs(id) }));
      end.lastChild.setAttribute("aria-label", `${title}: ${end.lastChild.textContent}`);
      return el("li", "", el("div", "ss-who-text", el("strong", "", title), el("small", "", `${why} · ${cost}`)), end);
    })));
  }

  /* ---------- Where alerts go ---------- */

  const CHANNELS = () => [["teams", "Teams"], ["slack", "Slack"], ["telegram", "Telegram"], ["mail", t("메일", "Mail")]];
  const channel = () => ui.channel || states?.alerts.places?.[0]?.kind || "teams";

  function goToChannel(kind) {
    window.fdaiV1NavigatePanel("settings-integrations");
    if (kind === "mail") {
      window.fdaiSettingsDelivery.setTab("mail", { push: false });
      byId("slGraphMailCard")?.scrollIntoView({ block: "start" });
    } else {
      window.fdaiSettingsDelivery.setTab("channels", { push: false });
      document.querySelector(`[data-a1-provider="${kind}"]`)?.click();
      byId("slIntChannelsCard")?.scrollIntoView({ block: "start" });
    }
  }

  async function testChannel(kind) {
    const r = await send(`/settings/integrations/a1-channel/${kind}-send-test`, {});
    window.dispatchEvent(new Event("fdai:test-alert-sent"));
    const name = CHANNELS().find(([id]) => id === kind)[1];
    if (r.ok && r.data?.ok !== false) return note("alerts", el("strong", "", t(`${name}에 시험 메시지를 보냈습니다.`, `A test message was sent to ${name}.`)), el("span", "", t("받는 곳에 보이는지 확인하세요.", "Check that it is there.")));
    if ([401, 403].includes(r.status)) return note("alerts", el("strong", "", refused(r)));
    return note("alerts", window.fdaiConnect.testProblem(kind, r.data, [parts().button({ label: t("다시 보내기", "Send again"), onClick: () => testChannel(kind) })]));
  }

  function teamsForm() {
    const address = input({ type: "password", placeholder: "https://" });
    const box = field(t("Teams 웹훅 주소", "Teams webhook address"), address, t("Teams 채널의 워크플로에서 복사한 주소입니다.", "Copied from a workflow of the Teams channel."));
    address.addEventListener("input", () => { const seen = window.fdaiConnect.checkTeamsAddress(address.value); box.say(seen?.text, seen?.stop || seen?.tone === "bad"); });
    const node = form(t("연결하고 시험 메시지 보내기", "Connect and send a test message"), async () => {
      clear("alerts");
      const raw = address.value.trim();
      const seen = window.fdaiConnect.checkTeamsAddress(raw);
      if (!raw || seen?.stop) {
        box.say(raw ? seen.text : t("웹훅 주소를 붙여넣으세요.", "Paste the webhook address."), true);
        address.focus();
        return;
      }
      const r = await send("/settings/integrations/a1-channel/teams-config", { webhook_url: raw });
      if (!r.ok) {
        box.say(codeOf(r) === "unsafe_webhook_url" ? t("이 주소로는 보낼 수 없습니다. https://로 시작하는 Teams 주소를 모두 붙여넣으세요.", "FDAI cannot send to this address. Paste the whole Teams address.") : refused(r), true);
        return;
      }
      address.value = "";
      box.say("");
      await refresh();
      await testChannel("teams");
    }, box);
    node.querySelector(".ss-acts").append(parts().button({ label: t("주소 만드는 방법", "How to get the address"), kind: "quiet", onClick: () => goToChannel("teams") }));
    return node;
  }

  function alertsBody() {
    const places = list(states.alerts.places), kind = channel(), name = CHANNELS().find(([id]) => id === kind)[1];
    const here = places.find((p) => p.kind === kind);
    const body = [];
    if (places.length) {
      body.push(el("div", "", el("h4", "", t("연결된 곳", "Connected")), el("ul", "ss-rows", ...places.map((p) => {
        const end = el("div", "ss-who-end", mark(CARD_STATE.on));
        if (p.can_test && allowed()) end.append(parts().button({ label: t("시험 메시지 보내기", "Send a test message"), onClick: () => testChannel(p.kind) }));
        return el("li", "", el("div", "ss-who-text", el("strong", "", p.name), p.place ? el("small", "", p.place) : null), end);
      }))));
    }
    body.push(el("div", "", el("h4", "", places.length ? t("바꾸거나 더 연결", "Change or connect another") : t("받을 곳", "Where to")), choice("ssChannel", CHANNELS(), kind, (id) => { ui.channel = id; clear("alerts"); drawCard("alerts", 'input[name="ssChannel"]:checked'); })));
    if (!allowed()) return body;
    if (kind === "teams" && !here) body.push(forms.teams ||= teamsForm());
    else {
      const about = { teams: t("주소를 바꾸거나 Teams 안에서 질문하는 앱을 만듭니다.", "Change the address, or create the app for questions inside Teams."), slack: t("앱을 만들고 토큰을 넣은 뒤 채널을 고릅니다. 단계마다 안내가 나옵니다.", "Create an app, enter its tokens and choose a channel. Each step is explained."), telegram: t("봇을 만들고 토큰을 넣은 뒤 채팅을 고릅니다. 단계마다 안내가 나옵니다.", "Create a bot, enter its token and choose a chat. Each step is explained."), mail: t("보내는 메일 계정으로 로그인하고 받을 주소를 정합니다.", "Sign in with the sender account and choose who receives mail.") }[kind];
      body.push(el("div", "ss-acts", parts().button({ label: here ? t(`${name} 설정 열기`, `Open the ${name} settings`) : t(`${name} 연결하기`, `Connect ${name}`), kind: here ? "normal" : "main", onClick: () => goToChannel(kind) }), el("span", "sl-soft", about)));
    }
    return body;
  }

  /* ---------- Documents ---------- */

  const DOC_WHY = [
    [/malware signature/i, ["악성코드 시험 문자열이 들어 있습니다", "it holds a malware test signature"]], [/executable binary/i, ["실행 파일입니다", "it is a program"]],
    [/magic bytes|OOXML/i, ["파일 내용이 확장자와 다릅니다", "the content does not match the extension"]], [/active scripts/i, ["PDF에 실행되는 스크립트가 있습니다", "the PDF holds a script"]],
    [/macro-enabled/i, ["매크로가 들어 있습니다", "it holds macros"]], [/maximum limit/i, ["4MB보다 큽니다", "it is over 4 MB"]], [/empty files/i, ["빈 파일입니다", "it is empty"]],
  ];
  const base64 = (file) => new Promise((done, fail) => { const r = new FileReader(); r.onload = () => done(String(r.result || "")); r.onerror = fail; r.readAsDataURL(file); });

  // Reads one file and stores it. Answers null, or why it was left out.
  async function addDocument(file) {
    if (file.size > MAX_FILE) return t("4MB보다 큽니다", "it is over 4 MB");
    const read = await send("/governance/documents/analyze-upload", { filename: file.name, collection: "sre-runbooks", content_base64: await base64(file) });
    const d = read.data?.data;
    const why = (r) => { const said = String(r.data?.error?.message || r.data?.error || ""), known = DOC_WHY.find(([re]) => re.test(said)); return known ? t(...known[1]) : refused(r); };
    if (!read.ok || !d) return why(read);
    const saved = await send("/governance/documents/commit-upload", {
      filename: d.filename, format: d.format, title: String(d.suggested_title || d.filename).trim(), collection: d.collection || "sre-runbooks", target_doc_id: null,
      blocks: d.blocks || [], markdown: d.markdown || "", artifact_sha256: d.artifact_sha256 || "", commit_message: "",
    });
    return saved.ok && saved.data?.persisted ? null : why(saved);
  }

  function docsForm() {
    const files = Object.assign(el("input", "ss-file"), { type: "file", multiple: true, accept: FILES });
    const box = field(t("파일", "Files"), files, t("PDF, Word, PowerPoint, Markdown, 텍스트. 한 파일 4MB까지, 한 번에 10개까지", "PDF, Word, PowerPoint, Markdown or text. Up to 4 MB each, 10 at a time"));
    files.addEventListener("change", () => box.say(""));
    return form(t("올리기", "Upload"), async () => {
      clear("docs");
      const chosen = [...files.files];
      if (!chosen.length) { box.say(t("파일을 먼저 고르세요.", "Choose a file first."), true); files.focus(); return; }
      if (chosen.length > MAX_FILES) { box.say(t("한 번에 10개까지 올릴 수 있습니다.", "Up to 10 files at a time."), true); return; }
      const left = [];
      for (const [n, file] of chosen.entries()) {
        box.say(t(`${chosen.length}개 중 ${n + 1}번째 파일을 읽는 중입니다: ${file.name}`, `Reading file ${n + 1} of ${chosen.length}: ${file.name}`));
        const why = await addDocument(file).catch(() => t("파일을 읽지 못했습니다", "the file could not be read"));
        if (why) left.push(el("li", "", `${file.name}: ${why}`));
      }
      const added = chosen.length - left.length;
      files.value = "";
      box.say("");
      await refresh();
      note("docs", el("strong", "", added ? t(`문서 ${added}건을 올렸습니다.`, `${added} document${added === 1 ? "" : "s"} uploaded.`) : t("올린 문서가 없습니다.", "No document was uploaded.")), ...(left.length ? [el("span", "", t("올리지 못한 파일", "Files that were left out")), el("ul", "", ...left)] : []));
    }, box);
  }

  /* ---------- Code repository ---------- */

  const SERVICES = [["github", "GitHub", "owner/repository"], ["gitlab", "GitLab", "group/project"], ["azure-devops", "Azure DevOps", "organization/project/repository"]];
  const repoProblem = (code) => (REPO_PROBLEMS[code] ? t(...REPO_PROBLEMS[code]) : "");

  function repoForm() {
    const name = input({ maxLength: 400 });
    const box = field(t("저장소", "Repository"), name, t("이름이나 브라우저 주소를 넣으세요. Markdown 문서를 최대 40건 읽습니다.", "Its name, or the address from the browser. Up to 40 Markdown documents are read."));
    const locked = Object.assign(el("input", ""), { type: "checkbox" });
    const code = Object.assign(el("input", ""), { type: "checkbox", checked: true });
    const token = el("div", "sl-soft");
    const paint = () => {
      const [id, label, example] = SERVICES.find(([key]) => key === ui.service);
      const has = (got.knowledge?.data || got.knowledge)?.repositories?.tokens?.[id];
      name.placeholder = example;
      token.hidden = !locked.checked;
      token.replaceChildren(has ? t(`저장된 ${label} 읽기 토큰을 씁니다.`, `The saved ${label} read token is used.`) : t(`저장된 ${label} 읽기 토큰이 없습니다. 먼저 저장하세요. `, `No ${label} read token is saved. Save one first. `));
      if (!has) token.append(parts().button({ label: t("실행 환경 설정 열기", "Open the environment settings"), kind: "quiet", href: "/settings/environment" }));
    };
    locked.addEventListener("change", paint);
    const node = form(t("읽어 보고 연결", "Read and connect"), async () => {
      clear("repo");
      if (!name.value.trim()) { box.say(t("저장소 이름을 넣으세요.", "Enter the repository."), true); name.focus(); return; }
      const r = await send("/governance/repositories", { service: ui.service, repository: name.value, folder: "", branch: "", with_token: locked.checked, with_code: code.checked });
      if (!r.ok || !r.data?.saved) { box.say(repoProblem(codeOf(r)) || refused(r), true); return; }
      name.value = "";
      box.say("");
      await refresh();
      note("repo", el("strong", "", t(`저장소를 연결하고 문서 ${list(r.data.data?.files).length}건을 가져왔습니다.`, `Connected, with ${list(r.data.data?.files).length} documents.`)));
    },
    el("div", "", el("h4", "", t("서비스", "Service")), choice("ssService", SERVICES, ui.service, (id) => { ui.service = id; box.say(""); paint(); drawCard("repo", 'input[name="ssService"]:checked'); })),
    box, el("label", "ss-check", code, t("코드도 읽습니다. 장애 원인을 물으면 관련 코드와 최근 변경을 찾습니다.", "Read the code too. Questions about a fault look up the code and its latest changes.")), el("label", "ss-check", locked, t("비공개 저장소입니다. 저장된 읽기 토큰을 씁니다.", "This is a private repository. Use the saved read token.")), token);
    node.paint = paint;
    paint();
    return node;
  }

  function repoBody() {
    const body = [];
    if (states.repo.repos.length) {
      body.push(el("div", "", el("h4", "", t("연결된 저장소", "Connected repositories")), el("ul", "ss-rows", ...states.repo.repos.map((r) => el("li", "",
        el("div", "ss-who-text", el("strong", "", r.repository), el("small", "", r.failure ? repoProblem(r.failure) || t("읽지 못했습니다", "Could not be read") : t(`문서 ${list(r.files).length}건`, `${list(r.files).length} documents`))),
        el("div", "ss-who-end", mark(r.failure ? ["sec", "읽지 못함", "Could not be read"] : CARD_STATE.on)))))));
    }
    if (allowed()) { body.push(forms.repo ||= repoForm()); forms.repo.paint(); }
    body.push(el("div", "ss-acts", parts().button({ label: t("코드 저장소 화면 열기", "Open the repositories screen"), kind: "quiet", href: "/governance/repositories" })));
    return body;
  }

  /* ---------- Check questions ---------- */

  // They go to the real chat, which names the data it read or says that it found none.
  function questions(key) {
    const s = states[key];
    if (key === "sub" && s.state === "on") return [t("지금 상태가 나쁜 리소스를 알려줘", "Which resources are unhealthy now?"), t("지켜보는 구독과 리소스 수를 알려줘", "How many subscriptions and resources are watched?")];
    if (key === "logs" && ["on", "part"].includes(s.state)) return [t("최근 24시간 오류 로그를 찾아줘", "Find the error logs of the last 24 hours"), t("최근 24시간 동안 오류가 가장 많은 앱은 어디야?", "Which app had the most errors in the last 24 hours?")];
    if (key === "docs" && s.state === "on") return [t("올린 운영 문서에서 장애 대응 절차를 찾아줘", "Find the incident procedure in our uploaded documents")];
    if (key === "repo" && s.state === "on") return [t("코드 저장소 문서에서 배포를 되돌리는 방법을 찾아줘", "Find how to roll back a deployment in the repository documents")];
    return [];
  }
  function questionsBox(key) {
    const all = questions(key);
    if (!all.length) return null;
    return el("div", "", el("h4", "", t("확인 질문", "Check questions")), el("div", "ss-asks", ...all.map((q) => parts().button({ label: q, onClick: () => { window.fdaiOpenChatWithPrompt(q, { autoSend: true }); } }))));
  }

  /* ---------- Cards ---------- */

  const allowed = () => kit().mayChange(got);
  const copyRequest = async (key) => {
    const text = t(`FDAI 콘솔의 '${kit().name(key)}' 연결을 부탁드립니다.\n${location.origin}${kit().URL}`, `Please connect “${kit().name(key)}” in the FDAI Console.\n${location.origin}${kit().URL}`);
    try { await navigator.clipboard.writeText(text); window.fdaiToast?.(t("보낼 글을 복사했습니다.", "The message is copied.")); } catch (_e) { window.fdaiToast?.(t("복사하지 못했습니다.", "Could not copy.")); }
  };

  function bodyOf(key) {
    const body = [questionsBox(key)];
    if (key === "sub") body.push(el("div", "ss-acts", parts().button({ label: t("관제 범위 바꾸기", "Change the scope"), onClick: () => show("scope", { push: true }) })));
    if (key === "logs") body.push(logsBody());
    if (key === "alerts") body.push(...alertsBody());
    if (key === "docs") {
      if (allowed()) body.push(forms.docs ||= docsForm());
      body.push(el("div", "ss-acts", parts().button({ label: t("문서 화면 열기", "Open the documents screen"), kind: "quiet", href: "/governance/documents" })));
    }
    if (key === "repo") body.push(...repoBody());
    if (notes[key]) body.push(notes[key]);
    if (!allowed() && key !== "sub") body.push(el("div", "ss-note", el("strong", "", t("소유자만 연결할 수 있습니다.", "Only an owner can connect this.")), el("div", "ss-acts", parts().button({ label: t("담당자에게 보낼 글 복사", "Copy a message for the owner"), onClick: () => copyRequest(key) }))));
    body.push(accountsBox(key), needs(key));
    return body.filter(Boolean);
  }

  function cardOf(key) {
    const s = states[key], isOpen = open === key, done = s.state === "on";
    const label = isOpen ? t("접기", "Close") : done ? t("보기", "View") : s.state === "off" ? t("연결", "Connect") : s.state === "part" && key === "logs" ? t("나머지 켜기", "Turn on the rest") : t("보기", "View");
    const svg = document.createElementNS("http://www.w3.org/2000/svg", "svg");
    svg.setAttribute("viewBox", "0 0 24 24");
    svg.setAttribute("aria-hidden", "true");
    const path = document.createElementNS("http://www.w3.org/2000/svg", "path");
    path.setAttribute("d", ICONS[key]);
    svg.append(path);
    const head = el("h3", "", kit().name(key));
    if (LIGHT.includes(key) && !done && s.state !== "unknown") head.append(mark(["live", "권장", "Recommended"]));
    head.append(mark(CARD_STATE[s.state]));
    if (lacking(key)) head.append(mark(["sre", "권한 없음", "Permission missing"]));
    const toggle = parts().button({ label, kind: LIGHT.includes(key) && !done && !isOpen ? "main" : "normal", onClick: () => { open = isOpen ? "" : key; draw(); document.querySelector(`[data-ss-card="${key}"] .ss-toggle`)?.focus({ preventScroll: true }); } });
    toggle.classList.add("ss-toggle");
    toggle.setAttribute("aria-expanded", String(isOpen));
    toggle.setAttribute("aria-label", `${kit().name(key)}: ${label}`);
    const by = usedBy(key);
    const node = el("section", `fp-card ss-card${isOpen ? " is-open" : ""}`, el("div", "ss-head", el("span", "ss-ico", svg), el("div", "ss-head-text", head, el("p", "", s.line), by ? el("p", "ss-by", by) : null), toggle));
    node.setAttribute("data-ss-card", key);
    node.setAttribute("aria-label", kit().name(key));
    if (isOpen) node.append(el("div", "ss-body", ...bodyOf(key)));
    return node;
  }

  function drawCard(key, focus) {
    const old = document.querySelector(`[data-ss-card="${key}"]`);
    if (!old || !states) return;
    const next = cardOf(key);
    old.replaceWith(next);
    if (focus) next.querySelector(focus)?.focus({ preventScroll: true });
  }

  // What FDAI can do with the connections of now.
  function abilities() {
    const logs = states.logs.logs || {}, live = (id) => ["on", "waiting"].includes(logs[id]);
    const from = (key) => (states[key].state === "unknown" ? "?" : states[key].state === "on" ? "y" : "n");
    const word = (s, key) => ({ y: t("가능", "Ready"), h: t("일부만 가능", "Partly ready"), n: t(`${kit().name(key)} 연결 후 가능`, `After you connect: ${kit().name(key)}`), "?": t("미측정", "Not measured") }[s]);
    const log = (id) => (logs[id] === "unknown" || !logs[id] ? "?" : live(id) ? "y" : logs[id] === "part" ? "h" : "n");
    const kept = ["docs", "repo"].filter((key) => states[key]), docs = kept.map(from);
    const turnOn = (id) => { const [ko, en] = LOG_TEXT[id][0]; return t(`'${ko}' 켠 뒤 가능`, `After you turn on: ${en}`); };
    return [
      ["sub", t("리소스와 설정 위반 찾기", "Find resources and rule violations"), from("sub")],
      ["sub", t("권한과 비용 변화 찾기", "Find changes of permissions and cost"), from("sub")],
      ["logs", t("누가 무엇을 바꿨는지 찾기", "Find who changed what"), log("activity"), turnOn("activity")],
      ["logs", t("오류 기록으로 장애 원인 찾기", "Find causes in error logs"), log("resources"), turnOn("resources")],
      ["logs", t("이상한 로그인 알아채기", "Notice unusual sign-ins"), log("entra"), turnOn("entra")],
      ["alerts", t("긴급한 일을 바로 알리기", "Report urgent matters at once"), from("alerts")],
      ...(kept.length ? [[kept[0], t("우리 회사 절차대로 답하기", "Answer with your own procedures"), docs.includes("y") ? "y" : docs.includes("?") ? "?" : "n"]] : []),
    ].map(([key, title, s, how]) => ({ key, title, s, sub: (s === "n" && how) || word(s, key) }));
  }
  function drawAbilities() {
    const MARKS = { y: "✓", h: "–", n: "○", "?": "?" };
    byId("slStartCan").replaceChildren(el("ul", "ss-can", ...abilities().map((a) => {
      const sign = el("i", `is-${a.s === "?" ? "u" : a.s}`, MARKS[a.s]);
      sign.setAttribute("aria-hidden", "true");
      const b = el("button", "", sign, el("span", "", el("strong", "", a.title), el("small", "", a.sub)));
      b.type = "button";
      b.setAttribute("data-action-surface", "none");
      b.addEventListener("click", () => { open = a.key; draw(); document.querySelector(`[data-ss-card="${a.key}"]`)?.scrollIntoView({ block: "nearest" }); document.querySelector(`[data-ss-card="${a.key}"] .ss-toggle`)?.focus({ preventScroll: true }); });
      return el("li", "", b);
    })));
  }

  function draw() {
    const box = byId("slStartCards");
    if (!box || !parts()) return;
    if (!states) { box.replaceChildren(parts().card({ title: t("연결 상태", "Connections"), body: [parts().loading(5)] })); byId("slStartCan").replaceChildren(parts().loading(5)); return; }
    box.replaceChildren(...kit().keys().map(cardOf));
    drawAbilities();
  }

  async function refresh({ quiet = false } = {}) {
    const mine = ++run;
    const [next, ids] = await Promise.all([kit().load(), parts().fetchJson("/api/v1/settings/iam/identities").catch((error) => ({ failed: error || true }))]);
    if (mine !== run) return;
    got = next;
    accounts = ids.failed && accounts && !accounts.failed ? accounts : ids;
    states = kit().judge(got);
    if (!quiet || !busy()) draw();
  }
  // A refresh in the background must not take the field away from under the hands of a person.
  const busy = () => Boolean(byId("slStartCards")?.contains(document.activeElement) && document.activeElement.matches("input, select, textarea"));

  /* ---------- Tabs ---------- */

  const query = () => new URLSearchParams(location.search);
  const item = () => query().get("item") || "";
  const tab = () => (query().get("tab") === "setup" || /^onb/i.test(item()) ? "setup" : "scope");
  const panel = () => byId("slScopeTabs")?.closest(".panel-view");
  const visible = () => Boolean(panel() && !panel().hidden);
  let shown = "";
  let channelOfLogs = null; // kept, because a browser may drop a channel that nothing refers to

  // The header names the tab that the menu marks.
  function nameOfPage() {
    const node = byId("activePanelTitle");
    if (node && visible()) node.textContent = shown === "setup" ? t("FDAI 준비하기", "Get FDAI ready") : t("관제 범위", "Monitoring Scope");
  }

  function show(key, { push = false } = {}) {
    if (push) {
      const url = new URL(location.href);
      if (key === "setup") url.searchParams.set("tab", "setup"); else url.searchParams.delete("tab");
      ["item", "open"].forEach((name) => url.searchParams.delete(name));
      if (url.href !== location.href) history.pushState({ panelId: PANEL }, "", url);
    }
    document.querySelectorAll("#slScopeTabs [data-scope-tab]").forEach((b) => {
      const on = b.dataset.scopeTab === key;
      b.classList.toggle("is-active", on);
      b.setAttribute("aria-selected", String(on));
      b.tabIndex = on ? 0 : -1;
    });
    document.querySelectorAll("[data-scope-pane]").forEach((p) => p.classList.toggle("is-off", p.dataset.scopePane !== key));
    document.querySelectorAll('#slUnifiedNav [data-sl-nav="settings-scope"]').forEach((b) => {
      const on = (b.dataset.scopeOpen || "scope") === key;
      b.classList.toggle("is-active", on);
      if (on) b.setAttribute("aria-current", "page"); else b.removeAttribute("aria-current");
    });
    const entered = shown !== key;
    shown = key;
    nameOfPage();
    if (/^onb/i.test(item())) byId("slOnbFold").open = true;
    if (key !== "setup" || !entered) return;
    if (kit().keys().includes(query().get("open"))) open = query().get("open");
    if (!states) draw();
    void window.fdaiAccessGaps?.refresh();
    void refresh();
  }
  // After a change of the page or of the address.
  function sync() {
    if (visible()) show(tab());
    else shown = "";
  }

  function start() {
    if (!byId("slScopeTabs")) return;
    byId("slScopeTabs").addEventListener("click", (ev) => { const b = ev.target.closest("[data-scope-tab]"); if (b) show(b.dataset.scopeTab, { push: true }); });
    // The menu has one entry for each of the two tabs.
    document.addEventListener("click", (ev) => {
      const b = ev.target.closest?.('#slUnifiedNav [data-sl-nav="settings-scope"]');
      if (!b) return;
      const key = b.dataset.scopeOpen || "scope";
      if (visible()) { ev.stopImmediatePropagation(); show(key, { push: true }); return; }
      if (key === "setup") window.setTimeout(() => { if (visible()) show(key, { push: true }); }, 20);
    }, true);
    window.addEventListener("popstate", () => window.setTimeout(sync));
    ["fdai:locale-change", "fdai:i18n-ready"].forEach((name) => window.addEventListener(name, () => {
      [forms, notes].forEach((kept) => Object.keys(kept).forEach((k) => delete kept[k])); // they hold words of the old language
      if (got) states = kit().judge(got);
      draw();
      window.setTimeout(nameOfPage);
    }));
    window.fdaiAccessGaps?.onChange(() => { if (states && shown === "setup" && visible() && !busy()) draw(); });
    // The setup window tells when a person turned something on.
    if (window.BroadcastChannel) {
      channelOfLogs = new BroadcastChannel(kit().CHANNEL);
      channelOfLogs.onmessage = () => { if (visible() && shown === "setup") void refresh({ quiet: true }); };
    }
    sync();
  }

  // The refresh button of the page, and the regular one that must not disturb a person who types.
  const reread = (quiet) => (visible() && shown === "setup" ? refresh({ quiet }) : undefined);
  window.fdaiSettingsSetupStart = { sync, show, reread };
  if (document.readyState === "loading") document.addEventListener("DOMContentLoaded", start, { once: true });
  else start();
})();
