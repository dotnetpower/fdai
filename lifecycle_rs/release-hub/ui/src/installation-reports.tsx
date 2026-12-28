import { useEffect, useState } from "preact/hooks";

/** What one environment said about itself after its last installation or update. */
export type InstallationReport = {
  installation_key: string;
  subscription_id: string;
  release_version: string;
  region: string;
  operation: "install" | "update";
  first_reported_at: string;
  last_reported_at: string;
};
export type ReportsReadback = { source_origin: string; reports: InstallationReport[]; total: number };

const pageSize = 20;

function record(value: unknown): value is Record<string, unknown> {
  return value !== null && typeof value === "object" && !Array.isArray(value);
}
function isReport(value: unknown): value is InstallationReport {
  return record(value) && typeof value.installation_key === "string" && /^[0-9a-f]{64}$/.test(value.installation_key)
    && typeof value.subscription_id === "string" && value.subscription_id.length > 0
    && typeof value.release_version === "string" && value.release_version.length > 0
    && typeof value.region === "string" && (value.operation === "install" || value.operation === "update")
    && typeof value.first_reported_at === "string" && Number.isFinite(Date.parse(value.first_reported_at))
    && typeof value.last_reported_at === "string" && Number.isFinite(Date.parse(value.last_reported_at));
}

export function parseReports(body: unknown, expectedOrigin?: string): ReportsReadback {
  if (!record(body) || body.schema_version !== "fdai.release.installation-reports.v1"
    || typeof body.source_origin !== "string"
    || (expectedOrigin !== undefined && body.source_origin !== expectedOrigin)
    || typeof body.total !== "number" || !Number.isSafeInteger(body.total) || body.total < 0
    || !Array.isArray(body.reports) || body.reports.length > pageSize || !body.reports.every(isReport)) {
    throw new Error("Invalid installation reports response.");
  }
  return { source_origin: body.source_origin, reports: body.reports, total: body.total };
}

/** The page around this list explains 401 and 403, because its other list needs the same sign-in. */
export function reportsFailure(error: unknown): "hidden" | "unsupported" | "failed" {
  const status = record(error) ? error.status : undefined;
  if (status === 401 || status === 403) return "hidden";
  return status === 404 ? "unsupported" : "failed";
}

/** Every environment that reported an installation or update, with or without a serial. */
export function ReportedInstallations({ locale, revision, read }: {
  locale: "en" | "ko";
  /** Changes when the page is refreshed or the person signs in. */
  revision: string;
  read: (offset: number) => Promise<ReportsReadback>;
}) {
  const t = (en: string, ko: string) => locale === "ko" ? ko : en;
  const [offset, setOffset] = useState(0);
  const [readback, setReadback] = useState<ReportsReadback | null>(null);
  const [failure, setFailure] = useState<ReturnType<typeof reportsFailure> | null>(null);
  const [loading, setLoading] = useState(true);
  useEffect(() => {
    let active = true;
    setLoading(true);
    setFailure(null);
    read(offset).then(result => {
      if (active) setReadback(result);
    }).catch((error: unknown) => {
      if (!active) return;
      setReadback(null);
      setFailure(reportsFailure(error));
    }).finally(() => { if (active) setLoading(false); });
    return () => { active = false; };
  }, [offset, revision]);

  if (failure === "hidden") return null;
  const date = (value: string) => new Date(value).toLocaleString(locale);
  return <section class="reported-installations" aria-labelledby="reported-installations-title">
    <h2 id="reported-installations-title">{t("Installed environments", "설치된 환경")}{readback && ` (${readback.total})`}</h2>
    <p>{t(
      "Environments that reported an installation or update from this Release Hub, with or without a serial.",
      "이 Release Hub에서 설치하거나 업데이트했다고 알린 환경입니다. 시리얼 없이 설치한 환경도 포함합니다.",
    )}</p>
    {loading && !readback && <p role="status">{t("Loading installed environments...", "설치된 환경을 불러오는 중입니다.")}</p>}
    {failure === "unsupported" && <p class="note">{t(
      "The production Release Hub doesn't keep these reports yet. They appear after it is updated.",
      "운영 Release Hub가 아직 이 보고를 받지 않습니다. 운영 허브를 업데이트하면 표시됩니다.",
    )}</p>}
    {failure === "failed" && <p role="alert" class="error">{t(
      "Installed environments couldn't be loaded. Refresh to try again.",
      "설치된 환경을 불러오지 못했습니다. 새로고침해 다시 시도하세요.",
    )}</p>}
    {readback && readback.total === 0 && <p>{t(
      "No environment has reported yet. An existing environment appears after its next update.",
      "아직 알린 환경이 없습니다. 이미 설치된 환경은 다음 업데이트 뒤에 표시됩니다.",
    )}</p>}
    {readback && readback.reports.length > 0 && <div class="request-table" role="region"
      aria-label={t("Installed environments", "설치된 환경")} tabIndex={0}>
      <table><caption>{t("Unverified: each row is what the installer reported",
        "미확인: 설치 프로그램이 알린 내용이며 확인된 정보가 아닙니다.")}</caption>
        <thead><tr>{[t("Environment", "환경"), t("Subscription", "구독"), t("Version", "버전"), t("Region", "리전"),
          t("Last report", "최근 보고"), t("First report", "첫 보고")].map(title => <th scope="col" key={title}>{title}</th>)}</tr></thead>
        <tbody>{readback.reports.map(row => <tr key={row.installation_key}>
          <td><code title={row.installation_key}>{row.installation_key.slice(0, 8)}</code></td>
          <td class="request-subscription">{row.subscription_id}</td>
          <td>{row.release_version}</td><td>{row.region}</td>
          <td>{date(row.last_reported_at)}<small>{row.operation === "update" ? t("Update", "업데이트") : t("Installation", "설치")}</small></td>
          <td>{date(row.first_reported_at)}</td>
        </tr>)}</tbody>
      </table>
    </div>}
    {readback && (offset > 0 || readback.total > pageSize) && <nav aria-label={t("Installed environment pages", "설치된 환경 페이지")}>
      <button type="button" disabled={loading || offset === 0} onClick={() => setOffset(offset - pageSize)}>{t("Previous", "이전")}</button>{" "}
      <button type="button" disabled={loading || offset + pageSize >= readback.total} onClick={() => setOffset(offset + pageSize)}>{t("Next", "다음")}</button>
    </nav>}
  </section>;
}
