// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

  // An answer leaves the chat: as a Word or PowerPoint file, by mail, or as a message in Teams. The server
  // takes the words from its own record, so this page only says which answer, in which form and to whom.

  const SEND_TROUBLE = {
    invalid_recipients: ["받는 사람의 메일 주소를 확인해 주세요. 한 번에 열 명까지 보냅니다.", "Check the addresses. An answer goes to up to ten people at once."],
    invalid_note: ["전할 말은 500자 안으로 적어 주세요.", "Write a note of up to 500 characters."],
    answer_not_found: ["저장된 대화에서 이 답변을 찾지 못했습니다.", "This answer is not in the stored conversation."],
    mail_not_configured: ["메일을 보낼 계정이 연결되지 않았습니다.", "No account for sending mail is connected."],
    teams_not_configured: ["Teams 채널이 연결되지 않았습니다.", "No Teams channel is connected."],
    mail_not_sent: ["메일 서버가 보내지 못했습니다. 연동 설정에서 시험 메일을 보내 확인해 주세요.", "The mail server could not send it. Send a test mail in the integration settings."],
    teams_refused: ["Teams가 메시지를 받지 않았습니다. 연동 설정에서 시험 메시지를 보내 확인해 주세요.", "Teams did not take the message. Send a test message in the integration settings."],
    teams_not_reached: ["Teams에 연결하지 못했습니다. 방화벽에서 막혔는지 확인해 주세요.", "Teams could not be reached. Check whether a firewall blocks it."],
    db_writes_disabled: ["이 콘솔은 저장이 꺼져 있어 보낼 수 없습니다.", "Saving is switched off in this Console, so nothing can be sent."],
  };
  const deliveryTrouble = (status, code) => (SEND_TROUBLE[code] ? tUi(...SEND_TROUBLE[code])
    : status === 401 ? tUi("로그인이 끝났습니다. 다시 로그인해 주세요.", "Your sign-in has ended. Please sign in again.")
      : status === 403 ? tUi("이 작업을 할 권한이 없습니다.", "You do not have permission for this.")
        : tUi("보내지 못했습니다. 잠시 후 다시 시도해 주세요.", "It was not sent. Please try again in a moment."));
  const tell = (text) => (window.fdaiToast || window.fdaiShowToast)?.(text);

  /** Fetches a file first, so that a refusal becomes a sentence and no page of its own. */
  async function saveAnswerFile(url, name) {
    const res = await fetch(url).catch(() => null);
    if (!res || !res.ok) {
      const data = res && await res.json().catch(() => null);
      tell(data && SEND_TROUBLE[data.error] ? deliveryTrouble(res.status, data.error) : tUi("파일을 만들지 못했습니다. 잠시 후 다시 시도해 주세요.", "The file was not made. Please try again in a moment."));
      return false;
    }
    const link = el("a", { href: URL.createObjectURL(await res.blob()), download: name });
    document.body.append(link);
    link.click();
    link.remove();
    window.setTimeout(() => URL.revokeObjectURL(link.href), 60000);
    return true;
  }

  const fileNameOf = (question) => String(question || "FDAI").split("\n")[0].replace(/[\\/:*?"<>|]+/g, " ").trim().slice(0, 60) || "FDAI";

  /** The entries of the menu, and the place where the form opens. */
  function buildAnswerDelivery(o) {
    const session = sanitizeEngineSessionId(o.sessionId);
    const isEn = Boolean(window.fdaiV1I18n?.isEn?.());
    const base = `/api/v1/chat/sessions/${encodeURIComponent(session || "")}/turns/${Number(o.turnIndex) || 0}`;
    const place = el("div", { className: "ed-send-place" });
    if (!session || session === "active" || !String(o.answer || "").trim()) return { items: [], place };
    const item = (label, name, run) => {
      const btn = el("button", { type: "button", className: "chat-ghost-action", "data-answer-delivery": name, "data-menu-close": "" }, label);
      btn.addEventListener("click", run);
      return btn;
    };
    const file = (format) => saveAnswerFile(`${base}/file?format=${format}&lang=${isEn ? "en" : "ko"}`, `${fileNameOf(o.userText)}.${format}`);
    return {
      items: [
        item(tUi("Word로 내려받기", "Download for Word"), "docx", () => file("docx")),
        item(tUi("PowerPoint로 내려받기", "Download for PowerPoint"), "pptx", () => file("pptx")),
        item(tUi("메일이나 Teams로 보내기", "Send by mail or Teams"), "send", () => openSendForm(place, base, isEn)),
        item(tUi("외부 서비스에 올리기", "Post to another service"), "outside", () => openOutsideForm(place, base, session)),
      ],
      place,
    };
  }

  async function openSendForm(place, base, isEn) {
    if (place.querySelector("[data-answer-send]")) return place.querySelector("input, button").focus();
    const close = el("button", { type: "button", className: "ed-link-btn" }, tUi("닫기", "Close"));
    const body = el("div", { className: "ed-send-body" }, [el("p", { className: "ed-proposal-note" }, tUi("보낼 곳을 확인하고 있습니다.", "Looking where it can go."))]);
    const form = el("section", { className: "ed-proposal ed-send", "data-answer-send": "", "aria-label": tUi("답변 보내기", "Send the answer") }, [
      el("div", { className: "ed-proposal-head" }, [el("span", { className: "ed-proposal-title" }, tUi("답변 보내기", "Send the answer")), close]), body,
    ]);
    close.addEventListener("click", () => place.replaceChildren());
    place.replaceChildren(form);
    form.scrollIntoView({ block: "nearest" });
    const res = await fetch("/api/v1/chat/answer-channels").catch(() => null);
    const ways = res && res.ok ? await res.json().catch(() => null) : null;
    const line = (text) => el("p", { className: "ed-proposal-note" }, text);
    if (!ways) return body.replaceChildren(line(deliveryTrouble(res ? res.status : 0)));
    if (!ways.can_send) return body.replaceChildren(line(tUi("답변을 보내려면 운영자 이상의 역할이 필요합니다. 파일로 내려받는 것은 할 수 있습니다.", "Sending an answer needs at least the operator role. You can still download it as a file.")));
    if (!ways.mail && !ways.teams) {
      return body.replaceChildren(line(tUi("메일 계정도 Teams 채널도 연결되지 않았습니다.", "Neither a mail account nor a Teams channel is connected.")),
        el("a", { className: "ed-link-btn is-primary", href: "/settings/integrations" }, tUi("연동 설정 열기", "Open the integration settings")));
    }

    const id = `answerSend${Date.now().toString(36)}`;
    const pick = (value, label, isOn) => el("label", { className: "ed-send-way" }, [
      el("input", { type: "radio", name: id, value, checked: isOn, disabled: !ways[value] }), el("span", null, label),
    ]);
    const to = el("input", { type: "text", className: "cs-input", id: `${id}To`, autocomplete: "off", spellcheck: "false", "data-person-search": "mails", "data-person-kind": "person", placeholder: tUi("이름이나 메일 주소, 여러 명은 쉼표로", "Name or address, several with commas") });
    const format = el("select", { className: "cs-select" }, [["", tUi("붙이지 않음", "None")], ["docx", "Word"], ["pptx", "PowerPoint"]].map(([value, label]) => el("option", { value }, label)));
    const note = el("input", { type: "text", className: "cs-input", maxLength: 500, placeholder: tUi("적지 않아도 됩니다", "Optional") });
    const field = (label, node) => el("label", { className: "ed-send-field" }, [el("span", null, label), node]);
    const mailFields = el("div", { className: "ed-send-fields" }, [field(tUi("받는 사람", "To"), to), field(tUi("파일로도 붙이기", "Attach as a file"), format)]);
    const hint = line("");
    const trouble = el("p", { className: "ed-send-error", role: "alert" });
    const send = el("button", { type: "button", className: "ed-link-btn is-primary" }, "");
    const way = () => form.querySelector(`input[name="${id}"]:checked`)?.value;
    const show = () => {
      const isMail = way() === "mail";
      mailFields.hidden = !isMail;
      send.textContent = isMail ? tUi("메일 보내기", "Send the mail") : tUi("Teams로 보내기", "Send to Teams");
      hint.textContent = isMail
        ? tUi(`보내는 계정: ${ways.sender || "연결된 계정"}. 질문과 답변이 그대로 들어갑니다.`, `From: ${ways.sender || "the connected account"}. It holds the question and the answer as they are.`)
        : tUi("알림을 받는 Teams 채널의 모든 사람이 질문과 답변을 봅니다.", "Everyone in the Teams channel for alerts sees the question and the answer.");
    };
    body.replaceChildren(
      el("div", { className: "ed-send-ways", role: "radiogroup", "aria-label": tUi("보낼 곳", "Where to") }, [
        pick("mail", ways.mail ? tUi("메일", "Mail") : tUi("메일 (연결되지 않음)", "Mail (not connected)"), ways.mail),
        pick("teams", ways.teams ? "Teams" : tUi("Teams (연결되지 않음)", "Teams (not connected)"), !ways.mail),
      ]),
      mailFields, field(tUi("전할 말", "Note"), note), hint, trouble,
      el("div", { className: "ed-proposal-foot" }, [el("div", { className: "ed-proposal-actions" }, [send])]),
    );
    form.addEventListener("change", show);
    form.addEventListener("input", () => { trouble.textContent = ""; });
    window.fdaiPeoplePicker?.mount(to);
    show();
    (ways.mail ? to : send).focus({ preventScroll: true });
    form.scrollIntoView({ block: "nearest" });
    send.addEventListener("click", async () => {
      if (send.disabled) return;
      const ask = { to: way(), note: note.value, lang: isEn ? "en" : "ko" };
      if (ask.to === "mail") {
        ask.recipients = to.value.split(/[,;\s]+/).filter(Boolean);
        ask.format = format.value;
        if (!ask.recipients.length || ask.recipients.some((one) => !/^[^\s@]+@[^\s@]+\.[^\s@]+$/.test(one))) {
          trouble.textContent = deliveryTrouble(0, "invalid_recipients");
          return to.focus();
        }
      }
      send.disabled = true;
      send.textContent = tUi("보내는 중", "Sending");
      const answer = await fetch(`${base}/send`, { method: "POST", headers: { "Content-Type": "application/json", Accept: "application/json" }, body: JSON.stringify(ask) }).catch(() => null);
      const data = answer && await answer.json().catch(() => null);
      if (answer && answer.ok && data?.sent) {
        place.replaceChildren();
        tell(ask.to === "mail" ? tUi(`${ask.recipients.length}명에게 메일로 보냈습니다.`, `Sent by mail to ${ask.recipients.length}.`) : tUi("Teams로 보냈습니다.", "Sent to Teams."));
        return;
      }
      send.disabled = false;
      show();
      trouble.textContent = deliveryTrouble(answer ? answer.status : 0, data?.error);
    });
  }

