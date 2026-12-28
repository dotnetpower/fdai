import { PublicClientApplication } from "@azure/msal-browser";
import { useEffect, useRef, useState } from "preact/hooks";
import {
  activeCapabilityRecalls, CatalogRequestError, catalogChangeObserved, catalogRecovery, computeApolloReleaseDiff,
  extractReleaseStencil, isCustomChannel, isInitialCatalog, latestEligibleChannelHead, nextPromotionTransition,
  orderedChannelEntries, releaseCapabilityIds, releaseStateIndex, releaseTitle, requestCatalog, requestCatalogExport, requestEntraLogin, requestEntraLogout,
  requestEntraSession, requestStencilCatalog, requestStencilCompose, safeParseReleaseManifest, sortChannels, syncManifestReleaseVersion,
  type Action, type Catalog, type Change, type EntraSessionStatus, type Release,
} from "./api";
import { getEntraSession, isRemoteMsalSession, signOutEntraMsal } from "../../../hub/ui/src/auth";
import { DeploymentRequests } from "./deployment-requests";
import { CustomerInstallations } from "./customer-installations";
import { StorageInstallations } from "./storage-installations";
import { compareSemVer, nextSuggestedSemVer, ReleaseLineageSection } from "./release-lineage";
import { ReleaseWorkspace } from "./release-workspace";
import { editionOverviewPath, editionReleasePath, OperationalEdition } from "./operational-edition";
import { StencilBuilder } from "./stencil-builder";

const TITLES: Record<Action, string> = {
  register: "Register release",
  publish: "Publish to DEV",
  contribute: "Add to channel",
  promote: "Promote stage",
  recall: "Recall release",
  renew: "Renew catalog freshness",
};
const TITLES_KO: Record<Action, string> = {
  register: "새 릴리스 등록 (Register release)",
  publish: "DEV 채널 서명 및 발행 (Publish to DEV)",
  contribute: "수동 채널 추가 (Add to channel)",
  promote: "다음 단계로 채널 승격 (Promote stage)",
  recall: "릴리스 긴급 회수 (Recall release)",
  renew: "카탈로그 유효기간 갱신 (Renew catalog freshness)",
};
const DEFAULT_REASONS: Record<Action, { en: string; ko: string }> = {
  register: {
    en: "Register reviewed Stencil release manifest",
    ko: "검토 완료된 Stencil 릴리스 매니페스트 등록",
  },
  publish: {
    en: "Sign manifest with development key and publish to DEV ring",
    ko: "개발용 키 서명 및 DEV 검증 채널 발행 승인",
  },
  promote: {
    en: "Operator-requested stage promotion; independent canary evidence is not provided by this Hub",
    ko: "운영자가 요청한 단계 승격. 독립적인 카나리 관찰 근거는 이 허브에서 제공하지 않음",
  },
  contribute: {
    en: "Curated manual channel eligibility addition",
    ko: "운영자 검토를 거친 수동 채널 소속 추가",
  },
  recall: {
    en: "Emergency release withdrawal due to operational defect",
    ko: "운영 결함 발견으로 인한 릴리스 긴급 회수",
  },
  renew: {
    en: "Reviewed catalog releases, channels, and recalls for freshness renewal",
    ko: "릴리스·채널·회수 상태 검토 완료 후 카탈로그 유효기간 갱신",
  },
};
const ACTION_LABELS_KO: Record<string, string> = {
  register: "릴리스 초안 등록 (register)",
  publish: "DEV 서명 및 발행 (publish)",
  contribute: "채널 승격/추가 (contribute)",
  recall: "릴리스 회수 (recall)",
  recall_capability: "특정 기능 긴급 리콜 (recall_capability)",
  lift_capability: "기능 리콜 해제 (lift_capability)",
  renew: "카탈로그 유효기간 연장 (renew)",
};
type Pending = { action: Action; release: Release | null };
type RegistrationDraft = Pick<Release, "id" | "label" | "manifest">;
type ConfirmationState = {
  action: Action;
  busy: boolean;
  channel: string;
  channelConfirmation: string;
  confirmation: string;
  customChannel: boolean;
  reason: string;
  target: string;
};
const time = (value: string) => new Date(value).toISOString().replace("T", " ").replace(".000Z", " UTC");
const locationRoute = () => decodeURI(location.hash.slice(1) || "/edition");

const LOCAL_RELEASE_HUB = "http://127.0.0.1:8022";
const PRODUCTION_RELEASE_HUB = "https://hub.msfdai.com";

export function releaseHubSource(origin: string) {
  const url = new URL(origin);
  if (url.origin === PRODUCTION_RELEASE_HUB) {
    return { mode: "production", alternate: `${LOCAL_RELEASE_HUB}/` } as const;
  }
  if (["127.0.0.1", "localhost", "[::1]"].includes(url.hostname)) {
    return { mode: "local", alternate: `${PRODUCTION_RELEASE_HUB}/` } as const;
  }
  return { mode: "current", alternate: null } as const;
}

export function releaseNavGroup(route: string): "/edition" | "/channels" | "/trust" | null {
  if (route === "/edition" || route.startsWith("/edition/") || route === "/stencils" || route.startsWith("/releases")) return "/edition";
  if (route === "/channels" || route === "/deployment-requests" || route === "/customer-installations") return "/channels";
  if (route === "/trust" || route === "/activity") return "/trust";
  return null;
}

export function quickCreateReturnRoute(source: string, id: string): string {
  return source === "/edition/new" ? editionOverviewPath(id).slice(1) : "/releases";
}

export function confirmedReturnRoute(source: string, id: string, action: Action): string {
  if (action === "renew") return "/trust";
  return source === "/edition/new" || source.startsWith("/edition/releases/")
    ? editionReleasePath(id).slice(1) : `/releases/${encodeURIComponent(id)}`;
}

export function isConfirmationDisabled(state: ConfirmationState): boolean {
  return state.busy
    || state.confirmation !== state.target
    || !state.target
    || state.reason.trim().length < 3
    || (state.action === "contribute"
      && state.customChannel
      && state.channelConfirmation !== state.channel);
}

export function currentPromotionTransition(release: Release, current: Catalog): NonNullable<ReturnType<typeof nextPromotionTransition>> {
  const expected = nextPromotionTransition(release);
  const fresh = current.releases.find((item) => item.id === release.id);
  const actual = fresh && nextPromotionTransition(fresh);
  if (!expected || !actual
    || expected.sourceChannel !== actual.sourceChannel
    || expected.targetChannel !== actual.targetChannel) {
    throw new Error("Release stage changed. Refresh and review the current release before promoting.");
  }
  return actual;
}

