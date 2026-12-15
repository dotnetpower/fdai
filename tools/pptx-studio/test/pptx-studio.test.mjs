/** Unit and OOXML package integrity tests for @fdai/pptx-studio. */
import assert from "node:assert/strict";
import { mkdir, mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { execFileSync } from "node:child_process";
import { runFactCheck } from "../src/fact-check.mjs";
import { formatPolicyPromptBlock, runCopyGuard } from "../src/copy-guard.mjs";
import {
  extractDesignProfileFromFile,
  extractDesignProfileFromPacket,
  extractStylePackFromPptxBuffer,
} from "../src/style-extractor.mjs";
import {
  listCachedCaptures,
  loadCachedCapture,
  loadUserSettings,
  normalizeLocalPath,
  saveCachedCapture,
  saveUserSettings,
  scanReferenceDirectory,
} from "../src/reference-library.mjs";
import {
  buildDesignProfileFromComSnapshot,
  toWindowsPath,
} from "../src/com-bridge.mjs";
import { buildZip } from "../src/zip-writer.mjs";
import { normalizeSvgForPowerPoint } from "../src/assets/svg-sanitizer.mjs";
import { buildDeckFromFiles, compileDeckInMemory, DEFAULT_POLICY_PATH } from "../src/cli.mjs";
import { createStudioServer } from "../src/server.mjs";

const STUDIO_ROOT = resolve(dirname(fileURLToPath(import.meta.url)), "..");

test("editorial copy-guard passes cleaned sample deck and blocks prohibited/exaggerated copy", async () => {
  const ir = JSON.parse(await readFile(join(STUDIO_ROOT, "samples/fdai-keynote.ir.json"), "utf8"));
  const policy = JSON.parse(await readFile(DEFAULT_POLICY_PATH, "utf8"));

  const cleanReport = runCopyGuard(ir, policy);
  assert.equal(cleanReport.passed, true, JSON.stringify(cleanReport.findings));
  assert.equal(cleanReport.errorCount, 0);

  const promptBlock = formatPolicyPromptBlock(policy, "executive");
  assert.ok(promptBlock.includes("Editorial Policy"));
  assert.ok(promptBlock.includes("관찰 모드"));

  const tampered = structuredClone(ir);
  tampered.slides[0].subtitle = "차세대 철통방어 컨트롤 플레인으로 지연 없이 섀도우 관측";
  const failReport = runCopyGuard(tampered, policy);
  assert.equal(failReport.passed, false);
  assert.ok(failReport.errorCount >= 4, `expected >=4 errors, got ${failReport.errorCount}`);
});

test("fact-check passes grounded sample deck and rejects ungrounded numbers", async () => {
  const ir = JSON.parse(await readFile(join(STUDIO_ROOT, "samples/fdai-keynote.ir.json"), "utf8"));
  const facts = JSON.parse(await readFile(join(STUDIO_ROOT, "samples/fdai-keynote.facts.json"), "utf8"));

  const okReport = runFactCheck(ir, facts);
  assert.equal(okReport.passed, true, JSON.stringify(okReport.findings));
  assert.equal(okReport.slides.length, 15);

  // Inject an ungrounded hallucinated figure and verify deterministic rejection
  const tampered = structuredClone(ir);
  tampered.slides[0].subtitle = "99.98% 비용 절감 및 420배 속도 향상";
  const failReport = runFactCheck(tampered, facts);
  assert.equal(failReport.passed, false);
  assert.ok(failReport.findings.some((f) => f.kind === "ungrounded-number"));
});

test("compiles Keynote OOXML .pptx with valid ZIP, XML, Morph, SVG blip, groups, shadows, and notes", async () => {
  const workDir = await mkdtemp(join(tmpdir(), "fdai-pptx-studio-test-"));
  try {
    const outPptx = join(workDir, "sample.pptx");
    const outHtml = join(workDir, "preview.html");

    const res = await buildDeckFromFiles({
      irPath: join(STUDIO_ROOT, "samples/fdai-keynote.ir.json"),
      factsPath: join(STUDIO_ROOT, "samples/fdai-keynote.facts.json"),
      outPptxPath: outPptx,
      outHtmlPath: outHtml,
      captureConsoleUrl: null, // deterministic offline test path
    });

    assert.equal(res.stats.slides, 15);
    assert.ok(res.stats.totalGroups >= 23, `expected grouped cards/tiles, got ${res.stats.totalGroups}`);
    assert.ok(res.stats.totalConnectors >= 40, `expected native OOXML connectors, got ${res.stats.totalConnectors}`);
    assert.ok(res.stats.totalSvgs >= 40, `expected individual official Azure/K8s icon svgBlips, got ${res.stats.totalSvgs}`);
    assert.ok(res.stats.animatedSlides >= 14);

    // Independent Python zipfile + ElementTree OOXML verification (validates CRC, XML well-formedness, and rels)
    const verifyPy = `
import sys, zipfile, xml.etree.ElementTree as ET
path = sys.argv[1]
with zipfile.ZipFile(path) as z:
    bad = z.testzip()
    assert bad is None, f"Corrupt ZIP entry: {bad}"
    names = set(z.namelist())
    for required in [
        "[Content_Types].xml", "_rels/.rels", "ppt/presentation.xml",
        "ppt/_rels/presentation.xml.rels", "ppt/theme/theme1.xml", "ppt/theme/theme2.xml",
        "ppt/slideMasters/slideMaster1.xml", "ppt/slideLayouts/slideLayout1.xml",
        "ppt/notesMasters/notesMaster1.xml", "ppt/notesMasters/_rels/notesMaster1.xml.rels",
    ]:
        assert required in names, f"Missing required OOXML part: {required}"
    nm_xml = z.read("ppt/notesMasters/notesMaster1.xml").decode("utf-8")
    assert "<p:notesStyle>" in nm_xml, "notesMaster missing required <p:notesStyle>"
    nm_rels = z.read("ppt/notesMasters/_rels/notesMaster1.xml.rels").decode("utf-8")
    assert "../theme/theme2.xml" in nm_rels, "notesMaster must reference dedicated theme2.xml (not slideMaster theme1.xml)"
    for name in names:
        if name.endswith(".xml") or name.endswith(".rels"):
            ET.fromstring(z.read(name))
    # Verify Slide 2 dark-statement gradient text, card, 4 pillars, and bottom gradient pill
    s2 = z.read("ppt/slides/slide2.xml").decode("utf-8")
    assert 'name="Statement Headline"' in s2, "Slide 2 missing Statement Headline"
    assert "<a:gradFill" in s2, "Slide 2 missing gradient fill on headline/pill"
    assert 'name="Statement Pill"' in s2, "Slide 2 missing Statement Pill"
    assert 'name="Statement Pillar Divider 3"' in s2, "Slide 2 missing 4-pillar dividers"
    # Verify Slide 3 (Specialized Ops AI + Ontology) renders native shapes/connectors and omits opaque/overclaimed jargon
    s3 = z.read("ppt/slides/slide3.xml").decode("utf-8")
    assert "<p:cxnSp>" in s3, "Slide 3 should render native PowerPoint connectors instead of monolithic SVG"
    assert "DOMAIN-SPECIALIZED OPS AI" in s3 and "ONTOLOGY-GROUNDED REASONING" in s3, "Slide 3 missing native editable diagram labels"
    assert "Dual Card Visual 1" not in s3, "Slide 3 should not use monolithic SVG card images"
    assert "T0" not in s3, "Slide 3 should not expose opaque T0 jargon"
    assert "딥러닝" not in s3, "Slide 3 should use moderated '클라우드 운영 특화 AI' wording"
    assert "클라우드 운영 특화 AI" in s3, "Slide 3 missing finalized '클라우드 운영 특화 AI' copy"
    # Verify 6 UI showcase slides (4..9, including fullscreen AI assistant on slide 9) with moderated copy and uniform title font
    disallowed_jargon = ("증거", "관측", "Fail-Closed", "보안 가드", "결정론적", "크로스워크")
    for idx in range(4, 10):
        sx = z.read(f"ppt/slides/slide{idx}.xml").decode("utf-8")
        assert 'blurRad="317500"' in sx, f"Slide {idx} missing 25pt floating UI shadow"
        assert 'prst="roundRect"' in sx, f"Slide {idx} missing roundRect image masking"
        assert 'typeface="Georgia"' not in sx, f"Slide {idx} title should not mix serif Georgia font"
        for term in disallowed_jargon:
            assert term not in sx, f"Slide {idx} should not contain difficult jargon '{term}'"
    s4 = z.read("ppt/slides/slide4.xml").decode("utf-8")
    assert "데이터 기반" in s4, "Slide 4 missing '데이터 기반' headline"
    assert "근거" not in s4, "Slide 4 should use data-based wording instead of '근거'"
    s9 = z.read("ppt/slides/slide9.xml").decode("utf-8")
    assert "AI 운영 어시스턴트" in s9, "Slide 9 missing fullscreen AI assistant headline"
    s10 = z.read("ppt/slides/slide10.xml").decode("utf-8")
    assert "요구에 맞춰 단계적으로 확장" in s10, "Slide 10 missing executive deployment architecture headline"
    assert "03 DEPLOYMENT ARCHITECTURE" in s10 and "10 / 15" in s10 and 'name="Slide Counter S10"' in s10, "Slide 10 missing consistent section eyebrow and footer page numbering"
    assert "FDAI 운영 코어" in s10 and "Appendix A · B" in s10, "Slide 10 must render abstract executive overview distinct from Appendix A/B"
    assert "<p:cxnSp>" in s10 and "svgBlip" in s10, "Slide 10 must contain native connectors and individual Azure icon svgBlips"
    assert "Arch Vector Diagram" not in s10, "Slide 10 must not use monolithic SVG"
    s11 = z.read("ppt/slides/slide11.xml").decode("utf-8")
    assert "예상 비용을 투명하게 통제" in s11, "Slide 11 missing resource scale and cost headline"
    assert "04 SCALE &amp; COST MODEL" in s11 and "11 / 15" in s11 and 'name="Slide Counter S11"' in s11, "Slide 11 missing consistent section eyebrow and footer page numbering"
    assert "약 $100 ~ $250 / 월" in s11 and "약 $2,000 ~ $4,500 / 월" in s11, "Slide 11 missing native editable USD cost boxes"
    assert "<p:cxnSp>" in s11 and "svgBlip" in s11, "Slide 11 must contain native connectors/gridlines and official Azure icons"
    assert "Arch Vector Diagram" not in s11, "Slide 11 must not use monolithic SVG"
    s11_notes = z.read("ppt/notesSlides/notesSlide11.xml").decode("utf-8")
    assert "434개" in s11_notes and "20개" in s11_notes, "Slide 11 speaker notes missing grounded detection/pool metrics"
    s12 = z.read("ppt/slides/slide12.xml").decode("utf-8")
    assert "합의된 기준으로 확대" in s12, "Slide 12 missing PoC roadmap headline"
    assert "실데이터 검증" in s12 and "전환 · 확대" in s12, "Slide 12 missing highlighted PoC phases"
    assert "고객 구독 내 전용 배포" in s12 and "기존 운영 도구 연계" in s12 and "승인 · 안전 체계" in s12, "Slide 12 missing 3 build pillar cards"
    assert "ZERO IMPACT" in s12 and "CSA 자문" in s12, "Slide 12 missing bottom executive callouts"
    assert 'typeface="Georgia"' not in s12, "Slide 12 title should not mix serif Georgia font"
    s13 = z.read("ppt/slides/slide13.xml").decode("utf-8")
    assert "Thank you" in s13, "Slide 13 missing Thank you closing headline"
    assert "FDAI" not in s13 and "관찰 모드" not in s13, "Slide 13 should omit extra closing description text"
    assert "<p:pic>" not in s13, "Slide 13 should omit closing brand logo image"
    assert 'typeface="Georgia"' not in s13, "Slide 13 title should not mix serif Georgia font"
    s14 = z.read("ppt/slides/slide14.xml").decode("utf-8")
    assert "15 에이전트·14개 예약 작업" in s14, "Slide 14 missing native ACA Appendix headline"
    assert "14 / 15" in s14 and 'name="Slide Counter S14"' in s14, "Slide 14 missing unified footer counter"
    assert "<p:cxnSp>" in s14 and "svgBlip" in s14, "Slide 14 must contain native connectors and individual Azure icons"
    assert "Arch Vector Diagram" not in s14, "Slide 14 must not use monolithic SVG"
    s15 = z.read("ppt/slides/slide15.xml").decode("utf-8")
    assert "7개 독립 워크로드·Pod별 OIDC 신원" in s15, "Slide 15 missing native AKS Appendix headline"
    assert "15 / 15" in s15 and 'name="Slide Counter S15"' in s15, "Slide 15 missing unified footer counter"
    assert "<p:cxnSp>" in s15 and "svgBlip" in s15, "Slide 15 must contain native connectors and individual Azure/K8s icons"
    assert "Arch Vector Diagram" not in s15, "Slide 15 must not use monolithic SVG"
    for name in names:
        if name.startswith("ppt/media/") and name.endswith(".svg"):
            svg_body = z.read(name).decode("utf-8")
            assert "<feDropShadow" not in svg_body, f"{name} contains PowerPoint-incompatible <feDropShadow>"
    for i in range(1, 16):
        np = f"ppt/notesSlides/notesSlide{i}.xml"
        assert np in names, f"Missing speaker notes on slide {i}"
        assert len(z.read(np)) > 400, f"Empty speaker notes on slide {i}"
    # Verify all slide relationship targets exist inside the archive
    for i in range(1, 16):
        rr = ET.fromstring(z.read(f"ppt/slides/_rels/slide{i}.xml.rels"))
        for rel in rr:
            tgt = rel.attrib["Target"]
            resolved = "ppt/" + tgt.replace("../", "")
            assert resolved in names, f"Broken slide {i} rel target: {resolved}"
print("OOXML_STRICT_OK")
`;
    const stdout = execFileSync("python3", ["-c", verifyPy, outPptx], { encoding: "utf8" });
    assert.ok(stdout.includes("OOXML_STRICT_OK"));

    const html = await readFile(outHtml, "utf8");
    assert.ok(html.includes("ps-slide-card"));
    assert.ok(html.includes('data-slide="13"'));
    assert.ok(html.includes("background-clip:text"), "HTML preview missing gradient text clip for Slide 2");

    // Verify zero-dep PPTX Style Pack extractor on the freshly generated .pptx
    const pptxBuf = await readFile(outPptx);
    const extracted = extractStylePackFromPptxBuffer(pptxBuf, { name: "Extracted Keynote" });
    assert.ok(extracted.id.startsWith("imported-"));
    assert.ok(extracted.palette.accent1.length === 6);
    assert.equal(extracted.sourceMeta.sampledSlides, 15);
  } finally {
    await rm(workDir, { recursive: true, force: true });
  }
});

test("local PPTX Studio SPA server serves UI, bootstrap, fast preview, and style extraction API", async () => {
  const server = createStudioServer();
  await new Promise((resolveListen) => server.listen(0, "127.0.0.1", resolveListen));
  const { port } = server.address();
  const base = `http://127.0.0.1:${port}`;
  try {
    const htmlResp = await fetch(`${base}/`);
    assert.equal(htmlResp.status, 200);
    const indexHtml = await htmlResp.text();
    assert.ok(indexHtml.includes("FDAI PPTX Studio"));

    const bootResp = await fetch(`${base}/api/bootstrap`);
    assert.equal(bootResp.status, 200);
    const boot = await bootResp.json();
    assert.equal(boot.ok, true);
    assert.ok(boot.themes.length >= 5);
    assert.equal(boot.ir.slides.length, 15);

    const prevResp = await fetch(`${base}/api/preview`, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({
        ir: boot.ir,
        facts: boot.facts,
        policy: boot.policy,
        themeId: "foundry-iq-violet",
      }),
    });
    assert.equal(prevResp.status, 200);
    const prev = await prevResp.json();
    assert.equal(prev.ok, true);
    assert.equal(prev.theme.id, "foundry-iq-violet");
    assert.equal(prev.factReport.passed, true);
    assert.equal(prev.copyReport.passed, true);
    assert.ok(prev.html.includes("ps-slide-card"));
  } finally {
    await new Promise((resolveClose) => server.close(resolveClose));
  }
});

