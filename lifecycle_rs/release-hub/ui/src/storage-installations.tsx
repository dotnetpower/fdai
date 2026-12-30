// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { useEffect, useState } from "preact/hooks";
import { authenticatedFetch } from "../../../hub/ui/src/auth";
import { parseReports, ReportedInstallations, type ReportsReadback } from "./installation-reports";

const endpoint = "/v1/customer-installations/storage";
const reportsEndpoint = "/v1/installation-reports";
const productionOrigin = "https://hub.msfdai.com";
export type StorageInstallation = {
  installation_id: string;
  customer_principal: string;
  allowed_stencil_ids: string[];
  allowed_channels: string[];
  expires_at: string;
  registered_at: string;
};
export type StorageReadback = {
  schema_version: string;
  source_origin: string;
  storage_backend: string;
  revision: number;
  etag: string;
  installations: StorageInstallation[];
  has_more: boolean;
};

export class StorageReadError extends Error {
  constructor(readonly status: number) {
    super(`Production installation storage: HTTP ${status}.`);
  }
}

function record(value: unknown): value is Record<string, unknown> {
  return value !== null && typeof value === "object" && !Array.isArray(value);
}
function strings(value: unknown): value is string[] {
  return Array.isArray(value) && value.every(item => typeof item === "string");
}
function isInstallation(value: unknown): value is StorageInstallation {
  return record(value) && typeof value.installation_id === "string" && value.installation_id.length > 0
    && typeof value.customer_principal === "string" && value.customer_principal.length > 0
    && strings(value.allowed_stencil_ids) && strings(value.allowed_channels)
    && typeof value.expires_at === "string" && Number.isFinite(Date.parse(value.expires_at))
    && typeof value.registered_at === "string" && Number.isFinite(Date.parse(value.registered_at));
}

function parseReadback(body: unknown, expectedOrigin?: string): StorageReadback {
  if (!record(body) || body.schema_version !== "fdai.release.installation-storage.v1"
    || typeof body.source_origin !== "string" || !body.source_origin.startsWith("https://")
    || (expectedOrigin !== undefined && body.source_origin !== expectedOrigin)
    || body.storage_backend !== "blob"
    || !Number.isSafeInteger(body.revision) || typeof body.revision !== "number" || body.revision < 0
    || typeof body.etag !== "string" || !body.etag || typeof body.has_more !== "boolean"
    || !Array.isArray(body.installations) || body.installations.length > 20
    || !body.installations.every(isInstallation)) {
    throw new Error("Invalid production installation storage response.");
  }
  return {
    schema_version: body.schema_version, source_origin: body.source_origin, storage_backend: body.storage_backend,
    revision: body.revision, etag: body.etag, installations: body.installations, has_more: body.has_more,
  };
}

/** Reads one page with the Entra session, or with the capability that only a loopback Hub issues. */
async function readPage(path: string, offset: number, capability?: string): Promise<unknown> {
  const response = await authenticatedFetch(`${path}?offset=${offset}`, {
    ...(capability === undefined ? {} : { headers: { Authorization: `Bearer ${capability}` } }),
    cache: "no-store", signal: AbortSignal.timeout(35_000),
  });
  if (!response.ok) throw new StorageReadError(response.status);
  return response.json();
}

async function localCapability(): Promise<string> {
  const session = await authenticatedFetch(`${endpoint}/session`, {
    method: "POST", headers: { "content-type": "application/json" },
    body: "{}", signal: AbortSignal.timeout(10_000),
  });
  if (!session.ok) throw new StorageReadError(session.status);
  const credentials: unknown = await session.json();
  if (!record(credentials) || typeof credentials.session_token !== "string" || !credentials.session_token) {
    throw new Error("Invalid local storage session.");
  }
  return credentials.session_token;
}

export async function readDirectStorageInstallations(offset: number): Promise<StorageReadback> {
  return parseReadback(await readPage(endpoint, offset));
}

export async function readStorageInstallations(offset: number): Promise<StorageReadback> {
  return parseReadback(await readPage(endpoint, offset, await localCapability()), productionOrigin);
}

export async function readDirectReports(offset: number): Promise<ReportsReadback> {
  return parseReports(await readPage(reportsEndpoint, offset));
}

export async function readProductionReports(offset: number): Promise<ReportsReadback> {
  return parseReports(await readPage(reportsEndpoint, offset, await localCapability()), productionOrigin);
}

