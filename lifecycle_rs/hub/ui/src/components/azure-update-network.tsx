// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import type { AzureDirectUpdateJob, AzureUpdatePull } from "../api";
import { tr, type HubLocale } from "../locale";
import { Badge } from "./badge";

const RESULT: Readonly<Record<string, readonly ["ok" | "warn" | "fail" | "mute", string, string]>> = {
  ok: ["ok", "Works", "확인됨"],
  unstable: ["warn", "Unstable", "가끔 끊김"],
  blocked: ["warn", "Address blocked", "막힌 주소 있음"],
  failed: ["fail", "Failed", "실패"],
  not_checked: ["mute", "Not tried", "확인 못 함"],
};

function whyNot(pull: AzureUpdatePull, locale: HubLocale): string {
  if (pull.reason === "runtime") {
    return tr(locale, "A dry run cannot try this on AKS yet. The update can still fail when the network blocks an address.", "AKS에서는 드라이런이 아직 시험하지 못합니다. 네트워크가 주소를 막으면 업데이트가 실패할 수 있습니다.");
  }
  if (pull.reason === "no_image") {
    return tr(locale, "The apps get their images in a way that a dry run cannot repeat.", "앱이 이미지를 받는 방식을 드라이런이 따라 할 수 없어 시험하지 못했습니다.");
  }
  return tr(locale, "This Hub may not start a test job in Azure, so nobody tried it.", "이 Hub는 Azure에 시험 작업을 만들 수 없게 시작되어 시험하지 못했습니다.");
}

/** Whether the apps can get the new images: tried from their own network, or plainly not known. */
export function UpdateNetwork({ job, locale }: { job: AzureDirectUpdateJob; locale: HubLocale }) {
  const pull = job.pull;
  if (!pull) return null;
  const [variant, en, ko] = RESULT[pull.result] ?? RESULT.not_checked!;
  const tried = pull.result !== "not_checked";
  const blocked = pull.result !== "failed" && (pull.hosts ?? []).some((row) => row.ok === 0);
  const image = pull.result === "failed"
    ? tr(locale, "Azure could not get an image", "이미지를 받지 못했습니다")
    : (pull.attempts ?? 1) > 1
      ? tr(locale, `Worked at attempt ${pull.attempts}`, `${pull.attempts}번째에 받았습니다`)
      : tr(locale, "Worked", "정상");
  return (
    <section class="lu-card lu-network" aria-label={tr(locale, "Network of the apps", "앱 네트워크")}>
      <div class="lu-card-head">
        <h3>{tr(locale, "Network of the apps", "앱 네트워크")}</h3>
        <Badge variant={variant}>{tr(locale, en, ko)}</Badge>
      </div>
      {tried ? (
        <dl class="lu-result-facts">
          <div>
            <dt>{tr(locale, "Get an image", "이미지 받기")}</dt>
            <dd>{image}</dd>
          </div>
          {(pull.hosts ?? []).map((row) => (
            <div key={row.host}>
              <dt class="mono">{row.host}</dt>
              <dd>{row.ok === 0 ? tr(locale, "Blocked", "막힘") : tr(locale, `${row.ok} of ${row.tries} tries`, `${row.tries}번 중 ${row.ok}번 연결`)}</dd>
            </div>
          ))}
          {pull.reason === "hosts_unread" && (
            <div>
              <dt>{tr(locale, "Repeated connections", "반복 연결")}</dt>
              <dd>{tr(locale, "Not known, because Azure did not show the output yet", "확인 못 함. Azure가 결과를 아직 보여 주지 않았습니다")}</dd>
            </div>
          )}
          {pull.firewall && (
            <div>
              <dt>{tr(locale, "Firewall", "방화벽")}</dt>
              <dd class="mono">{pull.firewall}</dd>
            </div>
          )}
        </dl>
      ) : <p>{whyNot(pull, locale)}</p>}
      {pull.result === "unstable" && (
        <p class="note">
          {tr(
            locale,
            "The update repeats a lost connection, but it can still fail. Ask the network team why the firewall drops connections.",
            "업데이트는 끊긴 연결을 다시 시도하지만 실패할 수도 있습니다. 방화벽이 연결을 끊는 이유를 네트워크 담당자에게 확인하세요.",
          )}
        </p>
      )}
      {blocked && (
        <p class="note">
          {tr(
            locale,
            "The images arrive, so the update can run. The apps never reach a blocked address, though, and what needs it does not work. Ask the network team to allow TCP 443 to it.",
            "이미지는 받을 수 있어 업데이트할 수 있습니다. 다만 막힌 주소가 필요한 기능은 동작하지 않으니, 네트워크 담당자에게 TCP 443 허용을 요청하세요.",
          )}
        </p>
      )}
      {tried && job.dry_run && (
        <p class="soft">
          {tr(
            locale,
            "Tried with a small temporary job in the network of FDAI, with the rights of the apps. The job was deleted.",
            "FDAI와 같은 네트워크에 앱과 같은 권한으로 작은 시험 작업을 만들어 확인했고, 그 작업은 지웠습니다.",
          )}
        </p>
      )}
    </section>
  );
}
