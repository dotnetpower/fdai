// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { useState } from "preact/hooks";
import { hubApi, HubApiError, type InstallationDetail } from "../api";
import { tr, useHubLocale } from "../locale";
import { waitingRelease } from "../update-policy";

/** How this installation takes new releases, and the release that waits for a person. */
export function UpdatePolicyPanel({ installation, onChanged }: {
  installation: InstallationDetail;
  onChanged: (message: string) => void;
}) {
  const [locale] = useHubLocale();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const policy = installation.settings.upgrade_policy;
  if (!policy) return null;
  const id = installation.installation_id;
  const held = installation.open_plan ? null : waitingRelease(installation.last_evaluation);
  const waiting = held?.release;

  async function run(action: () => Promise<unknown>, message: string) {
    setBusy(true);
    setError("");
    try {
      await action();
      onChanged(message);
    } catch (cause) {
      setError(cause instanceof HubApiError
        ? tr(locale, `The Hub refused this (${cause.reasonCode}). Refresh the page and try again.`,
            `Hub가 요청을 거절했습니다(${cause.reasonCode}). 화면을 새로 고친 뒤 다시 시도하세요.`)
        : tr(locale, "The result is unknown. Refresh the page before you try again.",
            "결과를 확인하지 못했습니다. 화면을 새로 고친 뒤 다시 시도하세요."));
    } finally {
      setBusy(false);
    }
  }

  const setPolicy = (next: "auto" | "manual") => run(
    async () => {
      const { settings_digest } = await hubApi.getExecutionSettings(id);
      await hubApi.setUpgradePolicy(id, settings_digest, next);
    },
    next === "auto"
      ? tr(locale, "New releases are now installed automatically.", "이제 새 릴리스를 자동으로 설치합니다.")
      : tr(locale, "New releases now wait for your approval.", "이제 새 릴리스는 승인을 기다립니다."),
  );

  return (
    <section class="catalog-panel" aria-label={tr(locale, "Update method", "업데이트 방식")}>
      <h2 class="panel-title">
        {tr(locale, "Update method", "업데이트 방식")}{" "}
        <span class="hint">
          {policy === "manual"
            ? tr(locale, "Manual approval", "직접 승인")
            : policy === "patch-only-auto"
            ? tr(locale, "Automatic for patches only", "패치만 자동")
            : tr(locale, "Automatic", "자동")}
        </span>
      </h2>
      {waiting && (
        <p class="note">
          {held?.waitsFor === "window"
            ? tr(locale, `${waiting} starts in the next maintenance window. Approve it to start now.`,
                `${waiting} 릴리스는 다음 유지보수 시간에 시작합니다. 승인하면 지금 바로 시작합니다.`)
            : tr(locale, `${waiting} waits for your approval. The update starts right after it.`,
                `${waiting} 릴리스가 승인을 기다립니다. 승인하면 바로 업데이트를 시작합니다.`)}
        </p>
      )}
      <p class="note">
        {policy === "manual"
          ? tr(locale, "If you switch to automatic, the newest release starts at once.",
              "자동으로 바꾸면 가장 새로운 릴리스를 바로 설치하기 시작합니다.")
          : tr(locale, "If you switch to manual, an update that already started continues.",
              "직접 승인으로 바꿔도 이미 시작한 업데이트는 계속됩니다.")}
      </p>
      {error && <p class="banner fail" role="alert">{error}</p>}
      <div class="acts">
        {waiting && (
          <button type="button" class="btn primary" disabled={busy}
            onClick={() => run(() => hubApi.approveUpgrade(id, waiting),
              tr(locale, `Update to ${waiting} approved.`, `${waiting} 업데이트를 승인했습니다.`))}>
            {tr(locale, `Approve the update to ${waiting}`, `${waiting} 업데이트 승인`)}
          </button>
        )}
        <button type="button" class="btn" disabled={busy}
          onClick={() => setPolicy(policy === "manual" ? "auto" : "manual")}>
          {policy === "manual"
            ? tr(locale, "Switch to automatic", "자동으로 바꾸기")
            : tr(locale, "Switch to manual approval", "직접 승인으로 바꾸기")}
        </button>
      </div>
    </section>
  );
}
