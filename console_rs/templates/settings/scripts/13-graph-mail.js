    /* ---------------- MICROSOFT 365 MAIL (Settings > integrations) ---------------- */
    // Connects report mail (sent by the console) and alert mail (sent by Core) to Microsoft Graph. No
    // field accepts a secret. The check only signs in; a test mail is the one proof that the mailbox
    // accepts this connection. Core can run as another managed identity, so it is checked separately.
    (() => {
      const mm = window.fdaiMandatoryMonitoring;
      const { el, tr } = mm;
      const $ = (id) => document.getElementById(id);
      const API = "/api/v1/settings/integrations/graph-mail";
      const GUID = /^[0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12}$/i;
      const PLAIN_ADDRESS = /^[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+$/;
      const openFromHash = mm.linkedCard("slGraphMailCard");
      let current = null;
      let mode = "other_tenant";
      let check = null;
      let busy = "";
      /** `[tone, text function]`, so the message follows a language change. */
      let message = null;

      const field = (id) => $(id).value.trim();
      function formValues() {
        const other = mode === "other_tenant";
        return {
          sender: field("slGraphMailSender"),
          tenant_id: other ? field("slGraphMailTenant") : "",
          client_id: other ? field("slGraphMailClient") : "",
        };
      }
      function isDirty() {
        const saved = current?.connection;
        const form = formValues();
        const same = (a, b) => (a || "").toLowerCase() === (b || "").toLowerCase();
        return !["sender", "tenant_id", "client_id"].every((key) => same(form[key], saved?.[key]));
      }
      function fillForm() {
        const saved = current?.connection;
        $("slGraphMailSender").value = saved?.sender || "";
        $("slGraphMailTenant").value = saved?.tenant_id || "";
        $("slGraphMailClient").value = saved?.client_id || "";
        if (current?.mode) mode = current.mode;
      }
      function timeText(iso) {
        const d = new Date(iso);
        return Number.isNaN(d.getTime()) ? "-" : d.toLocaleString(mm.isEn() ? "en-US" : "ko-KR");
      }

      function codeText(raw) {
        const code = String(raw || "");
        const federation = tr("앱 등록의 페더레이션 자격 증명이 이 서비스의 관리 ID와 맞지 않습니다. 설정 방법 1단계의 발급자와 주체 값을 확인하세요.", "The app registration's federated credential does not match this service's managed identity. Check the issuer and subject in setup step 1.");
        const known = {
          not_configured: tr("연결 정보를 입력하세요.", "Enter the connection details."),
          sender_required: tr("발신 주소를 입력하세요.", "Enter the sender address."),
          invalid_sender: tr("발신 주소 형식이 올바르지 않습니다.", "The sender address is not valid."),
          invalid_tenant_id: tr("Microsoft 365 테넌트 ID는 GUID 형식이어야 합니다.", "The Microsoft 365 tenant ID must be a GUID."),
          invalid_client_id: tr("앱(클라이언트) ID는 GUID 형식이어야 합니다.", "The application (client) ID must be a GUID."),
          tenant_and_client_go_together: tr("테넌트 ID와 앱 ID를 모두 입력하세요.", "Enter both the tenant ID and the application ID."),
          saved_settings_unreadable: tr("저장된 설정을 읽을 수 없습니다. 다시 저장하세요.", "The saved settings are unreadable. Save them again."),
          managed_identity_unavailable: tr("관리 ID를 사용할 수 없습니다. 로컬에서 실행하는 서비스에는 관리 ID가 없으므로 Azure에 배포된 환경에서 점검하세요.", "No usable managed identity. A service that runs locally has none, so check from the Azure deployment."),
          system_assigned_identity: tr("시스템 할당 관리 ID는 다른 테넌트 연결에 쓸 수 없습니다. 이 서비스에 사용자 할당 관리 ID를 연결하세요.", "A system-assigned identity cannot connect to another tenant. Give this service a user-assigned managed identity."),
          aadsts_700016: tr("Microsoft 365 테넌트에서 이 앱을 찾을 수 없습니다. 설정 방법 2단계를 실행하세요.", "The app was not found in the Microsoft 365 tenant. Run setup step 2."),
          aadsts_7000229: tr("Microsoft 365 테넌트에 이 앱이 추가되지 않았습니다. 설정 방법 2단계를 실행하세요.", "The app has not been added to the Microsoft 365 tenant. Run setup step 2."),
          aadsts_90002: tr("Microsoft 365 테넌트를 찾을 수 없습니다. 테넌트 ID를 확인하세요.", "The Microsoft 365 tenant was not found. Check the tenant ID."),
          aadsts_70021: federation,
          aadsts_700211: federation,
          aadsts_700212: federation,
          aadsts_700213: federation,
          tenant_wide_mail_send: tr("로그인한 앱이 테넌트의 모든 사서함으로 보낼 수 있습니다. Entra ID의 Mail.Send 권한을 제거하고 설정 방법대로 발신 사서함 하나로 제한하세요.", "The signed-in app can send as every mailbox in the tenant. Remove the Mail.Send permission in Entra ID and limit it to the sender mailbox as shown in the setup steps."),
          confirm_with_test_mail: tr("사서함 권한은 로그인만으로 알 수 없습니다. 시험 메일로 확인하세요.", "Signing in does not show the mailbox permission. Confirm it with a test mail."),
          settings_read_only: tr("이 콘솔은 읽기 전용이라 저장할 수 없습니다.", "This console is read-only, so nothing was saved."),
          settings_unreadable: tr("설정 저장소를 읽지 못했습니다. 잠시 후 다시 시도하세요.", "Could not read the settings store. Try again shortly."),
          settings_persistence_failed: tr("데이터베이스에 저장하지 못했습니다. 잠시 후 다시 시도하세요.", "Could not save to the database. Try again shortly."),
          invalid_recipient: tr("받는 주소 형식이 올바르지 않습니다.", "The recipient address is not valid."),
          core_not_configured: tr("Core 주소가 설정되지 않아 알림 메일을 점검하지 못했습니다.", "The Core address is not set, so alert mail was not checked."),
          core_unreachable: tr("Core에 연결하지 못해 알림 메일을 점검하지 못했습니다.", "Could not reach Core, so alert mail was not checked."),
          core_refused: tr("Core가 이 계정의 점검 요청을 거부했습니다.", "Core refused the check from this account."),
          core_unsupported: tr("Core가 이전 버전이라 Microsoft 365로 알림 메일을 보낼 수 없습니다. Core를 업데이트하세요.", "This Core version cannot send alert mail through Microsoft 365. Update Core."),
          core_invalid_response: tr("Core의 점검 결과를 읽지 못했습니다. 잠시 후 다시 시도하세요.", "Could not read the check result from Core. Try again shortly."),
          check_busy: tr("다른 점검이 진행 중입니다. 잠시 후 다시 시도하세요.", "Another check is running. Try again shortly."),
          request_failed: tr("콘솔 서버에 요청하지 못했습니다.", "The request to the console server failed."),
        };
        if (known[code]) return known[code];
        const nested = code.match(/^graph_(?:identity|m365_sign_in)_failed:(.+)$/);
        if (nested) return codeText(nested[1]);
        if (/^graph_mail_http_status_403\b/.test(code)) {
          return tr(`사서함이 발송을 거부했습니다. 설정 방법의 Exchange 권한을 확인하세요. 권한 변경은 반영까지 최대 2시간이 걸립니다. (${code})`, `The mailbox refused the mail. Check the Exchange permission in the setup steps. Permission changes can take up to 2 hours. (${code})`);
        }
        if (/^graph_mail_http_status_404\b/.test(code)) {
          return tr(`발신 사서함을 찾을 수 없습니다. 주소와 Exchange Online 라이선스를 확인하세요. (${code})`, `The sender mailbox was not found. Check the address and its Exchange Online license. (${code})`);
        }
        if (/^graph_(?:unreachable|timeout|connection_lost)$/.test(code)) {
          return tr("Microsoft Graph에서 응답을 받지 못했습니다. 콘솔의 아웃바운드 네트워크를 확인하세요.", "Microsoft Graph did not answer. Check the console's outbound network.");
        }
        if (/^entra_(?:timeout|connection_failed|body_read_failed)$/.test(code)) {
          return tr("Microsoft Entra에 연결하지 못했습니다. 콘솔의 아웃바운드 네트워크를 확인하세요.", "Could not reach Microsoft Entra. Check the console's outbound network.");
        }
        if (/unauthorized|forbidden|auth|role|owner/i.test(code)) {
          return tr(`이 작업을 할 권한이 없습니다. (${code})`, `You are not allowed to do this. (${code})`);
        }
        return tr(`실패 코드: ${code || "-"}`, `Failure code: ${code || "-"}`);
      }

      function badgeMeta() {
        if (!current) return ["neutral", tr("확인 중", "Checking")];
        if (current.request_failed || current.settings_readable === false) return ["neutral", tr("상태를 알 수 없음", "Status unknown")];
        if (current.settings_error) return ["sec", tr("설정 오류", "Settings error")];
        if (!current.connection) return ["neutral", tr("설정 안 됨", "Not set up")];
        if (!current.last_test) return ["sre", tr("시험 메일 필요", "Test mail needed")];
        return current.last_test.accepted ? ["live", tr("연결됨", "Connected")] : ["sec", tr("시험 발송 실패", "Test mail failed")];
      }
      function statusView() {
        if (!current) return [];
        if (current.request_failed || current.settings_readable === false) {
          return [mm.notice(tr("메일 연결 설정을 읽지 못했습니다", "Could not read the mail connection"), codeText(current.request_failed ? "request_failed" : "settings_unreadable"), hydrate)];
        }
        const out = [];
        if (current.settings_error) out.push(el("p", { text: codeText(current.settings_error) }));
        if (current.source === "environment") {
          out.push(el("p", { cls: "mm-muted", text: tr("배포 환경 변수의 설정을 사용 중입니다. 여기서 저장하면 저장한 값이 우선합니다.", "Using the deployment's environment settings. Values saved here take priority.") }));
        }
        const last = current.last_test;
        if (last) {
          const facts = [
            [tr("마지막 시험 메일", "Last test mail"), timeText(last.at_utc)],
            [tr("받는 주소", "Recipient"), last.recipient_masked || "-"],
            [tr("결과", "Result"), last.accepted ? tr("Microsoft 365가 접수함 (도착은 받은 편지함에서 확인)", "Accepted by Microsoft 365 (check the inbox for delivery)") : codeText(last.code)],
          ];
          out.push(el("dl", { cls: "mm-facts" }, facts.flatMap(([k, v]) => [el("dt", { text: k }), el("dd", { text: v })])));
        }
        return out;
      }

      function stepList(steps, identityName) {
        const names = {
          settings: tr("입력한 설정", "Settings"),
          identity: identityName,
          m365_sign_in: tr("Microsoft 365 테넌트 로그인", "Microsoft 365 tenant sign-in"),
          permission: tr("사서함 발송 권한", "Mailbox send permission"),
        };
        const states = {
          passed: ["live", tr("정상", "OK")],
          failed: ["sec", tr("실패", "Failed")],
          warning: ["sre", tr("주의", "Warning")],
          unknown: ["neutral", tr("확인 필요", "Not confirmed")],
          skipped: ["neutral", tr("점검 안 함", "Not checked")],
        };
        return el("dl", { cls: "mm-facts" }, (steps || []).flatMap((s) => [
          el("dt", { text: names[s.id] || s.id }),
          el("dd", {}, mm.badge(...(states[s.status] || states.unknown)), s.code ? el("p", { cls: "mm-muted", text: codeText(s.code) }) : null),
        ]));
      }
      /** Core's identity, only when it is not the console's own. */
      function coreIdentity() {
        const core = check?.core?.check?.identity;
        return core?.object_id && core.object_id !== check?.identity?.object_id ? core : null;
      }
      function coreView() {
        const core = check.core;
        if (!core) return [];
        const title = el("h4", { text: tr("알림 메일 (Core)", "Alert mail (Core)") });
        if (core.availability !== "live") return [title, el("p", { text: codeText(core.availability) })];
        const notes = [];
        if (core.check?.uses_relay) {
          notes.push(tr("Core는 지금 배포에 설정된 중계 주소(FDAI_EMAIL_WEBHOOK_URL)로 알림 메일을 보냅니다. Microsoft 365로 바꾸려면 Core 배포에서 이 변수를 제거하세요.", "Core now sends alert mail through the relay set in its deployment (FDAI_EMAIL_WEBHOOK_URL). To use Microsoft 365, remove that variable from the Core deployment."));
        }
        if (core.check?.has_recipient === false) {
          notes.push(tr("알림 메일을 받을 주소가 없어 발송되지 않습니다. 이 화면의 알림 이메일을 지정하거나 Core 배포에 FDAI_ALERT_EMAIL_TO를 설정하세요.", "No address receives alert mail, so none is sent. Set the alert email on this screen, or FDAI_ALERT_EMAIL_TO in the Core deployment."));
        }
        if (mode === "same_tenant" && coreIdentity()) {
          notes.push(tr("Core는 콘솔과 다른 관리 ID를 사용합니다. 시험 메일은 콘솔의 권한만 확인하므로 설정 방법의 명령을 Core의 관리 ID로도 실행하세요.", "Core uses a different managed identity from the console. A test mail proves only the console's permission, so also run the setup commands for Core's identity."));
        }
        return [
          title,
          stepList(core.check?.steps, tr("Core의 관리 ID", "Core managed identity")),
          ...notes.map((text) => el("p", { cls: "mm-muted", text })),
        ];
      }
      function checkView() {
        if (!check) return [];
        return [
          el("h4", { text: tr("보고서 메일 (콘솔)", "Report mail (console)") }),
          stepList(check.steps, tr("콘솔의 관리 ID", "Console managed identity")),
          ...coreView(),
        ];
      }

      /** Only plain values reach a command, so a copied command never carries unexpected syntax. */
      function safe(value, pattern, placeholder) {
        return pattern.test(value || "") ? value : `<${placeholder}>`;
      }
      function setupView() {
        const form = formValues();
        const identity = check?.identity;
        const sender = safe(form.sender, PLAIN_ADDRESS, tr("발신 주소", "sender address"));
        const other = mode === "other_tenant";
        const clientHint = tr("관리 ID의 클라이언트 ID", "managed identity client ID");
        const objectHint = tr("관리 ID의 개체 ID", "managed identity object ID");
        const app = safe(form.client_id, GUID, tr("1단계의 앱 ID", "application ID from step 1"));
        const azureTenant = safe(identity?.tenant_id, GUID, tr("Azure 테넌트 ID", "Azure tenant ID"));
        const core = coreIdentity();
        const credential = (name, who) => `az ad app federated-credential create --id "$APP_ID" --parameters '${JSON.stringify({
          name,
          issuer: `https://login.microsoftonline.com/${azureTenant}/v2.0`,
          subject: safe(who?.object_id, GUID, objectHint),
          audiences: ["api://AzureADTokenExchange"],
        })}'`;
        // In another tenant both services sign in as one app. Otherwise each identity needs the grant.
        const senders = other
          ? [{ name: "fdai-mail", app, principal: `<${tr("2단계의 개체 ID", "object ID from step 2")}>` }]
          : [["fdai-mail", identity], ...(core ? [["fdai-core-mail", core]] : [])].map(([name, who]) => ({
            name,
            app: safe(who?.client_id, GUID, clientHint),
            principal: safe(who?.object_id, GUID, objectHint),
          }));
        const exchange = [
          "Connect-ExchangeOnline",
          `New-ManagementScope -Name "fdai-mail-sender" -RecipientRestrictionFilter "EmailAddresses -eq '${sender}'"`,
          ...senders.flatMap((one) => [
            `New-ServicePrincipal -AppId "${one.app}" -ObjectId "${one.principal}" -DisplayName "${one.name}"`,
            `New-ManagementRoleAssignment -App "${one.principal}" -Role "Application Mail.Send" -CustomResourceScope "fdai-mail-sender"`,
            `Test-ServicePrincipalAuthorization -Identity "${one.app}" -Resource "${sender}"`,
          ]),
        ].join("\n");
        const exchangeStep = [
          el("p", { text: tr("Exchange 관리자가 Exchange Online PowerShell에서 실행합니다. 이 연결이 발신 사서함 하나로만 보낼 수 있게 합니다. Test 명령의 InScope가 True인지 확인하세요.", "An Exchange administrator runs this in Exchange Online PowerShell. It lets this connection send only as the sender mailbox. Check that InScope is True in the Test output.") }),
          mm.codeBlock(exchange),
          el("p", { cls: "mm-muted", text: tr("반영까지 30분에서 2시간이 걸릴 수 있습니다. Entra ID에서 Mail.Send 권한을 따로 부여하면 모든 사서함에 적용되므로 부여하지 마세요.", "It can take 30 minutes to 2 hours to apply. Do not also grant Mail.Send in Entra ID, because that covers every mailbox.") }),
        ];
        const needsIdentity = !identity?.object_id
          ? el("p", { cls: "mm-muted", text: tr("먼저 '연결 점검'을 누르면 관리 ID 값이 명령에 채워집니다.", "Press Check connection first to fill in the managed identity values.") })
          : null;
        if (!other) return [needsIdentity, ...exchangeStep];
        return [
          needsIdentity,
          el("h5", { text: tr("1단계: Azure 테넌트에 앱 등록", "Step 1: register an app in the Azure tenant") }),
          el("p", { text: tr("비밀 값 없이 FDAI의 관리 ID를 신뢰하는 앱을 만듭니다. 출력된 앱 ID를 위에 입력하세요.", "Creates an app that trusts FDAI's managed identities without a secret. Enter the printed application ID above.") }),
          mm.codeBlock([
            `az login --tenant "${azureTenant}"`,
            "APP_ID=$(az ad app create --display-name fdai-mail --sign-in-audience AzureADMultipleOrgs --query appId -o tsv)",
            credential("fdai-console", identity),
            ...(core ? [credential("fdai-core", core)] : []),
            'echo "$APP_ID"',
          ].join("\n")),
          el("h5", { text: tr("2단계: Microsoft 365 테넌트에 앱 추가", "Step 2: add the app to the Microsoft 365 tenant") }),
          el("p", { text: tr("Microsoft 365 관리자 계정으로 실행합니다. 출력된 개체 ID를 3단계에서 사용합니다.", "Run with a Microsoft 365 administrator account. Step 3 uses the printed object ID.") }),
          mm.codeBlock([
            `az login --tenant "${safe(form.tenant_id, GUID, tr("Microsoft 365 테넌트 ID", "Microsoft 365 tenant ID"))}" --allow-no-subscriptions`,
            `az ad sp create --id "${app}"`,
            `az ad sp show --id "${app}" --query id -o tsv`,
          ].join("\n")),
          el("h5", { text: tr("3단계: 발신 사서함 권한 부여", "Step 3: allow the sender mailbox") }),
          ...exchangeStep,
        ];
      }

      function renderControls() {
        const other = mode === "other_tenant";
        $("slGraphMailOther").classList.toggle("is-active", other);
        $("slGraphMailOther").setAttribute("aria-pressed", String(other));
        $("slGraphMailSame").classList.toggle("is-active", !other);
        $("slGraphMailSame").setAttribute("aria-pressed", String(!other));
        $("slGraphMailTenantField").hidden = !other;
        $("slGraphMailClientField").hidden = !other;
        const dirty = isDirty();
        const readOnly = current?.db_writes_allowed === false;
        $("slGraphMailSave").disabled = Boolean(busy) || !dirty || readOnly;
        $("slGraphMailCheck").disabled = Boolean(busy);
        $("slGraphMailRemove").hidden = current?.source !== "saved";
        $("slGraphMailRemove").disabled = Boolean(busy) || readOnly;
        $("slGraphMailTest").disabled = Boolean(busy) || !current?.connection || dirty;
        $("slGraphMailTestHint").textContent = !current?.connection || dirty
          ? tr("저장한 뒤 보낼 수 있습니다.", "Save first to send a test mail.")
          : tr("비워 두면 발신 사서함으로 보냅니다. 실제 메일이 발송됩니다.", "Leave empty to send to the sender mailbox. This sends a real mail.");
      }
      function renderMessage() {
        const node = $("slGraphMailMessage");
        const text = message ? message() : "";
        if (node.textContent !== text) node.textContent = text;
      }
      function renderSetup() {
        $("slGraphMailSetupBody").replaceChildren(...setupView().filter(Boolean));
      }
      function render() {
        const labels = {
          slGraphMailTitle: tr("보고서·알림 메일 발송 (Microsoft 365)", "Report and alert mail (Microsoft 365)"),
          slGraphMailDesc: tr("Microsoft 365 사서함으로 보고서와 운영 알림을 보냅니다. Azure 구독과 다른 테넌트의 Microsoft 365도 연결할 수 있으며 비밀 값은 저장하지 않습니다.", "Sends reports and operational alerts from a Microsoft 365 mailbox. Microsoft 365 can be in a different tenant from the Azure subscription, and no secret is stored."),
          slGraphMailOther: tr("다른 테넌트의 Microsoft 365", "Microsoft 365 in another tenant"),
          slGraphMailSame: tr("Azure와 같은 테넌트", "Same tenant as Azure"),
          slGraphMailSenderLabel: tr("발신 주소", "Sender address"),
          slGraphMailTenantLabel: tr("Microsoft 365 테넌트 ID", "Microsoft 365 tenant ID"),
          slGraphMailClientLabel: tr("앱(클라이언트) ID", "Application (client) ID"),
          slGraphMailSave: busy === "save" ? tr("저장 중", "Saving") : tr("저장", "Save"),
          slGraphMailCheck: busy === "check" ? tr("점검 중", "Checking") : tr("연결 점검", "Check connection"),
          slGraphMailRemove: tr("저장한 연결 삭제", "Remove saved connection"),
          slGraphMailRecipientLabel: tr("시험 메일 받는 주소 (선택)", "Test mail recipient (optional)"),
          slGraphMailTest: busy === "test" ? tr("보내는 중", "Sending") : tr("시험 메일 보내기", "Send test mail"),
          slGraphMailSetupTitle: tr("설정 방법 보기", "Show setup steps"),
        };
        Object.entries(labels).forEach(([id, text]) => { $(id).textContent = text; });
        $("slGraphMailMode").setAttribute("aria-label", tr("Microsoft 365 위치", "Where Microsoft 365 is"));
        mm.setBadge($("slGraphMailBadge"), ...badgeMeta());
        $("slGraphMailStatus").replaceChildren(...statusView());
        $("slGraphMailResult").replaceChildren(...checkView());
        renderControls();
        renderMessage();
        renderSetup();
      }

      async function send(path, method, body) {
        const res = await fetch(API + path, {
          method,
          credentials: "same-origin",
          headers: { "Content-Type": "application/json", Accept: "application/json" },
          body: JSON.stringify(body),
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
          message = () => codeText(code);
        }
        busy = "";
        render();
      }
      const save = () => run("save", async () => {
        current = await send("", "PATCH", formValues());
        fillForm();
        message = () => tr("저장했습니다. 연결을 점검한 뒤 시험 메일을 보내세요.", "Saved. Check the connection, then send a test mail.");
      });
      const remove = () => {
        const question = tr("저장한 메일 연결을 삭제할까요? 예약된 보고서와 알림 메일이 이 사서함으로 발송되지 않습니다.", "Remove the saved mail connection? Scheduled report and alert mail will no longer be sent from this mailbox.");
        if (!window.confirm(question)) return;
        run("save", async () => {
          current = await send("", "PATCH", { remove: true });
          check = null;
          fillForm();
          message = () => tr("저장한 연결을 삭제했습니다.", "The saved connection was removed.");
        });
      };
      const checkNow = () => run("check", async () => {
        check = await send("/check", "POST", formValues());
        message = () => {
          if (check?.result !== "ready_for_test_mail") return tr("연결할 수 없습니다. 실패한 항목을 확인하세요.", "Not connected. See the failed item.");
          return check.core?.check?.result === "ready_for_test_mail"
            ? tr("콘솔과 Core 모두 로그인까지 정상입니다. 시험 메일로 사서함 권한을 확인하세요.", "Sign-in works for the console and Core. Confirm the mailbox permission with a test mail.")
            : tr("보고서 메일은 로그인까지 정상이지만 알림 메일(Core)은 확인되지 않았습니다. 아래 결과를 확인하세요.", "Sign-in works for report mail, but alert mail (Core) is not confirmed. See the result below.");
        };
      });
      const testMail = () => run("test", async () => {
        const data = await send("/test-mail", "POST", { recipient: field("slGraphMailRecipient") });
        current = { ...current, last_test: data.last_test };
        message = () => data.last_test?.accepted
          ? tr("Microsoft 365가 시험 메일을 접수했습니다. 받은 편지함에서 도착을 확인하세요.", "Microsoft 365 accepted the test mail. Check the inbox for delivery.")
          : codeText(data.last_test?.code);
      });

      async function hydrate() {
        const keepForm = current?.db_writes_allowed != null && isDirty();
        try {
          current = await mm.getJson(API);
          if (!keepForm) fillForm();
        } catch (_e) {
          current = { request_failed: true };
        }
        render();
      }

      mm.onReady(() => {
        if (!$("slGraphMailCard")) return;
        const visible = () => !$("slGraphMailCard").closest(".panel-view")?.hidden;
        const pick = (next) => () => {
          mode = next;
          renderControls();
          renderSetup();
        };
        $("slGraphMailOther").addEventListener("click", pick("other_tenant"));
        $("slGraphMailSame").addEventListener("click", pick("same_tenant"));
        $("slGraphMailForm").addEventListener("submit", (ev) => {
          ev.preventDefault();
          save();
        });
        ["slGraphMailSender", "slGraphMailTenant", "slGraphMailClient"].forEach((id) => {
          $(id).addEventListener("input", () => {
            renderControls();
            renderSetup();
          });
        });
        $("slGraphMailCheck").addEventListener("click", checkNow);
        $("slGraphMailRemove").addEventListener("click", remove);
        $("slGraphMailTest").addEventListener("click", testMail);
        window.addEventListener("fdai:locale-change", render);
        window.addEventListener("hashchange", openFromHash);
        window.addEventListener("fdai:panelchange", (ev) => {
          if (ev?.detail?.panelId === "settings-integrations") hydrate().then(openFromHash);
        });
        render();
        if (visible()) hydrate().then(openFromHash);
      });
    })();
