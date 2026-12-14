/** Persistent local multi-deck store with atomic writes, revision checks, and safe .pptx import. */
import { randomUUID } from "node:crypto";
import { lstat, mkdir, readdir, readFile, realpath, rename, unlink, writeFile } from "node:fs/promises";
import { dirname, join, resolve, sep } from "node:path";
import { fileURLToPath } from "node:url";
import { getUserStateDir } from "./reference-library.mjs";
import { openPptxArchiveFromBufferSync } from "./pptx-reader.mjs";
import { extractStylePackFromPptxBuffer } from "./style-extractor.mjs";
import { registerCustomTheme } from "./themes.mjs";

const STUDIO_ROOT = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const SAMPLES_ROOT = resolve(STUDIO_ROOT, "samples");

export const SAMPLE_DECK_ID = "sample-fdai-keynote";
const DECK_ID_RE = /^[a-z0-9][a-z0-9_-]{0,63}$/;
const MAX_IMPORT_ZIP_ENTRIES = 2000;
const MAX_IMPORT_XML_BYTES = 16 * 1024 * 1024;
const MAX_IMPORT_SLIDES = 80;

export class DeckStoreError extends Error {
  constructor(message, statusCode = 400, code = "BAD_REQUEST") {
    super(message);
    this.name = "DeckStoreError";
    this.statusCode = statusCode;
    this.code = code;
  }
}

export function getDecksDir() {
  return join(getUserStateDir(), "decks");
}

export function isSampleDeckId(id) {
  return typeof id === "string" && id.startsWith("sample-");
}

export function assertValidDeckId(id) {
  const val = String(id ?? "").trim();
  if (!DECK_ID_RE.test(val)) {
    throw new DeckStoreError(
      "Invalid deck ID. Must match /^[a-z0-9][a-z0-9_-]{0,63}$/.",
      400,
      "INVALID_DECK_ID",
    );
  }
  return val;
}

export function slugifyDeckTitle(title) {
  const base = String(title ?? "")
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, "-")
    .replace(/^-+|-+$/g, "")
    .slice(0, 40);
  const safeBase = !base || base.startsWith("sample-") ? "deck" : base;
  const suffix = randomUUID().slice(0, 8);
  return `${safeBase}-${suffix}`;
}

async function ensureDecksDirSafe() {
  const dir = getDecksDir();
  await mkdir(dir, { recursive: true });
  const dirStat = await lstat(dir);
  if (dirStat.isSymbolicLink() || !dirStat.isDirectory()) {
    throw new DeckStoreError("Decks storage directory is invalid.", 500, "INVALID_STORAGE_DIR");
  }
  return await realpath(dir);
}

async function resolveSafeDeckPath(id) {
  const cleanId = assertValidDeckId(id);
  const realDir = await ensureDecksDirSafe();
  const candidate = resolve(realDir, `${cleanId}.json`);
  if (!candidate.startsWith(realDir + sep)) {
    throw new DeckStoreError("Deck path escapes storage directory.", 403, "FORBIDDEN_PATH");
  }
  try {
    const st = await lstat(candidate);
    if (st.isSymbolicLink()) {
      throw new DeckStoreError("Symlink deck files are forbidden.", 403, "FORBIDDEN_SYMLINK");
    }
  } catch (err) {
    if (err instanceof DeckStoreError) throw err;
    if (err?.code !== "ENOENT") throw err;
  }
  return candidate;
}

async function atomicWriteJson(targetPath, data) {
  const tmpPath = `${targetPath}.${process.pid}.${randomUUID()}.tmp`;
  const payload = JSON.stringify(data, null, 2);
  try {
    await writeFile(tmpPath, payload, { encoding: "utf8", flag: "wx" });
    await rename(tmpPath, targetPath);
  } catch (err) {
    await unlink(tmpPath).catch(() => {});
    throw err;
  }
}

function plainTitleText(title) {
  if (typeof title === "string") return title;
  if (Array.isArray(title)) {
    return title.map((seg) => (typeof seg === "string" ? seg : seg?.text ?? "")).join("");
  }
  return "";
}

