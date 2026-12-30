// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

/* FDAI Console v1 - Settings: what the operations policy screen shows and what its detail drawer says.
 * 04 reads /api/v1/settings/runtime and hands the answer over; 02 checks and saves the values. */
(function () {
  "use strict";

  const P = window.fdaiPeoplePanels;
  const { t, num, data, failed } = P;
  const byId = (id) => document.getElementById(id);
  const saved = () => data("runtime")?.data || null;
  const hours = (minutes) => t(`${num(minutes / 60)}시간`, `${num(minutes / 60)} hours`);

  const HINTS = {
    slTurnBudget: () => t("10~300초. 저장한 값이 없으면 일반 모델은 22초, 심층 추론 모델은 35초입니다.", "10 to 300 seconds. Without a saved value it is 22 seconds, or 35 for deep reasoning models."),
    slBatchConcurrency: () => t("1~4개. 이보다 많은 토론은 시작하지 않습니다. 저장한 값이 없으면 1개입니다.", "1 to 4. No more discussions than this are started. Without a saved value it is 1."),
    slApprovalExpiry: () => t("이 시간이 지난 요청은 승인할 수 없고, 아무것도 실행하지 않습니다.", "After this time a request can no longer be approved and nothing is carried out."),
  };
  const COST = "slCostAlertMin";
  HINTS[COST] = () => t("하루 비용이 이 금액보다 적게 늘면 알림 없이 기록만 남깁니다. 0이면 모두 알립니다.", "A smaller rise of the daily cost is written down without an alert. With 0 every rise sends one.");
  const HINT_BOX = { [COST]: "slCostAlertMinHint", slTurnBudget: "slTurnBudgetHint", slBatchConcurrency: "slBatchConcHint", slApprovalExpiry: "slApprovalExpiryHint" };

  /** The line under a value. bad: the value cannot be saved, so say what is allowed. */
  function hint(id, bad) {
    const box = byId(HINT_BOX[id]);
    if (!box) return;
    box.classList.toggle("sl-hint-err", Boolean(bad));
    box.textContent = bad ? (id === COST ? t("0 이상의 정수를 입력해야 저장합니다.", "Enter a whole number of 0 or more to save it.") : id === "slTurnBudget" ? t("10에서 300 사이의 정수를 입력해야 저장합니다.", "Enter a whole number from 10 to 300 to save it.") : t("1에서 4 사이의 정수를 입력해야 저장합니다.", "Enter a whole number from 1 to 4 to save it.")) : HINTS[id]();
  }

  const label = (id) => byId(id)?.selectedOptions?.[0]?.textContent?.trim() || "";

  /** The approval time and the scope of automation that wait for a confirmation. */
  function changes() {
    return [["slAutonomyProfile", t("자동화 실행 범위", "How far automation goes")], ["slApprovalExpiry", t("승인 요청의 유효 시간", "Time to answer an approval request")]]
      .map(([id, name]) => {
        const select = byId(id);
        const before = select?.getAttribute("data-initial-value") || "";
        if (!select || select.value === before) return "";
        const old = Array.from(select.options).find((o) => o.value === before)?.textContent?.trim() || before;
        return `${name}: ${old} → ${label(id)}`;
      })
      .filter(Boolean)
      .join(" · ");
  }

  function ownRestart() {
    const own = byId("slOwnRestartSwitch");
    const on = own?.getAttribute("aria-checked") === "true";
    if (!own || on === (own.getAttribute("data-initial-checked") === "true")) return "";
    return on ? t("이제 승인자는 본인이 요청한 재시작을 다른 사람의 확인 없이 승인할 수 있습니다.", "Approvers can now approve a restart that they asked for, without a second person.") : t("본인이 요청한 재시작도 다른 사람이 승인해야 합니다.", "A restart needs another person's approval again.");
  }

  function drawRisk() {
    const box = byId("slRuntimeRiskSummary");
    if (box) box.textContent = [changes(), ownRestart()].filter(Boolean).join(" · ") || t("지금의 실행 범위, 유효 시간, 장애 알림 상태에서 저장하려면 확인이 필요합니다.", "Saving with the current scope, time limit or alert setting needs your confirmation.");
  }

  function draw() {
    P.notice("slRuntimeNotice", failed("runtime") ? t("저장된 운영 정책을 불러오지 못했습니다. 아래 값은 기본값이며, 지금 적용된 값과 다를 수 있습니다.", "The saved policy could not be loaded. The values below are defaults and may differ from what applies now.") : "");
    const d = saved();
    const count = byId("slRuntimeRevBadge");
    if (count) count.textContent = !d ? "" : d.revision > 0 ? t(`마지막 저장 ${P.when(d.updated_at)}`, `Last saved ${P.when(d.updated_at)}`) : t("아직 바꾼 적 없음", "Never changed");
    Object.keys(HINTS).forEach((id) => hint(id, byId(id)?.getAttribute("aria-invalid") === "true"));
    drawRisk();
  }

  const REVIEW = () => ({ label: t("자동화 적용 심사 보기", "See the review of automation"), href: "/governance/promotion-gates" });
  const audit = () => ({ label: t("운영 이력 보기", "Open the audit history"), href: "/evidence/audit" });
  const ON = () => ({ text: t("항상 켜짐", "Always on"), tone: "live" });

  function describe(id) {
    const d = saved();
    const isSaved = (value) => (!d ? { text: t("미측정", "Not measured"), tone: "neutral" } : value ? { text: t("저장한 값", "Saved value"), tone: "live" } : { text: t("기본값", "Default"), tone: "neutral" });
    const state = (value) => [t("값의 출처", "Where the value comes from"), !d ? "" : value ? t("이 화면에서 저장함", "Saved on this screen") : t("저장한 값이 없어 기본값을 씀", "Nothing is saved, so the default applies"), t("정책을 읽지 못함", "the policy was not read")];
    const when = [t("마지막 저장", "Last saved"), !d ? "" : d.revision > 0 ? P.when(d.updated_at) : t("바꾼 적 없음", "Never changed"), t("정책을 읽지 못함", "the policy was not read")];
    const who = d?.updated_by ? [t("저장한 사람", "Saved by"), d.updated_by_name || window.fdaiV1Humanize?.account?.(d.updated_by) || d.updated_by] : null;
    const refs = d ? [[t("정책 버전", "Policy version"), d.revision]] : [];
    const confirm = t("바꾸면 확인을 받은 뒤 저장합니다.", "A change is saved after you confirm it.");
    const direct = t("바꾸면 바로 저장합니다.", "A change is saved at once.");
    const views = {
      "policy:autonomy-profile": () => ({
        title: t("자동화 실행 범위", "How far automation goes"),
        badge: isSaved(d?.autonomy_profile),
        summary: byId("slAutonomyProfile")?.value === "strict-readonly" ? t("지금은 조회만 합니다. 승인한 조치도 실행하지 않습니다.", "It only views now. Even approved actions are not carried out.") : t("승인자 한 명이 승인한 조치만 실행합니다. 새 자동화는 관찰만 하면서 시작합니다.", "Only actions approved by one approver are carried out. New automation only watches at first."),
        facts: [[t("지금 값", "Current value"), label("slAutonomyProfile")], state(d?.autonomy_profile), when, who],
        next: { text: t(`비상시에 모든 실행을 멈추려면 '조회만'을 고르세요. ${confirm}`, `Choose 'View only' to stop every action in an emergency. ${confirm}`), links: [audit()] },
      }),
      "policy:approval-expiry": () => ({
        title: t("승인 요청의 유효 시간", "Time to answer an approval request"),
        badge: isSaved(d?.approval_expiry_measured),
        summary: t("이 시간 안에 승인하지 않으면 요청은 끝나고, 아무것도 실행하지 않습니다.", "A request that nobody approves in this time ends and nothing is carried out."),
        facts: [[t("지금 값", "Current value"), hours(Number(byId("slApprovalExpiry")?.value || 4320))], state(d?.approval_expiry_measured), when, who],
        next: { text: confirm, links: [{ label: t("승인 대기 보기", "Open the approvals"), href: "/operations/hil-queue" }, audit()] },
      }),
      "policy:own-restart-approval": () => {
        const own = d?.own_restart_approval;
        const on = own?.enabled === true;
        const name = own?.by_name || window.fdaiV1Humanize?.account?.(own?.by) || own?.by || "";
        return {
          title: t("본인이 요청한 재시작을 직접 승인", "Approve a restart that you asked for"),
          badge: !d ? { text: t("미측정", "Not measured"), tone: "neutral" } : on ? { text: t("켜짐", "On"), tone: "sre" } : { text: t("꺼짐 (기본)", "Off (default)"), tone: "live" },
          summary: on ? t("승인자가 본인이 요청한 재시작을 직접 승인할 수 있습니다. 재시작이 아닌 변경은 다른 사람이 승인해야 합니다.", "An approver can approve a restart that they asked for. Any other change needs another person.") : t("재시작도 요청한 사람이 아닌 다른 사람이 승인해야 합니다.", "A restart also needs the approval of somebody else than the person who asked."),
          facts: [
            [own ? (on ? t("켠 사람", "Turned on by") : t("끈 사람", "Turned off by")) : t("바꾼 사람", "Changed by"), !d ? "" : own ? name : t("바꾼 적 없음", "Never changed"), t("정책을 읽지 못함", "the policy was not read")],
            own?.at_ms ? [on ? t("켠 시각", "Turned on at") : t("끈 시각", "Turned off at"), P.when(new Date(own.at_ms).toISOString())] : null,
          ],
          next: { text: on ? t("승인할 사람이 둘 이상이면 끄는 편이 안전합니다. 본인이 승인한 재시작은 운영 이력에서 확인하세요.", "Turn it off when two or more people can approve. The audit history shows every restart that somebody approved themselves.") : t(`승인할 사람이 한 명뿐일 때만 켜세요. ${confirm}`, `Turn it on only when a single person can approve. ${confirm}`), links: [audit()] },
        };
      },
      "policy:availability-policy": () => {
        const on = byId("slOutageAlertSwitch")?.getAttribute("aria-checked") !== "false";
        return {
          title: t("리소스 장애 알림", "Alerts for resource outages"),
          badge: on ? { text: t("켜짐", "On"), tone: "live" } : { text: t("꺼짐", "Off"), tone: "sre" },
          summary: on ? t("Azure가 리소스 장애를 보고하면 긴급 알림을 보냅니다.", "Sends an urgent alert when Azure reports a resource outage.") : t("Azure가 장애를 보고해도 알림을 보내지 않습니다.", "No alert is sent even when Azure reports an outage."),
          facts: [when, who],
          next: { text: on ? t("장애 알림을 다른 도구로 받을 때만 끄세요.", "Turn it off only when another tool sends these alerts.") : t("이 알림을 다른 도구로 받지 않는다면 켜 두세요.", "Turn it on unless another tool sends these alerts."), links: [{ label: t("알림 채널 보기", "Open the alert channels"), href: "/settings/integrations" }] },
        };
      },
      "policy:cost-alert-min": () => {
        const amount = d?.cost_alert_min ?? d?.cost_alert_min_default;
        return {
          title: t("알림을 보내는 최소 비용 증가", "Smallest cost rise that sends an alert"),
          badge: isSaved(d?.cost_alert_min != null),
          summary: t("하루 비용이 평소보다 이 금액 이상 늘 때만 알립니다. 더 작은 증가는 비용 거버넌스에 기록만 남깁니다.", "An alert is sent only when the daily cost rises by this amount or more. A smaller rise is only written down in cost governance."),
          facts: [[t("지금 값", "Current value"), amount == null ? "" : t(`하루 ${num(amount)} ${d.cost_currency || "USD"}`, `${num(amount)} ${d.cost_currency || "USD"} a day`), t("정책을 읽지 못함", "the policy was not read")], state(d?.cost_alert_min != null), when],
          next: { text: t(`작은 비용도 알림으로 받으려면 0으로 낮추세요. ${direct}`, `Lower it to 0 to get an alert for small amounts too. ${direct}`), links: [{ label: t("비용 거버넌스 보기", "Open cost governance"), href: "/overview/cost-governance" }] },
        };
      },
      "policy:turn-budget": () => ({
        title: t("에이전트 토론 한 차례의 시간 제한", "Time limit for one round of agent discussion"),
        badge: isSaved(d?.turn_budget_sec != null),
        summary: t("에이전트 하나가 답을 내는 데 쓸 수 있는 가장 긴 시간입니다. 넘으면 그 차례를 끝냅니다.", "The longest time one agent may take to answer. After that its turn ends."),
        facts: [[t("지금 값", "Current value"), d?.turn_budget_sec != null ? t(`${d.turn_budget_sec}초`, `${d.turn_budget_sec} seconds`) : t("일반 모델 22초, 심층 추론 모델 35초", "22 seconds, or 35 for deep reasoning models")], state(d?.turn_budget_sec != null), [t("고를 수 있는 값", "Allowed values"), t("10~300초", "10 to 300 seconds")], when],
        next: { text: direct },
      }),
      "policy:batch-concurrency": () => ({
        title: t("동시에 하는 에이전트 토론", "Agent discussions at the same time"),
        badge: isSaved(d?.batch_concurrency_measured),
        summary: t("늘리면 여러 사건을 함께 분석하지만, AI 모델의 분당 사용량도 늘어납니다.", "More discussions analyze more cases at once, but use more of the AI model's limit per minute."),
        facts: [[t("지금 값", "Current value"), t(`${d?.batch_concurrency ?? 1}개`, String(d?.batch_concurrency ?? 1))], state(d?.batch_concurrency_measured), [t("고를 수 있는 값", "Allowed values"), t("1~4개", "1 to 4")], when],
        next: { text: direct },
      }),
      "policy:shadow-invariant": () => ({
        title: t("새 자동화는 관찰만 하면서 시작합니다", "New automation only watches at first"),
        badge: ON(),
        summary: t("심사를 통과하기 전까지 제안만 기록하고 실제로 바꾸지 않습니다. 안전을 위해 이 화면에서 끌 수 없습니다.", "Until it passes the review, it writes down suggestions and changes nothing. It cannot be turned off here, for safety."),
        next: { text: t("실제로 실행하게 하려면 자동화 적용 심사를 통과해야 합니다.", "It must pass the review of automation before it carries out changes."), links: [REVIEW()] },
      }),
      "policy:no-zero-invariant": () => ({
        title: t("답이 없으면 거부하고, 값이 없으면 0으로 쓰지 않습니다", "No answer means no, and no data is not zero"),
        badge: ON(),
        summary: t("시간 안에 답이 없는 승인 요청은 거부합니다. 읽지 못한 값을 0으로 쓰면 정상처럼 보이므로 '미측정'으로 표시합니다.", "A request without an answer in time is refused. A value that could not be read would look normal as 0, so it is shown as not measured."),
        next: { text: t("'미측정'이 보이면 수집 상태를 확인하세요.", "Check the data collection when you see 'Not measured'."), links: [{ label: t("시스템 상태 진단 보기", "Open the system check"), href: "/settings/diagnostics" }] },
      }),
    };
    const view = views[id];
    if (!view) return null;
    const item = view();
    return { ...item, facts: (item.facts || []).filter(Boolean), refs };
  }

  window.fdaiPolicyScreen = { hint, drawRisk };
  P.screen("settings-runtime", { sources: ["runtime"], draw, describe });
})();
