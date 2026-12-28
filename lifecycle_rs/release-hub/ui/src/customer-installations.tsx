import { useEffect, useRef, useState } from "preact/hooks";
import { authenticatedFetch } from "../../../hub/ui/src/auth";
import {
  readDirectReports,
  readDirectStorageInstallations,
  StorageReadError,
  type StorageReadback,
} from "./storage-installations";
import { ReportedInstallations } from "./installation-reports";

const endpoint = "/v1/customer-installations";
const pageSize = 20;
const maxCarrierBytes = 16_384;
const deliveryPanelId = "customer-entitlement-delivery";

const observationFields = ["release_version", "image_digest", "observed_at", "received_at"] as const;
const installationFields = ["installation_id", "customer_name", "label", "serial_suffix", "issued_at", "expires_at"] as const;
const nullableFields = ["claimed_at", "revoked_at", "tenant_id", "subscription_id", ...observationFields] as const;
type TextFields<K extends string> = Record<K, string>;
type Observation = TextFields<typeof observationFields[number]>;
type Installation = TextFields<typeof installationFields[number]> & Record<typeof nullableFields[number], string | null>;
type EntitlementRecipient = TextFields<"installation_binding" | "deployment_binding" | "recipient_fingerprint" | "public_key"> & {
  staged_carrier_digest?: string;
  delivery_reserved?: boolean;
};

class InvalidEntitlementCarrier extends Error {}

export class CustomerInstallationsError extends Error {
  constructor(readonly status: number, readonly detail: string) {
    super(detail ? `Customer installations: ${status} (${detail})` : `Customer installations: ${status}`);
  }
}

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
  if (!response.ok) {
    let detail = "";
    try {
      const payload: unknown = await response.json();
      if (isRecord(payload) && typeof payload.error === "string") detail = payload.error.trim();
    } catch {
      // Ignore non-JSON error bodies and preserve the HTTP status code.
    }
    throw new CustomerInstallationsError(response.status, detail);
  }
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

function exactText(value: unknown, length: number, pattern: RegExp): value is string {
  return typeof value === "string" && value.length === length && pattern.test(value);
}

export async function getCustomerEntitlementRecipient(id: string): Promise<EntitlementRecipient> {
  const body = await request(`${endpoint}/${encodeURIComponent(id)}/entitlement-recipient`);
  const binding = /^[0-9a-f]+$/;
  if (!isRecord(body) || !exactText(body.installation_binding, 64, binding)
      || !exactText(body.deployment_binding, 64, binding) || !exactText(body.recipient_fingerprint, 64, binding)
      || !exactText(body.public_key, 43, /^[A-Za-z0-9_-]+$/)) {
    throw new Error("Invalid entitlement recipient response.");
  }
  const { installation_binding, deployment_binding, recipient_fingerprint, public_key } = body;
  return {
    installation_binding, deployment_binding, recipient_fingerprint, public_key,
    ...(exactText(body.staged_carrier_digest, 64, binding) ? { staged_carrier_digest: body.staged_carrier_digest } : {}),
    ...(body.delivery_reserved === true ? { delivery_reserved: true } : {}),
  };
}

async function readEntitlementCarrier(file: File, recipient: EntitlementRecipient): Promise<string> {
  const invalid = new InvalidEntitlementCarrier("Use a canonical entitlement carrier for this installation.");
  if (file.size === 0 || file.size > maxCarrierBytes) throw invalid;
  try {
    const text = await file.text();
    if (text.length !== file.size || /[^\x21-\x7e]|\\/.test(text)) throw invalid;
    const body: unknown = JSON.parse(text);
    if (!isRecord(body) || typeof body.ciphertext !== "string" || !/^[A-Za-z0-9_-]{23,}$/.test(body.ciphertext)
        || !exactText(body.ephemeral_public_key, 43, /^[A-Za-z0-9_-]+$/)
        || !exactText(body.nonce, 16, /^[A-Za-z0-9_-]+$/)) throw invalid;
    // Compare the v1 envelope's exact wire format; never rewrite or interpret the opaque ciphertext.
    const canonical = JSON.stringify({
      ciphertext: body.ciphertext,
      deployment_binding: recipient.deployment_binding,
      ephemeral_public_key: body.ephemeral_public_key,
      installation_binding: recipient.installation_binding,
      nonce: body.nonce,
      purpose: "fdai.installation-entitlement.transport.v1",
      recipient_fingerprint: recipient.recipient_fingerprint,
      schema_version: "fdai.lifecycle.entitlement-carrier.v1",
    });
    if (text !== canonical) throw invalid;
    return text;
  } catch {
    throw invalid;
  }
}

