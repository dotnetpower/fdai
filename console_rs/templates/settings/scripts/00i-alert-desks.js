// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

// Integrations, "incident response tools": PagerDuty, ServiceNow and the state of an alert in Azure Monitor.
// Each one is set up in its own fold and saved with one request. Core sends and reads (/api/v1/settings/alert-desks).
(() => {
  "use strict";

  const API = "/api/v1/settings/alert-desks";
  const P = window.fdaiPeoplePanels;
  const { t, el, num, count } = P;
  const page = () => window.FdaiParts;
  const byId = (id) => document.getElementById(id);
  const drafts = new Map(); // place -> what is typed, { note, busy, asked }
  const draftOf = (id) => drafts.get(id) || drafts.set(id, {}).get(id);
  let known = null;

  const NAMES = { pagerduty: () => "PagerDuty", servicenow: () => "ServiceNow", azure: () => t("Azure 경고 상태", "State of Azure alerts") };
  const ICONS = { pagerduty: "pulse", servicenow: "book", azure: "azure-alerts" };
  const WHAT = {
    pagerduty: () => t("긴급·높음 알림을 보내고, 확인과 해결을 양쪽에 똑같이 맞춥니다", "Sends critical and high alerts, and keeps checks and ends the same on both sides"),
    servicenow: () => t("긴급·높음 알림마다 인시던트를 만들고, 담당자와 작업 메모를 가져옵니다", "Creates an incident for each critical or high alert, and brings back the person and the work notes"),
    azure: () => t("FDAI에서 확인하거나 끝난 Azure 경고를 Azure Portal에서도 같은 상태로 바꿉니다", "An Azure alert that was checked or ended in FDAI gets the same state in the Azure portal"),
  };

  // [what happened, what to do]
  function problemText(place, code) {
    const name = NAMES[place.id]();
    return {
      desk_sign_in_refused: place.id === "pagerduty"
        ? [t("PagerDuty가 키를 받아들이지 않습니다", "PagerDuty does not accept the key"), t("연동 키와 지역이 맞는지 확인하세요.", "Check the integration key and the region.")]
        : place.id === "servicenow"
        ? [t("ServiceNow가 로그인 정보를 받아들이지 않습니다", "ServiceNow does not accept the sign-in"), t("API 키 또는 계정 이름과 암호를 다시 입력하세요.", "Enter the API key, or the name and password, again.")]
        : [t("FDAI가 Azure에 로그인하지 못했습니다", "FDAI could not sign in to Azure"), t("시스템 상태에서 Azure 연결을 확인하세요.", "Check the connection to Azure in the system health.")],
      desk_not_allowed: place.id === "azure"
        ? [t("경고 상태를 바꿀 권한이 없습니다", "FDAI may not change the state of alerts"), t("아래 명령으로 경고 상태만 바꾸는 권한을 주세요. 주고 나면 FDAI가 이어서 맞춥니다.", "Give it the right that only changes this state, with the commands below. FDAI then catches up by itself.")]
        : place.id === "servicenow"
        ? [t("이 계정으로 쓸 수 없는 인시던트가 있습니다", "This account may not use some incidents"), t("ServiceNow 관리자에게 인시던트를 만들고 읽고 고치는 역할(itil)을 요청하세요.", "Ask the ServiceNow administrator for the role that creates, reads and updates incidents (itil).")]
        : [t("읽기 키에 권한이 없습니다", "The read key lacks a permission"), t("PagerDuty에서 읽기 전용 API 키를 새로 만드세요.", "Create a new read-only API key in PagerDuty.")],
      desk_unreachable: [t(`${name}에 연결하지 못했습니다`, `${name} could not be reached`), t("방화벽에서 이 서비스의 주소가 열렸는지 확인하세요. FDAI가 30초마다 다시 시도합니다.", "Check that the firewall allows the addresses of this service. FDAI tries again every 30 seconds.")],
      desk_busy: [t(`${name}이(가) 요청이 많다고 거절했습니다`, `${name} refused because of too many requests`), t("할 일은 없습니다. FDAI가 다시 시도합니다.", "Nothing to do. FDAI tries again.")],
      desk_not_found: [t("이 주소에 인시던트 표가 없습니다", "There is no incident table at this address"), t("ServiceNow에 로그인할 때 쓰는 주소인지 확인하세요.", "Check that this is the address where you sign in to ServiceNow.")],
      desk_unreadable: [t("알 수 없는 답을 받았습니다", "The answer could not be read"), t("로그인 화면이 대신 열리는 주소일 수 있습니다. 주소와 로그인 방식을 확인하세요.", "The address may open a sign-in page instead. Check the address and the way to sign in.")],
    }[code] || [t(`${name}에서 오류가 났습니다`, `${name} had an error`), t("할 일은 없습니다. FDAI가 다시 시도합니다.", "Nothing to do. FDAI tries again.")];
  }

  const refusal = (code) => ({
    key_invalid: ["key", t("영문과 숫자 32자로 된 연동 키를 넣으세요.", "Enter the integration key of 32 letters and digits.")],
    token_invalid: ["token", t("빈칸 없이 키를 모두 붙여넣으세요.", "Paste all of the key, without spaces.")],
    address_invalid: ["address", t("https://로 시작하는 주소를 넣으세요. 예: https://회사이름.service-now.com", "Enter an address that starts with https://, such as https://company.service-now.com")],
    sign_in_invalid: ["sign_in", t("이 주소에 쓸 API 키 또는 계정이름:암호를 넣으세요.", "Enter the API key, or name:password, for this address.")],
    settings_writes_disabled: ["", t("이 콘솔에서는 설정을 바꿀 수 없습니다.", "Settings cannot be changed in this Console.")],
    locked_by_deployment: ["", t("설치할 때 정한 값이라 여기서 바꿀 수 없습니다.", "This value was set by the installation and cannot be changed here.")],
  })[code];

  function stateOf(p) {
    const azure = p.id === "azure";
    if (!p.set) return { text: azure ? t("꺼짐", "Off") : t("연결 안 함", "Not connected"), tone: "neutral" };
    if (!p.used) return { text: t("보내지 않음", "Not sending"), tone: "neutral" };
    if (p.problem) return p.problem === "desk_not_allowed" ? { text: t("권한 부족", "Permission missing"), tone: "sre" } : { text: t("연결 안 됨", "Not connected"), tone: "sec" };
    if (azure) return { text: t("켜짐", "On"), tone: "live" };
    return p.ok_at ? { text: t("연결됨", "Connected"), tone: "live" } : { text: t("설정됨", "Set up"), tone: "live" };
  }

  /** The commands for the narrow role. The name holds a part of the subscription, because a role name is used once. */
  function roleCommands(p) {
    const name = `FDAI alert state ${p.scope.split("/").pop().slice(0, 8)}`;
    const role = { Name: name, IsCustom: true, Description: "Reads Azure Monitor alerts and changes only their state.", Actions: ["Microsoft.AlertsManagement/alerts/read", "Microsoft.AlertsManagement/alerts/changestate/action"], AssignableScopes: [p.scope] };
    return [
      `az role definition create --role-definition '${JSON.stringify(role)}'`,
      `az role assignment create --assignee-object-id ${p.principal} --assignee-principal-type ServicePrincipal --role "${name}" --scope ${p.scope}`,
    ].join("\n\n");
  }

  async function copy(text) {
    try {
      await navigator.clipboard.writeText(text);
      window.fdaiToast(t("복사했습니다.", "Copied."));
    } catch (_e) {
      window.fdaiToast(t("복사하지 못했습니다. 글을 직접 선택해 복사하세요.", "Could not copy. Select the text and copy it."));
    }
  }

  /* ---------- Requests ---------- */

  function take(body) {
    known = { places: body.places, may_change: body.may_change };
    P.set("alert-desks", known);
  }

  async function load() {
    try {
      take(await page().fetchJson(API));
    } catch (e) {
      P.fail("alert-desks", e, load);
      if (!known) byId("slAlertDesks")?.replaceChildren(page().failure(e, load));
      return;
    }
    draw();
  }

  async function save(id, body, saved) {
    const d = draftOf(id);
    Object.assign(d, { busy: body.on ? t("저장하고 연결을 확인하는 중", "Saving and checking the connection") : t("저장하는 중", "Saving"), note: null, asked: false });
    draw();
    let answer = {};
    let ok = false;
    try {
      const res = await fetch(API, { method: "POST", headers: { "Content-Type": "application/json", accept: "application/json" }, body: JSON.stringify({ place: id, ...body }) });
      answer = await res.json().catch(() => ({}));
      ok = res.ok;
    } catch (_e) { /* told below */ }
    d.busy = "";
    if (ok) {
      drafts.delete(id);
      take(answer);
      const bad = answer.checked && answer.checked !== "ok" ? problemText({ id }, answer.checked) : null;
      if (bad) draftOf(id).note = { field: "", text: t(`저장했지만 아직 확인하지 못했습니다. ${bad[0]}. ${bad[1]}`, `Saved, but not checked yet. ${bad[0]}. ${bad[1]}`) };
      else window.fdaiToast(saved);
    } else {
      const code = String(answer.error_code || answer.error || "");
      const [field, text] = refusal(code) || (code.startsWith("desk_") ? ["", `${t("저장하지 않았습니다.", "Not saved.")} ${problemText({ id }, code).join(". ")}`]
        : ["", /owner|role|auth|sign|person|credential/.test(code) ? t("로그인한 Owner만 바꿀 수 있습니다.", "Only a signed-in Owner can change this.") : t("저장하지 못했습니다. 잠시 후 다시 시도해 주세요.", "Not saved. Try again in a moment.")]);
      d.note = { field, text };
    }
    draw();
  }

  /* ---------- Drawing ---------- */

  function field(p, key, label, options, choices) {
    const d = draftOf(p.id);
    const id = `slDesk-${p.id}-${key}`;
    const input = el(choices ? "select" : "input", choices ? "cs-select" : "cs-input");
    if (choices) input.append(...choices.map(([value, words]) => { const one = el("option", "", words); one.value = value; return one; }));
    else Object.assign(input, { type: "text", autocomplete: "off", spellcheck: false, ...options });
    Object.assign(input, { id, disabled: !known.may_change || Boolean(d.busy), value: d[key] ?? p[key] ?? "" });
    input.addEventListener(choices ? "change" : "input", () => { d[key] = input.value; });
    const box = el("label", "sl-field-stack", el("span", "", label), input);
    box.htmlFor = id;
    if (d.note?.field === key) {
      const why = el("small", "sl-hint-err", d.note.text);
      why.id = `${id}-why`;
      input.setAttribute("aria-invalid", "true");
      input.setAttribute("aria-describedby", why.id);
      box.append(why);
    }
    return box;
  }
  const secret = (has) => ({ type: "password", autocomplete: "new-password", maxLength: 400, placeholder: has ? t("저장됨. 바꿀 때만 입력하세요", "Saved. Enter one only to replace it") : "" });
  // What leaves FDAI stands before the button that lets it leave.
  const leaves = () => el("p", "wb-item-sub", t("알림 제목과 내용, 리소스 이름, 콘솔 주소를 보냅니다.", "It sends the title and text of the alert, the resource name and the address of this Console."));
  const step = (title, text, ...more) => el("li", "", el("strong", "", title), el("span", "", text), ...more);

  const FORMS = {
    pagerduty: (p) => [
      p.set ? null : el("ol", "sl-mcp-steps",
        step(t("연동 키 만들기", "Create an integration key"), t("PagerDuty에서 알림을 받을 서비스를 열고, Integrations 탭에서 Events API v2를 추가하세요. 32자로 된 Integration Key가 나옵니다.", "In PagerDuty, open the service that should get the alerts, and add Events API v2 on its Integrations tab. It shows an Integration Key of 32 characters.")),
        step(t("읽기 키 만들기 (선택)", "Create a read key (optional)"), t("Integrations > API Access Keys에서 읽기 전용(Read-only) 키를 만드세요. 이 키가 있어야 PagerDuty에서 누가 확인하고 끝냈는지 FDAI에도 나옵니다.", "Under Integrations > API Access Keys, create a read-only key. Only with it FDAI shows who took and ended an incident in PagerDuty."))),
      el("div", "sl-iam-form-grid",
        field(p, "key", t("연동 키", "Integration key"), { ...secret(p.set), maxLength: 32 }),
        field(p, "token", t("읽기 키 (선택)", "Read key (optional)"), secret(p.reads)),
        field(p, "region", t("지역", "Region"), null, [["us", t("미국 (기본)", "United States (default)")], ["eu", t("유럽", "Europe")]])),
      leaves(),
    ],
    servicenow: (p) => [
      p.set ? null : el("ol", "sl-mcp-steps",
        step(t("연동용 계정 받기", "Get an account for FDAI"), t("ServiceNow 관리자에게 인시던트를 만들고 읽고 고칠 수 있는 연동 전용 계정(itil 역할)을 요청하세요. API 키 또는 계정 이름과 암호를 받습니다.", "Ask the ServiceNow administrator for an account of its own that may create, read and update incidents (role itil). You get an API key, or a name and a password.")),
        step(t("주소와 함께 넣기", "Enter it with the address"), t("암호로 로그인하는 계정은 계정이름:암호 형식으로 넣으세요.", "For an account with a password, enter name:password."))),
      el("div", "sl-iam-form-grid",
        field(p, "address", t("ServiceNow 주소", "ServiceNow address"), { type: "url", maxLength: 200, placeholder: "https://example.service-now.com" }),
        field(p, "sign_in", t("API 키 또는 계정이름:암호", "API key, or name:password"), secret(p.set))),
      leaves(),
      el("p", "wb-item-sub", t("FDAI는 ServiceNow 인시던트를 닫지 않습니다. 문제가 끝나면 작업 메모로 알리고, 닫는 일은 담당자가 합니다.", "FDAI never closes an incident in ServiceNow. When the problem is over it adds a work note, and a person closes the incident.")),
    ],
    azure: () => [
      el("p", "wb-item-sub", t("Azure Monitor가 보낸 경고에만 적용합니다. 켜면 반대로 Azure Portal에서 확인한 경고도 FDAI에서 확인됨으로 나옵니다. 경고 상태만 바꾸는 권한이 필요하며, 없으면 여기에 주는 방법이 나옵니다.", "It applies only to alerts that Azure Monitor sent. Once it is on, an alert that was acknowledged in the Azure portal is also acknowledged in FDAI. It needs a right that changes only this state. When the right is missing, this place shows how to give it.")),
    ],
  };

  function trouble(p) {
    if (p.set && !p.used) return el("div", "sl-notice sl-mcp-problem", el("strong", "", t("지금은 보내지 않습니다", "Nothing is sent now")), el("span", "", t("저장은 되어 있지만, Azure에 설치한 FDAI만 알림을 보냅니다.", "It is saved, but only an FDAI installed in Azure sends alerts.")));
    if (!p.set || !p.problem) return null;
    const [seen, fix] = problemText(p, p.problem);
    const box = el("div", "sl-notice sl-mcp-problem", el("strong", "", seen), el("span", "", fix), p.problem_at ? el("small", "", P.when(new Date(p.problem_at * 1000).toISOString())) : null);
    if (p.id === "azure" && p.problem === "desk_not_allowed" && p.principal && p.scope) {
      const text = roleCommands(p);
      box.append(el("span", "", t("구독의 소유자 또는 사용자 액세스 관리자가 실행합니다. 구독이 여러 개면 구독마다 필요합니다.", "An Owner or User Access Administrator of the subscription runs them. Each subscription needs them once.")), el("pre", "fp-copy-text", text), page().button({ label: t("명령 복사", "Copy the commands"), onClick: () => copy(text) }));
    }
    return box;
  }

  function buttons(p) {
    const d = draftOf(p.id);
    const main = el("button", "cs-btn cs-btn-accent", p.id === "azure" ? (p.set ? t("끄기", "Turn off") : t("켜기", "Turn on")) : t("저장하고 연결 확인", "Save and check"));
    main.type = "button";
    main.id = `slDesk-${p.id}-save`;
    main.setAttribute("data-action-risk", "write");
    main.disabled = !known.may_change || Boolean(d.busy);
    main.addEventListener("click", () => {
      if (p.id === "azure") return void save(p.id, { on: !p.set }, p.set ? t("껐습니다.", "Turned off.") : t("켰습니다.", "Turned on."));
      const body = p.id === "pagerduty" ? { key: d.key, token: d.token, region: d.region ?? p.region } : { address: d.address ?? p.address, sign_in: d.sign_in };
      void save(p.id, { on: true, ...body }, t("저장했습니다. 새 알림부터 보냅니다.", "Saved. New alerts are sent from now on."));
    });
    const row = el("div", "toolbar-inline", main);
    if (p.set && p.id !== "azure" && known.may_change) {
      row.append(page().button({
        label: d.asked ? t("한 번 더 누르면 연결을 끊습니다", "Press again to disconnect") : t("연결 끊기", "Disconnect"), kind: d.asked ? "danger" : "quiet",
        onClick: () => { if (d.asked) return save(p.id, { on: false }, t("연결을 끊었습니다.", "Disconnected.")); d.asked = true; draw(); byId(`slDesk-${p.id}`)?.querySelector(".is-danger")?.focus(); return null; },
      }));
    }
    const status = el("span", "wb-item-sub", d.busy || (d.note && !d.note.field ? d.note.text : ""));
    status.setAttribute("role", "status");
    if (d.note && !d.note.field && !d.busy) status.classList.add("sl-hint-err");
    row.append(status);
    return row;
  }

  const going = (p) => (p.set && p.used && p.going ? t(`지금 함께 처리 중인 알림 ${count(p.going)}`, `Alerts handled there now: ${num(p.going)}`) : "");

  function fold(p) {
    const head = el("summary", "sl-desk-head", P.integrations.icon(ICONS[p.id]), el("span", "sl-msgr-name", el("strong", "", NAMES[p.id]()), el("small", "", going(p) || WHAT[p.id]())), page().badge(stateOf(p).text, stateOf(p).tone));
    const node = el("details", "sl-desk", head, el("div", "sl-desk-body sl-mcp-form", trouble(p), ...FORMS[p.id](p), buttons(p)));
    node.id = `slDesk-${p.id}`;
    return node;
  }

  function draw() {
    const box = byId("slAlertDesks");
    if (!box || !known || !page()) return;
    const open = [...box.querySelectorAll("details[open]")].map((x) => x.id);
    const active = box.contains(document.activeElement) ? document.activeElement.id : "";
    box.replaceChildren(...known.places.map(fold), ...(known.may_change ? [] : [el("p", "wb-item-sub", t("로그인한 Owner만 연결을 바꿀 수 있습니다.", "Only a signed-in Owner can change the connections."))]));
    open.forEach((id) => { const x = byId(id); if (x) x.open = true; });
    if (active) byId(active)?.focus({ preventScroll: true });
  }

  ["fdai:locale-change", "fdai:i18n-ready", "fdai:timezone-change"].forEach((name) => window.addEventListener(name, draw));
  window.fdaiAlertDesks = { load, stateOf, problemText, name: (p) => NAMES[p.id](), what: (p) => going(p) || WHAT[p.id](), open: (id) => { const x = byId(`slDesk-${id}`); if (x) x.open = true; } };
})();