test("Reference PPTX scanner, DesignProfile v2 extraction, packet import, and Mode B template master export", async () => {
  const workDir = await mkdtemp(join(tmpdir(), "fdai-pptx-ref-test-"));
  const stateDir = join(workDir, "state");
  const prevStateEnv = process.env.PPTX_STUDIO_STATE_DIR;
  process.env.PPTX_STUDIO_STATE_DIR = stateDir;

  try {
    // Verify Windows drive -> WSL path normalization on POSIX
    if (process.platform !== "win32") {
      assert.equal(normalizeLocalPath("G:\\Samples\\Decks"), "/mnt/g/Samples/Decks");
    }

    // 1. Create a valid reference .pptx and a simulated OLE2 protected .pptx in workDir
    const refPptx = join(workDir, "reference-keynote.pptx");
    await buildDeckFromFiles({
      irPath: join(STUDIO_ROOT, "samples/fdai-keynote.ir.json"),
      factsPath: join(STUDIO_ROOT, "samples/fdai-keynote.facts.json"),
      themeOverride: "foundry-azure-pro",
      outPptxPath: refPptx,
      captureConsoleUrl: null,
    });
    const protectedPptx = join(workDir, "protected-deck.pptx");
    await writeFile(
      protectedPptx,
      Buffer.from([0xd0, 0xcf, 0x11, 0xe0, 0xa1, 0xb1, 0x1a, 0xe1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]),
    );

    // 2. Scan directory and verify ready vs protected classification
    const scan = await scanReferenceDirectory(workDir);
    assert.equal(scan.total, 2);
    assert.equal(scan.readyCount, 1);
    assert.equal(scan.protectedCount, 1);
    const readyItem = scan.items.find((i) => i.fileName === "reference-keynote.pptx");
    assert.equal(readyItem.status, "ready");
    assert.equal(readyItem.slideCount, 15);
    assert.ok(readyItem.swatches.length >= 4);

    // 3. Random-Access DesignProfile v2 extraction from disk
    const profile = await extractDesignProfileFromFile(refPptx, { name: "Reference Keynote" });
    assert.equal(profile.profileVersion, 2);
    assert.equal(profile.sourceMeta.totalSlides, 15);
    assert.ok(profile.sourceMeta.masters.length >= 1);
    assert.equal(typeof profile.layout.marginXIn, "number");
    assert.equal(typeof profile.layout.cardBorderWidthPt, "number");
    assert.ok(profile.typography.slideTitlePt >= 24);
    assert.equal(profile.layout.coverDark, true); // foundry-azure-pro has a dark cover

    // 4. Mode B template-backed export inheriting slideMaster/slideLayout/theme from reference .pptx
    const outDir = await mkdtemp(join(tmpdir(), "fdai-pptx-modeb-out-"));
    const inheritedOut = join(outDir, "mode-b-inherited.pptx");
    try {
      const modeBRes = await buildDeckFromFiles({
        irPath: join(STUDIO_ROOT, "samples/fdai-keynote.ir.json"),
        factsPath: join(STUDIO_ROOT, "samples/fdai-keynote.facts.json"),
        referencePptxPath: refPptx,
        exportMode: "template-master",
        outPptxPath: inheritedOut,
        captureConsoleUrl: null,
      });
      assert.equal(modeBRes.stats.mode, "template-master");
      assert.equal(modeBRes.stats.slides, 15);

      const verifyModeBPy = `
import sys, zipfile, xml.etree.ElementTree as ET
with zipfile.ZipFile(sys.argv[1]) as z:
    assert z.testzip() is None
    names = set(z.namelist())
    assert "ppt/theme/theme_notes.xml" in names, "Missing dedicated notesMaster theme"
    nm_rels = z.read("ppt/notesMasters/_rels/notesMaster1.xml.rels").decode("utf-8")
    assert "../theme/theme_notes.xml" in nm_rels
    for n in names:
        if n.endswith(".xml") or n.endswith(".rels"):
            ET.fromstring(z.read(n))
    for i in range(1, 12):
        rr = ET.fromstring(z.read(f"ppt/slides/_rels/slide{i}.xml.rels"))
        for rel in rr:
            tgt = rel.attrib["Target"]
            resolved = "ppt/" + tgt.replace("../", "")
            assert resolved in names, f"Broken Mode B rel target: {resolved}"
print("MODE_B_OK")
`;
      const pyOut = execFileSync("python3", ["-c", verifyModeBPy, inheritedOut], { encoding: "utf8" });
      assert.ok(pyOut.includes("MODE_B_OK"));
    } finally {
      await rm(outDir, { recursive: true, force: true });
    }

    // 5. Verify SPA server reference-deck scan/extract and browser packet endpoints
    const server = createStudioServer();
    await new Promise((r) => server.listen(0, "127.0.0.1", r));
    const base = `http://127.0.0.1:${server.address().port}`;
    try {
      const scanResp = await fetch(`${base}/api/reference-decks/scan`, {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ dirPath: workDir }),
      });
      const scanJson = await scanResp.json();
      assert.equal(scanResp.status, 200);
      assert.equal(scanJson.scan.readyCount, 1);

      const extResp = await fetch(`${base}/api/reference-decks/extract`, {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ filePath: refPptx, name: "Scanned Ref" }),
      });
      const extJson = await extResp.json();
      assert.equal(extResp.status, 200);
      assert.equal(extJson.stylePack.profileVersion, 2);

      // Verify lightweight browser packet extraction
      const packetProfile = await extractDesignProfileFromPacket(
        {
          name: "Packet Deck",
          entries: {
            "ppt/theme/theme1.xml": '<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:themeElements><a:clrScheme name="PacketScheme"><a:dk1><a:srgbClr val="111827"/></a:dk1><a:lt1><a:srgbClr val="FFFFFF"/></a:lt1><a:accent1><a:srgbClr val="2563EB"/></a:accent1><a:accent2><a:srgbClr val="10B981"/></a:accent2></a:clrScheme><a:fontScheme name="PacketFonts"><a:majorFont><a:latin typeface="Aptos Display"/></a:majorFont><a:minorFont><a:latin typeface="Aptos"/></a:minorFont></a:fontScheme></a:themeElements></a:theme>',
          },
        },
        { name: "Packet Deck" },
      );
      assert.equal(packetProfile.fonts.latinDisplay, "Aptos Display");
      assert.equal(packetProfile.palette.accent1, "2563EB");
    } finally {
      await new Promise((r) => server.close(r));
    }
  } finally {
    if (prevStateEnv === undefined) delete process.env.PPTX_STUDIO_STATE_DIR;
    else process.env.PPTX_STUDIO_STATE_DIR = prevStateEnv;
    await rm(workDir, { recursive: true, force: true });
  }
});