export function StorageInstallations({ locale }: { locale: "en" | "ko" }) {
  const t = (en: string, ko: string) => locale === "ko" ? ko : en;
  const [offset, setOffset] = useState(0);
  const [revision, setRevision] = useState(0);
  const [readback, setReadback] = useState<StorageReadback | null>(null);
  const [error, setError] = useState<Error | null>(null);
  const [loading, setLoading] = useState(true);
  useEffect(() => {
    let active = true;
    setLoading(true);
    setError(null);
    readStorageInstallations(offset).then(result => {
      if (active) setReadback(result);
    }).catch((failure: unknown) => {
      if (active) {
        setReadback(null);
        setError(failure instanceof Error ? failure : new Error("Installation storage read failed."));
      }
    }).finally(() => { if (active) setLoading(false); });
    return () => { active = false; };
  }, [offset, revision]);
  const date = (value: string) => new Date(value).toLocaleString(locale);
  return <>
    <div class="page-head"><div><h1>{t("Customer installations", "고객 설치본")}</h1>
      <p>{t("See installed environments and registered distribution grants of the production Hub.",
        "운영 허브의 설치된 환경과 등록된 배포 권한을 조회합니다.")}</p></div>
      <button disabled={loading} onClick={() => setRevision(value => value + 1)}>{t("Refresh", "새로고침")}</button>
    </div>
    <ReportedInstallations locale={locale} revision={String(revision)} read={readProductionReports} />
    <h2>{t("Registered distribution grants", "등록된 배포 권한")}</h2>
    <p class="note">{t("Read-only production data. A registered grant is not proof of deployment success or a reported workload version.",
      "운영 데이터를 읽기 전용으로 조회합니다. 배포 권한 등록은 배포 성공이나 워크로드 버전을 증명하지 않습니다.")}</p>
    {loading && <p role="status">{t("Reading production installation storage...", "운영 설치본 스토리지를 조회하고 있습니다...")}</p>}
    {error && <p role="alert" class="error">{
      error instanceof StorageReadError && error.status === 401
        ? t("An authenticated Azure CLI identity with production Hub access is required. Sign in on this workstation, then refresh.",
          "운영 허브 접근 권한이 있는 Azure CLI 로그인이 필요합니다. 이 장치에서 로그인한 뒤 새로고침하세요.")
        : error instanceof StorageReadError && error.status === 403
          ? t("The current identity cannot read the production installation storage. Check its existing Hub and storage permissions.",
            "현재 로그인 계정으로 운영 설치본 스토리지를 조회할 수 없습니다. 기존 허브 및 스토리지 권한을 확인하세요.")
          : t("Production installation storage couldn't be read. Local records and deployment requests have not been substituted. Refresh after checking the production Hub's read API and Blob connectivity.",
            "운영 설치본 스토리지를 조회하지 못했습니다. 로컬 기록이나 배포 요청으로 대체하지 않았습니다. 운영 허브의 조회 API와 Blob 연결을 확인한 뒤 새로고침하세요.")
    }</p>}
    {readback && <>
      <p role="status">{t("Source:", "데이터 출처:")} {readback.source_origin} / Blob · {t("Revision", "리비전")} {readback.revision}</p>
      {readback.installations.length === 0
        ? <p>{t("No registered installation grants on this page in production storage.", "운영 스토리지의 이 페이지에 등록된 설치본 배포 권한이 없습니다.")}</p>
        : <div class="request-table" role="region" aria-label={t("Production installation records", "운영 설치본 기록")} tabIndex={0}>
          <table><caption>{t("Registered distribution grants, not verified deployments", "등록된 배포 권한이며 확인된 배포 결과가 아닙니다.")}</caption>
            <thead><tr>{[t("Installation", "설치본"), t("Customer principal", "고객 주체"), t("Allowed Stencils", "허용된 Stencil"),
              t("Channels", "채널"), t("Registered", "등록 시각"), t("Expires", "만료 시각")].map(title => <th scope="col" key={title}>{title}</th>)}</tr></thead>
            <tbody>{readback.installations.map(row => <tr key={row.installation_id}>
              <th scope="row">{row.installation_id}</th><td>{row.customer_principal}</td>
              <td>{row.allowed_stencil_ids.join(", ")}</td><td>{row.allowed_channels.join(", ")}</td>
              <td>{date(row.registered_at)}</td><td>{date(row.expires_at)}</td>
            </tr>)}</tbody>
          </table>
        </div>}
      <nav aria-label={t("Installation pages", "설치본 목록 페이지")}>
        <button disabled={loading || offset === 0} onClick={() => setOffset(offset - 20)}>{t("Previous", "이전")}</button>{" "}
        <button disabled={loading || !readback.has_more} onClick={() => setOffset(offset + 20)}>{t("Next", "다음")}</button>
      </nav>
    </>}
  </>;
}
