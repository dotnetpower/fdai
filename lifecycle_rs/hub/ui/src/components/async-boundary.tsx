// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import type { ComponentChildren } from "preact";
import type { AsyncState } from "../hooks/use-async";
import { tr, useHubLocale } from "../locale";
import { describeHubError } from "../hub-errors";
import { classifyHubError } from "../readiness-status";
import { installationsPath } from "../router";
import { Link } from "./link";

export function AsyncBoundary<T>({
  state,
  children,
  layout = "detail",
}: {
  state: AsyncState<T> & { reload: () => void };
  children: (data: T) => ComponentChildren;
  layout?: "table" | "detail";
}) {
  const [locale] = useHubLocale();
  if (state.status === "loading") {
    return (
      <div
        class={`loading-placeholder ${layout}`}
        role="status"
        aria-label={tr(locale, "Loading Hub data", "Hub 데이터 불러오는 중")}
        aria-busy="true"
      >
        <span class="loading-label">
          {tr(locale, "Loading Hub data...", "Hub 데이터를 불러오는 중...")}
        </span>
        <div class="skeleton skeleton-heading" aria-hidden="true" />
        {[0, 1, 2, 3].map((row) => (
          <div key={row} class="skeleton-row" aria-hidden="true">
            <span class="skeleton" />
            <span class="skeleton" />
            <span class="skeleton" />
          </div>
        ))}
      </div>
    );
  }
  if (state.status === "error") {
    const classified = classifyHubError(state.error, locale);
    return (
      <div class="banner fail" role="alert">
        <strong>{classified.title}</strong>
        <span>{describeHubError(state.error, locale)} - {classified.guidance}</span>
        <div class="acts acts-gap-sm">
          <button class="btn" type="button" onClick={state.reload}>
            {tr(locale, "Try again", "다시 시도")}
          </button>
          <Link href={installationsPath()} class="btn">
            {tr(locale, "← Back to Installations", "← 설치 현황")}
          </Link>
        </div>
      </div>
    );
  }
  return (
    <div class="async-ready">
      {state.staleError && (
        <div class="banner warn" role="status">
          <span>
            {tr(
              locale,
              "Showing the last loaded data; the latest refresh failed: ",
              "마지막으로 불러온 데이터를 표시 중입니다. 최근 새로 고침 실패: ",
            )}
            {describeHubError(state.staleError, locale)}
          </span>
          <button class="btn" type="button" onClick={state.reload}>
            {tr(locale, "Try again", "다시 시도")}
          </button>
        </div>
      )}
      {children(state.data)}
    </div>
  );
}
