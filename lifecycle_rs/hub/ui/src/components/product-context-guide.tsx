// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

// First-time user orientation guide: explains where Lifecycle Hub sits in the
// 3-tier FDAI ecosystem (Release Hub -> Lifecycle Hub -> FDAI Console), how
// Entra ID vs. Azure CLI authentication boundaries differ, and the 4-stage
// truthful lifecycle flow (Bootstrap != Auto-Enrollment, Plan != Reported).
import { tr, type HubLocale } from "../locale";

export interface ProductContextGuideProps {
  locale: HubLocale;
  remoteMode: boolean;
  /** For a page with its own heading. Leaves out the sign-in roles, which the sign-in dialog explains. */
  compact?: boolean;
}

export function ProductContextGuide({ locale, remoteMode, compact = false }: ProductContextGuideProps) {
  return (
    <section
      class="lc-context-guide"
      aria-label={tr(locale, "How FDAI Lifecycle Hub works", "FDAI Lifecycle Hub 역할 안내")}
    >
      <div class="lc-context-head">
        <div>
          {!compact && <p class="lc-kicker">{tr(locale, "FDAI ARCHITECTURE · WHERE YOU ARE", "FDAI 구조 · 현재 위치")}</p>}
          <h2>
            {tr(
              locale,
              "Install FDAI safely and keep enrolled environments on signed release channels",
              "FDAI를 안전하게 설치하고, 등록된 환경을 서명된 릴리스 채널로 유지합니다",
            )}
          </h2>
        </div>
        <span class="lc-context-pill">
          {remoteMode
            ? tr(locale, "Remote Entra ID Hub", "원격 Entra ID 허브")
            : tr(locale, "Local Bootstrap · Entra ID optional", "로컬 모드 · Entra ID 선택")}
        </span>
      </div>

      <ol class="lc-tier-strip" aria-label={tr(locale, "Three FDAI surfaces", "FDAI 3계층 구조")}>
        <li class="lc-tier-card">
          <div class="lc-tier-head">
            <span class="lc-tier-num">01</span>
            <strong>{tr(locale, "Release Hub", "Release Hub")}</strong>
            <span class="lc-tier-tag">{tr(locale, "Vendor", "공급자")}</span>
          </div>
          <p>
            {tr(
              locale,
              "Publishes signed FDAI releases and promotes DEV → RC → RELEASE channels.",
              "서명된 FDAI 릴리스를 발행하고 DEV → RC → RELEASE 다음 채널로 전환·리콜을 관리합니다.",
            )}
          </p>
        </li>

        <li class="lc-tier-card is-current" aria-current="step">
          <div class="lc-tier-head">
            <span class="lc-tier-num">02</span>
            <strong>{tr(locale, "Lifecycle Hub", "Lifecycle Hub")}</strong>
            <span class="lc-tier-tag is-current">{tr(locale, "You are here", "현재 위치")}</span>
          </div>
          <p>
            {tr(
              locale,
              "Day 0: deploy FDAI into Azure via the Setup Wizard. Day 2: manage channels, maintenance windows, and signed upgrade Plans.",
              "Day 0: FDAI 설치 마법사로 Azure에 최초 배포. Day 2: 여러 환경의 채널 구독·유지보수 창·업그레이드 계획 관리.",
            )}
          </p>
        </li>

        <li class="lc-tier-card">
          <div class="lc-tier-head">
            <span class="lc-tier-num">03</span>
            <strong>{tr(locale, "FDAI Console", "FDAI Console")}</strong>
            <span class="lc-tier-tag">{tr(locale, "Daily Ops", "일상 운영 본체")}</span>
          </div>
          <p>
            {tr(
              locale,
              "Autonomous operations across 50+ Azure subscriptions: real-time monitoring, outage prevention, and security guardrails.",
              "배포 후 매일 여는 본체: 50+ Azure 구독 실시간 감시·장애 예방·보안 점검·승인 기반 안전 조치를 수행합니다.",
            )}
          </p>
        </li>
      </ol>

      <div class="lc-boundary-strip" aria-label={tr(locale, "Lifecycle safety boundaries", "안전 경계 4단계")}>
        <div class="lc-boundary-step">
          <span class="lc-boundary-index">1</span>
          <div>
            <strong>{tr(locale, "Azure Bootstrap", "Azure 최초 설치")}</strong>
            <span class="soft">
              {tr(
                locale,
                "Uses local az login only; does not auto-enroll.",
                "내 PC의 az login만 사용 · 자동 등록되지 않음",
              )}
            </span>
          </div>
        </div>
        <div class="lc-boundary-step">
          <span class="lc-boundary-index">2</span>
          <div>
            <strong>{tr(locale, "Explicit Enrollment", "명시적 등록 승인")}</strong>
            <span class="soft">
              {tr(
                locale,
                "Verify Agent Ed25519 key before accepting.",
                "Agent 공개키 대조 후 승인해야 관리 편입",
              )}
            </span>
          </div>
        </div>
        <div class="lc-boundary-step">
          <span class="lc-boundary-index">3</span>
          <div>
            <strong>{tr(locale, "Agent Report", "Agent 실제 상태 보고")}</strong>
            <span class="soft">
              {tr(
                locale,
                "Runtime version stays unreported until Agent checks in.",
                "Agent 보고 전에는 설치 버전을 추정하지 않음",
              )}
            </span>
          </div>
        </div>
        <div class="lc-boundary-step">
          <span class="lc-boundary-index">4</span>
          <div>
            <strong>{tr(locale, "Signed Upgrade Plan", "서명 업그레이드 계획")}</strong>
            <span class="soft">
              {tr(
                locale,
                "Plan issuance ≠ installed until verified report.",
                "Plan 발급 ≠ 설치 완료 · 검증 보고 시 반영",
              )}
            </span>
          </div>
        </div>
      </div>

      {!compact && (
        <div class="lc-auth-compare" aria-label={tr(locale, "Authentication roles", "인증 역할 구분")}>
          <div class="lc-auth-role">
            <strong>
              {tr(locale, "Hub Operator Identity (Entra ID)", "Hub 운영자 신원 (Microsoft Entra ID)")}
            </strong>
            <p>
              {remoteMode
                ? tr(
                    locale,
                    "Required in remote Hub mode so every approval and plan change is bound to a verified operator.",
                    "원격 공유 허브에서는 모든 승인과 변경의 책임 추적을 위해 필수입니다.",
                  )
                : tr(
                    locale,
                    "Optional in local mode — you can explore, accept catalogs, and deploy right away. Sign in anytime from the top bar to attribute audit records to your account.",
                    "로컬 모드에서는 필수 아님 — 로그인 없이도 탐색·카탈로그 승인·Azure 설치가 가능하며, 상단에서 연결하면 감사 이력에 내 계정이 기록됩니다.",
                  )}
            </p>
          </div>
          <div class="lc-auth-role">
            <strong>
              {tr(locale, "Azure Provisioning Identity (az login / VM UAMI)", "Azure 배포 신원 (az login · VM UAMI)")}
            </strong>
            <p>
              {tr(
                locale,
                "Needed only inside the FDAI Setup Wizard to provision Azure resources. Use User Entra ID on workstations or VM UAMI on restricted Azure VMs — credentials stay local.",
                "FDAI 설치 마법사에서 실제 Azure 리소스를 생성할 때만 필요합니다. PC에서는 사용자 Entra ID(az login), 대화형 로그인이 차단된 Azure VM에서는 VM UAMI를 선택할 수 있으며 자격증명은 로컬에만 머뭅니다.",
              )}
            </p>
          </div>
        </div>
      )}
    </section>
  );
}