function summarizeDeck(record) {
  const ir = record.ir ?? {};
  const slides = Array.isArray(ir.slides) ? ir.slides : [];
  const first = slides[0] ?? {};
  return {
    id: record.id,
    title: String(ir.meta?.title ?? record.title ?? "Untitled Deck"),
    subject: String(ir.meta?.subject ?? ""),
    author: String(ir.meta?.author ?? ""),
    theme: String(ir.theme ?? "copilot-luminous"),
    slideCount: slides.length,
    isSample: Boolean(record.isSample),
    revision: Number(record.revision ?? 1),
    createdAt: record.createdAt ?? null,
    updatedAt: record.updatedAt ?? null,
    coverTitle: plainTitleText(first.title) || String(ir.meta?.title ?? "Untitled Deck"),
    coverSubtitle: String(first.subtitle ?? first.brandSubtitle ?? ""),
    coverArchetype: String(first.archetype ?? "cover"),
  };
}

export function buildStarterIr({ title = "새 프레젠테이션", theme = "copilot-luminous", template = "blank" } = {}) {
  const cleanTitle = String(title || "새 프레젠테이션").trim();
  if (template === "keynote-starter") {
    return {
      schemaVersion: "2.0",
      theme,
      meta: {
        title: cleanTitle,
        author: "FDAI Presentation Author",
        subject: "Keynote Presentation",
      },
      assets: [],
      slides: [
        {
          id: "cover",
          archetype: "cover",
          transition: "fade",
          title: cleanTitle,
          brandSubtitle: "KEYNOTE BRIEFING",
          subtitle: "핵심 메시지와 실행 전략을 한눈에 전달합니다",
          coverNote: "",
          speakerNotes: "발표 도입부 핵심 메시지를 정리하세요.",
        },
        {
          id: "vision-statement",
          archetype: "dark-statement",
          transition: "fade",
          title: "우리가 해결하려는 핵심 과제",
          cardTitle: "현재의 병목에서 새로운 운영 표준으로",
          cardBody: "분산된 의사결정과 수동 점검을 통합해 더 빠르고 신뢰할 수 있는 결과를 만듭니다.",
          pillars: ["가시성 통합", "결정론적 자동화", "검증된 안전장치", "지속적 최적화"],
          pillText: "핵심 전략 방향",
          footer: `${cleanTitle} | Overview`,
          speakerNotes: "문제 정의와 해결 방향을 설명하세요.",
        },
        {
          id: "key-metrics",
          archetype: "bento-kpi",
          transition: "fade",
          eyebrow: "01 KEY METRICS",
          title: [{ text: "핵심 성과 지표와 " }, { text: "기대 효과", accent: true }],
          kpis: [
            { value: "3x", label: "처리 속도 개선", detail: "반복 작업 자동화 기준" },
            { value: "99.9%", label: "목표 가용성", detail: "표준 SLO 목표" },
            { value: "24/7", label: "상시 모니터링", detail: "실시간 상태 감지" },
          ],
          cards: [
            { title: "운영 효율화", body: "반복 점검과 보고서 작성을 자동화해 핵심 업무에 집중합니다." },
            { title: "위험 사전 차단", body: "변경 전 영향도 분석과 정책 검증으로 장애를 예방합니다." },
          ],
          footer: `${cleanTitle} | Metrics`,
          speakerNotes: "정량 지표와 근거를 공유하세요.",
        },
        {
          id: "closing",
          archetype: "closing",
          transition: "fade",
          title: "감사합니다",
          subtitle: "질의응답 및 다음 단계 논의",
          footer: cleanTitle,
          speakerNotes: "마무리 인사와 Q&A를 진행하세요.",
        },
      ],
    };
  }

  return {
    schemaVersion: "2.0",
    theme,
    meta: {
      title: cleanTitle,
      author: "FDAI Presentation Author",
      subject: "",
    },
    assets: [],
    slides: [
      {
        id: "cover",
        archetype: "cover",
        transition: "fade",
        title: cleanTitle,
        brandSubtitle: "",
        subtitle: "부제를 입력하세요",
        coverNote: "",
        speakerNotes: "",
      },
      {
        id: "slide-2",
        archetype: "dark-statement",
        transition: "fade",
        title: "핵심 메시지를 입력하세요",
        cardTitle: "주요 포인트",
        cardBody: "슬라이드 본문 설명을 입력하세요.",
        pillars: ["항목 1", "항목 2", "항목 3"],
        pillText: "SECTION 01",
        footer: cleanTitle,
        speakerNotes: "",
      },
    ],
  };
}

