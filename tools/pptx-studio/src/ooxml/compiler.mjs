/** Compile normalized Slide Scenes (built from Slide IR v2) into a complete OOXML .pptx ZIP buffer. */
import { buildZip } from "../zip-writer.mjs";
import {
  appPropsXml,
  contentTypesXml,
  corePropsXml,
  notesMasterRelsXml,
  notesMasterXml,
  notesSlideRelsXml,
  notesSlideXml,
  presPropsXml,
  presentationRelsXml,
  presentationXml,
  rootRelsXml,
  slideLayoutRelsXml,
  slideLayoutXml,
  slideMasterRelsXml,
  slideMasterXml,
  tableStylesXml,
  themeXml,
  viewPropsXml,
} from "./boilerplate.mjs";
import { resolveSlideDimensions } from "./aspect-ratios.mjs";
import { buildChartXml, buildEmbeddedChartXlsx, chartRelsXml } from "./charts.mjs";
import { collectCommentAuthors, commentAuthorsXml, slideCommentsXml } from "./comments.mjs";
import { resolveFontEmbedOptions } from "./font-fallback.mjs";
import { emitPrimitiveXml, slideBackgroundXml } from "./primitives.mjs";
import { timingXml, transitionXml } from "./motion.mjs";

const XML_DECL = '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>';

/**
 * Compile scenes + theme + resolved media buffers into a valid PowerPoint .pptx Buffer.
 * @param {{ meta?: object, theme: object, scenes: Array<object>, mediaRegistry: Map<string, { ext: string, data: Buffer }> }} input
 * @returns {{ buffer: Buffer, stats: object }}
 */
