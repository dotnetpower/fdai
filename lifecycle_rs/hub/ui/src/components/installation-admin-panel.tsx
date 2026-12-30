// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { useRef, useState } from "preact/hooks";
import { hubApi } from "../api";
import { describeApproverActionError, hubReasonMessage } from "../hub-errors";
import {
  buildDecommissionRequest,
  buildRotateKeyRequest,
  decommissionConfirmationPhrase,
  decommissionReasonValid,
  isDecommissioned,
  KEY_ROTATION_SIGNING_DOMAIN,
  rotateKeyConfirmationPhrase,
  rotateKeyProblems,
} from "../installation-admin";
import { tr, useHubLocale } from "../locale";

type Props = { installationId: string; enrollment: string; onChanged: (message: string) => void };

/** Approver actions: Lifecycle Agent key rotation and installation decommission (both audited). */
export function InstallationAdminPanel({ installationId, enrollment, onChanged }: Props) {
  const [locale] = useHubLocale();
  const decommissioned = isDecommissioned(enrollment);
  return <section aria-label={tr(locale, "Installation administration", "설치 환경 관리")}>
    <h2 class="panel-title">{tr(locale, "Installation administration", "설치 환경 관리")}</h2>
    <p class="note">{tr(
      locale,
      "Approver-only actions. Each one is recorded in the audit log with your operator identity.",
      "Approver 전용 작업입니다. 각 작업은 운영자 신원과 함께 감사 로그에 기록됩니다.",
    )}</p>
    {decommissioned
      ? <p class="banner" role="status">{tr(
          locale,
          "This installation is decommissioned. Key rotation and new Plans are disabled; its history is retained for audit.",
          "이 설치 환경은 해제(폐기)되었습니다. 키 교체와 새 계획이 비활성화되며, 기록은 감사를 위해 보존됩니다.",
        )}</p>
      : <>
          <RotateKeyForm installationId={installationId} onChanged={onChanged} />
          <DecommissionForm installationId={installationId} onChanged={onChanged} />
        </>}
  </section>;
}

function RotateKeyForm({ installationId, onChanged }: Omit<Props, "enrollment">) {
  const [locale] = useHubLocale();
  const [newPublicKeyB64, setNewPublicKey] = useState("");
  const [newKeySignature, setNewSignature] = useState("");
  const [oldKeySignature, setOldSignature] = useState("");
  const [breakGlass, setBreakGlass] = useState(false);
  const [reason, setReason] = useState("");
  const [confirmation, setConfirmation] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const inFlight = useRef(false);
  const form = { newPublicKeyB64, newKeySignature, oldKeySignature, breakGlass, reason };
  const problems = rotateKeyProblems(form);
  const phrase = rotateKeyConfirmationPhrase(installationId, breakGlass);
  const ready = problems.length === 0 && confirmation.trim() === phrase;

  async function submit() {
    if (inFlight.current || busy || !ready) return;
    inFlight.current = true;
    setBusy(true);
    setError("");
    try {
      const res = await hubApi.rotateInstallationKey(installationId, buildRotateKeyRequest(installationId, form));
      setConfirmation("");
      setNewSignature("");
      setOldSignature("");
      onChanged(tr(
        locale,
        `Installation key rotated (${res.previous_installation_key_id} → ${res.installation_key_id}, ${res.authorization}).`,
        `설치 키를 교체했습니다 (${res.previous_installation_key_id} → ${res.installation_key_id}, ${res.authorization}).`,
      ));
    } catch (failure: unknown) {
      setError(tr(
        locale,
        `Key rotation was not applied: ${describeApproverActionError(failure, locale)}`,
        `키 교체가 적용되지 않았습니다: ${describeApproverActionError(failure, locale)}`,
      ));
    } finally {
      inFlight.current = false;
      setBusy(false);
    }
  }

  return <form class="execution-settings" onSubmit={event => {
    event.preventDefault();
    void submit();
  }}>
    {error && <p class="banner fail" role="alert">{error}</p>}
    <fieldset class="execution-fields" disabled={busy}>
      <legend>{tr(locale, "Rotate Lifecycle Agent key", "라이프사이클 에이전트 키 교체")}</legend>
      <p class="note">{tr(
        locale,
        `Both the new key and (unless break-glass) the current key sign the canonical rotation message prefixed with "${KEY_ROTATION_SIGNING_DOMAIN}". Paste the raw Ed25519 values as base64.`,
        `새 키와 (브레이크글래스가 아니면) 현재 키가 "${KEY_ROTATION_SIGNING_DOMAIN}" 접두사가 붙은 정규 교체 메시지에 서명합니다. Ed25519 원시 값을 base64로 붙여 넣으세요.`,
      )}</p>
      <label class="execution-field">{tr(locale, "New public key (base64, 32 bytes)", "새 공개 키 (base64, 32바이트)")}
        <input class="input mono" required autoComplete="off" spellcheck={false} maxLength={64}
          value={newPublicKeyB64} onInput={event => {
            setNewPublicKey(event.currentTarget.value);
            setConfirmation("");
          }} />
      </label>
      <label class="execution-field">{tr(locale, "New-key signature (base64)", "새 키 서명 (base64)")}
        <input class="input mono" required autoComplete="off" spellcheck={false} maxLength={128}
          value={newKeySignature} onInput={event => setNewSignature(event.currentTarget.value)} />
      </label>
      <label class="execution-field">
        <input type="checkbox" checked={breakGlass} onChange={event => {
          setBreakGlass(event.currentTarget.checked);
          setConfirmation("");
        }} />{" "}
        {tr(
          locale,
          "Break-glass: the current key is lost (no old-key signature; reason of 10+ characters)",
          "브레이크글래스: 현재 키 분실 (이전 키 서명 없음, 사유 10자 이상)",
        )}
      </label>
      {!breakGlass && <label class="execution-field">{tr(locale, "Current-key signature (base64)", "현재 키 서명 (base64)")}
        <input class="input mono" required autoComplete="off" spellcheck={false} maxLength={128}
          value={oldKeySignature} onInput={event => setOldSignature(event.currentTarget.value)} />
      </label>}
      <label class="execution-field">{tr(locale, "Reason", "사유")}
        <input class="input" required minLength={breakGlass ? 10 : 3} maxLength={512}
          value={reason} onInput={event => setReason(event.currentTarget.value)} />
      </label>
      {problems.length > 0 && (newPublicKeyB64 || newKeySignature || oldKeySignature || reason) && (
        <ul class="note" aria-live="polite">
          {problems.map(code => <li key={code}>{hubReasonMessage(code, locale) ?? code}</li>)}
        </ul>
      )}
      <label class="execution-field">
        {tr(locale, "Type to confirm:", "확인을 위해 입력하세요:")} <code class="mono">{phrase}</code>
        <input class="input mono" required autoComplete="off" spellcheck={false}
          aria-label={tr(locale, "Key rotation confirmation phrase", "키 교체 확인 문구")}
          value={confirmation} onInput={event => setConfirmation(event.currentTarget.value)} />
      </label>
      <button class="btn danger" type="submit" disabled={!ready}>
        {busy
          ? tr(locale, "Rotating key...", "키 교체 중...")
          : tr(locale, "Rotate installation key", "설치 키 교체")}
      </button>
    </fieldset>
  </form>;
}

