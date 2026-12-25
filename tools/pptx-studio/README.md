# PPTX Studio (`@fdai/pptx-studio`)

Keynote-grade OOXML `.pptx` compiler, Gamma-style multi-theme Style Pack engine, local interactive SPA studio, and deterministic editorial/fact/visual quality gates for FDAI presentations.

## Capabilities

- **Zero-dependency OOXML packaging**: emits PowerPoint 365/2019+ compliant `.pptx` archives with dedicated `theme2.xml` for `notesMaster`, Sans + Serif typography pairing, multi-stop linear/radial gradients (`a:gradFill`), translucent glass layers (`a:alpha`), soft 25pt floating shadows (`a:outerShdw`), grouped movable components (`p:grpSp`), rounded image masking (`roundRect`), lossless SVG + 2x PNG dual embedding (`asvg:svgBlip`), Morph transitions (`p159:morph` with `mc:AlternateContent` Fade fallback), Fade + Glide micro-animations (`p:timing`), and speaker notes (`notesSlide`).
- **Reference PPTX Engine (Design DNA v2 + Template Master Inheritance + PowerPoint COM Design Bridge)**:
  - **Zero-RAM Random-Access Reader (`src/pptx-reader.mjs`)**: parses 150MB-640MB+ `.pptx`, `.potx` (template), and `.thmx` (Office theme) archives (including ZIP64) in `<300ms` by reading only ZIP EOCD, Central Directory, XML parts, and thumbnails.
  - **PowerPoint COM Design-DNA-Only Bridge (`src/com-bridge.mjs`)**: for RMS/MIP-protected local `.pptx` files that the user's logged-in Windows PowerPoint session can open, extracts theme colors, typography scale, dark/light rhythm, and layout geometry strictly in memory (zero text/notes/media access, zero decrypted files written to disk; Mode A Design DNA only).
  - **Deep Design DNA & Layout Blueprint Extractor (`src/style-extractor.mjs`)**: follows the `slide -> slideLayout -> slideMaster -> theme` graph (and `theme/theme/theme1.xml` for `.thmx`), resolves DrawingML `clrMap`/`schemeClr` modifiers and `gradFill` stops, detects cover/section/content dark-light rhythm, extracts Latin+EA typography scale and serif pairing, and measures margins, footer alignment, card border hairline width, corner radius, and shadows.
  - **Mode A (Design DNA) & Mode B (Template-Backed Master Inheritance, `src/ooxml/template-compiler.mjs`)**: export either a clean OOXML deck styled with extracted Design DNA tokens or inherit the active `slideMaster`, `slideLayouts`, `theme`, and master background media from a chosen local reference `.pptx`/`.potx` (stripping all original slides and content media).
  - **5 built-in Style Packs** (`copilot-luminous`, `foundry-azure-pro`, `foundry-iq-violet`, `control-plane-slate`, `executive-navy-emerald`) for instant presets when no reference `.pptx` is selected.
- **Local PPTX Studio SPA (`src/server.mjs` + `web/`)**:
  - Interactive browser workspace on `http://127.0.0.1:5298` with direct `.pptx`/`.potx`/`.thmx` file open/drag-and-drop (browser `File.slice()` zero-upload-limit analyzer), local reference folder scanner with thumbnails/swatches/RMS-COM extraction button (cached under `~/.fdai/pptx-studio/`), Design DNA inspector & instant tweaks, live 16:9 Canvas preview, Copy-Guard & Fact-Check panel, and Mode A / Mode B `.pptx` export.
  - The server answers only `localhost`, IP addresses, and `PPTX_STUDIO_HOST`. To reach it under another name, list the names in `PPTX_STUDIO_ALLOWED_HOSTS`, separated by commas.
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
