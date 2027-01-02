// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

// The "outside tools" tab of the integrations screen: enter a tool server (MCP), test it, pick its tools.
// Every change is one request, so nothing waits for a second save. A tool is picked one by one on purpose.
(() => {
  "use strict";

  const API = "/api/v1/settings/mcp-connections";
  const GITHUB = "https://api.githubcopilot.com/mcp/readonly";
  // The same tools together with those that write. Which of them count is the choice of the Owner.
  const GITHUB_WRITES = "https://api.githubcopilot.com/mcp/";
  // GitHub fills its form from the address: read-only rights for what the default tools read.
  const TOKEN_PAGE = "https://github.com/settings/personal-access-tokens/new?name=FDAI&expires_in=90&contents=read&issues=read&pull_requests=read";
  const tokenPage = (writes) => (writes ? TOKEN_PAGE.replace("issues=read", "issues=write") : TOKEN_PAGE);
  // The public documentation of Microsoft needs no account, so one click connects it.
  const LEARN = { name: "Microsoft Learn", address: "https://learn.microsoft.com/api/mcp" };
  const LEARN_TOOLS = ["microsoft_docs_search", "microsoft_docs_fetch", "microsoft_code_sample_search"];
  // Services whose tool server takes a token that a person makes once. What they write stands in their own
  // documents: the address for each region, and where the token is made.
  const KITS = {
    datadog: {
      name: "Datadog", icon: "pulse", sub: () => t("메트릭, 로그, 모니터, 추적 조회", "Read metrics, logs, monitors and traces"),
      regions: [["US1", "https://mcp.datadoghq.com/v1/mcp"], ["US3", "https://mcp.us3.datadoghq.com/v1/mcp"], ["US5", "https://mcp.us5.datadoghq.com/v1/mcp"], ["EU1", "https://mcp.datadoghq.eu/v1/mcp"], ["AP1", "https://mcp.ap1.datadoghq.com/v1/mcp"], ["AP2", "https://mcp.ap2.datadoghq.com/v1/mcp"], ["UK1", "https://mcp.uk1.datadoghq.com/v1/mcp"]],
      page: "https://docs.datadoghq.com/account_management/personal-access-tokens/", pageName: () => t("Datadog 토큰 안내 열기", "Open the Datadog guide"),
      steps: () => [
        [t("지역 고르기", "Choose the region"), t("Datadog에 로그인한 주소로 지역을 압니다. app.datadoghq.com이면 US1, ap1.datadoghq.com이면 AP1입니다.", "The address where you sign in tells the region: app.datadoghq.com is US1, ap1.datadoghq.com is AP1.")],
        [t("토큰 만들기", "Create a token"), t("Datadog의 Personal Settings > Access Tokens에서 만듭니다. MCP Read와 FDAI가 볼 것의 읽기 권한만 고르고, MCP Write는 고르지 마세요.", "In Datadog, open Personal Settings > Access Tokens. Choose MCP Read and only the read permissions for what FDAI may see. Leave out MCP Write.")],
      ],
    },
    dynatrace: {
      name: "Dynatrace", icon: "pulse", sub: () => t("문제, 취약점, 로그 조회", "Read problems, vulnerabilities and logs"),
      // The name of the environment is a part of the address.
      build: (name) => `https://${name}.apps.dynatrace.com/platform-reserved/mcp-gateway/v0.1/servers/dynatrace-mcp/mcp`,
      page: "https://myaccount.dynatrace.com/platformTokens", pageName: () => t("Dynatrace에서 토큰 만들기", "Create the token in Dynatrace"),
      steps: () => [
        [t("환경 이름 넣기", "Enter the environment"), t("Dynatrace 주소의 맨 앞부분입니다. abc12345.apps.dynatrace.com이면 abc12345를 넣으세요.", "It is the first part of your Dynatrace address. For abc12345.apps.dynatrace.com enter abc12345.")],
        [t("토큰 만들기", "Create a token"), t("플랫폼 토큰에 mcp-gateway:servers:read, mcp-gateway:servers:invoke, storage:buckets:read와 FDAI가 볼 것의 read 권한을 고르세요.", "Give the platform token mcp-gateway:servers:read, mcp-gateway:servers:invoke, storage:buckets:read and the read scopes for what FDAI may see.")],
      ],
    },
    atlassian: {
      name: "Jira · Confluence", icon: "book", sub: () => t("이슈와 문서 조회", "Read issues and pages"), address: "https://mcp.atlassian.com/v2/mcp",
      page: "https://support.atlassian.com/user-management/docs/manage-api-tokens-for-service-accounts/", pageName: () => t("Atlassian 토큰 안내 열기", "Open the Atlassian guide"),
      steps: () => [
        [t("서비스 계정 토큰 받기", "Get a token of a service account"), t("Atlassian 관리자가 서비스 계정을 만들고 API 토큰을 발급합니다. 범위는 read:me, read:account와 Jira, Confluence의 read만 고르세요. 개인 토큰은 연결되지 않습니다.", "An Atlassian administrator creates a service account and an API token for it. Choose read:me, read:account and only the read scopes of Jira and Confluence. A personal token does not work here.")],
      ],
    },
  };
  const SEARCH_FROM = 8;
  const P = window.fdaiPeoplePanels;
  const { t, el, num, count } = P;
  const page = () => window.FdaiParts;
  const paths = () => window.fdaiOutboundPaths;

  let known = null; // the last answer of the list
  let adding = null; // the draft of a connection that is not saved yet
  const drafts = new Map(); // id -> { name, address, token, note, busy, search, asked }
  const draftOf = (id) => drafts.get(id) || drafts.set(id, { search: "" }).get(id);

  /* ---------- Texts ---------- */

  const PATH_CAUSES = ["name_not_found", "no_answer", "refused", "cut_off", "foreign_certificate"];
  const hostOf = (address) => { try { const u = new URL(address); return { host: u.hostname, port: u.port || (u.protocol === "http:" ? "80" : "443") }; } catch (_e) { return { host: address, port: "443" }; } };

  // [what happened, what to do]
  function problemText(code, address) {
    if (PATH_CAUSES.includes(code)) {
      const w = paths()?.causeWords({ ...hostOf(address), cause: code, private_address: false });
      if (w) return [w.seen, w.fix];
    }
    return {
      token_needed: [t("서버가 토큰을 요구합니다", "The server asks for a token"), t("토큰을 넣고 다시 확인하세요.", "Enter a token and check again.")],
      token_rejected: [t("서버가 토큰을 받아들이지 않습니다", "The server does not accept the token"), t("토큰이 만료되지 않았는지 확인하고 새 토큰을 넣으세요.", "Check that the token has not expired, and enter a new one.")],
      not_allowed: [t("토큰에 이 서버를 쓸 권한이 없습니다", "The token may not use this server"), t("토큰의 권한과 조직의 사용 정책을 확인하세요.", "Check the permissions of the token and the policy of your organization.")],
      too_many_requests: [t("서버가 요청이 많다고 거절했습니다", "The server refused because of too many requests"), t("잠시 후 다시 확인하세요.", "Check again in a moment.")],
      redirected: [t("서버가 다른 주소로 보냅니다", "The server sends us to another address"), t("토큰이 다른 곳으로 가지 않도록 따라가지 않았습니다. 최종 주소를 넣으세요.", "It was not followed, so that the token goes nowhere else. Enter the final address.")],
      private_address: [t("이 이름은 내부 네트워크 주소로 연결됩니다", "This name leads to an address inside a private network"), t("외부에 공개된 도구 서버만 연결할 수 있습니다.", "Only a tool server on the public internet can be connected.")],
      not_a_tool_server: [t("이 주소는 MCP 도구 서버가 아닙니다", "There is no MCP tool server at this address"), t("주소의 끝부분까지 맞는지 확인하세요.", "Check the address, including its last part.")],
      version_unsupported: [t("서버가 FDAI가 모르는 MCP 버전만 씁니다", "The server only speaks an MCP version that FDAI does not know"), t("서버를 만든 곳에 지원하는 버전을 물어보세요.", "Ask the maker of the server which versions it supports.")],
      no_tools: [t("서버에 연결했지만 도구가 없습니다", "The server answers but has no tools"), t("도구가 있는 서버의 주소를 넣으세요.", "Enter the address of a server that has tools.")],
      server_refused: [t("서버가 도구 목록 요청을 거절했습니다", "The server refused to list its tools"), t("토큰의 권한을 확인하세요.", "Check the permissions of the token.")],
      server_failed: [t("서버에 오류가 있습니다", "The server has a problem"), t("잠시 후 다시 확인하세요.", "Check again in a moment.")],
      answer_too_large: [t("서버의 답이 너무 큽니다", "The answer of the server is too large"), t("도구가 더 적은 주소를 쓰세요.", "Use an address with fewer tools.")],
      timeout: [t("서버가 제시간에 답하지 않았습니다", "The server did not answer in time"), t("잠시 후 다시 확인하세요.", "Check again in a moment.")],
    }[code] || [t("도구 목록을 불러오지 못했습니다", "The list of tools could not be read"), t("잠시 후 다시 확인하세요.", "Check again in a moment.")];
  }

  // Why a request was refused, and the field that it belongs to.
  function refusal(code) {
    return {
      name_invalid: ["name", t("이름을 40자 안으로 넣으세요.", "Enter a name of up to 40 characters.")],
      address_not_https: ["address", t("https://로 시작하는 주소를 넣으세요.", "Enter an address that starts with https://.")],
      address_has_secret: ["address", t("주소에 ?, #, @를 넣을 수 없습니다. 키는 토큰 칸에 넣으세요.", "The address may not contain ?, # or @. Enter a key in the token field.")],
      address_is_ip: ["address", t("IP 주소 대신 서버 이름을 넣으세요.", "Enter the name of the server instead of an IP address.")],
      address_invalid: ["address", t("주소의 형식이 맞지 않습니다. 예: https://tools.example.com/mcp", "This is not an address. Example: https://tools.example.com/mcp")],
      token_invalid: ["token", t("토큰의 형식이 맞지 않습니다. 빈칸 없이 모두 붙여넣으세요.", "This is not a token. Paste all of it, without spaces.")],
      too_many_connections: ["", t("연결은 다섯 개까지 둘 수 있습니다.", "There can be up to five connections.")],
      no_tool_picked: ["", t("쓸 도구를 하나 이상 고르세요.", "Pick at least one tool first.")],
      tool_changed: ["", t("그 사이 도구의 설명이 바뀌었습니다. 다시 읽었으니 확인하고 고르세요.", "The tool has changed in the meantime. It was read again, so look at it and pick it.")],
      connection_unknown: ["", t("이미 삭제된 연결입니다.", "This connection was already removed.")],
      settings_writes_disabled: ["", t("이 콘솔에서는 설정을 바꿀 수 없습니다.", "Settings cannot be changed in this Console.")],
    }[code] || ["", /owner|role|auth|sign|person|credential/.test(code) ? t("로그인한 Owner만 바꿀 수 있습니다.", "Only a signed-in Owner can change this.") : t("저장하지 못했습니다. 잠시 후 다시 시도해 주세요.", "Not saved. Try again in a moment.")];
  }

  const badge = (b) => page().badge(b.text, b.tone);
  const lost = (c) => c.tools.filter((x) => x.picked && x.picked !== "ready");
  function stateOf(c) {
    if (!c.test) return { text: t("확인 전", "Not checked"), tone: "neutral" };
    if (c.test.problem) return { text: t("연결 안 됨", "Not connected"), tone: "sec" };
    if (lost(c).length) return { text: t("확인 필요", "Check"), tone: "sre" };
    return c.on ? { text: t("켜짐", "On"), tone: "live" } : { text: t("꺼짐", "Off"), tone: "neutral" };
  }
  const PICKED = {
    changed: () => [t("바뀜", "Changed"), t("고른 뒤 설명이나 입력 값이 바뀌어 꺼졌습니다. 확인하고 다시 고르세요.", "Its description or inputs changed after you picked it, so it is off. Look at it and pick it again.")],
    gone: () => [t("없어짐", "Gone"), t("서버에 더는 없는 도구입니다.", "The server no longer has this tool.")],
    not_read_only: () => [t("바뀜", "Changed"), t("서버가 이제 조회 전용이라고 하지 않아 꺼졌습니다.", "The server no longer says that it only reads, so it is off.")],
    destructive: () => [t("바뀜", "Changed"), t("서버가 이제 삭제하거나 덮어쓸 수 있다고 표시해 꺼졌습니다.", "The server now says that it can delete or overwrite, so it is off.")],
    suspicious: () => [t("바뀜", "Changed"), t("설명에 의심스러운 지시가 생겨 꺼졌습니다.", "Its description now holds a suspicious instruction, so it is off.")],
    untested: () => [t("확인 전", "Not checked"), ""],
  };
  const BLOCKED = {
    destructive: () => t("삭제하거나 덮어쓸 수 있다고 표시됨", "It is marked as able to delete or overwrite"),
    suspicious: () => t("설명에 의심스러운 지시가 있음", "Its description holds a suspicious instruction"),
  };
  const CHANGES = {
    added: () => t("연결 추가", "Connection added"), address: () => t("주소 변경", "Address changed"), token: () => t("토큰 변경", "Token changed"), name: () => t("이름 저장", "Name saved"),
    tool_on: (tool) => t(`${tool} 선택`, `${tool} picked`), tool_off: (tool) => t(`${tool} 선택 해제`, `${tool} removed`),
    tool_ask: (tool) => t(`${tool}: 물어보고 사용`, `${tool}: ask first`), tool_at_once: (tool) => t(`${tool}: 바로 사용`, `${tool}: use at once`),
    turned_on: () => t("켬", "Turned on"), turned_off: () => t("끔", "Turned off"),
  };

  /* ---------- Requests ---------- */

  async function send(path, body) {
    let res;
    try {
      res = await fetch(`${API}${path}`, { method: "POST", headers: { "Content-Type": "application/json", accept: "application/json" }, body: JSON.stringify(body) });
    } catch (_e) {
      return { ok: false, code: "" };
    }
    const data = await res.json().catch(() => ({}));
    return res.ok ? { ok: true, connection: data.connection } : { ok: false, code: String(data.error_code || data.error || "") };
  }

  function take(connection) {
    const at = known.connections.findIndex((c) => c.id === connection.id);
    if (at < 0) known.connections = [...known.connections, connection].sort((a, b) => a.id - b.id);
    else known.connections[at] = connection;
    P.set("mcp", known);
  }

  async function load() {
    try {
      known = await page().fetchJson(API);
      P.set("mcp", known);
    } catch (e) {
      P.fail("mcp", e, load);
      if (!known) byId("slMcpList")?.replaceChildren(page().failure(e, load));
      return;
    }
    draw();
  }

  const byId = (id) => document.getElementById(id);

  async function save(c, d) {
    const wasNew = !c.id;
    Object.assign(d, { busy: t("저장하는 중", "Saving"), note: null });
    draw();
    const saved = await send("", { ...(wasNew ? {} : { id: c.id }), name: d.name ?? c.name, address: d.address ?? c.address, ...(d.token ? { token: d.token } : {}) });
    d.busy = "";
    if (!saved.ok) {
      const [field, text] = refusal(saved.code);
      d.note = { field, text };
      draw();
      if (field) byId(`slMcp-${c.id || "new"}-${field}`)?.focus();
      return;
    }
    if (wasNew) adding = null;
    drafts.set(saved.connection.id, { search: "" });
    take(saved.connection);
    await check(saved.connection.id);
  }

  /** Saves, checks, picks the tools and turns on, as the person would do it by hand. It stops at the first problem. */
  async function connectAtOnce(server, tools) {
    adding = { ...server };
    const before = new Set(known.connections.map((c) => c.id));
    await save({ ...server }, adding);
    const c = known.connections.find((one) => !before.has(one.id));
    if (!c || c.test?.problem) return;
    for (const x of c.tools.filter((one) => tools.includes(one.name) && !one.blocked)) await change(c.id, "/tool", { tool: x.name, hash: x.hash, on: true });
    if (known.connections.find((one) => one.id === c.id)?.ready_tools) await change(c.id, "/switch", { on: true });
    byId(`slMcp-${c.id}`)?.querySelector(".cs-switch")?.focus();
  }

  async function check(id) {
    const d = draftOf(id);
    Object.assign(d, { busy: t("서버에 연결해 도구 목록을 읽는 중", "Connecting and reading the list of tools"), note: null });
    draw();
    const got = await send("/test", { id });
    d.busy = "";
    if (got.ok) take(got.connection);
    else d.note = { field: "", text: refusal(got.code)[1] };
    draw();
  }

  async function change(id, path, body) {
    const d = draftOf(id);
    d.note = null;
    const got = await send(path, { id, ...body });
    if (got.ok) take(got.connection);
    else {
      d.note = { field: "", text: refusal(got.code)[1] };
      if (got.code === "tool_changed") known = await page().fetchJson(API).catch(() => known);
    }
    draw();
  }

  async function remove(id) {
    const got = await send("/remove", { id });
    if (!got.ok) {
      draftOf(id).note = { field: "", text: refusal(got.code)[1] };
      return draw();
    }
    drafts.delete(id);
    known.connections = known.connections.filter((c) => c.id !== id);
    P.set("mcp", known);
    draw();
    byId("slMcpAdd")?.querySelector("button")?.focus();
  }

  /* ---------- Drawing ---------- */

  function field(c, d, key, label, options) {
    const id = `slMcp-${c.id || "new"}-${key}`;
    const input = el("input", "cs-input");
    Object.assign(input, { id, type: "text", autocomplete: "off", spellcheck: false, disabled: !known.may_change || Boolean(d.busy), value: d[key] ?? (key === "token" ? "" : c[key] ?? ""), ...options });
    input.addEventListener("input", () => {
      d[key] = input.value;
      byId(`slMcp-${c.id || "new"}-save`)?.dispatchEvent(new Event("fdai:draft"));
    });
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

  const isGithub = (address) => hostOf(address).host === "api.githubcopilot.com";
  const changed = (c, d) => !c.id || Boolean(d.token) || ["name", "address"].some((k) => d[k] !== undefined && d[k].trim() !== c[k]);

  function tokenLink(writes) {
    const link = el("a", "cs-btn cs-btn-sm", t("GitHub에서 토큰 만들기", "Create the token on GitHub"));
    Object.assign(link, { href: tokenPage(writes), target: "_blank", rel: "noopener noreferrer" });
    return link;
  }

  /** The way to a GitHub token for somebody who has never made one. */
  function githubSteps(d) {
    const writes = d.address === GITHUB_WRITES;
    const box = el("input");
    Object.assign(box, { type: "checkbox", checked: writes, disabled: !known.may_change || Boolean(d.busy), id: "slMcp-new-writes" });
    box.addEventListener("change", () => { d.address = box.checked ? GITHUB_WRITES : GITHUB; draw(); byId("slMcp-new-writes")?.focus(); });
    const choice = el("label", "sl-check", box, el("span", "sl-two-line", el("strong", "", t("이슈 만들기도 허용", "Also allow creating issues")), el("small", "", t("채팅이 스스로 만들지 않습니다. 답변 아래 버튼에서 사람이 내용을 확인하고 누를 때만 올립니다.", "The chat never creates one by itself. A person checks the text below an answer and presses the button."))));
    const step = (title, text, ...more) => el("li", "", el("strong", "", title), el("span", "", text), ...more);
    return el("div", "sl-mcp-kit", choice, el("ol", "sl-mcp-steps",
      step(t("토큰 만들기", "Create a token"), writes
        ? t("GitHub에 로그인하면 읽기 권한과 이슈 쓰기 권한만 미리 골라진 화면이 열립니다.", "After you sign in, GitHub opens a form with read permissions and the right to write issues already chosen.")
        : t("GitHub에 로그인하면 읽기 권한만 미리 골라진 화면이 열립니다.", "After you sign in, GitHub opens a form with only read permissions already chosen."), tokenLink(writes)),
      step(t("저장소 고르기", "Choose the repositories"), t("Repository access에서 FDAI가 볼 저장소만 고르고, 맨 아래 Generate token을 누르세요. 조직의 저장소는 조직 관리자의 승인이 필요할 수 있습니다.", "Under Repository access, choose only the repositories that FDAI may see, then press Generate token at the bottom. Repositories of an organization may need the approval of its administrator.")),
      step(t("토큰 붙여넣기", "Paste the token"), t("만든 토큰을 아래 토큰 칸에 붙여넣고 저장하세요. 연결되면 쓸 도구를 고르고 켜세요.", "Paste the token into the field below and save. Once it is connected, pick the tools and turn the connection on."))));
  }

  function pageLink(kit) {
    const link = el("a", "cs-btn cs-btn-sm", kit.pageName());
    Object.assign(link, { href: kit.page, target: "_blank", rel: "noopener noreferrer" });
    return link;
  }

  /** The steps of one service, and the choice that its address depends on. */
  function kitSteps(d) {
    const kit = KITS[d.kit];
    const steps = [...kit.steps(), [t("토큰 붙여넣기", "Paste the token"), t("아래 토큰 칸에 붙여넣고 저장하세요. 연결되면 쓸 도구를 고르고 켜세요.", "Paste it into the field below and save. Once it is connected, pick the tools and turn the connection on.")]];
    const list = el("ol", "sl-mcp-steps", ...steps.map(([title, text], at) => el("li", "", el("strong", "", title), el("span", "", text), at === steps.length - 2 ? pageLink(kit) : null)));
    if (!kit.regions && !kit.build) return list;
    const node = el(kit.regions ? "select" : "input", kit.regions ? "cs-select" : "cs-input");
    node.id = "slMcp-new-place";
    if (kit.regions) node.append(...kit.regions.map(([name, address]) => { const one = el("option", "", name); one.value = address; return one; }));
    else Object.assign(node, { type: "text", autocomplete: "off", spellcheck: false, maxLength: 60, placeholder: "abc12345" });
    node.value = kit.regions ? d.address : d.place || "";
    node.disabled = !known.may_change || Boolean(d.busy);
    node.addEventListener(kit.regions ? "change" : "input", () => {
      // People paste the whole address as often as the name.
      if (kit.build) d.place = node.value;
      const name = node.value.trim().replace(/^https?:\/\//, "").split(/[./]/)[0];
      d.address = kit.regions ? node.value : /^[a-z0-9-]+$/i.test(name) ? kit.build(name) : "";
      const address = byId("slMcp-new-address");
      if (address) address.value = d.address;
    });
    const label = el("label", "sl-field-stack", el("span", "", kit.regions ? t("지역", "Region") : t("환경 이름", "Environment")), node);
    label.htmlFor = node.id;
    return el("div", "sl-mcp-kit", list, label);
  }

  function form(c, d) {
    const box = el("div", "sl-mcp-form");
    const firstGithub = !c.id && isGithub(d.address ?? c.address);
    if (firstGithub) box.append(githubSteps(d));
    if (!c.id && KITS[d.kit]) box.append(kitSteps(d));
    box.append(el("div", "sl-iam-form-grid",
      field(c, d, "name", t("이름", "Name"), { maxLength: 40 }),
      field(c, d, "address", t("서버 주소", "Server address"), { type: "url", maxLength: 300, placeholder: "https://tools.example.com/mcp" }),
      field(c, d, "token", t("토큰", "Token"), { type: "password", autocomplete: "new-password", maxLength: 4096, placeholder: c.has_token ? t("저장됨. 바꿀 때만 입력하세요", "Saved. Enter one only to replace it") : "" })));
    const github = isGithub(d.address ?? c.address);
    const writes = (d.address ?? c.address) === GITHUB_WRITES;
    const hint = el("p", "wb-item-sub", writes
      ? t("이슈도 만들 수 있는 주소입니다. 토큰에는 읽기 권한과 이슈 쓰기 권한만 주세요. ", "This address can also create issues. Give the token only read permissions and the right to write issues. ")
      : github
      ? t("조회 전용 주소입니다. 토큰도 읽기 권한만 준 개인 액세스 토큰을 쓰세요. ", "This address only reads. Use a personal access token that may only read, too. ")
      : t("토큰은 읽기 권한만 있는 것을 쓰세요. 답변을 올리는 데도 쓸 때만 그 쓰기 권한을 더하세요. 서버가 요구하지 않으면 비워 두세요.", "Use a token that may only read. Add a right to write only when answers are posted there. Leave it empty when the server does not ask for one."));
    if (github) hint.append(tokenLink(writes));
    if (!firstGithub && !(!c.id && KITS[d.kit])) box.append(hint);

    const main = el("button", "cs-btn cs-btn-accent");
    main.type = "button";
    main.id = `slMcp-${c.id || "new"}-save`;
    main.setAttribute("data-action-risk", "write");
    const label = () => { main.textContent = changed(c, d) ? t("저장하고 연결 확인", "Save and check") : t("연결 확인", "Check the connection"); };
    label();
    main.addEventListener("fdai:draft", label);
    main.disabled = !known.may_change || Boolean(d.busy);
    main.addEventListener("click", () => void (changed(c, d) ? save(c, d) : check(c.id)));
    const buttons = el("div", "toolbar-inline", main);
    if (!c.id) buttons.append(page().button({ label: t("취소", "Cancel"), kind: "quiet", onClick: () => { adding = null; draw(); } }));
    else if (known.may_change) {
      buttons.append(page().button({
        label: d.asked ? t("한 번 더 누르면 삭제합니다", "Press again to remove it") : t("연결 삭제", "Remove"), kind: d.asked ? "danger" : "quiet",
        onClick: () => { if (d.asked) return remove(c.id); d.asked = true; draw(); byId(`slMcp-${c.id}`)?.querySelector(".is-danger")?.focus(); return null; },
      }));
    }
    const status = el("span", "wb-item-sub", d.busy || (d.note && !d.note.field ? d.note.text : ""));
    status.setAttribute("role", "status");
    if (d.note && !d.note.field && !d.busy) status.classList.add("sl-hint-err");
    buttons.append(status);
    box.append(buttons);
    return box;
  }

  function result(c) {
    if (!c.test) return null;
    const p = c.test.problem;
    if (!p) {
      const server = [c.test.server_name, c.test.server_version].filter(Boolean).join(" ");
      return el("p", "wb-item-sub", [server, t(`도구 ${count(c.tools.filter((x) => x.picked !== "gone").length)}`, `Tools: ${count(c.tools.filter((x) => x.picked !== "gone").length)}`), t(`${P.when(c.test.at_ms)} 확인`, `Checked ${P.when(c.test.at_ms)}`), c.on ? t("30분마다 다시 확인하고, 끊기면 알림으로 알려 드립니다", "Checked again every 30 minutes. An alert tells you when it is lost") : ""].filter(Boolean).join(" · "));
    }
    const [seen, fix] = problemText(p.code, c.address);
    const box = el("div", "sl-notice sl-mcp-problem", el("strong", "", seen), el("span", "", fix), el("small", "", [P.when(c.test.at_ms), p.http_status ? `HTTP ${p.http_status}` : ""].filter(Boolean).join(" · ")));
    if (PATH_CAUSES.includes(p.code)) {
      const { host, port } = hostOf(c.address);
      const text = [
        t("FDAI 방화벽 허용 요청", "Firewall request for FDAI"),
        t("방향: 나가는 연결 (출발지: FDAI가 설치된 VNet, 대역을 적어 주세요)", "Direction: outbound (source: the VNet of FDAI, fill in its range)"),
        t(`외부 도구 (MCP): ${c.name}의 도구 목록과 채팅의 조회`, `Outside tools (MCP): the list of tools of ${c.name} and what the chat reads there`),
        `- ${host}  TCP ${port}`,
        t("위 주소는 HTTPS(TLS) 검사 대상에서 빼 주세요.", "Please leave this address out of the HTTPS (TLS) inspection."),
      ].join("\n");
      box.append(page().button({ label: t("방화벽 요청 내용 복사", "Copy the firewall request"), onClick: () => paths()?.copy(text) }));
    }
    return box;
  }

  function toolRow(c, x) {
    const mark = x.picked && x.picked !== "ready" ? PICKED[x.picked]?.() : null;
    const box = el("input");
    Object.assign(box, { type: "checkbox", checked: x.picked === "ready" || x.picked === "untested", disabled: !known.may_change || Boolean(x.blocked) || x.picked === "gone" });
    box.setAttribute("data-action-risk", "write");
    const name = el("strong", "", x.name);
    if (mark) name.append(" ", badge({ text: mark[0], tone: x.picked === "untested" ? "neutral" : "sre" }));
    const label = el("label", "sl-check", box, el("span", "sl-two-line", name, el("small", "", mark?.[1]), el("small", "", x.description || x.title),
      x.unsaid && !x.blocked ? el("small", "sl-mcp-unsaid", t("서버가 삭제하거나 덮어쓸 수 있는지 알려 주지 않습니다. 무엇을 하는 도구인지 확인하고 고르세요.", "The server does not say whether it can delete or overwrite. Make sure you know what it does before you pick it.")) : null));
    const row = el("div", "sl-mcp-tool", label);
    row.dataset.tool = x.name;
    const pick = (on) => change(c.id, "/tool", { tool: x.name, hash: x.hash, on });
    box.addEventListener("change", () => {
      box.disabled = true;
      void pick(box.checked).then(() => byId(`slMcp-${c.id}`)?.querySelector(`[data-tool="${CSS.escape(x.name)}"] input`)?.focus({ preventScroll: true }));
    });
    if (x.picked === "ready" && !x.write) {
      const how = el("select", "cs-select", ...[[false, t("바로 사용", "Use at once")], [true, t("물어보고 사용", "Ask first")]].map(([ask, words]) => { const one = el("option", "", words); one.value = String(ask); return one; }));
      Object.assign(how, { value: String(Boolean(x.ask)), disabled: !known.may_change, title: t("물어보고 사용: 질문한 사람이 보낼 내용을 보고 누를 때만 씁니다", "Ask first: used only after the person who asked has seen what is sent and agreed") });
      how.setAttribute("aria-label", t(`${x.name} 사용 방법`, `How to use ${x.name}`));
      how.setAttribute("data-action-risk", "write");
      how.addEventListener("change", () => { how.disabled = true; void change(c.id, "/ask", { tool: x.name, ask: how.value === "true" }).then(() => byId(`slMcp-${c.id}`)?.querySelector(`[data-tool="${CSS.escape(x.name)}"] select`)?.focus({ preventScroll: true })); });
      row.append(how);
      row.classList.add("has-way");
    }
    if (mark && x.picked !== "untested" && known.may_change) row.append(page().button({ label: t("선택에서 빼기", "Remove the choice"), onClick: () => pick(false) }));
    return row;
  }

  function tools(c, d) {
    if (!c.tools.length) return null;
    // What changed comes first. Otherwise the order of the server stays, so that a tick moves nothing.
    const all = [...lost(c), ...c.tools.filter((x) => !x.blocked && (!x.picked || x.picked === "ready"))];
    const usable = all.filter((x) => !x.write);
    const writing = all.filter((x) => x.write);
    const chosen = (list) => list.filter((x) => x.picked === "ready").length;
    const there = usable.filter((x) => x.picked !== "gone" && !x.blocked).length;
    const blocked = c.tools.filter((x) => x.blocked && !x.picked);
    const box = el("div", "sl-mcp-tools", el("div", "sl-mcp-tools-head", el("strong", "", t("쓸 도구", "Tools to use")), el("span", "fp-count", t(`${num(there)}개 중 ${num(chosen(usable))}개 선택`, `${num(chosen(usable))} of ${num(there)} picked`))));
    const rows = usable.map((x) => toolRow(c, x));
    if (usable.length > SEARCH_FROM) {
      const search = el("input", "cs-input");
      Object.assign(search, { type: "search", value: d.search, placeholder: t("도구 찾기", "Find a tool") });
      search.setAttribute("aria-label", t("도구 찾기", "Find a tool"));
      const filter = () => {
        d.search = search.value;
        const want = d.search.trim().toLowerCase();
        rows.forEach((r) => { r.hidden = Boolean(want) && !r.textContent.toLowerCase().includes(want); });
      };
      search.addEventListener("input", filter);
      filter();
      box.append(search);
    }
    box.append(rows.length ? el("div", "sl-mcp-list", ...rows) : el("p", "wb-item-sub", t("조회하는 도구가 없습니다.", "There is no tool that only reads.")));
    if (writing.length) {
      box.append(fold(t(`쓰기 도구 ${count(writing.length)} (선택 ${num(chosen(writing))})`, `Tools that write: ${count(writing.length)} (${num(chosen(writing))} picked)`), el("div", "",
        el("p", "wb-item-sub", t("채팅이 스스로 쓰지 않습니다. 답변 아래 '외부 서비스에 올리기'에서 사람이 내용을 확인하고 누를 때 한 번 실행하고, 감사 기록에 남깁니다.", "The chat never uses these by itself. Under Post to another service below an answer, a person checks the text and presses the button. It then runs once and is written to the audit log.")),
        el("div", "sl-mcp-list", ...writing.map((x) => toolRow(c, x))))));
    }
    if (blocked.length) box.append(fold(t(`고를 수 없는 도구 ${count(blocked.length)}`, `Tools that cannot be picked: ${count(blocked.length)}`), el("div", "sl-mcp-list", ...blocked.map((x) => el("div", "sl-two-line sl-mcp-tool", el("strong", "", x.name), el("small", "", BLOCKED[x.blocked]?.()), el("small", "", x.description || x.title))))));
    return box;
  }

  function fold(title, node) {
    return el("details", "cs-disclosure", el("summary", "", title), el("div", "disc-body", node));
  }

  function history(c) {
    if (!c.history?.length) return null;
    return fold(t("바꾼 기록", "Changes"), el("div", "sl-mcp-list", ...c.history.map((h) => el("div", "sl-two-line sl-mcp-tool", el("span", "", CHANGES[h.what]?.(h.tool) || h.what), el("small", "", `${P.when(h.at_ms)} · ${h.by}`)))));
  }

  function onOff(c) {
    const node = el("button", "cs-switch", el("span", "cs-switch-thumb"));
    node.type = "button";
    node.setAttribute("role", "switch");
    node.setAttribute("aria-checked", String(c.on));
    node.setAttribute("aria-label", t(`${c.name} 연결 사용`, `Use the connection ${c.name}`));
    node.setAttribute("data-action-risk", "write");
    node.disabled = !known.may_change || (!c.on && !c.ready_tools);
    if (node.disabled && known.may_change) node.title = t("도구를 하나 이상 고르면 켤 수 있습니다", "Pick at least one tool to turn it on");
    node.addEventListener("click", () => { node.disabled = true; void change(c.id, "/switch", { on: !c.on }).then(() => byId(`slMcp-${c.id}`)?.querySelector(".cs-switch")?.focus()); });
    return node;
  }

  function card(c) {
    const d = c.id ? draftOf(c.id) : adding;
    const head = el("div", "fp-card-head", el("h3", "", c.id ? c.name : t("새 연결", "New connection")));
    if (c.id) head.append(badge(stateOf(c)), el("div", "sl-card-tools", onOff(c)));
    const node = el("section", "fp-card", head, el("div", "fp-card-body sl-fold-body", form(c, d), result(c), c.id ? tools(c, d) : null, c.id ? history(c) : null));
    node.id = `slMcp-${c.id || "new"}`;
    return node;
  }

  function addTiles() {
    const free = known.most - known.connections.length;
    if (!known.may_change || adding || free < 1) return null;
    const tile = (icon, title, sub, draft, atOnce) => {
      const node = el("button", "sl-msgr-tab", P.integrations?.icon?.(icon), el("span", "sl-msgr-name", el("strong", "", title), el("small", "", sub)));
      node.type = "button";
      node.setAttribute("data-action-surface", "none");
      node.addEventListener("click", () => { if (atOnce) { void connectAtOnce(draft, atOnce); return; } adding = { ...draft }; draw(); byId(KITS[draft.kit]?.build || KITS[draft.kit]?.regions ? "slMcp-new-place" : draft.address ? "slMcp-new-token" : "slMcp-new-name")?.focus(); });
      return node;
    };
    return el("section", "fp-card", el("div", "fp-card-head", el("h3", "", t("연결 추가", "Add a connection"))), el("div", "sl-msgr-tabs sl-mcp-add",
      known.connections.some((c) => c.address === LEARN.address) ? null : tile("book", LEARN.name, t("Azure 공식 문서. 누르면 바로 연결됩니다", "The Azure documentation. One click connects it"), LEARN, LEARN_TOOLS),
      tile("code", "GitHub", t("이슈, 풀 리퀘스트, 코드 조회", "Read issues, pull requests and code"), { name: "GitHub", address: GITHUB }),
      ...Object.entries(KITS).filter(([, kit]) => !known.connections.some((c) => c.name === kit.name)).map(([id, kit]) => tile(kit.icon, kit.name, kit.sub(), { kit: id, name: kit.name, address: kit.address || kit.regions?.[0][1] || "" })),
      tile("mcp", t("다른 도구 서버", "Another tool server"), t("MCP를 지원하는 서버의 주소 입력", "Enter the address of a server that speaks MCP"), { name: "", address: "" })));
  }

  /** What a connection is good for, shown until there is one. */
  function why() {
    const asks = [
      t("AKS 노드 풀을 줄이기 전에 무엇을 확인해야 해? 공식 문서로 알려줘", "What should I check before I shrink an AKS node pool? Use the official documentation"),
      t("GitHub에 열린 이슈 중 배포와 관련된 것 있어?", "Is there an open GitHub issue about the deployment?"),
      t("이 장애와 비슷한 이슈가 전에 있었어?", "Was there an issue like this incident before?"),
    ];
    return el("section", "fp-card", el("div", "fp-card-head", el("h3", "", t("연결하면 채팅에 물어볼 수 있는 것", "What you can ask the chat once connected"))),
      el("div", "fp-card-body sl-mcp-why", el("ul", "", ...asks.map((ask) => el("li", "", ask))),
        el("p", "wb-item-sub", t("연결하지 않아도 되는 질문: 알림, 장애, 비용, 리소스, 취약점. FDAI의 기록과 Azure만으로 답합니다.", "No connection is needed for alerts, incidents, cost, resources and vulnerabilities. FDAI answers those from its own records and Azure."))));
  }

  function draw() {
    const box = byId("slMcpList");
    if (!box || !known || !page()) return;
    const openFolds = [...box.querySelectorAll("section")].map((s) => [s.id, [...s.querySelectorAll("details")].map((x) => x.open), s.querySelector(".sl-mcp-tools > .sl-mcp-list")?.scrollTop || 0]);
    // A redraw for one connection must not throw away what is being typed in another field.
    const active = box.contains(document.activeElement) ? document.activeElement : null;
    const at = active?.id && "selectionStart" in active ? { id: active.id, start: active.type === "url" ? null : active.selectionStart } : null;
    P.notice("slMcpNotice", known.may_change ? "" : t("로그인한 Owner만 연결을 바꿀 수 있습니다.", "Only a signed-in Owner can change the connections."));
    const cards = known.connections.map(card);
    if (adding) cards.push(card({ ...adding, tools: [], test: null }));
    const tiles = el("div", "", addTiles());
    tiles.id = "slMcpAdd";
    if (!cards.length) cards.push(why());
    box.replaceChildren(...cards, tiles);
    if (!known.connections.length && !known.may_change) box.append(page().state("empty", { title: t("연결한 도구 서버가 없습니다", "No tool server is connected") }));
    for (const [id, open, top] of openFolds) {
      byId(id)?.querySelectorAll("details").forEach((x, i) => { x.open = open[i] === true; });
      const list = byId(id)?.querySelector(".sl-mcp-tools > .sl-mcp-list");
      if (list) list.scrollTop = top;
    }
    if (at && document.activeElement === document.body) {
      const again = byId(at.id);
      again?.focus({ preventScroll: true });
      if (again && at.start != null) again.setSelectionRange(at.start, at.start);
    }
  }

  ["fdai:locale-change", "fdai:i18n-ready", "fdai:timezone-change"].forEach((name) => window.addEventListener(name, draw));
  window.fdaiOutsideTools = { load, stateOf, lost, problemText };
})();