export async function stageCustomerEntitlement(id: string, file: File, recipient: EntitlementRecipient): Promise<void> {
  const carrier = await readEntitlementCarrier(file, recipient);
  await request(`${endpoint}/${encodeURIComponent(id)}/entitlement-delivery`, {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify({ carrier, expected_carrier_digest: recipient.staged_carrier_digest }),
  });
}

function EntitlementDelivery({ row, t, busy, setBusy, onClose }: {
  row: Installation;
  t: (en: string, ko: string) => string;
  busy: boolean;
  setBusy: (busy: boolean) => void;
  onClose: () => void;
}) {
  const heading = useRef<HTMLHeadingElement>(null);
  const [recipient, setRecipient] = useState<EntitlementRecipient | "unavailable" | null>(null);
  const [copied, setCopied] = useState<"copied" | "failed" | null>(null);
  const [file, setFile] = useState<File | null>(null);
  const [stage, setStage] = useState<"staged" | "invalid" | "unconfirmed" | null>(null);
  const { installation_id: id } = row;

  useEffect(() => {
    heading.current?.focus();
    let active = true;
    getCustomerEntitlementRecipient(id).then(receipt => {
      if (active) setRecipient(receipt);
    }).catch(() => { if (active) setRecipient("unavailable"); });
    return () => { active = false; };
  }, [id]);

  async function submit(form: HTMLFormElement) {
    if (!recipient || recipient === "unavailable" || recipient.delivery_reserved || !file || busy || stage === "staged") return;
    setBusy(true);
    setStage(null);
    try {
      await stageCustomerEntitlement(id, file, recipient);
      setStage("staged");
    } catch (error) {
      setStage(error instanceof InvalidEntitlementCarrier ? "invalid" : "unconfirmed");
    } finally {
      form.reset();
      setFile(null);
      setBusy(false);
    }
  }

  const receipt = recipient && recipient !== "unavailable" ? JSON.stringify({
    installation_binding: recipient.installation_binding,
    deployment_binding: recipient.deployment_binding,
    recipient_fingerprint: recipient.recipient_fingerprint,
    public_key: recipient.public_key,
  }, null, 2) : null;
  const deliveryReserved = recipient && recipient !== "unavailable" && recipient.delivery_reserved;
  return <section id={deliveryPanelId} aria-labelledby={`${deliveryPanelId}-title`}>
    <h2 id={`${deliveryPanelId}-title`} ref={heading} tabIndex={-1}>{t("Deliver entitlement", "사용권 전달")}</h2>
    <p class="request-subscription">{row.customer_name} / {row.label}</p>
    {recipient === null && <p role="status">{t("Loading public recipient receipt...", "공개 수신자 확인서를 불러오는 중입니다.")}</p>}
    {recipient === "unavailable" && <p role="alert" class="error">{t(
      "Public recipient receipt unavailable. Check that the installation registered its recipient and that you have issuer access.",
      "공개 수신자 확인서를 불러올 수 없습니다. 설치본에 수신자가 등록되어 있는지, 발급 권한이 있는지 확인하세요.",
    )}</p>}
    {receipt !== null && <>
      <p>{t("Use this public receipt to create an encrypted carrier for this installation.", "이 공개 확인서로 이 설치본에 전달할 암호화 파일을 만드세요.")}</p>
      <pre class="request-subscription" style={{ whiteSpace: "pre-wrap" }}><code>{receipt}</code></pre>
      <button type="button" onClick={async () => {
        try {
          await navigator.clipboard.writeText(receipt);
          setCopied("copied");
        } catch {
          setCopied("failed");
        }
      }}>{t("Copy public receipt", "공개 확인서 복사")}</button>
      {copied && <p role="status">{copied === "copied" ? t("Copied.", "복사했습니다.") : t(
        "Clipboard unavailable. Select and copy the receipt manually.", "클립보드를 사용할 수 없습니다. 확인서를 선택해 직접 복사하세요.",
      )}</p>}
      {deliveryReserved && <p role="status">{t("The installation reserved the verified carrier. It can't be replaced here.", "설치본이 검증한 암호화 사용권을 예약했습니다. 여기서는 교체할 수 없습니다.")}</p>}
      {stage !== "staged" && !deliveryReserved && <form class="request-filter" onSubmit={event => {
        event.preventDefault();
        void submit(event.currentTarget);
      }}>
        <label>{t("Encrypted carrier file", "암호화된 사용권 파일")}
          <input type="file" accept=".json,application/json" required disabled={busy}
            aria-describedby={`${deliveryPanelId}-help`}
            onChange={event => { setFile(event.currentTarget.files?.[0] ?? null); setStage(null); }} />
        </label>
        <button type="submit" disabled={busy || !file}>
          {busy ? t("Staging...", "전달 준비 중...")
            : recipient && recipient !== "unavailable" && recipient.staged_carrier_digest
              ? t("Replace pending delivery", "준비된 전달 교체") : t("Stage delivery", "전달 준비")}
        </button>
      </form>}
      {stage !== "staged" && !deliveryReserved && <p id={`${deliveryPanelId}-help`}>{t(
        "Choose the original carrier JSON file (up to 16,384 bytes). Do not upload a license token.",
        "원본 암호화 JSON 파일(최대 16,384바이트)을 선택하세요. 사용권 토큰은 업로드하지 마세요.",
      )}</p>}
      {stage === "invalid" && <p role="alert" class="error">{t(
        "Choose a valid carrier file for this recipient within the size limit.",
        "이 수신자용으로 생성한 암호화 파일을 크기 제한에 맞게 선택하세요.",
      )}</p>}
      {stage === "unconfirmed" && <p role="alert" class="error">{t(
        "Staging was not confirmed. Check issuer access and the selected installation before retrying.",
        "전달 준비 결과를 확인하지 못했습니다. 다시 시도하기 전에 발급 권한과 선택한 설치본을 확인하세요.",
      )}</p>}
      {stage === "staged" && <p role="status">{t(
        "Entitlement staged for delivery. Staging does not activate it.", "사용권 전달을 준비했습니다. 이 작업으로 사용권이 활성화되지는 않습니다.",
      )}</p>}
    </>}
    <button type="button" disabled={busy} onClick={onClose}>{t("Close", "닫기")}</button>
  </section>;
}

