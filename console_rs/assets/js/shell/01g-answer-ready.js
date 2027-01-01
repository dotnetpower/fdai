// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

  // The server writes a chat answer to its end even when the page is left. This part remembers in the browser
  // which answers are still being written, tells when one is finished, and gives the conversation list its
  // "작성 중" and "새 답변". Nothing of it is stored on the server.
  //   fdaiAnswerReady.started(sessionId, requestId, question)   an answer began on this page
  //   fdaiAnswerReady.finished(sessionId)                       it ended on this page
  //   fdaiAnswerReady.left(sessionId)                           this page no longer shows how it goes on
  //   fdaiAnswerReady.stateOf(sessionId)                        "writing", "new" or ""
  //   fdaiAnswerReady.seen(sessionId)                           the person opened the conversation
  //   fdaiAnswerReady.writing()                                 the conversations with an unfinished answer
  //   fdaiAnswerReady.offer(host)                               the button that asks for browser notifications
  // The window event "fdai:answers" tells that one of these states changed.
  function initAnswerReady() {
    const KEY = "fdai_chat_answers";
    const EVERY_MS = 5000;
    const FORGET_MS = 20 * 60000;
    const KEEP_NEW_MS = 7 * 24 * 3600000;
    const here = new Set();
    let timer = 0;

    const t = (ko, en) => window.FdaiParts.tx(ko, en);
    const read = () => {
      try {
        const all = JSON.parse(localStorage.getItem(KEY) || "{}");
        return all && typeof all === "object" && !Array.isArray(all) ? all : {};
      } catch (_e) { return {}; }
    };
    const changed = () => window.dispatchEvent(new Event("fdai:answers"));
    function write(change) {
      const all = read();
      change(all);
      const now = Date.now();
      for (const [id, one] of Object.entries(all)) {
        if (!one || now - Number(one.at) > (one.state === "new" ? KEEP_NEW_MS : FORGET_MS)) delete all[id];
      }
      try { localStorage.setItem(KEY, JSON.stringify(all)); } catch (_e) { /* Without storage only this page knows. */ }
      changed();
      look();
    }

    const canAsk = () => "Notification" in window && window.isSecureContext && Notification.permission === "default";
    const open = (id) => { window.location.href = `/chat/sessions/${encodeURIComponent(id)}`; };
    const isOpenHere = (id) => window.location.pathname.endsWith(`/chat/sessions/${encodeURIComponent(id)}`)
      || new URLSearchParams(window.location.search).get("chat") === id;

    function tell(id, question) {
      if (document.hidden) {
        if (!("Notification" in window) || Notification.permission !== "granted") return;
        try {
          // The same answer in two tabs is told once.
          const note = new Notification(t("답변이 끝났습니다", "The answer is ready"), { body: question, tag: `fdai-answer-${id}`, icon: "/favicon.ico" });
          note.onclick = () => { note.close(); window.focus(); if (!isOpenHere(id)) open(id); };
        } catch (_e) { /* Some phones allow notifications only for installed apps. */ }
        return;
      }
      if (isOpenHere(id)) return;
      window.fdaiToast(`${t("답변이 끝났습니다", "The answer is ready")}: ${question}`, { href: `/chat/sessions/${encodeURIComponent(id)}`, label: t("열기", "Open") });
    }

    const has = (turns, requestId) => Array.isArray(turns) && turns.some((turn) => turn?.request_id === requestId);
    async function check(id, one) {
      try {
        const res = await fetch(`/api/v1/chat/sessions/${encodeURIComponent(id)}/turns`, { headers: { Accept: "application/json" } });
        if (!res.ok || !has((await res.json())?.turns, one.request)) return;
      } catch (_e) { return; }
      const now = read()[id];
      if (here.has(id) || now?.state !== "writing" || now.request !== one.request) return;
      const isSeen = !document.hidden && isOpenHere(id);
      write((all) => { if (isSeen) delete all[id]; else all[id] = { ...one, state: "new", at: Date.now() }; });
      tell(id, one.question);
    }
    function look() {
      window.clearTimeout(timer);
      const waiting = Object.entries(read()).filter(([id, one]) => one.state === "writing" && !here.has(id));
      if (waiting.length) timer = window.setTimeout(() => Promise.all(waiting.map(([id, one]) => check(id, one))).finally(look), EVERY_MS);
    }

    window.fdaiAnswerReady = {
      started(id, request, question) {
        if (!id || !request) return;
        here.add(id);
        write((all) => { all[id] = { state: "writing", request, question: String(question || "").slice(0, 120), at: Date.now() }; });
      },
      finished(id) {
        here.delete(id);
        const one = read()[id];
        if (!one) return;
        write((all) => { if (document.hidden) all[id] = { ...one, state: "new", at: Date.now() }; else delete all[id]; });
        if (document.hidden) tell(id, one.question);
      },
      left(id) {
        if (here.delete(id)) look();
      },
      stateOf: (id) => read()[id]?.state || "",
      writing: () => Object.entries(read()).filter(([, one]) => one.state === "writing").map(([id, one]) => ({ id, question: one.question, at: one.at })),
      seen(id) {
        if (read()[id]?.state === "new") write((all) => { delete all[id]; });
      },
      offer(host) {
        if (!canAsk()) return null;
        const button = document.createElement("button");
        button.type = "button";
        button.className = "cs-btn cs-btn-sm fdai-answer-offer";
        button.setAttribute("data-action-surface", "none");
        button.setAttribute("data-i18n-skip", "");
        button.textContent = t("끝나면 알림 받기", "Notify me when it is ready");
        button.addEventListener("click", async () => {
          const answer = await Notification.requestPermission();
          button.remove();
          window.fdaiToast(answer === "granted"
            ? t("다른 화면에 있으면 브라우저 알림으로 알려 드립니다.", "You get a browser notification when you are on another page.")
            : t("브라우저가 알림을 막았습니다. 주소창의 사이트 설정에서 바꿀 수 있습니다.", "The browser blocks notifications. You can change this in the site settings next to the address."));
        });
        host.appendChild(button);
        return button;
      },
    };
    // A conversation that was being read in a hidden tab counts as seen when the person comes back to it.
    document.addEventListener("visibilitychange", () => {
      if (!document.hidden) Object.keys(read()).filter(isOpenHere).forEach(window.fdaiAnswerReady.seen);
    });
    window.addEventListener("storage", (event) => { if (event.key === KEY) { changed(); look(); } });
    look();
  }
