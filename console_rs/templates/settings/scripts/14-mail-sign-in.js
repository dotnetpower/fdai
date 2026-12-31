// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

    /* ---------------- MAIL THROUGH A SIGNED-IN SENDER ACCOUNT (Settings > integrations) ---------------- */
    // The simple way in the Microsoft 365 mail card: a person signs in to the sender account on
    // Microsoft's page, and Azure keeps that sign-in in the deployment's Logic App. The browser comes back
    // without any value, so the connection is read again, and an Owner confirms the account it names.
    (() => {
      const mm = window.fdaiMandatoryMonitoring;
      const { el, tr } = mm;
      const $ = (id) => document.getElementById(id);
      const API = "/api/v1/settings/integrations/mail-sign-in";
      const TEST_API = "/api/v1/settings/integrations/graph-mail/test-mail";
      const CARD_PATH = "/settings/integrations";
      const RETURN_KEY = "fdai-mail-sign-in";
      const RETURN_TRIES = 4;
      const RETURN_WAIT_MS = 2000;
      let returned = takeReturn();
      const openFromHash = mm.linkedCard("slGraphMailCard");
      const graph = window.fdaiGraphMail;
      let current = null;
      /** `{live, live_error}`: who is signed in right now, as Azure says. */
      let status = null;
      /** The shown way. It changes nothing until a connection is saved. */
      let method = "";
      /** The operator wants to sign in with another account, so the guide is open. */
      let changing = false;
      let check = null;
      let busy = "";
      /** A function, so the message follows a language change. */
      let message = null;

      const same = (a, b) => (a || "").toLowerCase() === (b || "").toLowerCase();
      const signedIn = () => (status?.live?.connected ? status.live : null);
      const isConfirmed = () => Boolean(current?.in_use && current.account && same(current.account.sender, signedIn()?.account));
      const readOnly = () => current?.db_writes_allowed === false;

      function takeReturn() {
        let flag = null;
        try {
          flag = sessionStorage.getItem(RETURN_KEY);
          if (location.pathname === CARD_PATH) sessionStorage.removeItem(RETURN_KEY);
        } catch (_e) {
          // The card still shows the connection; only the message about the return is missing.
        }
        if (!flag || location.pathname !== CARD_PATH) return false;
        history.replaceState(null, "", `${CARD_PATH}#slGraphMailCard`);
        return true;
      }

      function badgeMeta() {
        if (!current || (!status && current.prepared)) return ["neutral", tr("확인 중", "Checking")];
        if (current.request_failed || current.settings_readable === false) return ["neutral", tr("상태를 알 수 없음", "Status unknown")];
        if (current.settings_error) return ["sec", tr("설정 오류", "Settings error")];
        if (!current.prepared) return ["neutral", tr("준비 안 됨", "Not prepared")];
        if (status.live_error) return ["neutral", tr("상태를 알 수 없음", "Status unknown")];
        if (current.in_use && !signedIn()) return ["sec", tr("다시 로그인 필요", "Sign in again")];
        if (current.in_use && !isConfirmed()) return ["sec", tr("계정이 바뀜", "Account changed")];
        if (!signedIn()) return ["neutral", tr("로그인 필요", "Sign-in needed")];
        if (!current.in_use) return ["sre", tr("계정 확인 필요", "Confirm the account")];
        if (!current.last_test) return ["sre", tr("시험 메일 필요", "Test mail needed")];
        return current.last_test.accepted ? ["live", tr("연결됨", "Connected")] : ["sec", tr("시험 발송 실패", "Test mail failed")];
      }

      function statusView() {
        if (!current) return [];
        if (current.request_failed || current.settings_readable === false) {
          return [mm.notice(tr("메일 연결 설정을 불러오지 못했습니다", "Could not read the mail connection"), graph.codeText(current.request_failed ? "request_failed" : "settings_unreadable"), hydrate)];
        }
        const out = [];
        if (!current.prepared) {
          out.push(el("p", { text: tr("이 방법에 필요한 Azure Logic App이 아직 없습니다. FDAI를 업데이트하면 자동으로 준비됩니다. 업데이트하는 계정에 리소스 그룹의 소유자 권한이 필요합니다.", "The Azure Logic App that this way needs does not exist yet. The next FDAI update prepares it. The account that runs the update needs the Owner role on the resource group.") }));
        } else if (status?.live_error) {
          out.push(mm.notice(tr("로그인 상태를 확인하지 못했습니다", "Could not read the sign-in"), graph.codeText(status.live_error), hydrate));
        }
        if (current.settings_error && current.prepared) out.push(el("p", { text: graph.codeText(current.settings_error) }));
        if (current.in_use && status?.live && !isConfirmed()) {
          out.push(el("p", { text: signedIn()
            ? tr(`확인한 계정은 ${current.account.sender}인데 지금은 다른 계정이 로그인되어 있습니다. 메일은 로그인된 계정으로 나갑니다. 맞는 계정인지 확인하세요.`, `You confirmed ${current.account.sender}, but another account is signed in now. Mail goes out from the signed-in account. Check that it is the right one.`)
            : graph.codeText("sign_in_needed") }));
        }
        if (readOnly()) out.push(el("p", { cls: "mm-muted", text: graph.codeText("settings_read_only") }));
        return out;
      }

      /** Shown before the button, because Microsoft's own page looks alarming in the normal case. */
      function guideView() {
        return [
          el("h4", { text: tr("로그인 전에 읽어 주세요", "Read this before you sign in") }),
          el("ol", { cls: "gm-steps" },
            el("li", {}, el("p", { text: tr("Microsoft 화면에서 메일을 보낼 발신 계정으로 로그인합니다. 관리자 계정일 필요는 없고 Exchange Online 사서함이 있어야 합니다.", "On Microsoft's page, sign in with the account that will send the mail. It need not be an administrator, but it needs an Exchange Online mailbox.") })),
            el("li", {},
              el("p", { text: tr("발신 계정이 Azure와 다른 조직에 있으면 빨간 경고가 나옵니다. 정상입니다.", "If the sender account is in a different organization from Azure, a red warning appears. This is expected.") }),
              el("blockquote", { cls: "gm-quote", lang: "en", text: "This connection was created from a different organization than yours." }),
              el("p", { cls: "mm-muted", text: tr("FDAI가 설치된 Azure 조직과 발신 계정의 조직이 다르다는 뜻입니다. 만든 사람 이름이 낯설 수 있습니다.", "It means that FDAI runs in one organization and the sender account belongs to another. The creator's name can look unfamiliar.") })),
            el("li", {}, el("p", { text: tr("아래 버튼으로 방금 직접 시작한 로그인이면 'I have verified this request and trust the source'를 선택하고 'Allow access'를 누릅니다. 그러면 이 화면으로 돌아옵니다.", "If you just started this sign-in with the button below, select 'I have verified this request and trust the source' and press 'Allow access'. You then return here.") }))),
          el("p", { cls: "mm-muted", text: tr("다른 사람이 보낸 링크에서 이 경고가 나오면 허용하지 마세요. 로그인 정보는 Azure가 보관하고 FDAI에는 전달되지 않습니다.", "Never allow it from a link that someone sent you. Azure keeps the sign-in, and FDAI never receives it.") }),
          changing && current?.in_use ? el("p", { text: tr("로그인하는 즉시 새 계정으로 메일이 나갑니다.", "Mail goes out from the new account as soon as you sign in.") }) : null,
        ].filter(Boolean);
      }

      function resultView() {
        if (!current?.in_use || !status) return [];
        const last = current.last_test;
        return [graph.outcomeList(graph.reportOutcome(check, last), graph.alertOutcome(check))];
      }

      function renderMethods() {
        const known = Boolean(current);
        $("slMailMethods").hidden = !known;
        $("slMailSignIn").hidden = known && method !== "sign_in";
        $("slGraphMailBody").hidden = !known || method !== "graph";
        $("slMailSignInBadge").hidden = method === "graph";
        $("slGraphMailBadge").hidden = method !== "graph";
        [["sign_in", "slMailMethodSignIn", "mail_sign_in"], ["graph", "slMailMethodGraph", "graph_mail"]].forEach(([name, id, transport]) => {
          $(id).checked = method === name;
          $(id).closest(".sl-radio-card").classList.toggle("is-selected", method === name);
          $(`${id}InUse`).hidden = current?.transport !== transport;
        });
      }

      function render() {
        const account = signedIn();
        const shown = account?.account || current?.account?.sender || "";
        const usable = Boolean(current?.prepared && status?.live);
        const guide = usable && (!account || changing);
        const labels = {
          slMailMethodsTitle: tr("발송 방법", "How to send"),
          slMailMethodSignInTitle: tr("발신 계정으로 로그인", "Sign in with the sender account"),
          slMailMethodSignInSub: tr("간단합니다. 이 화면에서 한 번 로그인합니다. 관리자 승인과 PowerShell이 필요 없습니다.", "Simple. You sign in once from this screen. It needs no administrator approval and no PowerShell."),
          slMailMethodGraphTitle: tr("Microsoft Graph 앱 (고급)", "Microsoft Graph app (advanced)"),
          slMailMethodGraphSub: tr("사람의 로그인에 의존하지 않습니다. Microsoft 365 관리자 승인과 Exchange 명령이 필요합니다.", "Does not depend on a person's sign-in. It needs a Microsoft 365 administrator approval and an Exchange command."),
          slMailMethodSignInInUse: tr("사용 중", "In use"),
          slMailMethodGraphInUse: tr("사용 중", "In use"),
          slMailSignInAccount: shown,
          slMailSignInPlace: !account ? tr("로그인되어 있지 않습니다", "Not signed in")
            : isConfirmed() ? tr("이 계정으로 메일을 보냅니다", "Mail is sent from this account")
              : tr("로그인됨. 아직 확인하지 않은 계정입니다", "Signed in, but not confirmed yet"),
          slMailSignInRecheck: busy === "check" ? tr("점검 중", "Checking") : tr("다시 점검", "Check again"),
          slMailSignInChange: tr("다른 계정으로 로그인", "Sign in with another account"),
          slMailSignInConfirm: busy === "save" ? tr("저장 중", "Saving") : tr("이 계정으로 보내기", "Send from this account"),
          slMailSignInStart: busy === "link" ? tr("Microsoft 화면을 여는 중", "Opening Microsoft's page") : tr("Microsoft에서 로그인", "Sign in at Microsoft"),
          slMailSignInCancel: tr("취소", "Cancel"),
          slMailSignInRemove: tr("이 방법 사용 중지", "Stop using this way"),
          slMailSignInRecipientLabel: tr("시험 메일 받는 주소", "Test mail recipient"),
          slMailSignInTest: busy === "test" ? tr("보내는 중", "Sending") : tr("시험 메일 보내기", "Send test mail"),
          slMailSignInTestHint: tr("실제 메일 한 통을 보냅니다. 비워 두면 발신 주소로 보냅니다.", "Sends one real mail. Leave empty to send it to the sender address."),
        };
        Object.entries(labels).forEach(([id, text]) => { $(id).textContent = text; });
        mm.setBadge($("slMailSignInBadge"), ...badgeMeta());
        if (current) window.fdaiPeoplePanels.set("mail-sign-in", { badge: badgeMeta(), sender: current.account?.sender || "", transport: current.transport || "", trouble: Boolean(current.request_failed || current.settings_readable === false) });
        renderMethods();
        $("slMailSignInStatus").replaceChildren(...statusView());
        $("slMailSignInSummary").hidden = !usable || !shown;
        $("slMailSignInGuide").hidden = !guide;
        $("slMailSignInGuide").replaceChildren(...(guide ? guideView() : []));
        $("slMailSignInStart").hidden = !guide;
        $("slMailSignInCancel").hidden = !changing;
        $("slMailSignInChange").hidden = !account || changing;
        $("slMailSignInRecheck").hidden = !current?.in_use;
        $("slMailSignInConfirm").hidden = !account || changing || isConfirmed() || readOnly();
        $("slMailSignInRemove").hidden = readOnly() || !(current?.in_use || current?.settings_error);
        $("slMailSignInTestArea").hidden = !account || changing || !isConfirmed();
        $("slMailSignInTest").classList.toggle("cs-btn-accent", !current?.last_test?.accepted);
        ["Recheck", "Change", "Confirm", "Start", "Cancel", "Remove", "Test"].forEach((name) => { $(`slMailSignIn${name}`).disabled = Boolean(busy); });
        $("slMailSignInResult").replaceChildren(...resultView());
        const text = message ? message() : "";
        if ($("slMailSignInMessage").textContent !== text) $("slMailSignInMessage").textContent = text;
      }

      async function send(url, verb, body) {
        const res = await fetch(url, {
          method: verb,
          credentials: "same-origin",
          headers: { "Content-Type": "application/json", Accept: "application/json" },
          body: JSON.stringify(body || {}),
        });
        const data = await res.json().catch(() => null);
        if (!res.ok || !data) throw new Error(String(data?.error || `http_${res.status}`));
        return data;
      }
      /** Runs one request at a time and always leaves the buttons usable again. */
      async function run(name, work) {
        if (busy) return;
        busy = name;
        message = null;
        render();
        try {
          await work();
        } catch (err) {
          const code = err instanceof TypeError ? "request_failed" : err?.message;
          message = () => graph.codeText(code);
        }
        busy = "";
        render();
      }

      async function readLive() {
        try {
          status = await mm.getJson(`${API}/live`);
        } catch (_e) {
          status = { live: null, live_error: "request_failed" };
        }
      }
      /** Opens Microsoft's own page. A new address is made for each click, since it works only briefly. */
      const start = () => run("link", async () => {
        const { url } = await send(`${API}/link`, "POST");
        if (!/^https:\/\//.test(url || "")) throw new Error("azure_invalid_response");
        try {
          sessionStorage.setItem(RETURN_KEY, "1");
        } catch (_e) {
          // The card still works after the return, without the message.
        }
        location.assign(url);
      });
      async function save(body) {
        current = await send(API, "PATCH", body);
        check = null;
        changing = false;
        window.dispatchEvent(new CustomEvent("fdai:mail-connection", { detail: "sign_in" }));
      }
      const confirm = () => {
        const account = signedIn()?.account;
        run("save", async () => {
          await save({ account });
          message = () => tr("이 계정으로 메일을 보냅니다. 시험 메일로 확인하세요.", "Mail is now sent from this account. Confirm it with a test mail.");
        }).then(() => { if (isConfirmed()) $("slMailSignInTest").focus({ preventScroll: true }); });
      };
      const remove = () => {
        const question = tr("이 계정으로 보내기를 중지할까요? 저장된 Microsoft Graph 연결이 있으면 그 연결로 보내고, 없으면 메일이 나가지 않습니다.", "Stop sending from this account? Mail then goes through the saved Microsoft Graph connection, or not at all if there is none.");
        if (!window.confirm(question)) return;
        run("save", async () => {
          await save({ remove: true });
          message = () => tr("사용을 중지했습니다. 로그인 자체는 Azure의 연결에 남아 있습니다. 완전히 지우려면 Azure에서 그 연결을 삭제하세요.", "Stopped. The sign-in itself stays in the Azure connection. To erase it, delete that connection in Azure.");
        });
      };
      const recheck = () => run("check", async () => {
        const [result] = await Promise.all([send(`${API}/check`, "POST"), readLive()]);
        check = result;
      });
      const testMail = () => run("test", async () => {
        const recipient = $("slMailSignInRecipient").value.trim();
        const data = await send(TEST_API, "POST", { recipient, transport: "mail_sign_in" });
        current = { ...current, last_test: data.last_test };
      });
      const followReturn = () => run("return", async () => {
        for (let left = RETURN_TRIES; left > 1 && !status?.live_error && !signedIn(); left -= 1) {
          await new Promise((done) => window.setTimeout(done, RETURN_WAIT_MS));
          await readLive();
        }
        if (status?.live_error) return;
        message = !signedIn() ? () => tr("로그인이 끝나지 않았습니다. 다시 시도하세요.", "The sign-in did not finish. Try again.")
          : isConfirmed() ? () => tr("로그인했습니다. 이 계정으로 계속 보냅니다.", "Signed in. Mail keeps going out from this account.")
            : () => tr("로그인했습니다. 발신 계정이 맞으면 '이 계정으로 보내기'를 누르세요.", "Signed in. If this is the right sender account, press Send from this account.");
      });

      function defaultMethod() {
        if (returned) return "sign_in";
        if (graph.approvalReturned) return "graph";
        if (current.transport) return current.transport === "graph_mail" ? "graph" : "sign_in";
        return current.prepared ? "sign_in" : "graph";
      }
      async function hydrate() {
        try {
          current = await mm.getJson(API);
        } catch (_e) {
          current = { request_failed: true };
        }
        method = method || defaultMethod();
        render();
        if (!current.prepared) return;
        await readLive();
        render();
        if (returned) {
          returned = false;
          await followReturn();
        }
      }

      mm.onReady(() => {
        if (!$("slMailSignIn")) return;
        const visible = () => !$("slGraphMailCard").closest(".panel-view")?.hidden;
        const choose = (name) => () => {
          method = name;
          message = null;
          render();
        };
        $("slMailMethodSignIn").addEventListener("change", choose("sign_in"));
        $("slMailMethodGraph").addEventListener("change", choose("graph"));
        $("slMailSignInStart").addEventListener("click", start);
        $("slMailSignInConfirm").addEventListener("click", confirm);
        $("slMailSignInRemove").addEventListener("click", remove);
        $("slMailSignInRecheck").addEventListener("click", recheck);
        $("slMailSignInTest").addEventListener("click", testMail);
        $("slMailSignInChange").addEventListener("click", () => {
          changing = true;
          message = null;
          render();
          $("slMailSignInStart").focus();
        });
        $("slMailSignInCancel").addEventListener("click", () => {
          changing = false;
          render();
          $("slMailSignInChange").focus({ preventScroll: true });
        });
        window.addEventListener("fdai:mail-connection", (ev) => { if (ev.detail !== "sign_in") hydrate(); });
        window.addEventListener("fdai:locale-change", render);
        window.addEventListener("fdai:panelchange", (ev) => {
          if (ev?.detail?.panelId === "settings-integrations") hydrate().then(openFromHash);
        });
        render();
        if (visible()) {
          if (returned) openFromHash();
          hydrate();
        }
      });
    })();
