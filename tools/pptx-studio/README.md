# PPTX Studio (`@fdai/pptx-studio`)

Keynote-grade OOXML `.pptx` compiler, Gamma-style multi-theme Style Pack engine, local interactive SPA studio, and deterministic editorial/fact/visual quality gates for FDAI presentations.

## Capabilities

- **Zero-dependency OOXML packaging**: emits PowerPoint 365/2019+ compliant `.pptx` archives with dedicated `theme2.xml` for `notesMaster`, Sans + Serif typography pairing, multi-stop linear/radial gradients (`a:gradFill`), translucent glass layers (`a:alpha`), soft 25pt floating shadows (`a:outerShdw`), grouped movable components (`p:grpSp`), rounded image masking (`roundRect`), lossless SVG + 2x PNG dual embedding (`asvg:svgBlip`), Morph transitions (`p159:morph` with `mc:AlternateContent` Fade fallback), Fade + Glide micro-animations (`p:timing`), and speaker notes (`notesSlide`).
- **Gamma-style Style Packs & PPTX Style Extractor**:
  - 5 built-in Style Packs (`copilot-luminous`, `foundry-azure-pro`, `foundry-iq-violet`, `control-plane-slate`, `executive-navy-emerald`) that restyle an entire deck without modifying slide content.
  - Zero-dependency `.pptx` Style Pack extractor (`src/style-extractor.mjs`) extracts theme colors, fonts, and corner-radius tokens from any existing `.pptx` file into a reusable Style Pack JSON.
- **Local PPTX Studio SPA (`src/server.mjs` + `web/`)**:
  - Interactive browser workspace on `http://127.0.0.1:5298` with one-click Style Pack switching, `.pptx` style drag-and-drop import, live 16:9 Canvas preview, slide/notes editor, live Copy-Guard & Fact-Check panel, and direct `.pptx` download.
- **Deterministic quality gates**:
  - Editorial Copy-Guard (`src/copy-guard.mjs` + `config/editorial-policy.json`) blocks exaggerated superlatives and non-canonical terms and exports a prompt policy block for LLM drafting.
  - Numeric Fact-Check (`src/fact-check.mjs`) rejects ungrounded slide metrics against a source facts JSON.
  - Visual geometry verification (`test/visual-verify.mjs`) checks text overflow, slide bounds, and image integrity in headless Chromium.

## Usage

```bash
npm --prefix tools/pptx-studio run check
npm --prefix tools/pptx-studio run check-copy
npm --prefix tools/pptx-studio run studio
node tools/pptx-studio/src/cli.mjs extract-style --pptx <path/to/reference.pptx> --out /tmp/custom-style.json
```
