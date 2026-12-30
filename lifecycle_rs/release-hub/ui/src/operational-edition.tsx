// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { useMemo, useState } from "preact/hooks";
import type { Catalog } from "./api";
import {
  BUILD_KINDS,
  buildReleaseMap,
  buildsSince,
  countChanges,
  groupByDay,
  liveBuild,
  matchesBuild,
  type Build,
  type BuildKind,
  type ReleaseChange,
} from "./release-map.model";
import { emptyChangeText, formatDay, formatTime, ReleaseKindFilter, ReleaseMap, stageTone } from "./release-map";
import "./operational-edition.css";

const DAYS_SHOWN = 6;

export function editionReleasePath(id: string): string {
  return `#/edition/releases/${encodeURIComponent(id)}`;
}

export function editionOverviewPath(id: string): string {
  return `#/edition/selected/${encodeURIComponent(id)}`;
}

/** Keeps the release in the address, so Back returns to the same place on the graph. */
function rememberSelection(event: MouseEvent, id: string) {
  if (event.button !== 0 || event.metaKey || event.ctrlKey || event.shiftKey || event.altKey) return;
  history.replaceState(history.state, "", editionOverviewPath(id));
}

function ChangeText({ change, locale }: { change: ReleaseChange; locale: "en" | "ko" }) {
  const name = { feature: ["New", "기능"], fix: ["Fix", "수정"], other: ["Other", "기타"] }[change.kind][locale === "ko" ? 1 : 0];
  return <><span class={`rh-map-change is-${change.kind}`}>{name}</span> {change.text}</>;
}

