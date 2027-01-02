// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

  // The card under an answer that wanted to use an outside tool for which an Owner asked to be careful. The
  // person sees what would be sent, and one click asks the question again with exactly these calls.

  let agreedCalls = null;
  function takeAgreedCalls(question) {
    const agreed = agreedCalls;
    agreedCalls = null;
    return agreed && agreed.question === question && Date.now() - agreed.at < 60000 ? agreed.calls : null;
  }

  function buildOutsideConsentCard(insight, opts) {
    const o = opts || {};
    const asks = Array.isArray(insight?.outside_asks) ? insight.outside_asks : [];
    if (!asks.length || typeof o.onQuickAsk !== "function" || !o.question) return null;
    const allow = el("button", { type: "button", className: "ed-link-btn is-primary" }, tUi("이번 한 번 보내기", "Send it this once"));
    allow.addEventListener("click", () => {
      allow.disabled = true;
      agreedCalls = { question: o.question, at: Date.now(), calls: asks.map(({ tool, arguments: sent, title }) => ({ tool, arguments: sent, title })) };
      o.onQuickAsk(o.question);
    });
    return el("section", { className: "ed-proposal ed-rights", "data-outside-consent": "", "aria-label": tUi("외부 도구 사용 확인", "Use of an outside tool") }, [
      el("div", { className: "ed-proposal-head" }, [el("span", { className: "ed-proposal-title" }, tUi("외부 도구에 물어볼까요?", "Ask an outside tool?"))]),
      el("p", { className: "ed-proposal-note" }, tUi("아래 내용만 그 서비스로 보내고, 읽기만 합니다. 보낸 내용은 기록에 남습니다.", "Only what stands below goes to that service, and it only reads. What was sent is kept in the records.")),
      el("ul", { className: "ed-right-list" }, asks.map((ask) => el("li", { className: "ed-right" }, [
        el("div", { className: "ed-right-words", "data-i18n-skip": "" }, [
          el("strong", {}, ask.title || String(ask.tool || "").replace(/^\d+:/, "")),
          el("span", {}, [ask.server, ask.sent].filter(Boolean).join(" · ")),
        ]),
      ]))),
      el("div", { className: "ed-proposal-foot" }, [el("div", { className: "ed-proposal-actions" }, [allow])]),
    ]);
  }

