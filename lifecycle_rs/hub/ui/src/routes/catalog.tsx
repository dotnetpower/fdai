// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { useEffect, useState } from "preact/hooks";
import { request } from "../api";
import { Link } from "../components/link";
import { tr, useHubLocale } from "../locale";
import { deployPath } from "../router";
import { LocalChannelsPanel } from "./local-channels";
import {
  hasCatalogTrustSource,
  ReleaseConnectionPanel,
  type ReleaseCatalogPreview,
  type ReleaseConnection,
} from "./release-connection";

type Trust = {
  approved_revision: number;
  approved_sha256: string | null;
  minimum_revision: number;
  accepted_sha256: string | null;
  imported: boolean;
  mode: string;
  trusted_key_id?: string | null;
  trusted_public_key_b64?: string | null;
  env_public_key_configured?: boolean;
  env_key_id?: string | null;
  env_public_key_b64?: string | null;
  builtin_key_id?: string | null;
  builtin_public_key_b64?: string | null;
  signing_key_ready?: boolean;
  trust?: {
    trusted_key_id?: string | null;
    trusted_public_key_b64?: string | null;
    approved_by?: string | null;
    approved_at?: string | null;
    approval_reason?: string | null;
  };
};

export function signingKeyConfirmation(keyId: string): string {
  return `approve-key ${keyId.trim()}`;
}

export function signingKeyApprovalPayload(params: {
  keyId: string;
  publicKeyB64: string;
  reason: string;
  confirmation: string;
  existingKeyId?: string | null;
  existingPublicKeyB64?: string | null;
}): Record<string, unknown> {
  const key_id = params.keyId.trim();
  const public_key_b64 = params.publicKeyB64.trim();
  const payload: Record<string, unknown> = {
    key_id,
    public_key_b64,
    reason: params.reason.trim(),
    confirmation: params.confirmation.trim(),
  };
  if (
    params.existingPublicKeyB64
    && params.existingPublicKeyB64 !== public_key_b64
    && params.existingKeyId
  ) {
    payload.replace_existing = true;
    payload.previous_key_id = params.existingKeyId;
  }
  return payload;
}

