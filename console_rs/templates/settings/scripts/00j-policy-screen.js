// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

/* FDAI Console v1 - Settings: what the operations policy screen shows. Each policy is changed in its row.
 * 04 reads /api/v1/settings/runtime and hands the answer over; 02 checks and saves the values. */
(function () {
  "use strict";

  const P = window.fdaiPeoplePanels;
  const { t, data, failed } = P;
  const byId = (id) => document.getElementById(id);
  const saved = () => data("runtime")?.data || null;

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
    const person = (name, id) => name || window.fdaiV1Humanize?.account?.(id) || id || "";
    if (count) count.textContent = !d ? "" : d.revision > 0 ? [t(`마지막 저장 ${P.when(d.updated_at)}`, `Last saved ${P.when(d.updated_at)}`), person(d.updated_by_name, d.updated_by)].filter(Boolean).join(" · ") : t("아직 바꾼 적 없음", "Never changed");
    const own = d?.own_restart_approval, by = byId("slOwnRestartBy");
    if (by) {
      const who = own && person(own.by_name, own.by), at = own?.at_ms ? P.when(new Date(own.at_ms).toISOString()) : "";
      by.hidden = !who;
      by.textContent = who ? [own.enabled ? t(`켠 사람 ${who}`, `Turned on by ${who}`) : t(`끈 사람 ${who}`, `Turned off by ${who}`), at].filter(Boolean).join(" · ") : "";
    }
    Object.keys(HINTS).forEach((id) => hint(id, byId(id)?.getAttribute("aria-invalid") === "true"));
    drawRisk();
  }

  window.fdaiPolicyScreen = { hint, drawRisk };
  // Every policy is changed in its own row, so there is no detail drawer.
  P.screen("settings-runtime", { sources: ["runtime"], draw, describe: () => null });
})();
