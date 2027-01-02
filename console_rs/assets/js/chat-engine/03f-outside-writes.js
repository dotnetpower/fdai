// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

  // An answer becomes an entry in a connected service, such as an issue in GitHub. The server fills the form
  // from its own record, a person reads and changes it, and one press posts it once.

  /** The page of the new entry, which stands at another host. */
  function outsideHref(raw) {
    try {
      const url = new URL(String(raw || ""));
      return url.protocol === "https:" && !url.username && !url.password ? url.href : "";
    } catch (_e) {
      return "";
    }
  }

  const FORM_PROBLEMS = ["input_missing", "invalid_input", "holds_a_secret", "unknown_input", "busy"];
  const mayPostAgain = (code) => FORM_PROBLEMS.includes(code);

  function outsideTrouble(status, data, form) {
    const code = String((data && data.error) || "");
    const name = (data && data.name) || tUi("그 서비스", "that service");
    const field = (form.fields || []).find((f) => f.key === `arguments.${(data && data.input) || ""}`);
    const label = field ? tUi(field.label_ko, field.label_en) : "";
    const said = data && data.words ? ` (${data.words})` : "";
    const known = {
      input_missing: [`'${label}' 값을 넣어 주세요.`, `Enter a value for "${label}".`],
      invalid_input: [`'${label}' 값을 확인해 주세요.`, `Check the value of "${label}".`],
      holds_a_secret: [`'${label}'에 비밀번호나 키처럼 보이는 값이 있어 보내지 않았습니다. 지우고 다시 눌러 주세요.`, `"${label}" holds something that looks like a password or a key, so nothing was sent. Remove it and press again.`],
      busy: ["다른 요청을 처리하고 있습니다. 잠시 후 다시 눌러 주세요.", "Another request is being handled. Press again in a moment."],
      outcome_unknown: [`${name}에서 답이 오지 않아 올라갔는지 알 수 없습니다. 두 번 올라가지 않도록 먼저 ${name}에서 확인해 주세요.`, `No answer came back from ${name}, so it is not known whether the entry is there. Look there first, so that it is not posted twice.`],
      already_sent: ["이미 보낸 양식입니다. 다시 올리려면 새로 열어 주세요.", "This form was already sent. Open a new one to post again."],
      service_refused: [`${name}에서 받지 않았습니다${said}. 올라간 것은 없습니다.`, `${name} did not take it${said}. Nothing was posted.`],
      server_refused: ["그 서비스가 이 값을 받지 않았습니다. 올라간 것은 없습니다.", "The service did not take these values. Nothing was posted."],
      not_allowed: ["연결에 쓰는 토큰에 쓰기 권한이 없습니다. 소유자가 연동 설정에서 토큰을 바꿔야 합니다.", "The token of this connection may not write. An Owner has to replace it in the integration settings."],
      tool_changed: ["서버가 이 도구를 바꿔서 꺼졌습니다. 소유자가 연동 설정에서 확인하고 다시 골라야 합니다.", "The server changed this tool, so it is off. An Owner has to look at it and pick it again in the integration settings."],
      not_connected: ["이 연결은 꺼졌거나 삭제되었습니다.", "This connection was switched off or removed."],
      not_recorded: ["보낸 기록을 남길 수 없어 보내지 않았습니다.", "The record of this could not be written, so nothing was sent."],
      db_writes_disabled: ["이 콘솔은 저장이 꺼져 있어 보낼 수 없습니다.", "Saving is switched off in this Console, so nothing can be sent."],
      token_needed: ["토큰이 없거나 만료되었습니다. 소유자가 연동 설정에서 새로 넣어야 합니다.", "The token is missing or expired. An Owner has to enter a new one in the integration settings."],
      too_many_requests: ["그 서비스가 요청이 많다고 거절했습니다. 몇 분 뒤 새로 열어 주세요.", "The service refused because of too many requests. Open a new form in a few minutes."],
    };
    known.repository_may_not_write = [`저장된 토큰에 ${name}에 쓰는 권한이 없습니다. 올라간 것은 없습니다. 소유자가 실행 환경 설정에서 토큰을 바꿔야 합니다.`, `The saved token may not write to ${name}, and nothing was posted. An Owner has to replace it in the environment settings.`];
    known.repository_token_missing = ["저장소 토큰이 저장되어 있지 않습니다. 소유자가 실행 환경 설정에서 넣어야 합니다.", "No repository token is saved. An Owner has to enter one in the environment settings."];
    known.repository_no_access = known.repository_may_not_write;
    known.token_rejected = known.token_needed;
    known.tool_gone = known.tool_changed;
    if (known[code]) return tUi(...known[code]);
    if (status === 401) return tUi("로그인이 끝났습니다. 다시 로그인해 주세요.", "Your sign-in has ended. Please sign in again.");
    if (status === 403) return tUi("올리려면 운영자 이상의 역할이 필요합니다.", "Posting needs at least the operator role.");
    return tUi("연결하지 못해 보내지 않았습니다. 연동 설정에서 연결을 확인해 주세요.", "It could not be reached, so nothing was sent. Check the connection in the integration settings.");
  }

  /** Opens the forms of the connected services for one stored answer. */
  async function openOutsideForm(place, base, sessionId) {
    const close = el("button", { type: "button", className: "ed-link-btn" }, tUi("닫기", "Close"));
    const line = (text) => el("p", { className: "ed-proposal-note" }, text);
    const body = el("div", { className: "ed-send-body" }, [line(tUi("연결된 서비스를 확인하고 있습니다.", "Looking at the connected services."))]);
    const box = el("section", { className: "ed-proposal ed-send", "data-outside-form": "", "aria-label": tUi("외부 서비스에 올리기", "Post to another service") }, [
      el("div", { className: "ed-proposal-head" }, [el("span", { className: "ed-proposal-title" }, tUi("외부 서비스에 올리기", "Post to another service")), close]), body,
    ]);
    close.addEventListener("click", () => place.replaceChildren());
    place.replaceChildren(box);
    box.scrollIntoView({ block: "nearest" });
    const res = await fetch(`${base}/outside-forms`).catch(() => null);
    const found = res && res.ok ? await res.json().catch(() => null) : null;
    const settings = () => el("a", { className: "ed-link-btn is-primary", href: "/settings/integrations#slMcpList" }, tUi("연동 설정 열기", "Open the integration settings"));
    if (!found) return body.replaceChildren(line(tUi("저장된 대화에서 이 답변을 찾지 못했습니다.", "This answer is not in the stored conversation.")));
    if (!found.can_send) return body.replaceChildren(line(tUi("올리려면 운영자 이상의 역할이 필요합니다.", "Posting needs at least the operator role.")));
    const broken = (found.problems || []).map((p) => line(p.code === "tool_changed"
      ? tUi(`${p.name}: 서버가 도구를 바꿔서 꺼졌습니다. 소유자가 확인하고 다시 골라야 합니다.`, `${p.name}: the server changed the tool, so it is off. An Owner has to pick it again.`)
      : p.code === "repository_no_access" || p.code === "repository_token_missing" ? tUi(`${p.name}: 저장된 토큰이 없거나 권한이 모자랍니다. 소유자가 실행 환경 설정에서 바꿔야 합니다.`, `${p.name}: the saved token is missing or lacks the right. An Owner has to replace it in the environment settings.`)
      : tUi(`${p.name}: 지금 연결되지 않습니다.`, `${p.name}: it cannot be reached just now.`)));
    if (!found.forms.length) {
      return body.replaceChildren(...(broken.length ? broken : [line(tUi("이 답변을 GitHub 이슈, Azure DevOps 작업 항목, Jira 티켓으로 올리려면, 소유자가 연결한 저장소에서 이슈 올리기를 켜거나, 연동 설정의 외부 도구에서 쓰기 도구를 골라야 합니다.", "To post this answer as a GitHub issue, an Azure DevOps work item or a Jira ticket, an Owner has to switch on posting issues at a connected repository, or pick a tool for writing under outside tools in the integration settings."))]), el("div", { className: "ed-proposal-actions" }, [settings(), el("a", { className: "ed-link-btn", href: "/governance/repositories" }, tUi("코드 저장소 열기", "Open the code repositories"))]));
    }
    const slot = el("div", { className: "ed-outside-slot" });
    const show = (at) => {
      const card = buildOrderCard(found.forms[at], { sessionId });
      slot.replaceChildren(...(card ? [card] : []));
    };
    const parts = [...broken, slot];
    if (found.forms.length > 1) {
      const pick = el("select", { className: "cs-select" }, found.forms.map((f, at) => el("option", { value: String(at) }, tUi(f.title_ko, f.title_en))));
      pick.addEventListener("change", () => show(Number(pick.value)));
      parts.unshift(el("label", { className: "ed-send-field" }, [el("span", null, tUi("올릴 곳", "Where to")), pick]));
    }
    body.replaceChildren(...parts);
    show(0);
    // The list follows its own end once more when it grows, so the box is brought into sight after that.
    window.setTimeout(() => box.scrollIntoView({ block: box.offsetHeight > window.innerHeight * 0.6 ? "start" : "nearest" }), 60);
    (box.querySelector(":is(input, select):invalid") || box.querySelector("button[type=submit]"))?.focus({ preventScroll: true });
  }
