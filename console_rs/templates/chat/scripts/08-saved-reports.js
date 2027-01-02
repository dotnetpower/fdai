// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

  /* Saved reports: answers that a person kept. One click asks the same question again and reads the same
     records, and the answer of before stays below the new one. */
  (() => {
    const API = "/api/v1/chat/reports";
    const VIEW = "/chat?view=reports";
    const page = document.getElementById("cdReports");
    const opener = document.getElementById("cdReportsBtn");
    if (!page || !opener) return;
    const stage = page.parentElement;
    const list = document.getElementById("cdReportsList");
    const note = document.getElementById("cdReportsNote");
    const cards = new Map();
    let canSave = true;

    const parts = () => window.FdaiParts;
    const t = (ko, en) => parts().tx(ko, en);
    const el = (tag, cls, ...kids) => {
      const node = document.createElement(tag);
      if (cls) node.className = cls;
      node.append(...kids.filter((kid) => kid !== null && kid !== undefined && kid !== ""));
      return node;
    };
    const ERRORS = {
      report_not_found: ["이미 지워진 보고서입니다.", "This report was already deleted."],
      no_model: ["AI 모델이 답하지 않아 새로 고치지 못했습니다. 전 내용은 그대로 있습니다.", "The AI model did not answer, so the report was not refreshed. It stays as it was."],
      asks_for_a_change: ["이 질문은 이제 변경 작업을 부탁하는 답이 되어 새로 고치지 않았습니다.", "The question now leads to a change, so the report was not refreshed."],
      time_limit: ["조회가 너무 오래 걸려 멈췄습니다. 전 내용은 그대로 있습니다.", "The reads took too long and were stopped. The report stays as it was."],
      db_writes_disabled: ["이 콘솔은 저장이 꺼져 있습니다.", "Saving is switched off in this Console."],
    };
    const errorText = (status, code) => (ERRORS[code] ? t(...ERRORS[code])
      : status === 401 ? t("로그인이 끝났습니다. 다시 로그인해 주세요.", "Your sign-in has ended. Please sign in again.")
        : status === 403 ? t("이 작업을 할 권한이 없습니다.", "You do not have permission for this.")
          : t("하지 못했습니다. 잠시 후 다시 시도해 주세요.", "It did not work. Please try again in a moment."));
    async function send(method, path) {
      const res = await fetch(`${API}/${path}`, { method, headers: { accept: "application/json" } }).catch(() => null);
      const data = (res && await res.json().catch(() => null)) || {};
      if (!res || !res.ok) throw new Error(errorText(res ? res.status : 0, data.error));
      return data;
    }
    const prose = (text) => {
      const node = el("div", "agent-prose chat-md ed-prose");
      node.setAttribute("data-i18n-skip", "");
      window.fdaiChatEngine.renderMarkdownToNode(node, text || "", { streaming: false });
      return node;
    };

    function makeCard(first) {
      let item = first;
      const id = item.report_id;
      const title = el("h2", "sr-title");
      title.setAttribute("data-i18n-skip", "");
      const when = el("span", "sr-when");
      const body = el("div", "sr-body");
      const error = el("p", "rc-error");
      error.setAttribute("role", "alert");
      const refresh = parts().button({ label: t("새로 고치기", "Refresh"), kind: "main", onClick: renew });
      const file = (format, label) => parts().button({ label, onClick: () => window.fdaiChatEngine.saveAnswerFile(`${API}/${id}/file?format=${format}`, `${title.textContent.replace(/[\\/:*?"<>|]+/g, " ").slice(0, 60) || "FDAI"}.${format}`) });
      const remove = parts().button({ label: t("지우기", "Delete"), kind: "quiet", onClick: () => { sure.hidden = false; sure.querySelector("button").focus(); } });
      const sure = el("span", "rc-sure", t("이 보고서를 지울까요?", "Delete this report?"),
        parts().button({ label: t("지우기", "Delete"), kind: "danger", onClick: removeIt }),
        parts().button({ label: t("취소", "Cancel"), kind: "quiet", onClick: () => { sure.hidden = true; } }));
      sure.hidden = true;
      const fold = el("details", "sr-fold", el("summary", "", t("내용 보기", "Show the report")), body);
      const card = el("article", "fp-card rc-card",
        el("div", "rc-head", el("div", "sr-head", title, when), el("div", "rc-actions", refresh, file("docx", "Word"), file("pptx", "PowerPoint"), remove)), sure, error, fold);

      function draw() {
        title.textContent = String(item.title || item.question || "").split("\n")[0];
        const at = item.answered_at || item.recorded_at;
        when.textContent = t(`${window.fdaiTime.short(at)} 기준`, `As of ${window.fdaiTime.short(at)}`);
        when.title = window.fdaiTime.exact(at);
        refresh.hidden = !item.can_refresh;
        refresh.disabled = remove.disabled = !canSave;
        const same = item.before && item.before.content === item.content;
        body.replaceChildren(prose(item.content), ...[window.fdaiAgUiRenderer?.renderDock(item.charts || [], {})].filter(Boolean),
          ...(item.before ? [same
            ? el("p", "sr-when", t(`${window.fdaiTime.short(item.before.answered_at)}과 내용이 같습니다.`, `The same as on ${window.fdaiTime.short(item.before.answered_at)}.`))
            : el("details", "sr-before", el("summary", "", t(`바로 전 내용 (${window.fdaiTime.short(item.before.answered_at)})`, `The one before (${window.fdaiTime.short(item.before.answered_at)})`)), prose(item.before.content))] : []));
      }
      async function renew() {
        error.textContent = "";
        refresh.disabled = true;
        refresh.textContent = t("조회하는 중", "Reading");
        card.setAttribute("aria-busy", "true");
        try {
          item = (await send("POST", `${id}/refresh`)).report;
          draw();
          fold.open = true;
          window.fdaiToast(t("보고서를 지금 상태로 고쳤습니다.", "The report shows the current state."));
        } catch (err) { error.textContent = err.message; }
        card.removeAttribute("aria-busy");
        refresh.textContent = t("새로 고치기", "Refresh");
        refresh.disabled = !canSave;
      }
      async function removeIt() {
        try {
          await send("DELETE", id);
          cards.delete(id);
          card.remove();
          drawState();
          window.fdaiToast(t("보고서를 지웠습니다.", "The report was deleted."));
        } catch (err) { error.textContent = err.message; }
      }
      draw();
      return { node: card, open: () => { fold.open = true; }, update: (next) => { if (card.hasAttribute("aria-busy") || next.answered_at === item.answered_at) return; item = next; draw(); } };
    }

    function drawState() {
      note.textContent = canSave ? "" : t(...ERRORS.db_writes_disabled);
      note.hidden = !note.textContent;
      opener.querySelector("small").textContent = cards.size ? String(cards.size) : "";
      list.querySelector(".fp-state")?.remove();
      if (!cards.size) list.append(parts().state("empty", { title: t("저장한 보고서가 없습니다", "No saved report yet"), text: t("답변 아래 \"더 보기\"에서 \"보고서로 저장\"을 누르면 여기에 모입니다.", "Choose \"Save as report\" under \"More\" below an answer.") }));
    }

    async function read() {
      const clear = () => list.querySelectorAll(".fp-state, .fp-loading").forEach((node) => node.remove());
      try {
        const got = await parts().fetchJson(API);
        canSave = got.can_save === true;
        clear();
        const known = new Set(got.reports.map((item) => item.report_id));
        [...cards.entries()].forEach(([id, card]) => {
          if (known.has(id)) return;
          card.node.remove();
          cards.delete(id);
        });
        got.reports.forEach((item) => {
          if (!cards.has(item.report_id)) cards.set(item.report_id, makeCard(item));
          else cards.get(item.report_id).update(item);
          list.append(cards.get(item.report_id).node);
        });
        if (cards.size === 1) cards.values().next().value.open();
        drawState();
      } catch (err) {
        clear();
        list.prepend(parts().failure(err, read));
      }
    }

    function openView(push) {
      if (!page.hidden) return;
      // Only one view stands over the conversation.
      window.dispatchEvent(new CustomEvent("fdai:chat-view", { detail: "reports" }));
      page.hidden = false;
      stage.classList.add("is-checks");
      opener.setAttribute("aria-current", "page");
      document.getElementById("cdWorkspace").classList.remove("left-open-mobile");
      document.getElementById("cdMobileScrim").hidden = true;
      if (push) window.history.pushState({ reports: true }, "", VIEW);
      if (!cards.size) list.replaceChildren(parts().loading(3));
      read();
      document.getElementById("cdReportsTitle").focus({ preventScroll: true });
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
      if (new URLSearchParams(window.location.search).get("view") === "reports") window.history.replaceState(null, "", "/chat");
    }

    window.addEventListener("fdai:chat-view", (ev) => { if (ev.detail !== "reports") hideView(); });
    document.addEventListener("DOMContentLoaded", () => {
      const say = (node, ko, en) => { node.textContent = t(ko, en); };
      say(opener.querySelector("span"), "저장한 보고서", "Saved reports");
      say(document.getElementById("cdReportsTitle"), "저장한 보고서", "Saved reports");
      say(document.getElementById("cdReportsBack"), "대화로 돌아가기", "Back to the chat");
      say(page.querySelector(".rc-lead"), "저장한 답변을 새로 고치면 같은 질문으로 같은 기록을 다시 조회합니다. 바로 전 내용도 함께 남습니다.", "Refreshing a saved answer asks the same question and reads the same records again. The answer of before stays next to it.");
      opener.addEventListener("click", () => openView(true));
      document.getElementById("cdReportsBack").addEventListener("click", closeView);
      document.getElementById("cdSessionList").addEventListener("click", closeView);
      document.getElementById("cdNewChatBtn").addEventListener("click", closeView);
      const isAsked = () => new URLSearchParams(window.location.search).get("view") === "reports";
      window.addEventListener("popstate", () => { if (isAsked()) openView(false); else closeView(); });
      if (isAsked()) openView(false);
    });
  })();
