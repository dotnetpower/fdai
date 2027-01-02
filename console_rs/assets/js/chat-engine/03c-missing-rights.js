// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

  // The card under an answer that could not read everything, because the identity of FDAI lacks a role. The
  // person reads it once with their own Azure sign-in, or an administrator gives the role for good.

  /* A lent sign-in is good for one question. It stays in this variable and goes out with that question only. */
  const LENT_FOR_MS = 5 * 60000;
  let lentSignIn = null;
  function takeLentSignIn(question) {
    const lent = lentSignIn;
    lentSignIn = null;
    return lent && lent.question === question && Date.now() - lent.at < LENT_FOR_MS ? lent.token : "";
  }

  /* The machines in which the person lets the shown commands run. It counts for one question, like the sign-in. */
  let insideYes = null;
  function takeAgreedInside(question) {
    const yes = insideYes;
    insideYes = null;
    return yes && yes.question === question && Date.now() - yes.at < LENT_FOR_MS ? yes.machines : null;
  }

  function buildMissingRightsCard(insight, opts) {
    const o = opts || {};
    const needs = Array.isArray(insight?.access_needs) ? insight.access_needs : [];
    const asPerson = Number(insight?.read_as_person) || 0;
    if (!needs.length && !asPerson) return null;
    const pick = (pair) => (pair ? tUi(pair.ko, pair.en) : "");
    if (!needs.length) {
      return el("p", { className: "ed-turn-note", "data-missing-rights": "used" },
        tUi("FDAI에 권한이 없는 부분은 본인의 Azure 권한으로 한 번 읽었습니다.", "What FDAI may not read was read once with your own Azure rights."));
    }
    const status = el("p", { className: "ed-order-status", role: "status", hidden: true });
    const say = (text, tone) => {
      status.hidden = false;
      status.dataset.tone = tone || "";
      status.textContent = text;
    };
    const button = (label, onClick, primary) => {
      const b = el("button", { type: "button", className: `ed-link-btn${primary ? " is-primary" : ""}` }, label);
      b.addEventListener("click", onClick);
      return b;
    };
    const withInside = (b) => { if (needs.some((need) => need.inside)) b.dataset.inside = "1"; return b; };
    const canAsk = typeof o.onQuickAsk === "function" && !!o.question;
    const inside = needs.filter((need) => need.inside);
    const askAgain = (b) => {
      if (b.dataset.inside) insideYes = { machines: inside.map(({ inside: { commands: _shown, windows: _system, ...own } }) => own), question: o.question, at: Date.now() };
      b.disabled = true;
      o.onQuickAsk(o.question);
    };

    // Opens the Microsoft sign-in. Its answer comes over a channel whose name only these two windows know.
    function lend(ev) {
      const b = ev.currentTarget;
      const name = Array.from(crypto.getRandomValues(new Uint8Array(16)), (n) => n.toString(16).padStart(2, "0")).join("");
      const channel = new BroadcastChannel(`fdai-once-${name}`);
      channel.onmessage = (event) => {
        channel.close();
        if (!event.data?.token) {
          say(String(event.data?.error || tUi("로그인하지 못했습니다. 다시 시도하세요.", "The sign-in did not work. Try again.")), "error");
          return;
        }
        lentSignIn = { token: String(event.data.token), question: o.question, at: Date.now() };
        say(tUi("본인 권한으로 다시 읽고 있습니다. 아래에 새 답변이 나옵니다.", "Reading again with your own rights. The new answer appears below."));
        askAgain(b);
      };
      const lang = uiLocale() === "en" ? "en" : "ko";
      if (window.open(`/setup/logs?item=access&once=${name}&lang=${lang}`, "fdai-once", "popup,width=560,height=720")) {
        say(tUi("열린 창에서 이 콘솔에 로그인한 계정을 고르세요.", "In the window that opened, pick the account that is signed in to this Console."));
      } else {
        channel.close();
        say(tUi("브라우저가 로그인 창을 막았습니다. 이 사이트의 팝업을 허용한 뒤 다시 누르세요.", "The browser blocked the sign-in window. Allow pop-ups for this site and try again."), "error");
      }
    }

    // Only an Owner of the Console gives a role here. Everybody else asks one of them.
    const mayGive = () => window.fdaiAccessGaps?.state?.().data?.may_change !== false;
    async function give(need, ev) {
      const gaps = window.fdaiAccessGaps;
      const trigger = ev.currentTarget;
      trigger.disabled = true;
      await gaps?.refresh();
      trigger.disabled = false;
      const row = gaps?.missing().find((r) => r.key === need.key);
      if (row && !mayGive()) {
        trigger.disabled = true;
        const sent = gaps.requestOf(row) ? "again" : await gaps.ask(row);
        if (!sent) trigger.disabled = false;
        say(sent === "again" ? tUi("이미 소유자에게 요청했습니다. 처리되면 알림으로 알려 드립니다.", "The Owners have this request already. You get a notice when it is handled.")
          : sent ? tUi("소유자에게 요청했습니다. 처리되면 알림으로 알려 드립니다.", "The request was sent to the Owners. You get a notice when it is handled.")
            : tUi("요청을 보내지 못했습니다. 다시 시도하세요.", "The request was not sent. Try again."), sent ? "" : "error");
        return;
      }
      if (row) gaps.openRow(row, trigger);
      else say(tUi("이 역할은 이미 주었거나 목록에서 빠졌습니다. 같은 질문을 다시 해 보세요.", "This role was given already or is no longer on the list. Ask the question again."));
    }

    async function copy(text, toEntra) {
      try {
        await navigator.clipboard.writeText(text);
        say(toEntra
          ? tUi("명령을 복사했습니다. Entra의 전역 관리자나 권한 있는 역할 관리자에게 보내세요.", "The command is copied. Send it to a Global Administrator or Privileged Role Administrator of Entra.")
          : tUi("명령을 복사했습니다. 이 범위의 소유자나 사용자 액세스 관리자에게 보내세요.", "The command is copied. Send it to an Owner or User Access Administrator of this scope."));
      } catch (_e) {
        say(text, "");
      }
    }

    const rows = needs.map((need) => {
      const who = (need.entra ? pick(need.account) : need.account) || (need.is_person ? tUi("이 컴퓨터에 로그인한 Azure 계정", "The Azure account on this computer") : tUi("FDAI가 쓰는 계정", "The account that FDAI uses"));
      const action = need.key
        ? button(mayGive() ? tUi("역할 주기", "Give the role") : tUi("소유자에게 요청", "Ask an Owner"), (ev) => give(need, ev))
        : need.only_lent ? null
        : need.settling ? el("span", { className: "ed-right-state" }, tUi("역할 있음, 적용 대기 중", "Role given, not active yet"))
        : button(tUi("요청 명령 복사", "Copy the command"), () => copy(need.command, need.entra));
      return el("li", { className: "ed-right" }, [
        el("div", { className: "ed-right-words", "data-i18n-skip": "" }, [
          el("strong", {}, pick(need.effect)),
          el("span", {}, need.inside ? [pick(need.place), need.inside.pod ? `${tUi("파드", "pod")} ${need.inside.pod}` : "", need.inside.look === "reach" ? `${need.inside.host}:${need.inside.port}` : need.inside.service].filter(Boolean).join(" · ") : `${need.role} · ${pick(need.place)} · ${who}`),
          need.inside ? el("details", { className: "ed-right-commands" }, [el("summary", {}, tUi("실행할 명령 보기", "Show the commands")), el("pre", { "data-raw": "", tabindex: "0" }, String(need.inside.commands || ""))]) : null,
        ].filter(Boolean)),
        action,
      ].filter(Boolean));
    });
    const again = canAsk ? button(tUi("다시 물어보기", "Ask again"), (ev) => askAgain(ev.currentTarget)) : null;
    if (again) again.hidden = !needs.some((need) => need.settling);
    const once = canAsk && window.BroadcastChannel && !insight.person_lacks && needs.some((need) => need.lendable);
    // FDAI never gets a role that could also change what it only wants to read.
    const onlyLent = needs.every((need) => need.only_lent);
    // On a computer FDAI reads with the sign-in of the person anyway, so only the yes is missing.
    const onlyInside = inside.length > 0 && inside.length === needs.length;
    const inPod = onlyInside && inside.every((need) => need.inside.pod);
    const isTest = onlyInside && inside.every((need) => need.inside.look === "reach");
    const watches = inside.some((need) => need.inside.look === "cpu");
    const justYes = canAsk && !once && inside.some((need) => need.is_person);
    const onlyEntra = needs.every((need) => need.entra);
    // An approved change runs with an identity of its own. A right for it does not replace the approval.
    const onlyChange = needs.every((need) => need.for_change);
    if (onlyLent && !once && !justYes && !insight.lent_by_other && !insight.person_lacks) return null;
    const note = insight.lent_by_other
      ? tUi("고른 Azure 계정이 이 콘솔에 로그인한 계정과 달라 쓰지 않았습니다. 같은 계정으로 다시 시도하세요.", "The Azure account is not the one that is signed in to this Console, so it was not used. Try again with the same account.")
      : onlyInside && !insight.person_lacks
        ? tUi(`아래 명령은 ${inPod ? "파드" : "VM"}의 설정을 바꾸지 않습니다. 본인 권한으로 이번 한 번만 실행하며, 누가 실행했는지 기록에 남습니다. ${watches ? "2분" : "1분"}쯤 걸립니다.`, `These commands change nothing in the ${inPod ? "pod" : "VM"}. They run once with your own rights, and the record says who ran them. It takes about ${watches ? "two minutes" : "a minute"}.`)
      : onlyLent
        ? insight.person_lacks
          ? tUi("본인 계정에도 이 권한이 없어, FDAI가 읽은 내용만으로 답했습니다.", "Your own account does not have this right either, so the answer uses only what FDAI could read.")
          : tUi("이 역할은 리소스를 바꿀 수도 있어 FDAI에 주지 않습니다. 필요하면 지금 한 번만 본인 권한으로 읽습니다. 본인 권한은 저장하지 않습니다.", "This role could also change resources, so FDAI does not get it. If you need more, read it once with your own rights. They are not stored.")
      : insight.person_lacks
        ? tUi("본인 계정에도 이 권한이 없습니다. 이 범위의 소유자가 역할을 줄 수 있습니다.", "Your own account does not have this right either. An Owner of this scope can give the role.")
        : onlyChange
          ? tUi("이 대상 하나에만 역할을 줍니다. 역할을 주어도 변경은 승인을 거쳐야 실행됩니다. 적용에 몇 분 걸립니다.", "The role is given for this one target. A change still needs its approval. It takes some minutes to apply.")
        : onlyEntra
          ? tUi("명령을 복사해 Entra 관리자에게 보내세요. 실행하면 다음부터 읽습니다. 읽기 권한만 줍니다.", "Copy the command and send it to an Entra administrator. Once it has run, FDAI reads this from then on. The permission is read only.")
        : once
          ? tUi("지금 한 번만 본인 권한으로 읽거나, FDAI에 역할을 계속 줄 수 있습니다. 본인 권한은 이 질문에만 쓰고 저장하지 않습니다.", "Read it once with your own rights, or give FDAI the role for good. Your rights are used for this question only and are not stored.")
          : tUi("역할을 주면 다음부터 읽습니다. 적용에 몇 분 걸립니다.", "With the role FDAI can read it from then on. It takes some minutes to apply.");
    const card = el("section", { className: "ed-proposal ed-rights", "data-missing-rights": "open", "aria-label": tUi("부족한 권한", "Missing rights") }, [
      el("div", { className: "ed-proposal-head" }, [el("span", { className: "ed-proposal-title" }, isTest ? tUi("실제로 연결해 볼까요?", "Test the connection for real?") : inPod ? tUi("파드 안쪽을 확인할까요?", "Look inside the pod?") : onlyInside ? tUi("VM 안쪽을 확인할까요?", "Look inside the VM?") : onlyLent ? tUi("본인 권한으로 더 읽을 수 있습니다", "More can be read with your own rights") : onlyChange ? tUi("변경을 실행할 권한이 없습니다", "The right to carry out this change is missing") : tUi("권한이 없어 읽지 못한 것이 있습니다", "Some things could not be read without a role"))]),
      el("p", { className: "ed-proposal-note" }, note),
      el("ul", { className: "ed-right-list" }, rows),
      el("div", { className: "ed-proposal-foot" }, [status, el("div", { className: "ed-proposal-actions" }, [again, once ? withInside(button(onlyInside ? tUi("이번 한 번 실행", "Run them this once") : tUi("이번 한 번만 내 권한으로 읽기", "Read once with my rights"), lend, true)) : justYes ? withInside(button(tUi("이번 한 번 실행", "Run them this once"), (ev) => askAgain(ev.currentTarget), true)) : null].filter(Boolean))]),
    ]);
    if (window.BroadcastChannel && again) {
      // The setup window tells when a role was given.
      const given = new BroadcastChannel("fdai-log-setup");
      given.onmessage = (event) => {
        if (!card.isConnected) { given.close(); return; }
        if (event.data?.item !== "access" || event.data?.phase !== "applied") return;
        again.hidden = false;
        say(tUi("역할을 주었습니다. Azure가 적용하는 데 보통 몇 분 걸립니다. 그 뒤에 다시 물어보세요.", "The role is given. Azure usually needs some minutes to apply it. Ask again after that."));
      };
      card.fdaiChannel = given; // a browser may drop a channel that nothing refers to
    }
    return card;
  }