async function loadBuiltInSampleDeck() {
  const [irRaw, factsRaw] = await Promise.all([
    readFile(join(SAMPLES_ROOT, "fdai-keynote.ir.json"), "utf8"),
    readFile(join(SAMPLES_ROOT, "fdai-keynote.facts.json"), "utf8"),
  ]);
  const ir = JSON.parse(irRaw);
  const facts = JSON.parse(factsRaw);
  return {
    id: SAMPLE_DECK_ID,
    isSample: true,
    revision: 1,
    createdAt: "2026-01-01T00:00:00.000Z",
    updatedAt: "2026-01-01T00:00:00.000Z",
    ir,
    facts,
    settings: {},
  };
}

export async function listDecks() {
  const sample = await loadBuiltInSampleDeck();
  const realDir = await ensureDecksDirSafe();
  const entries = await readdir(realDir);
  const userDecks = [];

  for (const name of entries) {
    if (!name.endsWith(".json")) continue;
    const id = name.slice(0, -5);
    if (!DECK_ID_RE.test(id) || isSampleDeckId(id)) continue;
    const full = resolve(realDir, name);
    try {
      const st = await lstat(full);
      if (st.isSymbolicLink() || !st.isFile()) continue;
      const parsed = JSON.parse(await readFile(full, "utf8"));
      if (parsed && parsed.ir && Array.isArray(parsed.ir.slides)) {
        userDecks.push(summarizeDeck({ ...parsed, id, isSample: false }));
      }
    } catch {
      // Skip unreadable/corrupt entries
    }
  }

  userDecks.sort((a, b) => String(b.updatedAt ?? "").localeCompare(String(a.updatedAt ?? "")));
  return [summarizeDeck(sample), ...userDecks];
}

export async function getDeck(id) {
  const cleanId = assertValidDeckId(id);
  if (cleanId === SAMPLE_DECK_ID) {
    return await loadBuiltInSampleDeck();
  }
  const target = await resolveSafeDeckPath(cleanId);
  try {
    const parsed = JSON.parse(await readFile(target, "utf8"));
    return {
      id: cleanId,
      isSample: false,
      revision: Number(parsed.revision ?? 1),
      createdAt: parsed.createdAt ?? null,
      updatedAt: parsed.updatedAt ?? null,
      ir: parsed.ir,
      facts: parsed.facts ?? null,
      settings: parsed.settings ?? {},
    };
  } catch (err) {
    if (err?.code === "ENOENT") {
      throw new DeckStoreError(`Deck '${cleanId}' not found.`, 404, "NOT_FOUND");
    }
    throw err;
  }
}

export async function createDeck({
  title,
  theme = "copilot-luminous",
  template = "blank",
  sourceDeckId = null,
  ir = null,
  facts = null,
  settings = {},
} = {}) {
  let finalIr;
  let finalFacts = facts;
  let finalSettings = settings && typeof settings === "object" ? { ...settings } : {};

  if (sourceDeckId) {
    const source = await getDeck(sourceDeckId);
    finalIr = structuredClone(source.ir);
    finalFacts = finalFacts ?? (source.facts ? structuredClone(source.facts) : null);
    finalSettings = { ...(source.settings ?? {}), ...finalSettings };
    if (title) {
      finalIr.meta = { ...(finalIr.meta ?? {}), title: String(title).trim() };
    } else if (finalIr.meta?.title) {
      finalIr.meta = { ...finalIr.meta, title: `${finalIr.meta.title} (복사본)` };
    }
  } else if (ir && Array.isArray(ir.slides)) {
    finalIr = structuredClone(ir);
    if (title) {
      finalIr.meta = { ...(finalIr.meta ?? {}), title: String(title).trim() };
    }
  } else {
    finalIr = buildStarterIr({ title: title || "새 프레젠테이션", theme, template });
  }

  const deckTitle = String(finalIr.meta?.title ?? title ?? "새 프레젠테이션").trim() || "새 프레젠테이션";
  finalIr.meta = { ...(finalIr.meta ?? {}), title: deckTitle };

  const id = slugifyDeckTitle(deckTitle);
  const target = await resolveSafeDeckPath(id);
  const now = new Date().toISOString();
  const record = {
    id,
    isSample: false,
    revision: 1,
    createdAt: now,
    updatedAt: now,
    ir: finalIr,
    facts: finalFacts,
    settings: finalSettings,
  };
  await atomicWriteJson(target, record);
  return { ...record, summary: summarizeDeck(record) };
}