export function compilePptx({ meta, theme, scenes, mediaRegistry }) {
  const entries = [];
  const slideCount = scenes.length;
  const hasNotes = true;
  const mediaExtensions = new Set();
  const mediaFilenameByKey = new Map();
  let mediaCounter = 1;

  function ensureMediaFile(key) {
    if (!key) return null;
    if (mediaFilenameByKey.has(key)) {
      return mediaFilenameByKey.get(key);
    }
    const item = mediaRegistry.get(key);
    if (!item) {
      throw new Error(`Missing resolved media asset in registry: ${key}`);
    }
    const ext = item.ext.toLowerCase().replace(/^\./, "");
    const fileName = `media${mediaCounter++}.${ext}`;
    mediaExtensions.add(ext);
    mediaFilenameByKey.set(key, fileName);
    entries.push({ name: `ppt/media/${fileName}`, data: item.data });
    return fileName;
  }

  const dims = resolveSlideDimensions(meta?.aspectRatio ?? "16:9");
  const fontOpts = resolveFontEmbedOptions(meta);
  let totalShapes = 0;
  let totalGroups = 0;
  let totalConnectors = 0;
  let totalSvgs = 0;
  let totalTables = 0;
  let totalCharts = 0;
  let totalComments = 0;
  let morphSlides = 0;
  let animatedSlides = 0;
  let hiddenSlides = 0;
  let chartCounter = 0;
  const commentAuthors = collectCommentAuthors(scenes);
  const commentSlideNums = [];

  for (let idx = 0; idx < slideCount; idx += 1) {
    const scene = scenes[idx];
    const slideNumber = idx + 1;
    if (scene.hidden === true) hiddenSlides += 1;
    let shapeIdCounter = 2;
    let relIdCounter = 1;

    const slideRels = [];
    const relForLayout = `rId${relIdCounter++}`;
    slideRels.push(
      `<Relationship Id="${relForLayout}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideLayout" Target="../slideLayouts/slideLayout1.xml"/>`,
    );
    if (hasNotes) {
      const relForNotes = `rId${relIdCounter++}`;
      slideRels.push(
        `<Relationship Id="${relForNotes}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/notesSlide" Target="../notesSlides/notesSlide${slideNumber}.xml"/>`,
      );
    }

    const slideRelByFile = new Map();
    const animItems = [];

    const ctx = {
      nextId() {
        return shapeIdCounter++;
      },
      registerAnim(spid, spec) {
        animItems.push({
          spid,
          preset: typeof spec === "string" ? spec : (spec.preset ?? "fade-glide"),
          delayMs: typeof spec === "object" ? spec.delayMs : 120,
          durMs: typeof spec === "object" ? spec.durMs : 450,
          trigger: typeof spec === "object" ? spec.trigger : undefined,
          path: typeof spec === "object" ? spec.path : undefined,
        });
      },
      addHyperlink(url) {
        const safeUrl = String(url ?? "").trim();
        if (!safeUrl) return null;
        const rid = `rId${relIdCounter++}`;
        const escTarget = safeUrl.replace(/&/g, "&amp;").replace(/"/g, "&quot;");
        slideRels.push(
          `<Relationship Id="${rid}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink" Target="${escTarget}" TargetMode="External"/>`,
        );
        return rid;
      },
      addSlideJump(targetSlideNumber) {
        const n = Math.max(1, Math.min(slideCount, Math.round(Number(targetSlideNumber))));
        const rid = `rId${relIdCounter++}`;
        slideRels.push(
          `<Relationship Id="${rid}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide" Target="slide${n}.xml"/>`,
        );
        return rid;
      },
      addChart(chartSpec, chartTheme) {
        chartCounter += 1;
        totalCharts += 1;
        const cNum = chartCounter;
        const xlsxBuf = buildEmbeddedChartXlsx(chartSpec.categories, chartSpec.series);
        entries.push({ name: `ppt/embeddings/Microsoft_Excel_Worksheet${cNum}.xlsx`, data: xlsxBuf });
        entries.push({ name: `ppt/charts/chart${cNum}.xml`, data: buildChartXml(chartSpec, chartTheme, "rId1") });
        entries.push({ name: `ppt/charts/_rels/chart${cNum}.xml.rels`, data: chartRelsXml(cNum) });
        const rid = `rId${relIdCounter++}`;
        slideRels.push(
          `<Relationship Id="${rid}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/chart" Target="../charts/chart${cNum}.xml"/>`,
        );
        return rid;
      },
      addMedia(prim) {
        const result = { pngRelId: null, svgRelId: null };
        if (prim.pngKey) {
          const fname = ensureMediaFile(prim.pngKey);
          if (!slideRelByFile.has(fname)) {
            const rid = `rId${relIdCounter++}`;
            slideRelByFile.set(fname, rid);
            slideRels.push(
              `<Relationship Id="${rid}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" Target="../media/${fname}"/>`,
            );
          }
          result.pngRelId = slideRelByFile.get(fname);
        }
        if (prim.svgKey) {
          const fname = ensureMediaFile(prim.svgKey);
          if (!slideRelByFile.has(fname)) {
            const rid = `rId${relIdCounter++}`;
            slideRelByFile.set(fname, rid);
            slideRels.push(
              `<Relationship Id="${rid}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" Target="../media/${fname}"/>`,
            );
          }
          result.svgRelId = slideRelByFile.get(fname);
          totalSvgs += 1;
        }
        return result;
      },
    };

    const countPrimitives = (list) => {
      for (const p of list ?? []) {
        if (p.kind === "group") {
          totalGroups += 1;
          countPrimitives(p.children);
        } else if (p.kind === "connector") {
          totalConnectors += 1;
          totalShapes += 1;
        } else if (p.kind === "table") {
          totalTables += 1;
          totalShapes += 1;
        } else {
          totalShapes += 1;
        }
      }
    };
    countPrimitives(scene.primitives);

    const shapesXml = (scene.primitives ?? [])
      .map((prim) => emitPrimitiveXml(prim, ctx, theme))
      .join("\n");

    const transXml = transitionXml(scene.transition);
    if (scene.transition === "morph" || scene.transition?.type === "morph") {
      morphSlides += 1;
    }
    const animXml = timingXml(animItems);
    if (animItems.length > 0) {
      animatedSlides += 1;
    }

    const showAttr = scene.hidden === true ? ' show="0"' : "";
    const slideXml = `${XML_DECL}
<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"${showAttr}>
  <p:cSld>
    ${slideBackgroundXml(scene.background, ctx)}
    <p:spTree>
      <p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr>
      <p:grpSpPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="0" cy="0"/><a:chOff x="0" y="0"/><a:chExt cx="0" cy="0"/></a:xfrm></p:grpSpPr>
      ${shapesXml}
    </p:spTree>
  </p:cSld>
  <p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr>
  ${transXml}
  ${animXml}
</p:sld>`;

    const slideComments = Array.isArray(scene.comments) ? scene.comments : [];
    if (slideComments.length > 0) {
      const cmtRid = `rId${relIdCounter++}`;
      slideRels.push(
        `<Relationship Id="${cmtRid}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/comments" Target="../comments/comment${slideNumber}.xml"/>`,
      );
      entries.push({
        name: `ppt/comments/comment${slideNumber}.xml`,
        data: slideCommentsXml(slideComments, commentAuthors),
      });
      commentSlideNums.push(slideNumber);
      totalComments += slideComments.length;
    }

    const slideRelsDoc = `${XML_DECL}
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  ${slideRels.join("\n  ")}
</Relationships>`;

    entries.push({ name: `ppt/slides/slide${slideNumber}.xml`, data: slideXml });
    entries.push({ name: `ppt/slides/_rels/slide${slideNumber}.xml.rels`, data: slideRelsDoc });
    entries.push({
      name: `ppt/notesSlides/notesSlide${slideNumber}.xml`,
      data: notesSlideXml(slideNumber, scene.speakerNotes ?? "", scene.notesMeta ?? null),
    });
    entries.push({
      name: `ppt/notesSlides/_rels/notesSlide${slideNumber}.xml.rels`,
      data: notesSlideRelsXml(slideNumber),
    });
  }

  const hasComments = commentSlideNums.length > 0;
  if (hasComments) {
    entries.push({
      name: "ppt/commentAuthors.xml",
      data: commentAuthorsXml(commentAuthors),
    });
  }

  // Package boilerplate parts placed first for standard OPC layout
  const packageEntries = [
    { name: "[Content_Types].xml", data: contentTypesXml(slideCount, hasNotes, mediaExtensions, chartCounter, commentSlideNums) },
    { name: "_rels/.rels", data: rootRelsXml() },
    { name: "docProps/core.xml", data: corePropsXml(meta) },
    { name: "docProps/app.xml", data: appPropsXml(slideCount, meta?.title, { formatName: dims.formatName, hiddenSlides }) },
    {
      name: "ppt/presentation.xml",
      data: presentationXml(slideCount, hasNotes, {
        widthEmu: dims.widthEmu,
        heightEmu: dims.heightEmu,
        saveSubsetFonts: fontOpts.saveSubsetFonts,
        sections: meta?.sections,
      }),
    },
    { name: "ppt/_rels/presentation.xml.rels", data: presentationRelsXml(slideCount, hasNotes, hasComments) },
    { name: "ppt/presProps.xml", data: presPropsXml() },
    { name: "ppt/viewProps.xml", data: viewPropsXml() },
    { name: "ppt/tableStyles.xml", data: tableStylesXml() },
    { name: "ppt/theme/theme1.xml", data: themeXml(theme) },
    { name: "ppt/theme/theme2.xml", data: themeXml(theme) },
    { name: "ppt/slideMasters/slideMaster1.xml", data: slideMasterXml() },
    { name: "ppt/slideMasters/_rels/slideMaster1.xml.rels", data: slideMasterRelsXml() },
    { name: "ppt/slideLayouts/slideLayout1.xml", data: slideLayoutXml() },
    { name: "ppt/slideLayouts/_rels/slideLayout1.xml.rels", data: slideLayoutRelsXml() },
    { name: "ppt/notesMasters/notesMaster1.xml", data: notesMasterXml() },
    { name: "ppt/notesMasters/_rels/notesMaster1.xml.rels", data: notesMasterRelsXml() },
  ];

  const buffer = buildZip([...packageEntries, ...entries]);
  return {
    buffer,
    stats: {
      slides: slideCount,
      totalShapes,
      totalGroups,
      totalConnectors,
      totalSvgs,
      totalTables,
      totalCharts,
      totalComments,
      hiddenSlides,
      aspectRatio: dims.id,
      morphSlides,
      animatedSlides,
      mediaFiles: mediaFilenameByKey.size,
      bytes: buffer.length,
    },
  };
}
