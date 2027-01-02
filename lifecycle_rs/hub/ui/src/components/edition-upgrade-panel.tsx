// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { useMemo, useState } from "preact/hooks";
import { hubApi, type EditionUpgradeCandidate, type EditionUpgradeReadiness } from "../api";
import { AsyncBoundary } from "./async-boundary";
import { Badge } from "./badge";
import { useAsync } from "../hooks/use-async";
import { tr, useHubLocale } from "../locale";

const EDITION_LABELS: Readonly<Record<string, { en: string; ko: string }>> = {
  "lite-observe-alert": { en: "Lite — Observe & Alert (Free)", ko: "Lite — 관찰 · 알림 (무료)" },
  "standard-sre": { en: "Standard SRE", ko: "Standard SRE" },
  "full-enterprise": { en: "Full Enterprise (All domains)", ko: "Full Enterprise (전체 도메인)" },
  "role-sre-agent": { en: "Role: SRE Agent", ko: "역할: SRE 에이전트" },
  "role-change-management": { en: "Role: Change Management", ko: "역할: 변경 관리" },
  "role-security-watch": { en: "Role: Security Watch", ko: "역할: 보안 감시" },
  "role-finops-cost": { en: "Role: FinOps & Cost", ko: "역할: FinOps · 비용" },
};

export function labelForEdition(id: string | null | undefined, locale: "en" | "ko"): string {
  if (!id) return tr(locale, "Not reported (assumed Lite)", "미보고 (Lite 기본값)");
  const entry = EDITION_LABELS[id];
  return entry ? tr(locale, entry.en, entry.ko) : id;
}

export function canSubmitEditionUpgrade(params: {
  installationId: string;
  selectedCandidate: EditionUpgradeCandidate | null;
  data: EditionUpgradeReadiness;
  carrierB64: string;
  allowTrialWatermark: boolean;
  confirmation: string;
  submitting: boolean;
}): boolean {
  const {
    installationId,
    selectedCandidate,
    data,
    carrierB64,
    allowTrialWatermark,
    confirmation,
    submitting,
  } = params;
  if (submitting || selectedCandidate === null || selectedCandidate.is_current) {
    return false;
  }
  const needsEntitlement = selectedCandidate.requires_entitlement;
  const entitlementSatisfied =
    !needsEntitlement ||
    data.entitlement_staged ||
    data.entitlement_status === "active-full" ||
    carrierB64.trim().length > 0 ||
    allowTrialWatermark;
  return entitlementSatisfied && confirmation.trim() === installationId;
}

export function buildCliUpgradeCommands(params: {
  targetEdition: string;
  runtime: "aca" | "aks";
  releaseHubUrl: string;
}): {
  migrateDbCmd: string;
  expandTopologyCmd: string;
  inPlaceCliCmd: string;
} {
  const rt = params.runtime === "aks" ? "aks" : "aca";
  const hubUrl = params.releaseHubUrl.trim() || "https://hub.msfdai.com";
  return {
    migrateDbCmd: `# 1. Self-hosted -> Managed PostgreSQL (zero-data-loss + audit hash-chain verification)\nbash scripts/deployment/azure/migrate-db-to-managed.sh \\\n  --resource-group <your-existing-rg> --runtime ${rt} --dry-run`,
    expandTopologyCmd: `# 2. Expand Enterprise workloads + CronJobs with dedicated uami-fdai-executor\nbash scripts/deployment/azure/expand-enterprise-topology.sh \\\n  --resource-group <your-existing-rg> --edition ${params.targetEdition} --runtime ${rt} \\\n  --image-tag <your-version> --release-hub-url ${hubUrl} --dry-run`,
    inPlaceCliCmd: `bash scripts/deployment/azure/deploy-console-azure.sh \\\n  --upgrade-edition ${params.targetEdition} \\\n  --attach-upgrade-profile \\\n  --runtime ${rt} \\\n  --resource-group <your-existing-rg> \\\n  --release-hub-url ${hubUrl}`,
  };
}

