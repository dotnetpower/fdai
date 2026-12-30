// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import type { ComponentChildren } from "preact";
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
const installationFields = ["installation_id", "customer_name", "label", "serial_suffix", "issued_at"] as const;
const nullableFields = ["expires_at", "claimed_at", "revoked_at", "tenant_id", "subscription_id", ...observationFields] as const;
type TextFields<K extends string> = Record<K, string>;
type Observation = TextFields<typeof observationFields[number]>;
type Installation = TextFields<typeof installationFields[number]> & Record<typeof nullableFields[number], string | null> & { serial?: string | null };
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
    nullableFields.every(key => value[key] === null || typeof value[key] === "string") &&
    (value.serial === undefined || value.serial === null || typeof value.serial === "string");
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
      || !/^[A-HJ-NP-Z2-9]{4}(?:-[A-HJ-NP-Z2-9]{4}){3}$/.test(body.serial)) {
    throw new Error("Invalid customer serial issuance response.");
  }
  return { serial: body.serial };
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

/** A native modal dialog. Closing it returns the focus to the control that opened it. */
function Modal({ label, side = false, busy, onClose, children }: {
  label: string;
  side?: boolean;
  busy: boolean;
  onClose: () => void;
  children: ComponentChildren;
}) {
  const dialog = useRef<HTMLDialogElement>(null);
  // Read before the dialog exists, because its first field takes the focus.
  const [opener] = useState(() => document.activeElement);
  useEffect(() => {
    const element = dialog.current;
    element?.showModal();
    return () => {
      // While the dialog is open, nothing outside it can take the focus.
      element?.close();
      if (opener instanceof HTMLElement && opener.isConnected) opener.focus();
    };
  }, []);
  return <dialog ref={dialog} class={side ? "rh-serial-drawer" : "rh-serial-dialog"} aria-label={label}
    onCancel={event => { event.preventDefault(); if (!busy) onClose(); }}
    onClick={event => { if (side && event.target === event.currentTarget && !busy) onClose(); }}>
    <div class="rh-serial-dialog-body">{children}</div>
  </dialog>;
}

function CopySerial({ serial, t }: { serial: string; t: (en: string, ko: string) => string }) {
  const [state, setState] = useState<"idle" | "copied" | "failed">("idle");
  useEffect(() => {
    if (state !== "copied") return;
    const timer = setTimeout(() => setState("idle"), 2_000);
    return () => clearTimeout(timer);
  }, [state]);
  return <>
    <button type="button" class="rh-serial-copy" onClick={() => {
      if (!navigator.clipboard) { setState("failed"); return; }
      void navigator.clipboard.writeText(serial).then(() => setState("copied"), () => setState("failed"));
    }}>{state === "copied" ? t("Copied", "복사됨") : t("Copy", "복사")}</button>
    <span role="status" class="rh-serial-copy-failed">{state === "failed"
      && t("Select the serial and copy it.", "시리얼을 선택해 직접 복사하세요.")}</span>
  </>;
}

