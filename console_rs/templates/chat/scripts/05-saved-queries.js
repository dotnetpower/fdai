// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

  /* Saved log queries: what gave a good answer once is kept here, and the chat takes it again. Each one is
     edited where it is read. An answer hands a query over with the event `fdai:save-query`. */
  (() => {
    const API = "/api/v1/chat/queries";
    const VIEW = "/chat?view=queries";
    const page = document.getElementById("cdQueries");
    const opener = document.getElementById("cdQueriesBtn");
    if (!page || !opener) return;
    const stage = page.parentElement;
    const list = document.getElementById("cdQueriesList");
    const note = document.getElementById("cdQueriesNote");
    const add = document.getElementById("cdQueriesNew");
    const cards = new Map();
    let most = 30;
    let canSave = true;

    const parts = () => window.FdaiParts;
    const t = (ko, en) => parts().tx(ko, en);
    const one = (pair) => t(pair[0], pair[1]);
    const el = (tag, cls, ...kids) => {
      const node = document.createElement(tag);
      if (cls) node.className = cls;
      node.append(...kids.filter((kid) => kid !== null && kid !== undefined && kid !== ""));
      return node;
    };
    const HOURS = [[1, "1시간", "1 hour"], [6, "6시간", "6 hours"], [24, "24시간", "24 hours"], [72, "3일", "3 days"], [168, "7일", "7 days"]];
    const ERRORS = {
      name_taken: ["같은 이름의 쿼리가 있습니다. 다른 이름을 적어 주세요.", "Another query has this name. Write a different one."],
      too_many_queries: ["더 저장할 수 없습니다. 쓰지 않는 쿼리를 먼저 지워 주세요.", "No more queries can be saved. Delete one that you do not need."],
      query_not_allowed: ["이 쿼리는 저장할 수 없습니다. 다른 곳을 읽는 명령, 주석, 사람의 로그인 기록은 쓸 수 없습니다.", "This query cannot be saved. Commands that read another place, comments and sign-in records of people are not available."],
      invalid_query: ["쿼리를 2000자 안으로 적어 주세요.", "Write a query of up to 2000 characters."],
      invalid_name: ["이름을 80자 안으로 적어 주세요.", "Write a name of up to 80 characters."],
      invalid_about: ["설명을 200자 안으로 적어 주세요.", "Write a description of up to 200 characters."],
      invalid_target: ["로그가 있는 리소스 이름을 적어 주세요.", "Write the name of the resource that holds the logs."],
      query_not_found: ["이미 지워진 쿼리입니다.", "This query was already deleted."],
      db_writes_disabled: ["이 콘솔은 저장이 꺼져 있습니다.", "Saving is switched off in this Console."],
    };
    const errorText = (status, code) => (ERRORS[code] ? one(ERRORS[code])
      : status === 401 ? t("로그인이 끝났습니다. 다시 로그인해 주세요.", "Your sign-in has ended. Please sign in again.")
        : status === 403 ? t("이 작업을 할 권한이 없습니다.", "You do not have permission for this.")
          : t("저장하지 못했습니다. 잠시 후 다시 시도해 주세요.", "It was not saved. Please try again in a moment."));

    async function send(method, path, body) {
      const res = await fetch(`${API}${path}`, {
        method, headers: { "content-type": "application/json", accept: "application/json" }, body: body ? JSON.stringify(body) : undefined,
      }).catch(() => null);
      const data = (res && await res.json().catch(() => null)) || {};
      if (!res || !res.ok) throw new Error(errorText(res ? res.status : 0, data.error));
      return data;
    }

    function field(tag, value, label, most) {
      const node = el(tag, "cs-input");
      if (tag === "input") node.type = "text";
      node.value = value;
      node.maxLength = most;
      node.setAttribute("aria-label", label);
      return node;
    }
    const labeled = (text, ...kids) => el("label", "rc-field", el("span", "", text), ...kids);
    /** The part of an Azure address that a person knows. */
    const shortName = (target) => target.split("/").filter(Boolean).pop() || "";

    /** One query with all its fields. `item.id` is empty for one that is not saved yet. */
    function makeCard(first, key) {
      let item = first;
      const isDraft = () => !item.id;
      const name = field("input", "", t("쿼리 이름", "Name of the query"), 80);
      name.classList.add("rc-name");
      name.placeholder = t("예: 결제 느린 요청", "For example: slow payment requests");
      const about = field("input", "", t("무엇을 답하는지", "What it answers"), 200);
      about.placeholder = t("예: 응답이 2초를 넘은 요청을 작업별로", "For example: requests over 2 seconds, by operation");
      const target = field("input", "", t("로그가 있는 리소스", "Resource that holds the logs"), 400);
      target.setAttribute("spellcheck", "false");
      const hours = el("select", "cs-select");
      hours.setAttribute("aria-label", t("기간", "Period"));
      const query = field("textarea", "", t("쿼리", "Query"), 2000);
      query.classList.add("rc-question", "sq-text");
      query.rows = 5;
      query.setAttribute("spellcheck", "false");
      query.setAttribute("data-raw", "");
      const error = el("p", "rc-error");
      error.setAttribute("role", "alert");
      const hint = el("p", "sq-hint");
      const save = parts().button({ label: isDraft() ? t("쿼리 저장", "Save the query") : t("저장", "Save"), kind: "main", onClick: store });
      const undo = parts().button({ label: isDraft() ? t("그만두기", "Discard") : t("되돌리기", "Undo"), kind: "quiet", onClick: reset });
      const ask = parts().button({ label: t("채팅에서 실행", "Run in the chat"), onClick: run });
      const remove = parts().button({ label: t("지우기", "Delete"), kind: "quiet", onClick: () => { sure.hidden = false; sure.querySelector("button").focus(); } });
      const sure = el("span", "rc-sure", t("이 쿼리를 지울까요? 모든 사용자에게서 사라집니다.", "Delete this query? It is gone for everyone."),
        parts().button({ label: t("지우기", "Delete"), kind: "danger", onClick: removeIt }),
        parts().button({ label: t("취소", "Cancel"), kind: "quiet", onClick: () => { sure.hidden = true; } }));
      sure.hidden = true;
      const changes = el("div", "rc-save", save, undo);
      const card = el("article", "fp-card rc-card",
        el("div", "rc-head", name, el("div", "rc-actions", ask, remove)), sure,
        el("div", "rc-fields sq-fields", labeled(t("무엇을 답하는지", "What it answers"), about), labeled(t("로그가 있는 리소스", "Resource that holds the logs"), target), labeled(t("기간", "Period"), hours)),
        query, hint, error, changes);

      const values = () => ({ name: name.value.trim(), about: about.value.trim(), target: target.dataset.full && target.value === shortName(target.dataset.full) ? target.dataset.full : target.value.trim(), query: query.value.trim(), hours: Number(hours.value) });
      const isDirty = () => isDraft() || Object.entries(values()).some(([field, value]) => value !== item[field]);
      function fill() {
        name.value = item.name;
        about.value = item.about;
        // The whole address is long and says nothing to a person, so only its name is shown and the address is kept.
        target.dataset.full = item.target.startsWith("/") ? item.target : "";
        target.value = shortName(item.target);
        query.value = item.query;
        const known = HOURS.some(([value]) => value === item.hours) ? HOURS : [...HOURS, [item.hours, `${item.hours}시간`, `${item.hours} hours`]];
        hours.replaceChildren(...known.sort((a, b) => a[0] - b[0]).map(([value, ko, en]) => { const option = el("option", "", t(ko, en)); option.value = String(value); return option; }));
        hours.value = String(item.hours);
      }
      function show() {
        const blanks = [...new Set([...query.value.matchAll(/\{([\p{L}\p{N}_]{1,30})\}/gu)].map((found) => found[1]).filter((word) => !/^\d+$/.test(word)))];
        hint.textContent = blanks.length
          ? t(`질문에서 채울 값: ${blanks.join(", ")}`, `Values that the question gives: ${blanks.join(", ")}`)
          : t("질문마다 달라지는 값은 {app}처럼 중괄호로 적으면 채팅이 채웁니다.", "Write a value that changes with each question in braces, such as {app}. The chat fills it in.");
        changes.hidden = !isDirty();
        ask.hidden = remove.hidden = isDraft();
        save.disabled = !canSave;
        remove.disabled = !canSave;
      }
      function gone() {
        cards.delete(key);
        card.remove();
        drawState();
      }
      function reset() {
        error.textContent = "";
        if (isDraft()) return gone();
        fill();
        show();
      }
      async function store() {
        error.textContent = "";
        save.disabled = true;
        try {
          const saved = await send(isDraft() ? "POST" : "PATCH", isDraft() ? "" : `/${item.id}`, values());
          const isNew = isDraft();
          if (isNew) {
            cards.delete(key);
            card.replaceWith(addCard(saved.item).node);
          } else {
            item = saved.item;
            fill();
          }
          window.fdaiToast(t("쿼리를 저장했습니다. 이제 채팅이 비슷한 질문에 씁니다.", "The query was saved. The chat now uses it for similar questions."));
        } catch (err) { error.textContent = err.message; }
        show();
        drawState();
      }
      async function removeIt() {
        try {
          await send("DELETE", `/${item.id}`);
          gone();
          window.fdaiToast(t("쿼리를 지웠습니다.", "The query was deleted."));
        } catch (err) { error.textContent = err.message; }
      }
      function run() {
        const blanks = (item.blanks || []).map((word) => ` ${word}: `).join(",");
        const input = document.getElementById("cdInput");
        closeView();
        input.value = `${t(`저장한 쿼리 "${item.name}" 실행해줘.`, `Run the saved query "${item.name}".`)}${blanks}`;
        input.dispatchEvent(new Event("input", { bubbles: true }));
        input.focus();
      }
      card.addEventListener("input", () => { error.textContent = ""; show(); });
      fill();
      show();
      return { node: card, isDirty, isDraft, focus: () => name.focus(), update: (next) => { if (isDirty()) return; item = next; fill(); show(); } };
    }

    function addCard(item, key = item.id) {
      const card = makeCard(item, key);
      cards.set(key, card);
      return card;
    }

    function addDraft(ready) {
      cards.get("draft")?.node.remove();
      const card = addCard({ id: "", name: "", about: "", target: "", query: "", hours: 24, ...ready }, "draft");
      card.node.classList.add("is-draft");
      list.prepend(card.node);
      drawState();
      card.focus();
      card.node.scrollIntoView({ block: "nearest" });
    }

    function drawState() {
      const saved = [...cards.values()].filter((card) => !card.isDraft()).length;
      const isFull = saved >= most;
      add.disabled = isFull || !canSave;
      note.textContent = !canSave ? one(ERRORS.db_writes_disabled) : isFull ? t(`${most}개까지 저장할 수 있습니다.`, `Up to ${most} queries can be saved.`) : "";
      note.hidden = !note.textContent;
      opener.querySelector("small").textContent = saved ? String(saved) : "";
      list.querySelector(".fp-state")?.remove();
      if (!cards.size) list.append(parts().state("empty", { title: t("저장한 쿼리가 없습니다", "No saved query yet"), text: t("로그를 조회한 답변의 \"조회한 기록\"에서 항목을 열고 \"쿼리 저장\"을 누르면 여기에 모입니다.", "Open an entry under \"Records read\" of an answer that read logs, and choose \"Save query\".") }));
    }

    async function read() {
      try {
        const got = await parts().fetchJson(API);
        most = got.most;
        canSave = got.can_save === true;
        list.querySelectorAll(".fp-state, .fp-loading").forEach((node) => node.remove());
        const known = new Set(got.items.map((item) => item.id));
        [...cards.entries()].forEach(([key, card]) => {
          if (card.isDraft() || known.has(key)) return;
          card.node.remove();
          cards.delete(key);
        });
        got.items.forEach((item) => (cards.has(item.id) ? cards.get(item.id).update(item) : list.append(addCard(item).node)));
        drawState();
      } catch (err) {
        list.querySelectorAll(".fp-state, .fp-loading").forEach((node) => node.remove());
        list.prepend(parts().failure(err, read));
      }
    }

    function openView(push) {
      if (!page.hidden) return;
      // Only one view stands over the conversation.
      window.dispatchEvent(new CustomEvent("fdai:chat-view", { detail: "queries" }));
      page.hidden = false;
      stage.classList.add("is-checks");
      opener.setAttribute("aria-current", "page");
      document.getElementById("cdWorkspace").classList.remove("left-open-mobile");
      document.getElementById("cdMobileScrim").hidden = true;
      if (push) window.history.pushState({ queries: true }, "", VIEW);
      if (!cards.size) list.replaceChildren(parts().loading(3));
      read();
      document.getElementById("cdQueriesTitle").focus({ preventScroll: true });
    }
    function hideView() {
      if (page.hidden) return;
      page.hidden = true;
      stage.classList.remove("is-checks");
      opener.removeAttribute("aria-current");
    }
    function closeView() {
      if (page.hidden) return;
      hideView();
      if (new URLSearchParams(window.location.search).get("view") === "queries") window.history.replaceState(null, "", "/chat");
    }

    window.addEventListener("beforeunload", (ev) => {
      if ([...cards.values()].some((card) => card.isDirty())) ev.preventDefault();
    });
    window.addEventListener("fdai:chat-carried", () => { if (!page.hidden) read(); });
    window.addEventListener("fdai:chat-view", (ev) => { if (ev.detail !== "queries") hideView(); });
    window.addEventListener("fdai:save-query", (ev) => {
      openView(true);
      const given = ev.detail || {};
      addDraft({ name: String(given.name || "").slice(0, 80), target: String(given.target || ""), query: String(given.query || ""), hours: Number(given.hours) || 24 });
    });
    document.addEventListener("DOMContentLoaded", () => {
      const say = (node, ko, en) => { node.textContent = t(ko, en); };
      say(opener.querySelector("span"), "저장한 쿼리", "Saved queries");
      say(document.getElementById("cdQueriesTitle"), "저장한 쿼리", "Saved queries");
      say(document.getElementById("cdQueriesBack"), "대화로 돌아가기", "Back to the chat");
      say(add, "직접 추가", "Add one");
      say(page.querySelector(".rc-lead"), "좋은 답을 준 로그 쿼리를 모아 두면 채팅이 비슷한 질문에 다시 씁니다. 모든 사용자가 함께 씁니다.", "Keep a log query that gave a good answer, and the chat takes it again for similar questions. Everyone shares them.");
      opener.addEventListener("click", () => openView(true));
      add.addEventListener("click", () => addDraft({}));
      document.getElementById("cdQueriesBack").addEventListener("click", closeView);
      document.getElementById("cdSessionList").addEventListener("click", closeView);
      document.getElementById("cdNewChatBtn").addEventListener("click", closeView);
      const isAsked = () => new URLSearchParams(window.location.search).get("view") === "queries";
      window.addEventListener("popstate", () => { if (isAsked()) openView(false); else closeView(); });
      if (isAsked()) openView(false);
    });
  })();
