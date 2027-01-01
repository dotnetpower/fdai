// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

  /* The own conversations of the last days: how each one ended, and what it used of the AI models. It only
     reads. A conversation opens from its row. */
  (() => {
    const API = "/api/v1/chat/usage";
    const VIEW = "/chat?view=usage";
    const page = document.getElementById("cdUsage");
    const opener = document.getElementById("cdUsageBtn");
    if (!page || !opener) return;
    const stage = page.parentElement;
    const content = document.getElementById("cdUsageContent");
    const save = document.getElementById("cdUsageCsv");
    let found = null;
    let pick = "low";

    const parts = () => window.FdaiParts;
    const t = (ko, en) => parts().tx(ko, en);
    const ORIGINS = {
      person: () => t("내 대화", "My conversations"),
      check: () => t("정기 점검", "Regular checks"),
      investigation: () => t("백그라운드 조사", "Background investigations"),
    };
    const REASONS = {
      voted_up: () => t("도움이 됐다고 평가함", "Rated as helpful"),
      checked: () => t("답이 기록과 맞음", "The answer fits the records"),
      not_checked: () => t("답을 기록과 대조하지 못함", "The answer was not compared with records"),
      records_only: () => t("답 대신 기록만 보여 줌", "Only the records were shown"),
      no_record: () => t("찾은 기록이 없음", "No record was found"),
      asked_again: () => t("같은 질문을 다시 함", "The same question was asked again"),
      voted_down: () => t("도움이 안 됐다고 평가함", "Rated as not helpful"),
      not_answered: () => t("답하지 못한 질문이 있음", "A question was not answered"),
    };
    const reason = (item) => (REASONS[item.reason] ? REASONS[item.reason]() : "");
    const number = (value) => Number(value || 0).toLocaleString();
    const tokens = (used) => used.input_tokens + used.output_tokens;
    /** An estimate from the list prices. Nothing is shown as zero when its price is not known. */
    function money(used) {
      if (!used.calls) return t("AI 사용 없음", "No AI used");
      if (typeof used.cost_usd !== "number") return t("가격 미확인", "Price unknown");
      const cost = used.cost_usd >= 0.01 ? `$${used.cost_usd.toLocaleString("en-US", { minimumFractionDigits: 2, maximumFractionDigits: 2 })}` : t("$0.01 미만", "Under $0.01");
      return used.unpriced_calls ? t(`${cost} 이상`, `${cost} or more`) : cost;
    }
    const nameOf = (item) => item.title || item.first_question || t("제목 없음", "Untitled");

    const KINDS = [
      ["low", () => t("낮은 점수", "Low scores"), (item) => item.score <= found.low],
      ["all", () => t("전체", "All"), () => true],
      ["person", ORIGINS.person, (item) => item.origin === "person"],
      ["check", ORIGINS.check, (item) => item.origin === "check"],
      ["investigation", ORIGINS.investigation, (item) => item.origin === "investigation"],
    ];
    const shownItems = () => found.items.filter(KINDS.find(([key]) => key === pick)[2]);

    function drawList() {
      const old = content.querySelector(".us-list");
      const isLow = pick === "low";
      const rows = shownItems().map((item) => ({
        badge: parts().badge(t(`${item.score}점`, `${item.score} of 5`), item.score <= 2 ? "high" : item.score <= found.low ? "warn" : "ok"),
        title: nameOf(item),
        sub: [reason(item), t(`질문 ${number(item.questions)}개`, `${number(item.questions)} ${item.questions === 1 ? "question" : "questions"}`), window.fdaiTime.short(item.last_at), item.title ? "" : t("지운 대화", "Deleted conversation")].filter(Boolean).join(" · "),
        end: t(`토큰 ${number(tokens(item.used))} · ${money(item.used)}`, `${number(tokens(item.used))} tokens · ${money(item.used)}`),
        href: item.title ? `/chat/sessions/${encodeURIComponent(item.session_id)}` : "",
      }));
      const list = parts().list(rows, { empty: isLow ? t("점수가 낮은 대화가 없습니다", "No conversation has a low score") : t("대화가 없습니다", "No conversation") });
      list.classList.add("us-list");
      old.replaceWith(list);
      save.disabled = !rows.length;
    }

    function draw() {
      const figures = ["person", "check", "investigation"].map((origin) => {
        const total = found.totals.find((one) => one.origin === origin);
        if (!total) return { label: ORIGINS[origin](), value: 0, unit: t("개 대화", "conversations"), note: "" };
        return {
          label: ORIGINS[origin](), value: money(total.used),
          note: t(`토큰 ${number(tokens(total.used))} · 질문 ${number(total.questions)}개`, `${number(tokens(total.used))} tokens · ${number(total.questions)} questions`),
        };
      });
      const waiting = document.createElement("div");
      waiting.className = "us-list";
      content.replaceChildren(
        parts().figures(figures),
        parts().chips({
          label: t("대화 고르기", "Choose conversations"), active: pick,
          items: KINDS.map(([key, label, fits]) => ({ key, label: label(), count: found.items.filter(fits).length })),
          onChange: (key) => { pick = key; drawList(); },
        }),
        waiting,
      );
      drawList();
    }

    async function read() {
      if (!found) content.replaceChildren(parts().loading(4));
      try {
        found = await parts().fetchJson(API);
        draw();
      } catch (err) {
        save.disabled = true;
        content.replaceChildren(parts().failure(err, read));
      }
    }

    function exportRows() {
      const head = [t("시작한 곳", "Started by"), t("대화", "Conversation"), t("마지막 질문", "Last question"), t("마지막 질문 시각", "Time of the last question"), t("질문 수", "Questions"), t("점수", "Score"), t("이유", "Reason"),
        t("AI 호출", "AI calls"), t("입력 토큰", "Input tokens"), t("출력 토큰", "Output tokens"), t("추정 비용(USD)", "Estimated cost (USD)"), t("가격 미확인 호출", "Calls without a price")];
      const rows = shownItems().map((item) => [ORIGINS[item.origin](), nameOf(item), item.last_question, window.fdaiTime.exact(item.last_at), item.questions, item.score, reason(item),
        item.used.calls, item.used.input_tokens, item.used.output_tokens, typeof item.used.cost_usd === "number" ? item.used.cost_usd.toFixed(6) : "", item.used.unpriced_calls]);
      window.fdaiExportTableCsv([head, ...rows], "fdai-chat-usage.csv");
    }

    function openView(push) {
      if (!page.hidden) return;
      // Only one view stands over the conversation.
      window.dispatchEvent(new CustomEvent("fdai:chat-view", { detail: "usage" }));
      page.hidden = false;
      stage.classList.add("is-checks");
      opener.setAttribute("aria-current", "page");
      document.getElementById("cdWorkspace").classList.remove("left-open-mobile");
      document.getElementById("cdMobileScrim").hidden = true;
      if (push) window.history.pushState({ usage: true }, "", VIEW);
      read();
      document.getElementById("cdUsageTitle").focus({ preventScroll: true });
    }
    function hideView() {
      if (page.hidden) return;
      page.hidden = true;
      stage.classList.remove("is-checks");
      opener.removeAttribute("aria-current");
    }
    const isAsked = () => new URLSearchParams(window.location.search).get("view") === "usage";
    function closeView() {
      if (page.hidden) return;
      hideView();
      if (isAsked()) window.history.replaceState(null, "", "/chat");
    }

    window.addEventListener("fdai:chat-view", (ev) => { if (ev.detail !== "usage") hideView(); });
    document.addEventListener("DOMContentLoaded", () => {
      const say = (node, ko, en) => { node.textContent = t(ko, en); };
      say(opener.querySelector("span"), "사용량과 점수", "Usage and scores");
      say(document.getElementById("cdUsageTitle"), "사용량과 점수", "Usage and scores");
      say(document.getElementById("cdUsageBack"), "대화로 돌아가기", "Back to the chat");
      say(save, "내보내기", "Export");
      say(page.querySelector(".rc-lead"), "최근 30일에 내가 시작한 대화입니다. 점수는 평가와 답변 기록으로 정하고, 비용은 공개 가격으로 추정합니다.", "Your conversations of the last 30 days. Scores follow from ratings and answer records. Costs are estimates from list prices.");
      opener.addEventListener("click", () => openView(true));
      save.addEventListener("click", exportRows);
      document.getElementById("cdUsageBack").addEventListener("click", closeView);
      document.getElementById("cdSessionList").addEventListener("click", closeView);
      document.getElementById("cdNewChatBtn").addEventListener("click", closeView);
      window.addEventListener("popstate", () => { if (isAsked()) openView(false); else closeView(); });
      if (isAsked()) openView(false);
    });
  })();
