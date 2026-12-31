// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

    // Telegram on the integrations screen: save the bot token, connect the chat, send a test message.
    const TELEGRAM_API = "/api/v1/settings/integrations/a1-channel/telegram-";
    const TELEGRAM_LOOK_EVERY_MS = 2000;
    const TELEGRAM_LOOK_FOR_MS = 10 * 60 * 1000;
    // The links to Telegram carry this code. A chat that comes back with it was opened from this very page.
    // It is used once, so that choosing another chat later does not bring the same one back.
    const newTelegramCode = () => Array.from(window.crypto.getRandomValues(new Uint8Array(16)), (b) => b.toString(16).padStart(2, "0")).join("");
    let telegramCode = newTelegramCode();
    let telegramOpenStep = 0; // the step that the person opened, 0 for the one that is due
    let telegramBotName = "";
    let telegramLooking = false;
    let telegramConnecting = false;
    let telegramLookUntil = 0;
    let telegramLookTimer = 0;
    const telegramSeen = new Map();
    const tgEl = (id) => document.getElementById(`slA1Telegram${id}`);
    const tgShow = (id, on) => { const node = tgEl(id); if (node) node.hidden = !on; };
    const tgSay = (id, text, tone = "") => {
      const node = tgEl(id);
      if (!node) return;
      if (node.textContent !== text) node.textContent = text;
      node.dataset.tone = tone;
    };

    function telegramProblem(res) {
      const known = {
        telegram_token_missing: ["먼저 봇 토큰을 저장하세요.", "First save the bot token."],
        telegram_not_configured: ["먼저 봇 토큰을 저장하고 채팅을 고르세요.", "First save the bot token and choose a chat."],
        telegram_token_invalid: ["봇 토큰의 형식이 아닙니다. BotFather가 보낸 123456789:AA… 모양의 글자를 모두 붙여넣으세요.", "This is not a bot token. Paste everything BotFather sent, which looks like 123456789:AA…"],
        telegram_chat_invalid: ["채팅 ID의 형식이 아닙니다. -1001234567890이나 @채널이름처럼 생겼습니다.", "This is not a chat ID. It looks like -1001234567890 or @channelname."],
        telegram_token_rejected: ["Telegram이 봇 토큰을 받아들이지 않습니다. BotFather에서 토큰을 확인해 다시 저장하세요.", "Telegram does not accept the bot token. Check it in BotFather and save it again."],
        telegram_chat_not_found: ["봇이 이 채팅을 찾지 못합니다. 봇에게 먼저 말을 걸거나 그룹에 봇을 추가하세요.", "The bot cannot find this chat. Write to the bot first, or add it to the group."],
        telegram_chat_forbidden: ["봇이 이 채팅에 글을 쓸 수 없습니다. 봇을 그룹에 다시 추가하고, 채널이면 관리자로 지정하세요.", "The bot may not write in this chat. Add it to the group again, or make it an administrator of the channel."],
        telegram_chat_moved: ["그룹의 채팅 ID가 바뀌었습니다. 채팅을 다시 고르세요.", "The chat ID of the group has changed. Choose the chat again."],
        telegram_unreachable: ["Telegram에 연결하지 못했습니다. 다시 해도 같으면 방화벽에서 api.telegram.org를 허용했는지 확인하세요.", "Telegram could not be reached. If this stays, check that the firewall allows api.telegram.org."],
        telegram_timeout: ["Telegram이 제시간에 답하지 않았습니다. 다시 해도 같으면 방화벽에서 api.telegram.org를 허용했는지 확인하세요.", "Telegram did not answer in time. If this stays, check that the firewall allows api.telegram.org."],
        http_409: ["이 봇을 다른 프로그램이 쓰고 있어 채팅을 찾지 못합니다. FDAI만 쓰는 봇을 새로 만들거나 채팅 ID를 직접 입력하세요.", "Another program uses this bot, so its chats cannot be listed. Create a bot only for FDAI, or enter the chat ID yourself."],
        http_429: ["요청이 많아 Telegram이 거절했습니다. 잠시 후 다시 시도해 주세요.", "Telegram refused because of too many requests. Try again in a moment."],
      }[String(res.data?.error_code || res.data?.error || "")];
      return known ? tx(...known) : res.data?.message || tx("연결 상태를 확인한 뒤 다시 하세요.", "Check the connection and try again.");
    }

    const TELEGRAM_QUESTIONS = {
      on: () => [tx("이 채팅에서 물으면 FDAI가 답합니다", "Ask in this chat and FDAI answers"), "good"],
      starting: () => [tx("받을 준비를 하는 중입니다", "Getting ready"), ""],
      operator_offline: () => [tx("FDAI 운영 서비스(operator-service)가 꺼져 있어 답하지 못합니다", "The FDAI operator service (operator-service) is off, so there are no answers"), "bad"],
      group: () => [tx("그룹에서는 받지 않습니다. 질문하려면 내 채팅을 연결하세요.", "Not in a group. To ask questions, connect your own chat."), ""],
    };

    /** The links need the name of the bot, which comes with the first answer. */
    function showTelegramBot(name) {
      if (name) telegramBotName = name;
      [["OpenBot", "start"], ["AddToGroup", "startgroup"]].forEach(([id, how]) => {
        const node = tgEl(id);
        if (!node) return;
        if (telegramBotName) node.href = `https://t.me/${telegramBotName}?${how}=${telegramCode}`;
        else node.removeAttribute("href");
      });
    }

    function renderTelegramState(a1) {
      const tg = a1?.telegram || {};
      const hasToken = Boolean(tg.bot_token_configured);
      const ready = Boolean(tg.ready);
      showTelegramBot(tg.bot_user_name || "");
      const bot = telegramBotName ? `@${telegramBotName}` : tg.bot_token_masked || "";
      const chat = tg.chat_name || tg.chat_id || "";

      tgSay("SummaryHeadline", tx(`${chat} 채팅에 연결됨 (봇 ${bot})`, `Connected to the chat ${chat} (bot ${bot})`));
      const [questions, tone] = (TELEGRAM_QUESTIONS[tg.questions] || (() => [telegramProblem({ data: { error_code: tg.questions_problem } }), "bad"]))();
      tgSay("SummaryQuestions", questions, tone);
      tgSay("SummaryAlerts", tg.alerts_enabled
        ? tx("심각과 높음 등급을 이 채팅으로 보냅니다", "Critical and high alerts go to this chat")
        : tx("이 컴퓨터에서는 보내지 않습니다. Azure에 설치한 FDAI만 보냅니다.", "Not sent from this computer. Only an FDAI installed in Azure sends them."));

      const summary = ready && !telegramOpenStep;
      tgShow("ConnectedSummary", summary);
      tgShow("WizardWrap", !summary);
      tgShow("BackRow", ready && telegramOpenStep > 0);
      const open = telegramOpenStep || (hasToken ? 2 : 1);
      [[1, hasToken, bot], [2, ready, chat]].forEach(([step, done, value]) => {
        const isOpen = open === step;
        document.querySelector(`[data-telegram-step-panel="${step}"]`).hidden = !isOpen;
        document.querySelector(`[data-telegram-open="${step}"]`).hidden = isOpen || !done;
        const mark = document.querySelector(`[data-telegram-mark="${step}"]`);
        mark.textContent = done && !isOpen ? "✓" : String(step);
        mark.closest(".sl-tg-step").classList.toggle("is-waiting", !isOpen && !done);
        tgSay(`Step${step}Value`, done && !isOpen ? value : "");
      });
      watchTelegramChats();
    }

    /** Shows a new answer on this tab. */
    function takeTelegramAnswer(a1) {
      if (!a1) return;
      renderA1BidirectionalState(a1, { preferredTab: "telegram" });
    }

    async function saveTelegram(body, noteId) {
      const res = await callSettingsApi(`${TELEGRAM_API}config`, "POST", body);
      if (!res.ok) {
        tgSay(noteId, tx(`저장하지 못했습니다. ${telegramProblem(res)}`, `Not saved. ${telegramProblem(res)}`), "bad");
        return false;
      }
      tgSay(noteId, "");
      return res.data?.a1_bidirectional || {};
    }

    const TELEGRAM_KINDS = { private: () => tx("개인 채팅", "Private chat"), group: () => tx("그룹", "Group"), supergroup: () => tx("그룹", "Group"), channel: () => tx("채널", "Channel") };

    function drawTelegramChats() {
      const box = tgEl("ChatList");
      const chats = [...telegramSeen.values()];
      const current = latestA1Bidirectional?.telegram?.chat_id;
      const drawn = JSON.stringify([chats, current, document.documentElement.lang]);
      if (!box || box.dataset.drawn === drawn) return; // keeps the focus on the button
      box.dataset.drawn = drawn;
      box.replaceChildren(...chats.map((chat) => {
        const el = window.fdaiPeoplePanels.el;
        const name = chat.name || chat.id;
        const btn = el("button", "cs-btn cs-btn-sm cs-btn-accent", tx("연결", "Connect"));
        btn.type = "button";
        btn.setAttribute("data-action-risk", "write");
        btn.setAttribute("aria-label", tx(`${name} 채팅 연결`, `Connect the chat ${name}`));
        btn.addEventListener("click", () => runWithSubmitLock(btn, () => connectTelegramChat(chat.id, chat.name || "")));
        const end = chat.id === current ? el("small", "", tx("지금 연결됨", "Connected now")) : btn;
        return el("div", "sl-tg-chat", el("div", "sl-two-line", el("strong", "", name), el("small", "", (TELEGRAM_KINDS[chat.kind] || (() => ""))())), end);
      }));
    }

    const telegramStepTwoIsOpen = () => !document.hidden && Boolean(document.querySelector('#slA1TelegramWizardWrap [data-telegram-step-panel="2"]')?.getClientRects().length);

    /** Looks for the chat by itself while the person is in Telegram, so nobody has to press anything here. */
    function watchTelegramChats(restart) {
      if (restart) telegramLookUntil = 0;
      window.clearTimeout(telegramLookTimer);
      if (!latestA1Bidirectional?.telegram?.bot_token_configured || !telegramStepTwoIsOpen()) return;
      if (!telegramLookUntil) telegramLookUntil = Date.now() + TELEGRAM_LOOK_FOR_MS;
      const waiting = Date.now() < telegramLookUntil;
      tgShow("FindChatsBtn", !waiting);
      if (waiting) {
        findTelegramChats();
        return;
      }
      tgShow("Waiting", false);
      tgSay("ChatFeedback", tx("더 기다리지 않습니다. Telegram에서 시작을 눌렀다면 채팅 찾기를 누르세요.", "No longer waiting. If you pressed Start in Telegram, press Find chats."));
    }

    async function findTelegramChats() {
      if (telegramLooking || telegramConnecting) return;
      telegramLooking = true;
      let res;
      try {
        res = await callSettingsApi(`${TELEGRAM_API}chats`, "POST", {});
      } finally {
        telegramLooking = false;
      }
      if (telegramConnecting) return;
      showTelegramBot(res.data?.bot_user_name || "");
      // A slow network and a second reader that is just leaving are tried again. Anything else needs the person.
      const again = res.ok || ["telegram_timeout", "telegram_unreachable", "http_429", "http_409"].includes(String(res.data?.error_code || ""));
      if (res.ok) {
        const chats = Array.isArray(res.data?.chats) ? res.data.chats : [];
        chats.forEach((chat) => telegramSeen.set(chat.id, chat));
        const mine = chats.find((chat) => chat.code === telegramCode);
        if (mine && telegramStepTwoIsOpen()) {
          await connectTelegramChat(mine.id, mine.name || "");
          if (!telegramOpenStep) return;
        }
        drawTelegramChats();
        if (tgEl("ChatFeedback").dataset.tone !== "bad" || !mine) {
          tgSay("ChatFeedback", telegramSeen.size
            ? tx("목록에서 고르거나, 다른 채팅을 열고 시작을 누르세요.", "Choose from the list, or open another chat and press Start.")
            : tx("하나를 골라 Telegram에서 시작을 누르세요. 그러면 자동으로 연결됩니다.", "Choose one and press Start in Telegram. It then connects by itself."));
        }
      } else {
        tgSay("ChatFeedback", telegramProblem(res), "bad");
      }
      tgShow("Waiting", again);
      tgShow("FindChatsBtn", !again);
      window.clearTimeout(telegramLookTimer);
      if (again) telegramLookTimer = window.setTimeout(watchTelegramChats, TELEGRAM_LOOK_EVERY_MS);
    }
    document.addEventListener("visibilitychange", () => watchTelegramChats(true));

    async function connectTelegramChat(id, name) {
      if (telegramConnecting) return;
      telegramConnecting = true;
      try {
        const a1 = await saveTelegram({ chat_id: id, chat_name: name }, "ChatFeedback");
        if (!a1) return;
        telegramOpenStep = 0;
        telegramCode = newTelegramCode();
        takeTelegramAnswer(a1);
        await sendTelegramTest(true);
      } finally {
        telegramConnecting = false;
      }
    }

    async function sendTelegramTest(welcome) {
      tgSay("TestFeedback", tx("Telegram으로 메시지를 보내는 중입니다.", "Sending a message to Telegram."));
      const res = await callSettingsApi(`${TELEGRAM_API}send-test`, "POST", { welcome });
      window.dispatchEvent(new Event("fdai:test-alert-sent"));
      if (res.ok) tgSay("TestFeedback", tx("메시지를 보냈습니다. Telegram에서 확인하세요.", "The message is sent. Check it in Telegram."), "good");
      else tgSay("TestFeedback", tx(`메시지를 보내지 못했습니다. ${telegramProblem(res)}`, `The message was not sent. ${telegramProblem(res)}`), "bad");
      window.fdaiSettingsDelivery?.hydrate?.();
    }

    const onTelegramClick = (id, act) => {
      const btn = tgEl(id);
      btn?.addEventListener("click", () => runWithSubmitLock(btn, act));
    };
    onTelegramClick("SaveTokenBtn", async () => {
      const input = tgEl("TokenInput");
      const token = (input?.value || "").trim();
      if (!token) return tgSay("TokenFeedback", tx("봇 토큰을 입력하세요.", "Enter the bot token."), "bad");
      tgSay("TokenFeedback", tx("Telegram에서 토큰을 확인하는 중입니다.", "Checking the token with Telegram."));
      const a1 = await saveTelegram({ bot_token: token }, "TokenFeedback");
      if (!a1) return undefined;
      input.value = "";
      telegramBotName = "";
      telegramSeen.clear();
      drawTelegramChats();
      tgSay("ChatFeedback", "");
      telegramOpenStep = 2; // a new bot has to be opened again, also for the same person
      telegramLookUntil = 0;
      return takeTelegramAnswer(a1);
    });
    tgEl("TokenInput")?.addEventListener("keydown", (ev) => { if (ev.key === "Enter") tgEl("SaveTokenBtn")?.click(); });
    onTelegramClick("FindChatsBtn", () => watchTelegramChats(true));
    onTelegramClick("SaveChatBtn", async () => {
      const input = tgEl("ChatIdInput");
      const id = (input?.value || "").trim();
      if (!id) return tgSay("ChatFeedback", tx("채팅 ID를 입력하세요.", "Enter a chat ID."), "bad");
      await connectTelegramChat(id, "");
      if (!telegramOpenStep) input.value = "";
      return undefined;
    });
    onTelegramClick("SummaryTestBtn", () => sendTelegramTest(false));
    const openTelegramStep = (step) => {
      telegramOpenStep = step;
      telegramLookUntil = 0;
      ["TestFeedback", "TokenFeedback", "ChatFeedback"].forEach((id) => tgSay(id, ""));
      renderTelegramState(latestA1Bidirectional);
    };
    tgEl("SummaryManageBtn")?.addEventListener("click", () => openTelegramStep(1));
    tgEl("SummaryChatBtn")?.addEventListener("click", () => openTelegramStep(2));
    tgEl("BackBtn")?.addEventListener("click", () => openTelegramStep(0));
    document.querySelectorAll("[data-telegram-open]").forEach((btn) => btn.addEventListener("click", () => openTelegramStep(Number(btn.getAttribute("data-telegram-open")))));
    // The step can also come into sight by another tab of this screen.
    document.querySelectorAll('#slA1ProviderTabs [data-a1-provider="telegram"], [data-int-tab="channels"]').forEach((btn) => btn.addEventListener("click", () => window.setTimeout(() => watchTelegramChats(true))));

    // Alerts for several people need a group, questions need the own chat.
    document.addEventListener("fdai:connect-way", ({ detail }) => {
      if (detail.kind !== "telegram") return;
      tgShow("AddToGroup", detail.way === "oneway");
      tgShow("OpenBot", detail.way === "twoway");
    });
