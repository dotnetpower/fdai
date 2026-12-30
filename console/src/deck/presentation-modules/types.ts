// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import type { PresentationBlock } from "../backend-types";

export interface PresentationModuleProps {
  readonly block: PresentationBlock;
}

export type PresentationResponsivePolicy = "reflow" | "scroll" | "stack";
export type PresentationAccessibilityFallback = "description-list" | "exact-table" | "ordered-list";
