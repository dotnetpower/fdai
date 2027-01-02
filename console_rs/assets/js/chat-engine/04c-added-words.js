// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

  /* Words that a person adds while the answer is being looked up. The look takes them up before its next
     step. What comes too late for it, or needs a check of its own, becomes the next question. */
  let runningAnswer = null;

  function newRunId() {
    return window.crypto?.randomUUID ? window.crypto.randomUUID() : `run-${Date.now()}-${Math.random().toString(36).slice(2, 14)}`;
  }

  function createAddedWords(runId, beforeEl) {
    const notes = [];
    let open = true;
    const later = () => tUi("답변이 끝나면 이어서 묻습니다", "Asked after this answer");
    const say = (note, words) => { note.state.textContent = words; };

    async function send() {
      const waiting = notes.filter((note) => !note.taken);
      try {
        const resp = await fetch("/api/v1/chat/steer", {
          method: "POST",
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify({ run_id: runId, notes: waiting.map(({ id, text }) => ({ id, text })) }),
        });
        const data = await resp.json().catch(() => ({}));
        const kept = resp.ok && Array.isArray(data.waiting) ? data.waiting : [];
        waiting.filter((note) => !note.taken && !kept.includes(note.id)).forEach((note) => say(note, later()));
      } catch (_e) {
        waiting.filter((note) => !note.taken).forEach((note) => say(note, later()));
      }
    }

    return {
      runId,
      add(text) {
        if (!open) return false;
        const state = el("span", { className: "ed-time", "data-added-state": "" }, tUi("조사에 전달하는 중", "Passing it on"));
        const node = el("div", { className: "chat-turn-user ed-user", "data-added-words": "", role: "status" }, [
          el("div", { className: "chat-turn-meta ed-user-meta" }, [el("span", null, tUi("조사 중에 덧붙임", "Added while looking")), state]),
          el("div", { className: "chat-bubble-user", "data-i18n-skip": "" }, text),
        ]);
        beforeEl.before(node);
        notes.push({ id: newRunId(), text, node, state, taken: false });
        void send();
        return true;
      },
      taken(ids) {
        notes.filter((note) => ids.includes(note.id)).forEach((note) => {
          note.taken = true;
          say(note, tUi("조사에 반영함", "Taken into the look"));
        });
      },
      /* The text of the answer has started, so nothing is looked up any more. */
      closed() {
        open = false;
        notes.filter((note) => !note.taken).forEach((note) => say(note, later()));
      },
      /* The words for the next question. They leave this place, because they are shown with it. */
      left() {
        open = false;
        const unread = notes.filter((note) => !note.taken);
        unread.forEach((note) => note.node.remove());
        return unread.map((note) => note.text).join("\n");
      },
    };
  }

  /* `false` when no answer is being looked up, so that the page keeps the words as a question. */
  function addToRunningAnswer(text) {
    return Boolean(runningAnswer && runningAnswer.add(String(text || "").trim()));
  }

