/** Unit and OOXML package integrity tests for @fdai/pptx-studio. */
import assert from "node:assert/strict";
import { mkdtemp, readFile, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { execFileSync } from "node:child_process";
import { runFactCheck } from "../src/fact-check.mjs";
import { formatPolicyPromptBlock, runCopyGuard } from "../src/copy-guard.mjs";
import { extractStylePackFromPptxBuffer } from "../src/style-extractor.mjs";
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
