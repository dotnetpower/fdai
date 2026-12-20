import { useEffect, useState } from "preact/hooks";
import { authenticatedFetch } from "../../../hub/ui/src/auth";

const endpoint = "/v1/customer-installations";
const pageSize = 20;

const observationFields = ["release_version", "image_digest", "observed_at", "received_at"] as const;
const installationFields = ["installation_id", "customer_name", "label", "serial_suffix", "issued_at", "expires_at"] as const;
const nullableFields = ["claimed_at", "revoked_at", "tenant_id", "subscription_id", ...observationFields] as const;
type TextFields<K extends string> = Record<K, string>;
type Observation = TextFields<typeof observationFields[number]>;
type Installation = TextFields<typeof installationFields[number]> & Record<typeof nullableFields[number], string | null>;

function isRecord(value: unknown): value is Record<string, unknown> {
  return value !== null && typeof value === "object" && !Array.isArray(value);
}

function isObservation(value: unknown): value is Observation {
  return isRecord(value) && observationFields.every(key => typeof value[key] === "string");
}

function isInstallation(value: unknown): value is Installation {
  return isRecord(value) &&
    installationFields.every(key => typeof value[key] === "string") &&
    nullableFields.every(key => value[key] === null || typeof value[key] === "string");
}

async function request(path: string, init?: RequestInit): Promise<unknown> {
  const response = await authenticatedFetch(path, { ...init, signal: AbortSignal.timeout(10_000) });
  if (!response.ok) throw new Error(`Customer installations: ${response.status}`);
  return response.json();
}

export async function listCustomerInstallations(offset: number): Promise<Installation[]> {
  const records = await request(`${endpoint}?offset=${offset}`);
  if (!Array.isArray(records) || !records.every(isInstallation)) {
    throw new Error("Invalid customer installation response.");
  }
  return records;
}

export async function issueCustomerSerial(customer_name: string, label: string) {
  const body = await request(endpoint, {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify({ customer_name, label }),
  });
  if (!isRecord(body) || typeof body.serial !== "string"
      || !/^[A-HJ-NP-Z2-9]{4}(?:-[A-HJ-NP-Z2-9]{4}){3}$/.test(body.serial)
      || typeof body.expires_at !== "string") {
    throw new Error("Invalid customer serial issuance response.");
  }
  return { serial: body.serial, expiresAt: body.expires_at };
}

