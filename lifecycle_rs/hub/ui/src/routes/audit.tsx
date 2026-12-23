import { useState } from "preact/hooks";
import { hubApi } from "../api";
import { AsyncBoundary } from "../components/async-boundary";
import { Badge } from "../components/badge";
import { EmptyState } from "../components/empty-state";
import { Link } from "../components/link";
import { formatTimestamp } from "../format";
import { useAsync } from "../hooks/use-async";
import { tr, useHubLocale } from "../locale";
import { installationPath } from "../router";

const AUDIT_ACTION_LABELS: Readonly<Record<string, readonly [string, string]>> = {
  bootstrap_plan_created: ["Bootstrap plan created", "부트스트랩 계획 생성"],
  bootstrap_plan_approved: ["Bootstrap plan approved", "부트스트랩 계획 승인"],
  bootstrap_plan_declined: ["Bootstrap plan declined", "부트스트랩 계획 취소"],
  bootstrap_plan_applied: ["Bootstrap plan applied", "부트스트랩 계획 적용"],
  bootstrap_plan_aborted: ["Bootstrap plan aborted", "부트스트랩 계획 중단"],
  bootstrap_session_reset: ["Bootstrap session reset", "부트스트랩 세션 초기화"],
  release_hub_endpoint_changed: ["Release Hub endpoint changed", "Release Hub 엔드포인트 변경"],
  release_hub_endpoint_reset: ["Release Hub endpoint reset", "Release Hub 엔드포인트 초기화"],
  release_hub_provision: ["Release Hub plan provisioned", "Release Hub 계획 발급"],
  release_hub_catalog_synced: ["Release Hub catalog synced", "Release Hub 카탈로그 동기화"],
  bootstrap_plan_resumed: ["Bootstrap plan resumed", "부트스트랩 계획 재개"],
  bootstrap_plan_verified: ["Bootstrap readiness verified", "부트스트랩 준비 검증"],
  catalog_adopted: ["Catalog adopted", "카탈로그 채택"],
  catalog_imported: ["Catalog imported", "카탈로그 가져오기"],
  catalog_trust_approved: ["Catalog trust approved", "카탈로그 신뢰 승인"],
  bundle_imported: ["Offline bundle imported", "오프라인 번들 가져오기"],
  enrollment_submitted: ["Enrollment requested", "등록 요청 제출"],
  enrollment_approved: ["Enrollment approved", "등록 승인"],
  enrollment_rejected: ["Enrollment rejected", "등록 거부"],
  plan_issued: ["Upgrade plan issued", "업그레이드 계획 발급"],
  channel_updated: ["Channel updated", "채널 변경"],
  installation_registered: ["Installation registered", "설치 환경 등록"],
  execution_settings_updated: ["Execution settings updated", "실행 설정 변경"],
};

function formatAuditAction(action: string, locale: "en" | "ko"): string {
  const known = AUDIT_ACTION_LABELS[action];
  if (known) return locale === "ko" ? known[1] : known[0];
  const spaced = action.replace(/_/g, " ");
  return spaced.charAt(0).toUpperCase() + spaced.slice(1);
}

function isSyntheticAuditScope(installationId: string): boolean {
  const normalized = installationId.trim().toLowerCase();
  return (
    normalized === "hub" ||
    normalized === "bootstrap-local" ||
    normalized.startsWith("bootstrap-")
  );
}