export function OperationalEdition({ catalog, locale, selectedReleaseId, readOnly = false }: {
  catalog: Catalog; locale: "en" | "ko"; selectedReleaseId?: string | null | undefined; readOnly?: boolean;
}) {
  const t = (en: string, ko: string) => locale === "ko" ? ko : en;
  const builds = useMemo(() => buildReleaseMap(catalog), [catalog]);
  const days = useMemo(() => groupByDay(builds), [builds]);
  const live = useMemo(() => liveBuild(builds), [builds]);
  const [selectedId, setSelectedId] = useState<string | null>(selectedReleaseId ?? null);
  const [query, setQuery] = useState("");
  const [hidden, setHidden] = useState<ReadonlySet<BuildKind>>(new Set());
  const [toggled, setToggled] = useState<ReadonlyMap<string, boolean>>(new Map());
  const [daysShown, setDaysShown] = useState(DAYS_SHOWN);

  const selected = builds.find((build) => build.release.id === selectedId) ?? builds[builds.length - 1];
  const visible = (build: Build) => !hidden.has(build.kind) && matchesBuild(build, query);
  const kinds = BUILD_KINDS.map((kind) => ({ kind, count: builds.filter((build) => build.kind === kind).length }))
    .filter(({ count }) => count > 0);

  const selectedDay = selected && days.find((day) => day.builds.includes(selected))?.key;
  const listed = [...days].reverse()
    .map((day) => ({ ...day, builds: day.builds.filter(visible).reverse() }))
    .filter((day) => day.builds.length > 0);
  const limit = query.trim() ? listed.length : Math.max(daysShown, listed.findIndex((day) => day.key === selectedDay) + 1);

  function select(build: Build) {
    const key = days.find((day) => day.builds.includes(build))!.key;
    setSelectedId(build.release.id);
    setToggled((items) => new Map([...items, [key, true]]));
  }

  return <div class="rh-edition" lang={locale}>
    <header class="rh-edition-header">
      <h1>{t("Releases", "릴리스")}</h1>
      {!readOnly && <a class="rh-edition-create" href="#/edition/new">{t("Create release", "새 릴리스 만들기")}</a>}
    </header>
    {!selected
      ? <section class="rh-edition-card"><p class="rh-edition-empty">{readOnly
        ? t("No registered releases.", "등록된 릴리스가 없습니다.")
        : t("No registered releases. Create one in the Stencil builder.", "등록된 릴리스가 없습니다. 스텐실 빌더에서 만들어 주세요.")}</p></section>
      : <>
        <section class="rh-edition-card" aria-labelledby="rh-edition-map-title">
          <div class="rh-edition-card-head">
            <h2 id="rh-edition-map-title">{t("Release lineage", "릴리스 계통")}</h2>
            <p>{live
              ? <>{t("Live version", "운영 버전")} <strong>v{live.release.id}</strong></>
              : t("No live version yet", "아직 운영 버전 없음")} · {t("Newest", "최신")} <strong>v{builds[builds.length - 1]!.release.id}</strong></p>
          </div>
          <ReleaseMap builds={builds} days={days} live={live} selected={selected} visible={visible} locale={locale}
            focusOnOpen={!!selectedReleaseId} onSelect={select} />
          <ReleaseKindFilter kinds={kinds} hidden={hidden} locale={locale} onToggle={(kind) => setHidden((items) => {
            const next = new Set(items);
            if (!next.delete(kind)) next.add(kind);
            return next;
          })} />
        </section>
        <div class="rh-edition-columns">
          <section class="rh-edition-card" aria-labelledby="rh-edition-library-title">
            <div class="rh-edition-card-head">
              <h2 id="rh-edition-library-title">{t("Release list", "릴리스 목록")}</h2>
              <input type="search" value={query} aria-label={t("Search releases", "릴리스 검색")}
                placeholder={t("Version, channel or change", "버전, 채널, 변경 내용")}
                onInput={(event) => setQuery(event.currentTarget.value)} />
            </div>
            {listed.slice(0, limit).map((day) => <details key={day.key} class="rh-edition-day"
              open={!!query.trim() || (toggled.get(day.key) ?? day.key === selectedDay)}>
              <summary onClick={(event) => {
                event.preventDefault();
                const isOpen = event.currentTarget.parentElement!.hasAttribute("open");
                setToggled((items) => new Map([...items, [day.key, !isOpen]]));
              }}>{formatDay(day.date, locale)}<span>{t(`${day.builds.length} releases`, `${day.builds.length}개`)}
                {day.builds.some((build) => build.changes?.length) && t(
                  ` · ${countChanges(day.builds, "feature")} new · ${countChanges(day.builds, "fix")} fixes`,
                  ` · 기능 ${countChanges(day.builds, "feature")} · 수정 ${countChanges(day.builds, "fix")}`)}</span></summary>
              <ul>{day.builds.map((build) => {
                const term = query.trim().toLocaleLowerCase();
                const change = (term && build.changes?.find((item) => item.text.toLocaleLowerCase().includes(term)))
                  || build.changes?.find((item) => item.kind === "feature") || build.changes?.[0];
                return <li key={build.release.id} data-selected={build === selected} onClick={() => select(build)}>
                  <a href={editionReleasePath(build.release.id)} aria-current={build === selected ? "true" : undefined}
                    onFocus={(event) => {
                      // Keyboard only: selecting on mouse down can move the row away before the click lands.
                      if (event.currentTarget.matches(":focus-visible")) select(build);
                    }} onClick={(event) => rememberSelection(event, build.release.id)}>v{build.release.id}</a>
                  <time dateTime={build.publishedAt?.toISOString()}>{formatTime(build.publishedAt, locale)}</time>
                  <span class="rh-edition-row-text">{change ? <ChangeText change={change} locale={locale} /> : emptyChangeText(build, t)}</span>
                  <span class="rh-edition-row-side">
                    {build.changeTotal > 1 && <small>{t(`+${build.changeTotal - 1}`, `외 ${build.changeTotal - 1}건`)}</small>}
                    {build.stage !== "DEV" && <span class={`rh-map-tag ${stageTone(build.stage)}`}>{build.stage}</span>}
                  </span>
                </li>;
              })}</ul>
            </details>)}
            {listed.length === 0 && <p class="rh-edition-empty">{t("No matching releases.", "일치하는 릴리스가 없습니다.")}</p>}
            {listed.length > limit && <button type="button" class="rh-edition-more" onClick={() => setDaysShown(limit + 10)}>
              {t(`Show ${listed.length - limit} earlier days`, `이전 날짜 ${listed.length - limit}일 더 보기`)}</button>}
          </section>
          <SelectedRelease build={selected} builds={builds} live={live} locale={locale} />
        </div>
      </>}
  </div>;
}

