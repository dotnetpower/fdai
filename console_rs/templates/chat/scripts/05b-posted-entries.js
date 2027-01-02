// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

  /* What the person posted to another service from an answer, and how each entry stands there now. The list shows
     at once what was read last, and then asks the services. Nothing is changed there. */
  (() => {
    const API = "/api/v1/chat/outside-entries";
    const VIEW = "/chat?view=entries";
    const page = document.getElementById("cdEntries");
    const opener = document.getElementById("cdEntriesBtn");
    if (!page || !opener) return;
    const stage = page.parentElement;
    const list = document.getElementById("cdEntriesList");
    const note = document.getElementById("cdEntriesNote");
    const again = document.getElementById("cdEntriesRead");
    let turn = 0;

    const parts = () => window.FdaiParts;
    const t = (ko, en) => parts().tx(ko, en);
    const TOOLS = "/settings/integrations#slMcpList";
    const REPOSITORIES = "/governance/repositories";

    /** Why there is no state, and where it can be put right. */
    function trouble(item) {
      // A connected server has a number for a name, a code repository has an id.
      const home = /^\d+$/.test(item.connection) ? TOOLS : REPOSITORIES;
      const known = {
        reading_not_picked: ["상태를 읽는 도구가 꺼져 있습니다. 소유자가 연동 설정에서 켤 수 있습니다.", "The tool that reads the state is off. An Owner can switch it on in the integration settings.", TOOLS],
        not_connected: ["이 서비스와의 연결이 꺼져 있습니다.", "The connection to this service is off.", home],
        entry_not_found: ["그 서비스에서 찾지 못했습니다. 지워졌거나 볼 권한이 없습니다.", "It was not found there. It was deleted, or the connection may not see it."],
        entry_key_unknown: ["올릴 때 번호를 받지 못해 확인할 수 없습니다.", "The service gave no number when it was posted, so its state cannot be read."],
        state_not_offered: ["이 서비스의 상태를 읽는 방법은 아직 없습니다.", "FDAI cannot read the state at this service yet."],
        state_unclear: ["서비스의 답에서 상태를 찾지 못했습니다.", "The answer of the service holds no state."],
        timeout: ["서비스가 제때 답하지 않았습니다.", "The service did not answer in time."],
        not_recorded: ["조회 기록을 남길 수 없어 묻지 않았습니다.", "The record of this could not be written, so nothing was asked."],
      };
      const right = ["연결에 쓰는 토큰이 없거나 권한이 모자랍니다. 소유자가 바꿔야 합니다.", "The token of this connection is missing or lacks the right. An Owner has to replace it.", home];
      ["token_needed", "token_rejected", "not_allowed", "repository_token_missing", "repository_token_invalid", "repository_no_access"].forEach((code) => { known[code] = right; });
      known.tool_changed = known.tool_gone = ["서버가 도구를 바꿔서 꺼졌습니다. 소유자가 확인하고 다시 골라야 합니다.", "The server changed the tool, so it is off. An Owner has to look at it and pick it again.", TOOLS];
      return known[item.problem] || ["서비스에 연결하지 못했습니다.", "The service could not be reached."];
    }

    function badgeOf(item, isReading) {
      const { badge } = parts();
      if (!item.has_state) return badge(t("올림", "Posted"), "neutral");
      const word = t(item.state_ko, item.state_en);
      if (word) return badge(word, item.done ? "live" : "neutral");
      return isReading ? badge(t("확인 중", "Checking"), "neutral") : badge(t("확인 못 함", "Not known"), "neutral");
    }

    function outside(raw) {
      try {
        const url = new URL(String(raw || ""));
        return url.protocol === "https:" && !url.username && !url.password ? url.href : "";
      } catch (_e) {
        return "";
      }
    }

    function rowOf(item, isReading) {
      const make = (tag, cls, text) => Object.assign(document.createElement(tag), { className: cls, textContent: text || "" });
      const row = make("li", "pe-row");
      const href = outside(item.link);
      const title = make(href ? "a" : "strong", "pe-title", [/^\d+$/.test(item.key) ? `#${item.key}` : item.key, item.title].filter(Boolean).join(" "));
      // The title and the name of a state are words of the team.
      title.setAttribute("data-i18n-skip", "");
      if (href) Object.assign(title, { href, target: "_blank", rel: "noopener noreferrer" });
      const when = window.fdaiTime;
      const facts = [item.name, t(`${when.short(item.at)}에 올림`, `posted ${when.short(item.at)}`)];
      if (item.has_state && item.checked_ms && !item.problem) facts.push(t(`${when.short(item.checked_ms)}에 확인`, `checked ${when.short(item.checked_ms)}`));
      const text = make("div", "pe-text");
      text.append(title, make("small", "", facts.join(" · ")));
      if (item.problem && !isReading) {
        const [ko, en, fix] = trouble(item);
        const hadState = item.state_ko ? t(" 마지막으로 읽은 상태를 보여 줍니다.", " This is the state that was read last.") : "";
        const why = make("p", "pe-why", t(ko, en) + hadState);
        if (fix) {
          const link = make("a", "", fix === TOOLS ? t("연동 설정 열기", "Open the integration settings") : t("코드 저장소 열기", "Open the code repositories"));
          link.href = fix;
          why.append(" ", link);
        }
        text.append(why);
      }
      const mark = make("span", "pe-state");
      mark.setAttribute("data-i18n-skip", "");
      mark.append(badgeOf(item, isReading));
      row.append(mark, text);
      return row;
    }

    function draw(got, isReading) {
      const shown = got.items.filter((item) => item.has_state);
      const open = shown.filter((item) => item.state_ko && !item.done).length;
      const unknown = shown.filter((item) => !item.state_ko).length;
      const withState = shown.length > 0;
      again.hidden = !withState;
      note.textContent = !withState ? "" : isReading ? t("지금 상태를 확인하고 있습니다.", "Checking how they stand now.")
        : [
          got.items.length >= got.most ? t(`최근에 올린 ${got.most}건을 보여 줍니다.`, `These are the ${got.most} newest entries.`) : "",
          open ? t(`끝나지 않은 글 ${open}건.`, `Not finished: ${open}.`) : "",
          !open && !unknown ? t("끝나지 않은 글이 없습니다.", "Nothing is waiting.") : "",
          unknown ? t(`상태를 모르는 글 ${unknown}건.`, `State not known: ${unknown}.`) : "",
        ].filter(Boolean).join(" ");
      note.hidden = !note.textContent;
      if (!got.items.length) {
        list.replaceChildren(parts().state("empty", { title: t("올린 글이 없습니다", "Nothing posted yet"), text: t("답변 아래의 \"외부 서비스에 올리기\"로 이슈나 티켓을 만들면 여기에 모이고, 처리 상태도 함께 보입니다.", "Choose \"Post to another service\" below an answer to make an issue or a ticket. It is listed here with its state.") }));
        return;
      }
      const rows = document.createElement("ul");
      rows.className = "pe-list";
      rows.append(...got.items.map((item) => rowOf(item, isReading)));
      list.replaceChildren(rows);
    }

    async function read(all) {
      const mine = ++turn;
      try {
        const got = await parts().fetchJson(API);
        if (mine !== turn) return;
        const asks = got.items.some((item) => item.has_state);
        draw(got, asks);
        if (!asks) return;
        const res = await fetch(`${API}/read`, { method: "POST", headers: { "content-type": "application/json", accept: "application/json" }, body: JSON.stringify({ all }) }).catch(() => null);
        const now = res && res.ok ? await res.json().catch(() => null) : null;
        if (mine !== turn) return;
        draw(now || got, false);
        if (!now) {
          note.textContent = t("지금 상태를 확인하지 못했습니다. 마지막으로 읽은 상태입니다.", "The state could not be checked now. This is what was read last.");
          note.hidden = false;
        }
      } catch (err) {
        if (mine !== turn) return;
        again.hidden = note.hidden = true;
        list.replaceChildren(parts().failure(err, () => read(false)));
      }
    }

    function openView(push) {
      if (!page.hidden) return;
      // Only one view stands over the conversation.
      window.dispatchEvent(new CustomEvent("fdai:chat-view", { detail: "entries" }));
      page.hidden = false;
      stage.classList.add("is-checks");
      opener.setAttribute("aria-current", "page");
      document.getElementById("cdWorkspace").classList.remove("left-open-mobile");
      document.getElementById("cdMobileScrim").hidden = true;
      if (push) window.history.pushState({ entries: true }, "", VIEW);
      if (!list.childElementCount) list.replaceChildren(parts().loading(3));
      read(false);
      document.getElementById("cdEntriesTitle").focus({ preventScroll: true });
    }
    function hideView() {
      if (page.hidden) return;
      turn += 1;
      page.hidden = true;
      stage.classList.remove("is-checks");
      opener.removeAttribute("aria-current");
    }
    const isAsked = () => new URLSearchParams(window.location.search).get("view") === "entries";
    function closeView() {
      if (page.hidden) return;
      hideView();
      if (isAsked()) window.history.replaceState(null, "", "/chat");
    }

    window.addEventListener("fdai:chat-view", (ev) => { if (ev.detail !== "entries") hideView(); });
    document.addEventListener("DOMContentLoaded", () => {
      const say = (node, ko, en) => { node.textContent = t(ko, en); };
      say(opener.querySelector("span"), "올린 글", "Posted entries");
      say(document.getElementById("cdEntriesTitle"), "올린 글", "Posted entries");
      say(document.getElementById("cdEntriesBack"), "대화로 돌아가기", "Back to the chat");
      say(again, "지금 다시 확인", "Check again now");
      say(page.querySelector(".rc-lead"), "답변에서 GitHub, Azure DevOps, Jira 같은 서비스에 올린 글과 지금 처리 상태입니다. 내가 올린 글만 보입니다.", "What you posted from an answer to services such as GitHub, Azure DevOps or Jira, and how it stands there now. Only you see this list.");
      opener.addEventListener("click", () => openView(true));
      again.addEventListener("click", () => parts().runBusy(again, () => read(true)));
      document.getElementById("cdEntriesBack").addEventListener("click", closeView);
      document.getElementById("cdSessionList").addEventListener("click", closeView);
      document.getElementById("cdNewChatBtn").addEventListener("click", closeView);
      window.addEventListener("popstate", () => { if (isAsked()) openView(false); else closeView(); });
      if (isAsked()) openView(false);
    });
  })();
