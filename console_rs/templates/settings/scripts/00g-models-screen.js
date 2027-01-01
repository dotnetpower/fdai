// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

/* FDAI Console v1 - Settings: what the AI model screen shows and what its detail drawer says. */
(function () {
  "use strict";

  const P = window.fdaiPeoplePanels;
  const { t, el, num, data, waiting, failed } = P;
  const byId = (id) => document.getElementById(id);

  // Where a model is used: [name, what it does there]
  const USES = {
    "t1.embedding": [["비슷한 사례 찾기", "Finding similar cases"], ["문서와 과거 사례를 뜻이 비슷한 순서로 찾을 때 씁니다.", "Finds documents and past cases with a similar meaning."]],
    "t1.judge": [["분류와 판정", "Sorting and first judgment"], ["들어온 이벤트의 종류를 나누고 처음 판정을 내릴 때 씁니다.", "Sorts incoming events and makes the first judgment."]],
    "t1.narrator": [["채팅 답변", "Chat replies"], ["질문에 답하고 대화를 요약할 때 씁니다.", "Answers questions and sums up a conversation."]],
    "t1.vision": [["이미지와 구성도 읽기", "Reading images and diagrams"], ["첨부한 이미지와 구성도를 읽을 때 씁니다.", "Reads attached images and diagrams."]],
    "t1.web_search": [["웹 검색", "Web search"], ["공개 문서를 찾아 답할 때 씁니다.", "Searches public documents for an answer."]],
    "t2.reasoner.primary": [["심층 분석", "Deep analysis"], ["규칙으로 정할 수 없는 장애의 원인을 분석할 때 씁니다.", "Analyzes the cause of an incident that rules cannot decide."]],
    "t2.reasoner.secondary": [["심층 분석 검증", "Checking the analysis"], ["다른 공급사 모델의 분석 결과를 다시 확인할 때 씁니다.", "Checks the analysis of another provider's model."]],
    "t2.reasoner.verifier": [["심층 분석 검증", "Checking the analysis"], ["다른 공급사 모델의 분석 결과를 다시 확인할 때 씁니다.", "Checks the analysis of another provider's model."]],
  };
  const useName = (cap) => (USES[cap] ? t(...USES[cap][0]) : String(cap || "-"));
  /** The model that serves chat and deep analysis, because no other analysis model is connected. */
  const sharedModel = () => data("models")?.t2_model_policy?.shared_model || "";
  const usedFor = (cap) => {
    const name = String(cap.name || cap.family || "model");
    return sharedModel() && cap.deployment_name === sharedModel() && name === "t1.narrator" ? `${useName(name)}, ${useName("t2.reasoner.primary")}` : useName(name);
  };
  function sharedModelText() {
    return sharedModel() ? t(`채팅 모델(${sharedModel()})로 심층 분석도 합니다. 결과를 검증할 다른 공급사 모델은 아직 없습니다.`, `The chat model (${sharedModel()}) also does the deep analysis. There is no model of another provider to check it yet.`) : "";
  }
  const useText = (cap) => (USES[cap] ? t(...USES[cap][1]) : t("이 역할에 연결된 AI 모델입니다.", "The AI model bound to this role."));
  const kind = (tier) => (tier === "T1" ? t("빠른 모델", "Fast model") : tier === "T2" ? t("심층 모델", "Deep model") : t("종류 미지정", "No kind set"));
  // The button of the screen itself does it, so the drawer needs no way of its own.
  const measure = () => {
    const btn = byId("slT1ProbeRunNowBtn");
    return btn && !btn.disabled ? { label: t("지금 속도 재기", "Measure speed now"), onClick: () => btn.click() } : speed();
  };
  const speed = () => ({ label: t("빠른 모델 속도", "Speed of the fast models"), href: "/settings/models#slT1ProbeGroup" });
  const health = () => ({ label: t("시스템 상태", "System status"), href: "/settings/diagnostics" });
  const usageLink = (id) => ({ label: t("AI 비용과 사용량", "AI cost and usage"), href: window.fdaiV1Selection?.buildItemUrl ? window.fdaiV1Selection.buildItemUrl("llm-cost", id || null) : "/cost/llm" });

  // A price of zero with tokens spent means that nobody recorded the price.
  function cost(u) {
    const usd = Number(u?.total_cost_usd);
    if (!u || !Number.isFinite(usd)) return "";
    if (usd === 0) return Number(u.calls) > 0 ? "" : "$0";
    return usd < 0.01 ? t("$0.01 미만", "under $0.01") : `$${usd.toFixed(2)}`;
  }
  const NO_PRICE = () => t("이 모델의 가격이 등록되지 않음", "no price is registered for this model");

  function modelState(cap) {
    if (cap.status === "resolved") return { text: t("사용 중", "In use"), tone: "live" };
    if (cap.status === "registered") return { text: t("등록됨", "Registered"), tone: "live" };
    return { text: t("확인 안 됨", "Not confirmed"), tone: "neutral" };
  }

  // One rule for the table, the figures and the drawer.
  function t1State(c) {
    const max = Number(data("t1")?.config?.max_total_p50_ms || 2500);
    if (Number(c.circuit_open_remaining_secs || 0) > 0) return { text: t("잠시 제외", "Paused"), tone: "sre" };
    if (c.status === "unhealthy") return { text: t("오류", "Error"), tone: "sec" };
    if (!window.fdaiSettingsFacts.isMeasuredT1(c)) return { text: c.last_checked_epoch_secs ? t("최근 측정 없음", "No recent result") : t("측정 안 함", "Not measured"), tone: "neutral" };
    if (Number(c.total_p50_ms) > max) return { text: t("느림", "Slow"), tone: "sre" };
    if (c.status === "stale") return { text: t("오래된 측정", "Old result"), tone: "neutral" };
    return { text: t("정상", "Healthy"), tone: "live" };
  }

  /* ---------- Screen ---------- */

  function pairState(d) {
    const policy = d.t2_model_policy || {};
    const a = policy.active_primary, b = policy.active_secondary;
    if (policy.quorum_ready) return { ok: true, value: t("준비됨", "Ready"), note: a && b ? `${a.family} · ${b.family}` : "" };
    return { ok: false, value: t("안 됨", "Not ready"), note: !a && !policy.shared_model ? t("분석 모델이 없습니다", "There is no analysis model") : !b ? t("검증할 모델이 없습니다", "There is no checking model") : t("두 모델의 공급사가 같습니다", "Both models are from one provider") };
  }

  function drawFigures() {
    const d = data("models"), p = data("t1");
    const pool = p ? p.routing?.candidates || [] : [];
    const states = pool.map((c) => t1State(c));
    const healthy = states.filter((s) => s.tone === "live").length;
    const bad = states.filter((s) => s.tone === "sec" || s.tone === "sre").length;
    const unmeasured = states.length - healthy - bad;
    const active = p ? window.fdaiSettingsFacts.activeT1Model(p) : null;
    const ms = active?.candidate?.total_p50_ms;
    const open = (id) => (trigger) => openItem(id, trigger);
    const pair = d ? pairState(d) : null;
    const noPrice = d ? (d.llm_usage || []).some((u) => Number(u.calls) > 0 && Number(u.total_cost_usd) === 0) : false;
    const total = d ? cost({ total_cost_usd: d.total_cost_usd, calls: d.total_invocations }) : "";
    P.figures("slModelsFigures", [
      { label: t("답변 속도", "Reply speed"), loading: waiting("t1"), value: ms == null ? "" : (ms / 1000).toFixed(1), unit: t("초", "s"), alert: Boolean(active?.candidate && ["sec", "sre"].includes(t1State(active.candidate).tone)), note: active?.deployment || "", onOpen: active?.candidate ? open(`model:t1-probe:${active.deployment}`) : undefined },
      { label: t("정상인 빠른 모델", "Healthy fast models"), loading: waiting("t1"), value: healthy || bad ? `${healthy} / ${pool.length}` : "", alert: bad > 0, note: !pool.length ? "" : bad ? t(`확인 필요 ${bad}개`, `${bad} to check`) : unmeasured ? t(`${unmeasured}개는 최근 측정 기록이 없음`, `${unmeasured} without a recent result`) : t("모두 정상", "All healthy") },
      { label: t("심층 분석 검증", "Check of deep analysis"), loading: waiting("models"), value: pair ? pair.value : "", alert: Boolean(pair && !pair.ok), note: pair ? pair.note : "", onOpen: pair ? open("model-policy:t2-pair") : undefined },
      { label: t("AI 호출 (전체 기간)", "AI calls (all time)"), loading: waiting("models"), value: d && d.total_invocations != null ? Number(d.total_invocations) : "", unit: t("회", ""), note: !total ? "" : noPrice ? t(`비용 ${total} (가격 미등록 모델 제외)`, `Cost ${total} (models without a price left out)`) : t(`비용 ${total}`, `Cost ${total}`) },
    ]);
  }

  function button(text, attrs) {
    const btn = el("button", "cs-btn cs-btn-sm", text);
    btn.type = "button";
    Object.entries(attrs).forEach(([k, v]) => btn.setAttribute(k, v));
    return btn;
  }

  function drawCatalog() {
    const body = byId("slModelsCatalogBody");
    const title = byId("slModelsCatalogTitle");
    if (!body) return;
    const d = data("models");
    const whole = (node) => {
      const td = el("td", "", node);
      td.colSpan = 7;
      body.replaceChildren(el("tr", "", td));
    };
    title.textContent = d ? P.count((d.capabilities || []).length) : "";
    if (failed("models")) return whole(P.parts().failure(failed("models").error, failed("models").retry));
    if (!d) return whole(P.parts().loading(3));
    const caps = d.capabilities || [];
    if (!caps.length) return whole(P.parts().state("empty", { title: t("연결된 모델이 없습니다", "No model is connected"), text: t("아래에서 새 모델을 만들거나 이미 만든 모델을 등록하세요.", "Create a new model below, or register one you already have.") }));
    const usage = new Map((d.llm_usage || []).map((u) => [u.capability_id, u]));
    body.replaceChildren(...caps.map((cap) => {
      const key = String(cap.name || cap.family || "model");
      const family = String(cap.family || key);
      const u = usage.get(cap.name);
      const state = modelState(cap);
      const tr = el("tr", "sl-selectable");
      // Several models can have one role, so a registered model has its own ID.
      tr.setAttribute("data-sl-item-id", `model:${cap.deployment_id || key}`);
      tr.setAttribute("data-sl-item-aliases", [cap.name, cap.family].filter(Boolean).join("\n"));
      tr.tabIndex = 0;
      const tools = el("div", "toolbar-inline");
      const spec = `${String(cap.publisher || "openai").toLowerCase()}:${family}`;
      const write = { "data-action-risk": "write" };
      // Only a model that writes text can answer in the chat.
      if (cap.tier === "T1" && key !== "t1.embedding") tools.append(button(t("채팅 답변에 사용", "Use for chat"), { "data-model-bind-t1": String(cap.deployment_name || family), ...write }));
      if (cap.tier === "T2") tools.append(button(t("분석에 사용", "Use for analysis"), { "data-model-bind-t2p": spec, ...write }), button(t("검증에 사용", "Use for checking"), { "data-model-bind-t2s": spec, ...write }));
      if (cap.user_registered && cap.deployment_id) tools.append(button(t("목록에서 빼기", "Remove"), { "data-model-del": String(cap.deployment_id), "data-action-surface": "modal", ...write }));
      const calls = u ? t(`${num(u.calls)}회`, `${num(u.calls)} calls`) : t("호출 없음", "No calls");
      tr.append(
        el("td", "cell-strong", family),
        el("td", "cell-muted", [cap.publisher, kind(cap.tier)].filter(Boolean).join(" · ")),
        el("td", "cell-num", [cap.sku, cap.capacity_tpm ? num(cap.capacity_tpm) : ""].filter(Boolean).join(" · ") || "-"),
        el("td", "cell-num", [calls, cost(u)].filter(Boolean).join(" · ")),
        el("td", "", usedFor(cap)),
        el("td", "", P.parts().badge(state.text, state.tone)),
        el("td", "", tools.childElementCount ? tools : "-"),
      );
      return tr;
    }));
    return undefined;
  }

  // The server says each reason in both languages.
  const said = (item) => (item ? t(item.message_ko || item.message || "", item.message_en || item.message || item.message_ko || "") : "");

  /** Names the chosen models that deep analysis does not use yet, and what helps. */
  function unusedDeepModels(primary, secondary) {
    const d = data("models");
    const saved = d?.saved_preferences?.values || {};
    const unused = d?.t2_model_policy?.unused_choices || {};
    const rows = [["t2_primary", primary, t("분석 모델", "analysis model")], ["t2_secondary", secondary, t("검증 모델", "checking model")]]
      .filter(([key, value]) => unused[key] && saved[key] === value);
    if (!rows.length) return "";
    const names = rows.map((row) => row[2]).join(t(", ", " and "));
    const why = rows.map(([key]) => unused[key]);
    const help = why.includes("not_registered") ? t("아래 '이미 만든 모델 등록'에서 그 모델을 등록하세요.", "Register the model under 'Register a model you already created'.")
      : why.includes("call_form") ? t("Anthropic과 Google 모델은 아직 호출할 수 없습니다. 다른 공급사의 모델을 고르세요.", "Models of Anthropic and Google cannot be called yet. Choose another provider.")
        : t("Azure에 설치된 콘솔에서만 적용됩니다.", "It applies only in a Console that runs in Azure.");
    return t(`고른 ${names}은 아직 실제 분석에 쓰이지 않습니다. ${help}`, `The chosen ${names} is not used in analyses yet. ${help}`);
  }

  /** Says what stands in the way, with the command that an Azure administrator runs. No item hides it. */
  function azureNote(id, item) {
    const box = byId(id);
    if (!box) return;
    box.hidden = !said(item);
    box.querySelector("p").textContent = said(item);
    const command = item?.grant_command || "";
    box.querySelector(".sl-azure-cmd").hidden = !command;
    box.querySelector("code").textContent = command;
    const copy = box.querySelector("button");
    copy.textContent = t("복사", "Copy");
    copy.setAttribute("aria-label", t("Azure 명령 복사", "Copy the Azure command"));
    copy.setAttribute("data-copy-value", command);
  }

  const highest = (p) => p.basis === "highest";
  const usd = (n) => `$${Number(n).toLocaleString("en-US", { maximumFractionDigits: 3 })}`;

  /** A model that nobody knows counts at the highest price, so the limit is reached sooner. The screen says so. */
  function drawLimitPrices() {
    const rows = data("models")?.limit_prices || [];
    const card = byId("slLimitPricesCard");
    if (!card) return;
    card.hidden = !rows.length;
    byId("slLimitPrices").replaceChildren(...rows.map((p) => {
      const uses = [...new Set(p.roles.map(useName))].join(", ");
      const why = p.basis === "azure" ? t(`Azure에서 확인한 모델: ${p.model}`, `Model read from Azure: ${p.model}`)
        : p.basis === "name" ? t("배포 이름으로 모델을 판단했습니다.", "The model is taken from the deployment name.")
          : p.model ? t(`${p.model}의 가격이 등록되지 않아 가장 비싼 모델 가격으로 계산합니다.`, `No price is registered for ${p.model}, so the price of the most expensive model counts.`)
            : t("실제 모델을 확인하지 못해 가장 비싼 모델 가격으로 계산합니다.", "The real model could not be read, so the price of the most expensive model counts.");
      const price = t(`100만 토큰: 입력 ${usd(p.input_usd_per_million)} · 출력 ${usd(p.output_usd_per_million)}`, `1 million tokens: input ${usd(p.input_usd_per_million)} · output ${usd(p.output_usd_per_million)}`);
      const row = el("div", "settings-row", el("div", "", el("strong", "", p.deployment), el("div", "wb-item-sub", uses), el("div", "wb-item-sub", why), el("div", "wb-item-sub", price)));
      if (highest(p)) row.append(P.parts().badge(t("가장 비싼 가격", "Highest price"), "sre"));
      return row;
    }));
  }

  function limitNotice() {
    const names = (data("models")?.limit_prices || []).filter(highest).map((p) => p.deployment).join(", ");
    return names ? t(`${names}: 모델이나 가격을 확인하지 못해 비용 한도를 가장 비싼 모델 가격으로 계산합니다. 채팅의 AI 답변이 더 일찍 멈출 수 있습니다.`, `${names}: the model or its price is unknown, so the cost limit counts the price of the most expensive model. AI answers in the chat can stop earlier.`) : "";
  }

  function draw() {
    drawFigures();
    drawLimitPrices();
    drawCatalog();
    // In Azure the console signs in with its own identity, so there is nothing to choose.
    const deployed = data("models")?.deployed === true;
    if (byId("slArmAuthField")) byId("slArmAuthField").hidden = deployed;
    const f = failed("models");
    P.notice("slModelsStatusBadge", f ? t("모델 설정을 불러오지 못했습니다. 지금은 바꿀 수 없습니다.", "The model settings could not be loaded. They cannot be changed now.") : limitNotice());
  }

  /* ---------- Detail drawer ---------- */

  // "gpt-6-luna-2026-09-22" was served by the family "gpt-6-luna", not by "gpt-6".
  const servedBy = (family) => (u) => u.model_key === family || (String(u.model_key || "").startsWith(`${family}-`) && /^\d{4}-/.test(String(u.model_key).slice(family.length + 1)));

  // The same choices as in the table and in "Models by role", so the drawer never saves on a way of its own.
  function fastControls(c) {
    const chat = byId("slNarratorSelect"), row = [...document.querySelectorAll("#slT1LatencyTbody [data-t1-deployment]")].find((tr) => tr.dataset.t1Deployment === String(c.deployment));
    const choice = [...(chat?.options || [])].find((o) => o.value === String(c.deployment));
    const [up, down] = row ? row.querySelectorAll("button") : [];
    // Only what can be pressed now is offered. The chat offers a part of the fast models.
    const buttons = [];
    if (choice && !chat.disabled && chat.value !== choice.value) buttons.push({ label: t("채팅 답변에 사용", "Use for chat"), kind: "main", onClick: () => { chat.value = choice.value; chat.dispatchEvent(new Event("change", { bubbles: true })); } });
    if (up && !up.disabled) buttons.push({ label: t("순서 올리기", "Move up"), onClick: () => up.click() });
    if (down && !down.disabled) buttons.push({ label: t("순서 내리기", "Move down"), onClick: () => down.click() });
    return buttons.length ? el("div", "toolbar-inline sl-wrap", ...buttons.map((b) => P.parts().button(b))) : null;
  }

  function describeFast(deployment) {
    const p = data("t1");
    const c = (p?.routing?.candidates || []).find((x) => String(x.deployment).toLowerCase() === deployment.toLowerCase());
    if (!c) return null;
    const active = window.fdaiSettingsFacts.activeT1Model(p).deployment === c.deployment;
    const state = t1State(c);
    const max = Number(p.config?.max_total_p50_ms || 2500);
    const never = c.last_checked_epoch_secs ? t("최근에 재지 않음", "not measured recently") : t("아직 속도를 재지 않음", "its speed was never measured");
    const used = (data("models")?.llm_usage || []).filter(servedBy(String(c.family || "")));
    const calls = used.reduce((n, u) => n + Number(u.calls || 0), 0);
    const position = t(`${c.priority_rank}번째`, `number ${c.priority_rank}`);
    const problem = c.status === "unhealthy" ? t("마지막 확인에서 응답하지 않았습니다.", "It did not reply at the last check.")
      : Number(c.circuit_open_remaining_secs) > 0 ? t(`오류가 반복되어 ${c.circuit_open_remaining_secs}초 동안 쓰지 않습니다.`, `It is left out for ${c.circuit_open_remaining_secs} s after repeated errors.`)
        : state.tone === "sre" ? t(`전체 응답이 기준 ${duration(max)}보다 느립니다.`, `A full reply takes longer than the limit of ${duration(max)}.`) : "";
    return {
      title: c.deployment,
      badge: state,
      meta: [kind("T1"), c.publisher].filter(Boolean).join(" · "),
      summary: [active ? t("지금 채팅 답변에 쓰는 모델입니다.", "This model answers in the chat now.") : t(`앞 순서의 모델을 쓸 수 없을 때 쓰는 ${position} 모델입니다.`, `This model is ${position} in line and answers when the ones before it cannot.`), problem].filter(Boolean).join(" "),
      facts: [
        [t("순서", "Order"), c.priority_rank == null ? "" : position, t("순서를 정하지 않음", "no order was set")],
        [t("첫 응답까지", "First reply"), duration(c.ttft_p50_ms), never],
        [t("전체 응답", "Full reply"), duration(c.total_p50_ms), never],
        [t("전환 기준", "Switches after"), duration(max)],
        [t("측정 횟수", "Speed checks"), t(`${num(c.samples || 0)}회`, num(c.samples || 0))],
        [t("마지막 확인", "Last check"), P.when(c.last_checked_epoch_secs ? c.last_checked_epoch_secs * 1000 : ""), never],
        [t("호출 횟수", "Calls"), used.length ? t(`${num(calls)}회`, num(calls)) : "", t("이 모델을 호출한 기록이 없음", "no call to this model was recorded")],
      ],
      next: state.tone === "live" ? null : {
        steps: c.status === "unhealthy" ? [t("Azure에서 이 배포가 남아 있는지 확인하세요.", "Check in Azure that this deployment still exists."), t("속도를 다시 재서 확인하세요.", "Measure the speed again.")]
          : [t("속도를 재면 지금 얼마나 빨리 답하는지 알 수 있습니다.", "Measure the speed to see how fast it answers now.")],
        links: [measure(), usageLink(c.deployment)],
      },
      sections: [fastControls(c)].filter(Boolean).map((node) => ({ title: t("바꾸기", "Change"), text: t("바꾸면 바로 저장합니다.", "A change is saved at once."), node })),
      refs: [[t("모델", "Model"), c.family], [t("연결 주소", "Endpoint"), c.endpoint], [t("마지막 오류", "Last error"), c.last_error]],
    };
  }

  function describeModel(key) {
    const d = data("models");
    const named = (value) => String(value || "").toLowerCase() === key.toLowerCase();
    const caps = d?.capabilities || [];
    const cap = caps.find((c) => named(c.deployment_id)) || caps.find((c) => named(c.name || c.family));
    if (!cap) return null;
    const name = String(cap.name || cap.family);
    const u = (d.llm_usage || []).find((x) => x.capability_id === cap.name);
    const state = modelState(cap);
    const noCall = t("이 역할로 호출한 기록이 없음", "no call was recorded for this role");
    const ways = { always: [t("항상", "Always"), ""], on_novel_case: [t("처음 보는 사례일 때", "For cases not seen before"), ""], on_disagreement: [t("두 모델의 의견이 다를 때", "When two models disagree"), ""] };
    return {
      title: String(cap.family || name),
      badge: state,
      meta: [useName(name), cap.publisher].filter(Boolean).join(" · "),
      summary: useText(name),
      facts: [
        [t("쓰는 곳", "Used for"), usedFor(cap)],
        [t("쓰는 때", "Used when"), (ways[cap.invocation] || [""])[0], t("조건이 기록되지 않음", "no condition was recorded")],
        [t("호출 횟수", "Calls"), u ? t(`${num(u.calls)}회`, num(u.calls)) : "", noCall],
        [t("비용", "Cost"), cost(u), u ? NO_PRICE() : noCall],
        [t("마지막 사용", "Last used"), P.when(u?.last_used), noCall],
        [t("분당 토큰 한도", "Tokens per minute"), cap.capacity_tpm ? num(cap.capacity_tpm) : "", t("한도를 읽지 못함", "the limit was not read")],
        [t("요금 등급", "Pricing tier"), cap.sku],
        [t("종류", "Kind"), kind(cap.tier)],
        [t("모델 버전", "Model version"), cap.version],
        [t("Azure AI 계정", "Azure AI account"), cap.account_name],
        [t("리전", "Region"), cap.account_name ? "" : d.region],
        [t("입력 토큰", "Input tokens"), u ? num(u.prompt_tokens || 0) : "", noCall],
        [t("출력 토큰", "Output tokens"), u ? num(u.completion_tokens || 0) : "", noCall],
      ].filter((f) => f[1] || f[2]),
      next: state.tone === "live" ? { text: t("할 일은 없습니다.", "Nothing needs to be done."), links: [usageLink(name)] } : { steps: [t("Azure에서 이 모델의 배포가 있는지 확인하세요.", "Check in Azure that this model is deployed.")], links: [speed(), health(), usageLink(name)] },
      refs: [[t("역할 ID", "Role ID"), name], [t("배포 이름", "Deployment"), cap.deployment_name], [t("API 버전", "API version"), (d.endpoint_inventory || []).find((e) => e.deployment === cap.deployment_name)?.api_version]],
    };
  }

  function describePolicy(key) {
    const chosen = (id) => byId(id)?.selectedOptions?.[0]?.textContent?.trim() || "";
    const on = { text: t("항상 켜짐", "Always on"), tone: "live" };
    if (key === "deterministic-first") return { title: t("규칙으로 먼저 판단", "Rules before AI"), badge: on, summary: t("규칙으로 정할 수 있는 일은 AI를 부르지 않고 바로 처리합니다. 안전을 위해 끌 수 없습니다.", "What rules can decide is handled at once without AI. This cannot be turned off, for safety."), next: null };
    if (key === "mixed-model-verifier") return { title: t("다른 회사 모델로 검증", "Check by another provider"), badge: on, summary: t("한 모델의 착오를 막기 위해, 심층 분석은 공급사가 다른 모델도 동의해야 채택합니다. 끌 수 없습니다.", "A deep analysis counts only when a model of another provider agrees, so one model's mistake is caught. This cannot be turned off."), next: null };
    if (key === "t1-narrator") return { title: t("채팅 답변", "Chat replies"), badge: { text: t("설정", "Setting"), tone: "neutral" }, summary: t("다음 질문부터 고른 모델이 답합니다.", "The chosen model answers from the next question."), facts: [[t("고른 모델", "Chosen model"), chosen("slNarratorSelect")], [t("지금 답하는 모델", "Model that answers now"), data("t1") ? window.fdaiSettingsFacts.activeT1Model(data("t1")).deployment : "", t("속도 측정 결과를 읽지 못함", "the speed results were not read")]], next: { links: [speed()], text: t("모델마다의 속도를 보고 고르세요.", "Compare the speed of the models before you choose.") } };
    if (key !== "t2-pair") return null;
    const d = data("models");
    const pair = d ? pairState(d) : null;
    return {
      title: t("심층 분석과 검증", "Deep analysis and its check"),
      badge: pair ? { text: pair.value, tone: pair.ok ? "live" : "sre" } : { text: t("미측정", "Not measured"), tone: "neutral" },
      summary: !pair || pair.ok ? t("분석한 결과를 공급사가 다른 모델이 다시 확인합니다.", "A model of another provider checks each analysis.") : t(`심층 분석 결과를 검증할 수 없습니다. ${pair.note}.`, `Deep analyses cannot be checked. ${pair.note}.`),
      facts: [
        [t("분석 모델", "Analysis model"), d?.t2_model_policy?.active_primary?.family || (sharedModel() ? t(`${sharedModel()} (채팅 모델과 함께 사용)`, `${sharedModel()} (shared with chat)`) : ""), t("연결된 모델이 없음", "no model is connected")],
        [t("검증 모델", "Checking model"), d?.t2_model_policy?.active_secondary?.family, t("연결된 모델이 없음", "no model is connected")],
      ],
      next: !pair || pair.ok ? null : { steps: [t("분석 모델과 공급사가 다른 모델을 Azure에 만드세요.", "Create a model of another provider in Azure."), t("역할별 모델에서 그 모델을 검증 모델로 고르세요.", "Choose it as the checking model under 'Models by role'.")], links: [{ label: t("새 모델 만들기", "Create new models"), href: "/settings/models#slArmProvisionGroup" }] },
    };
  }

  const duration = P.duration;

  function openItem(id, trigger) {
    const view = describe(id);
    if (view) P.parts().drawer.open({ id, ...view }, trigger);
  }

  function describe(id) {
    const fast = /^model:t1-probe:(.+)$/i.exec(id);
    if (fast) return describeFast(fast[1]);
    const policy = /^model-policy:(.+)$/i.exec(id);
    if (policy) return describePolicy(policy[1].toLowerCase());
    const model = /^model:(.+)$/i.exec(id);
    return model ? describeModel(model[1]) : null;
  }

  P.t1State = t1State;
  Object.assign(P, { said, azureNote, unusedDeepModels, sharedModelText, modelUse: useName });
  P.screen("settings-models", { sources: ["models", "t1"], draw, describe });
})();
