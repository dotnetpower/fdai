---
name: pptx-studio
description: "Author, restyle, validate, or extend keynote-grade PowerPoint (.pptx) decks and the local PPTX Studio SPA under tools/pptx-studio/**. Enforces FDAI editorial terminology, numeric fact grounding, visual layout hygiene, and reusable Style Packs."
---

# FDAI PPTX Studio

Use this skill whenever creating or updating Slide IR decks, Style Packs, OOXML emitters, or the
local studio SPA under `tools/pptx-studio/**`.

## Single Sources of Truth

- `tools/pptx-studio/config/editorial-policy.json`: canonical terminology, overstatement guards,
  and audience tone presets. Every deck build and LLM prompt must reference this file directly.
- `.github/skills/manual-studio/SKILL.md`: shared FDAI presentation storytelling and Microsoft
  Learn-inspired Korean tone rules. Do not duplicate those rules here; follow them alongside the
  machine-readable editorial policy.
- `tools/pptx-studio/src/themes.mjs`: built-in keynote Style Packs (`copilot-luminous`,
  `executive-navy-emerald`, `foundry-azure-pro`, `foundry-iq-violet`, `control-plane-slate`).
- `tools/pptx-studio/src/style-extractor.mjs`: extracts reusable Style Pack JSON tokens from any
  existing `.pptx` file without copying proprietary media or text into the repository.

## Required Quality Gates

Before publishing or exporting a deck:

1. **Fact-check gate** (`tools/pptx-studio/src/fact-check.mjs`): every numeric claim must match grounded facts JSON.
2. **Editorial copy-guard gate** (`tools/pptx-studio/src/copy-guard.mjs`): zero `error` findings against
   `tools/pptx-studio/config/editorial-policy.json` (no exaggerated superlatives, no prohibited terms).
3. **Visual geometry gate** (`tools/pptx-studio/test/visual-verify.mjs`): zero text overflows and zero broken images
   across all 16:9 slides.
4. **OOXML strict validation** (`tools/pptx-studio/test/pptx-studio.test.mjs`): valid ZIP CRC, valid XML, dedicated
   `theme2.xml` for `notesMaster`, valid Morph/SVG/group/shadow contracts.