test("PowerPoint COM Design-DNA-Only converter and .thmx/.potx archive extraction", async () => {
  // 1. Verify WSL -> Windows path normalization
  assert.equal(toWindowsPath("/mnt/g/Samples/Deck.pptx"), "G:\\Samples\\Deck.pptx");
  assert.equal(toWindowsPath("C:/Slides/Theme.thmx"), "C:\\Slides\\Theme.thmx");

  // 2. Verify pure COM snapshot -> DesignProfile v2 conversion (strict Mode A, templateCompatible: false)
  const comProfile = buildDesignProfileFromComSnapshot(
    {
      ok: true,
      slideWidthIn: 13.333,
      slideHeightIn: 7.5,
      totalSlides: 19,
      designs: [
        {
          index: 0,
          name: "Corporate Blue",
          slideCount: 19,
          layoutCount: 11,
          colors: {
            dk1: "0F172A",
            lt1: "FFFFFF",
            dk2: "1E293B",
            lt2: "F1F5F9",
            accent1: "2563EB",
            accent2: "10B981",
            accent3: "6366F1",
            accent4: "0EA5E9",
            accent5: "F59E0B",
            accent6: "64748B",
            hlink: "2563EB",
            folHlink: "6366F1",
          },
          fonts: {
            majorLatin: "Segoe UI Semibold",
            majorEa: "",
            minorLatin: "Segoe UI",
            minorEa: "",
          },
          masterBg: { kind: "solid", hex: "FFFFFF" },
          layouts: [
            {
              name: "Title Slide",
              placeholderCount: 2,
              placeholders: [{ typeCode: 13, x: 0.65, y: 7.02, w: 0.8, h: 0.25 }],
            },
          ],
        },
      ],
      slides: [
        {
          slideNumber: 1,
          designIndex: 0,
          layoutName: "Title Slide",
          bg: { kind: "solid", hex: "0B1220" },
          marginsX: [0.68],
          marginsTop: [0.52],
          lineWidthsPt: [0.75],
          radii: [8000],
          shadows: [{ blurPt: 12, distPt: 4 }],
          fillHexes: ["2563EB"],
          fontSamples: [{ name: "Segoe UI Semibold", sizePt: 40, colorHex: "FFFFFF" }],
        },
        {
          slideNumber: 4,
          designIndex: 0,
          layoutName: "Content",
          bg: { kind: "solid", hex: "FFFFFF" },
          marginsX: [0.68, 0.68],
          marginsTop: [0.52],
          lineWidthsPt: [0.75],
          radii: [8000],
          shadows: [{ blurPt: 14, distPt: 4 }],
          fillHexes: ["2563EB", "10B981"],
          fontSamples: [
            { name: "Segoe UI Semibold", sizePt: 28, colorHex: "0F172A" },
            { name: "Segoe UI", sizePt: 13, colorHex: "334155" },
          ],
        },
      ],
    },
    { name: "RMS Protected Deck", sourcePath: "/mnt/g/Samples/Protected.pptx" },
  );
  assert.equal(comProfile.profileVersion, 2);
  assert.equal(comProfile.sourceMeta.extractionMethod, "powerpoint-com-design-only");
  assert.equal(comProfile.sourceMeta.templateCompatible, false);
  assert.equal(comProfile.layout.coverDark, true);
  assert.equal(comProfile.layout.contentDark, false);
  assert.equal(comProfile.layout.footerStyle, "left-number");
  assert.equal(comProfile.palette.accent1, "2563EB");
  assert.equal(comProfile.fonts.latinDisplay, "Segoe UI Semibold");

  // 3. Verify .thmx (theme/theme/theme1.xml) and .potx (0-slide template) scanning & extraction
  const workDir = await mkdtemp(join(tmpdir(), "fdai-pptx-thmx-test-"));
  const stateDir = join(workDir, "state");
  const prevStateEnv = process.env.PPTX_STUDIO_STATE_DIR;
  process.env.PPTX_STUDIO_STATE_DIR = stateDir;
  try {
    const sampleThemeXml =
      '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>' +
      '<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" name="OceanTheme">' +
      '<a:themeElements>' +
      '<a:clrScheme name="OceanScheme">' +
      '<a:dk1><a:srgbClr val="0F172A"/></a:dk1>' +
      '<a:lt1><a:srgbClr val="FFFFFF"/></a:lt1>' +
      '<a:dk2><a:srgbClr val="1E293B"/></a:dk2>' +
      '<a:lt2><a:srgbClr val="F8FAFC"/></a:lt2>' +
      '<a:accent1><a:srgbClr val="0284C7"/></a:accent1>' +
      '<a:accent2><a:srgbClr val="14B8A6"/></a:accent2>' +
      '<a:accent3><a:srgbClr val="6366F1"/></a:accent3>' +
      "</a:clrScheme>" +
      '<a:fontScheme name="OceanFonts">' +
      '<a:majorFont><a:latin typeface="Aptos Display"/><a:ea typeface=""/></a:majorFont>' +
      '<a:minorFont><a:latin typeface="Aptos"/><a:ea typeface=""/></a:minorFont>' +
      "</a:fontScheme>" +
      "</a:themeElements></a:theme>";

    const thmxPath = join(workDir, "ocean-theme.thmx");
    await writeFile(
      thmxPath,
      buildZip([
        { name: "theme/theme/theme1.xml", data: sampleThemeXml },
        { name: "theme/themeManager.xml", data: '<?xml version="1.0" encoding="UTF-8"?><a:themeManager xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"/>' },
      ]),
    );

    const scan = await scanReferenceDirectory(workDir);
    assert.equal(scan.total, 1);
    assert.equal(scan.readyCount, 1);
    assert.equal(scan.items[0].fileKind, "thmx");
    assert.equal(scan.items[0].majorFont, "Aptos Display");
    assert.ok(scan.items[0].swatches.includes("0284C7"));

    const thmxProfile = await extractDesignProfileFromFile(thmxPath, { name: "Ocean Theme" });
    assert.equal(thmxProfile.profileVersion, 2);
    assert.equal(thmxProfile.sourceMeta.sourceKind, "thmx");
    assert.equal(thmxProfile.sourceMeta.templateCompatible, false);
    assert.equal(thmxProfile.palette.accent1, "0284C7");
    assert.equal(thmxProfile.fonts.latinDisplay, "Aptos Display");
  } finally {
    if (prevStateEnv === undefined) delete process.env.PPTX_STUDIO_STATE_DIR;
    else process.env.PPTX_STUDIO_STATE_DIR = prevStateEnv;
    await rm(workDir, { recursive: true, force: true });
  }
});

