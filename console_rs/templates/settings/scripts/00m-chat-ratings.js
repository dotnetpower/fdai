// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

/* Settings, AI models: in which kinds of questions the chat answers fell short. Totals only, for an Owner. */
(function () {
  "use strict";

  const P = window.fdaiPeoplePanels;
  const { t, num } = P;
  const MOST = 6;
  const src = { state: "new", data: null };
  const card = () => document.getElementById("slChatRatings");
  const words = (text) => t(text.ko, text.en);
  const times = (n) => t(`${num(n)}건`, num(n));

  // Closes the drawer and goes to a part of this screen.
  function show(id) {
    P.parts().drawer.closeThen(() => {
      const node = document.getElementById(id);
      node?.scrollIntoView({ block: "center" });
      if (node?.matches("select, input, button")) node.focus({ preventScroll: true });
    });
  }

  // What fell short, and where an Owner can improve it: [cause, text, link]
  const CAUSES = [
    ["failed", () => t("답하지 못함", "No answer"), () => ({ label: t("시스템 상태", "System status"), href: "/settings/diagnostics" }), () => t("채팅 모델이 응답하는지 확인하세요.", "Check that the chat model replies.")],
    ["no_record", () => t("찾은 기록이 없음", "No record was found"), () => ({ label: t("관제 범위", "Watched scope"), href: "/settings/scope" }), () => t("이 기록을 읽는 구독과 권한을 확인하세요.", "Check the subscriptions and rights for these records.")],
    ["replaced", () => t("모델의 답이 기록과 달라 기록으로 대신함", "The model did not match the records, so the records were shown"), () => ({ label: t("채팅 답변 모델", "Model for chat replies"), onClick: () => show("slNarratorSelect") }), () => t("다른 채팅 모델을 골라 보세요.", "Try another chat model.")],
    ["slow", () => t("15초 넘게 걸림", "It took more than 15 seconds"), () => ({ label: t("빠른 모델", "Fast models"), onClick: () => show("slT1ProbeGroup") }), () => t("더 빠른 모델이 있는지 확인하세요.", "See if a faster model is available.")],
    ["other", () => t("기록은 있었지만 도움이 되지 않음", "Records were there, but the answer did not help"), () => ({ label: t("저장된 운영 메모", "Saved notes"), href: "/settings/memory" }), () => t("답에 넣을 우리 조직의 기준을 저장된 운영 메모에 적으세요.", "Write the rules of your organization into the operating notes.")],
  ];
  const causesOf = (k) => CAUSES.filter(([id]) => k.causes[id] > 0).sort((a, b) => k.causes[b[0]] - k.causes[a[0]]);

  function open(k, trigger) {
    const causes = causesOf(k);
    P.parts().drawer.open({
      id: `chat-ratings:${k.kind}`,
      title: words(k.name),
      badge: k.fell_short ? { text: t(`부족 ${num(k.fell_short)}건`, `${num(k.fell_short)} fell short`), tone: "sre" } : { text: t("부족한 답 없음", "None fell short"), tone: "live" },
      meta: t(`최근 ${src.data.days}일의 채팅`, `Chat of the last ${src.data.days} days`),
      summary: k.fell_short
        ? t(`질문 ${num(k.questions)}건 가운데 ${num(k.fell_short)}건의 답이 부족했습니다.`, `${num(k.fell_short)} of ${num(k.questions)} answers fell short.`)
        : t(`질문 ${num(k.questions)}건에서 부족하다고 한 답이 없습니다.`, `No answer to these ${num(k.questions)} questions was called insufficient.`),
      targets: null,
      next: causes.length ? { steps: causes.map(([, , , step]) => step()), links: causes.map(([, , link]) => link()) } : null,
      facts: [
        [t("질문", "Questions"), times(k.questions)],
        [t("도움됨", "Helpful"), times(k.helpful)],
        [t("보완 필요", "Needs improvement"), times(k.needs_improvement)],
        ...causes.map(([id, name]) => [name(), times(k.causes[id])]),
      ],
    }, trigger);
  }

  const rowOf = (k) => ({
    badge: k.fell_short ? P.parts().badge(t(`부족 ${num(k.fell_short)}건`, `${num(k.fell_short)} fell short`), "sre") : P.parts().badge(k.helpful ? t("좋음", "Good") : t("평가 없음", "Not rated"), k.helpful ? "live" : "neutral"),
    title: words(k.name),
    sub: causesOf(k).slice(0, 2).map(([, name]) => name()).join(" · "),
    end: t(`질문 ${num(k.questions)}건`, `${num(k.questions)} asked`),
    onOpen: (trigger) => open(k, trigger),
  });

  function draw() {
    const node = card();
    if (!node || !P.parts()) return;
    node.hidden = src.state === "closed" || src.state === "new";
    if (node.hidden) return;
    const total = src.data?.total;
    node.querySelector(".fp-count").textContent = total ? t(`최근 ${src.data.days}일 · 도움됨 ${num(total.helpful)} · 보완 필요 ${num(total.needs_improvement)}`, `Last ${src.data.days} days · ${num(total.helpful)} helpful · ${num(total.needs_improvement)} to improve`) : "";
    const body = document.getElementById("slChatRatingsBody");
    body.replaceChildren(src.state === "failed"
      ? P.parts().state("error", { title: t("평가를 불러오지 못했습니다", "The ratings could not be loaded"), onRetry: load })
      : P.parts().list(src.data.kinds.map(rowOf), { empty: t("최근 질문이 없습니다", "No recent questions"), page: MOST }));
  }

  async function load() {
    const r = await fetch("/api/v1/chat/ratings", { headers: { Accept: "application/json" } }).catch(() => null);
    // Only an Owner may read the totals. Anybody else does not see the card.
    if (r && [401, 403, 404].includes(r.status)) src.state = "closed";
    else {
      const read = r && r.ok ? await r.json().catch(() => null) : null;
      if (read && Array.isArray(read.kinds)) Object.assign(src, { state: "ready", data: read });
      else src.state = "failed";
    }
    draw();
  }

  // The address of an open row opens it again, for a shared link and after a reload.
  function openLinked(id) {
    const k = src.data?.kinds.find((x) => `chat-ratings:${x.kind}` === id);
    if (k) open(k, null);
    return Boolean(k);
  }

  P.loadChatRatings = () => {
    if (src.state !== "new" || !card()) return;
    P.parts().drawer.onLink("settings-models", openLinked);
    load().then(() => P.parts().drawer.syncLink());
  };
  ["fdai:locale-change", "fdai:i18n-ready"].forEach((name) => window.addEventListener(name, draw));
})();
