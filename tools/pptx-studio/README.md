# PPTX Studio (`@fdai/pptx-studio`)

Keynote-grade OOXML `.pptx` compiler, 16:9 HTML Canvas previewer, and deterministic visual/fact quality gate for FDAI presentations.

## Capabilities (Phase 1 Core)

- **Zero-dependency OOXML packaging**: emits PowerPoint 365/2019+ compliant `.pptx` archives with custom theme colors, Sans + Serif typography pairing, multi-stop linear/radial gradients (`a:gradFill`), translucent glass layers (`a:alpha`), soft 25pt floating shadows (`a:outerShdw`), grouped movable components (`p:grpSp`), rounded image masking (`roundRect`), lossless SVG + 2x PNG dual embedding (`asvg:svgBlip`), Morph transitions (`p159:morph` with `mc:AlternateContent` Fade fallback), Fade + Glide micro-animations (`p:timing`), and full speaker notes (`notesSlide`).
- **Single layout source of truth**: `src/archetypes/renderers.mjs` drives both the OOXML compiler and the 1536x864 HTML Canvas preview for 1:1 visual fidelity.
- **Deterministic gates**:
  - Numeric fact-checking (`src/fact-check.mjs`) rejects ungrounded slide metrics against a source facts JSON.
  - Visual geometry verification (`test/visual-verify.mjs`) checks text overflow, slide bounds, and image integrity in headless Chromium and outputs slide PNGs plus a 3x2 contact sheet.

## Usage

```bash
npm --prefix tools/pptx-studio run check
npm --prefix tools/pptx-studio run build-sample
npm --prefix tools/pptx-studio run verify-visual
```