test("Cover slide blipFill background extraction, multi-master coverDark detection, OOXML/HTML rendering, and subfolder scan", async () => {
  const workDir = await mkdtemp(join(tmpdir(), "fdai-pptx-coverbg-test-"));
  const stateDir = join(workDir, "state");
  const prevStateEnv = process.env.PPTX_STUDIO_STATE_DIR;
  process.env.PPTX_STUDIO_STATE_DIR = stateDir;

  try {
    const subDir = join(workDir, "Template");
    await mkdir(subDir, { recursive: true });
    const tinyPng = Buffer.from(
      "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+X2dIAAAAASUVORK5CYII=",
      "base64",
    );

    const lightThemeXml =
      '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>' +
      '<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" name="LightCover">' +
      '<a:themeElements><a:clrScheme name="LightCover">' +
      '<a:dk1><a:srgbClr val="000000"/></a:dk1><a:lt1><a:srgbClr val="FFFFFF"/></a:lt1>' +
      '<a:dk2><a:srgbClr val="0078D4"/></a:dk2><a:lt2><a:srgbClr val="F3F4F6"/></a:lt2>' +
      '<a:accent1><a:srgbClr val="0078D4"/></a:accent1><a:accent2><a:srgbClr val="2A446F"/></a:accent2>' +
      '<a:accent3><a:srgbClr val="49C5B1"/></a:accent3>' +
      '</a:clrScheme><a:fontScheme name="F">' +
      '<a:majorFont><a:latin typeface="Segoe UI Semibold"/><a:ea typeface=""/></a:majorFont>' +
      '<a:minorFont><a:latin typeface="Segoe UI"/><a:ea typeface=""/></a:minorFont>' +
      "</a:fontScheme></a:themeElements></a:theme>";

    const darkThemeXml =
      '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>' +
      '<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" name="DarkBody">' +
      '<a:themeElements><a:clrScheme name="DarkBody">' +
      '<a:dk1><a:srgbClr val="FFFFFF"/></a:dk1><a:lt1><a:srgbClr val="0B1220"/></a:lt1>' +
      '<a:dk2><a:srgbClr val="E2E8F0"/></a:dk2><a:lt2><a:srgbClr val="111827"/></a:lt2>' +
      '<a:accent1><a:srgbClr val="8DC8E8"/></a:accent1><a:accent2><a:srgbClr val="38BDF8"/></a:accent2>' +
      '<a:accent3><a:srgbClr val="34D399"/></a:accent3>' +
      '</a:clrScheme><a:fontScheme name="F">' +
      '<a:majorFont><a:latin typeface="Segoe UI Semibold"/><a:ea typeface=""/></a:majorFont>' +
      '<a:minorFont><a:latin typeface="Segoe UI"/><a:ea typeface=""/></a:minorFont>' +
      "</a:fontScheme></a:themeElements></a:theme>";

    const darkMasterXml =
      '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>' +
      '<p:sldMaster xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">' +
      '<p:cSld><p:bg><p:bgPr><a:solidFill><a:srgbClr val="0B1220"/></a:solidFill><a:effectLst/></p:bgPr></p:bg><p:spTree/></p:cSld>' +
      '<p:clrMap bg1="lt1" tx1="dk1" bg2="lt2" tx2="dk2" accent1="accent1" accent2="accent2" accent3="accent3" accent4="accent4" accent5="accent5" accent6="accent6" hlink="hlink" folHlink="folHlink"/>' +
      "</p:sldMaster>";

    const lightMasterXml =
      '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>' +
      '<p:sldMaster xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">' +
      "<p:cSld><p:spTree/></p:cSld>" +
      '<p:clrMap bg1="lt1" tx1="dk1" bg2="lt2" tx2="dk2" accent1="accent1" accent2="accent2" accent3="accent3" accent4="accent4" accent5="accent5" accent6="accent6" hlink="hlink" folHlink="folHlink"/>' +
      "</p:sldMaster>";

    const darkLayoutXml =
      '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>' +
      '<p:sldLayout xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">' +
      '<p:cSld name="Dark Content"><p:spTree/></p:cSld></p:sldLayout>';

    const coverLayoutXml =
      '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>' +
      '<p:sldLayout xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">' +
      '<p:cSld name="Title Slide - AI 2">' +
      '<p:bg><p:bgPr><a:blipFill><a:blip r:embed="rId2"/><a:stretch><a:fillRect/></a:stretch></a:blipFill><a:effectLst/></p:bgPr></p:bg>' +
      '<p:spTree><p:sp><p:nvSpPr><p:cNvPr id="2" name="Title 1"/><p:cNvSpPr/><p:nvPr><p:ph type="title"/></p:nvPr></p:nvSpPr>' +
      '<p:spPr><a:xfrm><a:off x="584200" y="2302670"/><a:ext cx="4978400" cy="1231106"/></a:xfrm></p:spPr>' +
      '<p:txBody><a:bodyPr/><a:lstStyle><a:lvl1pPr><a:defRPr sz="4000"><a:solidFill><a:schemeClr val="tx1"/></a:solidFill></a:defRPr></a:lvl1pPr></a:lstStyle>' +
      '<a:p><a:r><a:rPr sz="4000"><a:solidFill><a:schemeClr val="tx1"/></a:solidFill></a:rPr><a:t>Title</a:t></a:r></a:p></p:txBody></p:sp></p:spTree>' +
      "</p:cSld></p:sldLayout>";

    const slideEmptyXml =
      '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>' +
      '<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cSld><p:spTree/></p:cSld></p:sld>';

    const rels = (items) =>
      '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>' +
      '<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">' +
      items.map((x) => `<Relationship Id="${x.id}" Type="${x.type}" Target="${x.target}"/>`).join("") +
      "</Relationships>";

    const nestedPptx = join(subDir, "nested-template.pptx");
    await writeFile(
      nestedPptx,
      buildZip([
        { name: "ppt/presentation.xml", data: '<?xml version="1.0" encoding="UTF-8"?><p:presentation xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:sldSz cx="12192000" cy="6858000"/></p:presentation>' },
        { name: "ppt/_rels/presentation.xml.rels", data: rels([]) },
        { name: "ppt/theme/theme1.xml", data: lightThemeXml },
        { name: "ppt/theme/theme2.xml", data: darkThemeXml },
        { name: "ppt/slideMasters/slideMaster1.xml", data: lightMasterXml },
        { name: "ppt/slideMasters/_rels/slideMaster1.xml.rels", data: rels([{ id: "rId1", type: "http://schemas.openxmlformats.org/officeDocument/2006/relationships/theme", target: "../theme/theme1.xml" }]) },
        { name: "ppt/slideMasters/slideMaster2.xml", data: darkMasterXml },
        { name: "ppt/slideMasters/_rels/slideMaster2.xml.rels", data: rels([{ id: "rId1", type: "http://schemas.openxmlformats.org/officeDocument/2006/relationships/theme", target: "../theme/theme2.xml" }]) },
        { name: "ppt/slideLayouts/slideLayout1.xml", data: darkLayoutXml },
        { name: "ppt/slideLayouts/_rels/slideLayout1.xml.rels", data: rels([{ id: "rId1", type: "http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideMaster", target: "../slideMasters/slideMaster2.xml" }]) },
        { name: "ppt/slideLayouts/slideLayout2.xml", data: coverLayoutXml },
        { name: "ppt/slideLayouts/_rels/slideLayout2.xml.rels", data: rels([
          { id: "rId1", type: "http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideMaster", target: "../slideMasters/slideMaster1.xml" },
          { id: "rId2", type: "http://schemas.openxmlformats.org/officeDocument/2006/relationships/image", target: "../media/cover-bg.png" },
        ]) },
        { name: "ppt/slideLayouts/slideLayout3.xml", data: coverLayoutXml },
        { name: "ppt/slideLayouts/_rels/slideLayout3.xml.rels", data: rels([
          { id: "rId1", type: "http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideMaster", target: "../slideMasters/slideMaster1.xml" },
          { id: "rId2", type: "http://schemas.openxmlformats.org/officeDocument/2006/relationships/image", target: "../media/closing-bg.png" },
        ]) },
        { name: "ppt/media/cover-bg.png", data: tinyPng },
        { name: "ppt/media/closing-bg.png", data: tinyPng },
        { name: "ppt/slides/slide1.xml", data: slideEmptyXml },
        { name: "ppt/slides/_rels/slide1.xml.rels", data: rels([{ id: "rId1", type: "http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideLayout", target: "../slideLayouts/slideLayout1.xml" }]) },
        { name: "ppt/slides/slide2.xml", data: slideEmptyXml },
        { name: "ppt/slides/_rels/slide2.xml.rels", data: rels([{ id: "rId1", type: "http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideLayout", target: "../slideLayouts/slideLayout2.xml" }]) },
        { name: "ppt/slides/slide3.xml", data: slideEmptyXml },
        { name: "ppt/slides/_rels/slide3.xml.rels", data: rels([{ id: "rId1", type: "http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideLayout", target: "../slideLayouts/slideLayout1.xml" }]) },
        { name: "ppt/slides/slide4.xml", data: slideEmptyXml },
        { name: "ppt/slides/_rels/slide4.xml.rels", data: rels([{ id: "rId1", type: "http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideLayout", target: "../slideLayouts/slideLayout1.xml" }]) },
        { name: "ppt/slides/slide5.xml", data: slideEmptyXml },
        { name: "ppt/slides/_rels/slide5.xml.rels", data: rels([{ id: "rId1", type: "http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideLayout", target: "../slideLayouts/slideLayout3.xml" }]) },
      ]),
    );

    const scan = await scanReferenceDirectory(workDir);
    assert.equal(scan.total, 1);
    assert.equal(scan.items[0].fileName, "Template/nested-template.pptx");

    const profile = await extractDesignProfileFromFile(nestedPptx, {
      name: "Nested Cover Bg",
      coverSlideNumber: 2,
    });
    assert.equal(profile.layout.coverDark, false);
    assert.equal(profile.layout.contentDark, true);
    assert.equal(profile.layout.useCoverBackgroundImage, true);
    assert.equal(profile.layout.useClosingBackgroundImage, true);
    assert.equal(profile.sourceMeta.coverBackgroundInfo?.sourcePart, "slideLayout2.xml");
    assert.equal(profile.sourceMeta.closingBackgroundInfo?.sourcePart, "slideLayout3.xml");
    assert.equal(profile.text.onLightAccent, "0078D4");
    assert.ok(profile.surfaces.coverBackgroundImage?.dataUrl?.startsWith("data:image/png;base64,"));
    assert.ok(profile.surfaces.closingBackgroundImage?.dataUrl?.startsWith("data:image/png;base64,"));

    const ir = JSON.parse(await readFile(join(STUDIO_ROOT, "samples/fdai-keynote.ir.json"), "utf8"));
    const compiled = await compileDeckInMemory({
      ir,
      themeOverride: profile,
      skipRasterize: false,
      strictPolicy: false,
    });
    assert.ok(compiled.htmlContent.includes("background:url('data:image/png;base64,"));
    assert.ok(compiled.htmlContent.includes('data-name="Cover Brand Logo"'));
    assert.ok(compiled.htmlContent.includes('data-name="Closing Headline"'));
    assert.equal(compiled.htmlContent.includes('data-name="Closing Brand Logo"'), false);
    assert.equal(compiled.htmlContent.includes('data-name="Closing Brand Subtitle"'), false);
    assert.equal(compiled.htmlContent.includes('data-name="Closing Subtitle"'), false);
    const closingIdx = ir.slides.findIndex((s) => s.archetype === "closing");
    assert.ok(closingIdx >= 0);
    assert.equal(compiled.scenes[closingIdx].background?.type, "image");
    assert.equal(compiled.scenes[closingIdx].background?.mediaKey, "closing-bg-image");
    assert.ok(compiled.htmlContent.includes("Microsoft Korea CSU"));
    assert.equal(
      compiled.scenes[0].primitives.some((p) => p.name === "Cover Hairline"),
      false,
      "Minimalist cover must not render decorative hairline bar",
    );

    await saveUserSettings({ activeThemeId: profile.id, pinnedCoverBgThemeId: profile.id });
    const reloadedSettings = await loadUserSettings();
    assert.equal(reloadedSettings.activeThemeId, profile.id);
    assert.equal(reloadedSettings.pinnedCoverBgThemeId, profile.id);

    // Pinned slide-level light cover background preserves light-surface contrast even over a dark theme
    const pinnedIr = structuredClone(ir);
    pinnedIr.slides[0].backgroundImage = {
      dataUrl: profile.surfaces.coverBackgroundImage.dataUrl,
      ext: "png",
      coverDark: false,
      coverTextZone: profile.layout.coverTextZone,
    };
    const pinnedCompiled = await compileDeckInMemory({
      ir: pinnedIr,
      themeOverride: "executive-navy-emerald",
      skipRasterize: true,
      strictPolicy: false,
    });
    assert.equal(pinnedCompiled.scenes[0].dark, false);
    assert.ok(pinnedCompiled.htmlContent.includes("background:url('data:image/png;base64,"));

    const verifyPy = `
import sys, zipfile
with zipfile.ZipFile(sys.argv[1]) as z:
    s1 = z.read("ppt/slides/slide1.xml").decode("utf-8")
    assert "<a:blipFill" in s1, "Slide 1 missing native blipFill background"
    assert "Cover Brand Logo" in s1, "Slide 1 missing top-left brand logo"
    assert "Microsoft Korea CSU" in s1, "Slide 1 missing bottom reference note"
    assert "FDAI" in s1 and "Forward Deployed Agents" in s1
print("COVER_BG_OK")
`;
    const outPptx = join(workDir, "cover-bg-out.pptx");
    await writeFile(outPptx, compiled.buffer);
    const out = execFileSync("python3", ["-c", verifyPy, outPptx], { encoding: "utf8" });
    assert.ok(out.includes("COVER_BG_OK"));
  } finally {
    if (prevStateEnv === undefined) delete process.env.PPTX_STUDIO_STATE_DIR;
    else process.env.PPTX_STUDIO_STATE_DIR = prevStateEnv;
    await rm(workDir, { recursive: true, force: true });
  }
});

