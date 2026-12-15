/**
 * Mode B: Template-Backed Master/Layout Inheritance OOXML compiler.
 * Inherits the active slideMaster, slideLayouts, theme, and master/layout background media
 * from a user-selected local reference .pptx while stripping all old slides, notes, and content media,
 * then binds newly generated slides onto a clean Blank layout from the inherited master.
 */
import { posix } from "node:path";
import { buildZip } from "../zip-writer.mjs";
import { openPptxArchiveFromFile } from "../pptx-reader.mjs";
import {
  appPropsXml,
  corePropsXml,
  notesMasterXml,
  notesSlideRelsXml,
  notesSlideXml,
  presPropsXml,
  rootRelsXml,
  tableStylesXml,
  themeXml,
  viewPropsXml,
} from "./boilerplate.mjs";
import { emitPrimitiveXml, slideBackgroundXml } from "./primitives.mjs";
import { timingXml, transitionXml } from "./motion.mjs";
import { SLIDE_HEIGHT_EMU, SLIDE_WIDTH_EMU } from "../xml-utils.mjs";

const XML_DECL = '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>';

const MIME_BY_EXT = {
  png: "image/png",
  jpg: "image/jpeg",
  jpeg: "image/jpeg",
  gif: "image/gif",
  svg: "image/svg+xml",
  emf: "image/x-emf",
  wmf: "image/x-wmf",
  tif: "image/tiff",
  tiff: "image/tiff",
  webp: "image/webp",
  bmp: "image/bmp",
  wdp: "image/vnd.ms-photo",
};

function relsPathFor(partPath) {
  const dir = posix.dirname(partPath);
  const base = posix.basename(partPath);
  return `${dir}/_rels/${base}.rels`;
}

function parseRels(relsXml, basePartPath) {
  const list = [];
  if (!relsXml) return list;
  const baseDir = posix.dirname(basePartPath);
  for (const m of relsXml.matchAll(/<Relationship\b[^>]*>/g)) {
    const tag = m[0];
    const id = tag.match(/\bId="([^"]+)"/)?.[1];
    const type = tag.match(/\bType="([^"]+)"/)?.[1] ?? "";
    const target = tag.match(/\bTarget="([^"]+)"/)?.[1];
    const mode = tag.match(/\bTargetMode="([^"]+)"/)?.[1] ?? "";
    if (!id || !target || mode === "External") continue;
    const resolved = target.startsWith("/") ? target.slice(1) : posix.normalize(posix.join(baseDir, target));
    list.push({ id, type, target, resolved });
  }
  return list;
}

function buildRelsXml(rels) {
  const lines = rels.map(
    (r) => `<Relationship Id="${r.id}" Type="${r.type}" Target="${r.target}"/>`,
  );
  return `${XML_DECL}\n<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">\n  ${lines.join("\n  ")}\n</Relationships>`;
}

function nextUnusedRid(rels) {
  const used = new Set(rels.map((r) => r.id));
  let n = 1;
  while (used.has(`rId${n}`)) n += 1;
  return `rId${n}`;
}

function countNonFooterPlaceholders(layoutXml) {
  let count = 0;
  for (const m of layoutXml.matchAll(/<p:ph\b([^>]*)\/?>/g)) {
    const type = m[1].match(/\btype="([^"]+)"/)?.[1] ?? "body";
    if (type !== "ftr" && type !== "sldNum" && type !== "dt") {
      count += 1;
    }
  }
  return count;
}

function stripPlaceholdersFromLayout(layoutXml) {
  const cleaned = layoutXml.replace(/<p:sp\b[^>]*>[\s\S]*?<\/p:sp>/g, (block) => {
    if (/<p:ph\b/.test(block)) return "";
    return block;
  });
  return cleaned
    .replace(/<p:cSld\b[^>]*name="[^"]*"/, '<p:cSld name="FDAI Clean Blank"')
    .replace(/\btype="[^"]*"/, 'type="blank"');
}