function SelectedRelease({ build, builds, live, locale }: {
  build: Build; builds: readonly Build[]; live: Build | null; locale: "en" | "ko";
}) {
  const t = (en: string, ko: string) => locale === "ko" ? ko : en;
  const carried = live && build.index > live.index ? buildsSince(builds, live, build) : [];
  const unknown = carried.filter((item) => item.changes === null).length;
  const titles = carried.flatMap((item) => item.changes ?? []);
  const cut = carried.reduce((sum, item) => sum + item.changeTotal - (item.changes?.length ?? 0), 0);
  const grouped = (["feature", "fix", "other"] as const).flatMap((kind) => titles.filter((change) => change.kind === kind));
  const more = build.changeTotal - (build.changes?.length ?? 0);
  return <section class="rh-edition-card rh-edition-selected" aria-label={t("Selected release", "선택한 릴리스")}>
    <div>
      <h2>v{build.release.id} <span class={`rh-map-tag ${stageTone(build.stage)}`}>{build === live ? t("RELEASE · live", "RELEASE · 현재 운영") : build.stage}</span>
        <a href={editionReleasePath(build.release.id)} onClick={(event) => rememberSelection(event, build.release.id)}>{t("Open details", "상세 열기")}</a></h2>
      <p>{formatDay(build.publishedAt, locale)}{build.publishedAt && ` ${formatTime(build.publishedAt, locale)}`}{build.stencilId && ` · ${build.stencilId}`}</p>
    </div>
    <div>
      <h3>{t("Changes in this release", "이 빌드의 변경")} {build.changeTotal || ""}</h3>
      {build.changes?.length
        ? <ul>{build.changes.map((change, index) => <li key={index}><ChangeText change={change} locale={locale} /></li>)}
          {more > 0 && <li>{t(`and ${more} more`, `외 ${more}건`)}</li>}</ul>
        : <p>{build.kind === "rebuild"
          ? t("Same commit as the release before it.", "바로 앞 빌드와 같은 커밋입니다.")
          : t("This release was registered without a change record.", "변경 기록 없이 등록된 릴리스입니다.")}</p>}
    </div>
    <div>
      <h3>{live ? t(`Compared with live v${live.release.id}`, `운영 버전 v${live.release.id}과 비교`) : t("Compared with the live version", "운영 버전과 비교")}</h3>
      {!live ? <p>{t("No release is live yet.", "아직 운영 중인 버전이 없습니다.")}</p>
        : build === live ? <p>{t("This is the live version.", "지금 운영 중인 버전입니다.")}</p>
        : build.index < live.index ? <p>{t("Older than the live version.", "운영 버전보다 이전 빌드입니다.")}</p>
        : <>
          <dl>
            <div><dt>{t("Releases", "빌드")}</dt><dd>{carried.length}</dd></div>
            {titles.length > 0 && <>
              <div><dt>{t("New", "기능")}</dt><dd>{countChanges(carried, "feature")}</dd></div>
              <div><dt>{t("Fixes", "수정")}</dt><dd>{countChanges(carried, "fix")}</dd></div>
              <div><dt>{t("Other", "기타")}</dt><dd>{countChanges(carried, "other")}</dd></div>
            </>}
          </dl>
          {unknown > 0 && <p>{t(`${unknown} of them have no change record, so their changes are not counted.`, `이 중 ${unknown}개는 변경 기록이 없어 변경 수에서 빠져 있습니다.`)}</p>}
          {titles.length > 0 && <details><summary>{t(`Show the ${titles.length} recorded changes`, `기록된 변경 ${titles.length}건 보기`)}</summary>
            <ul>{grouped.map((change, index) => <li key={index}><ChangeText change={change} locale={locale} /></li>)}
              {cut > 0 && <li>{t(`and ${cut} more`, `외 ${cut}건`)}</li>}</ul></details>}
        </>}
    </div>
  </section>;
}
