// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

/* FDAI Console v1 - Settings: the connection list of the integrations screen and what its detail drawer says.
 * 04 reads /api/v1/settings/integrations, 07 the sent alerts, 12 the Azure alert intake, 13 and 14 the mail
 * connection. They hand their answers over; the forms of the other tabs are wired in 02a, 02b and 12 to 15. */
(function () {
  "use strict";

  const P = window.fdaiPeoplePanels;
  const { t, el, num, count, data, waiting, failed } = P;
  const byId = (id) => document.getElementById(id);
  const list = (v) => (Array.isArray(v) ? v : []);
  const low = (v) => String(v ?? "").trim().toLowerCase();
  const hash = (name) => (name ? `#${String(name).replace(/^#+/, "")}` : "");
  const page = () => P.parts();
  let shown = "";

  /* ---------- Links of the drawer ---------- */

  // The other tabs live on this same page, so a link only switches the tab.
  const goTo = (tab, label, cardId, then) => ({
    label,
    onClick: () => page().drawer.closeThen(() => {
      window.fdaiSettingsDelivery.setTab(tab, { push: true });
      const card = cardId ? byId(cardId) : null;
      if (card?.tagName === "DETAILS") card.open = true;
      card?.scrollIntoView({ block: "start" });
      then?.();
    }),
  });
  const channelTab = (provider, label) => goTo("channels", label, "slIntChannelsCard", () => document.querySelector(`[data-a1-provider="${provider}"]`)?.click());
  const history = () => goTo("delivery", t("전송 이력", "Sent alerts"));
  const health = () => ({ label: t("시스템 상태", "System health"), href: "/settings/diagnostics" });
  const environment = () => ({ label: t("실행 환경", "Environment"), href: "/settings/environment" });

  /* ---------- Sent alerts ---------- */

  const channelName = (kind) => ({ teams: "Teams", slack: "Slack", telegram: "Telegram", email: t("메일", "Mail"), webhook: t("웹훅", "Webhook"), web: t("콘솔", "Console") }[low(kind)] || String(kind || ""));
  const isSent = (r) => ["delivered", "sent"].includes(low(r.state));
  const isFailed = (r) => !isSent(r) && (["failed", "dlq"].includes(low(r.state)) || Boolean(r.last_error_code));
  const say = (pair) => (Array.isArray(pair) ? t(pair[0], pair[1]) : "");
  const tookMs = (r) => [r.duration_ms, r.latency_ms].find((ms) => typeof ms === "number" && ms >= 0) ?? (r.created_at && r.terminal_at ? Date.parse(r.terminal_at) - Date.parse(r.created_at) : null);
  const alertName = (r) => (String(r.conversation_id || "").startsWith("alert:") ? t("경보 알림", "Alert") : t("알림", "Notification"));

  // What the last alerts of one channel say. A connection that is set up can still fail to deliver.
  function sending(kind) {
    const answer = data("delivery");
    if (!answer) return null;
    const items = list(answer.items).filter((r) => low(r.channel_kind) === low(kind)).sort((a, b) => String(b.created_at).localeCompare(String(a.created_at)));
    const breaker = list(answer.breakers).find((b) => low(b.channel_kind) === low(kind));
    const paused = Boolean(breaker) && low(breaker.mode) !== "closed";
    const firstSent = items.findIndex(isSent);
    const failedInRow = items.slice(0, firstSent < 0 ? items.length : firstSent).filter(isFailed).length;
    const times = items.map(tookMs).filter((ms) => Number.isFinite(ms) && ms >= 0).sort((a, b) => a - b);
    return {
      kind, items, breaker, paused, failedInRow,
      sent: items.filter(isSent).length,
      last: items[0] || null,
      cause: items[0] && isFailed(items[0]) ? window.fdaiSettingsFacts.deliveryText(items[0]) : null,
      slow: times.length ? times[Math.min(times.length - 1, Math.floor(times.length * 0.95))] : null,
      twice: items.filter((r) => r.duplicate_risk).length,
    };
  }
  const blocked = (s) => Boolean(s && s.failedInRow > 0);
  function sendingState(s) {
    if (blocked(s)) return { text: t("전송 막힘", "Not delivering"), tone: "sec" };
    if (s.paused) return { text: t("잠시 멈춤", "Paused"), tone: "sre" };
    if (!s.items.length) return { text: t("기록 없음", "No records"), tone: "neutral" };
    return isSent(s.items[0]) ? { text: t("전달됨", "Delivering"), tone: "live" } : { text: t("전달 중", "In progress"), tone: "sre" };
  }
  const sendingFacts = (s) => (s && s.items.length ? [
    [t("최근 전달", "Recent deliveries"), t(`${num(s.items.length)}건 중 ${num(s.sent)}건`, `${num(s.sent)} of ${num(s.items.length)}`)],
    [t("마지막 전송", "Last alert"), P.when(s.last.created_at)],
  ] : []);

  function channels() {
    const answer = data("delivery");
    const kinds = new Set([...list(answer?.items), ...list(answer?.breakers)].map((r) => low(r.channel_kind)).filter(Boolean));
    return [...kinds].map(sending).sort((a, b) => Number(blocked(b)) - Number(blocked(a)) || b.items.length - a.items.length);
  }

  /* ---------- Connections: one row each ---------- */

  const NOT_USED = () => ({ text: t("연결 안 함", "Not connected"), tone: "neutral" });
  const integrations = () => data("integrations");

  function teams() {
    const a1 = integrations().a1_bidirectional || {};
    const c = a1.teams || {};
    const s = sending("teams");
    const main = a1.active_provider === "teams";
    const base = {
      id: "integration:teams", title: "Teams", main,
      summary: t("Teams 채널로 운영 알림을 보냅니다. Teams 안에서 채팅하기를 켜면 질문도 할 수 있습니다.", "Sends operations alerts to a Teams channel. Turn on the chat inside Teams to ask questions there."),
      facts: [[t("채널", "Channel"), hash(c.channel_name), t("채널 링크를 저장하지 않음", "no channel link is saved")], [t("쓰임", "Use"), main ? t("기본 채널", "Main channel") : t("추가 채널", "Extra channel")], ...sendingFacts(s)],
      links: [channelTab("teams", t("Teams 설정", "Teams settings")), history()],
      refs: [[t("웹훅 주소", "Webhook address"), c.webhook_url_masked], [t("채널 ID", "Channel ID"), c.channel_id], [t("팀 ID", "Team ID"), c.team_id]],
    };
    if (!c.ready && !c.webhook_configured) {
      const started = Boolean(c.channel_id);
      return { ...base, badge: started ? { text: t("설정 중", "Not finished"), tone: "sre" } : NOT_USED(), sub: started ? t("웹훅 주소가 아직 없습니다", "The webhook address is missing") : t("채널에서 웹훅 주소를 만들어 붙여넣으면 연결됩니다", "Create a webhook address in a channel and paste it"), step: started ? t("Teams 설정에서 웹훅 주소를 저장하세요.", "Save the webhook address in the Teams settings.") : t("Teams로 알림을 받으려면 Teams 설정에서 연결하세요.", "To get alerts in Teams, connect it in the Teams settings.") };
    }
    if (blocked(s)) return { ...base, badge: sendingState(s), sub: say(s.cause.summary), summary: say(s.cause.summary), step: say(s.cause.next) };
    return { ...base, badge: s && s.items.length ? sendingState(s) : { text: t("설정됨", "Set up"), tone: "live" }, sub: hash(c.channel_name) || t("웹훅 주소로 보냅니다", "Sends to a webhook address") };
  }

  function slack() {
    const a1 = integrations().a1_bidirectional || {};
    const c = a1.slack || {};
    const live = low(c.gateway_status?.live_connection_state);
    const main = a1.active_provider === "slack";
    const s = sending("slack");
    const lacks = list(c.missing_required_scopes);
    const base = {
      id: "integration:slack", title: "Slack", main,
      summary: t("Slack에서 FDAI에 질문하고 운영 알림을 받습니다. 승인은 콘솔에서 합니다.", "Ask FDAI questions and get operations alerts in Slack. Approvals are given in the console."),
      facts: [[t("채널", "Channel"), hash(c.channel_name) || c.channel_id, t("채널을 고르지 않음", "no channel is chosen")], [t("쓰임", "Use"), main ? t("기본 채널", "Main channel") : t("추가 채널", "Extra channel")], [t("워크스페이스", "Workspace"), c.team_name], [t("연결된 계정", "Linked accounts"), c.principal_map_count ? t(`${num(c.principal_map_count)}명`, num(c.principal_map_count)) : ""], ...sendingFacts(s)].filter((f) => f[1] || f[2]),
      links: [channelTab("slack", t("Slack 설정", "Slack settings")), history()],
      refs: [[t("채널 ID", "Channel ID"), c.channel_id], [t("앱 ID", "App ID"), c.app_id], [t("봇", "Bot"), c.bot_user_name]],
    };
    const settings = t("Slack 설정에서", "In the Slack settings,");
    if (!c.bot_token_configured && !c.app_token_configured) return { ...base, badge: NOT_USED(), sub: t("Slack 앱을 만들고 토큰 두 개를 넣으면 연결됩니다", "Create a Slack app and enter its two tokens"), facts: [], step: t("Slack에서 묻고 알림을 받으려면 Slack 설정에서 연결하세요.", "To ask and get alerts in Slack, connect it in the Slack settings.") };
    if (c.app_id_mismatch) return { ...base, badge: { text: t("확인 필요", "Check needed"), tone: "sre" }, sub: t("저장된 두 토큰이 서로 다른 Slack 앱의 것입니다", "The two saved tokens belong to different Slack apps"), step: t(`${settings} 한 앱의 토큰 두 개를 다시 저장하세요.`, `${settings} save the two tokens of one app again.`) };
    if (lacks.length) return { ...base, badge: { text: t("권한 부족", "Permission missing"), tone: "sre" }, sub: t(`Slack 앱에 권한 ${count(lacks.length)}가 빠져 있습니다`, `The Slack app lacks ${count(lacks.length)} permissions`), step: t(`Slack 앱에 권한을 더하고 다시 설치하세요: ${lacks.join(", ")}`, `Add these permissions to the Slack app and install it again: ${lacks.join(", ")}`) };
    if (!c.app_token_configured || !c.bot_token_configured) return { ...base, badge: { text: t("설정 중", "Not finished"), tone: "sre" }, sub: t("토큰 두 개 중 하나가 없습니다", "One of the two tokens is missing"), step: t(`${settings} 빠진 토큰을 저장하세요.`, `${settings} save the missing token.`) };
    if (live === "operator_offline") return { ...base, badge: { text: t("응답 안 함", "Not answering"), tone: "sre" }, sub: t("FDAI 운영 서비스가 꺼져 있어 Slack에서 답하지 않습니다", "The FDAI operator service is off, so there are no answers in Slack"), step: t("운영 서비스(operator-service)를 켜세요.", "Start the operator service (operator-service)."), links: [health(), ...base.links] };
    if (live === "socket_disconnected") return { ...base, badge: { text: t("연결 대기", "Waiting"), tone: "sre" }, sub: t("Slack과 다시 연결하는 중입니다", "Connecting to Slack again"), step: t("몇 분이 지나도 그대로면 Slack에서 Socket Mode가 켜져 있는지 확인하세요.", "If this lasts for minutes, check in Slack that Socket Mode is on.") };
    if (blocked(s)) return { ...base, badge: sendingState(s), sub: say(s.cause.summary), summary: say(s.cause.summary), step: say(s.cause.next) };
    return { ...base, badge: { text: live === "connected" ? t("연결됨", "Connected") : t("설정됨", "Set up"), tone: "live" }, sub: hash(c.channel_name) || (c.inbound_mode === "console_handoff" ? t("보내기만 합니다", "Only sends") : c.channel_id) };
  }

  function telegram() {
    const c = integrations().a1_bidirectional?.telegram || {};
    const s = sending("telegram");
    const base = {
      id: "integration:telegram", title: "Telegram",
      summary: t("Telegram에서 질문하고 알림을 받습니다. 승인은 콘솔에서 합니다.", "Ask questions and get alerts in Telegram. Approvals are given in the console."),
      facts: [[t("채팅", "Chat"), c.chat_name || c.chat_id, t("연결한 채팅 없음", "no chat is connected")], ...sendingFacts(s)],
      links: [channelTab("telegram", t("Telegram 설정", "Telegram settings")), history()],
      refs: [[t("봇 토큰", "Bot token"), c.bot_token_masked], [t("채팅 ID", "Chat ID"), c.chat_id]],
    };
    if (!c.bot_token_configured) return { ...base, badge: NOT_USED(), sub: t("봇을 만들고 토큰을 넣으면 연결됩니다", "Create a bot and enter its token"), facts: [], step: t("Telegram에서 묻고 알림을 받으려면 Telegram 설정에서 연결하세요.", "To ask and get alerts in Telegram, connect it in the Telegram settings.") };
    if (!c.ready) return { ...base, badge: { text: t("설정 중", "Not finished"), tone: "sre" }, sub: t("채팅을 아직 연결하지 않았습니다", "No chat is connected yet"), step: t("Telegram 설정에서 채팅을 연결하세요.", "Connect a chat in the Telegram settings.") };
    if (blocked(s)) return { ...base, badge: sendingState(s), sub: say(s.cause.summary), summary: say(s.cause.summary), step: say(s.cause.next) };
    const chat = c.chat_name || t(`채팅 ${c.chat_id}`, `Chat ${c.chat_id}`);
    if (c.questions === "operator_offline") return { ...base, badge: { text: t("응답 안 함", "Not answering"), tone: "sre" }, sub: t("FDAI 운영 서비스가 꺼져 있어 Telegram에서 답하지 않습니다", "The FDAI operator service is off, so there are no answers in Telegram"), step: t("운영 서비스(operator-service)를 켜세요.", "Start the operator service (operator-service)."), links: [health(), ...base.links] };
    if (c.questions === "stopped") return { ...base, badge: { text: t("응답 안 함", "Not answering"), tone: "sre" }, sub: t("봇이 받은 질문을 읽지 못하고 있습니다", "The questions to the bot cannot be read"), step: t("Telegram 설정에서 이유를 확인하세요.", "See the reason in the Telegram settings.") };
    if (!c.alerts_enabled) {
      const where = t("알림은 Azure에 설치한 FDAI만 보냅니다.", "Only an FDAI installed in Azure sends alerts.");
      return c.questions === "group"
        ? { ...base, badge: { text: t("테스트만", "Test only"), tone: "neutral" }, sub: chat, summary: t(`이 컴퓨터에서는 테스트 메시지만 보냅니다. ${where}`, `On this computer only test messages are sent. ${where}`) }
        : { ...base, badge: { text: t("연결됨", "Connected"), tone: "live" }, sub: chat, summary: t(`Telegram에서 질문하면 답합니다. ${where}`, `Questions in Telegram are answered. ${where}`) };
    }
    return { ...base, badge: s && s.items.length ? sendingState(s) : { text: t("연결됨", "Connected"), tone: "live" }, sub: chat };
  }

  const WEBHOOK_SOURCE = { env: ["환경 변수", "Environment variable"], local_fdai_env: ["이 컴퓨터의 설정 파일", "Settings file on this computer"], slack_oauth: ["Slack 로그인", "Slack sign-in"], console_masked_registry: ["이 화면에서 등록", "Registered on this screen"] };
  const webhookList = () => list(integrations()?.channels_boundary?.a2_a4_notifications);
  const webhookName = (w) => ({ teams: t("Teams 웹훅", "Teams webhook"), slack: t("Slack 웹훅", "Slack webhook") }[low(w.provider)] || w.channel_name || t("웹훅", "Webhook"));
  const webhookSource = (w) => (WEBHOOK_SOURCE[w.source] ? t(...WEBHOOK_SOURCE[w.source]) : t("이 화면에서 등록", "Registered on this screen"));

  function webhooks() {
    const all = webhookList();
    return {
      id: "integration:webhooks", title: t("추가 알림 웹훅", "Extra alert webhooks"),
      badge: all.length ? { text: t(`${count(all.length)} 등록`, `${count(all.length)} registered`), tone: "neutral" } : { text: t("없음", "None"), tone: "neutral" },
      sub: all.length ? all.slice(0, 2).map((w) => `${webhookName(w)} (${webhookSource(w)})`).join(", ") : t("다른 채널에도 알림을 보내야 할 때만 추가합니다", "Add one only when another channel should get the alerts"),
      summary: t("Teams, Slack, Telegram 말고 다른 채널이나 시스템에도 알림을 보내는 주소입니다. 등록되어 있다고 해서 전달되고 있다는 뜻은 아닙니다. 전달 결과는 전송 이력에서 봅니다.", "Addresses that send alerts to another channel or system. Being registered does not mean that alerts arrive: see the sent alerts for that."),
      sections: all.length ? [{ title: t("등록한 웹훅", "Registered webhooks"), count: count(all.length), list: all.map((w) => ({ name: webhookName(w), sub: `${webhookSource(w)} · ${w.url_masked || "-"}` })) }] : [],
      links: [goTo("channels", t("웹훅 설정", "Webhook settings"), "slAuxNotificationsGroup"), history()],
    };
  }

  function desks() {
    const D = window.fdaiAlertDesks;
    const base = {
      id: "integration:alert-desks", title: t("장애 대응 도구", "Incident response tools"),
      summary: t("PagerDuty와 ServiceNow로 긴급·높음 알림을 보내고, 확인과 해결 상태를 양쪽에 맞춥니다. Azure가 보낸 경고는 Azure Portal의 상태도 맞출 수 있습니다.", "Sends critical and high alerts to PagerDuty and ServiceNow, and keeps checks and ends the same on both sides. For alerts that Azure sent, the state in the Azure portal can follow too."),
      links: [goTo("channels", t("장애 대응 도구 설정", "Incident response settings"), "slAlertDesksCard")],
    };
    if (failed("alert-desks")) return { ...base, badge: { text: t("확인하지 못함", "Not checked"), tone: "neutral" } };
    if (waiting("alert-desks")) return { ...base, loading: true };
    const all = list(data("alert-desks").places);
    base.sections = [{ title: t("연결", "Connections"), list: all.map((p) => ({ name: D.name(p), sub: D.what(p), badge: D.stateOf(p) })) }];
    const set = all.filter((p) => p.set);
    if (!set.length) return { ...base, badge: NOT_USED(), sub: t("PagerDuty나 ServiceNow를 쓰면 연결하세요", "Connect it when your team uses PagerDuty or ServiceNow") };
    const states = set.map((p) => ({ p, state: D.stateOf(p) }));
    const worst = ["sec", "sre", "live"].map((tone) => states.find((s) => s.state.tone === tone)).find(Boolean) || states[0];
    const bad = states.find((s) => s.p.used && s.p.problem);
    const [seen, fix] = bad ? D.problemText(bad.p, bad.p.problem) : [];
    return {
      ...base, badge: worst.state, sub: bad ? `${D.name(bad.p)}: ${seen}` : set.map((p) => D.name(p)).join(", "), step: bad ? fix : "",
    };
  }

  function mail() {
    const signIn = data("mail-sign-in"), graph = data("graph-mail");
    const base = { id: "integration:email-advisory", title: t("메일 발송", "Sending mail"), links: [goTo("mail", t("메일 설정", "Mail settings"), "slGraphMailCard")] };
    if (!signIn || !graph) return { ...base, loading: true };
    const used = signIn.transport === "graph_mail" ? graph : signIn;
    const none = !signIn.transport && !signIn.trouble && !graph.trouble;
    const prefs = integrations()?.data?.preferences?.values || {};
    const to = prefs.email_mode === "custom" ? prefs.custom_email : integrations()?.signed_in_account;
    const s = sending("email");
    const trouble = signIn.trouble || graph.trouble;
    const badge = none ? NOT_USED() : trouble && !signIn.transport ? { text: t("확인하지 못함", "Not checked"), tone: "neutral" } : blocked(s) ? sendingState(s) : { tone: used.badge[0], text: used.badge[1] };
    return {
      ...base, badge,
      sub: none ? t("보내는 계정을 연결해야 알림 메일이 나갑니다", "Alert mail needs a sender account") : blocked(s) ? say(s.cause.summary) : used.sender ? t(`${used.sender}에서 보냅니다`, `Sent from ${used.sender}`) : t("메일 설정에서 자세히 봅니다", "See the mail settings"),
      summary: none ? t("보내는 계정이 없어 알림 메일이 나가지 않습니다.", "There is no sender account, so no alert mail goes out.") : t("운영 알림을 메일로 보냅니다.", "Sends operations alerts by mail."),
      facts: [[t("보내는 계정", "Sender"), used.sender, t("연결하지 않음", "not connected")], [t("받는 사람", "Recipient"), to, t("정하지 않음", "not set")], ...sendingFacts(s)],
      step: none ? t("메일로도 알림을 받으려면 보내는 계정을 연결하세요.", "Connect a sender account to get alerts by mail too.") : badge.tone === "live" || badge.tone === "neutral" ? "" : t("메일 설정에서 안내를 따르세요.", "Follow the guide in the mail settings."),
    };
  }

  function intake() {
    const answer = data("intake");
    const base = { id: "integration:azure-alerts", title: t("Azure 경보 수신", "Azure alert intake"), links: [goTo("intake", t("경보 수신 설정", "Alert intake settings"), "slAzureAlertIntakeCard")] };
    if (!answer) return { ...base, loading: true };
    const s = answer.status;
    const local = Boolean(s?.local_venue) && s?.mode === "none";
    const broken = Boolean(s) && s.mode !== "none" && !s.connected;
    return {
      ...base, badge: local ? { tone: "neutral", text: t("필요 없음", "Not needed") } : s ? { tone: answer.badge[0], text: answer.badge[1] } : { tone: "neutral", text: t("확인 못 함", "Not checked") },
      sub: !s ? t("수신 상태를 불러오지 못했습니다", "The intake state could not be read") : local ? t("이 컴퓨터에서 실행 중이라 필요하지 않습니다", "Not needed, because FDAI runs on this computer") : s.mode === "none" ? t("켜면 문제를 더 빨리 찾습니다", "Finds problems sooner once it is on") : t(`경보 ${num(s.alerts_received || 0)}건을 받았습니다`, `${num(s.alerts_received || 0)} alerts received`),
      summary: local ? t("Azure가 이 컴퓨터로는 경보를 보낼 수 없습니다. FDAI가 Azure를 주기적으로 조회해 문제를 찾고 있으니 할 일은 없습니다.", "Azure cannot send alerts to this computer. FDAI finds problems by reading Azure regularly, so there is nothing to do.") : t("Azure가 보낸 경보를 바로 받습니다. 꺼져 있어도 FDAI가 주기적으로 조회해 문제를 찾습니다.", "Receives Azure alerts at once. When it is off, FDAI still finds problems by reading Azure regularly."),
      facts: !s || s.mode === "none" ? [] : [[t("받은 경보", "Alerts received"), num(s.alerts_received || 0)], [t("마지막 경보", "Last alert"), s.last_alert_ms ? P.when(new Date(Number(s.last_alert_ms)).toISOString()) : "", t("아직 없음", "none yet")], [t("마지막 오류", "Last error"), s.last_error, t("없음", "none")]],
      step: !s ? t("새로고침해도 그대로면 시스템 상태를 확인하세요.", "If a refresh does not help, check the system health.") : broken ? t("경보 수신 설정에서 연결 정보를 확인하세요.", "Check the connection in the alert intake settings.") : "",
      extra: !s || broken ? [health()] : [],
    };
  }

  function ocr() {
    const o = integrations().data?.document_ocr;
    const azure = o?.effective_provider === "azure_doc_intel";
    const ready = azure ? o?.azure_available === true : (o?.local_rust_available ?? o?.available) === true;
    return {
      id: "integration:document-ocr", title: t("문서 글자 읽기 (OCR)", "Reading text in documents (OCR)"),
      badge: !o ? { text: t("확인하지 못함", "Not checked"), tone: "neutral" } : ready ? { text: t("사용 가능", "Ready"), tone: "live" } : { text: t("사용 못 함", "Not available"), tone: "sre" },
      sub: !o ? t("엔진의 상태를 불러오지 못했습니다", "The state of the engine could not be read") : ready ? (azure ? "Azure Document Intelligence" : t("기본 엔진이 읽습니다. 문서를 밖으로 보내지 않습니다", "The built-in engine reads them. No document leaves FDAI")) : t("글자를 읽는 엔진이 설치되어 있지 않습니다", "The engine that reads text is not installed"),
      summary: t("올린 PDF나 그림 속의 글자를 읽어 검색할 수 있게 합니다.", "Reads the text in uploaded PDFs and pictures so that it can be searched."),
      facts: !o ? [] : [[t("쓰는 엔진", "Engine"), azure ? "Azure Document Intelligence" : t("기본 엔진", "Built-in engine")], [t("읽는 언어", "Languages"), [o.korean_enabled ? t("한국어", "Korean") : "", o.english_enabled ? t("영어", "English") : ""].filter(Boolean).join(", "), t("확인하지 못함", "not checked")], [t("응답 시간", "Response time"), P.duration(o.probe_latency_ms), t("재지 않음", "not measured")]],
      step: !o || ready ? "" : t("FDAI를 설치한 이미지에 tesseract가 들어 있는지 확인하세요.", "Check that the FDAI image contains tesseract."),
      links: [goTo("intake", t("글자 읽기 설정", "OCR settings"), "slIntOcrCard")],
      refs: [[t("엔진 버전", "Engine version"), o?.engine_version], [t("PDF 변환 도구", "PDF tool"), o?.pdf_rasterizer]],
    };
  }

  const easmProviders = () => list(integrations()?.easm_connectors?.providers);
  function easm() {
    const e = integrations().easm_connectors;
    const domains = Number(e?.tier1_passive_osint?.monitored_domains_count || 0);
    const scanners = Number(e?.configured_byok_count || 0);
    const on = domains > 0 || scanners > 0;
    return {
      id: "integration:easm-byok", title: t("외부 공격 표면", "External attack surface"),
      badge: !e ? { text: t("확인하지 못함", "Not checked"), tone: "neutral" } : on ? { text: t("감시 중", "Watching"), tone: "live" } : { text: t("설정 안 함", "Not set up"), tone: "neutral" },
      sub: on ? t(`도메인 ${count(domains)}, 외부 점검 서비스 ${count(scanners)}`, `Domains: ${count(domains)}, outside scanners: ${count(scanners)}`) : t("감시할 도메인을 정하면 밖에서 보이는 위험을 찾습니다", "Name your domains to find risks that are visible from outside"),
      summary: t("공개된 정보로 우리 도메인에서 밖으로 드러난 위험을 찾습니다. 조회만 하고 대상 시스템을 건드리지 않습니다.", "Finds risks of your domains that are visible from outside, from public information. It only reads and touches no system."),
      facts: !e ? [] : [[t("감시하는 도메인", "Domains watched"), count(domains)], [t("연결한 외부 점검 서비스", "Outside scanners"), t(`${num(e.total_byok_providers || 0)}개 중 ${num(scanners)}개`, `${num(scanners)} of ${num(e.total_byok_providers || 0)}`)], [t("모아 둔 결과", "Results kept"), t(`${num(e.cached_live_observations || 0)}건`, num(e.cached_live_observations || 0))]],
      sections: easmProviders().length ? [{ title: t("외부 점검 서비스", "Outside scanners"), list: easmProviders().map((p) => ({ name: p.display_name || p.provider_id, sub: p.secret_env_ref ? t(`환경 변수 ${p.secret_env_ref}`, `Variable ${p.secret_env_ref}`) : "", badge: scannerState(p) })) }] : [],
      step: on ? "" : t("쓰려면 실행 환경에서 감시할 도메인을 환경 변수로 저장하세요.", "To use it, save the domains as a variable on the environment screen."),
      links: [environment(), goTo("intake", t("서비스 목록", "List of services"), "slEasmConnectorsGroup")],
      refs: [[t("도메인을 넣는 환경 변수", "Variable for the domains"), e?.tier1_passive_osint?.monitored_domains_env_ref]],
    };
  }
  const scannerState = (p) => (p.configured ? { text: t("키 있음", "Key set"), tone: "live" } : { text: t("키 없음", "No key"), tone: "neutral" });

  function tools() {
    const T = window.fdaiOutsideTools;
    const base = {
      id: "integration:mcp", title: t("외부 도구 (MCP)", "Outside tools (MCP)"),
      summary: t("Owner가 연결한 외부 서버의 도구입니다. 조회 전용 도구만 하나씩 골라 켭니다. 질문에 필요하면 채팅이 이 도구를 조회합니다.", "Tools of outside servers that an Owner connected. Only read-only tools can be picked, one by one. The chat asks them when a question needs them."),
      links: [goTo("tools", t("외부 도구 설정", "Outside tool settings"), "slMcpList")],
    };
    if (failed("mcp")) return { ...base, badge: { text: t("확인하지 못함", "Not checked"), tone: "neutral" } };
    if (waiting("mcp")) return { ...base, loading: true };
    const all = list(data("mcp").connections);
    if (!all.length) return { ...base, badge: NOT_USED(), sub: t("선택 사항: 연결하면 채팅이 Microsoft 공식 문서와 GitHub도 찾아 답합니다", "Optional: once connected, the chat also answers from the Microsoft documentation and GitHub") };
    const states = all.map((c) => ({ c, state: T.stateOf(c) }));
    const worst = ["sec", "sre", "live"].map((tone) => states.find((s) => s.state.tone === tone)).find(Boolean) || states[0];
    const broken = states.find((s) => s.c.test?.problem);
    const [seen, fix] = broken ? T.problemText(broken.c.test.problem.code, broken.c.address) : [];
    const changed = all.reduce((n, c) => n + T.lost(c).length, 0);
    return {
      ...base, badge: worst.state,
      sub: broken ? `${broken.c.name}: ${seen}` : t(`서버 ${count(all.length)}, 고른 도구 ${count(all.reduce((n, c) => n + c.ready_tools, 0))}`, `Servers: ${count(all.length)}, tools picked: ${count(all.reduce((n, c) => n + c.ready_tools, 0))}`),
      sections: [{ title: t("연결한 서버", "Connected servers"), list: states.map(({ c, state }) => ({ name: c.name, sub: [c.address, t(`고른 도구 ${count(c.ready_tools)}`, `Tools picked: ${count(c.ready_tools)}`)].join(" · "), badge: state })) }],
      step: broken ? fix : changed ? t(`고른 도구 ${count(changed)}가 바뀌어 꺼졌습니다. 확인하고 다시 고르세요.`, `${count(changed)} picked tools changed and are off. Look at them and pick them again.`) : "",
    };
  }

  const ORDER = [teams, slack, telegram, mail, desks, intake, webhooks, ocr, easm, tools];
  const weight = (r) => (r.badge?.tone === "sec" ? 0 : r.badge?.tone === "sre" ? 1 : 2);
  const connections = () => ORDER.map((read) => read()).sort((a, b) => weight(a) - weight(b));

  /* ---------- Screen ---------- */

  const setText = (id, value) => { const node = byId(id); if (node) node.textContent = value; };
  const badge = (b) => page().badge(b.text, b.tone);
  // Drawings of the panel template: the marks of the messengers and one plain picture for every other connection.
  const ICONS = { teams: "teams", slack: "slack", telegram: "telegram", email: "mail", "email-advisory": "mail", webhook: "webhook", webhooks: "webhook", "alert-desks": "pulse", "azure-alerts": "intake", "document-ocr": "ocr", "easm-byok": "easm", mcp: "mcp", code: "code", book: "book", pulse: "pulse" };
  function icon(kind) {
    const name = ICONS[low(kind)];
    if (!name) return null;
    const svg = document.createElementNS("http://www.w3.org/2000/svg", "svg");
    svg.setAttribute("class", "sl-brand");
    svg.setAttribute("aria-hidden", "true");
    const use = document.createElementNS("http://www.w3.org/2000/svg", "use");
    use.setAttribute("href", `#slIcon-${name}`);
    svg.append(use);
    return svg;
  }
  const named = (kind, title) => { const mark = icon(kind); return mark ? el("span", "sl-named", mark, title) : title; };
  function rowsInto(box, rows) {
    const node = page().list(rows.map((r) => ({ badge: r.badge ? badge(r.badge) : null, title: named(String(r.id).split(":").pop(), r.title), sub: r.sub, end: r.end, onOpen: (trigger) => openItem(r.id, trigger) })), { page: 20 });
    node.querySelectorAll(".fp-row").forEach((row, i) => row.setAttribute("data-sl-item-id", rows[i].id));
    box.replaceChildren(node);
  }

  function drawConnections() {
    const box = byId("slIntStatusList");
    if (!box) return;
    if (failed("integrations")) return void box.replaceChildren(page().failure(failed("integrations").error, failed("integrations").retry));
    if (waiting("integrations")) return void box.replaceChildren(page().loading(6));
    const rows = connections().map((r) => (r.loading ? { ...r, badge: { text: t("확인하는 중", "Checking"), tone: "neutral" }, sub: "" } : { ...r, end: r.main ? t("기본 채널", "Main channel") : "" }));
    const bad = rows.filter((r) => weight(r) < 2).length;
    setText("slIntStatusCount", bad ? t(`${count(bad)} 확인 필요`, `${count(bad)} to check`) : "");
    // The messenger tab shows the same states.
    for (const kind of ["teams", "slack", "telegram"]) {
      const mark = document.querySelector(`[data-a1-state="${kind}"]`);
      const row = rows.find((r) => r.id === `integration:${kind}`);
      if (mark && row?.badge) mark.replaceChildren(badge(row.badge));
    }
    const teamsRow = rows.find((r) => r.id === "integration:teams");
    const teamsBadge = byId("slA1TeamsSummaryBadge");
    if (teamsBadge && teamsRow?.badge) {
      teamsBadge.className = `cs-status-inline tone-${teamsRow.badge.tone}`;
      teamsBadge.replaceChildren(el("span", "cs-dot"), teamsRow.badge.text);
    }
    // The mail cards draw often. The list changes only when it says something else.
    const next = JSON.stringify(rows.map((r) => [r.id, r.badge, r.sub, r.end, r.title]));
    if (next === shown && box.querySelector(".fp-row")) return;
    shown = next;
    rowsInto(box, rows);
  }

  function drawChannels() {
    const box = byId("slDelivRatioBars");
    if (!box) return;
    if (failed("delivery")) return void box.replaceChildren(page().failure(failed("delivery").error, failed("delivery").retry));
    if (waiting("delivery")) return void box.replaceChildren(page().loading(2));
    const rows = channels();
    setText("slDelivMeta", data("delivery").items.length ? t(`최근 ${num(data("delivery").items.length)}건`, `Last ${num(data("delivery").items.length)}`) : "");
    if (!rows.length) return void box.replaceChildren(page().state("empty", { title: t("보낸 알림이 없습니다", "No alert was sent yet") }));
    rowsInto(box, rows.map((s) => ({
      id: `integration:delivery:${s.kind}`, title: channelName(s.kind), badge: sendingState(s),
      sub: blocked(s) ? say(s.cause.summary) : s.items.length ? t(`${num(s.items.length)}건 중 ${num(s.sent)}건 전달`, `${num(s.sent)} of ${num(s.items.length)} delivered`) : "",
      end: s.last ? P.when(s.last.created_at) : "",
    })));
  }

  function drawScanners() {
    const box = byId("slEasmProviderList");
    if (!box || waiting("integrations") || failed("integrations")) return;
    const domains = Number(integrations().easm_connectors?.tier1_passive_osint?.monitored_domains_count || 0);
    setText("slEasmConnectorBadge", t(`감시하는 도메인 ${count(domains)}`, `Domains watched: ${count(domains)}`));
    box.replaceChildren(page().list(easmProviders().map((p) => ({ badge: badge(scannerState(p)), title: p.display_name || p.provider_id, sub: p.secret_env_ref ? t(`환경 변수 ${p.secret_env_ref}`, `Variable ${p.secret_env_ref}`) : "" })), { empty: t("연결할 수 있는 외부 점검 서비스가 없습니다", "No outside scanner is available") }));
  }

  // The messenger tab waits with a skeleton, and says so when the read failed.
  function drawMessengers() {
    const box = byId("slA1Wait");
    if (!box || box.hidden) return;
    if (failed("integrations")) box.replaceChildren(page().failure(failed("integrations").error, failed("integrations").retry));
    const hooks = byId("slWebhookList");
    if (hooks && waiting("integrations") && !hooks.firstChild) hooks.replaceChildren(page().loading(2));
  }
  function drawTroubles() {
    const a1 = integrations()?.a1_bidirectional || {};
    const used = { teams: a1.teams?.webhook_configured, slack: a1.slack?.bot_token_configured, telegram: a1.telegram?.ready, email: true };
    for (const kind of Object.keys(used)) {
      const s = used[kind] ? sending(kind) : { failedInRow: 0 };
      if (s) window.fdaiConnect.setTrouble(kind, s, s.cause ? { seen: say(s.cause.summary), fix: say(s.cause.next) } : {});
    }
    if (waiting("integrations") || failed("integrations")) return;
    const hook = webhookList().some((w) => low(w.provider) === "slack");
    const bot = Boolean(used.slack);
    window.fdaiConnect.setState("slack", { oneway: hook ? { text: t("등록됨", "Registered"), tone: "live" } : null, ...(hook && !bot ? { suggested: "oneway" } : {}) });
  }

  function draw() {
    drawMessengers();
    drawTroubles();
    P.notice("slIntegrationsBadge", failed("integrations") ? t("연결 설정을 불러오지 못했습니다. 지금은 바꿀 수 없습니다.", "The connection settings could not be loaded. They cannot be changed now.") : "");
    drawConnections();
    drawChannels();
    drawScanners();
  }

  /* ---------- Detail drawer ---------- */

  const next = (step, links) => ({ text: step || t("할 일은 없습니다.", "Nothing needs to be done."), links: links.filter(Boolean) });

  function describeConnection(id) {
    const r = connections().find((c) => c.id === id);
    if (!r || r.loading) return null;
    return { title: r.title, badge: r.badge, meta: t("외부 연동", "Integrations"), summary: r.summary, facts: r.facts || [], sections: [...(r.sections || []), window.fdaiFirewallNeeds?.(id)].filter(Boolean), next: next(r.step, [...(r.extra || []), ...r.links]), refs: r.refs || [] };
  }

  function describeWebhook(id) {
    const w = webhookList().find((x) => low(x.id) === id);
    if (!w) return null;
    const s = sending(low(w.provider));
    return {
      title: webhookName(w), badge: blocked(s) ? sendingState(s) : { text: t("등록됨", "Registered"), tone: "neutral" }, meta: t("추가 알림 웹훅", "Extra alert webhook"),
      summary: blocked(s) ? say(s.cause.summary) : t("운영 알림을 이 주소로 보냅니다. 주소의 비밀 부분은 가려서 보여 줍니다.", "Sends operations alerts to this address. The secret part of the address is hidden."),
      facts: [[t("등록한 곳", "Registered in"), webhookSource(w)], [t("주소", "Address"), w.url_masked, t("알 수 없음", "unknown")], ...sendingFacts(s)],
      next: next(blocked(s) ? say(s.cause.next) : "", [goTo("channels", t("웹훅 설정", "Webhook settings"), "slAuxNotificationsGroup"), history()]),
      refs: [[t("웹훅 ID", "Webhook ID"), w.id], [t("환경 변수 이름", "Variable name"), w.env_var_name]],
    };
  }

  function describeChannel(kind) {
    const s = channels().find((c) => c.kind === kind);
    if (!s) return null;
    const settings = ["teams", "slack", "telegram"].includes(kind) ? channelTab(kind, t(`${channelName(kind)} 설정`, `${channelName(kind)} settings`)) : kind === "email" ? goTo("mail", t("메일 설정", "Mail settings"), "slGraphMailCard") : goTo("channels", t("웹훅 설정", "Webhook settings"), "slAuxNotificationsGroup");
    const good = s.items.find(isSent);
    return {
      title: t(`${channelName(kind)} 전송`, `Alerts to ${channelName(kind)}`), badge: sendingState(s), meta: t("전송 이력", "Sent alerts"),
      summary: blocked(s) ? say(s.cause.summary) : s.items.length ? t("이 채널로 알림이 전달되고 있습니다.", "Alerts arrive in this channel.") : t("이 채널로 보낸 알림이 아직 없습니다.", "No alert was sent to this channel yet."),
      facts: [
        ...sendingFacts(s),
        [t("마지막으로 전달된 때", "Last one delivered"), good ? P.when(good.created_at) : "", t("최근 기록에 없음", "none in the recent records")],
        [t("응답 시간 (느린 5% 기준)", "Response time (95th percentile)"), P.duration(s.slow), t("재지 않음", "not measured")],
        [t("두 번 갔을 수 있는 알림", "Possibly sent twice"), s.items.length ? t(`${num(s.twice)}건`, num(s.twice)) : "", t("기록 없음", "no records")],
        [t("자동 전송", "Automatic sending"), !s.breaker ? "" : s.paused ? t("실패가 이어져 잠시 멈춤", "Paused after repeated failures") : t("켜짐", "On"), t("기록 없음", "no records")],
      ],
      next: next(blocked(s) ? say(s.cause.next) : "", [settings]),
      refs: s.breaker ? [[t("멈춘 이유", "Reason"), s.breaker.reason], [t("상태가 바뀐 때", "Changed"), P.when(s.breaker.updated_at)]] : [],
    };
  }

  function describeDelivery(id) {
    const r = list(data("delivery")?.items).find((x) => low(x.delivery_id) === id);
    if (!r) return null;
    const text = window.fdaiSettingsFacts.deliveryText(r);
    const alert = String(r.conversation_id || "").match(/^alert:(.+)$/)?.[1];
    const bad = isFailed(r);
    return {
      title: `${channelName(r.channel_kind)} ${alertName(r)}`, badge: { text: say(text.state), tone: text.tone }, meta: P.when(r.created_at), summary: say(text.summary),
      facts: [[t("보낸 시각", "Sent"), P.when(r.created_at)], [t("걸린 시간", "Time taken"), P.duration(tookMs(r)), t("재지 않음", "not measured")], [t("보낸 횟수", "Attempts"), r.attempt_count ? t(`${num(r.attempt_count)}번`, num(r.attempt_count)) : ""], [t("두 번 갔을 수 있음", "Possibly sent twice"), r.duplicate_risk ? t("예", "Yes") : t("아니요", "No")]],
      next: next(say(text.next), [goTo("delivery", t("이 채널의 다른 알림", "Other alerts"), "slDelivListCard"), bad ? goTo("status", t("연결 상태", "Connections")) : null]),
      refs: [[t("전송 ID", "Delivery ID"), r.delivery_id], [alert ? t("경보 ID", "Alert ID") : t("대화 ID", "Conversation ID"), alert || r.conversation_id], [t("오류 코드", "Error code"), r.last_error_code], [t("HTTP 응답", "HTTP status"), r.http_status], [t("오류 내용", "Error text"), r.error_detail]],
    };
  }

  function describe(itemId) {
    const id = low(itemId);
    if (id.startsWith("deliv:")) return describeDelivery(id.slice(6));
    if (id.startsWith("integration:webhook:")) return integrations() ? describeWebhook(id.slice(20)) : null;
    if (id.startsWith("integration:delivery:")) return data("delivery") ? describeChannel(id.slice(21)) : null;
    return integrations() ? describeConnection(id === "integration:a1-teams-approval" ? "integration:teams" : id) : null;
  }
  function openItem(id, trigger) {
    const view = describe(id);
    if (view) page().drawer.open({ id, ...view }, trigger);
  }

  P.integrations = { channelName, alertName, tookMs, isSent, isFailed, webhookName, webhookSource, named, icon, el };
  P.screen("settings-integrations", { sources: ["integrations", "delivery", "intake", "mail-sign-in", "graph-mail", "mcp", "alert-desks"], draw, describe });
})();
