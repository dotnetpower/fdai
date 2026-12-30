// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { readFileSync } from "node:fs";
import { describe, expect, it, vi } from "vitest";

import { releaseFailedAttachmentSource } from "./conversation-turn-attachments";

const source = readFileSync(
  new URL("./conversation-turn-attachments.tsx", import.meta.url),
  "utf8",
);
const presenters = readFileSync(
  new URL("./command-deck-presenters.tsx", import.meta.url),
  "utf8",
);
const styles = readFileSync(
  new URL("../styles.css", import.meta.url),
  "utf8",
);

describe("conversation turn attachment failures", () => {
  it("removes only the image source that failed to decode", () => {
    const revoke = vi.fn();
    expect(releaseFailedAttachmentSource({
      "att-first": "blob:first",
      "att-second": "blob:second",
    }, "att-first", revoke)).toEqual({
      "att-first": "",
      "att-second": "blob:second",
    });
    expect(revoke).toHaveBeenCalledWith("blob:first");
  });

  it("renders sent images above the question without filenames and opens a modal", () => {
    const attachmentsIndex = presenters.indexOf("<ConversationTurnAttachments");
    const questionIndex = presenters.indexOf(
      '<div class="deck-turn-body ',
      attachmentsIndex,
    );
    expect(attachmentsIndex).toBeGreaterThan(-1);
    expect(questionIndex).toBeGreaterThan(attachmentsIndex);
    expect(source).toContain('class="deck-turn-attachment-open"');
    expect(source).toContain('role="dialog"');
    expect(source).toContain('aria-modal="true"');
    expect(source).toContain('event.key === "Escape"');
    expect(source).toContain("createPortal(");
    expect(source).not.toContain("deck-turn-attachment-name");
    expect(source).not.toContain("{attachment.name}");
  });

  it("right-aligns a single image while retaining two-column attachment sizing", () => {
    const attachmentListRule = styles.match(/\.deck-turn-attachments\s*\{([^}]*)\}/)?.[1];
    const attachmentItemRule = styles.match(/\.deck-turn-attachments li\s*\{([^}]*)\}/)?.[1];

    expect(attachmentListRule).toContain("display: flex");
    expect(attachmentListRule).toContain("flex-wrap: wrap");
    expect(attachmentListRule).toContain("justify-content: flex-end");
    expect(attachmentItemRule).toContain("flex: 0 1 calc(50% - 3px)");
  });
});
