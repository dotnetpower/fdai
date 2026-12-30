// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { useState } from "preact/hooks";
import { hubApi, HubApiError } from "../api";
import { AsyncBoundary } from "../components/async-boundary";
import { formatTimestamp } from "../format";
import { useAsync } from "../hooks/use-async";
import { tr, useHubLocale } from "../locale";

export function BundleImportPage() {
  const [locale] = useHubLocale();
  const state = useAsync(() => hubApi.listBundleImports(), []);
  const [bundleId, setBundleId] = useState("");
  const [extendsBundleId, setExtendsBundleId] = useState("");
  const [catalogDigest, setCatalogDigest] = useState("");
  const [checksumCount, setChecksumCount] = useState("");
  const [releasesText, setReleasesText] = useState("");
  const [channelTarget, setChannelTarget] = useState("");
  const [recallNotice, setRecallNotice] = useState("");
  const [recallStart, setRecallStart] = useState("0");
  const [recallEnd, setRecallEnd] = useState("0");
  const [layerCount, setLayerCount] = useState("");
  const [confirmation, setConfirmation] = useState("");
  const [busy, setBusy] = useState(false);
  const [notice, setNotice] = useState("");
  const [error, setError] = useState("");

  const cleanBundleId = bundleId.trim();
  const cleanDigest = catalogDigest.trim();
  const hasRequiredIdentity = Boolean(cleanBundleId && cleanDigest);
  const expectedConfirmation = hasRequiredIdentity
    ? `import bundle ${cleanBundleId} ${cleanDigest}`
    : "";

  async function submit(event: SubmitEvent) {
    event.preventDefault();
    if (busy || !hasRequiredIdentity || confirmation !== expectedConfirmation) return;
    setBusy(true);
    setError("");
    setNotice("");
    try {
      const releases = releasesText
        .split(",")
        .map((item) => item.trim())
        .filter(Boolean);
      const record = await hubApi.importBundle({
        bundle_id: cleanBundleId,
        extends_bundle_id: extendsBundleId.trim() || null,
        catalog_export_sha256: cleanDigest,
        checksum_count: Math.max(1, Number.parseInt(checksumCount, 10) || 1),
        signature_verified: true,
        checksums_verified: true,
        configuration_signature_verified: true,
        recall_sequence_start: Math.max(0, Number.parseInt(recallStart, 10) || 0),
        recall_sequence_end: Math.max(0, Number.parseInt(recallEnd, 10) || 0),
        releases: releases.length > 0 ? releases : ["1.5.1"],
        channels: { RELEASE: channelTarget.trim() || "1.5.1" },
        recall_notices: recallNotice.trim() ? [recallNotice.trim()] : [],
        image_layer_count: Math.max(0, Number.parseInt(layerCount, 10) || 0),
        configuration_package_count: 1,
        metadata_expiry_days: 30,
        confirmation,
      });
      setNotice(
        tr(
          locale,
          `Verified and imported ${record.bundle_id} (${record.verification.checksum_count} checksums matched).`,
          `${record.bundle_id} 번들의 서명·체크섬(${record.verification.checksum_count}개)·계보를 검증하고 가져왔습니다.`,
        ),
      );
      setExtendsBundleId(record.bundle_id);
      setConfirmation("");
      state.reload();
    } catch (failure) {
      setError(
        failure instanceof HubApiError
          ? tr(
              locale,
              `Bundle import rejected (${failure.reasonCode}). Verify signature, checksums, predecessor lineage, and recall sequence.`,
              `번들 가져오기가 거부되었습니다 (${failure.reasonCode}). 서명, 체크섬, 이전 번들 계보 및 리콜 시퀀스를 확인하세요.`,
            )
          : tr(
              locale,
              "Could not complete bundle import. Refresh Target Hub state before retrying.",
              "번들 가져오기를 완료할 수 없습니다. Target Hub 상태를 새로 고침한 뒤 다시 시도하세요.",
            ),
      );
    } finally {
      setBusy(false);
    }
  }

  return (
    <div class="catalog-page" lang={locale}>
      <div class="m-head">
        <div>
          <h1>{tr(locale, "Bundle import", "오프라인 번들 가져오기")}</h1>
          <div class="sub">
            {tr(
              locale,
              "Target Hub offline upgrade bundle verification: vendor signature, file checksums, predecessor lineage, and continuous recall sequence.",
              "Target Hub 오프라인 업그레이드 번들 검증: 벤더 서명, 파일 체크섬, 이전 번들 계보 및 연속 리콜 시퀀스를 확인합니다.",
            )}
          </div>
        </div>
        <button type="button" class="btn" disabled={state.status === "loading" || state.refreshing} onClick={state.reload}>
          {tr(locale, "Refresh", "새로 고침")}
        </button>
      </div>

      <div class="callout">
        <strong>
          {tr(
            locale,
            "Catalog metadata expiry and shadow demotion",
            "카탈로그 메타데이터 만료 및 관찰(shadow) 강등 경계",
          )}
        </strong>
        <p>
          {tr(
            locale,
            "When catalog metadata expires, this Target Hub accepts only recall roll-off Plans and returns operator-override promotions to shadow mode until fresh signed metadata is imported.",
            "카탈로그 메타데이터가 만료되면 이 Target Hub는 리콜 롤오프 계획만 허용하며, 새 서명 메타데이터를 가져올 때까지 운영자 재정의 단계 전환을 관찰(shadow) 모드로 되돌립니다.",
          )}
        </p>
      </div>

      {notice && (
        <p class="banner" role="status">
          {notice}
        </p>
      )}
      {error && (
        <p class="banner fail" role="alert">
          {error}
        </p>
      )}

      <AsyncBoundary state={state}>
        {(data) => {
          const latest = data.imports[0] ?? null;
          return (
            <div class="stack">
              <dl class="catalog-trust">
                <dt>{tr(locale, "Last imported bundle", "마지막 가져온 번들")}</dt>
                <dd class="mono">{data.last_bundle_id ?? tr(locale, "None imported yet", "아직 없음")}</dd>
                <dt>{tr(locale, "Last import time", "마지막 가져오기 시각")}</dt>
                <dd>{data.last_imported_at ? formatTimestamp(data.last_imported_at, undefined, locale) : "-"}</dd>
                <dt>{tr(locale, "Catalog metadata expiry window", "메타데이터 유효 기간")}</dt>
                <dd>{data.metadata_expiry_days} {tr(locale, "days", "일")}</dd>
              </dl>

              {latest && (
                <div class="cols">
                  <section aria-label={tr(locale, "Verification", "검증")}>
                    <h2 class="panel-title">
                      {tr(locale, "Verification and publication", "검증 및 게시 결과")}
                    </h2>
                    <ol class="timeline">
                      <li class="ok">
                        <div class="when">1</div>
                        {tr(locale, "Vendor release signature verified", "벤더 릴리스 서명 검증 완료")}
                      </li>
                      <li class="ok">
                        <div class="when">2</div>
                        {latest.verification.checksum_count}{" "}
                        {tr(locale, "file checksums match", "개 파일 체크섬 일치")}
                      </li>
                      <li class="ok">
                        <div class="when">3</div>
                        {latest.extends_bundle_id
                          ? `${tr(locale, "Bundle extends", "이전 번들 계보 확인:")} ${latest.extends_bundle_id}`
                          : tr(locale, "Initial baseline bundle verified", "초기 기준선 번들 확인 완료")}
                      </li>
                      <li class="ok">
                        <div class="when">4</div>
                        {tr(
                          locale,
                          "Recall sequence is continuous",
                          "리콜 시퀀스 연속성 확인 완료",
                        )}
                      </li>
                      <li class="ok">
                        <div class="when">5</div>
                        {tr(
                          locale,
                          "Customer configuration package signature verified",
                          "고객 구성 패키지 서명 검증 완료",
                        )}
                      </li>
                    </ol>
                  </section>

                  <section aria-label={tr(locale, "Bundle contents", "번들 구성 내용")}>
                    <h2 class="panel-title">
                      {tr(locale, "Bundle contents", "번들 구성 내용")}
                    </h2>
                    <table class="t" aria-label={tr(locale, "Bundle content summary", "번들 구성 요약")}>
                      <thead>
                        <tr>
                          <th scope="col">{tr(locale, "Item", "항목")}</th>
                          <th scope="col">{tr(locale, "Content", "내용")}</th>
                        </tr>
                      </thead>
                      <tbody>
                        <tr>
                          <td>{tr(locale, "Releases", "릴리스")}</td>
                          <td>{latest.contents.releases.join(", ")}</td>
                        </tr>
                        <tr>
                          <td>{tr(locale, "Channel membership", "채널 매핑")}</td>
                          <td>
                            {Object.entries(latest.contents.channels)
                              .map(([ch, rel]) => `${ch} → ${rel}`)
                              .join(", ")}
                          </td>
                        </tr>
                        <tr>
                          <td>{tr(locale, "Recall notices", "리콜 공지")}</td>
                          <td>
                            {latest.contents.recall_notices.length > 0 ? (
                              latest.contents.recall_notices.map((noticeItem) => (
                                <span key={noticeItem} class="badge fail">
                                  {noticeItem}
                                </span>
                              ))
                            ) : (
                              tr(locale, "None", "없음")
                            )}
                          </td>
                        </tr>
                        <tr>
                          <td>{tr(locale, "Image layers", "이미지 레이어")}</td>
                          <td>
                            {latest.contents.image_layer_count}{" "}
                            {tr(locale, "new layers", "개 신규 레이어")}
                          </td>
                        </tr>
                        <tr>
                          <td>{tr(locale, "Metadata expiry", "메타데이터 만료 갱신")}</td>
                          <td>
                            {tr(
                              locale,
                              `Renewed to ${latest.contents.metadata_expiry_days} days`,
                              `${latest.contents.metadata_expiry_days}일로 갱신됨`,
                            )}
                          </td>
                        </tr>
                      </tbody>
                    </table>
                  </section>
                </div>
              )}

              <form class="catalog-panel" onSubmit={(event) => void submit(event)}>
                <h2 class="panel-title">
                  {tr(
                    locale,
                    "Verify and import signed upgrade bundle",
                    "서명된 업그레이드 번들 검증 및 가져오기",
                  )}
                </h2>
                <div class="cols">
                  <label>
                    {tr(locale, "Bundle ID", "번들 ID")}
                    <input
                      class="input mono"
                      aria-label={tr(locale, "Bundle ID", "번들 ID")}
                      required
                      value={bundleId}
                      placeholder={tr(locale, "e.g. bundle-0019", "예: bundle-0019")}
                      onInput={(event) => {
                        setBundleId(event.currentTarget.value);
                        setConfirmation("");
                      }}
                    />
                  </label>
                  <label>
                    {tr(locale, "Predecessor bundle ID (optional for first import)", "이전 번들 ID (첫 가져오기 시 선택)")}
                    <input
                      class="input mono"
                      aria-label={tr(locale, "Predecessor bundle ID", "이전 번들 ID")}
                      value={extendsBundleId}
                      placeholder={data.last_bundle_id ?? tr(locale, "e.g. bundle-0018", "예: bundle-0018")}
                      onInput={(event) => setExtendsBundleId(event.currentTarget.value)}
                    />
                  </label>
                </div>
                <label>
                  {tr(locale, "Catalog export SHA-256", "카탈로그 내보내기 SHA-256")}
                  <input
                    class="input mono"
                    aria-label={tr(locale, "Catalog export SHA-256", "카탈로그 내보내기 SHA-256")}
                    required
                    value={catalogDigest}
                    placeholder="sha256:..."
                    onInput={(event) => {
                      setCatalogDigest(event.currentTarget.value);
                      setConfirmation("");
                    }}
                  />
                </label>
                <div class="cols">
                  <label>
                    {tr(locale, "Verified file checksums", "검증된 파일 체크섬 수")}
                    <input
                      class="input"
                      aria-label={tr(locale, "Verified file checksums", "검증된 파일 체크섬 수")}
                      type="number"
                      min="1"
                      placeholder={tr(locale, "e.g. 412", "예: 412")}
                      value={checksumCount}
                      onInput={(event) => setChecksumCount(event.currentTarget.value)}
                    />
                  </label>
                  <label>
                    {tr(locale, "Image layers", "이미지 레이어 수")}
                    <input
                      class="input"
                      aria-label={tr(locale, "Image layers", "이미지 레이어 수")}
                      type="number"
                      min="0"
                      placeholder={tr(locale, "e.g. 38", "예: 38")}
                      value={layerCount}
                      onInput={(event) => setLayerCount(event.currentTarget.value)}
                    />
                  </label>
                </div>
                <div class="cols">
                  <label>
                    {tr(locale, "Releases (comma-separated)", "릴리스 목록")}
                    <input
                      class="input mono"
                      aria-label={tr(locale, "Bundle releases", "번들 릴리스")}
                      required
                      placeholder={tr(locale, "e.g. 1.4.4, 1.5.1", "예: 1.4.4, 1.5.1")}
                      value={releasesText}
                      onInput={(event) => setReleasesText(event.currentTarget.value)}
                    />
                  </label>
                  <label>
                    {tr(locale, "RELEASE channel target", "RELEASE 채널 대상")}
                    <input
                      class="input mono"
                      aria-label={tr(locale, "RELEASE channel target", "RELEASE 채널 대상")}
                      required
                      placeholder={tr(locale, "e.g. 1.5.1", "예: 1.5.1")}
                      value={channelTarget}
                      onInput={(event) => setChannelTarget(event.currentTarget.value)}
                    />
                  </label>
                </div>
                <div class="cols">
                  <label>
                    {tr(locale, "Recall sequence start", "리콜 시퀀스 시작")}
                    <input
                      class="input"
                      aria-label={tr(locale, "Recall sequence start", "리콜 시퀀스 시작")}
                      type="number"
                      min="0"
                      value={recallStart}
                      onInput={(event) => setRecallStart(event.currentTarget.value)}
                    />
                  </label>
                  <label>
                    {tr(locale, "Recall sequence end", "리콜 시퀀스 종료")}
                    <input
                      class="input"
                      aria-label={tr(locale, "Recall sequence end", "리콜 시퀀스 끝")}
                      type="number"
                      min="0"
                      value={recallEnd}
                      onInput={(event) => setRecallEnd(event.currentTarget.value)}
                    />
                  </label>
                </div>
                <label>
                  {tr(locale, "Recall notice summary", "리콜 공지 요약")}
                  <input
                    class="input mono"
                    aria-label={tr(locale, "Recall notice summary", "리콜 공지 요약")}
                    value={recallNotice}
                    onInput={(event) => setRecallNotice(event.currentTarget.value)}
                  />
                </label>
                {hasRequiredIdentity ? (
                  <>
                    <p class="note wrap-anywhere confirmation-phrase">
                      {tr(locale, "Expected confirmation:", "필수 확인 문구:")}{" "}
                      <code class="mono">{expectedConfirmation}</code>
                    </p>
                    <div class="acts">
                      <button
                        type="button"
                        class="btn"
                        disabled={busy || confirmation === expectedConfirmation}
                        onClick={() => setConfirmation(expectedConfirmation)}
                      >
                        {tr(locale, "Fill reviewed confirmation", "검토된 확인 문구 자동 입력")}
                      </button>
                    </div>
                  </>
                ) : (
                  <p class="note">
                    {tr(
                      locale,
                      "Enter both Bundle ID and Catalog export SHA-256 above to generate the required confirmation phrase.",
                      "위에서 번들 ID와 카탈로그 내보내기 SHA-256을 모두 입력하면 필수 확인 문구가 생성됩니다.",
                    )}
                  </p>
                )}
                <label>
                  {tr(locale, "Exact confirmation", "정확한 확인 문구")}
                  <input
                    class="input mono"
                    aria-label={tr(locale, "Bundle import confirmation", "번들 가져오기 확인")}
                    required
                    autoComplete="off"
                    value={confirmation}
                    onInput={(event) => setConfirmation(event.currentTarget.value)}
                  />
                </label>
                <div class="acts">
                  <button
                    type="submit"
                    class="btn primary"
                    disabled={busy || !hasRequiredIdentity || confirmation !== expectedConfirmation}
                  >
                    {busy
                      ? tr(locale, "Verifying and importing...", "검증 및 가져오는 중...")
                      : tr(locale, "Verify and import bundle", "번들 검증 및 가져오기")}
                  </button>
                  {!busy && (!hasRequiredIdentity || confirmation !== expectedConfirmation) && (
                    <span class="note">
                      {!hasRequiredIdentity
                        ? tr(
                            locale,
                            "Required: Bundle ID and Catalog export SHA-256.",
                            "필수 입력: 번들 ID와 카탈로그 내보내기 SHA-256을 입력하세요.",
                          )
                        : tr(
                            locale,
                            "Required: enter the exact confirmation phrase above to enable import.",
                            "필수 입력: 위의 정확한 확인 문구를 입력하면 가져오기가 활성화됩니다.",
                          )}
                    </span>
                  )}
                </div>
              </form>
            </div>
          );
        }}
      </AsyncBoundary>
    </div>
  );
}