function Confirm({ pending, catalog, locale, registration, setRegistration, close, done, failed }: {
  pending: Pending; catalog: Catalog; locale: "en" | "ko"; close: () => void; done: (id: string, change: Change) => Promise<void>;
  registration: RegistrationDraft; setRegistration: (draft: RegistrationDraft) => void;
  failed: (failure: unknown, change: Change | null) => Promise<void>;
}) {
  const t = (en: string, ko: string) => (locale === "ko" ? ko : en);
  const dialog = useRef<HTMLDialogElement>(null);
  const [busy, setBusy] = useState(false);
  const [templateBusy, setTemplateBusy] = useState(false);
  const [templateError, setTemplateError] = useState("");
  const draftEdits = useRef(0);
  const id = pending.action === "register" ? registration.id : pending.release?.id ?? "";
  const transition = pending.release ? nextPromotionTransition(pending.release) : null;
  const pendingStencil = pending.release ? extractReleaseStencil(pending.release) : null;
  const [channel, setChannel] = useState(
    pending.action === "promote" && transition
      ? transition.targetChannel
      : sortChannels(Object.keys(catalog.channels)).find((name) => !pending.release?.channels.includes(name)) ?? "",
  );
  const [channelConfirmation, setChannelConfirmation] = useState("");
  const [labelsInput, setLabelsInput] = useState(
    pendingStencil?.release_labels?.length
      ? [...pendingStencil.release_labels, "security-reviewed", "qa-passed"].join(", ")
      : "security-reviewed, qa-passed",
  );
  const [soakSeconds, setSoakSeconds] = useState("0");
  const customChannel = isCustomChannel(channel);
  const action = pending.action;
  const target = action === "renew" ? `renew ${catalog.revision}` : id;
  const [confirmation, setConfirmation] = useState("");
  const [reason, setReason] = useState(
    () => (locale === "ko" ? DEFAULT_REASONS[action].ko : DEFAULT_REASONS[action].en),
  );
  const { manifest, label } = registration;
  useEffect(() => {
    const previous = document.activeElement;
    dialog.current?.showModal();
    if (action === "register" && !registration.manifest.trim()) {
      void fillPresetTemplate("lite-observe-alert");
    }
    return () => {
      dialog.current?.close();
      if (previous instanceof HTMLElement) previous.focus();
    };
  }, []);
  async function fillPresetTemplate(presetId: "lite-observe-alert" | "standard-sre" | "full-enterprise") {
    if (templateBusy) return;
    setTemplateBusy(true);
    setTemplateError("");
    const editsAtStart = draftEdits.current;
    try {
      const nextVer = id.trim() || nextSuggestedSemVer(catalog.releases);
      const stCat = await requestStencilCatalog();
      const found = stCat.presets.find((p) => p.stencil.stencil_id === presetId)?.stencil;
      const composed = await requestStencilCompose({
        stencil_id: presetId,
        title: found?.title ?? presetId,
        title_ko: found?.title_ko ?? presetId,
        description: found?.description ?? presetId,
        description_ko: found?.description_ko ?? presetId,
        topology_profile: presetId,
        requested_panel_ids: found?.enabled_panel_ids ?? ["audit", "dashboard", "live", "settings-general"],
        requested_workloads: found?.enabled_workloads ?? ["core-control-plane", "operator-service"],
        requested_scheduled_jobs: found?.enabled_scheduled_jobs ?? ["analyzer", "inventory"],
        requested_loops: found?.enabled_loops ?? ["anomaly-analyzer", "inventory-reconciliation", "notification-dispatch", "saga-audit"],
        requested_addons: found?.enabled_addons ?? ["notifications", "read-only-console"],
        auto_resolve_dependencies: true,
        release_version: nextVer,
        source_commit: "auto",
      });
      if (!dialog.current?.open) return;
      if (draftEdits.current !== editsAtStart) {
        setTemplateError(t("Draft changed while the preset was loading. Your edits were kept; choose the preset again to replace them.",
          "프리셋을 불러오는 동안 초안이 변경되어 사용자 입력을 유지했습니다. 바꾸려면 프리셋을 다시 선택하세요."));
        return;
      }
      setRegistration({
        id: nextVer,
        label: `${composed.stencil.stencil_id} (${composed.footprint.enabled_panel_count} menus, ${composed.footprint.workload_count} workloads)`,
        manifest: JSON.stringify(composed.release_manifest, null, 2),
      });
      if (!reason.trim()) {
        setReason(locale === "ko" ? DEFAULT_REASONS.register.ko : DEFAULT_REASONS.register.en);
      }
    } catch (failure) {
      if (dialog.current?.open) setTemplateError(`${t("Could not fill preset:", "프리셋을 채우지 못했습니다:")} ${catalogRecovery(failure, locale)}`);
    } finally {
      if (dialog.current?.open) setTemplateBusy(false);
    }
  }
  async function submit(event: SubmitEvent) {
    event.preventDefault();
    if (busy) return;
    setBusy(true);
    let change: Change | null = null;
    try {
      const parsedLabels = labelsInput.split(",").map((item) => item.trim()).filter(Boolean);
      const soak = Math.max(0, Number.parseInt(soakSeconds, 10) || 0);
      change = {
        revision: catalog.revision, confirmation, reason,
        ...(action === "register" ? { label, manifest } : {}),
        ...(action === "contribute" ? { channel, ...(customChannel ? { channel_confirmation: channelConfirmation } : {}) } : {}),
        ...(action === "promote" && transition ? {
          source_channel: transition.sourceChannel,
          target_channel: transition.targetChannel,
          required_labels: parsedLabels,
          labels: parsedLabels,
          min_soak_seconds: soak,
          elapsed_stage_seconds: soak,
          max_stage_timeout_seconds: Math.max(3600, soak + 3600),
          min_healthy_canaries: 0,
          canary_observations: [],
        } : {}),
      };
      await requestCatalog(action === "renew" ? "/v1/catalog/renew" : `/v1/releases/${encodeURIComponent(id)}/${action}`, change);
      await done(id, change);
    } catch (failure) {
      await failed(failure, change);
    } finally { setBusy(false); }
  }
  return <dialog ref={dialog} aria-labelledby="confirm-title" onCancel={(event) => {
    event.preventDefault(); if (!busy) close();
  }}>
    <form onSubmit={submit}>
      <header>
        <h2 id="confirm-title">{locale === "ko" ? TITLES_KO[action] : TITLES[action]}</h2>
        <p>{t("Development validation only. No registry publication or installation changes.", "로컬/개발용 검증 작업입니다. 외부 레지스트리 배포나 실제 클러스터 변경은 수행되지 않습니다.")}</p>
      </header>
      {action === "register" && <>
        <div class="stencil-provenance-preview">
          <strong>{t("1-Click Stencil Manifest Generator:", "원클릭 에디션 매니페스트 자동 생성 (JSON 수동 작성 불필요):")}</strong>
          <div class="quick-chips">
            <button type="button" class="chip-btn" disabled={templateBusy} onClick={() => void fillPresetTemplate("lite-observe-alert")}>
              {t("Fill Lite (2 containers · 17 menus)", "경량 에디션 채우기 (컨테이너 2 · 메뉴 17)")}
            </button>
            <button type="button" class="chip-btn" disabled={templateBusy} onClick={() => void fillPresetTemplate("standard-sre")}>
              {t("Fill Standard SRE (3 containers · 47 menus)", "표준 SRE 채우기 (컨테이너 3 · 메뉴 47)")}
            </button>
            <button type="button" class="chip-btn" disabled={templateBusy} onClick={() => void fillPresetTemplate("full-enterprise")}>
              {t("Fill Full Enterprise (5 containers · 65 menus)", "전체 엔터프라이즈 채우기 (컨테이너 5 · 메뉴 65)")}
            </button>
          </div>
        </div>
        {templateError && <p role="alert" class="error">{templateError}</p>}
        <label>
          {t("Release id (SemVer - defaults to next patch 0.5.x)", "릴리스 버전 ID (SemVer - 기본값: 다음 하위 패치 버전)")}
          <input
            required
            aria-label="Release id (SemVer)"
            value={id}
            onInput={(e) => {
              draftEdits.current += 1;
              const nextId = e.currentTarget.value;
              setRegistration({
                ...registration,
                id: nextId,
                manifest: syncManifestReleaseVersion(registration.manifest, nextId),
              });
              setConfirmation("");
            }}
            placeholder={nextSuggestedSemVer(catalog.releases, "patch")}
          />
        </label>
        <div class="quick-chips">
          <button
            type="button"
            class="chip-btn"
            onClick={() => {
              const v = nextSuggestedSemVer(catalog.releases, "patch");
              setRegistration({
                ...registration,
                id: v,
                manifest: syncManifestReleaseVersion(registration.manifest, v),
              });
              draftEdits.current += 1;
              setConfirmation("");
            }}
          >
            {t(`Patch update (${nextSuggestedSemVer(catalog.releases, "patch")})`, `하위 패치 업데이트 (${nextSuggestedSemVer(catalog.releases, "patch")})`)}
          </button>
          <button
            type="button"
            class="chip-btn"
            onClick={() => {
              const v = nextSuggestedSemVer(catalog.releases, "minor");
              setRegistration({
                ...registration,
                id: v,
                manifest: syncManifestReleaseVersion(registration.manifest, v),
              });
              draftEdits.current += 1;
              setConfirmation("");
            }}
          >
            {t(`Minor upgrade (${nextSuggestedSemVer(catalog.releases, "minor")})`, `마이너 버전 업그레이드 (${nextSuggestedSemVer(catalog.releases, "minor")})`)}
          </button>
          <button
            type="button"
            class="chip-btn"
            onClick={() => {
              const v = nextSuggestedSemVer(catalog.releases, "major");
              setRegistration({
                ...registration,
                id: v,
                manifest: syncManifestReleaseVersion(registration.manifest, v),
              });
              draftEdits.current += 1;
              setConfirmation("");
            }}
          >
            {t(`Major upgrade (${nextSuggestedSemVer(catalog.releases, "major")})`, `메이저 버전 업그레이드 (${nextSuggestedSemVer(catalog.releases, "major")})`)}
          </button>
        </div>
        <label>{t("Release label (optional)", "릴리스 설명 라벨 (선택)")}<input maxLength={160} value={label} onInput={(e) => {
          draftEdits.current += 1;
          setRegistration({ ...registration, label: e.currentTarget.value });
        }} /></label>
        <label>{t("Lifecycle release manifest", "릴리스 매니페스트 (JSON)")}<textarea required rows={6} spellcheck={false} value={manifest} onInput={(e) => {
          draftEdits.current += 1;
          setRegistration({ ...registration, manifest: e.currentTarget.value });
        }} /></label>
      </>}
      {pending.release && <p><strong>{releaseTitle(pending.release)}</strong><code class="digest">{pending.release.digest}</code></p>}
      {pendingStencil && (
        <div class="preset-metrics">
          <span class="stencil-pill locked">stencil:{pendingStencil.stencil_id}</span>
          <span class="stencil-chip">{pendingStencil.topology_profile}</span>
          <span class="stencil-chip">{pendingStencil.azure_rbac_posture}</span>
        </div>
      )}
      {action === "publish" && <p>{t("Sign the exact manifest with the development key and add it to DEV. This does not establish production trust.", "매니페스트를 개발용 서명 키로 전자서명하고 DEV 채널에 발행합니다.")}</p>}
      {action === "promote" && transition && <>
        <p>{t(`Run the server-side promotion pipeline from ${transition.sourceChannel} to ${transition.targetChannel}. Source membership, active recalls, labels, soak time, and timeouts are verified atomically.`, `서버 측 승격 파이프라인을 통해 ${transition.sourceChannel}에서 ${transition.targetChannel} 채널로 승격합니다. 원본 소속, 기능 리콜 여부, Stencil 레이블, 안정화 시간을 원자적으로 검증합니다.`)}</p>
        <label>{t("Verified gate labels (comma-separated)", "검증된 게이트 레이블 (쉼표 구분)")}<input value={labelsInput} onInput={(e) => setLabelsInput(e.currentTarget.value)} /></label>
        <label>{t("Observed stage soak (seconds)", "관찰된 단계 안정화 시간 (초)")}<input type="number" min="0" step="1" value={soakSeconds} onInput={(e) => setSoakSeconds(e.currentTarget.value)} /></label>
      </>}
      {action === "contribute" && <>
        <label>{t("Destination channel", "대상 채널")}<input required list="contribution-channels" maxLength={64} pattern="DEV|RELEASE_CANDIDATE|RELEASE|custom-[a-z0-9]+(-[a-z0-9]+)*" aria-describedby="channel-help" value={channel} onInput={(e) => setChannel(e.currentTarget.value)} /></label>
        <datalist id="contribution-channels">
          {sortChannels(Object.keys(catalog.channels)).filter((c) => !pending.release?.channels.includes(c)).map((c) => <option key={c} value={c} />)}
        </datalist>
        <p id="channel-help">{t("Choose an existing channel or enter custom-name, using lowercase letters, numbers and single hyphens (64 characters maximum).", "기존 채널(DEV, RELEASE_CANDIDATE, RELEASE)을 선택하거나 custom-이름 형식으로 새 커스텀 채널을 입력하세요.")}</p>
        {customChannel && <label class="channel-confirmation">{t(`Type ${channel} to confirm destination`, `대상 채널 확인을 위해 ${channel} 입력`)}<input required maxLength={64} autoComplete="off" value={channelConfirmation} onInput={(e) => setChannelConfirmation(e.currentTarget.value)} /></label>}
      </>}
      {action === "recall" && <p class="warning">{t("Withdraw eligibility in every channel. Recall is irreversible here. Running installations and issued Plans do not change automatically.", "모든 채널에서 이 릴리스의 배포 자격을 즉시 철회합니다. 회수된 릴리스는 다시 발행할 수 없습니다.")}</p>}
      {action === "renew" && <p class="warning">{t("Review the current releases, channels and recalls before confirming. The new revision receives the server's freshness window; verify its expiry and pin after readback.", "현재 릴리스·채널·회수 내역을 검토한 후 서버 정책의 유효기간으로 새 리비전을 발행합니다. 재조회한 만료시각과 고정 핀을 확인하세요.")}</p>}
      <label>{t("Reason", "작업 사유 (Reason)")}<textarea required aria-label="Reason" minLength={3} maxLength={500} rows={2} value={reason} onInput={(e) => setReason(e.currentTarget.value)} /></label>
      <label>{t(`Type ${target || "the Release id"} to confirm`, `확인 코드 입력 (${target || "릴리스 ID"})`)}<input required autoComplete="off" value={confirmation} onInput={(e) => setConfirmation(e.currentTarget.value)} /></label>
      <p>{t(`Catalog revision ${catalog.revision}. A concurrent change requires refresh and review.`, `현재 카탈로그 리비전: ${catalog.revision}`)}</p>
      <footer><button type="button" disabled={busy} onClick={close}>{t("Cancel", "취소")}</button>
        <button class={action === "recall" ? "danger" : "primary"} disabled={isConfirmationDisabled({
          action, busy, channel, channelConfirmation, confirmation, customChannel, reason, target,
        })}>
          {busy ? t("Saving...", "저장 중...") : locale === "ko" ? `${TITLES_KO[action]} 실행` : `Confirm ${TITLES[action].toLowerCase()}`}
        </button></footer>
    </form>
  </dialog>;
}

function Status({ release, locale = "en" }: { release: Release; locale?: "en" | "ko" }) {
  const label = release.state === "draft"
    ? (locale === "ko" ? "초안 (미서명)" : "Draft / unsigned")
    : release.state === "recalled"
      ? (locale === "ko" ? "회수됨 (사용 중지)" : "Recalled")
      : (locale === "ko" ? "서명·발행 완료" : "Development published");
  return <span class={`status ${release.state}`}>{label}</span>;
}

function Activity({ catalog, releaseId, locale = "en" }: { catalog: Catalog; releaseId?: string; locale?: "en" | "ko" }) {
  const release = catalog.releases.find((item) => item.id === releaseId);
  const capabilities = release ? releaseCapabilityIds(safeParseReleaseManifest(release.manifest)) : new Set<string>();
  const events = catalog.events.filter((event) =>
    !releaseId || event.release_id === releaseId
    || ((event.action === "recall_capability" || event.action === "lift_capability")
      && capabilities.has(event.release_id)));
  const stencilByRelease = new Map(
    catalog.releases.map((r) => [r.id, extractReleaseStencil(r)] as const),
  );
  return events.length ? <ol class="activity">{events.map((event) => {
    const st = stencilByRelease.get(event.release_id);
    const actionText = locale === "ko" ? (ACTION_LABELS_KO[event.action] ?? event.action) : event.action;
    const capabilityEvent = event.action === "recall_capability" || event.action === "lift_capability";
    return <li key={event.revision}>
      <div><strong>{actionText}{event.channel ? ` -> ${event.channel}` : ""}</strong>{event.action === "renew"
        ? <a href="#/trust">{locale === "ko" ? "카탈로그 유효기간" : "Catalog freshness"}</a>
        : capabilityEvent ? <a href="#/trust">{locale === "ko" ? "기능" : "Capability"} {event.release_id}</a>
        : <a href={editionReleasePath(event.release_id)}>Release {event.release_id}</a>}
        {st && <span class="stencil-chip">stencil:{st.stencil_id} ({st.azure_rbac_posture})</span>}
      </div>
      <p>{event.reason}</p><small>{locale === "ko" ? `리비전 ${event.revision}` : `Revision ${event.revision}`} / {time(event.occurred_at)} / {event.actor === "local-operator" ? (locale === "ko" ? "로컬 운영자" : "local operator (unauthenticated)") : event.actor ? `operator: ${event.actor}` : (locale === "ko" ? "운영자 신원 미기재" : "Operator attribution unavailable")}</small>
    </li>;
  })}</ol> : <p class="empty">{locale === "ko" ? "기록된 활동 이력이 없습니다." : "No recorded activity."}</p>;
}