export async function saveDeck(id, { ir, facts, title, settings, expectedRevision } = {}) {
  const cleanId = assertValidDeckId(id);
  if (isSampleDeckId(cleanId)) {
    throw new DeckStoreError(
      "Built-in sample decks are read-only. Duplicate to create an editable user deck.",
      403,
      "SAMPLE_READ_ONLY",
    );
  }
  const target = await resolveSafeDeckPath(cleanId);
  const current = await getDeck(cleanId);

  if (expectedRevision !== undefined && expectedRevision !== null && Number(expectedRevision) !== current.revision) {
    throw new DeckStoreError(
      `Revision conflict: expected ${expectedRevision}, current is ${current.revision}.`,
      409,
      "REVISION_CONFLICT",
    );
  }

  const nextIr = ir && Array.isArray(ir.slides) ? structuredClone(ir) : current.ir;
  if (typeof title === "string" && title.trim()) {
    nextIr.meta = { ...(nextIr.meta ?? {}), title: title.trim() };
  }
  const now = new Date().toISOString();
  const updated = {
    id: cleanId,
    isSample: false,
    revision: current.revision + 1,
    createdAt: current.createdAt ?? now,
    updatedAt: now,
    ir: nextIr,
    facts: facts !== undefined ? facts : current.facts,
    settings: settings !== undefined ? { ...(current.settings ?? {}), ...settings } : current.settings,
  };
  await atomicWriteJson(target, updated);
  return { ...updated, summary: summarizeDeck(updated) };
}

export async function renameDeck(id, newTitle) {
  const cleanTitle = String(newTitle ?? "").trim();
  if (!cleanTitle) {
    throw new DeckStoreError("Deck title is required.", 400, "INVALID_TITLE");
  }
  return await saveDeck(id, { title: cleanTitle });
}

export async function duplicateDeck(id, { title } = {}) {
  return await createDeck({ sourceDeckId: id, title });
}

export async function deleteDeck(id) {
  const cleanId = assertValidDeckId(id);
  if (isSampleDeckId(cleanId)) {
    throw new DeckStoreError("Built-in sample decks cannot be deleted.", 403, "SAMPLE_READ_ONLY");
  }
  const target = await resolveSafeDeckPath(cleanId);
  try {
    await unlink(target);
  } catch (err) {
    if (err?.code === "ENOENT") {
      throw new DeckStoreError(`Deck '${cleanId}' not found.`, 404, "NOT_FOUND");
    }
    throw err;
  }
  return { ok: true, id: cleanId };
}

function decodeXmlEntities(str) {
  return String(str ?? "")
    .replaceAll("&amp;", "&")
    .replaceAll("&lt;", "<")
    .replaceAll("&gt;", ">")
    .replaceAll("&quot;", '"')
    .replaceAll("&apos;", "'");
}

function extractSlideParagraphsFromXml(xml) {
  const paragraphs = [];
  const pMatches = xml.match(/<a:p\b[\s\S]*?<\/a:p>/g) ?? [];
  for (const pXml of pMatches) {
    const texts = [];
    const tRegex = /<a:t\b[^>]*>([\s\S]*?)<\/a:t>/g;
    let m;
    while ((m = tRegex.exec(pXml)) !== null) {
      const piece = decodeXmlEntities(m[1]).trim();
      if (piece) texts.push(piece);
    }
    const joined = texts.join(" ").replace(/\s+/g, " ").trim();
    if (joined) paragraphs.push(joined);
  }
  return paragraphs;
}

