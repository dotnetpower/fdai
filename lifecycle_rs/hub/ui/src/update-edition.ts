// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

// The edition of an installation in the words of a person. An edition decides which menus the Console shows.
import type { AzureDirectUpdateJob, AzureUpdateEdition } from "./api";
import { tr, type HubLocale } from "./locale";

export const EDITIONS: readonly { id: string; name: string; en: string; ko: string }[] = [
  { id: "lite-observe-alert", name: "Lite", en: "Watch and alert", ko: "관찰과 알림" },
  { id: "standard-sre", name: "Standard", en: "Adds operations menus", ko: "운영 메뉴 추가" },
  { id: "full-enterprise", name: "Enterprise", en: "Every menu", ko: "전체 메뉴" },
];

/** Full name of an edition. An earlier Hub stored short names such as "lite". */
export function editionId(raw: string | null | undefined): string {
  const name = (raw ?? "").trim().toLowerCase();
  return EDITIONS.find((edition) => edition.id === name || edition.name.toLowerCase() === name)?.id ?? name;
}

/** "Lite", or nothing for an edition that is not known. */
export function editionName(id: string | null | undefined, locale: HubLocale): string {
  if (id === "custom") return tr(locale, "Own selection of menus", "직접 고른 메뉴");
  return EDITIONS.find((edition) => edition.id === editionId(id))?.name ?? "";
}

/** The change that a run plans or made, "Lite → Standard", or nothing when the edition stays. */
export function editionChange(edition: AzureUpdateEdition | null | undefined, locale: HubLocale): string {
  if (!edition || edition.current === edition.target) return "";
  return `${editionName(edition.current, locale)} → ${editionName(edition.target, locale)}`;
}

/** What the page shows about the edition of a run. */
export function editionFact(job: Pick<AzureDirectUpdateJob, "edition">, locale: HubLocale): string {
  const { edition } = job;
  if (!edition) return "";
  if (edition.result === "failed") {
    return tr(locale, `${editionName(edition.current, locale)} (the change failed)`, `${editionName(edition.current, locale)} (바꾸지 못함)`);
  }
  return editionChange(edition, locale) || editionName(edition.current, locale);
}

/** What a person has to know before choosing another edition. */
export function editionNote(current: string | null | undefined, target: string, locale: HubLocale): string {
  if (!target || target === editionId(current)) return "";
  const menus = current === "custom" ? tr(locale, "Replaces your own selection of menus. ", "직접 고른 메뉴 구성을 대신합니다. ") : "";
  if (target === "lite-observe-alert") {
    return menus + tr(locale, "Menus outside Lite are hidden. No data is deleted.", "Lite에 없는 메뉴를 숨깁니다. 데이터는 지우지 않습니다.");
  }
  return menus + tr(
    locale,
    "Shows more menus. No data is deleted. Without an activation for this edition, FDAI only watches and says so on every page.",
    "보이는 메뉴가 늘어납니다. 데이터는 지우지 않습니다. 이 에디션을 활성화하지 않으면 FDAI는 관찰만 하고, 모든 화면에 그 안내가 나옵니다.",
  );
}