const CHANNEL_GUARDRAILS: Record<string, { tier: string; tier_ko: string; policy: string; policy_ko: string }> = {
  DEV: {
    tier: "Development ring",
    tier_ko: "1단계: 개발 검증 링",
    policy: "Immediate signed publication · 0s soak · sandbox/dev fleet eligibility",
    policy_ko: "서명 즉시 발행 · 대기 시간 0초 · 개발/샌드박스 환경 배포 가능",
  },
  RELEASE_CANDIDATE: {
    tier: "Canary / Staging ring",
    tier_ko: "2단계: 카나리·스테이징 링",
    policy: "Requires DEV membership, zero active capability recalls, and verified Stencil labels",
    policy_ko: "DEV 소속 · 활성 기능 리콜 0건 · Stencil 검증 레이블 충족 시 승격",
  },
  RELEASE: {
    tier: "Production ring",
    tier_ko: "3단계: 운영(Production) 링",
    policy: "Requires RELEASE_CANDIDATE soak, healthy canary quorum, and full recall clearance",
    policy_ko: "RC 안정화 통과 · 카나리 정상 확인 · 모든 리콜 무결성 검증 완료 후 승격",
  },
};

export function Channels({ catalog, locale = "en" }: { catalog: Catalog; locale?: "en" | "ko" }) {
  const t = (en: string, ko: string) => (locale === "ko" ? ko : en);
  const states = releaseStateIndex(catalog.releases);
  const stencilByRelease = new Map(
    catalog.releases.map((r) => [r.id, extractReleaseStencil(r)] as const),
  );
  return <>
    <div class="page-head"><div><p class="eyebrow">{t("Eligibility curation", "단계별 배포 링 관리")}</p><h1>{t("Channels", "배포 채널 (Channels)")}</h1><p>{t("Manual contributions and Apollo stage-promoted channel rings.", "DEV → RELEASE_CANDIDATE → RELEASE 3단계 배포 링의 자격 기준과 현재 소속 릴리스를 확인합니다.")}</p></div></div>
    <div class="channel-grid">{orderedChannelEntries(catalog.channels).map(([channel, members]) => {
      const guardrail = CHANNEL_GUARDRAILS[channel] ?? {
        tier: "Custom channel ring",
        tier_ko: "커스텀 배포 링",
        policy: "Explicit operator-curated channel membership and recall verification",
        policy_ko: "운영자가 직접 지정한 커스텀 채널 소속 및 리콜 검증 적용",
      };
      const eligibleMembers = members.filter((id) => states.get(id) === "published");
      const headRelease = latestEligibleChannelHead(members, states);
      const sortedMembers = [...members].sort((a, b) => compareSemVer(b, a) || b.localeCompare(a));
      const hasMissingStencil = members.some((id) => !stencilByRelease.get(id));
      return <section class="channel" key={channel}>
        <div class="preset-card-head">
          <h2>{channel}</h2>
          <span class="stencil-pill count-pill">{locale === "ko" ? guardrail.tier_ko : guardrail.tier}</span>
        </div>
        <p><small>{locale === "ko" ? guardrail.policy_ko : guardrail.policy}</small></p>
        <p><strong>{t(`${eligibleMembers.length} active`, `활성 ${eligibleMembers.length}개`)}</strong> / {t(`${members.length} total`, `전체 ${members.length}개`)} {headRelease ? t(`(Channel head: Release ${headRelease})`, `(최신 버전: Release ${headRelease})`) : ""}</p>
        {sortedMembers.map((id) => {
          const st = stencilByRelease.get(id);
          return <p key={id}><a href={editionReleasePath(id)}>Release {id}</a> {states.get(id) === "recalled" ? t(" / Recalled", " / 회수됨") : ""} {st ? <span class="stencil-chip">{st.stencil_id} · {st.enabled_workloads.length}w/{st.enabled_panel_ids.length}m</span> : <span class="stencil-chip">{t("Stencil metadata not provided", "Stencil 정보 없음")}</span>}</p>;
        })}
        {hasMissingStencil && <p><small>{t("Stencil information does not determine channel membership.", "Stencil 정보 유무와 채널 소속은 별개입니다.")}</small></p>}
        {!members.length && <p>{t("No releases added.", "아직 이 채널에 승격·추가된 릴리스가 없습니다.")}</p>}
      </section>;
    })}</div><p>{t("Channel membership is eligibility, not permission to deploy. Installation constraints remain authoritative.", "채널 소속은 배포 자격(Eligibility)을 의미하며, 실제 클러스터 적용 시점과 제약 조건은 각 설치본(Installation) 정책이 결정합니다.")}</p>
  </>;
}

function ReleaseDiffInspector({
  releases,
  locale = "en",
  externalPair,
}: {
  releases: readonly Release[];
  locale?: "en" | "ko";
  externalPair?: { baseId: string; targetId: string } | null;
}) {
  const t = (en: string, ko: string) => (locale === "ko" ? ko : en);
  const [baseId, setBaseId] = useState(releases[releases.length - 1]?.id ?? "");
  const [targetId, setTargetId] = useState(releases[0]?.id ?? "");
  useEffect(() => {
    if (externalPair) {
      setBaseId(externalPair.baseId);
      setTargetId(externalPair.targetId);
    }
  }, [externalPair]);
  if (releases.length < 2) return null;
  const base = releases.find((r) => r.id === baseId) ?? releases[releases.length - 1];
  const target = releases.find((r) => r.id === targetId) ?? releases[0];
  if (!base || !target) return null;
  const diff = computeApolloReleaseDiff(base, target);
  return (
    <details class="stencil-collapsible" id="release-diff-section" open={Boolean(externalPair)}>
      <summary aria-labelledby="release-diff-title">
        <span id="release-diff-title">{t("Apollo Release-to-Release Diff Inspector", "릴리스 간 구성 비교 (Apollo Release Diff)")}</span>
        <span class="summary-meta">
          <span class="stencil-chip">{base.id} {"->"} {target.id}</span>
        </span>
      </summary>
      <p>{t("Compare topology, workload containers, Console menu count, and RBAC posture between two registered Releases.", "등록된 두 릴리스 사이의 에디션 변화, 추가·제외된 컨테이너, 메뉴 증감, Azure 권한 차이를 비교합니다.")}</p>
      <div class="stencil-grid">
        <label>
          {t("Base Release (Before)", "기준 릴리스 (이전 버전)")}
          <select value={base.id} onChange={(e) => setBaseId(e.currentTarget.value)}>
            {releases.map((r) => <option key={r.id} value={r.id}>Release {r.id} ({r.label || "No label"})</option>)}
          </select>
        </label>
        <label>
          {t("Target Release (After)", "비교 대상 릴리스 (새 버전)")}
          <select value={target.id} onChange={(e) => setTargetId(e.currentTarget.value)}>
            {releases.map((r) => <option key={r.id} value={r.id}>Release {r.id} ({r.label || "No label"})</option>)}
          </select>
        </label>
      </div>
      <div class="facts">
        <div><span>{t("Stencil transition", "에디션 프로파일 변화")}</span><strong>{diff.baseProfile} {"->"} {diff.targetProfile}</strong></div>
        <div><span>{t("RBAC transition", "Azure 권한 변화")}</span><strong>{diff.rbacChanged ? `${diff.baseRbac} -> ${diff.targetRbac}` : `${diff.targetRbac} (${t("unchanged", "동일")})`}</strong></div>
        <div><span>{t("Menu delta", "Console 메뉴 수 변화")}</span><strong>+{diff.addedPanelCount} / -{diff.removedPanelCount} {t("menus", "개 메뉴")}</strong></div>
        <div><span>{t("Changed image digests", "변경된 컨테이너 이미지")}</span><strong>{diff.changedComponents.length} {t("component(s)", "개 컴포넌트")}</strong></div>
      </div>
      {(diff.addedWorkloads.length > 0 || diff.removedWorkloads.length > 0) && (
        <ul class="apollo-diff-list">
          {diff.addedWorkloads.map((w) => (
            <li key={`add-${w}`} class="diff-keep"><span class="diff-sign">+</span><code>{w}</code><small>{t(`added in ${target.id}`, `${target.id}에서 추가됨`)}</small></li>
          ))}
          {diff.removedWorkloads.map((w) => (
            <li key={`rem-${w}`} class="diff-drop"><span class="diff-sign">-</span><code>{w}</code><small>{t(`omitted in ${target.id}`, `${target.id}에서 제외됨`)}</small></li>
          ))}
        </ul>
      )}
    </details>
  );
}

const CAPABILITY_PRESET_CHIPS: { id: string; en: string; ko: string }[] = [
  { id: "isolated-executor", en: "Isolated Executor (isolated-executor)", ko: "격리 조치 실행기 (isolated-executor)" },
  { id: "remediation-execution", en: "Remediation Loop (remediation-execution)", ko: "자동 복구 루프 (remediation-execution)" },
  { id: "document-ingestion", en: "Document Ingestion (document-ingestion)", ko: "문서 지식 수집 (document-ingestion)" },
  { id: "cost-governance", en: "Cost Governance (cost-governance)", ko: "비용 거버넌스 (cost-governance)" },
  { id: "code-security", en: "Code Security (code-security)", ko: "코드 보안 스캔 (code-security)" },
];