test("Multi-screen live-capture cache hydrates SPA preview and /api/captures/refresh enforces loopback-only URLs", async () => {
  const workDir = await mkdtemp(join(tmpdir(), "fdai-pptx-cap-cache-"));
  const prevStateEnv = process.env.PPTX_STUDIO_STATE_DIR;
  process.env.PPTX_STUDIO_STATE_DIR = join(workDir, "state");

  try {
    const tinyPng = Buffer.from(
      "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+ip1sAAAAASUVORK5CYII=",
      "base64",
    );
    const expectedKeys = [
      "console-dashboard",
      "console-live-monitor",
      "console-rules",
      "console-rules-security-advisory",
      "console-ontology-lineage",
      "console-chat-fullscreen",
    ];
    for (const key of expectedKeys) {
      await saveCachedCapture(key, tinyPng, { label: key, path: `/${key}` });
      const loaded = await loadCachedCapture(key);
      assert.ok(loaded?.data?.equals(tinyPng));
    }
    const manifest = await listCachedCaptures();
    for (const key of expectedKeys) {
      assert.equal(manifest[key]?.key, key);
    }

    const ir = JSON.parse(await readFile(join(STUDIO_ROOT, "samples/fdai-keynote.ir.json"), "utf8"));
    const compiled = await compileDeckInMemory({
      ir,
      themeOverride: "copilot-luminous",
      skipRasterize: true,
      strictPolicy: false,
    });
    assert.equal(compiled.consoleCapturedLive, true);
    assert.ok(compiled.htmlContent.includes("data:image/png;base64,iVBORw0KGgo"));

    const server = createStudioServer();
    await new Promise((r) => server.listen(0, "127.0.0.1", r));
    const port = server.address().port;
    try {
      const badResp = await fetch(`http://127.0.0.1:${port}/api/captures/refresh`, {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ consoleBaseUrl: "https://example.com" }),
      });
      assert.equal(badResp.status, 400);
      const badData = await badResp.json();
      assert.equal(badData.ok, false);
    } finally {
      await new Promise((r) => server.close(r));
    }
  } finally {
    if (prevStateEnv === undefined) delete process.env.PPTX_STUDIO_STATE_DIR;
    else process.env.PPTX_STUDIO_STATE_DIR = prevStateEnv;
    await rm(workDir, { recursive: true, force: true });
  }
});