export function AuditPage() {
  const [locale] = useHubLocale();
  const [installationFilter, setInstallationFilter] = useState("");
  const [appliedFilter, setAppliedFilter] = useState("");
  const [copiedSeq, setCopiedSeq] = useState<number | null>(null);
  const auditState = useAsync(
    () => hubApi.listAudit(appliedFilter, 100),
    [appliedFilter],
  );

  async function handleCopyHash(sequence: number, hash: string) {
    try {
      await navigator.clipboard.writeText(hash);
      setCopiedSeq(sequence);
      window.setTimeout(() => {
        setCopiedSeq((current) => (current === sequence ? null : current));
      }, 1500);
    } catch {
      // Clipboard unavailable in restricted contexts
    }
  }

  return (
    <div class="inventory-page" lang={locale}>
      <div class="m-head">
        <div>
          <h1>{tr(locale, "Hash-chained audit", "해시 체인 감사 기록")}</h1>
          <div class="sub">
            {tr(
              locale,
              "Append-only Hub lifecycle audit records with cryptographic chain verification.",
              "암호화 해시 체인으로 무결성을 검증하는 추가 전용 Hub 수명 주기 감사 기록입니다.",
            )}
          </div>
        </div>
        <div class="acts">
          <button
            type="button"
            class="btn"
            disabled={auditState.status === "loading" || auditState.refreshing}
            onClick={auditState.reload}
          >
            {tr(locale, "Refresh", "새로 고침")}
          </button>
        </div>
      </div>

      <form
        class="table-toolbar"
        onSubmit={(event) => {
          event.preventDefault();
          setAppliedFilter(installationFilter.trim());
        }}
      >
        <label for="audit-installation-filter">
          {tr(locale, "Filter by installation", "설치 ID 필터")}
        </label>
        <input
          id="audit-installation-filter"
          class="input"
          value={installationFilter}
          placeholder={tr(locale, "e.g. prod-korea", "예: prod-korea")}
          onInput={(event) => setInstallationFilter(event.currentTarget.value)}
        />
        <button type="submit" class="btn">
          {tr(locale, "Apply filter", "필터 적용")}
        </button>
        {appliedFilter && (
          <button
            type="button"
            class="btn"
            onClick={() => {
              setInstallationFilter("");
              setAppliedFilter("");
            }}
          >
            {tr(locale, "Clear", "초기화")}
          </button>
        )}
      </form>

      <AsyncBoundary state={auditState} layout="table">
        {(data) => (
          <>
            <div class="callout">
              <strong>
                {tr(locale, "Chain integrity:", "체인 무결성:")}{" "}
                <Badge variant={data.chain_intact ? "ok" : "fail"}>
                  {data.chain_intact
                    ? tr(locale, "Verified intact", "무결성 검증됨")
                    : tr(locale, "Chain mismatch detected", "체인 불일치 감지됨")}
                </Badge>
              </strong>
              <p>
                {tr(
                  locale,
                  "Every record hashes its sequence, timestamp, action, installation, subject, and previous record hash. Secret values and customer operational payloads never enter this store.",
                  "모든 레코드는 순번, 타임스탬프, 작업, 설치 ID, 대상 및 이전 레코드 해시를 함께 해시합니다. 비밀 값과 운영 데이터는 이 저장소에 기록되지 않습니다.",
                )}
              </p>
            </div>
            {data.records.length === 0 ? (
              <EmptyState
                title={tr(locale, "No audit records match this view.", "조건에 맞는 감사 기록이 없습니다.")}
              >
                {tr(
                  locale,
                  "Records are appended when an operator or an installation changes lifecycle state.",
                  "운영자 또는 설치 환경이 수명 주기 상태를 변경하면 기록이 추가됩니다.",
                )}
              </EmptyState>
            ) : (
              <div class="table-scroll">
                <table class="t" aria-label={tr(locale, "Audit records", "감사 기록 목록")}>
                  <thead>
                    <tr>
                      <th scope="col">{tr(locale, "Seq", "순번")}</th>
                      <th scope="col">{tr(locale, "Recorded", "기록 시각")}</th>
                      <th scope="col">{tr(locale, "Action", "작업")}</th>
                      <th scope="col">{tr(locale, "Installation", "설치")}</th>
                      <th scope="col">{tr(locale, "Subject", "대상")}</th>
                      <th scope="col">{tr(locale, "Record hash", "레코드 해시")}</th>
                    </tr>
                  </thead>
                  <tbody>
                    {data.records.map((record) => (
                      <tr key={record.sequence}>
                        <td class="mono">#{record.sequence}</td>
                        <td>{formatTimestamp(record.recorded_at, undefined, locale)}</td>
                        <td title={record.action}>
                          <span>{formatAuditAction(record.action, locale)}</span>
                        </td>
                        <td>
                          {isSyntheticAuditScope(record.installation_id) ? (
                            <span class="mono soft">{record.installation_id}</span>
                          ) : (
                            <Link href={installationPath(record.installation_id)}>
                              {record.installation_id}
                            </Link>
                          )}
                        </td>
                        <td class="mono inventory-value" style={{ whiteSpace: "nowrap" }}>{record.subject}</td>
                        <td class="mono inventory-value" title={record.record_hash}>
                          <div class="lc-hash-cell">
                            <span>{record.record_hash.slice(0, 16)}...</span>
                            <button
                              type="button"
                              class="btn lc-copy-hash-btn"
                              aria-label={tr(locale, `Copy full hash for record #${record.sequence}`, `레코드 #${record.sequence} 전체 해시 복사`)}
                              onClick={() => void handleCopyHash(record.sequence, record.record_hash)}
                            >
                              {copiedSeq === record.sequence
                                ? tr(locale, "Copied ✓", "복사됨 ✓")
                                : tr(locale, "Copy", "복사")}
                            </button>
                          </div>
                        </td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            )}
          </>
        )}
      </AsyncBoundary>
    </div>
  );
}