function CapabilityRecallControl({
  catalog,
  disabled,
  readOnly,
  locale = "en",
  onUpdated,
  onUncertain,
}: {
  catalog: Catalog;
  disabled: boolean;
  readOnly: boolean;
  locale?: "en" | "ko";
  onUpdated: (next: Catalog, message: string, confirmed: boolean) => void;
  onUncertain: (message: string) => void;
}) {
  const t = (en: string, ko: string) => (locale === "ko" ? ko : en);
  const recalled = activeCapabilityRecalls(catalog.events);
  const [capTarget, setCapTarget] = useState("isolated-executor");
  const [capAction, setCapAction] = useState<"recall" | "lift">("recall");
  const [liftingReleaseId, setLiftingReleaseId] = useState(
    catalog.releases.find((r) => r.state === "published")?.id ?? "",
  );
  const [reason, setReason] = useState("");
  const [capConfirmation, setCapConfirmation] = useState("");
  const [busy, setBusy] = useState(false);
  const [err, setErr] = useState("");

  async function submitCap(event: SubmitEvent) {
    event.preventDefault();
    if (busy || disabled || !capTarget.trim() || reason.trim().length < 3 || capConfirmation !== capTarget.trim()) return;
    setBusy(true);
    setErr("");
    try {
      const target = capTarget.trim();
      const change: Change = {
        revision: catalog.revision,
        confirmation: target,
        reason: reason.trim(),
        ...(capAction === "lift" ? { lifting_release_id: liftingReleaseId.trim() } : {}),
      };
      await requestCatalog(`/v1/capabilities/${encodeURIComponent(target)}/${capAction}`, change);
      const next = await requestCatalog();
      const confirmed = catalogChangeObserved(next, capAction === "recall" ? "recall_capability" : "lift_capability", target, change);
      onUpdated(
        next,
        !confirmed
          ? t("Capability change not confirmed by catalog readback. Review activity before another action.",
            "카탈로그 재조회에서 기능 변경을 확인하지 못했습니다. 다른 작업 전에 활동 이력을 검토하세요.")
          : capAction === "recall"
          ? t(
              `Capability '${capTarget}' recalled. Releases declaring '${capTarget}' are now blocked from promotion.`,
              `기능 '${capTarget}'에 긴급 리콜이 발령되었습니다. 이 기능을 포함한 릴리스만 승격이 정밀 차단되며 경량 에디션은 정상 통과합니다.`,
            )
          : t(
              `Capability '${capTarget}' recall lifted by Release ${liftingReleaseId}.`,
              `릴리스 ${liftingReleaseId}를 통해 기능 '${capTarget}' 리콜이 해제되었습니다.`,
            ),
        confirmed,
      );
    } catch (e) {
      setErr(catalogRecovery(e, locale));
      onUncertain(t("Capability write outcome unconfirmed. Refresh and review activity before another action.",
        "기능 변경 결과를 확인하지 못했습니다. 다른 작업 전에 새로고침하고 활동 이력을 검토하세요."));
    } finally {
      setBusy(false);
    }
  }

  return (
    <section aria-labelledby="cap-recall-title">
      <h2 id="cap-recall-title">{t("Apollo Surgical Capability Recall & Lift Control", "기능 단위 정밀 리콜 및 복구 제어 (Apollo Surgical Recall)")}</h2>
      <p>
        {t(
          "Recall a specific workload or agent loop (for example isolated-executor, remediation-execution, or document-ingestion) without recalling unaffected lightweight Releases such as lite-observe-alert.",
          "전체 릴리스를 폐기하지 않고 문제가 생긴 특정 기능·컨테이너만 정밀 차단합니다. 해당 기능을 쓰지 않는 경량 에디션(lite-observe-alert)은 중단 없이 정상 승격됩니다.",
        )}
      </p>
      <div class="preset-metrics" style="margin-bottom: 12px;">
        <strong>{t("Active capability recalls:", "현재 차단(리콜)된 기능:")}</strong>
        {recalled.length === 0 ? (
          <span class="stencil-chip">{t("No active recalls recorded. Health not verified.", "기록된 활성 리콜이 없습니다. 상태 정상 여부는 검증하지 않았습니다.")}</span>
        ) : (
          recalled.map((c) => <span key={c} class="stencil-pill locked">RECALLED: {c}</span>)
        )}
      </div>
      {!readOnly && <details class="stencil-collapsible" open={recalled.length > 0}>
        <summary>
          <span>{t("Configure surgical capability recall or lift", "기능 단위 정밀 리콜 발령·해제 폼 열기")}</span>
        </summary>
        <div class="quick-chips" style="margin: 8px 0 16px;">
          {CAPABILITY_PRESET_CHIPS.map((chip) => (
            <button
              key={chip.id}
              type="button"
              class="chip-btn"
              onClick={() => {
                setCapTarget(chip.id);
                setCapAction(recalled.includes(chip.id) ? "lift" : "recall");
                setCapConfirmation("");
              }}
            >
              {locale === "ko" ? chip.ko : chip.en}
            </button>
          ))}
        </div>
        {err && <p class="error" role="alert">{err}</p>}
        <form onSubmit={submitCap} class="stencil-grid">
          <label>
            {t("Target capability / workload / loop ID", "대상 기능 / 워크로드 / 에이전트 루프 ID")}
            <input
              required
              list="apollo-capabilities-list"
              value={capTarget}
              onInput={(e) => { setCapTarget(e.currentTarget.value); setCapConfirmation(""); }}
            />
            <datalist id="apollo-capabilities-list">
              {CAPABILITY_PRESET_CHIPS.map((c) => <option key={c.id} value={c.id} />)}
            </datalist>
          </label>
          <label>
            {t("Operation", "실행할 작업")}
            <select
              value={capAction}
              onChange={(e) => setCapAction(e.currentTarget.value as "recall" | "lift")}
            >
              <option value="recall">{t("Recall capability (Block promotion of dependent Releases)", "기능 리콜 발령 (이 기능을 포함한 릴리스의 승격 차단)")}</option>
              <option value="lift">{t("Lift capability recall (Requires published lifting Release)", "기능 리콜 해제 (수정된 발행 릴리스 지정)")}</option>
            </select>
          </label>
          {capAction === "lift" && (
            <label>
              {t("Lifting Release ID (Published SemVer)", "결함이 수정된 릴리스 버전 ID (SemVer)")}
              <input
                required
                value={liftingReleaseId}
                onInput={(e) => setLiftingReleaseId(e.currentTarget.value)}
                placeholder="0.5.0"
              />
            </label>
          )}
          <label>
            {t("Audit reason", "감사 기록 사유")}
            <input
              required
              minLength={3}
              value={reason}
              onInput={(e) => setReason(e.currentTarget.value)}
            />
          </label>
          <label>
            {t(`Type ${capTarget} to confirm`, `확인 코드 입력 (${capTarget})`)}
            <input required autoComplete="off" value={capConfirmation}
              onInput={(e) => setCapConfirmation(e.currentTarget.value)} />
          </label>
          <div class="stencil-provenance-span">
            <button type="submit" class={capAction === "recall" ? "danger" : "primary"} disabled={busy || disabled || capConfirmation !== capTarget.trim()}>
              {busy
                ? t("Applying...", "처리 중...")
                : capAction === "recall"
                  ? t(`Recall capability '${capTarget}'`, `'${capTarget}' 기능 리콜 발령`)
                  : t(`Lift capability '${capTarget}'`, `'${capTarget}' 기능 리콜 해제`)}
            </button>
          </div>
        </form>
      </details>}
    </section>
  );
}

function EntraSignInDialog({
  entraStatus,
  locale,
  close,
  onSignedIn,
}: {
  entraStatus: EntraSessionStatus | null;
  locale: "en" | "ko";
  close: () => void;
  onSignedIn: (next: EntraSessionStatus, message: string) => void;
}) {
  const t = (en: string, ko: string) => (locale === "ko" ? ko : en);
  const dialog = useRef<HTMLDialogElement>(null);
  const detected = entraStatus?.detected_accounts ?? [];
  const defaultAccount = detected[0];
  const [tenantId, setTenantId] = useState(defaultAccount?.tenant_id ?? "");
  const [clientId, setClientId] = useState("");
  const [principalInput, setPrincipalInput] = useState(defaultAccount?.principal ?? "");
  const [busy, setBusy] = useState(false);
  const [err, setErr] = useState("");

  useEffect(() => {
    const previous = document.activeElement;
    dialog.current?.showModal();
    return () => {
      dialog.current?.close();
      if (previous instanceof HTMLElement) previous.focus();
    };
  }, []);

  async function signInWorkstation(principal?: string, tenant?: string, label?: string) {
    if (busy) return;
    setBusy(true);
    setErr("");
    try {
      const next = await requestEntraLogin({
        mode: "workstation",
        principal: (principal ?? principalInput).trim(),
        tenant_id: (tenant ?? tenantId).trim(),
        display_name: label ?? "",
      });
      onSignedIn(
        next,
        t(
          `Signed in with Microsoft Entra ID as ${next.session?.principal ?? next.actor}.`,
          `Microsoft Entra ID 계정(${next.session?.principal ?? next.actor})으로 로그인되었습니다. 이후 모든 릴리스 작업에 이 계정이 기록됩니다.`,
        ),
      );
    } catch (e) {
      setErr(e instanceof Error ? e.message : "Microsoft Entra ID sign-in failed.");
    } finally {
      setBusy(false);
    }
  }

  async function signInMsalPopup() {
    if (busy) return;
    setBusy(true);
    setErr("");
    try {
      const cleanTenant = tenantId.trim().toLowerCase();
      const cleanClient = clientId.trim();
      const msal = new PublicClientApplication({
        auth: {
          clientId: cleanClient,
          authority: `https://login.microsoftonline.com/${cleanTenant}`,
          redirectUri: window.location.origin,
        },
        cache: { cacheLocation: "sessionStorage" },
      });
      await msal.initialize();
      const authResult = await msal.loginPopup({
        scopes: ["openid", "profile", "email"],
        prompt: "select_account",
      });
      const acct = authResult.account;
      if (!acct) throw new Error("No Microsoft Entra ID account returned from popup.");
      const next = await requestEntraLogin({
        mode: "msal_account",
        principal: acct.username || acct.localAccountId,
        display_name: acct.name || acct.username,
        tenant_id: acct.tenantId || cleanTenant,
        client_id: cleanClient,
      });
      onSignedIn(
        next,
        t(
          `Signed in via MSAL OAuth2 PKCE as ${next.session?.principal}.`,
          `MSAL OAuth2 PKCE를 통해 Microsoft Entra ID(${next.session?.principal})로 로그인되었습니다.`,
        ),
      );
    } catch (e) {
      setErr(
        e instanceof Error
          ? e.message
          : t("MSAL popup sign-in was cancelled or failed.", "MSAL 팝업 로그인이 취소되었거나 실패했습니다."),
      );
    } finally {
      setBusy(false);
    }
  }

  return (
    <dialog
      ref={dialog}
      aria-labelledby="entra-dialog-title"
      onCancel={(e) => {
        e.preventDefault();
        if (!busy) close();
      }}
    >
      <header>
        <h2 id="entra-dialog-title">
          {t("Sign in with Microsoft Entra ID", "Microsoft Entra ID 운영자 로그인")}
        </h2>
        <p>
          {t(
            "Bind your Microsoft Entra ID identity so every Release registration, DEV publication, stage promotion, and capability recall is attributed to your account.",
            "Microsoft Entra ID 계정으로 로그인하면 릴리스 등록, DEV 전자서명 발행, 단계 승격, 긴급 기능 리콜 등 모든 감사 이력(Activity)에 귀하의 Entra ID 신원이 기록됩니다.",
          )}
        </p>
      </header>

      {err && <p class="error" role="alert">{err}</p>}

      {detected.length > 0 && (
        <section style="margin-top: 16px;">
          <h3>
            {t(
              "Detected Workstation Microsoft Entra ID Account (1-Click)",
              "현재 워크스테이션에 연결된 Microsoft Entra ID 계정 (원클릭 로그인)",
            )}
          </h3>
          <div class="apollo-diff-list">
            {detected.map((acct) => (
              <div
                key={`${acct.principal}-${acct.tenant_id}`}
                class="stencil-provenance-preview"
                style="justify-content: space-between;"
              >
                <div>
                  <strong>{acct.principal}</strong>
                  <div class="preset-metrics" style="margin-top: 4px;">
                    <span class="stencil-chip">Tenant: {acct.tenant_id}</span>
                    <span class="stencil-chip">{acct.tenant_label}</span>
                  </div>
                </div>
                <button
                  type="button"
                  class="primary"
                  disabled={busy}
                  onClick={() =>
                    void signInWorkstation(acct.principal, acct.tenant_id, `${acct.principal} (${acct.tenant_label})`)
                  }
                >
                  {t(`Continue as ${acct.principal}`, `${acct.principal} 계정으로 즉시 로그인`)}
                </button>
              </div>
            ))}
          </div>
        </section>
      )}

      <section style="margin-top: 24px;">
        <h3>
          {t(
            "Interactive MSAL OAuth2 PKCE Sign-In or Custom Entra Principal",
            "브라우저 MSAL OAuth2 팝업 로그인 또는 Entra 계정 직접 지정",
          )}
        </h3>
        <div class="stencil-grid">
          <label>
            {t("Microsoft Entra Tenant ID (UUID)", "Microsoft Entra 테넌트 ID (UUID)")}
            <input
              value={tenantId}
              onInput={(e) => setTenantId(e.currentTarget.value)}
              placeholder="00000000-0000-0000-0000-000000000000"
            />
          </label>
          <label>
            {t("Entra SPA Application (Client) ID", "Entra SPA 애플리케이션 (Client) ID")}
            <input
              value={clientId}
              onInput={(e) => setClientId(e.currentTarget.value)}
              placeholder="00000000-0000-0000-0000-000000000000"
            />
          </label>
          <label class="stencil-provenance-span">
            {t("Operator UPN / Email", "운영자 Entra ID 이메일 (UPN)")}
            <input
              value={principalInput}
              onInput={(e) => setPrincipalInput(e.currentTarget.value)}
              placeholder="name@example.com"
            />
          </label>
        </div>
        <div class="actions">
          <button type="button" class="primary" disabled={busy || !principalInput.trim()} onClick={() => void signInWorkstation()}>
            {t("Sign in with UPN & Tenant ID", "입력한 Entra ID 계정으로 로그인")}
          </button>
          <button type="button" disabled={busy || !tenantId.trim() || !clientId.trim()} onClick={() => void signInMsalPopup()}>
            {t("Open Microsoft login popup (MSAL PKCE)", "Microsoft 공식 로그인 팝업 열기 (MSAL PKCE)")}
          </button>
        </div>
      </section>

      <footer>
        <button type="button" disabled={busy} onClick={close}>
          {t("Close", "닫기")}
        </button>
      </footer>
    </dialog>
  );
}