export function CatalogPage() {
  const [locale] = useHubLocale();
  const [connection, setConnection] = useState<ReleaseConnection | null>(null);
  const [preview, setPreview] = useState<ReleaseCatalogPreview | null>(null);
  const [trustAvailable, setTrustAvailable] = useState<boolean | null>(null);
  const [trust, setTrust] = useState<Trust | null>(null);
  const [error, setError] = useState("");
  const [keyError, setKeyError] = useState("");
  const [keySaved, setKeySaved] = useState("");
  const [busy, setBusy] = useState(false);
  const [keyId, setKeyId] = useState("");
  const [publicKeyB64, setPublicKeyB64] = useState("");
  const [keyReason, setKeyReason] = useState("");
  const [keyConfirmation, setKeyConfirmation] = useState("");
  const [revision, setRevision] = useState("");
  const [digest, setDigest] = useState("");
  const [reason, setReason] = useState("");
  const [confirmation, setConfirmation] = useState("");
  const [installation, setInstallation] = useState("");
  const [outcome, setOutcome] = useState("");

  useEffect(() => {
    if (trustAvailable === null) return;
    let active = true;
    void request<Trust>("/v1/catalog/trust")
      .then((next) => {
        if (active) setTrust(next);
      })
      .catch(() => {
        if (!active) return;
        if (trustAvailable === true) {
          setError(
            tr(
              locale,
              "Catalog import is unavailable. It requires the explicit remote development profile.",
              "카탈로그 가져오기를 사용할 수 없습니다. 명시적 원격 개발 프로필이 필요합니다.",
            ),
          );
        }
      });
    return () => { active = false; };
  }, [trustAvailable, connection?.endpoint]);

  const pinnedKeyId = trust?.trusted_key_id ?? trust?.trust?.trusted_key_id ?? null;
  const pinnedPublicKey = trust?.trusted_public_key_b64 ?? trust?.trust?.trusted_public_key_b64 ?? null;
  const envConfigured = Boolean(trust?.env_public_key_configured);
  const envKeyId = trust?.env_key_id ?? null;
  const envPublicKey = trust?.env_public_key_b64 ?? null;
  const builtinKeyId = trust?.builtin_key_id ?? null;
  const builtinPublicKey = trust?.builtin_public_key_b64 ?? null;
  const signingKeyReady = Boolean(trust?.signing_key_ready ?? (pinnedPublicKey || envConfigured));
  const advertisedKeyId = preview?.key_id?.trim() || null;
  const advertisedPublicKey = preview?.public_key_b64?.trim() || null;
  // A Release Hub that shows another key has changed it, so the built-in one no longer fits.
  const usesBuiltinKey = Boolean(
    builtinPublicKey && !pinnedPublicKey && !envConfigured
    && (!advertisedPublicKey || advertisedPublicKey === builtinPublicKey),
  );
  const isRotatingExistingKey = Boolean(
    pinnedPublicKey && publicKeyB64.trim() && pinnedPublicKey !== publicKeyB64.trim() && pinnedKeyId,
  );
  const releaseHubTrustUrl = connection?.endpoint
    ? `${connection.endpoint.replace(/\/$/, "")}/#/trust`
    : null;

  async function act(path: string, body: object) {
    setBusy(true); setError(""); setOutcome("");
    try {
      const result = await request<Trust & { outcome?: string }>(path, {
        method: "POST", body: JSON.stringify(body),
      });
      if (result.outcome) setOutcome(result.outcome);
      else setTrust(result);
    } catch (failure) {
      const detail = failure instanceof Error && failure.message ? ` (${failure.message})` : "";
      setError(
        tr(
          locale,
          `Request rejected${detail}. Review the approved pin, expiry, revision, and installation constraints.`,
          `요청이 거부되었습니다${detail}. 승인된 고정값, 만료 시각, 개정 번호 및 설치 제약 조건을 확인하세요.`,
        ),
      );
    } finally { setBusy(false); }
  }

  async function approveSigningKey() {
    setBusy(true);
    setKeyError("");
    setKeySaved("");
    try {
      const result = await request<Trust>("/v1/catalog/trust/approve", {
        method: "POST",
        body: JSON.stringify(signingKeyApprovalPayload({
          keyId,
          publicKeyB64,
          reason: keyReason,
          confirmation: keyConfirmation,
          existingKeyId: pinnedKeyId,
          existingPublicKeyB64: pinnedPublicKey,
        })),
      });
      setTrust(result);
      setKeyReason("");
      setKeyConfirmation("");
      setKeySaved(
        tr(
          locale,
          `Release Hub signing key ${result.trusted_key_id ?? keyId.trim()} is now pinned for Azure Direct Update and signed catalog verification.`,
          `Release Hub 서명 공개 키(${result.trusted_key_id ?? keyId.trim()})가 등록되었습니다. 이제 Azure 직접 업데이트와 서명 카탈로그 검증에 사용할 수 있습니다.`,
        ),
      );
    } catch (failure) {
      const detail = failure instanceof Error && failure.message ? ` (${failure.message})` : "";
      setKeyError(
        tr(
          locale,
          `Signing key approval rejected${detail}. Verify that key_id matches the 16-hex SHA-256 fingerprint of the 32-byte Ed25519 Base64 public key and confirmation is "approve-key <key_id>".`,
          `서명 공개 키 등록이 거부되었습니다${detail}. 키 ID가 32바이트 Ed25519 Base64 공개 키의 16자리 SHA-256 지문과 일치하고 확인 문구가 "approve-key <키 ID>"인지 확인하세요.`,
        ),
      );
    } finally {
      setBusy(false);
    }
  }

  function prefillFromPreview() {
    if (!advertisedKeyId || !advertisedPublicKey) return;
    setKeyId(advertisedKeyId);
    setPublicKeyB64(advertisedPublicKey);
    setKeyConfirmation(signingKeyConfirmation(advertisedKeyId));
    setKeyError("");
    setKeySaved("");
  }

  return <div class="catalog-page">
    <div class="m-head"><div>
      <h1>{tr(locale, "Release Hub & Trust", "Release Hub · 신뢰")}</h1>
      <p class="sub">{tr(
        locale,
        "Connect to Release Hub, register its Ed25519 signing public key for Azure Direct Update, or approve trust for offline exports.",
        "Release Hub 연결 상태를 관리하고 Azure 직접 업데이트 검증용 Ed25519 서명 공개 키를 등록하거나 오프라인 내보내기 신뢰를 승인합니다.",
      )}</p>
    </div><span class="badge warn">{tr(locale, "Development only", "개발 전용")}</span></div>
    <ReleaseConnectionPanel
      onConnection={(state) => {
        setConnection(state);
        setTrustAvailable(hasCatalogTrustSource(state));
      }}
      onPreview={setPreview}
    />
    {trust && <section class="catalog-panel" aria-labelledby="signing-key-trust-title">
      <h2 id="signing-key-trust-title" class="panel-title">
        {tr(locale, "Release Hub signing public key (Ed25519)", "Release Hub 서명 공개 키 (Ed25519)")}
      </h2>
      <p class="note">{tr(
        locale,
        "Updates and catalog imports check the signature of the Release Hub with this public key. You don't create it: each Release Hub shows its own key on its Trust page. Compare the key ID there before you register a key.",
        "업데이트와 카탈로그 가져오기는 이 공개 키로 Release Hub의 서명을 확인합니다. 키를 새로 만들 필요는 없으며, 각 Release Hub의 신뢰 · 이력 화면에 표시됩니다. 등록하기 전에 그 화면에서 키 ID를 대조하세요.",
      )}</p>
      {pinnedPublicKey ? (
        <div class="banner ok" role="status">
          <strong>
            ✓ {tr(
              locale,
              `Signing public key pinned (${pinnedKeyId ?? "registered"}) — ready for Azure Direct Update.`,
              `서명 공개 키 등록 완료 (${pinnedKeyId ?? "등록됨"}) — Azure 직접 업데이트를 실행할 수 있습니다.`,
            )}
          </strong>
        </div>
      ) : envConfigured ? (
        <div class="banner ok" role="status">
          <strong>
            ✓ {tr(
              locale,
              `Signing public key supplied by environment variable FDAI_CUSTOMER_RELEASE_PUBLIC_KEY_B64${envKeyId ? ` (${envKeyId})` : ""} — ready for Azure Direct Update.`,
              `환경 변수(FDAI_CUSTOMER_RELEASE_PUBLIC_KEY_B64${envKeyId ? `, ${envKeyId}` : ""})로 서명 공개 키가 설정되어 있어 Azure 직접 업데이트를 실행할 수 있습니다.`,
            )}
          </strong>
        </div>
      ) : usesBuiltinKey ? (
        <div class="banner ok" role="status">
          <strong>
            ✓ {tr(
              locale,
              "The public key of hub.msfdai.com is built into this Hub. You can update without registering a key.",
              "hub.msfdai.com의 공개 키가 이 Hub에 들어 있습니다. 키를 등록하지 않아도 업데이트할 수 있습니다.",
            )}
          </strong>{" "}
          <Link href={deployPath({ mode: "upgrade" })}>
            {tr(locale, "Open Azure Direct Update →", "Azure 직접 업데이트 열기 →")}
          </Link>
        </div>
      ) : (
        <div class="callout">
          <strong>{tr(locale, "Signing public key not yet configured", "서명 공개 키가 아직 등록되지 않았습니다")}</strong>
          <p class="note">{tr(
            locale,
            "Register the Release Hub Ed25519 signing public key below before running Azure Direct Update, or start fdai-hub with FDAI_CUSTOMER_RELEASE_PUBLIC_KEY_B64.",
            "Azure 직접 업데이트를 실행하기 전에 아래에서 Release Hub Ed25519 서명 공개 키를 등록하거나, FDAI_CUSTOMER_RELEASE_PUBLIC_KEY_B64 환경 변수로 fdai-hub를 실행하세요.",
          )}</p>
        </div>
      )}
      {(pinnedPublicKey || envPublicKey || usesBuiltinKey) && <dl class="catalog-trust">
        <dt>{tr(locale, "Active signing key ID", "활성 서명 키 ID")}</dt>
        <dd class="mono">{pinnedKeyId ?? envKeyId ?? (usesBuiltinKey ? builtinKeyId : null) ?? tr(locale, "Environment configured", "환경 변수 구성됨")}</dd>
        <dt>{tr(locale, "Active signing public key (Base64)", "활성 서명 공개 키 (Base64)")}</dt>
        <dd class="mono wrap-anywhere">{pinnedPublicKey ?? envPublicKey ?? builtinPublicKey}</dd>
        <dt>{tr(locale, "Trust source", "신뢰 구성 출처")}</dt>
        <dd>{pinnedPublicKey
          ? tr(locale, "Hub persisted trust state", "Hub 저장 신뢰 상태")
          : usesBuiltinKey
          ? tr(locale, "Built into this Hub", "이 Hub에 기본 포함")
          : tr(locale, "Environment variable (FDAI_CUSTOMER_RELEASE_PUBLIC_KEY_B64)", "환경 변수 (FDAI_CUSTOMER_RELEASE_PUBLIC_KEY_B64)")}</dd>
      </dl>}
      {advertisedKeyId && advertisedPublicKey && !usesBuiltinKey && (
        <div class="callout">
          <strong>{tr(
            locale,
            "Connected Release Hub advertised key (unverified preview)",
            "연결된 Release Hub 응답 키 (검증 전 미리보기)",
          )}</strong>
          <dl class="catalog-trust">
            <dt>{tr(locale, "Advertised key ID", "응답 키 ID")}</dt>
            <dd class="mono">{advertisedKeyId}</dd>
            <dt>{tr(locale, "Advertised public key (Base64)", "응답 공개 키 (Base64)")}</dt>
            <dd class="mono wrap-anywhere">{advertisedPublicKey}</dd>
          </dl>
          <div class="acts stack-xs">
            <button type="button" class="btn" disabled={busy} onClick={prefillFromPreview}>
              {tr(locale, "Fill form for review", "검토용으로 입력란 채우기")}
            </button>
            {releaseHubTrustUrl && (
              <a class="btn" href={releaseHubTrustUrl} target="_blank" rel="noreferrer">
                {tr(locale, "Open Release Hub Trust page ↗", "Release Hub 신뢰 화면 열기 ↗")}
              </a>
            )}
          </div>
        </div>
      )}
      {keySaved && <p class="banner ok" role="status">{keySaved}</p>}
      {keyError && <p class="banner fail" role="alert">{keyError}</p>}
      <details open={!usesBuiltinKey}>
        <summary>{tr(locale, "Register a public key", "공개 키 직접 등록")}</summary>
      <form onSubmit={(event) => {
        event.preventDefault();
        void approveSigningKey();
      }}>
        <label>{tr(locale, "Signing key ID", "서명 키 ID")}
          <input class="input mono" required value={keyId}
            placeholder={tr(locale, "16 characters", "16자리")}
            onInput={(e) => setKeyId(e.currentTarget.value)} /></label>
        <label>{tr(locale, "Signing public key (Base64)", "서명 공개 키 (Base64)")}
          <input class="input mono" required value={publicKeyB64}
            placeholder={tr(locale, "44 characters", "44자리")}
            onInput={(e) => setPublicKeyB64(e.currentTarget.value)} /></label>
        <label>{tr(locale, "Signing key reason", "서명 키 등록 사유")}
          <input class="input" required minLength={3} maxLength={500} value={keyReason}
            placeholder={tr(locale, "Verified on Release Hub Trust page", "Release Hub 신뢰 화면에서 공개 키 대조 완료")}
            onInput={(e) => setKeyReason(e.currentTarget.value)} /></label>
        <label>{tr(
          locale,
          "Type approve-key <key_id> to confirm",
          "확인을 위해 approve-key <키 ID> 입력",
        )}
          <input class="input mono" required value={keyConfirmation}
            placeholder={keyId.trim() ? signingKeyConfirmation(keyId) : "approve-key <key_id>"}
            onInput={(e) => setKeyConfirmation(e.currentTarget.value)} /></label>
        {isRotatingExistingKey && <p class="note">{tr(
          locale,
          `This will replace the currently pinned signing key (${pinnedKeyId}).`,
          `현재 등록된 서명 키(${pinnedKeyId})를 새 키로 교체합니다.`,
        )}</p>}
        <div class="acts stack-xs">
          <button class="btn primary" disabled={busy} type="submit">
            {isRotatingExistingKey
              ? tr(locale, "Rotate signing public key", "서명 공개 키 교체")
              : tr(locale, "Approve signing public key", "서명 공개 키 승인 및 등록")}
          </button>
          {signingKeyReady && (
            <Link href={deployPath({ mode: "upgrade" })} class="btn">
              {tr(locale, "Open Azure Direct Update →", "Azure 직접 업데이트 열기 →")}
            </Link>
          )}
        </div>
      </form>
      </details>
    </section>}
    {trustAvailable === true && <div class="callout">
      <strong>{tr(locale, "Independent approval is required", "독립적인 신뢰 승인이 필요합니다")}</strong>
      <p>{tr(
        locale,
        "Obtain the exact export digest and revision through your separately approved trust channel. Do not copy a digest supplied by the download response as proof of trust.",
        "별도로 승인된 신뢰 채널을 통해 정확한 내보내기 다이제스트와 개정 번호를 확인하세요. 다운로드 응답에 포함된 다이제스트를 신뢰 근거로 복사해 사용하지 마세요.",
      )}</p>
      <p>{tr(
        locale,
        "No registry artifact or installation execution is verified here.",
        "이 화면에서는 레지스트리 아티팩트나 설치 실행을 검증하지 않습니다.",
      )}</p>
    </div>}
    {trustAvailable === false && <div class="callout">
      <p class="note">{tr(locale,
        "Offline or remote catalog import into this Hub's planner requires an independently configured deployment catalog profile. The connection preview does not grant planner import authority.",
        "이 Hub의 플래너로 원격 카탈로그를 가져오려면 배포 수준의 원격 카탈로그 프로필을 별도로 구성해야 합니다. 연결 조회 결과는 가져오기 권한을 부여하지 않습니다.")}</p>
      <p class="note">{tr(locale,
        "Azure ACA/AKS direct updates need only the public key above. Without the banner that says it is ready, register the key first.",
        "Azure ACA/AKS 직접 업데이트에는 위 공개 키만 있으면 됩니다. 준비되었다는 표시가 없으면 먼저 키를 등록하세요.")}</p>
    </div>}
    {error && <p class="banner fail" role="alert">{error}</p>}
    {trustAvailable === true && !trust && !error && <section class="skeleton" role="status" aria-busy="true" aria-label={tr(locale, "Loading catalog trust", "카탈로그 신뢰 설정 불러오는 중")} />}
    {trustAvailable === true && trust && <>
      {trust.mode === "tuf-catalog-roles" && trust.imported && (
        <div class="banner ok" role="status">
          <strong>
            ✓ {tr(
              locale,
              `TUF signed role catalog verified and active (Revision ${trust.minimum_revision})`,
              `TUF 서명 역할 기반 카탈로그 검증 및 동기화 완료 (개정 번호 ${trust.minimum_revision})`,
            )}
          </strong>
        </div>
      )}
      <dl class="catalog-trust">
        <dt>{tr(locale, "Accepted revision floor", "수락된 최소 개정 번호")}</dt><dd>{trust.minimum_revision}</dd>
        <dt>{tr(locale, "Accepted digest", "수락된 다이제스트")}</dt><dd class={trust.accepted_sha256 ? "mono wrap-anywhere" : "wrap-anywhere"}>{trust.accepted_sha256 ?? tr(locale, "No catalog imported", "가져온 카탈로그 없음")}</dd>
        <dt>{tr(locale, "Approved revision", "승인된 개정 번호")}</dt><dd>{trust.approved_revision}</dd>
        <dt>{tr(locale, "Approved digest", "승인된 다이제스트")}</dt><dd class={trust.approved_sha256 ? "mono wrap-anywhere" : "wrap-anywhere"}>{trust.approved_sha256 ?? tr(locale, "Not approved", "미승인")}</dd>
      </dl>
      <form class="catalog-panel" onSubmit={(event) => {
        event.preventDefault();
        void act("/v1/catalog/trust/approve", {
          revision: Number(revision), sha256: digest, reason, confirmation,
        });
      }}>
        <h2 class="panel-title">{tr(locale, "1. Approve independently reviewed pin", "1. 독립 검토된 고정값(Pin) 승인")}</h2>
        <label>{tr(locale, "Revision", "개정 번호")} <input class="input" required type="number" min="0" step="1" value={revision}
          onInput={(e) => setRevision(e.currentTarget.value)} /></label>
        <label>SHA-256 <input class="input mono" required pattern="[0-9a-f]{64}" value={digest}
          onInput={(e) => setDigest(e.currentTarget.value)} /></label>
        <label>{tr(locale, "Approval reason", "승인 사유")} <input class="input" required minLength={3} maxLength={500} value={reason}
          onInput={(e) => setReason(e.currentTarget.value)} /></label>
        <label>{tr(
          locale,
          "Type approve, revision and digest separated by spaces",
          "공백으로 구분하여 approve, 개정 번호, 다이제스트 입력",
        )}
          <input class="input mono" required value={confirmation} onInput={(e) => setConfirmation(e.currentTarget.value)} /></label>
        <button class="btn primary" disabled={busy} type="submit">{tr(locale, "Approve exact pin", "정확한 고정값 승인")}</button>
      </form>
      <section class="catalog-panel">
        <h2 class="panel-title">{tr(locale, "2. Bounded outbound import", "2. 제한된 아웃바운드 가져오기")}</h2>
        <p class="note">{tr(
          locale,
          "One configured HTTPS source, one request, no redirects, no polling.",
          "구성된 단일 HTTPS 원본에 대해 리디렉션이나 폴링 없이 단일 요청으로 가져옵니다.",
        )}</p>
        <button type="button" class="btn" disabled={busy || !trust.approved_sha256}
          onClick={() => void act("/v1/catalog/import", {})}>{tr(locale, "Import approved catalog", "승인된 카탈로그 가져오기")}</button>
      </section>
      {trust.imported && trust.accepted_sha256 && <LocalChannelsPanel acceptedDigest={trust.accepted_sha256} />}
      <form class="catalog-panel" onSubmit={(event) => {
        event.preventDefault();
        void act(`/v1/installations/${encodeURIComponent(installation)}/recompute`, {});
      }}>
        <h2 class="panel-title">{tr(locale, "3. Compute a Lifecycle Plan", "3. 수명 주기 계획 계산")}</h2>
        <p class="note">{tr(
          locale,
          "Uses the persisted catalog and existing installation constraints. This does not apply a Plan.",
          "저장된 카탈로그와 기존 설치 제약 조건을 사용합니다. 계획을 직접 적용하지는 않습니다.",
        )}</p>
        <label>{tr(locale, "Installation ID", "설치 ID")} <input class="input" required value={installation}
          onInput={(e) => setInstallation(e.currentTarget.value)} /></label>
        <button type="submit" class="btn" disabled={busy || !trust.imported}>{tr(locale, "Compute Plan", "계획 계산")}</button>
      </form>
      {outcome && <p class="banner" role="status">{tr(locale, "Planner outcome:", "플래너 결과:")} {outcome}</p>}
    </>}
  </div>;
}
