// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

// The rarer ways to work with FDAI, below the main action of the first page: one short card each.
import type { ComponentChildren } from "preact";
import { tr, type HubLocale } from "../locale";
import { bundleImportPath, deployPath } from "../router";
import { Link } from "./link";

function PathCard({ title, copy, children }: { title: string; copy: string; children: ComponentChildren }) {
  return (
    <li class="lc-path-card">
      <h3>{title}</h3>
      <p>{copy}</p>
      <div class="lc-path-links">{children}</div>
    </li>
  );
}

export function StartPaths({
  locale,
  wizardAvailable,
  discovering,
  onDiscover,
}: {
  locale: HubLocale;
  wizardAvailable: boolean;
  discovering: boolean;
  /** Absent when the page already shows the search, or when this Hub cannot search Azure. */
  onDiscover?: (() => void) | undefined;
}) {
  return (
    <nav class="lc-paths" aria-label={tr(locale, "Other ways", "다른 방법")}>
      <h2>{tr(locale, "Other ways", "다른 방법")}</h2>
      <ul>
        <PathCard
          title={tr(locale, "Update an installed FDAI", "이미 설치된 FDAI 업데이트")}
          copy={tr(
            locale,
            "Choose it from the list found in Azure, check what changes, then apply. No agent is needed.",
            "Azure에서 찾은 목록에서 고르고, 바뀌는 내용을 확인한 뒤 적용합니다. 에이전트가 없어도 됩니다.",
          )}
        >
          <Link href={deployPath({ mode: "upgrade" })}>
            {tr(locale, "Choose an FDAI to update", "업데이트할 FDAI 고르기")}
          </Link>
          {onDiscover && (
            <button type="button" class="lc-text-btn" disabled={discovering} onClick={onDiscover}>
              {discovering
                ? tr(locale, "Searching Azure...", "Azure에서 찾는 중...")
                : tr(locale, "Find an FDAI that is not listed", "목록에 없는 FDAI 찾기")}
            </button>
          )}
        </PathCard>
        {wizardAvailable && (
          <PathCard
            title={tr(locale, "Install from the command line", "명령줄로 설치")}
            copy={tr(
              locale,
              "Compare the ACA and AKS options, then copy the command to run it yourself.",
              "ACA와 AKS 옵션을 비교하고, 명령을 복사해 직접 실행합니다.",
            )}
          >
            <Link href={deployPath({ mode: "bootstrap" })}>
              {tr(locale, "See options and commands", "옵션과 명령 보기")}
            </Link>
          </PathCard>
        )}
        <PathCard
          title={tr(locale, "Install without internet access", "인터넷이 막힌 환경")}
          copy={tr(
            locale,
            "Bring in a signed offline bundle. The Hub checks its signature before it is used.",
            "서명된 오프라인 번들을 가져옵니다. 사용하기 전에 Hub가 서명을 확인합니다.",
          )}
        >
          <Link href={bundleImportPath()}>{tr(locale, "Import a bundle", "번들 가져오기")}</Link>
          <Link href={deployPath({ mode: "offline" })}>{tr(locale, "Offline guide", "오프라인 가이드")}</Link>
        </PathCard>
        <PathCard
          title={tr(locale, "Connect an installed FDAI", "이미 설치된 FDAI 연결")}
          copy={tr(
            locale,
            "Find it in Azure to see its version and open its Console here. An agent for central management is optional.",
            "Azure에서 찾아 여기서 버전을 보고 Console을 엽니다. 에이전트로 중앙 관리도 할 수 있습니다.",
          )}
        >
          <Link href={deployPath({ mode: "enroll" })}>{tr(locale, "Find and connect", "찾아서 연결")}</Link>
        </PathCard>
      </ul>
    </nav>
  );
}