function DecommissionForm({ installationId, onChanged }: Omit<Props, "enrollment">) {
  const [locale] = useHubLocale();
  const [reason, setReason] = useState("");
  const [confirmation, setConfirmation] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const inFlight = useRef(false);
  const phrase = decommissionConfirmationPhrase(installationId);
  const ready = decommissionReasonValid(reason) && confirmation.trim() === phrase;

  async function submit() {
    if (inFlight.current || busy || !ready) return;
    inFlight.current = true;
    setBusy(true);
    setError("");
    try {
      const res = await hubApi.decommissionInstallation(installationId, buildDecommissionRequest(installationId, reason));
      setConfirmation("");
      onChanged(tr(
        locale,
        `Installation decommissioned; ${res.superseded_plans} open Plan(s) superseded.`,
        `설치 환경을 해제했습니다. 열린 계획 ${res.superseded_plans}건이 대체(무효화)되었습니다.`,
      ));
    } catch (failure: unknown) {
      setError(tr(
        locale,
        `Decommission was not applied: ${describeApproverActionError(failure, locale)}`,
        `해제가 적용되지 않았습니다: ${describeApproverActionError(failure, locale)}`,
      ));
    } finally {
      inFlight.current = false;
      setBusy(false);
    }
  }

  return <form class="execution-settings" onSubmit={event => {
    event.preventDefault();
    void submit();
  }}>
    {error && <p class="banner fail" role="alert">{error}</p>}
    <fieldset class="execution-fields" disabled={busy}>
      <legend>{tr(locale, "Decommission installation", "설치 환경 해제(폐기)")}</legend>
      <p class="note">{tr(
        locale,
        "Permanently retires this installation: open Plans are superseded, approved targets and staged entitlements are cleared, and the Agent can no longer report or receive Plans. Azure resources are not deleted.",
        "이 설치 환경을 영구적으로 해제합니다. 열린 계획은 대체(무효화)되고 승인된 대상과 준비된 라이선스가 삭제되며, 에이전트는 더 이상 보고하거나 계획을 받을 수 없습니다. Azure 리소스는 삭제되지 않습니다.",
      )}</p>
      <label class="execution-field">{tr(locale, "Reason", "사유")}
        <input class="input" required minLength={3} maxLength={512}
          value={reason} onInput={event => setReason(event.currentTarget.value)} />
      </label>
      <label class="execution-field">
        {tr(locale, "Type to confirm:", "확인을 위해 입력하세요:")} <code class="mono">{phrase}</code>
        <input class="input mono" required autoComplete="off" spellcheck={false}
          aria-label={tr(locale, "Decommission confirmation phrase", "해제 확인 문구")}
          value={confirmation} onInput={event => setConfirmation(event.currentTarget.value)} />
      </label>
      <button class="btn danger" type="submit" disabled={!ready}>
        {busy
          ? tr(locale, "Decommissioning...", "해제 중...")
          : tr(locale, "Decommission installation", "설치 환경 해제")}
      </button>
    </fieldset>
  </form>;
}