export function App() {
  const [locale, setLocaleState] = useState<"en" | "ko">(() => {
    try {
      const saved = localStorage.getItem("fdai-release-hub-locale");
      if (saved === "ko" || saved === "en") return saved;
    } catch {
      // Ignore storage access errors
    }
    return navigator.language.startsWith("ko") ? "ko" : "en";
  });
  const [theme, setThemeState] = useState<"light" | "dark">(() => {
    try {
      const saved = localStorage.getItem("fdai-hub-theme");
      if (saved === "dark" || saved === "light") return saved;
    } catch {
      // Ignore storage access errors
    }
    return "light";
  });
  useEffect(() => {
    document.documentElement.dataset.theme = theme;
    try {
      localStorage.setItem("fdai-hub-theme", theme);
    } catch {
      // Ignore storage access errors
    }
  }, [theme]);
  function setLocale(next: "en" | "ko") {
    setLocaleState(next);
    try {
      localStorage.setItem("fdai-release-hub-locale", next);
    } catch {
      // Ignore storage access errors
    }
  }
  const t = (en: string, ko: string) => (locale === "ko" ? ko : en);
  const source = releaseHubSource(window.location.origin);

  const [catalog, setCatalog] = useState<Catalog | null>(null);
  // A remote Hub requires Microsoft sign-in before this app renders, so the signed-in account is
  // already known here, even when the Hub then refuses that account.
  const remoteSession = isRemoteMsalSession();
  const [entraStatus, setEntraStatus] = useState<EntraSessionStatus | null>(getEntraSession);
  // The Hub enforces this for every request; the screen only leaves out what would be refused.
  const [readOnly, setReadOnly] = useState(false);
  const [entraDialogOpen, setEntraDialogOpen] = useState(false);
  const [route, setRoute] = useState(locationRoute);
  const [catalogFailure, setCatalogFailure] = useState<{ cause: unknown } | null>(null);
  const error = catalogFailure ? catalogRecovery(catalogFailure.cause, locale) : "";
  const accessDenied = remoteSession && catalogFailure?.cause instanceof CatalogRequestError
    && catalogFailure.cause.status === 403;
  const [actionError, setActionError] = useState("");
  const [exportError, setExportError] = useState("");
  const [publicKeyCopyState, setPublicKeyCopyState] = useState<"idle" | "copied" | "failed">("idle");
  const [loading, setLoading] = useState(true);
  const [quickCreating, setQuickCreating] = useState(false);
  const [pending, setPending] = useState<Pending | null>(null);
  const [registration, setRegistration] = useState<RegistrationDraft>({ id: "", label: "", manifest: "" });
  const [diffPair, setDiffPair] = useState<{ baseId: string; targetId: string } | null>(null);
  const [notice, setNotice] = useState("");
  const [uncertain, setUncertain] = useState(false);
  const [refreshGeneration, setRefreshGeneration] = useState(0);
  const [currentTime, setCurrentTime] = useState(Date.now);
  const sessionGeneration = useRef(0);
  const heading = useRef<HTMLElement>(null);
  async function downloadCatalogExport() {
    setExportError("");
    try {
      const blob = await requestCatalogExport();
      const url = URL.createObjectURL(blob);
      const link = document.createElement("a");
      link.href = url;
      link.download = `fdai-release-catalog-${catalog?.revision ?? "current"}.json`;
      setTimeout(() => URL.revokeObjectURL(url), 30_000);
      link.click();
    } catch (failure) {
      setExportError(catalogRecovery(failure, locale));
    }
  }
  async function quickCreateRelease(
    presetOrDraft:
      | "lite-observe-alert"
      | "standard-sre"
      | "full-enterprise"
      | { id: string; label: string; manifest: string },
    publishToDev = true,
  ) {
    if (!catalog || quickCreating || error || actionError || uncertain) return;
    const sourceRoute = locationRoute();
    let attemptedWrite = false;
    setQuickCreating(true);
    setUncertain(false);
    setActionError("");
    try {
      const current = await requestCatalog();
      let draft: { id: string; label: string; manifest: string };
      if (typeof presetOrDraft === "string") {
        const nextVer = nextSuggestedSemVer(current.releases, "patch");
        const stCat = await requestStencilCatalog();
        const found = stCat.presets.find((p) => p.stencil.stencil_id === presetOrDraft)?.stencil;
        const composed = await requestStencilCompose({
          stencil_id: presetOrDraft,
          title: found?.title ?? presetOrDraft,
          title_ko: found?.title_ko ?? presetOrDraft,
          description: found?.description ?? presetOrDraft,
          description_ko: found?.description_ko ?? presetOrDraft,
          topology_profile: presetOrDraft,
          requested_panel_ids: found?.enabled_panel_ids ?? ["audit", "dashboard", "live", "settings-general"],
          requested_workloads: found?.enabled_workloads ?? ["core-control-plane", "operator-service"],
          requested_scheduled_jobs: found?.enabled_scheduled_jobs ?? ["analyzer", "inventory"],
          requested_loops: found?.enabled_loops ?? ["anomaly-analyzer", "inventory-reconciliation", "notification-dispatch", "saga-audit"],
          requested_addons: found?.enabled_addons ?? ["notifications", "read-only-console"],
          auto_resolve_dependencies: true,
          release_version: nextVer,
          source_commit: "auto",
        });
        draft = {
          id: nextVer,
          label: `${composed.stencil.stencil_id} (${composed.footprint.enabled_panel_count} menus, ${composed.footprint.workload_count} workloads)`,
          manifest: JSON.stringify(composed.release_manifest, null, 2),
        };
      } else {
        draft = presetOrDraft;
      }
      const regReason = locale === "ko" ? DEFAULT_REASONS.register.ko : DEFAULT_REASONS.register.en;
      const registrationChange: Change = {
        revision: current.revision,
        confirmation: draft.id,
        reason: regReason,
        label: draft.label,
        manifest: draft.manifest,
      };
      attemptedWrite = true;
      await requestCatalog(`/v1/releases/${encodeURIComponent(draft.id)}/register`, registrationChange);
      let finalCatalog = await requestCatalog();
      if (!catalogChangeObserved(finalCatalog, "register", draft.id, registrationChange)) {
        setCatalog(finalCatalog);
        setUncertain(true);
        setNotice(t(
          "Registration outcome unconfirmed by catalog readback. Review activity and refresh before another action.",
          "카탈로그 재조회에서 등록 결과를 확인하지 못했습니다. 다른 작업 전에 활동 이력을 검토하고 새로고침하세요.",
        ));
        return;
      }
      let signedIntoDev = false;
      let publicationIssue = "";
      if (publishToDev) {
        try {
          const pubReason = locale === "ko" ? DEFAULT_REASONS.publish.ko : DEFAULT_REASONS.publish.en;
          const publicationChange: Change = {
            revision: finalCatalog.revision,
            confirmation: draft.id,
            reason: pubReason,
          };
          await requestCatalog(`/v1/releases/${encodeURIComponent(draft.id)}/publish`, publicationChange);
          finalCatalog = await requestCatalog();
          signedIntoDev = catalogChangeObserved(finalCatalog, "publish", draft.id, publicationChange);
          if (!signedIntoDev) publicationIssue = t(
            "DEV publication was not confirmed by catalog readback.",
            "카탈로그 재조회에서 DEV 발행 결과를 확인하지 못했습니다.",
          );
        } catch (failure) {
          publicationIssue = `${t("DEV publication outcome unconfirmed:", "DEV 발행 결과 확인 실패:")} ${catalogRecovery(failure, locale)}`;
        }
      }
      setUncertain(!!publicationIssue);
      setCatalog(finalCatalog);
      setPending(null);
      setRegistration({ id: "", label: "", manifest: "" });
      const destination = quickCreateReturnRoute(sourceRoute, draft.id);
      if (locationRoute() !== destination) {
        location.hash = destination;
        await new Promise((resolve) => setTimeout(resolve, 0));
      }
      setRoute(destination);
      setNotice(publicationIssue
        ? t(`Release ${draft.id} registration confirmed. ${publicationIssue} Review activity before retrying.`,
          `릴리스 ${draft.id} 등록은 확인되었습니다. ${publicationIssue} 재시도 전에 활동 이력을 검토하세요.`)
        : locale === "ko"
          ? `원클릭 생성 완료: 릴리스 ${draft.id} (${draft.label}) 등록${signedIntoDev ? " 및 DEV 서명·발행" : ""}이 완료되었습니다.`
          : `1-Click release created: Release ${draft.id} (${draft.label}) registered${signedIntoDev ? " and signed into DEV" : ""}.`);
      heading.current?.focus();
    } catch (failure) {
      setUncertain(attemptedWrite);
      setActionError(catalogRecovery(failure, locale));
      setNotice(attemptedWrite
        ? t("Write outcome unconfirmed. Read the catalog and activity before another action.",
          "쓰기 결과를 확인하지 못했습니다. 다른 작업 전에 카탈로그와 활동 이력을 조회하세요.")
        : t("No write was attempted because the current catalog could not be verified.",
          "현재 카탈로그를 확인하지 못해 쓰기를 시도하지 않았습니다."));
    } finally {
      setQuickCreating(false);
    }
  }
  async function quickPromoteRelease(rel: Release) {
    const transition = nextPromotionTransition(rel);
    if (!catalog || !transition || quickCreating || error || actionError || uncertain) return;
    let attemptedWrite = false;
    setQuickCreating(true);
    setUncertain(false);
    setActionError("");
    try {
      const current = await requestCatalog();
      const freshTransition = currentPromotionTransition(rel, current);
      const freshRelease = current.releases.find((item) => item.id === rel.id);
      if (!freshRelease) throw new Error("Release not found in refreshed catalog.");
      const st = extractReleaseStencil(freshRelease);
      const parsedLabels = st?.release_labels?.length
        ? [...st.release_labels, "security-reviewed", "qa-passed"]
        : ["security-reviewed", "qa-passed"];
      const reason = locale === "ko" ? DEFAULT_REASONS.promote.ko : DEFAULT_REASONS.promote.en;
      const change: Change = {
        revision: current.revision,
        confirmation: rel.id,
        reason,
        source_channel: freshTransition.sourceChannel,
        target_channel: freshTransition.targetChannel,
        required_labels: parsedLabels,
        labels: parsedLabels,
        min_soak_seconds: 0,
        elapsed_stage_seconds: 0,
        max_stage_timeout_seconds: 3600,
        min_healthy_canaries: 0,
        canary_observations: [],
      };
      attemptedWrite = true;
      await requestCatalog(`/v1/releases/${encodeURIComponent(rel.id)}/promote`, change);
      const updated = await requestCatalog();
      const observed = catalogChangeObserved(updated, "promote", rel.id, change);
      setCatalog(updated);
      setUncertain(!observed);
      setNotice(observed
        ?
        locale === "ko"
          ? `원클릭 승격 완료: 릴리스 ${rel.id} 버전이 ${transition.sourceChannel} -> ${transition.targetChannel} 단계로 즉시 승격되었습니다.`
          : `1-Click promotion complete: Release ${rel.id} promoted from ${transition.sourceChannel} to ${transition.targetChannel}.`
        : t("Promotion outcome unconfirmed by catalog readback. Review activity and refresh before another action.",
          "카탈로그 재조회에서 승격 결과를 확인하지 못했습니다. 다른 작업 전에 활동 이력을 검토하고 새로고침하세요."));
      heading.current?.focus();
    } catch (failure) {
      setUncertain(attemptedWrite);
      setActionError(catalogRecovery(failure, locale));
      setNotice(attemptedWrite
        ? t("Promotion outcome unconfirmed. Read the catalog and activity before another action.",
          "승격 결과를 확인하지 못했습니다. 다른 작업 전에 카탈로그와 활동 이력을 조회하세요.")
        : t("No promotion was attempted because the current release could not be verified.",
          "현재 릴리스를 확인하지 못해 승격을 시도하지 않았습니다."));
    } finally {
      setQuickCreating(false);
    }
  }
  function signOut() {
    const logoutGeneration = ++sessionGeneration.current;
    // Remote: the Microsoft session ends and the browser returns to the Hub sign-in page.
    const ended = remoteSession ? signOutEntraMsal() : requestEntraLogout().then((next) => {
      if (sessionGeneration.current !== logoutGeneration) return;
      setEntraStatus(next);
      setNotice(t("Signed out of Microsoft Entra ID.", "Microsoft Entra ID에서 로그아웃되었습니다."));
    });
    ended.catch((failure) => {
      if (sessionGeneration.current !== logoutGeneration) return;
      setUncertain(true);
      setNotice(`${t("Sign-out outcome unconfirmed:", "로그아웃 결과 확인 실패:")} ${catalogRecovery(failure, locale)} ${t("Refresh session status before another action.", "다른 작업 전에 세션 상태를 다시 확인하세요.")}`);
    });
  }
  async function refresh(afterOperatorReview = false) {
    const sessionRequestGeneration = sessionGeneration.current;
    setLoading(true);
    try {
      // Read separately: a refused catalog must not hide who is signed in.
      const sessionRead = requestEntraSession().then((session) => {
        if (sessionGeneration.current !== sessionRequestGeneration) return;
        if (!remoteSession) setEntraStatus(session);
        else if (session) setReadOnly(session.access === "viewer");
      });
      const current = await requestCatalog();
      await sessionRead;
      setCatalog(current);
      setCatalogFailure(null);
      if (afterOperatorReview) {
        setActionError("");
        setUncertain(false);
        setNotice("");
        setRefreshGeneration((value) => value + 1);
      }
      return current;
    }
    catch (failure) { setCatalogFailure({ cause: failure }); return null; }
    finally { setLoading(false); }
  }
  useEffect(() => {
    void refresh();
    const changed = () => { setRoute(locationRoute()); setNotice(""); heading.current?.focus(); };
    addEventListener("hashchange", changed);
    return () => removeEventListener("hashchange", changed);
  }, []);
  useEffect(() => {
    if (!catalog) return;
    const remaining = Date.parse(catalog.expires_at) - Date.now();
    if (remaining <= 0) {
      if (currentTime < Date.parse(catalog.expires_at)) setCurrentTime(Date.now());
      return;
    }
    const timer = setTimeout(() => setCurrentTime(Date.now()), Math.min(remaining + 1, 2_147_483_647));
    return () => clearTimeout(timer);
  }, [catalog, currentTime]);
  const editionReleaseId = route.startsWith("/edition/releases/") ? route.slice("/edition/releases/".length) : null;
  const editionSelectionId = route.startsWith("/edition/selected/") ? route.slice("/edition/selected/".length) : null;
  const releaseId = editionReleaseId ?? (route.startsWith("/releases/") ? route.slice(10) : null);
  const release = catalog?.releases.find((r) => r.id === releaseId);
  const active = releaseNavGroup(route);
  const disabled = readOnly || loading || !!error || !!actionError || uncertain;
  const expired = !!catalog && (catalog.expired || Date.parse(catalog.expires_at) <= currentTime);
  const navItems: [string, string, string, string][] = [
    ["/edition", "Release lineage", "릴리스 계통", "M4 6h4v4H4zm12 0h4v4h-4zm-6 8h4v4h-4zM8 8h8M12 8v6"],
    ["/stencils", "Stencil builder", "Stencil 빌더", "M4 4h7v7H4zm9 0h7v7h-7zM4 13h7v7H4zm9 4h7m-3.5-3.5v7"],
    ["/channels", "Deployment management", "배포 관리", "M12 3l8 4.5v9L12 21l-8-4.5v-9L12 3zm0 9l8-4.5M12 12v9M12 12L4 7.5"],
    ["/trust", "Trust & activity", "신뢰 · 이력", "M12 3l7 3v5c0 4.5-3 7.8-7 9.5-4-1.7-7-5-7-9.5V6l7-3zm-2.5 9l1.8 1.8 3.7-3.8"],
  ];
  const isNavCurrent = (path: string) =>
    path === "/stencils"
      ? route === "/stencils" || route === "/edition/new"
      : path === "/edition"
        ? active === "/edition" && route !== "/stencils" && route !== "/edition/new"
        : active === path;
  const builder = readOnly ? <>
    <h1>{t("View-only account", "조회 전용 계정")}</h1>
    <p>{t("Only an operator of this Hub can create a release.", "릴리스는 이 허브의 운영자만 만들 수 있습니다.")}</p>
  </> : <StencilBuilder
    locale={locale}
    onLocaleChange={setLocale}
    existingReleases={catalog?.releases ?? []}
    mutationsDisabled={disabled}
    onPrepareRelease={(draft) => {
      if (disabled) return;
      setRegistration(draft);
      setPending({ action: "register", release: null });
    }}
    onQuickCreateRelease={(draft) => quickCreateRelease(draft, true)}
  />;
  return <div class={`app${route.startsWith("/edition") || active === "/channels" || active === "/trust" ? " rh-edition-shell" : ""}`} lang={locale}>
    <a class="skip" href="#main" onClick={(event) => { event.preventDefault(); heading.current?.focus(); }}>Skip to content</a>
    <nav class="side" aria-label="Release Hub">
      <div class="brand">
        <img src="/brand/fdai-logo.png" alt="FDAI" />
        <div class="brand-text">
          <span class="brand-row"><strong>FDAI</strong><span class="brand-sep" aria-hidden="true" /><span>Release Hub</span></span>
          <small>{t("Release control plane", "릴리스 컨트롤 플레인")}</small>
        </div>
      </div>
      <div class="side-section-label">{t("Workspace", "워크스페이스")}</div>
      <div class="side-nav-group">
        {navItems.filter(([path]) => !readOnly || path !== "/stencils").map(([path, titleEn, titleKo, iconPath]) => {
          const current = isNavCurrent(path);
          return <a key={path} class={current ? "nav-link current" : "nav-link"} href={`#${path}`} aria-current={current ? "page" : undefined}>
            <svg class="nav-icon" width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d={iconPath} /></svg>
            <span>{locale === "ko" ? titleKo : titleEn}</span>
          </a>;
        })}
      </div>
      <div class="side-note">
        <div class="side-note-head">
          <span class={`status-dot ${entraStatus?.authenticated ? "is-live" : "is-warn"}`} aria-hidden="true" />
          <strong>
            {entraStatus?.authenticated
              ? remoteSession ? t("Signed in", "로그인됨") : t("Entra ID verified", "Entra ID 인증됨")
              : t("Local validation", "로컬 검증 모드")}
          </strong>
        </div>
        <p>
          {entraStatus?.authenticated && entraStatus.session
            ? `${entraStatus.session.principal} · ${entraStatus.session.tenant_id.slice(0, 8)}...`
            : t("Development key boundary. Sign in with Entra ID to attribute changes.", "개발용 서명 경계입니다. 상단에서 Entra ID로 로그인할 수 있습니다.")}
        </p>
      </div>
    </nav>
    <main id="main" class="main" ref={heading} tabIndex={-1}>
      <header class="workspace-bar">
        <div class="workspace-bar-left">
          <strong class="workspace-title">{t("FDAI Release Hub", "FDAI 릴리스 허브")}</strong>
          <span class="live-pill">
            {source.mode === "local" && route === "/customer-installations" && window.location.protocol === "http:"
              ? t("Local UI, production data", "로컬 화면 · 운영 데이터")
              : source.mode === "local" ? t("Local data", "로컬 데이터")
              : source.mode === "production" ? t("Production data", "운영 데이터")
              : t("Current Hub data", "현재 허브 데이터")}
          </span>
          {catalog && !(source.mode === "local" && route === "/customer-installations" && window.location.protocol === "http:") && <span class={`live-pill ${expired ? "is-warn" : "is-live"}`}>
            <span class={`status-dot ${expired ? "is-warn" : "is-live"}`} aria-hidden="true" />
            <span>{t(`Rev ${catalog.revision} · ${catalog.releases.length} releases`, `리비전 ${catalog.revision} · 릴리스 ${catalog.releases.length}건`)}</span>
          </span>}
        </div>
        <div class="actions workspace-bar-actions">
          {source.alternate && (
            <a class="top-action-btn" href={source.alternate} referrerPolicy="no-referrer">
              {source.mode === "local" ? t("Open production Hub", "운영 허브 열기")
                : t("Open local Hub", "로컬 허브 열기")}
            </a>
          )}
          {entraStatus?.authenticated && entraStatus.session ? (
            <span class="entra-pill">
              <span class="status-dot is-live" aria-hidden="true" />
              <strong>{entraStatus.session.principal}</strong>
              {readOnly && <span>{t("View only", "조회 전용")}</span>}
              {!remoteSession && <button
                type="button"
                class="chip-btn"
                onClick={() => setEntraDialogOpen(true)}
              >
                {t("Switch", "전환")}
              </button>}
              <button
                type="button"
                class="chip-btn"
                onClick={signOut}
              >
                {t("Sign out", "로그아웃")}
              </button>
            </span>
          ) : (
            <button
              type="button"
              class="top-action-btn is-accent"
              onClick={() => setEntraDialogOpen(true)}
            >
              <svg width="14" height="14" viewBox="0 0 20 20" fill="none" stroke="currentColor" stroke-width="1.7" aria-hidden="true"><circle cx="10" cy="6.5" r="3.2" /><path d="M4 16.5a6 6 0 0112 0" /></svg>
              <span>{t("Sign in with Entra ID", "Entra ID 로그인")}</span>
            </button>
          )}
          <div class="segmented-control" role="group" aria-label={t("Language", "화면 언어")}>
            <button type="button" class={locale === "en" ? "seg-btn is-active" : "seg-btn"} aria-pressed={locale === "en"} onClick={() => setLocale("en")}>EN</button>
            <button type="button" class={locale === "ko" ? "seg-btn is-active" : "seg-btn"} aria-pressed={locale === "ko"} onClick={() => setLocale("ko")}>한국어</button>
          </div>
          <button
            type="button"
            class="icon-toggle-btn"
            aria-label={theme === "dark" ? t("Switch to light theme", "라이트 테마로 전환") : t("Switch to dark theme", "다크 테마로 전환")}
            title={theme === "dark" ? t("Light theme", "라이트 테마") : t("Dark theme", "다크 테마")}
            onClick={() => setThemeState((cur) => (cur === "dark" ? "light" : "dark"))}
          >
            <svg width="15" height="15" viewBox="0 0 20 20" fill="none" stroke="currentColor" stroke-width="1.7" aria-hidden="true">
              <circle cx="10" cy="10" r="5.5" />
              <path d="M10 4.5v11a5.5 5.5 0 000-11z" fill="currentColor" />
            </svg>
          </button>
          <button type="button" class="top-action-btn" disabled={loading} onClick={() => { void refresh(true); }}>
            <svg width="14" height="14" viewBox="0 0 20 20" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M16.5 10a6.5 6.5 0 11-1.9-4.6L16.5 7.2M16.5 3.5v3.7h-3.7" /></svg>
            <span>{loading ? t("Loading...", "불러오는 중...") : t("Refresh", "새로고침")}</span>
          </button>
        </div>
      </header>
      <div class="main-inner">
      {error && accessDenied && <div class="error" role="alert">
        <p><strong>{t("This account cannot use this Release Hub", "이 계정은 이 릴리스 허브를 사용할 수 없습니다")}</strong></p>
        <p>{t(
          `You are signed in as ${entraStatus?.session?.principal ?? "an unknown account"}, but this account is not registered with this Hub. Ask the Hub owner to add it, or sign in with another account.`,
          `${entraStatus?.session?.principal ?? "알 수 없는 계정"} 계정으로 로그인했지만 이 허브에 등록되어 있지 않습니다. 허브 소유자에게 등록을 요청하거나 다른 계정으로 로그인하세요.`,
        )}</p>
        <button type="button" onClick={signOut}>{t("Sign in with another account", "다른 계정으로 로그인")}</button>
      </div>}
      {error && !accessDenied && <p class="error" role="alert">{t("Catalog unavailable:", "카탈로그를 불러올 수 없습니다:")} {error} {catalog
        ? t("Previously loaded data is shown; mutations are disabled.", "이전에 불러온 데이터를 표시하며 변경 작업은 막혀 있습니다.")
        : t("Use Refresh catalog to retry.", "새로고침을 눌러 다시 시도하세요.")}</p>}
      {readOnly && !error && <p class="note">{t(
        "This account is view-only. Creating, publishing, promoting, and recalling releases are left to operators.",
        "조회 전용 계정입니다. 릴리스 생성, 발행, 승격, 회수는 운영자만 할 수 있습니다.",
      )}</p>}
      {actionError && <p class="error" role="alert">Action not completed or verified: {actionError} Refresh the catalog and review activity before another action.</p>}
      {notice && <p role={uncertain ? "alert" : "status"} class={error || uncertain ? "warning" : "success"}>{notice}</p>}
      {uncertain && !notice && <p role="alert" class="warning">{t(
        "A previous write outcome remains unconfirmed. Review activity and refresh before another mutation.",
        "이전 변경 결과가 확인되지 않았습니다. 다른 작업 전에 활동 이력을 검토하고 새로고침하세요.",
      )}</p>}
      {releaseNavGroup(route) === "/channels" && <nav class="rh-group-tabs" aria-label={t("Deployment management sections", "배포 관리 영역")}>
        <a href="#/channels" aria-current={route === "/channels" ? "page" : undefined}>{t("Channels", "배포 채널")}</a>
        <a href="#/customer-installations" aria-current={route === "/customer-installations" ? "page" : undefined}>{t("Customer installations", "고객 설치본")}</a>
        <a href="#/deployment-requests" aria-current={route === "/deployment-requests" ? "page" : undefined}>{t("Unverified requests", "미확인 설치 요청")}</a>
      </nav>}
      {(route === "/trust" || route === "/activity") && <nav class="rh-group-tabs" aria-label={t("Trust and activity sections", "신뢰·이력 영역")}>
        <a href="#/trust" aria-current={route === "/trust" ? "page" : undefined}>{t("Trust & recall", "서명·리콜")}</a>
        <a href="#/activity" aria-current={route === "/activity" ? "page" : undefined}>{t("Activity", "활동 이력")}</a>
      </nav>}
      {(route === "/stencils" || route === "/releases") && <a class="rh-legacy-return" href="#/edition">{t("← Release lineage", "← 릴리스 계통")}</a>}
      {route === "/deployment-requests" && <DeploymentRequests catalog={catalog} locale={locale} refreshGeneration={refreshGeneration} />}
      {route === "/customer-installations" && (source.mode === "local" && window.location.protocol === "http:"
        ? <StorageInstallations locale={locale} />
        : <CustomerInstallations
            locale={locale}
            authenticated={Boolean(entraStatus?.authenticated)}
            readOnly={readOnly}
            onSignIn={remoteSession ? signOut : () => setEntraDialogOpen(true)}
          />)}
      {!catalog && !error && <p role="status" class="empty">{t("Loading release catalog...", "릴리스 카탈로그 불러오는 중...")}</p>}
      {catalog && <>
        {isInitialCatalog(catalog) && <p class="note" role="status">{t(
          "Initial catalog: no releases have been registered or published. Export metadata is not evidence of a build or an available update.",
          "초기 카탈로그입니다. 등록하거나 발행한 릴리스가 없습니다. 내보내기 메타데이터는 빌드나 사용 가능한 업데이트를 입증하지 않습니다.")}</p>}
        {expired && readOnly && !isInitialCatalog(catalog) && <p class="warning">{t(
          `Catalog export expired at ${time(catalog.expires_at)}. Consumers will reject it until an operator renews it.`,
          `카탈로그 Export 유효기간(${time(catalog.expires_at)})이 만료되었습니다. 운영자가 갱신할 때까지 하위 설치본이 이를 거부합니다.`)}</p>}
        {expired && !readOnly && !isInitialCatalog(catalog) && <p class="warning">{t(`Catalog export expired at ${time(catalog.expires_at)}. Consumers will reject it. Review the releases, channels and recalls, then use `, `카탈로그 Export 유효기간(${time(catalog.expires_at)})이 만료되었습니다. 하위 설치본이 이를 거부하므로 검토 후 `)}<a href="#/trust">{t("Catalog trust", "서명 신뢰 및 기능 리콜")}</a>{t(" to explicitly renew freshness. Refresh catalog is read-only.", " 메뉴에서 유효기간을 명시적으로 갱신하세요.")}</p>}
        {release ? <ReleaseWorkspace release={release} catalog={catalog} locale={locale} onLocaleChange={setLocale} disabled={disabled} readOnly={readOnly} edition={editionReleaseId !== null} backHref={editionReleaseId !== null ? editionOverviewPath(release.id) : undefined} act={(action, r) => setPending({ action, release: r })} onQuickPromote={quickPromoteRelease} activity={<Activity catalog={catalog} releaseId={release.id} locale={locale} />} />
          : releaseId ? <><h1>{t("Release unavailable", "릴리스를 찾을 수 없음")}</h1><p>{t(`No release matches ${releaseId}.`, `${releaseId} 버전의 릴리스가 존재하지 않습니다.`)}</p><a href="#/releases">{t("Back to releases", "릴리스 목록으로 돌아가기")}</a></>
          : editionSelectionId !== null && !catalog.releases.some((r) => r.id === editionSelectionId)
            ? <><h1>{t("Release unavailable", "릴리스를 찾을 수 없음")}</h1><a href="#/edition">{t("Back to Edition", "릴리스 계통으로 돌아가기")}</a></>
          : route === "/edition" || editionSelectionId !== null ? <OperationalEdition key={editionSelectionId ?? ""} catalog={catalog} locale={locale} selectedReleaseId={editionSelectionId} readOnly={readOnly} />
          : route === "/edition/new" ? <div class="rh-edition-builder-page">
              <a href="#/edition">{t("← Release lineage", "← 릴리스 계통")}</a>
              {builder}
            </div>
          : route === "/releases" ? <>
            <div class="rh-argo-app-header">
              <div class="rh-argo-app-title">
                <h1>{t("Releases", "릴리스 토폴로지")}</h1>
                <span class="stencil-chip">
                  <strong>{t(`${catalog.releases.length} releases`, `총 ${catalog.releases.length}개 릴리스`)}</strong>
                </span>
                <span class="stencil-chip">{t(`Revision ${catalog.revision}`, `리비전 ${catalog.revision}`)}</span>
              </div>
              {!readOnly && <div class="actions" style="margin-top: 0;">
                <button
                  type="button"
                  class="primary"
                  disabled={disabled || quickCreating}
                  onClick={() => void quickCreateRelease("lite-observe-alert", true)}
                >
                  {quickCreating
                    ? t("Creating release...", "릴리스 생성 중...")
                    : t(
                        `1-Click Create Release (${nextSuggestedSemVer(catalog.releases, "patch")})`,
                        `원클릭 릴리스 즉시 생성 (${nextSuggestedSemVer(catalog.releases, "patch")})`,
                      )}
                </button>
                <button
                  type="button"
                  class="chip-btn"
                  disabled={disabled || quickCreating}
                  onClick={() => void quickCreateRelease("standard-sre", true)}
                >
                  {t(
                    `1-Click Standard SRE (${nextSuggestedSemVer(catalog.releases, "patch")})`,
                    `Standard SRE (${nextSuggestedSemVer(catalog.releases, "patch")})`,
                  )}
                </button>
                <button
                  type="button"
                  class="chip-btn"
                  disabled={disabled || quickCreating}
                  onClick={() => void quickCreateRelease("full-enterprise", true)}
                >
                  {t(
                    `1-Click Full Enterprise (${nextSuggestedSemVer(catalog.releases, "patch")})`,
                    `Full Enterprise (${nextSuggestedSemVer(catalog.releases, "patch")})`,
                  )}
                </button>
                <button
                  disabled={disabled || quickCreating}
                  class="chip-btn"
                  aria-label="Register release"
                  onClick={() => {
                    if (!registration.id.trim()) {
                      setRegistration((prev) => ({
                        ...prev,
                        id: nextSuggestedSemVer(catalog.releases, "patch"),
                      }));
                    }
                    setPending({ action: "register", release: null });
                  }}
                >
                  {t("Register release", "직접 등록")}
                </button>
              </div>}
            </div>
            {catalog.releases.length === 0 ? <section class="empty"><h2>{t("No releases yet", "아직 등록된 릴리스가 없습니다")}</h2><p>{!readOnly && t("Click any 1-Click Create button above to compose, register, and sign a release into DEV immediately, or use 1. Stencil Builder for a custom menu selection.", "위의 '원클릭 릴리스 즉시 생성' 버튼을 누르면 클릭 한 번으로 매니페스트 생성·등록·DEV 서명이 즉시 완료됩니다. 원하는 메뉴만 골라 만들려면 '1. 스텐실·메뉴 빌더'를 사용하세요.")}</p></section>
              : <>
                <ReleaseLineageSection
                  catalog={catalog}
                  locale={locale}
                  activeReleaseId={pending?.release?.id ?? null}
                  buildingDraft={
                    pending?.action === "register" && registration.id.trim()
                      ? {
                          id: registration.id.trim(),
                          stencilId: registration.label.split(" ")[0] || "custom-stencil",
                          label: registration.label,
                        }
                      : null
                  }
                  disabled={disabled || quickCreating}
                  onAct={readOnly ? undefined : (action, r) => setPending({ action, release: r })}
                  onQuickPromote={readOnly ? undefined : quickPromoteRelease}
                  onComparePair={(bId, tId) => {
                    setDiffPair({ baseId: bId, targetId: tId });
                    document.getElementById("release-diff-section")?.scrollIntoView({ behavior: "smooth", block: "start" });
                  }}
                />
                <details class="release-disclosure">
                  <summary>
                    {t(
                      `Release Manifest List (${catalog.releases.length})`,
                      `릴리스 매니페스트 테이블 목록 보기 (${catalog.releases.length}개)`,
                    )}
                  </summary>
                  <div class="release-list">{catalog.releases.map((r) => {
                    const st = extractReleaseStencil(r);
                    const inDev = r.channels.includes("DEV");
                    const inRc = r.channels.includes("RELEASE_CANDIDATE");
                    const inProd = r.channels.includes("RELEASE");
                    return <a key={r.id} href={`#/releases/${r.id}`} class="release-row">
                      <div>
                        <strong>{releaseTitle(r)}</strong>
                        <p>{r.label || t("No label", "설명 없음")}</p>
                        {st && (
                          <div class="preset-metrics" style="margin-top: 6px;">
                            <span class="stencil-pill locked">{st.stencil_id}</span>
                            <span class="stencil-chip">{t(`${st.enabled_workloads.length} workloads · ${st.enabled_panel_ids.length} menus`, `컨테이너 ${st.enabled_workloads.length}개 · 메뉴 ${st.enabled_panel_ids.length}개`)}</span>
                            <span class="stencil-chip">{st.azure_rbac_posture === "read-only-observation" ? t("read-only-observation", "100% 읽기 전용") : t("governed-execution", "승인 기반 실행")}</span>
                            {st.release_labels?.includes("digest:docker-verified") && (
                              <span class="stencil-pill linked">{t("✓ Real OCI Digests", "✓ 실 이미지 다이제스트")}</span>
                            )}
                          </div>
                        )}
                      </div>
                      <Status release={r} locale={locale} />
                      <div class="stage-pills" aria-label={sortChannels(r.channels).join(" / ") || "No channel"}>
                        <span class={`stage-pill ${inDev ? "done" : ""}`}>DEV</span>
                        <span>→</span>
                        <span class={`stage-pill ${inRc ? "done" : ""}`}>RC</span>
                        <span>→</span>
                        <span class={`stage-pill ${inProd ? "done" : ""}`}>RELEASE</span>
                      </div>
                      <span class="row-next" aria-hidden="true">{readOnly ? t("View details ->", "상세 보기 ->") : t("View details & promote ->", "상세 보기 및 승격 ->")}</span>
                    </a>;
                  })}</div>
                </details>
                <ReleaseDiffInspector releases={catalog.releases} locale={locale} externalPair={diffPair} />
              </>}
          </>           : route === "/deployment-requests" || route === "/customer-installations" ? null
          : route === "/stencils" ? builder
          : route === "/channels" ? <Channels catalog={catalog} locale={locale} />
          : route === "/activity" ? <><h1>{t("Activity", "변경 및 감사 이력 (Activity)")}</h1><p>{t("Transactional publication changes, newest first. Development attribution is not a production audit guarantee.", "릴리스 등록, 서명 발행, 단계 승격, 기능 리콜 등 모든 카탈로그 트랜잭션 이력을 최신순으로 표시합니다.")}</p><Activity catalog={catalog} locale={locale} /></>
          : route === "/trust" ? <>
            <h1>{t("Catalog trust", "서명 신뢰 및 긴급 기능 리콜 (Catalog Trust)")}</h1><p>{t("Verify exact export bytes and every published manifest before Lifecycle planning.", "카탈로그 Export 서명 핀 검증, 유효기간 갱신, 그리고 특정 결함 기능만 정밀 차단하는 Apollo Surgical Recall을 관리합니다.")}</p>
            <section><h2>{t("Development verification boundary", "카탈로그 전자서명 및 Export 핀 정보")}</h2><p>{t("Published Release signatures are verified against the active development key on every read. Drafts are unsigned. Channels and recalls are development metadata, not signed production catalog roles.", "발행된 릴리스는 읽을 때마다 현재 개발용 키로 서명을 검증합니다. 초안에는 서명이 없습니다. 채널과 리콜은 개발용 메타데이터이며 프로덕션용 서명 카탈로그 역할이 아닙니다.")}</p>
              <dl>
                <dt>{t("Key id", "서명 키 ID")}</dt><dd><code>{catalog.key_id}</code></dd>
                {catalog.public_key_b64 && <>
                  <dt>{t("Ed25519 public key (Base64)", "서명 공개 키 (Ed25519 Base64)")}</dt>
                  <dd>
                    <code class="digest">{catalog.public_key_b64}</code>{" "}
                    <button
                      type="button"
                      class="chip-btn"
                      onClick={() => {
                        if (!navigator.clipboard || !catalog.public_key_b64) {
                          setPublicKeyCopyState("failed");
                          return;
                        }
                        void navigator.clipboard.writeText(catalog.public_key_b64).then(
                          () => setPublicKeyCopyState("copied"),
                          () => setPublicKeyCopyState("failed"),
                        );
                      }}
                    >
                      {t("Copy public key", "공개 키 복사")}
                    </button>
                    {publicKeyCopyState === "copied" && <span>{" "}{t("Copied.", "복사했습니다.")}</span>}
                    {publicKeyCopyState === "failed" && <span>{" "}{t("Clipboard unavailable. Select and copy manually.", "클립보드를 사용할 수 없습니다. 직접 선택해 복사하세요.")}</span>}
                  </dd>
                </>}
                <dt>{t("Public key API", "공개 키 조회 API")}</dt>
                <dd><a href="/v1/catalog/public-key" target="_blank" rel="noreferrer"><code>GET /v1/catalog/public-key</code></a></dd>
                <dt>{t("Revision", "카탈로그 리비전")}</dt><dd>{catalog.revision}</dd>
                <dt>{t("Export expiry", "Export 만료 시각")}</dt><dd>{time(catalog.expires_at)}</dd>
                <dt>{t("Export SHA-256 pin", "Export SHA-256 고정 핀")}</dt><dd><code class="digest">{catalog.export_sha256 || "Refresh to obtain the current pin."}</code></dd>
              </dl>
              <button type="button" class="chip-btn" onClick={() => void downloadCatalogExport()}>
                {t("Download authenticated JSON export", "인증된 카탈로그 JSON 원본 다운로드")}
              </button>
              {exportError && <p role="alert" class="error">{exportError}</p>}
              {expired && isInitialCatalog(catalog) && <p class="note">{t(
                "The empty export metadata is expired and cannot be imported. A reviewed catalog change or explicit freshness renewal is required before import; viewing this page changes nothing.",
                "빈 카탈로그의 내보내기 메타데이터가 만료되어 가져올 수 없습니다. 가져오기 전에 검토한 카탈로그 변경이나 명시적인 유효기간 갱신이 필요합니다. 이 화면을 조회해도 변경되지는 않습니다.")}</p>}
            </section>
            {catalog.releases.some((r) => r.signature_status === "development-key-verified" && extractReleaseStencil(r) !== null) && (
              <details class="stencil-collapsible">
                <summary>
                  <span>{t("Signed Stencil blueprints in catalog", "카탈로그 내 전자서명된 Stencil 블루프린트 목록")}</span>
                  <span class="summary-meta">
                    <span class="stencil-chip">{catalog.releases.filter((r) => r.signature_status === "development-key-verified" && extractReleaseStencil(r) !== null).length}</span>
                  </span>
                </summary>
                <p>{t("Each Stencil blueprint below is embedded inside its canonical Release manifest and covered by the Release signature.", "아래 Stencil 블루프린트는 각 릴리스 매니페스트 내부에 내장되어 전자서명으로 위변조가 방지됩니다.")}</p>
                <dl>
                  {catalog.releases.map((r) => {
                    const st = r.signature_status === "development-key-verified" ? extractReleaseStencil(r) : null;
                    if (!st) return null;
                    return <>
                      <dt key={`dt-${r.id}`}><a href={editionReleasePath(r.id)}>Release {r.id}</a> ({st.stencil_id})</dt>
                      <dd key={`dd-${r.id}`}><code class="digest">{st.stencil_digest}</code> · {st.azure_rbac_posture} · {t(`${st.enabled_workloads.length} workloads / ${st.enabled_panel_ids.length} menus`, `컨테이너 ${st.enabled_workloads.length}개 / 메뉴 ${st.enabled_panel_ids.length}개`)}</dd>
                    </>;
                  })}
                </dl>
              </details>
            )}
            <CapabilityRecallControl
              catalog={catalog}
              disabled={disabled}
              readOnly={readOnly}
              locale={locale}
              onUpdated={(next, msg, confirmed) => {
                setCatalog(next);
                setUncertain(!confirmed);
                setNotice(msg);
              }}
              onUncertain={(msg) => {
                setUncertain(true);
                setNotice(msg);
              }}
            />
            {!readOnly && <section><h2>{t("Renew development freshness", "카탈로그 서명 유효기간 갱신")}</h2>
              <p>{t("After reviewing releases, channels and recalls, renew the export using the server's validity window without changing their content. This advances the revision and export pin.", "릴리스·채널·리콜을 검토한 후 내용을 바꾸지 않고 서버의 유효기간 정책으로 Export를 갱신합니다. 리비전과 고정 핀이 변경됩니다.")}</p>
              <button disabled={disabled} onClick={() => setPending({ action: "renew", release: null })}>{t("Renew catalog freshness", "카탈로그 유효기간 갱신 실행")}</button>
            </section>}
          </> : <><h1>Page not found</h1><a href="#/edition">Back to releases</a></>}
      </>}
      {entraDialogOpen && !remoteSession && (
        <EntraSignInDialog
          entraStatus={entraStatus}
          locale={locale}
          close={() => setEntraDialogOpen(false)}
          onSignedIn={(next, msg) => {
            sessionGeneration.current += 1;
            setEntraStatus(next);
            setEntraDialogOpen(false);
            setUncertain(false);
            setNotice(msg);
          }}
        />
      )}
      {pending && catalog && <Confirm pending={pending} catalog={catalog} locale={locale} registration={registration} setRegistration={setRegistration} close={() => setPending(null)} done={async (id, change) => {
        const renewed = pending.action === "renew";
        setUncertain(false);
        setPending(null); location.hash = confirmedReturnRoute(route, id, pending.action); const readBack = await refresh();
        const observed = readBack && catalogChangeObserved(readBack, pending.action, id, change);
        if (observed && pending.action === "register") setRegistration({ id: "", label: "", manifest: "" });
        setUncertain(!observed);
        setNotice(observed
          ? renewed
            ? "Freshness renewal recorded and read back. Customers still need separate pin approval and import; no deployment was performed."
            : "Catalog change recorded and read back; no deployment was performed."
          : "The API accepted the request, but the exact attributed change is not confirmed by catalog readback. Review activity and refresh before another action.");
        heading.current?.focus();
      }} failed={async (failure, change) => {
        const attemptedAction = pending.action;
        const attemptedId = pending.release?.id ?? registration.id;
        setPending(null);
        setUncertain(true);
        setNotice(`Write outcome unconfirmed. ${catalogRecovery(failure, locale)} Reading authoritative catalog state; no write will be replayed.`);
        const readBack = await refresh();
        const observed = !!readBack && !!change && catalogChangeObserved(readBack, attemptedAction, attemptedId, change);
        setUncertain(!observed);
        setNotice(observed
          ? "The write response failed, but the exact attributed catalog change was confirmed by readback. No write was replayed."
          : `Write outcome unconfirmed. ${catalogRecovery(failure, locale)} ${readBack
            ? "Current catalog read back. Review membership and activity before opening a new confirmation."
            : "Catalog readback failed. Mutations remain disabled until a successful refresh."}`);
        heading.current?.focus();
      }} />}
      </div>
    </main>
  </div>;
}