function serialState(row: Installation): "revoked" | "enrolled" | "expired" | "unclaimed" {
  if (row.revoked_at) return "revoked";
  if (row.claimed_at) return "enrolled";
  return row.expires_at !== null && Date.parse(row.expires_at) <= Date.now() ? "expired" : "unclaimed";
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
  const [busy, setBusy] = useState(false);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<
    "auth" | "forbidden" | "list" | null
  >(null);
  const [errorDetail, setErrorDetail] = useState("");
  // What the person chose; until then the tab follows what this account may see.
  const [chosenTab, setChosenTab] = useState<"serials" | "environments" | null>(null);
  const [issuing, setIssuing] = useState(false);
  const [actionFailed, setActionFailed] = useState(false);
  const [confirming, setConfirming] = useState(false);
  const [delivering, setDelivering] = useState(false);
  const deliveryTrigger = useRef<HTMLButtonElement | null>(null);
  const labelInput = useRef<HTMLInputElement>(null);

  // The customer usually stays the same for the next serial, so typing goes on at the label.
  useEffect(() => { if (issuing && !issued && customer) labelInput.current?.focus(); }, [issuing, issued]);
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
    setRevision(value => value + 1);
  }

  function closeIssue() {
    setIssuing(false);
    setIssued(null);
    setActionFailed(false);
  }

  function openDetail(id: string) {
    setActionFailed(false);
    setConfirming(false);
    setDelivering(false);
    setDetail({ id, offset: 0 });
  }

  function movePage(next: number) {
    setDetail(null);
    setOffset(next);
  }

  async function issue() {
    if (busy) return;
    setBusy(true);
    setActionFailed(false);
    try {
      setIssued(await issueCustomerSerial(customer.trim(), label.trim()));
      setLabel("");
      setOffset(0);
    } catch {
      setActionFailed(true);
    } finally {
      setBusy(false);
      refresh();
    }
  }

  async function revoke(record: Installation) {
    setBusy(true);
    setActionFailed(false);
    try {
      await request(`${endpoint}/${encodeURIComponent(record.installation_id)}/revoke`, { method: "POST" });
      setConfirming(false);
      setDelivering(false);
    } catch {
      setActionFailed(true);
    } finally {
      setBusy(false);
      refresh();
    }
  }

  const date = (value: string) => new Date(value).toLocaleString(locale);
  const stateText = (row: Installation) => ({
    revoked: t("Revoked", "폐기됨"), enrolled: t("Enrolled", "등록됨"),
    expired: t("Expired", "만료됨"), unclaimed: t("Not enrolled yet", "등록 전"),
  })[serialState(row)];
  const canIssue = records !== null && !readOnly;
  const tab = chosenTab ?? (records || (loading && !error && !storageFallback) ? "serials" : "environments");
  const opened = detail && records?.slice(0, pageSize).find(row => row.installation_id === detail.id);
  const unconfirmed = <p role="alert" class="error">{t(
    "The change wasn't confirmed. The list was read again, so check it before you try again.",
    "변경 결과를 확인하지 못했습니다. 목록을 다시 불러왔으니, 다시 시도하기 전에 결과를 확인하세요.",
  )}</p>;
  const tabs = [["serials", t("Serials", "시리얼")], ["environments", t("Installed environments", "설치된 환경")]] as const;
  return <>
    <div class="page-head"><div><h1>{t("Customer installations", "고객 설치본")}</h1></div>
      <div class="actions">
        <button disabled={busy || loading} onClick={refresh}>{t("Refresh", "새로고침")}</button>
        {canIssue && <button type="button" class="primary" onClick={() => { setActionFailed(false); setIssuing(true); }}>
          {t("Issue serial", "시리얼 발급")}
        </button>}
      </div>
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
    <div class="rh-serial-tabs" role="tablist" aria-label={t("Customer installation lists", "고객 설치본 목록")}
      onKeyDown={event => {
        if (event.key !== "ArrowLeft" && event.key !== "ArrowRight") return;
        const other = tab === "serials" ? "environments" : "serials";
        setChosenTab(other);
        document.getElementById(`rh-tab-${other}`)?.focus();
      }}>
      {tabs.map(([key, name]) => <button key={key} type="button" role="tab" id={`rh-tab-${key}`} aria-selected={tab === key}
        aria-controls={`rh-panel-${key}`} tabIndex={tab === key ? 0 : -1} onClick={() => setChosenTab(key)}>{name}</button>)}
    </div>
    <div role="tabpanel" id="rh-panel-environments" aria-labelledby="rh-tab-environments" hidden={tab !== "environments"}>
      <ReportedInstallations locale={locale} revision={`${revision}:${authenticated}`} read={readDirectReports} />
    </div>
    <div role="tabpanel" id="rh-panel-serials" aria-labelledby="rh-tab-serials" hidden={tab !== "serials"}>
    {error === "forbidden" && <p role="status" class="note">{t(
      "Only the people named as serial issuers can see and issue serials. Ask the Hub operator to add your account.",
      "시리얼 목록 조회와 발급은 지정된 발급 담당자만 할 수 있습니다. 필요하면 Hub 운영자에게 계정 추가를 요청하세요.",
    )}</p>}
    {error === "list" && <p role="alert" class="error">{t(
      `Serials could not be loaded. Try again later.${errorDetail ? ` (${errorDetail})` : ""}`,
      `시리얼 목록을 불러오지 못했습니다. 잠시 후 다시 시도하세요.${errorDetail ? ` (${errorDetail})` : ""}`,
    )}</p>}
    {storageFallback && <>
      <h2>{t("Registered distribution grants", "등록된 배포 권한")}</h2>
      <p class="note">{t(
        "Serial issuance is off on this Release Hub, because nobody is named as an issuer yet. Until then this page shows the registered distribution grants (read-only).",
        "아직 발급 담당자가 지정되지 않아 이 Release Hub에서는 시리얼을 발급할 수 없습니다. 지정하기 전까지는 등록된 배포 권한만 읽기 전용으로 표시합니다.",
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
    {loading && !records && <p role="status">{t("Loading serials...", "시리얼을 불러오는 중입니다.")}</p>}
    {records?.length === 0 && <p class="empty">{offset > 0
      ? t("No serials on this page.", "이 페이지에 시리얼이 없습니다.")
      : t("No serial has been issued yet.", "아직 발급한 시리얼이 없습니다.")}</p>}
    {!!records?.length && <div class="request-table rh-serial-table" role="region" aria-label={t("Serials", "시리얼")} tabIndex={0}>
      <table>
        <thead><tr>{[t("Customer / installation", "고객 / 설치본"), t("Serial", "시리얼"), t("Status", "상태"),
          t("Version", "버전"), t("Issued", "발급 시각")].map(name => <th key={name} scope="col">{name}</th>)}</tr></thead>
        <tbody>{records.slice(0, pageSize).map(row => <tr key={row.installation_id} class={row.revoked_at ? "is-revoked" : undefined}
          onClick={event => {
            // The controls of the row and a text selection keep their own meaning.
            if ((event.target as Element).closest("button, code") || window.getSelection()?.toString()) return;
            event.currentTarget.querySelector<HTMLButtonElement>(".rh-serial-open")?.focus();
            openDetail(row.installation_id);
          }}>
          <td><button type="button" class="rh-serial-open" aria-haspopup="dialog"
            onClick={() => openDetail(row.installation_id)}>{row.customer_name}</button><small>{row.label}</small></td>
          <td><code>{row.serial ?? `****-${row.serial_suffix}`}</code>
            {row.serial && !row.revoked_at && <>{" "}<CopySerial serial={row.serial} t={t} /></>}</td>
          <td><span class={`rh-serial-state is-${serialState(row)}`}>{stateText(row)}</span></td>
          <td>{row.release_version ?? <span class="muted">{t("Not reported", "보고 없음")}</span>}</td>
          <td>{date(row.issued_at)}</td>
        </tr>)}</tbody>
      </table>
    </div>}
    {records && (offset > 0 || records.length > pageSize) && <nav class="request-pagination" aria-label={t("Serial pages", "시리얼 목록 페이지")}>
      <button disabled={loading || busy || offset === 0} onClick={() => movePage(offset - pageSize)}>{t("Previous", "이전")}</button>{" "}
      <button disabled={loading || busy || records.length <= pageSize} onClick={() => movePage(offset + pageSize)}>{t("Next", "다음")}</button>
    </nav>}
    </div>
    {issuing && <Modal label={t("Issue serial", "시리얼 발급")} busy={busy} onClose={closeIssue}>
      <h2>{issued ? t("Serial issued", "시리얼을 발급했습니다") : t("Issue serial", "시리얼 발급")}</h2>
      {issued ? <>
        <div class="rh-serial-result"><code>{issued.serial}</code><CopySerial serial={issued.serial} t={t} /></div>
        <p>{t("Share it privately. It stays valid until you revoke it.", "비공개로 전달하세요. 폐기하기 전까지 계속 사용할 수 있습니다.")}</p>
        <footer>
          <button type="button" onClick={() => { setIssued(null); }}>{t("Issue another", "하나 더 발급")}</button>
          <button type="button" class="primary" onClick={closeIssue}>{t("Done", "완료")}</button>
        </footer>
      </> : <form onSubmit={event => { event.preventDefault(); void issue(); }}>
        <label>{t("Customer", "고객")}<input required maxLength={120} autoFocus={!customer} value={customer} disabled={busy}
          onInput={event => setCustomer(event.currentTarget.value)} /></label>
        <label>{t("Installation label", "설치본 이름")}<input ref={labelInput} required maxLength={120} value={label} disabled={busy}
          placeholder={t("For example, production", "예: 운영")} onInput={event => setLabel(event.currentTarget.value)} /></label>
        {actionFailed && unconfirmed}
        <footer>
          <button type="button" disabled={busy} onClick={closeIssue}>{t("Cancel", "취소")}</button>
          <button class="primary" disabled={busy || !customer.trim() || !label.trim()}>
            {busy ? t("Issuing...", "발급 중...") : t("Issue", "발급")}
          </button>
        </footer>
      </form>}
    </Modal>}
    {detail && opened && <Modal side key={opened.installation_id} label={t("Serial details", "시리얼 상세")} busy={busy} onClose={() => setDetail(null)}>
      <header class="rh-serial-drawer-head">
        <div><h2>{opened.customer_name}</h2><p>{opened.label}</p></div>
        <span class={`rh-serial-state is-${serialState(opened)}`}>{stateText(opened)}</span>
        <button type="button" disabled={busy} onClick={() => setDetail(null)}>{t("Close", "닫기")}</button>
      </header>
      <div class="rh-serial-result"><code>{opened.serial ?? `****-${opened.serial_suffix}`}</code>
        {opened.serial && !opened.revoked_at && <CopySerial serial={opened.serial} t={t} />}</div>
      <dl>
        <dt>{t("Issued", "발급")}</dt><dd>{date(opened.issued_at)}</dd>
        <dt>{t("Enrolled", "등록")}</dt><dd>{opened.claimed_at ? date(opened.claimed_at) : t("Not yet", "아직 등록하지 않음")}</dd>
        {opened.expires_at && <><dt>{t("Expires", "만료")}</dt><dd>{date(opened.expires_at)}</dd></>}
        {opened.revoked_at && <><dt>{t("Revoked", "폐기")}</dt><dd>{date(opened.revoked_at)}</dd></>}
        {opened.subscription_id && <><dt>{t("Subscription", "구독")}</dt><dd>{opened.subscription_id}</dd></>}
        {opened.tenant_id && <><dt>{t("Tenant", "테넌트")}</dt><dd>{opened.tenant_id}</dd></>}
      </dl>
      <h3>{t("Version history", "버전 이력")}</h3>
      {history === "error" ? <p role="alert" class="error">{t("Version history couldn't be loaded.", "버전 이력을 불러오지 못했습니다.")}</p>
        : history === null ? <p role="status">{t("Loading history...", "이력을 불러오는 중입니다.")}</p>
          : history.length === 0 ? <p class="muted">{t("The installation hasn't reported a version yet.", "설치본이 아직 버전을 알리지 않았습니다.")}</p>
            : <ul class="rh-serial-history">{history.slice(0, pageSize).map(entry => <li key={entry.observed_at}>
              <strong>{entry.release_version}</strong><span>{date(entry.observed_at)}</span>
              <code title={entry.image_digest}>{entry.image_digest.slice(0, 19)}</code>
            </li>)}</ul>}
      {Array.isArray(history) && (detail.offset > 0 || history.length > pageSize) && <nav class="request-pagination" aria-label={t("Version history pages", "버전 이력 페이지")}>
        <button type="button" disabled={detail.offset === 0}
          onClick={() => setDetail({ ...detail, offset: detail.offset - pageSize })}>{t("Newer", "더 최근")}</button>
        <button type="button" disabled={history.length <= pageSize}
          onClick={() => setDetail({ ...detail, offset: detail.offset + pageSize })}>{t("Older", "더 이전")}</button>
      </nav>}
      {delivering && serialState(opened) === "enrolled" && <EntitlementDelivery row={opened} t={t} busy={busy} setBusy={setBusy}
        onClose={() => { setDelivering(false); deliveryTrigger.current?.focus(); }} />}
      {actionFailed && unconfirmed}
      {!readOnly && !opened.revoked_at && (confirming ? <footer class="rh-serial-confirm">
        <p>{t(
          "This serial can't enroll or report any more. The installed FDAI and its license stay, and so does the history.",
          "이 시리얼로는 더 이상 등록하거나 버전을 알릴 수 없습니다. 설치된 FDAI와 사용권, 이력은 그대로 남습니다.",
        )}</p>
        <button key="confirm" type="button" class="danger" disabled={busy} onClick={() => { void revoke(opened); }}>
          {busy ? t("Revoking...", "폐기 중...") : t("Confirm revoke", "폐기 확인")}</button>
        {/* Last, so that a double click on "Revoke serial" lands here and not on the confirmation. */}
        <button key="cancel" type="button" disabled={busy} onClick={() => setConfirming(false)}>{t("Cancel", "취소")}</button>
      </footer> : <footer>
        {opened.claimed_at && !delivering && <button type="button" ref={deliveryTrigger} disabled={busy}
          onClick={() => setDelivering(true)}>{t("Deliver entitlement", "사용권 전달")}</button>}
        <button key="revoke" type="button" class="danger" disabled={busy} onClick={() => { setActionFailed(false); setConfirming(true); }}>
          {t("Revoke serial", "시리얼 폐기")}</button>
      </footer>)}
    </Modal>}
  </>;
}