export function CustomerInstallations({ locale }: { locale: "en" | "ko" }) {
  const t = (en: string, ko: string) => locale === "ko" ? ko : en;
  const [offset, setOffset] = useState(0);
  const [revision, setRevision] = useState(0);
  const [records, setRecords] = useState<Installation[] | null>(null);
  const [customer, setCustomer] = useState("");
  const [label, setLabel] = useState("");
  const [issued, setIssued] = useState<Awaited<ReturnType<typeof issueCustomerSerial>> | null>(null);
  const [copyState, setCopyState] = useState<"idle" | "copied" | "failed">("idle");
  const [busy, setBusy] = useState(false);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<"list" | "issue" | "revoke" | null>(null);
  const [confirmation, setConfirmation] = useState<Installation | null>(null);
  const [detail, setDetail] = useState<{ id: string; offset: number } | null>(null);
  const [history, setHistory] = useState<Observation[] | "error" | null>(null);

  useEffect(() => {
    let active = true;
    setLoading(true);
    listCustomerInstallations(offset).then(rows => {
      if (active) setRecords(rows);
    }).catch(() => {
      if (active) {
        setError("list");
        setRecords(null);
      }
    }).finally(() => { if (active) setLoading(false); });
    return () => { active = false; };
  }, [offset, revision]);

  useEffect(() => {
    setHistory(null);
    if (!detail) return;
    let active = true;
    request(`${endpoint}/${encodeURIComponent(detail.id)}/observations?offset=${detail.offset}`).then(rows => {
      if (!Array.isArray(rows) || !rows.every(isObservation)) throw new Error("Invalid observation history.");
      if (active) setHistory(rows);
    }).catch(() => { if (active) setHistory("error"); });
    return () => { active = false; };
  }, [detail]);

  function refresh() {
    setError(null);
    setRevision(value => value + 1);
  }

  async function issue() {
    setBusy(true);
    setError(null);
    setCopyState("idle");
    try {
      setIssued(await issueCustomerSerial(customer.trim(), label.trim()));
      setLabel("");
      setOffset(0);
      refresh();
    } catch {
      setError("issue");
    } finally {
      setBusy(false);
    }
  }

  async function revoke(record: Installation) {
    setBusy(true);
    setError(null);
    try {
      await request(`${endpoint}/${encodeURIComponent(record.installation_id)}/revoke`, { method: "POST" });
      setConfirmation(null);
      refresh();
    } catch {
      setError("revoke");
    } finally {
      setBusy(false);
    }
  }

  const date = (value: string) => new Date(value).toLocaleString(locale);
  return <>
    <div class="page-head"><div><h1>{t("Customer installations", "고객 설치본")}</h1>
      <p>{t("Issue enrollment serials and review versions reported by customer installations.", "설치 시리얼을 발급하고 고객 설치본이 보고한 버전을 확인합니다.")}</p></div>
      <button disabled={busy || loading} onClick={refresh}>{t("Refresh", "새로고침")}</button>
    </div>
    {error && <p role="alert" class="error">{error === "list"
      ? t("Customer installations unavailable. Check issuer access and registry configuration.", "고객 설치본을 불러올 수 없습니다. 발급 권한과 레지스트리 설정을 확인하세요.")
      : t("The change wasn't confirmed. Refresh and review the registry before trying again.", "변경 결과를 확인하지 못했습니다. 다시 시도하기 전에 목록을 새로고침해 결과를 확인하세요.")}</p>}
    {records && <section>
      <h2>{t("Issue installation serial", "설치 시리얼 발급")}</h2>
      <p>{t("You can issue a serial before the Azure target is known. Enrollment does not activate a license.", "Azure 대상이 정해지기 전에 발급할 수 있습니다. 설치본 등록만으로 사용권이 활성화되지는 않습니다.")}</p>
      <form class="request-filter" onSubmit={event => { event.preventDefault(); void issue(); }}>
        <label>{t("Customer", "고객")} <input required maxLength={120} value={customer} onInput={e => setCustomer(e.currentTarget.value)} /></label>
        <label>{t("Installation label", "설치본 이름")} <input required maxLength={120} value={label} onInput={e => setLabel(e.currentTarget.value)} /></label>
        <button disabled={busy || loading || error !== null || issued !== null || !customer.trim() || !label.trim()}>
          {t("Issue serial", "시리얼 발급")}
        </button>
      </form>
    </section>}
    {issued && <section aria-label={t("Issued serial", "발급한 시리얼")}>
      <div role="status">
        <p>{t("Shown once. Share privately before", "한 번만 표시합니다. 다음 시각 전에 비공개로 전달하세요:")} {date(issued.expiresAt)}</p>
        <code>{issued.serial}</code>{" "}
        <button type="button" onClick={() => {
          if (!navigator.clipboard) { setCopyState("failed"); return; }
          void navigator.clipboard.writeText(issued.serial).then(() => setCopyState("copied"), () => setCopyState("failed"));
        }}>{t("Copy", "복사")}</button>{" "}
        <button type="button" onClick={() => { setIssued(null); setCopyState("idle"); }}>{t("Hide", "숨기기")}</button>
        {copyState === "copied" && <p>{t("Copied.", "복사했습니다.")}</p>}
        {copyState === "failed" && <p>{t("Clipboard unavailable. Select and copy the serial manually.", "클립보드를 사용할 수 없습니다. 시리얼을 선택해 직접 복사하세요.")}</p>}
      </div>
    </section>}
    {loading && <p role="status">{t("Loading installations...", "설치본을 불러오는 중입니다.")}</p>}
    {records?.length === 0 && <p>{t("No installations on this page.", "이 페이지에 설치본이 없습니다.")}</p>}
    {!!records?.length && <div class="request-table" role="region" aria-label={t("Installation records", "설치본 기록")} tabIndex={0}>
      <table>
        <caption>{t("Customer-reported observations, not proof of Azure ownership", "고객 설치본의 보고이며 Azure 소유권을 증명하지 않습니다.")}</caption>
        <thead><tr>{[t("Installation", "설치본"), t("Serial / status", "시리얼 / 상태"), t("Azure target", "Azure 대상"), t("Last reported version", "최근 보고 버전"), t("Actions", "작업")].map(name => <th key={name} scope="col">{name}</th>)}</tr></thead>
        <tbody>{records.slice(0, pageSize).map(row => <tr key={row.installation_id}>
          <th scope="row">{row.customer_name}<br />{row.label}</th>
          <td><code>****-{row.serial_suffix}</code><br />{row.revoked_at ? t("Revoked", "폐기됨")
            : row.claimed_at ? t("Enrolled", "등록됨")
              : Date.parse(row.expires_at) <= Date.now() ? t("Expired", "만료됨") : t("Unclaimed", "등록 전")}</td>
          <td>{row.tenant_id && row.subscription_id ? <>
            <div class="request-subscription">{t("Tenant:", "테넌트:")} {row.tenant_id}</div>
            <div class="request-subscription">{t("Subscription:", "구독:")} {row.subscription_id}</div>
          </> : t("Not reported", "보고 없음")}</td>
          <td>{row.release_version ?? t("Not reported", "보고 없음")}{row.observed_at && <><br />{date(row.observed_at)}</>}</td>
          <td><button type="button" aria-expanded={detail?.id === row.installation_id}
            onClick={() => setDetail(detail?.id === row.installation_id ? null : { id: row.installation_id, offset: 0 })}>
            {t("History", "이력")}
          </button>{" "}<button type="button" disabled={busy || loading || error !== null || !!row.revoked_at}
            onClick={() => setConfirmation(row)}>{t("Revoke", "폐기")}</button></td>
        </tr>)}</tbody>
      </table>
    </div>}
    {records && <nav aria-label={t("Installation pages", "설치본 목록 페이지")}>
      <button disabled={loading || offset === 0} onClick={() => { setDetail(null); setOffset(offset - pageSize); }}>{t("Previous", "이전")}</button>{" "}
      <button disabled={loading || records.length <= pageSize} onClick={() => { setDetail(null); setOffset(offset + pageSize); }}>{t("Next", "다음")}</button>
    </nav>}
    {confirmation && <section aria-label={t("Confirm revocation", "폐기 확인")}>
      <p>{t("Revoke enrollment and reporting for", "다음 설치본의 등록 및 보고를 차단합니다:")} {confirmation.customer_name} / {confirmation.label}</p>
      <p>{t("History is retained. Revocation does not uninstall the workload or remove a license.", "이력은 보존합니다. 워크로드를 제거하거나 사용권을 해제하지 않습니다.")}</p>
      <button disabled={busy || error !== null} onClick={() => { void revoke(confirmation); }}>{t("Confirm revoke", "폐기 확인")}</button>{" "}
      <button disabled={busy} onClick={() => setConfirmation(null)}>{t("Cancel", "취소")}</button>
    </section>}
    {detail && <section>
      <h2>{t("Reported version history", "버전 보고 이력")}</h2>
      {history === "error" ? <p role="alert">{t("History unavailable.", "이력을 불러올 수 없습니다.")}</p>
        : history === null ? <p role="status">{t("Loading history...", "이력을 불러오는 중입니다.")}</p>
          : history.length === 0 ? <p>{t("No observations yet.", "아직 보고된 버전이 없습니다.")}</p>
            : <ul>{history.slice(0, pageSize).map(entry => <li key={entry.observed_at}>
              {date(entry.observed_at)}: {entry.release_version} <code class="digest">{entry.image_digest}</code>
            </li>)}</ul>}
      <button disabled={detail.offset === 0 || !Array.isArray(history)}
        onClick={() => setDetail({ ...detail, offset: detail.offset - pageSize })}>{t("Previous observations", "이전 관측")}</button>{" "}
      <button disabled={!Array.isArray(history) || history.length <= pageSize}
        onClick={() => setDetail({ ...detail, offset: detail.offset + pageSize })}>{t("Next observations", "다음 관측")}</button>
    </section>}
  </>;
}
