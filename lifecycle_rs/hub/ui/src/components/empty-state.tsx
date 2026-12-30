// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import type { ComponentChildren } from "preact";

interface Props {
  /** What is missing, stated as a fact. */
  title: string;
  /** Why it is empty or what happens next. */
  children?: ComponentChildren;
  /** One next step, usually a link. */
  action?: ComponentChildren;
}

/** A shared empty state: the fact, the reason, and at most one next step. */
export function EmptyState({ title, children, action }: Props) {
  return (
    <div class="empty empty-state">
      <strong class="empty-title">{title}</strong>
      {children && <p>{children}</p>}
      {action && <div class="acts">{action}</div>}
    </div>
  );
}