test("chapter-morph to bento-kpi preserves OOXML p159:morph, !!morph-pill naming, grouped cards, and shadows", async () => {
  const workDir = await mkdtemp(join(tmpdir(), "fdai-pptx-morph-test-"));
  try {
    const morphIr = {
      schemaVersion: "2.0",
      theme: "copilot-luminous",
      meta: { title: "Morph Regression", author: "FDAI", subject: "Morph Check" },
      assets: [],
      slides: [
        {
          id: "m1",
          archetype: "chapter-morph",
          transition: "fade",
          eyebrow: "01 STRUCTURE",
          title: "Morph Source",
          subtitle: "Chapter lead",
          footer: "Test",
          speakerNotes: "Morph source slide notes for regression verification.",
        },
        {
          id: "m2",
          archetype: "bento-kpi",
          transition: "morph",
          eyebrow: "01 STRUCTURE",
          title: "Morph Target",
          subtitle: "Bento cards",
          cards: [
            { kicker: "A", metric: "15", title: "Card One", body: "Body one", accentSlot: 1 },
            { kicker: "B", metric: "7", title: "Card Two", body: "Body two", accentSlot: 2 },
            { kicker: "C", metric: "3", title: "Card Three", body: "Body three", accentSlot: 3 },
          ],
          footer: "Test",
          speakerNotes: "Morph target slide notes for regression verification.",
        },
      ],
    };
    const compiled = await compileDeckInMemory({
      ir: morphIr,
      skipRasterize: false,
      strictPolicy: false,
    });
    assert.equal(compiled.stats.morphSlides, 1);
    const outPptx = join(workDir, "morph.pptx");
    await writeFile(outPptx, compiled.buffer);
    const verifyPy = `
import sys, zipfile
with zipfile.ZipFile(sys.argv[1]) as z:
    s2 = z.read("ppt/slides/slide2.xml").decode("utf-8")
    assert "p159:morph" in s2, "Missing p159:morph"
    assert "!!morph-pill" in s2, "Missing !!morph-pill naming"
    assert "<p:grpSp>" in s2, "Missing grouped Bento cards"
    assert "outerShdw" in s2, "Missing soft card shadow"
print("MORPH_OK")
`;
    const out = execFileSync("python3", ["-c", verifyPy, outPptx], { encoding: "utf8" });
    assert.ok(out.includes("MORPH_OK"));

    // Verify slide.motionOverrides (disabled & zoom-in override) maintains OOXML + HTML parity
    const overrideIr = structuredClone(morphIr);
    overrideIr.slides[0].motionOverrides = { disabled: true };
    overrideIr.slides[1].motionOverrides = {
      byName: {
        "Bento Headline": { preset: "zoom-in", delayMs: 200, durMs: 380 },
      },
    };
    const overrideCompiled = await compileDeckInMemory({
      ir: overrideIr,
      skipRasterize: false,
      strictPolicy: false,
    });
    const outOverridePptx = join(workDir, "motion-override.pptx");
    await writeFile(outOverridePptx, overrideCompiled.buffer);
    const verifyOverridePy = `
import sys, zipfile
with zipfile.ZipFile(sys.argv[1]) as z:
    s1 = z.read("ppt/slides/slide1.xml").decode("utf-8")
    s2 = z.read("ppt/slides/slide2.xml").decode("utf-8")
    assert "<p:timing>" not in s1, "Slide 1 motionOverrides.disabled should omit OOXML timing"
    assert "<p:animScale>" in s2, "Slide 2 zoom-in override should emit OOXML animScale"
print("MOTION_OVERRIDE_OK")
`;
    const overrideOut = execFileSync("python3", ["-c", verifyOverridePy, outOverridePptx], { encoding: "utf8" });
    assert.ok(overrideOut.includes("MOTION_OVERRIDE_OK"));
    assert.ok(overrideCompiled.htmlContent.includes('data-anim-preset="zoom-in"'));
  } finally {
    await rm(workDir, { recursive: true, force: true });
  }
});