function buildTemplateContentTypesXml({
  slideCount,
  masterPath,
  layoutPaths,
  themePaths,
  mediaExtensions,
}) {
  const defaults = [
    '<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>',
    '<Default Extension="xml" ContentType="application/xml"/>',
  ];
  for (const ext of [...mediaExtensions].sort()) {
    const mime = MIME_BY_EXT[ext] ?? "application/octet-stream";
    defaults.push(`<Default Extension="${ext}" ContentType="${mime}"/>`);
  }

  const overrides = [
    '<Override PartName="/ppt/presentation.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.presentation.main+xml"/>',
    `<Override PartName="/${masterPath}" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slideMaster+xml"/>`,
    ...layoutPaths.map(
      (lp) =>
        `<Override PartName="/${lp}" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slideLayout+xml"/>`,
    ),
    '<Override PartName="/ppt/notesMasters/notesMaster1.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.notesMaster+xml"/>',
    ...themePaths.map(
      (tp) =>
        `<Override PartName="/${tp}" ContentType="application/vnd.openxmlformats-officedocument.theme+xml"/>`,
    ),
    '<Override PartName="/ppt/presProps.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.presProps+xml"/>',
    '<Override PartName="/ppt/viewProps.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.viewProps+xml"/>',
    '<Override PartName="/ppt/tableStyles.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.tableStyles+xml"/>',
    '<Override PartName="/docProps/core.xml" ContentType="application/vnd.openxmlformats-package.core-properties+xml"/>',
    '<Override PartName="/docProps/app.xml" ContentType="application/vnd.openxmlformats-officedocument.extended-properties+xml"/>',
  ];

  for (let i = 1; i <= slideCount; i += 1) {
    overrides.push(
      `<Override PartName="/ppt/slides/slide${i}.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slide+xml"/>`,
    );
    overrides.push(
      `<Override PartName="/ppt/notesSlides/notesSlide${i}.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.notesSlide+xml"/>`,
    );
  }

  return `${XML_DECL}\n<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">\n  ${defaults.join("\n  ")}\n  ${overrides.join("\n  ")}\n</Types>`;
}

function buildTemplatePresentationXml({ slideCount, cx, cy }) {
  const sldIds = [];
  for (let i = 1; i <= slideCount; i += 1) {
    sldIds.push(`<p:sldId id="${255 + i}" r:id="rId${i + 5}"/>`);
  }
  return `${XML_DECL}
<p:presentation xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" saveSubsetFonts="1">
  <p:sldMasterIdLst><p:sldMasterId id="2147483648" r:id="rId1"/></p:sldMasterIdLst>
  <p:notesMasterIdLst><p:notesMasterId r:id="rId2"/></p:notesMasterIdLst>
  <p:sldIdLst>${sldIds.join("")}</p:sldIdLst>
  <p:sldSz cx="${cx}" cy="${cy}"/>
  <p:notesSz cx="6858000" cy="9144000"/>
</p:presentation>`;
}

function buildTemplatePresentationRelsXml({ slideCount, masterPath }) {
  const masterRelTarget = posix.relative("ppt", masterPath);
  const rels = [
    {
      id: "rId1",
      type: "http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideMaster",
      target: masterRelTarget,
    },
    {
      id: "rId2",
      type: "http://schemas.openxmlformats.org/officeDocument/2006/relationships/notesMaster",
      target: "notesMasters/notesMaster1.xml",
    },
    {
      id: "rId3",
      type: "http://schemas.openxmlformats.org/officeDocument/2006/relationships/presProps",
      target: "presProps.xml",
    },
    {
      id: "rId4",
      type: "http://schemas.openxmlformats.org/officeDocument/2006/relationships/viewProps",
      target: "viewProps.xml",
    },
    {
      id: "rId5",
      type: "http://schemas.openxmlformats.org/officeDocument/2006/relationships/tableStyles",
      target: "tableStyles.xml",
    },
  ];
  for (let i = 1; i <= slideCount; i += 1) {
    rels.push({
      id: `rId${i + 5}`,
      type: "http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide",
      target: `slides/slide${i}.xml`,
    });
  }
  return buildRelsXml(rels);
}

/**
 * Compile scenes using an existing local reference .pptx as the clean slideMaster/slideLayout/theme base.
 * All original slides, notes, and content media are discarded; only the active master skeleton is inherited.
 */
