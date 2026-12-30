// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

    /* ---------------- AZURE ALERT INTAKE (Settings > integrations) ---------------- */
    // Read-only: shows Core's status and copyable Terraform settings. The card has no input field, so
    // it cannot receive a secret, and it creates nothing in Azure.
    (() => {
      const mm = window.fdaiMandatoryMonitoring;
      const { el, tr } = mm;
      const $ = (id) => document.getElementById(id);
      const STATUS_URL = "/api/v1/operations/mandatory-monitoring-alert-intake";
      const POLL_MS = 5000;
      const CHECK_LIMIT_MS = 5 * 60 * 1000;
      const openFromHash = mm.linkedCard("slAzureAlertIntakeCard");
      let payload = null;
      let option = "event_hub";
      /** `{phase: "waiting"|"arrived"|"timeout"|"lost", baseline, deadline, timer}` */
      let check = null;

      const status = () => payload?.status || null;
      const isLocal = () => Boolean(status()?.local_venue) && status()?.mode === "none";

      function timeText(ms) {
        const n = Number(ms);
        if (!Number.isFinite(n) || n <= 0) return tr("없음", "None yet");
        return new Date(n).toLocaleString(mm.isEn() ? "en-US" : "ko-KR");
      }
      function countText(n) {
        return typeof n === "number" ? n.toLocaleString(mm.isEn() ? "en-US" : "ko-KR") : tr("알 수 없음", "Unknown");
      }
      function modeText(mode) {
        if (mode === "event_hub") return tr("Event Hub (Entra ID 인증)", "Event Hub (Entra ID sign-in)");
        if (mode === "webhook") return tr("웹훅", "Webhook");
        return tr("설정 안 됨", "Not set up");
      }
      function badgeMeta() {
        const s = status();
        if (!payload) return ["neutral", tr("확인 중", "Checking")];
        if (!s) return ["neutral", tr("상태를 알 수 없음", "Status unknown")];
        if (isLocal()) return ["neutral", tr("로컬에서는 해당 없음", "Not applicable locally")];
        if (s.mode === "none") return ["neutral", tr("설정 안 됨", "Not set up")];
        return s.connected ? ["live", tr("연결됨", "Connected")] : ["sre", tr("연결 안 됨", "Not connected")];
      }

      function statusView() {
        if (!payload) return [el("p", { cls: "mm-muted", text: tr("상태를 불러오는 중", "Loading status") })];
        const s = status();
        if (!s) {
          return [mm.notice(tr("경보 수신 상태를 확인하지 못했습니다", "Could not read the alert intake status"), mm.unavailableText(payload.availability), hydrate)];
        }
        if (isLocal()) {
          return [el("p", { text: tr("FDAI가 이 컴퓨터에서 실행 중이라 Azure가 경보를 보낼 수 없습니다. 탐지는 주기 조회로 계속되며 조치할 것은 없습니다.", "FDAI runs on this computer, so Azure cannot send alerts to it. Detection continues by polling, and there is nothing to fix.") })];
        }
        const direct = s.activity_log_direct;
        const facts = [
          [tr("수신 방식", "Method"), modeText(s.mode)],
          [tr("마지막 경보", "Last alert"), timeText(s.last_alert_ms)],
          [tr("마지막 경보 규칙", "Last alert rule"), s.last_alert_rule || tr("없음", "None yet")],
          [tr("받은 경보 / 전달한 경보", "Alerts received / passed on"), `${countText(s.alerts_received)} / ${countText(s.alerts_dispatched)}`],
          [tr("마지막 오류", "Last error"), s.last_error || tr("없음", "None")],
        ];
        if (s.mode === "event_hub" && s.topic) facts.splice(1, 0, ["Event Hub", s.topic]);
        if (s.mode === "webhook") {
          facts.splice(1, 0, [tr("웹훅 인증", "Webhook sign-in"), s.webhook_auth_configured ? tr("설정됨", "Configured") : tr("설정 안 됨: 경보가 거부됩니다", "Not configured: alerts are refused")]);
        }
        if (direct) {
          facts.push([tr("Activity Log 주기 조회", "Activity Log polling"), tr(`구독 ${direct.subscriptions_total}개 중 ${direct.subscriptions_ok}개 정상`, `${direct.subscriptions_ok} of ${direct.subscriptions_total} subscriptions readable`)]);
        }
        return [el("dl", { cls: "mm-facts" }, facts.flatMap(([k, v]) => [el("dt", { text: k }), el("dd", { text: v })]))];
      }

      /** Compares server values only, so a wrong browser clock cannot fake an arrival. */
      function arrivedSince(base, now) {
        const last = Number(now.last_alert_ms) || 0;
        if (last > (Number(base.last_alert_ms) || 0)) return true;
        // A Core restart resets the counter; a smaller number is never an arrival.
        return typeof base.alerts_received === "number" && now.alerts_received > base.alerts_received;
      }
      function stopCheck(phase) {
        if (!check) return;
        window.clearTimeout(check.timer);
        check = phase ? { ...check, phase } : null;
      }
      async function startCheck() {
        stopCheck(null);
        await hydrate();
        const s = status();
        if (!s) return;
        check = { phase: "waiting", baseline: s, deadline: Date.now() + CHECK_LIMIT_MS, timer: 0 };
        schedule();
        renderCheck();
        $("slAzureAlertCheckBtn")?.focus();
      }
      function schedule() {
        const mine = check;
        mine.timer = window.setTimeout(async () => {
          await hydrate();
          if (check !== mine) return;
          if (!status()) stopCheck("lost");
          else if (arrivedSince(mine.baseline, status())) stopCheck("arrived");
          else if (Date.now() >= mine.deadline) stopCheck("timeout");
          else schedule();
          renderCheck();
        }, POLL_MS);
      }
      function checkMessage() {
        switch (check?.phase) {
          case "waiting":
            return tr("새 경보를 기다리는 중입니다. 5초마다 확인하며 5분 뒤 멈춥니다.", "Waiting for a new alert. Checking every 5 seconds for up to 5 minutes.");
          case "arrived":
            return tr(`새 경보가 도착했습니다: ${status()?.last_alert_rule || "-"}, ${timeText(status()?.last_alert_ms)}`, `A new alert arrived: ${status()?.last_alert_rule || "-"}, ${timeText(status()?.last_alert_ms)}`);
          case "timeout":
            return tr("5분 동안 새 경보가 오지 않았습니다. Action Group 테스트 결과와 위의 마지막 오류를 확인하세요.", "No new alert arrived in 5 minutes. Check the Action Group test result and the last error above.");
          case "lost":
            return tr("확인 도중 상태를 읽지 못해 도착 여부를 알 수 없습니다. 다시 시작하세요.", "The status became unreadable during the check, so arrival is unknown. Start again.");
          default:
            return "";
        }
      }
      function renderCheck() {
        const host = $("slAzureAlertIntakeCheck");
        const s = status();
        if (!check && (!s || s.mode === "none")) {
          host.replaceChildren();
          return;
        }
        const waiting = check?.phase === "waiting";
        const hadFocus = document.activeElement?.id === "slAzureAlertCheckBtn";
        const group = s?.mode === "webhook"
          ? tr("웹훅이 연결된 Action Group", "the Action Group that has the webhook")
          : tr("이름이 -fdai-eh로 끝나는 Action Group", "the Action Group whose name ends in -fdai-eh");
        // The live region is kept across renders so screen readers announce each change once.
        let live = $("slAzureAlertCheckLive");
        if (!live) live = el("p", { id: "slAzureAlertCheckLive", role: "status" });
        host.replaceChildren(
          el("h4", { text: tr("수신 확인", "Receipt check") }),
          el("p", { cls: "mm-muted", text: tr(`확인을 시작한 뒤 Azure Portal의 Monitor > Alerts > Action groups에서 ${group}을 열고 Test를 누르세요.`, `Start the check, then in the Azure Portal open Monitor > Alerts > Action groups, open ${group}, and press Test.`) }),
          el("div", { cls: "mm-row" }, el("button", {
            type: "button", cls: "cs-btn cs-btn-sm", id: "slAzureAlertCheckBtn", "data-action-surface": "none",
            text: waiting ? tr("중지", "Stop") : tr("확인 시작", "Start check"),
            on: {
              click: () => {
                if (check?.phase === "waiting") {
                  stopCheck(null);
                  renderCheck();
                } else {
                  startCheck();
                }
              },
            },
          })),
          live
        );
        const message = checkMessage();
        if (live.textContent !== message) live.textContent = message;
        if (hadFocus) $("slAzureAlertCheckBtn").focus();
      }

      function eventHubSetup(tf) {
        return [
          el("p", { text: tr("비밀 값 없이 관리 ID로 연결합니다. 기존 알림과 별도인 Action Group을 추가하므로 지금 받는 알림은 그대로 유지됩니다.", "Connects with a managed identity, without a secret. It adds a separate Action Group, so the notifications you get today do not change.") }),
          el("p", { cls: "mm-muted", text: tr("Action Group 관리 ID는 Azure 미리 보기 기능입니다.", "The Action Group managed identity is an Azure preview feature.") }),
          el("h5", { text: tr("1단계: 수신 켜기", "Step 1: turn on the intake") }),
          mm.codeBlock(tf.event_hub),
          el("h5", { text: tr("2단계: FDAI가 먼저 걸러내기", "Step 2: let FDAI filter first") }),
          ...(payload.event_hub_receipt_observed && tf.event_hub_verified
            ? [
              el("p", { text: tr("Event Hub로 경보가 도착했습니다. 이 값을 추가하면 맥락 판단이 필요한 높음 경보를 기본 그룹에 바로 보내지 않고 FDAI가 먼저 걸러냅니다.", "An alert arrived through the Event Hub. With this setting, High alerts that need context go to FDAI for filtering instead of straight to the primary group.") }),
              mm.codeBlock(tf.event_hub_verified),
            ]
            : [el("p", { cls: "mm-muted", text: tr("1단계를 적용하고 수신 확인에서 테스트 경보가 도착하면 여기에 설정이 표시됩니다.", "The setting appears here after you apply step 1 and a test alert arrives in the receipt check.") })]),
        ];
      }
      function webhookSetup(tf) {
        return [
          el("p", { text: tr("Azure가 접속할 수 있는 공개 FDAI 주소가 필요합니다. 기본 배포에는 공개 주소가 없으므로 Event Hub를 권장합니다.", "Needs an FDAI address that Azure can reach from the internet. The default deployment has none, so Event Hub is recommended.") }),
          el("p", { cls: "mm-muted", text: tr("alert_webhook_url은 비밀 값일 수 있습니다. 이 화면이나 파일에 입력하지 말고 CI 비밀 저장소에서 전달하세요.", "alert_webhook_url can be a secret. Do not enter it here or in a file; pass it from your CI secret store.") }),
          mm.codeBlock(tf.webhook),
        ];
      }
      function renderSetup() {
        const host = $("slAzureAlertIntakeSetup");
        const tf = payload?.terraform;
        if (!tf) {
          delete host.dataset.renderKey;
          host.replaceChildren();
          return;
        }
        // Polling re-reads the status every few seconds; leave the settings alone unless they changed.
        const key = JSON.stringify([tf, option, mm.isEn(), payload.event_hub_receipt_observed]);
        if (host.dataset.renderKey === key) return;
        host.dataset.renderKey = key;
        const previous = host.querySelector("details");
        const wasOpen = previous ? previous.open : status()?.mode === "none" && !isLocal();
        const focused = document.activeElement?.getAttribute?.("data-mm-option");
        const choice = (key, label) => el("button", {
          type: "button", cls: `cs-quick-chip${option === key ? " is-active" : ""}`, "aria-pressed": String(option === key),
          "data-mm-option": key, "data-action-surface": "none", text: label,
          on: { click: () => { option = key; renderSetup(); } },
        });
        host.replaceChildren(el(
          "details",
          { open: wasOpen },
          el("summary", { text: tr("Terraform 설정 보기", "Show Terraform settings") }),
          el(
            "div",
            { cls: "mm-stack" },
            el("p", { cls: "mm-muted", text: tr("이 콘솔은 Azure 리소스를 만들지 않습니다. 설정을 복사해 배포 파이프라인에서 적용하세요.", "This console does not create Azure resources. Copy the settings and apply them in your deployment pipeline.") }),
            el("div", { cls: "mm-row", role: "group", "aria-label": tr("수신 방식 선택", "Choose the intake method") },
              choice("event_hub", tr("Event Hub (권장)", "Event Hub (recommended)")),
              choice("webhook", tr("웹훅", "Webhook"))),
            option === "event_hub" ? eventHubSetup(tf) : webhookSetup(tf)
          )
        ));
        if (focused) host.querySelector(`[data-mm-option="${focused}"]`)?.focus();
      }

      function render() {
        $("slAzureAlertIntakeTitle").textContent = tr("Azure 경보 수신", "Azure alert intake");
        $("slAzureAlertIntakeDesc").textContent = tr(
          "FDAI는 Azure를 주기적으로 조회해 이미 이벤트를 탐지합니다. 경보 수신을 켜면 탐지까지 걸리는 시간이 줄어듭니다.",
          "FDAI already detects events by polling Azure. Alert intake shortens the delay."
        );
        $("slAzureAlertIntakeRefresh").textContent = tr("새로고침", "Refresh");
        mm.setBadge($("slAzureAlertIntakeBadge"), ...badgeMeta());
        $("slAzureAlertIntakeStatus").replaceChildren(...statusView());
        renderCheck();
        renderSetup();
        if (payload) window.fdaiPeoplePanels.set("intake", { status: status(), badge: badgeMeta() });
      }

      async function hydrate() {
        try {
          payload = await mm.getJson(STATUS_URL);
        } catch (_e) {
          payload = { availability: "request_failed", status: null, terraform: payload?.terraform };
        }
        render();
      }

      mm.onReady(() => {
        if (!$("slAzureAlertIntakeCard")) return;
        const visible = () => !$("slAzureAlertIntakeCard").closest(".panel-view")?.hidden;
        $("slAzureAlertIntakeRefresh").addEventListener("click", hydrate);
        window.addEventListener("fdai:locale-change", render);
        window.addEventListener("hashchange", openFromHash);
        window.addEventListener("fdai:panelchange", (ev) => {
          if (ev?.detail?.panelId === "settings-integrations") hydrate().then(openFromHash);
          else stopCheck(null);
        });
        render();
        if (visible()) hydrate().then(openFromHash);
      });
    })();