test("normalizeSvgForPowerPoint strips feDropShadow filters while preserving GaussianBlur", () => {
  const input = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100">
    <defs>
      <filter id="drop"><feDropShadow dx="0" dy="2" stdDeviation="3"/></filter>
      <filter id="glow"><feGaussianBlur stdDeviation="4"/></filter>
    </defs>
    <g filter="url(#drop)"><rect width="40" height="40"/></g>
    <circle cx="50" cy="50" r="20" filter="url(#glow)"/>
  </svg>`;
  const out = normalizeSvgForPowerPoint(input);
  assert.ok(!out.includes("<feDropShadow"));
  assert.ok(!out.includes('filter="url(#drop)"'));
  assert.ok(out.includes("<feGaussianBlur"));
  assert.ok(out.includes('filter="url(#glow)"'));
  assert.ok(out.includes('<rect width="40" height="40"/>'));
});

test("emitPrimitiveXml emits native <p:cxnSp> straight and <a:custGeom> elbow connectors and icon-registry resolves official icons", async () => {
  const { emitPrimitiveXml } = await import("../src/ooxml/primitives.mjs");
  const { parseIconRef, resolveOfficialIconPath } = await import("../src/assets/icon-registry.mjs");
  let nextIdVal = 10;
  const ctx = { nextId: () => nextIdVal++, registerAnim: () => {}, addMedia: () => ({}) };

  const straightXml = emitPrimitiveXml(
    { kind: "connector", name: "Straight Arrow", points: [[2, 3], [5, 3]], color: "0284C7", dash: "sysDash", tailEnd: "triangle" },
    ctx,
    {},
  );
  assert.ok(straightXml.includes("<p:cxnSp>"));
  assert.ok(straightXml.includes('prst="straightConnector1"'));
  assert.ok(straightXml.includes('<a:prstDash val="sysDash"/>'));
  assert.ok(straightXml.includes('<a:tailEnd type="triangle"'));

  const elbowXml = emitPrimitiveXml(
    { kind: "connector", name: "Elbow Arrow", points: [[1, 1], [3, 1], [3, 4]], color: "334155", headEnd: "triangle", tailEnd: "triangle" },
    ctx,
    {},
  );
  assert.ok(elbowXml.includes("<a:custGeom>"));
  assert.ok(elbowXml.includes("<a:moveTo>"));
  assert.ok(elbowXml.includes("<a:lnTo>"));
  assert.ok(elbowXml.includes('<a:headEnd type="triangle"'));

  assert.equal(parseIconRef("azure:postgresql")?.normalized, "azure:postgresql");
  assert.equal(parseIconRef("k8s:deploy")?.normalized, "k8s:deploy");
  assert.equal(parseIconRef("../etc/passwd"), null);
  assert.ok(resolveOfficialIconPath("azure:container-apps")?.endsWith("container-apps.svg"));
  assert.ok(resolveOfficialIconPath("k8s:cronjob")?.endsWith("cronjob.svg"));
});