export function EditionUpgradePanel({
  installationId,
  onUpgraded,
}: {
  installationId: string;
  onUpgraded: (message: string) => void;
}) {
  const [locale] = useHubLocale();
  const state = useAsync<EditionUpgradeReadiness>(
    () => hubApi.getEditionUpgradeReadiness(installationId),
    [installationId],
  );
  const [targetEdition, setTargetEdition] = useState("full-enterprise");
  const [carrierB64, setCarrierB64] = useState("");
  const [allowTrialWatermark, setAllowTrialWatermark] = useState(false);
  const [overrideMaintenanceWindow, setOverrideMaintenanceWindow] = useState(false);
  const [reason, setReason] = useState("");
  const [confirmation, setConfirmation] = useState("");
  const [submitting, setSubmitting] = useState(false);
  const [error, setError] = useState<string | null>(null);

  // Carrier rotation state (distinct-approver receipt required by transport-only invariant)
  const [rotateCarrierB64, setRotateCarrierB64] = useState("");
  const [rotateApprover, setRotateApprover] = useState("");
  const [rotateReason, setRotateReason] = useState("");
  const [rotating, setRotating] = useState(false);
  const [rotateError, setRotateError] = useState<string | null>(null);

  const selectedCandidate = useMemo(() => {
    if (state.status !== "ready") return null;
    return state.data.candidates.find((c) => c.to_edition === targetEdition) ?? null;
  }, [state, targetEdition]);

  async function submitUpgrade(e: Event, canSubmit: boolean) {
    e.preventDefault();
    if (!canSubmit || submitting) return;
    setError(null);
    setSubmitting(true);
    try {
      const resp = await hubApi.approveEditionUpgrade(installationId, {
        target_edition: targetEdition,
        confirmation: confirmation.trim(),
        allow_trial_watermark: allowTrialWatermark,
        override_maintenance_window: overrideMaintenanceWindow,
        tier: targetEdition === "lite-observe-alert" ? "lite" : "enterprise",
        ...(reason.trim() ? { reason: reason.trim() } : {}),
        ...(carrierB64.trim() ? { carrier_b64: carrierB64.trim() } : {}),
      });
      setConfirmation("");
      setCarrierB64("");
      state.reload();
      onUpgraded(
        resp.open_plan
          ? tr(
              locale,
              `Signed edition-upgrade Plan ${resp.open_plan.plan_id} issued for ${targetEdition}.`,
              `${targetEdition} 전환용 서명 계획 ${resp.open_plan.plan_id}이 발급되었습니다.`,
            )
          : tr(
              locale,
              `Edition upgrade to ${targetEdition} recorded (${resp.evaluation.outcome}).`,
              `${targetEdition} 에디션 업그레이드가 기록되었습니다 (${resp.evaluation.outcome}).`,
            ),
      );
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setSubmitting(false);
    }
  }

  async function submitCarrierRotation(e: Event, previousSignature: string, carrierTier: string) {
    e.preventDefault();
    if (
      rotating ||
      !rotateCarrierB64.trim() ||
      !rotateApprover.trim() ||
      rotateReason.trim().length < 3
    ) {
      return;
    }
    setRotateError(null);
    setRotating(true);
    try {
      await hubApi.stageEntitlementHandoff(installationId, {
        carrier_b64: rotateCarrierB64.trim(),
        tier: carrierTier,
        rotation_receipt: {
          previous_signature: previousSignature,
          approved_by: rotateApprover.trim(),
          reason: rotateReason.trim(),
        },
      });
      setRotateCarrierB64("");
      setRotateApprover("");
      setRotateReason("");
      state.reload();
      onUpgraded(
        tr(
          locale,
          "Entitlement carrier rotated with distinct-approver receipt.",
          "별도 승인자 영수증으로 Entitlement 캐리어가 교체되었습니다.",
        ),
      );
    } catch (err) {
      setRotateError(err instanceof Error ? err.message : String(err));
    } finally {
      setRotating(false);
    }
  }

  return (
    <section aria-label={tr(locale, "Edition and Entitlement", "에디션 및 라이선스")}>
      <h2 class="panel-title">
        {tr(locale, "Edition & Entitlement Upgrade", "에디션 및 라이선스 업그레이드")}
      </h2>
      <p class="note">
        {tr(
          locale,
          "Upgrade a Lite installation in place to Standard SRE or Full Enterprise without losing database records. The Hub transports opaque issuer-signed entitlement carriers only and never mints licenses.",
          "기존 데이터베이스 기록을 유지한 채 Lite 설치 환경을 Standard SRE 또는 Full Enterprise로 인플레이스 업그레이드합니다. Hub는 발급자가 서명한 불투명 Entitlement 캐리어만 전달하며 라이선스를 직접 발급하지 않습니다.",
        )}
      </p>

      <AsyncBoundary state={state}>
        {(data) => {
          const needsEntitlement = selectedCandidate?.requires_entitlement ?? true;
          const canSubmit = canSubmitEditionUpgrade({
            installationId,
            selectedCandidate,
            data,
            carrierB64,
            allowTrialWatermark,
            confirmation,
            submitting,
          });
          const cli = buildCliUpgradeCommands({
            targetEdition,
            runtime: data.runtime ?? "aca",
            releaseHubUrl: data.release_hub_url ?? "https://hub.msfdai.com",
          });

          return (
            <>
              {data.pending_release_upgrade && (
                <div class="callout" role="status">
                  <Badge variant="info">{tr(locale, "Queued after release upgrade", "릴리스 업그레이드 후 순차 실행")}</Badge>{" "}
                  {tr(
                    locale,
                    `Release upgrade to ${data.pending_release_upgrade} is currently open. Edition upgrade will be issued automatically once the release converges.`,
                    `현재 릴리스 ${data.pending_release_upgrade} 업그레이드가 진행 중입니다. 릴리스 수렴 완료 후 에디션 업그레이드 계획이 자동 발급됩니다.`,
                  )}
                </div>
              )}

              {data.open_plan && data.open_plan.plan_type === "edition-upgrade" && (
                <div class="callout" role="status">
                  <strong>
                    {tr(locale, "Active Edition-Upgrade Plan", "진행 중인 에디션 업그레이드 계획")}:{" "}
                    <code>{data.open_plan.plan_id}</code>
                  </strong>{" "}
                  <Badge variant="info">{data.open_plan.target_edition ?? targetEdition}</Badge>
                  {data.open_plan.latest_report ? (
                    <p class="note">
                      {tr(locale, "Latest Agent report", "최근 Agent 보고")}:{" "}
                      <Badge
                        variant={
                          data.open_plan.latest_report.outcome === "applied"
                            ? "ok"
                            : data.open_plan.latest_report.outcome === "failed" ||
                                data.open_plan.latest_report.outcome === "rolled-back"
                              ? "fail"
                              : "info"
                        }
                      >
                        {data.open_plan.latest_report.outcome}
                      </Badge>{" "}
                      <code>{data.open_plan.latest_report.reason_code}</code> —{" "}
                      {data.open_plan.latest_report.summary}
                    </p>
                  ) : (
                    <p class="note">
                      {tr(
                        locale,
                        "Awaiting Lifecycle Agent reconciliation and independent /readyz readback.",
                        "Lifecycle Agent 실행 및 독립 /readyz readback 대기 중입니다.",
                      )}
                    </p>
                  )}
                </div>
              )}

              <dl class="catalog-trust">
                <dt>{tr(locale, "Current edition", "현재 에디션")}</dt>
                <dd>
                  <strong>{labelForEdition(data.current_edition, locale)}</strong>{" "}
                  <code>{data.effective_current_edition}</code>
                </dd>
                <dt>{tr(locale, "Entitlement posture", "라이선스 상태")}</dt>
                <dd>
                  <Badge variant={data.entitlement_staged || data.entitlement_status === "active-full" ? "ok" : "warn"}>
                    {data.entitlement_status ?? (data.entitlement_staged ? "carrier-staged" : "lite-free")}
                  </Badge>
                  {data.entitlement_handoff?.expires_at && (
                    <span class="soft">
                      {" · "}
                      {tr(locale, "carrier expires", "캐리어 만료")}: {data.entitlement_handoff.expires_at}
                    </span>
                  )}
                </dd>
                <dt>{tr(locale, "Database placement", "데이터베이스 구성")}</dt>
                <dd>
                  {data.database_mode ?? tr(locale, "Not reported", "미보고")}
                  {data.managed_db_warning && (
                    <span class="soft">
                      {" · "}
                      {tr(
                        locale,
                        "Managed PostgreSQL is recommended before serial Enterprise enrollment.",
                        "정식 Enterprise 시리얼 등록 전 Managed PostgreSQL 이전을 권장합니다.",
                      )}
                    </span>
                  )}
                </dd>
                <dt>{tr(locale, "Lifecycle Agent", "Lifecycle Agent 상태")}</dt>
                <dd>
                  <Badge variant={data.agent_enrolled ? "ok" : "info"}>
                    {data.agent_enrolled
                      ? tr(locale, "Enrolled (automatic Plan reconciliation)", "등록됨 (자동 계획 실행)")
                      : tr(locale, "Manual CLI apply available", "수동 CLI 적용 가능")}
                  </Badge>
                </dd>
              </dl>

              <form onSubmit={(e) => void submitUpgrade(e, canSubmit)} class="command-form">
                <label class="field">
                  <span>{tr(locale, "Target edition", "목표 에디션")}</span>
                  <select
                    value={targetEdition}
                    onChange={(e) => setTargetEdition((e.target as HTMLSelectElement).value)}
                  >
                    {data.candidates.map((cand) => (
                      <option key={cand.to_edition} value={cand.to_edition}>
                        {labelForEdition(cand.to_edition, locale)} ({cand.to_panel_count}{" "}
                        {tr(locale, "menus", "메뉴")})
                        {cand.is_current ? ` — ${tr(locale, "Current", "현재")}` : ""}
                      </option>
                    ))}
                  </select>
                </label>

                {selectedCandidate && !selectedCandidate.is_current && (
                  <div class="callout">
                    <strong>
                      {tr(
                        locale,
                        `Panel scope change: ${selectedCandidate.from_panel_count} → ${selectedCandidate.to_panel_count} menus (+${selectedCandidate.added_panels.length} added, -${selectedCandidate.removed_panels.length} removed)`,
                        `메뉴 범위 변경: ${selectedCandidate.from_panel_count} → ${selectedCandidate.to_panel_count}개 (+${selectedCandidate.added_panels.length}개 추가, -${selectedCandidate.removed_panels.length}개 축소)`,
                      )}
                    </strong>
                    <p class="note">
                      {selectedCandidate.requires_entitlement
                        ? tr(
                            locale,
                            "Requires an issuer-signed opaque entitlement carrier (or explicit watermark acknowledgement).",
                            "발급자 서명 불투명 Entitlement 캐리어(또는 명시적 워터마크 인지 확인)가 필요합니다.",
                          )
                        : tr(
                            locale,
                            "Free, watermark-free Lite scope.",
                            "무료 · 워터마크 없는 Lite 범위입니다.",
                          )}
                    </p>
                    {selectedCandidate.missing_workloads && selectedCandidate.missing_workloads.length > 0 && (
                      <p class="note">
                        <Badge variant="warn">
                          {tr(locale, "Topology expansion needed for full capabilities", "전체 기능 사용 시 워크로드 확장 필요")}
                        </Badge>{" "}
                        {tr(locale, "Missing workloads", "미배포 워크로드")}:{" "}
                        <code>{selectedCandidate.missing_workloads.join(", ")}</code>
                        {selectedCandidate.requires_executor_identity && (
                          <span>
                            {" · "}
                            {tr(
                              locale,
                              "Isolated Executor uses a separate uami-fdai-executor identity (never shares uami-core/uami-console).",
                              "Isolated Executor는 별도의 uami-fdai-executor 신원을 사용하며 uami-core/uami-console 권한을 공유하지 않습니다.",
                            )}
                          </span>
                        )}
                      </p>
                    )}
                  </div>
                )}

                {needsEntitlement && !data.entitlement_staged && data.entitlement_status !== "active-full" && (
                  <>
                    <label class="field">
                      <span>
                        {tr(
                          locale,
                          "Opaque signed entitlement carrier (Base64)",
                          "서명된 불투명 Entitlement 캐리어 (Base64)",
                        )}
                      </span>
                      <textarea
                        rows={3}
                        value={carrierB64}
                        placeholder={tr(
                          locale,
                          "Paste the Release Hub / issuer-signed Base64 carrier...",
                          "Release Hub 또는 발급자가 생성한 Base64 캐리어를 붙여넣으세요...",
                        )}
                        onInput={(e) => setCarrierB64((e.target as HTMLTextAreaElement).value)}
                      />
                    </label>
                    <label class="field-inline">
                      <input
                        type="checkbox"
                        checked={allowTrialWatermark}
                        onChange={(e) =>
                          setAllowTrialWatermark((e.target as HTMLInputElement).checked)
                        }
                      />
                      <span>
                        {tr(
                          locale,
                          "Proceed without carrier (Console will show unactivated watermark until licensed)",
                          "캐리어 없이 진행 (정식 라이선스 적용 전까지 Console에 미활성 워터마크 표시)",
                        )}
                      </span>
                    </label>
                  </>
                )}

                <label class="field-inline">
                  <input
                    type="checkbox"
                    checked={overrideMaintenanceWindow}
                    onChange={(e) =>
                      setOverrideMaintenanceWindow((e.target as HTMLInputElement).checked)
                    }
                  />
                  <span>
                    {tr(
                      locale,
                      "Apply immediately outside configured maintenance windows (override)",
                      "설정된 유지보수 창(Maintenance Window) 외부에서도 즉시 적용 (우회 승인)",
                    )}
                  </span>
                </label>

                <label class="field">
                  <span>{tr(locale, "Audit reason", "감사 사유")}</span>
                  <input
                    type="text"
                    value={reason}
                    placeholder={tr(
                      locale,
                      "e.g. Upgrading Lite pilot to Full Enterprise",
                      "예: Lite 파일럿을 Full Enterprise로 전환",
                    )}
                    onInput={(e) => setReason((e.target as HTMLInputElement).value)}
                  />
                </label>

                <label class="field">
                  <span>
                    {tr(
                      locale,
                      `Type "${installationId}" to approve this edition upgrade`,
                      `에디션 업그레이드를 승인하려면 "${installationId}"을(를) 입력하세요`,
                    )}
                  </span>
                  <input
                    type="text"
                    value={confirmation}
                    placeholder={installationId}
                    onInput={(e) => setConfirmation((e.target as HTMLInputElement).value)}
                  />
                </label>

                {error && <p class="callout fail">{error}</p>}

                <div class="actions">
                  <button type="submit" class="btn primary" disabled={!canSubmit}>
                    {submitting
                      ? tr(locale, "Issuing Plan...", "계획 발급 중...")
                      : tr(locale, "Approve & Issue Edition-Upgrade Plan", "승인 및 에디션 업그레이드 계획 발급")}
                  </button>
                </div>
              </form>

              {data.entitlement_staged && data.entitlement_handoff?.signature && (
                <details style={{ marginTop: "1rem" }}>
                  <summary>
                    {tr(
                      locale,
                      "Rotate staged entitlement carrier (distinct-approver receipt required)",
                      "스테이징된 Entitlement 캐리어 교체 (별도 승인자 영수증 필요)",
                    )}
                  </summary>
                  <form
                    class="command-form"
                    style={{ marginTop: "0.75rem" }}
                    onSubmit={(e) =>
                      void submitCarrierRotation(
                        e,
                        data.entitlement_handoff?.signature ?? "",
                        data.entitlement_handoff?.tier ?? "enterprise",
                      )
                    }
                  >
                    <label class="field">
                      <span>{tr(locale, "New issuer-signed carrier (Base64)", "신규 발급자 서명 캐리어 (Base64)")}</span>
                      <textarea
                        rows={2}
                        value={rotateCarrierB64}
                        onInput={(e) => setRotateCarrierB64((e.target as HTMLTextAreaElement).value)}
                      />
                    </label>
                    <label class="field">
                      <span>{tr(locale, "Distinct approver identity", "별도 승인자 ID")}</span>
                      <input
                        type="text"
                        value={rotateApprover}
                        placeholder="security-approver@example.com"
                        onInput={(e) => setRotateApprover((e.target as HTMLInputElement).value)}
                      />
                    </label>
                    <label class="field">
                      <span>{tr(locale, "Rotation audit reason", "교체 감사 사유")}</span>
                      <input
                        type="text"
                        value={rotateReason}
                        placeholder={tr(locale, "Annual license renewal", "연간 라이선스 갱신")}
                        onInput={(e) => setRotateReason((e.target as HTMLInputElement).value)}
                      />
                    </label>
                    {rotateError && <p class="callout fail">{rotateError}</p>}
                    <div class="actions">
                      <button
                        type="submit"
                        class="btn"
                        disabled={
                          rotating ||
                          !rotateCarrierB64.trim() ||
                          !rotateApprover.trim() ||
                          rotateReason.trim().length < 3
                        }
                      >
                        {rotating
                          ? tr(locale, "Rotating...", "교체 중...")
                          : tr(locale, "Rotate Entitlement Carrier", "Entitlement 캐리어 교체")}
                      </button>
                    </div>
                  </form>
                </details>
              )}

              {(data.managed_db_warning || (selectedCandidate?.missing_workloads?.length ?? 0) > 0) && (
                <details style={{ marginTop: "1rem" }}>
                  <summary>
                    {tr(
                      locale,
                      "Track B: Managed PostgreSQL migration & Enterprise workload expansion commands",
                      "Track B: Managed PostgreSQL 무손실 이전 및 Enterprise 워크로드 확장 명령",
                    )}
                  </summary>
                  {data.managed_db_warning && <pre class="mono">{cli.migrateDbCmd}</pre>}
                  {(selectedCandidate?.missing_workloads?.length ?? 0) > 0 && (
                    <pre class="mono">{cli.expandTopologyCmd}</pre>
                  )}
                </details>
              )}

              {!data.agent_enrolled && (
                <details style={{ marginTop: "1rem" }}>
                  <summary>
                    {tr(
                      locale,
                      "CLI fallback for Lite installations without Lifecycle Agent",
                      "Lifecycle Agent 미설치 Lite 환경용 CLI 인플레이스 업그레이드 명령",
                    )}
                  </summary>
                  <pre class="mono">{cli.inPlaceCliCmd}</pre>
                </details>
              )}
            </>
          );
        }}
      </AsyncBoundary>
    </section>
  );
}
