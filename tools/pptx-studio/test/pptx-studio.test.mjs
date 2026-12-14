/** Unit and OOXML package integrity tests for @fdai/pptx-studio. */
import assert from "node:assert/strict";
import { mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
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
  normalizeLocalPath,
  scanReferenceDirectory,
} from "../src/reference-library.mjs";
import { buildDeckFromFiles, DEFAULT_POLICY_PATH } from "../src/cli.mjs";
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
  assert.equal(okReport.slides.length, 6);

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

    assert.equal(res.stats.slides, 6);
    assert.ok(res.stats.totalGroups >= 18, `expected grouped cards/tiles, got ${res.stats.totalGroups}`);
    assert.ok(res.stats.totalSvgs >= 16, `expected vector svgBlips, got ${res.stats.totalSvgs}`);
    assert.equal(res.stats.morphSlides, 1);
    assert.ok(res.stats.animatedSlides >= 5);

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
    # Verify Morph on slide 3, svgBlip on slide 5, grpSp on slide 3, notes on all 6 slides
    s3 = z.read("ppt/slides/slide3.xml").decode("utf-8")
    assert "p159:morph" in s3, "Slide 3 missing p159:morph"
    assert "!!morph-pill" in s3, "Slide 3 missing Morph object naming"
    assert "<p:grpSp>" in s3, "Slide 3 missing grouped Bento cards"
    assert "outerShdw" in s3, "Slide 3 missing soft card shadow"
    s4 = z.read("ppt/slides/slide4.xml").decode("utf-8")
    assert 'blurRad="317500"' in s4, "Slide 4 missing 25pt floating UI shadow"
    assert 'prst="roundRect"' in s4, "Slide 4 missing roundRect image masking"
    s5 = z.read("ppt/slides/slide5.xml").decode("utf-8")
    assert "asvg:svgBlip" in s5, "Slide 5 missing lossless SVG vector blip"
    for i in range(1, 7):
        np = f"ppt/notesSlides/notesSlide{i}.xml"
        assert np in names, f"Missing speaker notes on slide {i}"
        assert len(z.read(np)) > 400, f"Empty speaker notes on slide {i}"
    # Verify all slide relationship targets exist inside the archive
    for i in range(1, 7):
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
    assert.ok(html.includes('data-slide="6"'));

    // Verify zero-dep PPTX Style Pack extractor on the freshly generated .pptx
    const pptxBuf = await readFile(outPptx);
    const extracted = extractStylePackFromPptxBuffer(pptxBuf, { name: "Extracted Keynote" });
    assert.ok(extracted.id.startsWith("imported-"));
    assert.ok(extracted.palette.accent1.length === 6);
    assert.equal(extracted.sourceMeta.sampledSlides, 6);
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
    assert.equal(boot.ir.slides.length, 6);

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
    assert.equal(readyItem.slideCount, 6);
    assert.ok(readyItem.swatches.length >= 4);

    // 3. Random-Access DesignProfile v2 extraction from disk
    const profile = await extractDesignProfileFromFile(refPptx, { name: "Reference Keynote" });
    assert.equal(profile.profileVersion, 2);
    assert.equal(profile.sourceMeta.totalSlides, 6);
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
      assert.equal(modeBRes.stats.slides, 6);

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
    for i in range(1, 7):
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