export async function importDeckFromPptxBuffer(buf, { fileName = "Imported Deck.pptx" } = {}) {
  if (!Buffer.isBuffer(buf) || buf.length < 22) {
    throw new DeckStoreError("Invalid or empty .pptx file.", 400, "INVALID_PPTX");
  }
  // Reject OLE2 encrypted/protected files
  if (buf[0] === 0xd0 && buf[1] === 0xcf && buf[2] === 0x11 && buf[3] === 0xe0) {
    throw new DeckStoreError(
      "This .pptx file is encrypted/IRM-protected (OLE2 container) and cannot be imported directly.",
      400,
      "PROTECTED_PPTX",
    );
  }

  let archive;
  try {
    archive = openPptxArchiveFromBufferSync(buf);
  } catch (err) {
    throw new DeckStoreError(`Failed to parse .pptx ZIP archive: ${err.message}`, 400, "INVALID_ZIP");
  }

  const entryNames = archive.names ?? [];
  if (entryNames.length > MAX_IMPORT_ZIP_ENTRIES) {
    throw new DeckStoreError(
      `PPTX archive exceeds maximum entry limit (${MAX_IMPORT_ZIP_ENTRIES}).`,
      400,
      "ZIP_LIMIT_EXCEEDED",
    );
  }

  const cleanName = String(fileName || "Imported Deck")
    .replace(/\.(pptx|potx)$/i, "")
    .trim() || "Imported Deck";

  let stylePack = null;
  const warnings = [];
  try {
    stylePack = extractStylePackFromPptxBuffer(buf, { name: cleanName });
    registerCustomTheme(stylePack);
  } catch (err) {
    warnings.push(`Style extraction fallback: ${err.message}`);
  }

  const slideFiles = entryNames
    .filter((n) => /^ppt\/slides\/slide(\d+)\.xml$/i.test(n))
    .sort((a, b) => {
      const na = Number(a.match(/slide(\d+)\.xml/i)?.[1] ?? 0);
      const nb = Number(b.match(/slide(\d+)\.xml/i)?.[1] ?? 0);
      return na - nb;
    });

  if (slideFiles.length === 0) {
    throw new DeckStoreError("No slides found inside the .pptx archive.", 400, "NO_SLIDES");
  }

  let totalXmlBytes = 0;
  const slides = [];
  const limitedFiles = slideFiles.slice(0, MAX_IMPORT_SLIDES);
  if (slideFiles.length > MAX_IMPORT_SLIDES) {
    warnings.push(`Imported first ${MAX_IMPORT_SLIDES} of ${slideFiles.length} slides.`);
  }

  for (let i = 0; i < limitedFiles.length; i++) {
    const xml = await archive.readText(limitedFiles[i]);
    if (!xml) continue;
    totalXmlBytes += Buffer.byteLength(xml, "utf8");
    if (totalXmlBytes > MAX_IMPORT_XML_BYTES) {
      warnings.push("Decompressed XML budget reached; remaining slides were skipped.");
      break;
    }
    const paras = extractSlideParagraphsFromXml(xml);
    const title = paras[0] || `슬라이드 ${i + 1}`;
    const rest = paras.slice(1);
    if (i === 0) {
      slides.push({
        id: "cover",
        archetype: "cover",
        transition: "fade",
        title,
        brandSubtitle: rest[0] && rest.length > 1 ? rest[0] : "",
        subtitle: rest.length > 1 ? rest.slice(1, 3).join("\n") : (rest[0] ?? ""),
        coverNote: rest.length > 3 ? rest[3] : "",
        speakerNotes: "",
      });
    } else if (i === limitedFiles.length - 1 && paras.length <= 3) {
      slides.push({
        id: `slide-${i + 1}`,
        archetype: "closing",
        transition: "fade",
        title,
        subtitle: rest.join("\n"),
        footer: cleanName,
        speakerNotes: "",
      });
    } else {
      slides.push({
        id: `slide-${i + 1}`,
        archetype: "dark-statement",
        transition: "fade",
        title,
        cardTitle: rest[0] ?? title,
        cardBody: rest.slice(1, 4).join("\n") || "가져온 슬라이드 내용을 편집하세요.",
        pillars: rest.slice(4, 8),
        pillText: `SLIDE ${String(i + 1).padStart(2, "0")}`,
        footer: cleanName,
        speakerNotes: "",
      });
    }
  }

  warnings.push("텍스트와 테마 토큰을 편집 가능한 IR로 가져왔습니다. 복잡한 도형/차트/애니메이션은 단순화될 수 있습니다.");

  const ir = {
    schemaVersion: "2.0",
    theme: stylePack?.id ?? "copilot-luminous",
    meta: {
      title: cleanName,
      author: "Imported from PPTX",
      subject: "",
    },
    assets: [],
    slides,
  };

  const deck = await createDeck({ title: cleanName, ir });
  return {
    deck,
    stylePack,
    importReport: {
      totalSourceSlides: slideFiles.length,
      slidesImported: slides.length,
      warnings,
    },
  };
}