export async function compilePptxFromTemplate({
  templatePath,
  meta,
  theme,
  scenes,
  mediaRegistry,
  preserveTemplateBackground = false,
}) {
  const archive = await openPptxArchiveFromFile(templatePath);
  try {
    const presXml = (await archive.readText("ppt/presentation.xml")) ?? "";
    const sldSzM = presXml.match(/<p:sldSz\b[^>]*cx="(\d+)"[^>]*cy="(\d+)"/);
    const cx = sldSzM ? Number(sldSzM[1]) : SLIDE_WIDTH_EMU;
    const cy = sldSzM ? Number(sldSzM[2]) : SLIDE_HEIGHT_EMU;

    // Locate the active slideMaster (prefer theme.sourceMeta.activeMasterPath if present)
    const masterPaths = archive.names
      .filter((n) => /^ppt\/slideMasters\/slideMaster\d+\.xml$/.test(n))
      .sort((a, b) => Number(a.match(/\d+/)[0]) - Number(b.match(/\d+/)[0]));

    if (masterPaths.length === 0) {
      throw new Error("Reference PPTX does not contain a slideMaster XML part.");
    }

    const activeMasterPath =
      theme?.sourceMeta?.activeMasterPath && masterPaths.includes(theme.sourceMeta.activeMasterPath)
        ? theme.sourceMeta.activeMasterPath
        : masterPaths[0];

    let masterXml = await archive.readText(activeMasterPath);
    const masterRelsRaw = await archive.readText(relsPathFor(activeMasterPath));
    const masterRelsAll = parseRels(masterRelsRaw, activeMasterPath);

    // Collect inherited theme + layouts + master/layout images
    const copiedEntries = new Map();
    const mediaExtensions = new Set();
    const themePaths = [];

    const copyBinaryPart = async (partPath) => {
      if (!partPath || copiedEntries.has(partPath)) return true;
      const buf = await archive.readBuffer(partPath);
      if (!buf) return false;
      copiedEntries.set(partPath, buf);
      const ext = posix.extname(partPath).replace(/^\./, "").toLowerCase();
      if (ext) mediaExtensions.add(ext);
      return true;
    };

    const masterThemeRel = masterRelsAll.find((r) => r.type.endsWith("/theme"));
    const inheritedThemePath = masterThemeRel?.resolved ?? "ppt/theme/theme1.xml";
    const inheritedThemeXml = await archive.readText(inheritedThemePath);
    if (!inheritedThemeXml) {
      throw new Error(`Reference PPTX is missing active theme part: ${inheritedThemePath}`);
    }
    copiedEntries.set(inheritedThemePath, inheritedThemeXml);
    themePaths.push(inheritedThemePath);

    // Emit dedicated theme for notesMaster1 to prevent PowerPoint shared-theme corruption (0x80070570)
    const notesThemePath = "ppt/theme/theme_notes.xml";
    copiedEntries.set(notesThemePath, themeXml(theme));
    themePaths.push(notesThemePath);

    const keptMasterRels = [];
    const inheritedLayoutPaths = [];

    for (const rel of masterRelsAll) {
      if (rel.type.endsWith("/theme")) {
        keptMasterRels.push(rel);
      } else if (rel.type.endsWith("/slideLayout") && archive.has(rel.resolved)) {
        keptMasterRels.push(rel);
        inheritedLayoutPaths.push(rel.resolved);
      } else if (rel.type.endsWith("/image") && archive.has(rel.resolved)) {
        if (await copyBinaryPart(rel.resolved)) {
          keptMasterRels.push(rel);
        }
      }
    }

    // Copy inherited slideLayouts and their image media; locate cleanest Blank layout
    let cleanBlankLayoutPath = null;
    let lowestPhCount = Infinity;
    let fallbackFirstLayoutXml = null;
    let fallbackFirstLayoutRels = [];

    for (const lp of inheritedLayoutPaths) {
      const lXml = await archive.readText(lp);
      if (!lXml) continue;
      const lRelsAll = parseRels(await archive.readText(relsPathFor(lp)), lp);
      const keptLRels = [];
      for (const rel of lRelsAll) {
        if (rel.type.endsWith("/slideMaster")) {
          keptLRels.push({
            ...rel,
            target: posix.relative(posix.dirname(lp), activeMasterPath),
          });
        } else if (rel.type.endsWith("/image") && archive.has(rel.resolved)) {
          if (await copyBinaryPart(rel.resolved)) {
            keptLRels.push(rel);
          }
        }
      }
      copiedEntries.set(lp, lXml);
      copiedEntries.set(relsPathFor(lp), buildRelsXml(keptLRels));

      if (!fallbackFirstLayoutXml) {
        fallbackFirstLayoutXml = lXml;
        fallbackFirstLayoutRels = keptLRels;
      }

      const phCount = countNonFooterPlaceholders(lXml);
      const isBlankName = /blank/i.test(lXml.match(/<p:cSld[^>]*name="([^"]*)"/)?.[1] ?? "");
      const score = phCount * 10 + (isBlankName ? 0 : 2);
      if (phCount === 0 && score < lowestPhCount) {
        lowestPhCount = score;
        cleanBlankLayoutPath = lp;
      }
    }

    // If the master had no placeholder-free Blank layout, synthesize one attached to the active master
    if (!cleanBlankLayoutPath && fallbackFirstLayoutXml) {
      const synthLayoutPath = "ppt/slideLayouts/slideLayout999.xml";
      const synthXml = stripPlaceholdersFromLayout(fallbackFirstLayoutXml);
      copiedEntries.set(synthLayoutPath, synthXml);
      copiedEntries.set(relsPathFor(synthLayoutPath), buildRelsXml(fallbackFirstLayoutRels));
      inheritedLayoutPaths.push(synthLayoutPath);

      const newRid = nextUnusedRid(keptMasterRels);
      keptMasterRels.push({
        id: newRid,
        type: "http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideLayout",
        target: posix.relative(posix.dirname(activeMasterPath), synthLayoutPath),
      });
      if (/<\/p:sldLayoutIdLst>/.test(masterXml)) {
        masterXml = masterXml.replace(
          /<\/p:sldLayoutIdLst>/,
          `<p:sldLayoutId id="2147483999" r:id="${newRid}"/></p:sldLayoutIdLst>`,
        );
      }
      cleanBlankLayoutPath = synthLayoutPath;
    }

    // Strip any sldLayoutId entries in masterXml whose rId was not kept
    const keptRidSet = new Set(keptMasterRels.map((r) => r.id));
    masterXml = masterXml.replace(/<p:sldLayoutId\b[^>]*r:id="([^"]+)"[^>]*\/>/g, (tag, rid) =>
      keptRidSet.has(rid) ? tag : "",
    );

    copiedEntries.set(activeMasterPath, masterXml);
    copiedEntries.set(relsPathFor(activeMasterPath), buildRelsXml(keptMasterRels));

    // Compile new slides bound to the inherited clean Blank layout
    const slideEntries = [];
    const mediaFilenameByKey = new Map();
    let mediaCounter = 1;
    let totalShapes = 0;
    let totalGroups = 0;
    let totalConnectors = 0;
    let totalSvgs = 0;
    let morphSlides = 0;
    let animatedSlides = 0;

    function ensureNewMediaFile(key) {
      if (!key) return null;
      if (mediaFilenameByKey.has(key)) return mediaFilenameByKey.get(key);
      const item = mediaRegistry.get(key);
      if (!item) throw new Error(`Missing resolved media asset in registry: ${key}`);
      const ext = item.ext.toLowerCase().replace(/^\./, "");
      const fileName = `fdai_media${mediaCounter++}.${ext}`;
      mediaExtensions.add(ext);
      mediaFilenameByKey.set(key, fileName);
      slideEntries.push({ name: `ppt/media/${fileName}`, data: item.data });
      return fileName;
    }

    const blankLayoutTargetFromSlide = posix.relative("ppt/slides", cleanBlankLayoutPath);
    const blankLayoutHasBg =
      /<p:bg\b/.test(String(copiedEntries.get(cleanBlankLayoutPath) ?? "")) ||
      /<p:bg\b/.test(masterXml);

    for (let idx = 0; idx < scenes.length; idx += 1) {
      const scene = scenes[idx];
      const slideNumber = idx + 1;
      let shapeIdCounter = 2;
      let relIdCounter = 1;

      const slideRels = [
        {
          id: `rId${relIdCounter++}`,
          type: "http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideLayout",
          target: blankLayoutTargetFromSlide,
        },
        {
          id: `rId${relIdCounter++}`,
          type: "http://schemas.openxmlformats.org/officeDocument/2006/relationships/notesSlide",
          target: `../notesSlides/notesSlide${slideNumber}.xml`,
        },
      ];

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
          });
        },
        addMedia(prim) {
          const result = { pngRelId: null, svgRelId: null };
          if (prim.pngKey) {
            const fname = ensureNewMediaFile(prim.pngKey);
            if (!slideRelByFile.has(fname)) {
              const rid = `rId${relIdCounter++}`;
              slideRelByFile.set(fname, rid);
              slideRels.push({
                id: rid,
                type: "http://schemas.openxmlformats.org/officeDocument/2006/relationships/image",
                target: `../media/${fname}`,
              });
            }
            result.pngRelId = slideRelByFile.get(fname);
          }
          if (prim.svgKey) {
            const fname = ensureNewMediaFile(prim.svgKey);
            if (!slideRelByFile.has(fname)) {
              const rid = `rId${relIdCounter++}`;
              slideRelByFile.set(fname, rid);
              slideRels.push({
                id: rid,
                type: "http://schemas.openxmlformats.org/officeDocument/2006/relationships/image",
                target: `../media/${fname}`,
              });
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
      if (scene.transition === "morph" || scene.transition?.type === "morph") morphSlides += 1;
      const animXml = timingXml(animItems);
      if (animItems.length > 0) animatedSlides += 1;

      // Inherit master/layout background transparently when requested and available (unless slide carries an explicit image background)
      const bgXml =
        preserveTemplateBackground && blankLayoutHasBg && scene.background?.type !== "image"
          ? ""
          : slideBackgroundXml(scene.background, ctx);

      const slideXml = `${XML_DECL}
<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">
  <p:cSld>
    ${bgXml}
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

      slideEntries.push({ name: `ppt/slides/slide${slideNumber}.xml`, data: slideXml });
      slideEntries.push({ name: `ppt/slides/_rels/slide${slideNumber}.xml.rels`, data: buildRelsXml(slideRels) });
      slideEntries.push({
        name: `ppt/notesSlides/notesSlide${slideNumber}.xml`,
        data: notesSlideXml(slideNumber, scene.speakerNotes ?? ""),
      });
      slideEntries.push({
        name: `ppt/notesSlides/_rels/notesSlide${slideNumber}.xml.rels`,
        data: notesSlideRelsXml(slideNumber),
      });
    }

    const notesMasterRels = buildRelsXml([
      {
        id: "rId1",
        type: "http://schemas.openxmlformats.org/officeDocument/2006/relationships/theme",
        target: "../theme/theme_notes.xml",
      },
    ]);

    const packageEntries = [
      {
        name: "[Content_Types].xml",
        data: buildTemplateContentTypesXml({
          slideCount: scenes.length,
          masterPath: activeMasterPath,
          layoutPaths: inheritedLayoutPaths,
          themePaths,
          mediaExtensions,
        }),
      },
      { name: "_rels/.rels", data: rootRelsXml() },
      { name: "docProps/core.xml", data: corePropsXml(meta) },
      { name: "docProps/app.xml", data: appPropsXml(scenes.length, meta?.title) },
      { name: "ppt/presentation.xml", data: buildTemplatePresentationXml({ slideCount: scenes.length, cx, cy }) },
      {
        name: "ppt/_rels/presentation.xml.rels",
        data: buildTemplatePresentationRelsXml({ slideCount: scenes.length, masterPath: activeMasterPath }),
      },
      { name: "ppt/presProps.xml", data: presPropsXml() },
      { name: "ppt/viewProps.xml", data: viewPropsXml() },
      { name: "ppt/tableStyles.xml", data: tableStylesXml() },
      { name: "ppt/notesMasters/notesMaster1.xml", data: notesMasterXml() },
      { name: "ppt/notesMasters/_rels/notesMaster1.xml.rels", data: notesMasterRels },
    ];

    const inheritedEntries = [...copiedEntries.entries()].map(([name, data]) => ({ name, data }));
    const buffer = buildZip([...packageEntries, ...inheritedEntries, ...slideEntries]);

    return {
      buffer,
      stats: {
        mode: "template-master",
        inheritedMaster: activeMasterPath,
        inheritedTheme: inheritedThemePath,
        inheritedLayouts: inheritedLayoutPaths.length,
        boundBlankLayout: cleanBlankLayoutPath,
        slides: scenes.length,
        totalShapes,
        totalGroups,
        totalConnectors,
        totalSvgs,
        morphSlides,
        animatedSlides,
        mediaFiles: mediaFilenameByKey.size,
        bytes: buffer.length,
      },
    };
  } finally {
    await archive.close();
  }
}
