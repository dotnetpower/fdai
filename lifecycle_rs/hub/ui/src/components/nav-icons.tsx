// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

/**
 * SVG glyphs for the sidebar's two nav items. Same line-icon convention as
 * console/src/components/rail-icons.tsx (``currentColor`` stroke, no fill), sized
 * down slightly to sit next to the nav's compact text instead of standing alone.
 *
 *  - Installations: stacked layers (a fleet of installed instances)
 *  - Enrollment requests: an inbox tray (incoming requests waiting on review)
 */

import type { JSX } from "preact";

const iconProps = {
  width: 16,
  height: 16,
  viewBox: "0 0 24 24",
  fill: "none",
  stroke: "currentColor",
  "stroke-width": 1.8,
  "stroke-linecap": "round" as const,
  "stroke-linejoin": "round" as const,
};

export function InstallationsIcon(): JSX.Element {
  return (
    <svg {...iconProps} aria-hidden="true">
      <path d="M12 3 L21 8 L12 13 L3 8 Z" />
      <path d="M3 13 L12 18 L21 13" />
      <path d="M3 17.5 L12 22 L21 17.5" />
    </svg>
  );
}

export function EnrollmentsIcon(): JSX.Element {
  return (
    <svg {...iconProps} aria-hidden="true">
      <path d="M5.5 5 H18.5 L21 13 V19 A2 2 0 0 1 19 21 H5 A2 2 0 0 1 3 19 V13 Z" />
      <path d="M3 13 H8 L10 16 H14 L16 13 H21" />
    </svg>
  );
}

export function CatalogIcon(): JSX.Element {
  return (
    <svg {...iconProps} aria-hidden="true">
      <path d="M12 3 L19 6.5 V12 C19 16.5 16 19.6 12 21 C8 19.6 5 16.5 5 12 V6.5 L12 3 Z" />
      <path d="M9.5 12 L11.3 13.8 L15 10" />
    </svg>
  );
}

export function DeployIcon(): JSX.Element {
  return (
    <svg {...iconProps} aria-hidden="true">
      <path d="M12 3 V15" />
      <path d="M7.5 10.5 L12 15 L16.5 10.5" />
      <path d="M4 17 V19 A2 2 0 0 0 6 21 H18 A2 2 0 0 0 20 19 V17" />
    </svg>
  );
}

export function ReleasesIcon(): JSX.Element {
  return (
    <svg {...iconProps} aria-hidden="true">
      <path d="M21 16 V8 A2 2 0 0 0 20 6.27 L13 2.27 A2 2 0 0 0 11 2.27 L4 6.27 A2 2 0 0 0 3 8 V16 A2 2 0 0 0 4 17.73 L11 21.73 A2 2 0 0 0 13 21.73 L20 17.73 A2 2 0 0 0 21 16 Z" />
      <path d="M3.27 6.96 L12 12.01 L20.73 6.96" />
      <path d="M12 22.08 V12" />
    </svg>
  );
}

export function AuditIcon(): JSX.Element {
  return (
    <svg {...iconProps} aria-hidden="true">
      <circle cx="12" cy="12" r="9" />
      <path d="M12 7 V12 L15 14" />
    </svg>
  );
}