export function CustomerInstallations({
  locale,
  authenticated = false,
  readOnly = false,
  onSignIn,
}: {
  locale: "en" | "ko";
  authenticated?: boolean;
  readOnly?: boolean;
  onSignIn?: () => void;
}) {
  const t = (en: string, ko: string) => locale === "ko" ? ko : en;
  const [offset, setOffset] = useState(0);
  const [revision, setRevision] = useState(0);
  const [records, setRecords] = useState<Installation[] | null>(null);
  const [storageFallback, setStorageFallback] = useState<StorageReadback | null>(null);
  const [customer, setCustomer] = useState("");
  const [label, setLabel] = useState("");
  const [issued, setIssued] = useState<Awaited<ReturnType<typeof issueCustomerSerial>> | null>(null);
  const [copyState, setCopyState] = useState<"idle" | "copied" | "failed">("idle");
  const [busy, setBusy] = useState(false);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<
    "auth" | "forbidden" | "list" | "issue" | "revoke" | null
  >(null);
  const [errorDetail, setErrorDetail] = useState("");
  const [confirmation, setConfirmation] = useState<Installation | null>(null);
  const [deliveryId, setDeliveryId] = useState<string | null>(null);
  const deliveryTrigger = useRef<HTMLButtonElement | null>(null);
  const [detail, setDetail] = useState<{ id: string; offset: number } | null>(null);
  const [history, setHistory] = useState<Observation[] | "error" | null>(null);

  useEffect(() => {
    let active = true;
    setLoading(true);
    setError(null);
    setErrorDetail("");
    listCustomerInstallations(offset).then(rows => {
      if (active) {
        setStorageFallback(null);
        setRecords(rows);
      }
    }).catch(async (failure: unknown) => {
      if (!active) return;
      setRecords(null);
      if (failure instanceof CustomerInstallationsError && failure.status === 401) {
        setStorageFallback(null);
        setError("auth");
        return;
      }
      if (failure instanceof CustomerInstallationsError && failure.status === 403) {
        setStorageFallback(null);
        setError("forbidden");
        setErrorDetail(failure.detail);
        return;
      }
      if (failure instanceof CustomerInstallationsError && failure.status === 503) {
        try {
          const readback = await readDirectStorageInstallations(offset);
          if (active) {
            setStorageFallback(readback);
            setError(null);
          }
          return;
        } catch (storageFailure: unknown) {
          if (!active) return;
          setStorageFallback(null);
          if (storageFailure instanceof StorageReadError && storageFailure.status === 401) {
            setError("auth");
            return;
          }
          if (storageFailure instanceof StorageReadError && storageFailure.status === 403) {
            setError("forbidden");
            return;
          }
          setError("list");
          setErrorDetail(failure.detail);
          return;
        }
      }
      setStorageFallback(null);
      setError("list");
      setErrorDetail(failure instanceof CustomerInstallationsError ? failure.detail : "");
    }).finally(() => { if (active) setLoading(false); });
    return () => { active = false; };
  }, [offset, revision, authenticated]);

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
    setDeliveryId(null);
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
  const deliveryRow = records?.slice(0, pageSize).find(row =>
    row.installation_id === deliveryId && row.claimed_at !== null && row.revoked_at === null);
  return <>
    <div class="page-head"><div><h1>{t("Customer installations", "고객 설치본")}</h1>
      <p>{t("See where FDAI is installed and which version runs there, and issue enrollment serials.", "FDAI가 설치된 환경과 버전을 확인하고 설치 시리얼을 발급합니다.")}</p></div>
      <button disabled={busy || loading} onClick={refresh}>{t("Refresh", "새로고침")}</button>
    </div>
    {error === "auth" && <div role="alert" class="note">
      <p>{t(
        "Sign in with Microsoft Entra ID to view customer installations.",
        "고객 설치본을 조회하려면 Microsoft Entra ID로 로그인해야 합니다.",
      )}</p>
      {onSignIn && <button type="button" class="primary" onClick={onSignIn}>
        {t("Sign in with Entra ID", "Entra ID 로그인")}
      </button>}
    </div>}
    {error && error !== "auth" && <p role="alert" class="error">{error === "forbidden"
      ? t(
        "Your signed-in account does not have customer installation issuer permissions (requires Contributor/Owner role and FDAI_CUSTOMER_REGISTRY_ISSUER_IDS).",
        "현재 로그인한 계정에 고객 설치본 발급 권한이 없습니다. Contributor/Owner 역할 및 발급자 허용 목록(FDAI_CUSTOMER_REGISTRY_ISSUER_IDS)을 확인하세요.",
      )
      : error === "list"
        ? t(
          `Customer installations unavailable. Check issuer access and registry configuration.${errorDetail ? ` (${errorDetail})` : ""}`,
          `고객 설치본을 불러올 수 없습니다. 발급 권한과 레지스트리 설정을 확인하세요.${errorDetail ? ` (${errorDetail})` : ""}`,
        )
        : t(
          "The change wasn't confirmed. Refresh and review the registry before trying again.",
          "변경 결과를 확인하지 못했습니다. 다시 시도하기 전에 목록을 새로고침해 결과를 확인하세요.",
        )}</p>}
    <ReportedInstallations locale={locale} revision={`${revision}:${authenticated}`} read={readDirectReports} />
    {storageFallback && <>
      <h2>{t("Registered distribution grants", "등록된 배포 권한")}</h2>
      <p class="note">{t(
        "This Release Hub runs in Blob storage mode (PostgreSQL serial issuance registry is not configured). Showing registered installation distribution grants from production Blob storage (read-only).",
        "이 Release Hub는 Blob 스토리지 모드로 운영 중입니다(시리얼 발급용 PostgreSQL 레지스트리 미구성). 운영 Blob 스토리지에 등록된 설치본 배포 권한(읽기 전용)을 표시합니다.",
      )}</p>
      <p role="status">{t("Source:", "데이터 출처:")} {storageFallback.source_origin} / Blob · {t("Revision", "리비전")} {storageFallback.revision}</p>
      {storageFallback.installations.length === 0
        ? <p>{t("No registered installation grants on this page in production storage.", "운영 스토리지의 이 페이지에 등록된 설치본 배포 권한이 없습니다.")}</p>
        : <div class="request-table" role="region" aria-label={t("Production installation records", "운영 설치본 기록")} tabIndex={0}>
          <table><caption>{t("Registered distribution grants, not verified deployments", "등록된 배포 권한이며 확인된 배포 결과가 아닙니다.")}</caption>
            <thead><tr>{[t("Installation", "설치본"), t("Customer principal", "고객 주체"), t("Allowed Stencils", "허용된 Stencil"),
              t("Channels", "채널"), t("Registered", "등록 시각"), t("Expires", "만료 시각")].map(title => <th scope="col" key={title}>{title}</th>)}</tr></thead>
            <tbody>{storageFallback.installations.map(row => <tr key={row.installation_id}>
              <th scope="row">{row.installation_id}</th><td>{row.customer_principal}</td>
              <td>{row.allowed_stencil_ids.join(", ")}</td><td>{row.allowed_channels.join(", ")}</td>
              <td>{date(row.registered_at)}</td><td>{date(row.expires_at)}</td>
            </tr>)}</tbody>
          </table>
        </div>}
      <nav aria-label={t("Installation pages", "설치본 목록 페이지")}>
        <button disabled={loading || offset === 0} onClick={() => setOffset(offset - pageSize)}>{t("Previous", "이전")}</button>{" "}
        <button disabled={loading || !storageFallback.has_more} onClick={() => setOffset(offset + pageSize)}>{t("Next", "다음")}</button>
      </nav>
    </>}
    {records && !readOnly && <section>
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
    {records && <h2>{t("Installations with a serial", "시리얼로 등록한 설치본")}</h2>}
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
          </button>{!readOnly && <>{" "}<button type="button" disabled={busy || loading || error !== null || !!row.revoked_at}
            onClick={() => { setDeliveryId(null); setConfirmation(row); }}>{t("Revoke", "폐기")}</button>
            {row.claimed_at !== null && row.revoked_at === null && <>{" "}<button type="button"
              disabled={busy || loading || error !== null}
              aria-expanded={deliveryRow?.installation_id === row.installation_id}
              aria-controls={deliveryRow?.installation_id === row.installation_id ? deliveryPanelId : undefined}
              onClick={event => {
                deliveryTrigger.current = event.currentTarget;
                setConfirmation(null);
                setDeliveryId(deliveryId === row.installation_id ? null : row.installation_id);
              }}>{t("Deliver entitlement", "사용권 전달")}</button></>}</>}
          </td>
        </tr>)}</tbody>
      </table>
    </div>}
    {records && <nav aria-label={t("Installation pages", "설치본 목록 페이지")}>
      <button disabled={loading || busy || offset === 0} onClick={() => { setDeliveryId(null); setDetail(null); setOffset(offset - pageSize); }}>{t("Previous", "이전")}</button>{" "}
      <button disabled={loading || busy || records.length <= pageSize} onClick={() => { setDeliveryId(null); setDetail(null); setOffset(offset + pageSize); }}>{t("Next", "다음")}</button>
    </nav>}
    {deliveryRow && <EntitlementDelivery key={deliveryRow.installation_id} row={deliveryRow} t={t} busy={busy} setBusy={setBusy}
      onClose={() => {
        setDeliveryId(null);
        deliveryTrigger.current?.focus();
      }} />}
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
