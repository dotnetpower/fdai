// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { useEffect, useState } from "preact/hooks";
import { hubApi, type InstallationDetail, type ReleaseInventoryItem } from "../api";
import { visibleStandardChannels } from "../channels";
import { freshnessBadgeVariant, freshnessLabel, resolveReportFreshness } from "../fleet-metrics";
import { formatRelative, formatTimestamp } from "../format";
import { tr, useHubLocale } from "../locale";
import { deployPath, planPath } from "../router";
import { waitingRelease } from "../update-policy";
import { Badge, HealthBadge } from "./badge";
import { ChannelBadges } from "./channel-badges";
import { Link } from "./link";

type StepState = "done" | "active" | "waiting" | "warn";

interface PipelineStep {
  readonly number: number;
  readonly title: string;
  readonly detail: string;
  readonly state: StepState;
}

export function InstallationPipeline({
  installation,
  releases,
  devChannelEnabled = false,
  onUpdated,
}: {
  installation: InstallationDetail;
  releases: readonly ReleaseInventoryItem[] | null;
  devChannelEnabled?: boolean;
  onUpdated: (message: string) => void;
}) {
  const [locale] = useHubLocale();
  const [channelDraft, setChannelDraft] = useState(installation.settings.channel);
  const [channelBusy, setChannelBusy] = useState(false);
  const [channelError, setChannelError] = useState("");
  const [recomputeBusy, setRecomputeBusy] = useState(false);
  const channelOptions = visibleStandardChannels(devChannelEnabled);

  useEffect(() => {
    setChannelDraft(installation.settings.channel);
  }, [installation.installation_id, installation.settings.channel]);

  const freshness = resolveReportFreshness({
    report_freshness: installation.report_freshness,
    current_release: installation.current_release,
    reported_at: installation.reported_at,
  });
  const openPlan = installation.open_plan;
  const targetReleaseId =
    openPlan?.target_release_id ?? installation.last_evaluation?.target_release_id ?? null;
  const currentReleaseObj = releases?.find((r) => r.release_id === installation.current_release) ?? null;
  const targetReleaseObj = releases?.find((r) => r.release_id === targetReleaseId) ?? null;
  const latestReport = installation.reports[0] ?? null;

  const hasCurrent = Boolean(installation.current_release);
  const matchesTarget = Boolean(hasCurrent && targetReleaseId && installation.current_release === targetReleaseId);
  const evalPassed = Boolean(
    installation.last_evaluation &&
      (installation.last_evaluation.outcome === "issued" ||
        installation.last_evaluation.outcome === "up-to-date" ||
        installation.last_evaluation.outcome === "unchanged"),
  );

  // An open approval is no warning, and the step says it instead of the raw outcome.
  const held = openPlan ? null : waitingRelease(installation.last_evaluation);

  const steps: readonly PipelineStep[] = [
    {
      number: 1,
      title: tr(locale, "Enrolled", "1. 환경 등록"),
      detail: tr(
        locale,
        `${installation.settings.region} · ${installation.settings.channel}`,
        `${installation.settings.region} · ${installation.settings.channel}`,
      ),
      state: "done",
    },
    {
      number: 2,
      title: tr(locale, "Catalog & constraints", "2. 카탈로그·제약 평가"),
      detail: held
        ? held.waitsFor === "approval"
          ? tr(locale, `v${held.release} · awaiting approval`, `v${held.release} · 승인 대기`)
          : tr(locale, `v${held.release} · waits for the maintenance window`, `v${held.release} · 유지보수 시간 대기`)
        : installation.last_evaluation
        ? tr(
            locale,
            `${installation.last_evaluation.outcome} (${formatRelative(installation.last_evaluation.evaluated_at, new Date(), locale)})`,
            `${installation.last_evaluation.outcome} (${formatRelative(installation.last_evaluation.evaluated_at, new Date(), locale)})`,
          )
        : tr(locale, "Not evaluated yet", "아직 평가되지 않음"),
      state: held ? "active" : evalPassed ? "done" : installation.last_evaluation ? "warn" : "waiting",
    },
    {
      number: 3,
      title: tr(locale, "Signed Plan issued", "3. 서명 Plan 발급"),
      detail: openPlan
        ? (() => {
            const parsedExp = Date.parse(openPlan.expires_at);
            const isExpired = !Number.isNaN(parsedExp) && parsedExp <= Date.now();
            const rel = formatRelative(openPlan.expires_at, new Date(), locale);
            return isExpired
              ? tr(
                  locale,
                  `v${openPlan.target_release_id} · expired ${rel}`,
                  `v${openPlan.target_release_id} · ${rel} 만료됨`,
                )
              : tr(
                  locale,
                  `v${openPlan.target_release_id} · expires ${rel}`,
                  `v${openPlan.target_release_id} · ${rel} 만료 예정`,
                );
          })()
        : matchesTarget
        ? tr(locale, `Up to date (v${installation.current_release})`, `최신 적용됨 (v${installation.current_release})`)
        : tr(locale, "No open Plan", "열린 계획 없음"),
      state: openPlan ? "active" : matchesTarget ? "done" : "waiting",
    },
    {
      number: 4,
      title: tr(locale, "Agent applied & verified", "4. 에이전트 적용·검증 보고"),
      detail: hasCurrent
        ? tr(
            locale,
            `v${installation.current_release} (${freshnessLabel(freshness, locale)})`,
            `v${installation.current_release} (${freshnessLabel(freshness, locale)})`,
          )
        : openPlan
        ? tr(locale, "Awaiting Installation Agent report", "설치 에이전트 보고 대기 중")
        : tr(locale, "No runtime state reported yet", "런타임 상태 미보고"),
      state: matchesTarget && installation.health === "healthy" ? "done" : hasCurrent ? "active" : openPlan ? "warn" : "waiting",
    },
  ];

  async function handleChannelSwitch() {
    if (channelBusy || channelDraft === installation.settings.channel) return;
    setChannelBusy(true);
    setChannelError("");
    try {
      await hubApi.updateInstallationChannel(installation.installation_id, channelDraft);
      onUpdated(
        tr(
          locale,
          `Channel updated to ${channelDraft} and constraints re-evaluated.`,
          `구독 채널을 ${channelDraft}로 변경하고 배포 적격성을 재평가했습니다.`,
        ),
      );
    } catch (failure) {
      setChannelError(
        failure instanceof Error
          ? failure.message
          : tr(locale, "Could not update channel.", "채널 변경에 실패했습니다."),
      );
    } finally {
      setChannelBusy(false);
    }
  }

  async function handleRecompute() {
    if (recomputeBusy) return;
    setRecomputeBusy(true);
    setChannelError("");
    try {
      await hubApi.recomputeInstallation(installation.installation_id);
      onUpdated(
        tr(
          locale,
          "Re-evaluated installation against the accepted catalog.",
          "수락된 카탈로그 기준으로 설치 환경을 재평가했습니다.",
        ),
      );
    } catch (failure) {
      setChannelError(
        failure instanceof Error
          ? failure.message
          : tr(locale, "Re-evaluation failed.", "재평가에 실패했습니다."),
      );
    } finally {
      setRecomputeBusy(false);
    }
  }

  return (
    <div class="lc-pipeline-stack">
      <section class="lc-panel" aria-label={tr(locale, "Release delivery pipeline", "릴리스 적용 파이프라인")}>
        <div class="lc-panel-head">
          <div>
            <h2 class="panel-title">{tr(locale, "Release delivery pipeline", "릴리스 적용 파이프라인")}</h2>
            <p class="note">
              {tr(
                locale,
                "Plan issuance and verified runtime state stay strictly separate until the Installation Agent reports observed effects.",
                "계획 발급과 실제 런타임 설치 상태는 엄격히 구분되며, 설치 에이전트가 독립 검증 결과를 보고해야 현재 버전으로 반영됩니다.",
              )}
            </p>
          </div>
          <div class="acts">
            <button type="button" class="btn" disabled={recomputeBusy} onClick={() => void handleRecompute()}>
              {recomputeBusy
                ? tr(locale, "Evaluating...", "재평가 중...")
                : tr(locale, "Re-evaluate now", "즉시 재평가")}
            </button>
            <Link
              href={deployPath({
                mode: "upgrade",
                installation: installation.installation_id,
                channel: installation.settings.channel,
                release: targetReleaseId ?? undefined,
              })}
              class="btn primary"
            >
              {tr(locale, "Issue / Change Plan", "계획 발급 · 변경")}
            </Link>
          </div>
        </div>

        <ol class="lc-stepper">
          {steps.map((step) => (
            <li key={step.number} class={`lc-step lc-step--${step.state}`}>
              <div class="lc-step-head">
                <span class={`lc-step-dot lc-step-dot--${step.state}`} aria-hidden="true">
                  {step.state === "done" ? "✓" : step.number}
                </span>
                <strong class="lc-step-title">{step.title}</strong>
              </div>
              <div class="lc-step-detail">{step.detail}</div>
            </li>
          ))}
        </ol>

        {!hasCurrent && (
          <div class="lc-agent-wait-box" role="status">
            <div>
              <strong>
                {openPlan
                  ? tr(
                      locale,
                      `Why is Current Release empty? Plan ${openPlan.plan_id} (v${openPlan.target_release_id}) is waiting for the Installation Agent.`,
                      `현재 버전이 미보고인 이유: 계획 ${openPlan.plan_id}(v${openPlan.target_release_id})가 설치 에이전트 실행·보고를 기다리고 있습니다.`,
                    )
                  : tr(
                      locale,
                      "No runtime release has been reported by this installation yet.",
                      "이 설치 환경에서 아직 런타임 릴리스 상태가 보고되지 않았습니다.",
                    )}
              </strong>
              <p class="note">
                {tr(
                  locale,
                  "Issuing a Plan does not deploy workloads by itself. Connect the cluster's Installation Agent (or provision a new Azure environment via Deploy & Connect) so the agent fetches the signed Plan and posts verified state.",
                  "계획 발급만으로 워크로드가 자동 설치되지 않습니다. 클러스터의 설치 에이전트를 연결하거나 '설치 · 배포 마법사'에서 Azure 환경을 프로비전하면 에이전트가 서명된 계획을 적용하고 검증된 상태를 보고합니다.",
                )}
              </p>
            </div>
            <div class="acts">
              {openPlan && (
                <Link href={planPath(installation.installation_id, openPlan.plan_id)} class="btn">
                  {tr(locale, "Inspect open Plan", "열린 계획 확인")}
                </Link>
              )}
              <Link
                href={deployPath({
                  mode: "enroll",
                  installation: installation.installation_id,
                  channel: installation.settings.channel,
                })}
                class="btn"
              >
                {tr(locale, "Agent connection guide", "에이전트 연결 가이드")}
              </Link>
            </div>
          </div>
        )}
      </section>

      <section class="lc-diff-grid" aria-label={tr(locale, "Installed vs Target Release", "현재 설치 버전과 목표 계획 비교")}>
        <article class="lc-diff-card">
          <div class="lc-diff-head">
            <span class="lc-kicker">{tr(locale, "CURRENT REPORTED STATE", "현재 보고된 설치 상태")}</span>
            <Badge variant={freshnessBadgeVariant(freshness)}>{freshnessLabel(freshness, locale)}</Badge>
          </div>
          <div class="lc-diff-ver">
            {installation.current_release ? `v${installation.current_release}` : tr(locale, "Not reported", "미보고")}
          </div>
          <div class="lc-diff-meta">
            <HealthBadge health={installation.health} />
            <span class="soft">
              {tr(locale, "Last state:", "최근 상태:")}{" "}
              {formatTimestamp(installation.reported_at, undefined, locale)}
            </span>
          </div>
          <dl class="lc-mini-kv">
            <div>
              <dt>{tr(locale, "Region", "리전")}</dt>
              <dd class="mono">{installation.settings.region}</dd>
            </div>
            <div>
              <dt>{tr(locale, "Schema rev", "스키마 개정")}</dt>
              <dd class="mono">{installation.schema_revision}</dd>
            </div>
            <div>
              <dt>{tr(locale, "Components", "모듈 수")}</dt>
              <dd>
                {currentReleaseObj
                  ? `${new Set(currentReleaseObj.images.map((i) => i.component)).size}`
                  : `${installation.entities.length}`}
              </dd>
            </div>
          </dl>
          {latestReport && (
            <p class="note">
              {tr(locale, "Latest plan report:", "최근 계획 보고:")}{" "}
              <span class="mono">{latestReport.outcome}</span> ({latestReport.reason_code})
            </p>
          )}
        </article>

        <article class="lc-diff-card">
          <div class="lc-diff-head">
            <span class="lc-kicker">{tr(locale, "TARGET PLAN & CHANNEL", "목표 계획 및 구독 채널")}</span>
            {openPlan ? (
              <Badge variant="info">{tr(locale, "Open Plan", "열린 계획")}</Badge>
            ) : (
              <Badge variant="mute">{tr(locale, "No open Plan", "계획 없음")}</Badge>
            )}
          </div>
          <div class="lc-diff-ver">
            {targetReleaseId ? `v${targetReleaseId}` : tr(locale, "None", "없음")}
          </div>
          <div class="lc-diff-meta">
            <ChannelBadges channels={[installation.settings.channel]} />
            {targetReleaseObj?.platform_tag && <span class="badge">{targetReleaseObj.platform_tag}</span>}
          </div>
          <dl class="lc-mini-kv lc-mini-kv--plan">
            <div>
              <dt>{tr(locale, "Plan ID", "계획 ID")}</dt>
              <dd class="mono">
                {openPlan ? (
                  <Link
                    href={planPath(installation.installation_id, openPlan.plan_id)}
                    class="lc-mini-kv-plan-id"
                    title={openPlan.plan_id}
                  >
                    {openPlan.plan_id}
                  </Link>
                ) : (
                  "\u2013"
                )}
              </dd>
            </div>
            <div>
              <dt>{tr(locale, "Version range", "버전 범위")}</dt>
              <dd class="mono">{installation.settings.version_range}</dd>
            </div>
            <div>
              <dt>{tr(locale, "Target images", "대상 컴포넌트")}</dt>
              <dd>{targetReleaseObj ? `${targetReleaseObj.images.length}` : "\u2013"}</dd>
            </div>
          </dl>

          <div class="lc-channel-switcher">
            <label for="inst-channel-switch">
              {tr(locale, "Subscription ring", "구독 채널 전환")}
            </label>
            <div class="lc-channel-switcher-row">
              <select
                id="inst-channel-switch"
                class="input"
                value={channelDraft}
                onChange={(e) => setChannelDraft(e.currentTarget.value)}
              >
                {channelOptions.map((ch) => (
                  <option key={ch} value={ch}>
                    {ch}
                  </option>
                ))}
                {!channelOptions.includes(installation.settings.channel) && (
                  <option value={installation.settings.channel}>{installation.settings.channel}</option>
                )}
              </select>
              <button
                type="button"
                class="btn"
                disabled={channelBusy || channelDraft === installation.settings.channel}
                onClick={() => void handleChannelSwitch()}
              >
                {channelBusy
                  ? tr(locale, "Saving...", "저장 중...")
                  : tr(locale, "Apply channel", "채널 적용")}
              </button>
            </div>
            {channelError && <p class="note fail-text">{channelError}</p>}
          </div>
        </article>
      </section>
    </div>
  );
}
