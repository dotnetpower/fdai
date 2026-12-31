// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

/* Connecting a messenger, the same for Teams, Slack and Telegram: first the choice between one way (alerts only)
 * and both ways (questions too) with what each can do, then the firewall, then the steps of the template.
 * A connection that stops delivering says so at the top of its tab, with the cause and what to do.
 *
 *   data-connect-choice="teams"        the two ways side by side
 *   data-connect-network="teams"       the addresses of the chosen way, a text for the network team, and a test
 *   data-connect-part="teams:oneway"   shown while that way is chosen
 *   data-connect-trouble="teams"       shown while messages do not arrive
 */
(function () {
  "use strict";

  const P = window.fdaiPeoplePanels;
  const { t, el } = P;
  const parts = () => P.parts();
  const all = (name, kind) => document.querySelectorAll(`[data-connect-${name}${kind ? `="${kind}"` : ""}]`);
  const chosen = {}; // kind: the way that a person picked
  const states = {}; // kind: { suggested, ready, oneway: badge, twoway: badge }
  const compared = new Set(); // kinds whose comparison a person opened again
  const drawn = new Map(); // a part is drawn again only when it says something else

  const ONE = () => t("단방향", "One way");
  const TWO = () => t("양방향", "Both ways");
  const IN_CONSOLE = () => t("승인은 콘솔에서만 합니다", "Approvals are given in the console only");
  const NOTHING_IN = () => t("필요 없음", "Not needed");

  // Only what works today. A way that was never tried in a real Teams says so.
  const WAYS = {
    teams: {
      note: () => t("둘을 함께 쓸 수 있습니다. 승인은 어느 쪽이든 콘솔에서 합니다.", "You can use both together. Approvals are always given in the console."),
      oneway: () => ({
        title: t("채널로 알림 받기", "Alerts in a channel"), pick: t("먼저 권장", "Start here"),
        can: t("경보와 요약이 Teams 채널에 카드로 옵니다", "Alerts and summaries arrive as cards in a Teams channel"),
        cannot: t("채널에서 질문하거나 승인할 수 없습니다", "No questions and no approvals in the channel"),
        need: t("채널을 쓰는 Teams 계정과 이 콘솔의 Owner 역할", "A Teams account in the channel and the Owner role here"),
        network: t("FDAI에서 Microsoft로 나가는 연결만", "Only outbound, from FDAI to Microsoft"),
        effort: t("주소 하나를 복사해 붙여넣기. Teams 관리자가 없어도 됩니다", "Copy and paste one address. No Teams administrator is needed"),
      }),
      twoway: () => ({
        title: t("Teams 안에서 질문하기", "Questions inside Teams"),
        can: t("이 콘솔의 채팅을 Teams 앱으로 열어 묻고 답을 받습니다", "The chat of this console opens as a Teams app"),
        cannot: t("채널에서 FDAI를 불러 묻는 것은 아직 없습니다. 알림은 단방향 연결로 받습니다", "You cannot ask FDAI in a channel yet. Alerts need the one way connection"),
        need: t("앱을 올릴 Teams 관리자, https 주소의 콘솔, Owner 역할", "A Teams administrator to upload the app, a console on https, and the Owner role"),
        network: t("사용자 PC에서 콘솔로 가는 연결만", "Only from the user's computer to the console"),
        effort: t("파일 하나를 Teams 관리 센터에 올리기. 앱 등록과 권한 동의는 필요 없습니다", "Upload one file in the Teams admin center. No app registration or consent"),
        caution: t("실제 Teams에서는 아직 시험하지 않았습니다", "Not tried in a real Teams yet"),
      }),
    },
    slack: {
      note: () => t("양방향을 연결하면 알림도 같은 봇이 보냅니다. 승인은 콘솔에서 합니다.", "With both ways, the same bot also sends the alerts. Approvals are given in the console."),
      oneway: () => ({
        title: t("채널로 알림 받기", "Alerts in a channel"),
        can: t("경보와 요약이 Slack 채널에 옵니다", "Alerts and summaries arrive in a Slack channel"),
        cannot: t("Slack에서 질문하거나 승인할 수 없습니다", "No questions and no approvals in Slack"),
        need: t("Slack 앱을 설치할 권한과 이 콘솔의 Owner 역할", "The right to install a Slack app and the Owner role here"),
        network: t("FDAI에서 Slack으로 나가는 연결만", "Only outbound, from FDAI to Slack"),
        effort: t("앱을 만들고 주소 하나를 붙여넣기", "Create an app and paste one address"),
      }),
      twoway: () => ({
        title: t("Slack에서 질문하고 알림 받기", "Questions and alerts in Slack"), pick: t("권장", "Recommended"),
        can: t("봇에게 물으면 FDAI가 답하고, 알림도 옵니다", "Ask the bot and FDAI answers. Alerts arrive too"),
        cannot: IN_CONSOLE(),
        need: t("Slack 앱을 설치할 권한과 이 콘솔의 Owner 역할", "The right to install a Slack app and the Owner role here"),
        network: t("FDAI에서 Slack으로 나가는 연결만. 비공개 네트워크에서도 됩니다", "Only outbound, from FDAI to Slack. Works on a private network"),
        effort: t("앱을 만들고 토큰 두 개를 붙여넣은 뒤 채널 고르기", "Create an app, paste two tokens and choose a channel"),
      }),
    },
    telegram: {
      note: () => t("봇 하나에 채팅 하나를 연결합니다. 승인은 콘솔에서 합니다.", "One bot is connected to one chat. Approvals are given in the console."),
      oneway: () => ({
        title: t("그룹으로 알림 받기", "Alerts in a group"),
        can: t("그룹이나 채널에서 여럿이 알림을 받습니다", "Several people get the alerts in a group or channel"),
        cannot: t("그룹에서는 질문하거나 승인할 수 없습니다", "No questions and no approvals in a group"),
        need: t("Telegram 계정과 이 콘솔의 Owner 역할", "A Telegram account and the Owner role here"),
        network: t("FDAI에서 Telegram으로 나가는 연결만", "Only outbound, from FDAI to Telegram"),
        effort: t("봇을 만들어 그룹에 추가하기", "Create a bot and add it to the group"),
      }),
      twoway: () => ({
        title: t("내 채팅에서 질문하고 알림 받기", "Questions and alerts in my chat"), pick: t("권장", "Recommended"),
        can: t("봇에게 물으면 FDAI가 답하고, 알림도 옵니다", "Ask the bot and FDAI answers. Alerts arrive too"),
        cannot: t("한 사람만 씁니다. 승인은 콘솔에서만 합니다", "For one person. Approvals are given in the console only"),
        need: t("Telegram 계정과 이 콘솔의 Owner 역할", "A Telegram account and the Owner role here"),
        network: t("FDAI에서 Telegram으로 나가는 연결만. 비공개 네트워크에서도 됩니다", "Only outbound, from FDAI to Telegram. Works on a private network"),
        effort: t("봇을 만들고 토큰 하나를 붙여넣기", "Create a bot and paste one token"),
      }),
    },
  };

  // The addresses of each way. `hosts` narrows the list of the feature to what this way really calls.
  const NETWORK = {
    "teams:oneway": { feature: "teams" },
    "teams:twoway": { console: true },
    "slack:oneway": { feature: "slack", hosts: ["hooks.slack.com"] },
    "slack:twoway": { feature: "slack", hosts: ["slack.com", "wss-primary.slack.com", "wss-backup.slack.com"] },
    "telegram:oneway": { feature: "telegram" },
    "telegram:twoway": { feature: "telegram" },
  };
  const RECOMMENDED = { teams: "oneway", slack: "twoway", telegram: "twoway" };
  const way = (kind) => chosen[kind] || states[kind]?.suggested || RECOMMENDED[kind];

  /* ---------- One way or both ways ---------- */

  function card(kind, id) {
    const w = WAYS[kind][id]();
    const input = el("input", "");
    Object.assign(input, { type: "radio", name: `slWay-${kind}`, value: id, checked: way(kind) === id });
    input.addEventListener("change", () => { chosen[kind] = id; draw(kind); });
    const state = states[kind]?.[id];
    const row = (label, value) => el("div", "", el("dt", "", label), el("dd", "", value));
    const box = el("label", "sl-way", input,
      el("span", "sl-way-head", el("span", "sl-way-dir", id === "oneway" ? ONE() : TWO()), el("strong", "", w.title),
        state ? parts().badge(state.text, state.tone) : w.pick ? parts().badge(w.pick, "live") : null),
      el("dl", "sl-way-facts",
        row(t("되는 일", "Included"), w.can),
        row(t("안 되는 일", "Not included"), w.cannot),
        row(t("준비할 것", "You need"), w.need),
        row(t("네트워크", "Network"), w.network),
        row(t("하는 일", "To do"), w.effort),
        w.caution ? row(t("주의", "Note"), w.caution) : null));
    return box;
  }

  function drawChoice(kind) {
    for (const box of all("choice", kind)) {
      const short = Boolean(states[kind]?.oneway || states[kind]?.twoway) && !compared.has(kind);
      const next = JSON.stringify([way(kind), states[kind], short, document.documentElement.lang]);
      if (drawn.get(box) === next) continue;
      const focused = box.contains(document.activeElement);
      drawn.set(box, next);
      const set = el("fieldset", "sl-ways", el("legend", "", t("연결 방식", "Way to connect")), el("div", "sl-way-pair", card(kind, "oneway"), card(kind, "twoway")), el("p", "wb-item-sub", WAYS[kind].note()));
      // Once something is connected, its state matters more than the comparison.
      set.classList.toggle("is-short", short);
      if (short) set.lastChild.append(" ", parts().button({ label: t("자세히 비교", "Compare"), kind: "quiet", onClick: () => { compared.add(kind); draw(kind); } }));
      box.replaceChildren(set);
      if (focused) box.querySelector("input:checked")?.focus();
    }
    for (const part of all("part")) {
      const [of, id] = part.dataset.connectPart.split(":");
      if (of === kind) part.hidden = id !== way(kind);
    }
  }

  /* ---------- Firewall ---------- */

  const WHERE = {
    this_computer: () => t("FDAI가 이 컴퓨터에서 실행 중입니다. 회사 방화벽이 막지 않으면 할 일이 없습니다.", "FDAI runs on this computer. There is nothing to do unless a company firewall blocks it."),
    azure: () => t("나가는 연결을 방화벽으로 제한하는 곳에서만 아래 주소를 여세요.", "Open these addresses only where a firewall limits outbound connections."),
    private: () => t("이 설치는 비공개 네트워크에 있습니다. 네트워크 담당자에게 아래 주소를 열어 달라고 요청하세요.", "This installation is on a private network. Ask the network team to open these addresses."),
  };
  const facts = (rows) => el("dl", "sl-net-facts", ...rows.map(([k, v]) => el("div", "", el("dt", "", k), el("dd", "", v))));

  function consoleNetwork() {
    const host = location.host;
    const copy = [
      t("FDAI 콘솔 접속 요청", "Access request for the FDAI Console"),
      t("방향: 사용자 PC에서 콘솔로", "Direction: from user computers to the Console"),
      `- ${host}  TCP ${location.port || 443}`,
      t("인터넷에서 콘솔로 들어오는 연결은 열지 않아도 됩니다.", "Nothing from the internet has to reach the Console."),
    ].join("\n");
    return [
      facts([
        [t("사용자 PC에서 콘솔로", "User computer to the console"), el("code", "cell-mono", `${host}  TCP ${location.port || 443}`)],
        [t("FDAI에서 나가는 연결", "Outbound from FDAI"), NOTHING_IN()],
        [t("외부에서 들어오는 연결", "Inbound from outside"), NOTHING_IN()],
      ]),
      el("div", "toolbar-inline", parts().button({ label: t("요청 내용 복사", "Copy the request"), onClick: () => window.fdaiOutboundPaths?.copy(copy) })),
    ];
  }

  async function drawNetwork(kind) {
    const need = NETWORK[`${kind}:${way(kind)}`];
    for (const box of all("network", kind)) {
      const ready = Boolean(states[kind]?.[way(kind)]);
      const next = JSON.stringify([way(kind), ready, document.documentElement.lang]);
      if (drawn.get(box) === next) continue;
      drawn.set(box, next);
      const body = el("div", "disc-body sl-int-pane", parts().loading(2));
      const fold = el("details", "cs-disclosure sl-net", el("summary", "", el("span", "", need.console ? t("네트워크", "Network") : t("방화벽에서 열 주소", "Addresses to open in the firewall"))), body);
      fold.open = !ready;
      box.replaceChildren(fold);
      if (need.console) { body.replaceChildren(...consoleNetwork()); continue; }
      const show = async () => {
        try {
          const got = await window.fdaiFirewallNeeds.pick(need.feature, need.hosts);
          if (drawn.get(box) !== next) return;
          body.replaceChildren(
            el("p", "wb-item-sub", (WHERE[got.network] || WHERE.azure)()),
            facts([
              [t("FDAI에서 나가는 연결", "Outbound from FDAI"), el("code", "cell-mono", got.lines.join("\n"))],
              [t("외부에서 들어오는 연결", "Inbound from outside"), NOTHING_IN()],
            ]),
            got.actions);
        } catch (error) {
          if (drawn.get(box) === next) body.replaceChildren(parts().failure(error, show));
        }
      };
      await show();
    }
  }

  /* ---------- What is wrong, and how to fix it ---------- */

  /** One look for every failure: what was seen, what to do, and the buttons for it. */
  function problem({ seen, fix, more, buttons = [] }) {
    const box = el("div", "sl-notice sl-mcp-problem", el("strong", "", seen), fix ? el("span", "", fix) : null, more ? el("small", "", more) : null);
    if (buttons.length) box.append(el("div", "toolbar-inline", ...buttons));
    box.setAttribute("role", "alert");
    return box;
  }

  const hostOf = (address) => { try { return new URL(address).hostname.toLowerCase(); } catch (_e) { return ""; } };

  /** Reads a pasted Teams address before anything is sent. `stop` means that it cannot work. */
  function checkTeamsAddress(raw) {
    const text = String(raw || "").trim();
    if (!text) return null;
    const host = hostOf(text);
    const is = (end) => host === end || host.endsWith(`.${end}`);
    if (is("teams.microsoft.com") || is("teams.cloud.microsoft")) return { stop: true, text: t("채널 링크입니다. 1단계 마지막 화면의 웹훅 주소를 복사하세요.", "This is a link to a channel. Copy the webhook address from the last screen of step 1.") };
    if (is("webhook.office.com") || is("outlook.office.com")) return { stop: true, text: t("Microsoft가 종료한 예전 커넥터의 주소입니다. 1단계대로 워크플로에서 새로 만드세요.", "This address belongs to the connectors that Microsoft has retired. Create a new one with a workflow, as in step 1.") };
    if (!/^https:\/\//i.test(text) || !host) return { stop: true, text: t("https://로 시작하는 주소를 모두 붙여넣으세요.", "Paste the whole address. It starts with https://.") };
    const known = is("api.powerplatform.com") || is("logic.azure.com");
    if (known && !/[?&]sig=/i.test(text)) return { stop: false, tone: "bad", host, text: t("주소 끝이 잘렸거나, 로그인이 필요한 템플릿으로 만든 주소 같습니다. 끝에 sig=가 있어야 FDAI가 보낼 수 있습니다.", "The end of the address is missing, or it was made with a template that needs a sign-in. FDAI can only send to an address with sig= in it.") };
    if (!known) return { stop: false, tone: "bad", text: t("Teams 워크플로의 주소가 아닌 것 같습니다. 복사한 곳을 다시 확인하세요.", "This does not look like the address of a Teams workflow. Check where you copied it.") };
    return { stop: false, tone: "good", host, text: t("주소 형식이 맞습니다.", "The address looks right.") };
  }

  /** The words for a failed test, from the same list that explains the sent alerts. */
  function testProblem(kind, answer, buttons) {
    const text = window.fdaiSettingsFacts.deliveryText({ state: "failed", channel_kind: kind, last_error_code: answer?.error_code || answer?.error, http_status: answer?.http_status, error_detail: answer?.error_detail });
    const blocked = answer?.blocked;
    const paths = window.fdaiOutboundPaths;
    if (!blocked || !paths) return problem({ seen: t(...text.summary), fix: text.next ? t(...text.next) : "", more: answer?.http_status ? `HTTP ${answer.http_status}` : "", buttons });
    const why = paths.causeWords({ ...blocked, private_address: false });
    const request = [t("FDAI 방화벽 허용 요청", "Firewall request for FDAI"), t("방향: 나가는 연결 (출발지: FDAI가 설치된 서브넷)", "Direction: outbound (source: the subnet of FDAI)"), `- ${blocked.host}  TCP ${blocked.port}`].join("\n");
    return problem({ seen: why.seen, fix: why.fix, more: why.fix.includes(blocked.host) ? "" : `${blocked.host}:${blocked.port}`, buttons: [parts().button({ label: t("요청 내용 복사", "Copy the request"), onClick: () => paths.copy(request) }), ...buttons] });
  }

  /** A connection that worked before and stopped. `s` is what the last alerts of the channel say. */
  function setTrouble(kind, s, { seen, fix } = {}) {
    for (const box of all("trouble", kind)) {
      const broken = Boolean(s && s.failedInRow > 0);
      const lost = broken ? s.items.slice(0, s.failedInRow) : [];
      const next = broken ? JSON.stringify([lost.length, lost.at(-1)?.created_at, seen, fix, document.documentElement.lang]) : "";
      if (drawn.get(box) === next) continue;
      drawn.set(box, next);
      box.hidden = !broken;
      if (!broken) { box.replaceChildren(); continue; }
      const since = P.when(lost.at(-1).created_at);
      const n = P.num(lost.length);
      box.replaceChildren(problem({
        seen: t("알림이 도착하지 않고 있습니다", "Alerts are not arriving"),
        fix: [seen, fix].filter(Boolean).join(" "),
        more: s.sent ? t(`${since}부터 ${n}건 실패`, `${n} failed since ${since}`) : t(`${since}부터 ${n}건 이상 실패`, `At least ${n} failed since ${since}`),
      }));
    }
  }

  function setState(kind, patch) {
    states[kind] = { ...states[kind], ...patch };
    draw(kind);
  }

  function draw(kind) {
    if (!parts() || !WAYS[kind] || !all("choice", kind).length) return;
    drawChoice(kind);
    void drawNetwork(kind);
    document.dispatchEvent(new CustomEvent("fdai:connect-way", { detail: { kind, way: way(kind) } }));
  }
  const drawAll = () => Object.keys(WAYS).forEach(draw);

  window.fdaiConnect = { way, setState, setTrouble, problem, testProblem, checkTeamsAddress, hostOf };
  document.addEventListener("DOMContentLoaded", drawAll);
  ["fdai:locale-change", "fdai:i18n-ready"].forEach((name) => window.addEventListener(name, drawAll));
})();
