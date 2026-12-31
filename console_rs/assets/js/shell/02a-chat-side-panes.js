// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

  // Side panes of the chat. Left: conversations to go back to. Right: what this conversation asked
  // and which sources it used, then the operations figures and the answer settings.

  // <fdai-chat-side-text>
  const CHAT_DAY_MS = 86400000;
  const CHAT_KST_OFFSET_MS = 9 * 3600000;

  // A list title is for finding a conversation: the command and the screen prefix only repeat.
  function chatTitleText(raw) {
    const full = String(raw == null ? "" : raw).replace(/\s+/g, " ").trim();
    let text = full.replace(/^\/[a-z][\w-]*\s+/i, "").replace(/^\[[^\]]{1,160}\]\s*/, "").trim();
    // The server cuts long titles, which can leave an opening quotation mark alone.
    if (/^['"]/.test(text) && text.indexOf(text[0], 1) < 0) text = text.slice(1).trim();
    return text || full;
  }

  // Which date heading a conversation belongs under, and the short time shown in its row (KST).
  function chatTimeGroup(ts, now) {
    const ms = typeof ts === "number" ? ts : Date.parse(String(ts || ""));
    if (!Number.isFinite(ms)) return { key: "undated", label: tUi("그 밖의 대화", "Other conversations"), stamp: "" };
    const at = new Date(ms + CHAT_KST_OFFSET_MS);
    const today = new Date(now + CHAT_KST_OFFSET_MS);
    const age = Math.floor(today.getTime() / CHAT_DAY_MS) - Math.floor(at.getTime() / CHAT_DAY_MS);
    const clock = at.toISOString().slice(11, 16);
    if (age <= 0) return { key: "today", label: tUi("오늘", "Today"), stamp: clock };
    if (age === 1) return { key: "yesterday", label: tUi("어제", "Yesterday"), stamp: clock };
    const year = at.getUTCFullYear();
    const month = at.getUTCMonth();
    const sameYear = year === today.getUTCFullYear();
    const monthEn = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"][month];
    const stamp = tUi(`${month + 1}.${at.getUTCDate()}`, `${monthEn} ${at.getUTCDate()}`);
    if (age < 7) return { key: "week", label: tUi("지난 7일", "Last 7 days"), stamp };
    if (sameYear && month === today.getUTCMonth()) {
      return { key: "month", label: tUi("이번 달", "Earlier this month"), stamp };
    }
    return {
      key: `${year}-${month + 1}`,
      label: sameYear ? tUi(`${month + 1}월`, monthEn) : tUi(`${year}년 ${month + 1}월`, `${monthEn} ${year}`),
      stamp,
    };
  }

  // Conversations and operations records are different things, so they never share one list.
  function groupChatThreads(threads, { tab, query, pins, now }) {
    const q = String(query || "").trim().toLowerCase();
    const groups = [];
    const add = (key, label, item) => {
      let group = groups.find((g) => g.key === key);
      if (!group) groups.push(group = { key, label, items: [] });
      group.items.push(item);
    };
    const found = threads.filter((t) =>
      (t.kind === "chat") === (tab === "chats") && (!q || `${t.title} ${t.sub}`.toLowerCase().includes(q)));
    if (tab === "records") {
      const open = tUi("진행 중인 인시던트", "Open incidents");
      const closed = tUi("해결 · 종료된 인시던트", "Resolved or closed incidents");
      const sent = tUi("전달 기록", "Delivery records");
      found.filter((t) => t.kind === "incident" && t.open).forEach((t) => add("open", open, t));
      found.filter((t) => t.kind === "incident" && !t.open).forEach((t) => add("closed", closed, t));
      found.filter((t) => t.kind !== "incident").forEach((t) => add("sent", sent, t));
      return groups;
    }
    const starred = tUi("즐겨찾기", "Starred");
    found.filter((t) => pins.includes(t.id)).forEach((t) => add("starred", starred, t));
    found.filter((t) => !pins.includes(t.id)).forEach((t) => {
      const when = chatTimeGroup(t.ts, now);
      add(when.key, when.label, t);
    });
    return groups;
  }
  // </fdai-chat-side-text>

  const CHAT_SIDE_ICONS = {
    compose: `<svg width="15" height="15" viewBox="0 0 20 20" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M10.5 4H5.5A1.5 1.5 0 004 5.5v9A1.5 1.5 0 005.5 16h9a1.5 1.5 0 001.5-1.5v-5"/><path d="M8 12l.6-2.6 6.3-6.3a1.2 1.2 0 011.7 0l.3.3a1.2 1.2 0 010 1.7l-6.3 6.3z"/></svg>`,
    search: `<svg width="14" height="14" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" aria-hidden="true"><circle cx="7" cy="7" r="4.6"/><path d="M10.5 10.5L14 14"/></svg>`,
    more: `<svg width="14" height="14" viewBox="0 0 16 16" fill="currentColor" aria-hidden="true"><circle cx="3.2" cy="8" r="1.3"/><circle cx="8" cy="8" r="1.3"/><circle cx="12.8" cy="8" r="1.3"/></svg>`,
    star: `<svg width="14" height="14" viewBox="0 0 20 20" stroke="currentColor" stroke-width="1.6" stroke-linejoin="round" aria-hidden="true"><path d="M10 2.8l2.2 4.6 5 .7-3.6 3.5.9 5L10 14.2l-4.5 2.4.9-5L2.8 8.1l5-.7z"/></svg>`,
    go: `<svg width="12" height="12" viewBox="0 0 12 12" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M4.5 2.5L8 6l-3.5 3.5"/></svg>`,
    panelLeft: `<svg width="15" height="15" viewBox="0 0 20 20" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><rect x="2.5" y="3.5" width="15" height="13" rx="2"/><path d="M7.5 3.5v13"/></svg>`,
  };
  // The chat page keeps its stars here too, so a star set in one place shows in the other.
  const CHAT_PREFS_KEY = "fdai.chat.prefs.v1";
  const CHAT_PINS_MAX = 32;
  const CHAT_SOURCES_SHOWN = 5;
  const CHAT_TIGHT_WIDTH = 1180;
  let histTab = "chats";
  // The row whose menu is open: { id, step: "menu" | "rename" | "delete" }.
  let histMenu = null;
  let chatSourcesExpanded = false;
  let chatInspAutoHidden = false;

  function readChatPins() {
    try {
      const ids = JSON.parse(window.localStorage.getItem(CHAT_PREFS_KEY) || "{}")?.pinnedIds;
      return Array.isArray(ids) ? ids.map(String) : [];
    } catch (_e) {
      return [];
    }
  }

  function toggleChatPin(id) {
    const pins = readChatPins();
    const next = pins.includes(id) ? pins.filter((p) => p !== id) : [id, ...pins].slice(0, CHAT_PINS_MAX);
    try {
      let prefs = {};
      try { prefs = JSON.parse(window.localStorage.getItem(CHAT_PREFS_KEY) || "{}") || {}; } catch (_e) { /* replace unreadable preferences */ }
      window.localStorage.setItem(CHAT_PREFS_KEY, JSON.stringify({ ...prefs, pinnedIds: next }));
    } catch (_e) {
      showToast(tUi("브라우저에 즐겨찾기를 저장하지 못했습니다.", "The star could not be saved in this browser."));
    }
  }

  function chatPaneThreads() {
    return liveChatThreads;
  }

  function chatThreadRowHtml(t, { active, pinned, now }) {
    const esc = escapeShellHtml;
    const title = chatTitleText(t.title);
    const cur = active ? ' aria-current="true"' : "";
    if (t.kind !== "chat") {
      return `
        <div class="chat-hist-row is-record">
          <button type="button" class="chat-hist-item" data-thread-id="${esc(t.id)}" title="${esc(t.title)}">
            <span class="chat-hist-title" data-i18n-skip>${esc(title)}</span>
            <span class="chat-hist-sub">${esc(t.sub)}</span>
          </button>
        </div>`;
    }
    const live = t.ts != null;
    const stamp = live ? chatTimeGroup(t.ts, now).stamp : "";
    const asked = t.turnCount ? tUi(`질문 ${t.turnCount}개`, t.turnCount === 1 ? "1 question" : `${t.turnCount} questions`) : "";
    const when = live && window.fdaiV1Humanize?.timestamp ? window.fdaiV1Humanize.timestamp(t.ts) : t.sub;
    const starLabel = pinned ? tUi("즐겨찾기 해제", "Remove star") : tUi("즐겨찾기에 추가", "Add star");
    return `
        <div class="chat-hist-row${active ? " is-active" : ""}">
          <button type="button" class="chat-hist-item" data-thread-id="${esc(t.id)}"${cur} title="${esc([t.title, [asked, when].filter(Boolean).join(" · ")].join("\n"))}">
            <span class="chat-hist-title" data-i18n-skip>${esc(title)}</span>
            ${t.unread ? `<span class="chat-hist-unread"><span class="cs-sr-only">${esc(tUi("안 읽음", "Unread"))}</span></span>` : ""}
            ${stamp ? `<span class="chat-hist-time" data-i18n-skip>${esc(stamp)}</span>` : ""}
          </button>
          <button type="button" class="chat-hist-star" data-thread-star="${esc(t.id)}" aria-pressed="${pinned ? "true" : "false"}" title="${esc(starLabel)}" aria-label="${esc(`${title}: ${starLabel}`)}">${CHAT_SIDE_ICONS.star}</button>
          ${live ? `<button type="button" class="chat-hist-star chat-hist-more" data-thread-more="${esc(t.id)}" aria-expanded="${histMenu?.id === t.id}" title="${esc(tUi("더 보기", "More"))}" aria-label="${esc(`${title}: ${tUi("더 보기", "More")}`)}">${CHAT_SIDE_ICONS.more}</button>` : ""}
        </div>${live && histMenu?.id === t.id ? chatThreadMenuHtml(t) : ""}`;
  }

  function chatThreadMenuHtml(t) {
    const esc = escapeShellHtml;
    const button = (act, label) => `<button type="button" class="chat-side-link" data-thread-act="${act}">${esc(label)}</button>`;
    const cancel = button("cancel", tUi("취소", "Cancel"));
    if (histMenu.step === "rename") {
      const label = tUi("대화 이름", "Conversation name");
      return `<form class="chat-hist-menu" data-thread-rename="${esc(t.id)}">
          <input class="cs-input" type="text" name="title" maxlength="80" required aria-label="${esc(label)}" value="${esc(t.title)}" data-i18n-skip>
          <button type="submit" class="chat-side-link">${esc(tUi("저장", "Save"))}</button>${cancel}
        </form>`;
    }
    if (histMenu.step === "delete") {
      return `<div class="chat-hist-menu" role="group">
          <span>${esc(tUi("이 대화를 삭제할까요? 되돌릴 수 없습니다.", "Delete this conversation? This cannot be undone."))}</span>
          ${button("delete-now", tUi("삭제", "Delete"))}${cancel}
        </div>`;
    }
    return `<div class="chat-hist-menu" role="group">
        ${button("rename", tUi("이름 바꾸기", "Rename"))}${button("export", tUi("파일로 저장", "Save as file"))}${button("delete", tUi("삭제", "Delete"))}
      </div>`;
  }

  function setHistMenu(next) {
    histMenu = next;
    renderHistoryItems();
    const menu = document.querySelector("#chatHistoryList .chat-hist-menu");
    const field = menu?.querySelector("input");
    if (field) { field.focus(); field.select(); } else menu?.querySelector("button")?.focus();
  }

  const chatSessionUrl = (id) => `/api/v1/chat/sessions/${encodeURIComponent(id)}`;

  async function renameChatThread(id, title) {
    try {
      const resp = await fetch(chatSessionUrl(id), {
        method: "PATCH",
        headers: { "Content-Type": "application/json", Accept: "application/json" },
        body: JSON.stringify({ title }),
      });
      const result = resp.ok ? await resp.json() : null;
      if (!result?.renamed) throw new Error(`HTTP ${resp.status}`);
      const found = liveChatThreads.find((t) => t.id === id);
      if (found) found.title = String(result.title || title);
      setHistMenu(null);
      window.fdaiTabSync?.post({ kind: "chat", domain: "chat", sessionId: id, change: "list" });
    } catch (_e) {
      showToast(tUi("대화 이름을 바꾸지 못했습니다.", "The conversation could not be renamed."));
    }
  }

  async function deleteChatThread(id) {
    try {
      const resp = await fetch(chatSessionUrl(id), { method: "DELETE", headers: { Accept: "application/json" } });
      if (!resp.ok) throw new Error(`HTTP ${resp.status}`);
      liveChatThreads = liveChatThreads.filter((t) => t.id !== id);
      if (readChatPins().includes(id)) toggleChatPin(id);
      if (liveChatActiveId === id && !isBusy) {
        liveChatActiveId = `conv-${Date.now()}`;
        renderActiveThread(null);
        syncShellChatUrl();
      }
      setHistMenu(null);
      window.fdaiTabSync?.post({ kind: "chat", domain: "chat", sessionId: id, change: "list" });
    } catch (_e) {
      showToast(tUi("대화를 삭제하지 못했습니다.", "The conversation could not be deleted."));
    }
  }

  async function exportChatThread(thread) {
    try {
      const resp = await fetch(`${chatSessionUrl(thread.id)}/turns`, { headers: { Accept: "application/json" } });
      if (!resp.ok) throw new Error(`HTTP ${resp.status}`);
      const turns = (await resp.json()).turns || [];
      const text = [`# ${thread.title}`].concat(turns.map((t) => [
        `## ${t.user_message || ""}`,
        t.recorded_at_kst || t.recorded_at || "",
        t.assistant_answer || "",
        (t.citations || []).map((c) => `- ${c.label || ""} ${c.detail || ""} ${c.observed_at || ""}`.trim()).join("\n"),
      ].filter(Boolean).join("\n\n"))).join("\n\n");
      const link = document.createElement("a");
      link.href = URL.createObjectURL(new Blob([text], { type: "text/markdown" }));
      link.download = `${thread.title.replace(/[^\p{L}\p{N}]+/gu, "-").slice(0, 60) || "chat"}.md`;
      link.click();
      window.setTimeout(() => URL.revokeObjectURL(link.href), 1000);
      setHistMenu(null);
    } catch (_e) {
      showToast(tUi("대화를 파일로 저장하지 못했습니다.", "The conversation could not be saved as a file."));
    }
  }

  function runChatThreadAct(act) {
    const thread = histMenu && liveChatThreads.find((t) => t.id === histMenu.id);
    if (!thread || act === "cancel") setHistMenu(null);
    else if (act === "rename" || act === "delete") setHistMenu({ id: thread.id, step: act });
    else if (act === "delete-now") deleteChatThread(thread.id);
    else if (act === "export") exportChatThread(thread);
  }

  function chatListEmptyHtml(query) {
    const esc = escapeShellHtml;
    const note = (text, button) => `<div class="chat-hist-empty"><p>${esc(text)}</p>${button || ""}</div>`;
    if (!liveChatLoaded) {
      return `<div class="chat-hist-skeleton" role="status" aria-label="${esc(tUi("대화 목록을 불러오는 중", "Loading conversations"))}">${"<span></span>".repeat(6)}</div>`;
    }
    if (liveChatLoadFailed && !liveChatThreads.length) {
      return note(tUi("대화 목록을 불러오지 못했습니다.", "The conversations could not be loaded."),
        `<button type="button" class="chat-side-link" data-chat-list-retry>${esc(tUi("다시 시도", "Try again"))}</button>`);
    }
    if (query) {
      return note(tUi("검색 결과가 없습니다.", "Nothing matches the search."),
        `<button type="button" class="chat-side-link" data-chat-list-clear>${esc(tUi("검색 지우기", "Clear search"))}</button>`);
    }
    return note(histTab === "records"
      ? tUi("표시할 운영 기록이 없습니다.", "There are no operations records.")
      : tUi("아직 대화가 없습니다. 질문을 보내면 여기에 저장됩니다.", "No conversations yet. They are saved here when you ask a question."));
  }

  function renderHistoryItems() {
    const list = document.getElementById("chatHistoryList");
    if (!list) return;
    const query = (document.getElementById("chatHistorySearch")?.value || "").trim();
    const threads = chatPaneThreads();
    const chats = threads.filter((t) => t.kind === "chat").length;
    const records = threads.length - chats;
    const tabs = document.getElementById("chatHistoryTabs");
    if (!records) histTab = "chats";
    if (tabs) {
      tabs.hidden = !records;
      tabs.querySelectorAll("[data-hist-tab]").forEach((btn) => {
        const tab = btn.getAttribute("data-hist-tab");
        btn.classList.toggle("is-active", tab === histTab);
        btn.setAttribute("aria-pressed", String(tab === histTab));
        const count = btn.querySelector(".chat-hist-count");
        if (count) count.textContent = String(tab === "records" ? records : chats);
      });
    }
    const now = Date.now();
    const pins = readChatPins();
    const curId = liveChatActiveId;
    const groups = groupChatThreads(threads, { tab: histTab, query, pins, now });
    // Sample conversations have no real date, so a heading over them would say nothing.
    const headed = groups.some((g) => g.key !== "undated");
    const top = list.scrollTop;
    const held = list.contains(document.activeElement) ? document.activeElement : null;
    const heldAttr = held && ["data-thread-id", "data-thread-star", "data-thread-more"].find((a) => held.hasAttribute(a));
    const heldId = heldAttr ? held.getAttribute(heldAttr) : "";
    list.innerHTML = groups.map((g) => `
      <section class="chat-hist-group"${headed ? ` aria-label="${escapeShellHtml(g.label)}"` : ""}>
        ${headed ? `<h4 class="chat-hist-label">${escapeShellHtml(g.label)}</h4>` : ""}
        ${g.items.map((t) => chatThreadRowHtml(t, { active: t.id === curId, pinned: pins.includes(t.id), now })).join("")}
      </section>`).join("") || chatListEmptyHtml(query);
    list.scrollTop = top;
    if (heldAttr) {
      Array.from(list.querySelectorAll(`[${heldAttr}]`)).find((b) => b.getAttribute(heldAttr) === heldId)?.focus({ preventScroll: true });
    }
    renderChatConversationPane();
  }

  function openChatThread(id) {
    if (isBusy) {
      showToast(tUi("답변이 끝난 뒤에 다른 대화를 열 수 있습니다.", "You can open another conversation when the answer is finished."));
      return;
    }
    const found = (liveChatThreads).find((t) => t.id === id);
    if (!found) return;
    if (!chatFullscreen) dockHistoryOpen = false;
    if (window.innerWidth <= 780) fullHistoryOpen = false;
    if (found.kind !== "chat") {
      // A record has no conversation of its own. Prepare the question and let the operator send it.
      liveChatActiveId = `conv-${Date.now()}`;
      renderActiveThread(null);
      const input = document.getElementById("chatInput");
      if (input) {
        input.value = tUi(
          found.prompt || `${found.title}의 현황과 관련 자료를 요약해 줘.`,
          `Summarize the current status, the impact and the related records of ${found.title}.`
        );
        input.dispatchEvent(new Event("input", { bubbles: true }));
        window.setTimeout(() => input.focus(), 0);
      }
    } else {
      liveChatActiveId = found.id;
      loadShellLiveSessionTurns(found.id);
    }
    renderHistoryItems();
    syncChatVisibility();
    syncShellChatUrl();
  }

  function readChatConversation() {
    const inner = document.getElementById("chatTranscriptInner");
    if (!inner) return { questions: [], sources: [] };
    const questions = Array.from(inner.querySelectorAll(".chat-turn-user")).map((node) => ({
      node,
      text: chatTitleText(node.querySelector(".chat-bubble-user")?.textContent),
    }));
    const sources = new Map();
    // The latest answer is the one being read, so its sources come first.
    Array.from(inner.querySelectorAll(".ed-turn")).reverse().forEach((turn) => {
      turn.querySelectorAll(".ed-src-row").forEach((row) => {
        const link = row.querySelector("a.ed-src-open");
        const label = row.querySelector(".ed-src-label")?.textContent.trim() || "";
        const href = link?.getAttribute("href") || "";
        const key = `${href}\n${label}`;
        if (!label || !href || sources.has(key)) return;
        sources.set(key, {
          href,
          label,
          kind: row.querySelector(".ed-src-kind")?.textContent.trim() || "",
          icon: row.querySelector(".ed-src-ref .ed-kind")?.outerHTML || "",
        });
      });
    });
    return { questions, sources: Array.from(sources.values()) };
  }

  function renderChatConversationPane() {
    const host = document.getElementById("chatSideConversation");
    if (!host) return;
    const esc = escapeShellHtml;
    const { questions, sources } = readChatConversation();
    const shown = chatSourcesExpanded ? sources : sources.slice(0, CHAT_SOURCES_SHOWN);
    const rest = sources.length - shown.length;
    const html = !questions.length
      ? `<h4 class="chat-side-head">${esc(tUi("이 대화", "This conversation"))}</h4>
         <p class="chat-side-note">${esc(tUi("질문을 보내면 여기에서 질문을 다시 찾고, 답변이 참고한 출처를 볼 수 있습니다.", "When you ask, your questions and the sources of the answers appear here."))}</p>`
      : `<h4 class="chat-side-head">${esc(tUi("이 대화의 질문", "Questions in this conversation"))}<span data-i18n-skip>${questions.length}</span></h4>
         <ol class="chat-side-outline">
           ${questions.map((q, i) => `<li><button type="button" data-i18n-skip data-chat-question="${i}" title="${esc(q.text)}"><span class="chat-side-num" aria-hidden="true">${i + 1}</span><span class="chat-side-text" data-i18n-skip>${esc(q.text)}</span></button></li>`).join("")}
         </ol>
         ${sources.length ? `
         <h4 class="chat-side-head">${esc(tUi("참고한 출처", "Sources used"))}<span data-i18n-skip>${sources.length}</span></h4>
         <ul class="chat-side-sources">
           ${shown.map((s) => `<li><a href="${esc(s.href)}" title="${esc(s.label)}">${s.icon}<span class="chat-side-source"><span class="chat-side-text">${esc(s.label)}</span><span class="chat-side-sub">${esc(s.kind)}</span></span></a></li>`).join("")}
         </ul>
         ${rest > 0 ? `<button type="button" class="chat-side-link" data-chat-sources-more>${esc(tUi(`${rest}개 더 보기`, `Show ${rest} more`))}</button>` : ""}` : ""}`;
    if (host.dataset.sig !== html) {
      host.dataset.sig = html;
      // fdai-ignore: fdai.js.inner-html reason=every value is escaped; the icon is a copy of an element already on this page
      host.innerHTML = html;
    }
    markCurrentChatQuestion();
  }

  // The question whose answer is on screen: the last one that starts above the upper third.
  function markCurrentChatQuestion() {
    const host = document.getElementById("chatSideConversation");
    const scroller = document.getElementById("chatTranscript");
    const buttons = host ? Array.from(host.querySelectorAll("[data-chat-question]")) : [];
    if (!scroller || !buttons.length || !scroller.clientHeight) return;
    const line = scroller.getBoundingClientRect().top + scroller.clientHeight / 3;
    let current = 0;
    scroller.querySelectorAll(".chat-turn-user").forEach((node, i) => {
      if (node.getBoundingClientRect().top <= line) current = i;
    });
    buttons.forEach((btn, i) => {
      if (i === current) btn.setAttribute("aria-current", "true");
      else btn.removeAttribute("aria-current");
    });
  }

  function goToChatQuestion(index) {
    const node = readChatConversation().questions[index]?.node;
    const scroller = document.getElementById("chatTranscript");
    if (!node || !scroller) return;
    const calm = document.documentElement.dataset.reducedMotion === "true" || window.matchMedia?.("(prefers-reduced-motion: reduce)").matches;
    const top = scroller.scrollTop + node.getBoundingClientRect().top - scroller.getBoundingClientRect().top - 20;
    scroller.scrollTo({ top, behavior: calm ? "instant" : "smooth" });
    if (window.innerWidth <= 780) setChatInspectorHidden(true);
  }

  function chatVisualsToggleHtml(on) {
    return `
          <button type="button" class="ed-visuals-toggle${on ? " is-on" : ""}" id="chatVisualsToggleShell" data-chat-visuals-toggle="1" role="switch" aria-checked="${on ? "true" : "false"}" aria-label="답변에 그래프와 차트 포함" data-ut-title="그래프와 차트" data-ut-body="관계 그래프와 차트를 답변에 넣습니다.">
            <span class="ed-visuals-toggle-lbl">${on ? "켜짐" : "꺼짐"}</span>
            <span class="ed-visuals-toggle-track"><span class="ed-visuals-toggle-thumb"></span></span>
          </button>`;
  }

  function renderChatInspector(pane) {
    const esc = escapeShellHtml;
    const surface = chatFullscreen ? "fullscreen" : "sidebar";
    const visuals = window.fdaiChatVisuals ? window.fdaiChatVisuals.isEnabled(surface) : chatFullscreen;
    const pulse = typeof window.fdaiV1Live?.getLastPulse === "function" ? window.fdaiV1Live.getLastPulse() : null;
    const measured = pulse?.measurement_status === "measured";
    // A figure that was not measured is said to be so; it is never shown as zero.
    const figure = (value) => (measured && value != null && Number.isFinite(Number(value))
      ? Number(value).toLocaleString()
      : tUi("미측정", "Not measured"));
    // A screen that this edition does not have gets no row, because its address would not open.
    const row = (panel, label, value) => window.fdaiIsPanelDisabled?.(panel) ? "" : `<a class="chat-side-stat" href="${esc(panelUrl(panel))}"><span>${esc(label)}</span>${value == null ? CHAT_SIDE_ICONS.go : `<strong data-i18n-skip>${esc(value)}</strong>`}</a>`;
    const screen = currentPanelTitle === menuDomainLabel() ? currentPanelTitle : `${menuDomainLabel()} / ${currentPanelTitle}`;
    const middle = `
        <section class="chat-side-sec">
          <h4 class="chat-side-head">${esc(tUi("운영 현황", "Operations now"))}</h4>
          ${row("resources", tUi("관측 리소스", "Observed resources"), figure(pulse?.azure_resources_total))}
          ${row("incidents", tUi("진행 중인 인시던트", "Open incidents"), figure(pulse?.open_incidents))}
          ${row("hil-queue", tUi("승인 대기", "Waiting for approval"), figure(pulse?.hil_pending))}
          ${row("ontology", tUi("구성도", "Resource map"))}
          ${row("audit", tUi("운영 이력", "Operations history"))}
        </section>`;
    const html = `
        <section class="chat-side-sec" id="chatSideConversation"></section>
        ${middle}
        <section class="chat-side-sec">
          <h4 class="chat-side-head">${esc(tUi("답변 설정", "Answer settings"))}</h4>
          <div class="chat-side-row"><span>${esc(tUi("기준 화면", "Based on screen"))}</span><strong id="chatInspContext">${esc(screen)}</strong></div>
          <div class="chat-side-row"><span>답변에 그래프와 차트 포함</span>${chatVisualsToggleHtml(visuals)}</div>
          <p class="chat-side-note">${esc(tUi("조회 전용입니다. 변경은 담당자 승인을 거쳐야 실행됩니다.", "Read-only. A change runs only after an owner approves it."))}</p>
        </section>`;
    if (pane.dataset.sig === html) return;
    const top = pane.scrollTop;
    pane.dataset.sig = html;
    pane.innerHTML = html;
    renderChatConversationPane();
    pane.scrollTop = top;
  }

  function setChatInspectorHidden(hidden) {
    document.getElementById("fdaiChatSidebar")?.classList.toggle("is-insp-hidden", hidden);
    document.getElementById("chatInspectorToggle")?.setAttribute("aria-pressed", String(!hidden));
  }

  // Three columns leave too little room for the answer in a narrow window, so the side panes step back.
  function fitChatPanesToWidth() {
    if (!chatFullscreen) return;
    if (window.innerWidth <= 780) fullHistoryOpen = false;
    const aside = document.getElementById("fdaiChatSidebar");
    if (!aside) return;
    if (window.innerWidth <= CHAT_TIGHT_WIDTH) {
      if (!aside.classList.contains("is-insp-hidden")) {
        chatInspAutoHidden = true;
        setChatInspectorHidden(true);
      }
    } else if (chatInspAutoHidden) {
      chatInspAutoHidden = false;
      setChatInspectorHidden(false);
    }
  }

  function wireChatSidePanes(aside) {
    document.getElementById("chatHistorySearch")?.addEventListener("input", renderHistoryItems);
    document.getElementById("chatHistoryTabs")?.addEventListener("click", (e) => {
      const tab = e.target.closest?.("[data-hist-tab]")?.getAttribute("data-hist-tab");
      if (!tab) return;
      histTab = tab;
      renderHistoryItems();
      const list = document.getElementById("chatHistoryList");
      if (list) list.scrollTop = 0;
    });
    document.getElementById("chatHistoryList")?.addEventListener("submit", (e) => {
      const id = e.target.getAttribute?.("data-thread-rename");
      if (!id) return;
      e.preventDefault();
      const title = String(e.target.elements.title.value || "").trim();
      if (title) renameChatThread(id, title);
    });
    document.getElementById("chatHistoryList")?.addEventListener("keydown", (e) => {
      if (e.key === "Escape" && histMenu) { e.stopPropagation(); setHistMenu(null); }
    });
    // Another tab of the same person saved, renamed or deleted a conversation.
    window.addEventListener("fdai:tab-sync", (e) => {
      if (e.detail?.kind !== "chat") return;
      refreshLiveSidebarState().catch(() => {});
      if (e.detail.change === "turn" && e.detail.sessionId === liveChatActiveId && chatOpen && !isBusy) {
        loadShellLiveSessionTurns(liveChatActiveId);
      }
    });
    document.getElementById("chatHistoryList")?.addEventListener("click", (e) => {
      const at = (sel) => e.target.closest?.(sel);
      const star = at("[data-thread-star]");
      const more = at("[data-thread-more]");
      if (more) {
        const id = more.getAttribute("data-thread-more");
        setHistMenu(histMenu?.id === id ? null : { id, step: "menu" });
      } else if (at("[data-thread-act]")) {
        runChatThreadAct(at("[data-thread-act]").getAttribute("data-thread-act"));
      } else if (star) {
        toggleChatPin(star.getAttribute("data-thread-star") || "");
        renderHistoryItems();
      } else if (at("[data-thread-id]")) {
        openChatThread(at("[data-thread-id]").getAttribute("data-thread-id"));
      } else if (at("[data-chat-list-retry]")) {
        refreshLiveSidebarState().catch(() => {});
      } else if (at("[data-chat-list-clear]")) {
        const search = document.getElementById("chatHistorySearch");
        if (search) { search.value = ""; search.focus(); }
        renderHistoryItems();
      }
    });
    aside.querySelector(".chat-inspector-pane")?.addEventListener("click", (e) => {
      const question = e.target.closest?.("[data-chat-question]");
      if (question) goToChatQuestion(Number(question.getAttribute("data-chat-question")));
      else if (e.target.closest?.("[data-chat-sources-more]")) {
        chatSourcesExpanded = true;
        renderChatConversationPane();
      }
    });
    document.getElementById("chatInspectorToggle")?.addEventListener("click", () => {
      chatInspAutoHidden = false;
      setChatInspectorHidden(!aside.classList.contains("is-insp-hidden"));
    });
    const inner = document.getElementById("chatTranscriptInner");
    if (inner && window.MutationObserver) {
      // Turns only: watching the text would run this for every word of a streaming answer.
      new MutationObserver(() => {
        if (!inner.querySelector(".chat-turn-user")) chatSourcesExpanded = false;
        renderChatConversationPane();
      }).observe(inner, { childList: true });
    }
    let waiting = 0;
    document.getElementById("chatTranscript")?.addEventListener("scroll", () => {
      if (waiting) return;
      waiting = window.setTimeout(() => { waiting = 0; markCurrentChatQuestion(); }, 120);
    }, { passive: true });
    window.addEventListener("fdai:locale-change", () => syncChatSidebarForDataMode({ preserveTranscript: true }));
    if (window.matchMedia) {
      [780, CHAT_TIGHT_WIDTH].forEach((width) => {
        window.matchMedia(`(max-width: ${width}px)`).addEventListener?.("change", () => {
          fitChatPanesToWidth();
          syncChatVisibility();
        });
      });
    }
    fitChatPanesToWidth();
  }
