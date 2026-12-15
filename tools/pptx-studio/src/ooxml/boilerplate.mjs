/** PowerPoint-compliant OOXML package boilerplate generators (theme, masters, layouts, notes, rels). */
import {
  SLIDE_HEIGHT_EMU,
  SLIDE_WIDTH_EMU,
  escXml,
  normHex,
} from "../xml-utils.mjs";

const XML_DECL = '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>';

export function rootRelsXml() {
  return `${XML_DECL}
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="ppt/presentation.xml"/>
  <Relationship Id="rId2" Type="http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties" Target="docProps/core.xml"/>
  <Relationship Id="rId3" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/extended-properties" Target="docProps/app.xml"/>
</Relationships>`;
}

export function corePropsXml(meta) {
  const now = new Date().toISOString();
  const title = escXml(meta?.title ?? "FDAI Keynote Deck");
  const author = escXml(meta?.author ?? "FDAI PPTX Studio");
  const subject = escXml(meta?.subject ?? "Executive Presentation");
  return `${XML_DECL}
<cp:coreProperties xmlns:cp="http://schemas.openxmlformats.org/package/2006/metadata/core-properties" xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:dcterms="http://purl.org/dc/terms/" xmlns:dcmitype="http://purl.org/dc/dcmitype/" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance">
  <dc:title>${title}</dc:title>
  <dc:subject>${subject}</dc:subject>
  <dc:creator>${author}</dc:creator>
  <cp:lastModifiedBy>${author}</cp:lastModifiedBy>
  <dcterms:created xsi:type="dcterms:W3CDTF">${now}</dcterms:created>
  <dcterms:modified xsi:type="dcterms:W3CDTF">${now}</dcterms:modified>
</cp:coreProperties>`;
}

export function appPropsXml(slideCount, title = "FDAI Keynote Deck", options = {}) {
  const formatName = escXml(options.formatName ?? "On-screen Show (16:9)");
  const hiddenSlides = Math.max(0, Math.round(Number(options.hiddenSlides ?? 0)));
  return `${XML_DECL}
<Properties xmlns="http://schemas.openxmlformats.org/officeDocument/2006/extended-properties" xmlns:vt="http://schemas.openxmlformats.org/officeDocument/2006/docPropsVTypes">
  <TotalTime>0</TotalTime>
  <PresentationFormat>${formatName}</PresentationFormat>
  <Slides>${slideCount}</Slides>
  <Notes>${slideCount}</Notes>
  <HiddenSlides>${hiddenSlides}</HiddenSlides>
  <ScaleCrop>false</ScaleCrop>
  <Company>${escXml(title)}</Company>
  <LinksUpToDate>false</LinksUpToDate>
  <SharedDoc>false</SharedDoc>
  <HyperlinksChanged>false</HyperlinksChanged>
  <AppVersion>16.0000</AppVersion>
</Properties>`;
}

export function contentTypesXml(slideCount, hasNotes, mediaExtensions, chartCount = 0, commentSlideNums = []) {
  const defaults = [
    `<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>`,
    `<Default Extension="xml" ContentType="application/xml"/>`,
  ];
  if (chartCount > 0) {
    defaults.push(`<Default Extension="xlsx" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"/>`);
  }
  const extMap = {
    png: "image/png",
    jpeg: "image/jpeg",
    jpg: "image/jpeg",
    svg: "image/svg+xml",
    mp4: "video/mp4",
  };
  for (const ext of [...mediaExtensions].sort()) {
    const mime = extMap[ext];
    if (mime) {
      defaults.push(`<Default Extension="${ext}" ContentType="${mime}"/>`);
    }
  }

  const overrides = [
    `<Override PartName="/ppt/presentation.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.presentation.main+xml"/>`,
    `<Override PartName="/ppt/presProps.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.presProps+xml"/>`,
    `<Override PartName="/ppt/viewProps.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.viewProps+xml"/>`,
    `<Override PartName="/ppt/tableStyles.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.tableStyles+xml"/>`,
    `<Override PartName="/ppt/theme/theme1.xml" ContentType="application/vnd.openxmlformats-officedocument.theme+xml"/>`,
    `<Override PartName="/ppt/slideMasters/slideMaster1.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slideMaster+xml"/>`,
    `<Override PartName="/ppt/slideLayouts/slideLayout1.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slideLayout+xml"/>`,
    `<Override PartName="/docProps/core.xml" ContentType="application/vnd.openxmlformats-package.core-properties+xml"/>`,
    `<Override PartName="/docProps/app.xml" ContentType="application/vnd.openxmlformats-officedocument.extended-properties+xml"/>`,
  ];

  if (hasNotes) {
    overrides.push(
      `<Override PartName="/ppt/theme/theme2.xml" ContentType="application/vnd.openxmlformats-officedocument.theme+xml"/>`,
      `<Override PartName="/ppt/notesMasters/notesMaster1.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.notesMaster+xml"/>`,
    );
  }

  for (let i = 1; i <= slideCount; i += 1) {
    overrides.push(
      `<Override PartName="/ppt/slides/slide${i}.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slide+xml"/>`,
    );
    if (hasNotes) {
      overrides.push(
        `<Override PartName="/ppt/notesSlides/notesSlide${i}.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.notesSlide+xml"/>`,
      );
    }
  }
  for (let c = 1; c <= chartCount; c += 1) {
    overrides.push(
      `<Override PartName="/ppt/charts/chart${c}.xml" ContentType="application/vnd.openxmlformats-officedocument.drawingml.chart+xml"/>`,
    );
  }
  if (Array.isArray(commentSlideNums) && commentSlideNums.length > 0) {
    overrides.push(
      `<Override PartName="/ppt/commentAuthors.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.commentAuthors+xml"/>`,
    );
    for (const sNum of commentSlideNums) {
      overrides.push(
        `<Override PartName="/ppt/comments/comment${sNum}.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.comments+xml"/>`,
      );
    }
  }

  return `${XML_DECL}
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  ${defaults.join("\n  ")}
  ${overrides.join("\n  ")}
</Types>`;
}

export function presentationXml(slideCount, hasNotes, options = {}) {
  const sldIds = [];
  for (let i = 1; i <= slideCount; i += 1) {
    const rId = `rId${i + 5}`;
    sldIds.push(`<p:sldId id="${255 + i}" r:id="${rId}"/>`);
  }
  const notesMasterPart = hasNotes
    ? `<p:notesMasterIdLst><p:notesMasterId r:id="rId5"/></p:notesMasterIdLst>`
    : "";
  const widthEmu = options.widthEmu ?? SLIDE_WIDTH_EMU;
  const heightEmu = options.heightEmu ?? SLIDE_HEIGHT_EMU;
  const saveSubsetFonts = options.saveSubsetFonts ?? "1";
  const sections = Array.isArray(options.sections) && options.sections.length > 0 ? options.sections : null;
  let extLstXml = "";
  if (sections) {
    const secXml = sections.map((sec, si) => {
      const secId = escXml(sec.id ?? `{${String(si + 1).padStart(8, "0")}-1111-4000-8000-000000000001}`);
      const secName = escXml(sec.name ?? `Section ${si + 1}`);
      const slideNums = Array.isArray(sec.slideNumbers) ? sec.slideNumbers : [];
      const idsXml = slideNums
        .filter((n) => n >= 1 && n <= slideCount)
        .map((n) => `<p14:sldId id="${255 + n}"/>`)
        .join("");
      return `<p14:section name="${secName}" id="${secId}"><p14:sldIdLst>${idsXml}</p14:sldIdLst></p14:section>`;
    }).join("");
    extLstXml = `<p:extLst><p:ext uri="{521415D9-36F7-43E2-AB2F-B90AF26B5E84}"><p14:sectionLst xmlns:p14="http://schemas.microsoft.com/office/powerpoint/2010/main">${secXml}</p14:sectionLst></p:ext></p:extLst>`;
  }

  return `${XML_DECL}
<p:presentation xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" saveSubsetFonts="${saveSubsetFonts}">
  <p:sldMasterIdLst><p:sldMasterId id="2147483648" r:id="rId1"/></p:sldMasterIdLst>
  ${notesMasterPart}
  <p:sldIdLst>
    ${sldIds.join("\n    ")}
  </p:sldIdLst>
  <p:sldSz cx="${widthEmu}" cy="${heightEmu}"/>
  <p:notesSz cx="6858000" cy="9144000"/>
  ${extLstXml}
</p:presentation>`;
}

export function presentationRelsXml(slideCount, hasNotes, hasComments = false) {
  const rels = [
    `<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideMaster" Target="slideMasters/slideMaster1.xml"/>`,
    `<Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/presProps" Target="presProps.xml"/>`,
    `<Relationship Id="rId3" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/viewProps" Target="viewProps.xml"/>`,
    `<Relationship Id="rId4" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/theme" Target="theme/theme1.xml"/>`,
  ];
  if (hasNotes) {
    rels.push(
      `<Relationship Id="rId5" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/notesMaster" Target="notesMasters/notesMaster1.xml"/>`,
    );
  }
  for (let i = 1; i <= slideCount; i += 1) {
    rels.push(
      `<Relationship Id="rId${i + 5}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide" Target="slides/slide${i}.xml"/>`,
    );
  }
  rels.push(
    `<Relationship Id="rId${slideCount + 6}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/tableStyles" Target="tableStyles.xml"/>`,
  );
  if (hasComments) {
    rels.push(
      `<Relationship Id="rId${slideCount + 7}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/commentAuthors" Target="commentAuthors.xml"/>`,
    );
  }
  return `${XML_DECL}
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  ${rels.join("\n  ")}
</Relationships>`;
}

export function presPropsXml() {
  return `${XML_DECL}
<p:presentationPr xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">
  <p:extLst>
    <p:ext uri="{D31A062A-798A-4329-ABDD-BBA856620510}">
      <p14:defaultImageDpi xmlns:p14="http://schemas.microsoft.com/office/powerpoint/2010/main" val="220"/>
    </p:ext>
  </p:extLst>
</p:presentationPr>`;
}

export function viewPropsXml() {
  return `${XML_DECL}
<p:viewPr xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">
  <p:normalViewPr><p:restoredLeft sz="15620"/><p:restoredTop sz="82000"/></p:normalViewPr>
  <p:slideViewPr><p:cSldViewPr><p:cViewPr varScale="1"><p:scale><a:sx n="100" d="100"/><a:sy n="100" d="100"/></p:scale><p:origin x="0" y="0"/></p:cViewPr></p:cSldViewPr></p:slideViewPr>
  <p:gridSpacing cx="76200" cy="76200"/>
</p:viewPr>`;
}

export function tableStylesXml() {
  return `${XML_DECL}
<a:tblStyleLst xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" def="{5C22544A-7EE6-4342-B048-85BDC9FD1C3A}"/>`;
}

export function themeXml(theme) {
  const p = theme.palette;
  const f = theme.fonts;
  return `${XML_DECL}
<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" name="${escXml(theme.name)}">
  <a:themeElements>
    <a:clrScheme name="${escXml(theme.name)}">
      <a:dk1><a:srgbClr val="${normHex(p.dk1)}"/></a:dk1>
      <a:lt1><a:srgbClr val="${normHex(p.lt1)}"/></a:lt1>
      <a:dk2><a:srgbClr val="${normHex(p.dk2)}"/></a:dk2>
      <a:lt2><a:srgbClr val="${normHex(p.lt2)}"/></a:lt2>
      <a:accent1><a:srgbClr val="${normHex(p.accent1)}"/></a:accent1>
      <a:accent2><a:srgbClr val="${normHex(p.accent2)}"/></a:accent2>
      <a:accent3><a:srgbClr val="${normHex(p.accent3)}"/></a:accent3>
      <a:accent4><a:srgbClr val="${normHex(p.accent4)}"/></a:accent4>
      <a:accent5><a:srgbClr val="${normHex(p.accent5)}"/></a:accent5>
      <a:accent6><a:srgbClr val="${normHex(p.accent6)}"/></a:accent6>
      <a:hlink><a:srgbClr val="${normHex(p.hlink)}"/></a:hlink>
      <a:folHlink><a:srgbClr val="${normHex(p.folHlink)}"/></a:folHlink>
    </a:clrScheme>
    <a:fontScheme name="${escXml(theme.name)}">
      <a:majorFont>
        <a:latin typeface="${escXml(f.latinDisplay ?? f.latinFallbackSans ?? f.sansDisplay)}"/>
        <a:ea typeface="${escXml(f.sansDisplay)}"/>
        <a:cs typeface="${escXml(f.latinDisplay ?? f.sansDisplay)}"/>
      </a:majorFont>
      <a:minorFont>
        <a:latin typeface="${escXml(f.latinBody ?? f.latinFallbackSans ?? f.sansBody)}"/>
        <a:ea typeface="${escXml(f.sansBody)}"/>
        <a:cs typeface="${escXml(f.latinBody ?? f.sansBody)}"/>
      </a:minorFont>
    </a:fontScheme>
    <a:fmtScheme name="Keynote">
      <a:fillStyleLst>
        <a:solidFill><a:schemeClr val="phClr"/></a:solidFill>
        <a:solidFill><a:schemeClr val="phClr"/></a:solidFill>
        <a:solidFill><a:schemeClr val="phClr"/></a:solidFill>
      </a:fillStyleLst>
      <a:lnStyleLst>
        <a:ln w="9525"><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:ln>
        <a:ln w="19050"><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:ln>
        <a:ln w="28575"><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:ln>
      </a:lnStyleLst>
      <a:effectStyleLst>
        <a:effectStyle><a:effectLst/></a:effectStyle>
        <a:effectStyle><a:effectLst/></a:effectStyle>
        <a:effectStyle><a:effectLst/></a:effectStyle>
      </a:effectStyleLst>
      <a:bgFillStyleLst>
        <a:solidFill><a:schemeClr val="phClr"/></a:solidFill>
        <a:solidFill><a:schemeClr val="phClr"/></a:solidFill>
        <a:solidFill><a:schemeClr val="phClr"/></a:solidFill>
      </a:bgFillStyleLst>
    </a:fmtScheme>
  </a:themeElements>
  <a:objectDefaults/>
</a:theme>`;
}

export function slideMasterXml() {
  return `${XML_DECL}
<p:sldMaster xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">
  <p:cSld>
    <p:bg><p:bgRef idx="1001"><a:schemeClr val="bg1"/></p:bgRef></p:bg>
    <p:spTree>
      <p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr>
      <p:grpSpPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="0" cy="0"/><a:chOff x="0" y="0"/><a:chExt cx="0" cy="0"/></a:xfrm></p:grpSpPr>
    </p:spTree>
  </p:cSld>
  <p:clrMap bg1="lt1" tx1="dk1" bg2="lt2" tx2="dk2" accent1="accent1" accent2="accent2" accent3="accent3" accent4="accent4" accent5="accent5" accent6="accent6" hlink="hlink" folHlink="folHlink"/>
  <p:sldLayoutIdLst><p:sldLayoutId id="2147483649" r:id="rId1"/></p:sldLayoutIdLst>
  <p:txStyles>
    <p:titleStyle><a:lvl1pPr algn="l"><a:defRPr sz="4000"/></a:lvl1pPr></p:titleStyle>
    <p:bodyStyle><a:lvl1pPr algn="l"><a:defRPr sz="1600"/></a:lvl1pPr></p:bodyStyle>
    <p:otherStyle><a:lvl1pPr algn="l"><a:defRPr sz="1400"/></a:lvl1pPr></p:otherStyle>
  </p:txStyles>
</p:sldMaster>`;
}

export function slideMasterRelsXml() {
  return `${XML_DECL}
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideLayout" Target="../slideLayouts/slideLayout1.xml"/>
  <Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/theme" Target="../theme/theme1.xml"/>
</Relationships>`;
}

export function slideLayoutXml() {
  return `${XML_DECL}
<p:sldLayout xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" type="blank" preserve="1">
  <p:cSld name="Keynote Blank">
    <p:spTree>
      <p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr>
      <p:grpSpPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="0" cy="0"/><a:chOff x="0" y="0"/><a:chExt cx="0" cy="0"/></a:xfrm></p:grpSpPr>
    </p:spTree>
  </p:cSld>
  <p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr>
</p:sldLayout>`;
}

export function slideLayoutRelsXml() {
  return `${XML_DECL}
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideMaster" Target="../slideMasters/slideMaster1.xml"/>
</Relationships>`;
}

export function notesMasterXml() {
  return `${XML_DECL}
<p:notesMaster xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">
  <p:cSld>
    <p:bg><p:bgRef idx="1001"><a:schemeClr val="bg1"/></p:bgRef></p:bg>
    <p:spTree>
      <p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr>
      <p:grpSpPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="0" cy="0"/><a:chOff x="0" y="0"/><a:chExt cx="0" cy="0"/></a:xfrm></p:grpSpPr>
      <p:sp>
        <p:nvSpPr><p:cNvPr id="2" name="Slide Image Placeholder 1"/><p:cNvSpPr><a:spLocks noGrp="1" noRot="1" noChangeAspect="1"/></p:cNvSpPr><p:nvPr><p:ph type="sldImg" idx="2"/></p:nvPr></p:nvSpPr>
        <p:spPr><a:xfrm><a:off x="685800" y="1143000"/><a:ext cx="5486400" cy="3086100"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:noFill/><a:ln w="12700"><a:solidFill><a:prstClr val="black"/></a:solidFill></a:ln></p:spPr>
        <p:txBody><a:bodyPr vert="horz" lIns="91440" tIns="45720" rIns="91440" bIns="45720" rtlCol="0" anchor="ctr"/><a:lstStyle/><a:p><a:endParaRPr lang="ko-KR"/></a:p></p:txBody>
      </p:sp>
      <p:sp>
        <p:nvSpPr><p:cNvPr id="3" name="Notes Placeholder 2"/><p:cNvSpPr><a:spLocks noGrp="1"/></p:cNvSpPr><p:nvPr><p:ph type="body" sz="quarter" idx="3"/></p:nvPr></p:nvSpPr>
        <p:spPr><a:xfrm><a:off x="685800" y="4400550"/><a:ext cx="5486400" cy="3600450"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr>
        <p:txBody><a:bodyPr vert="horz" lIns="91440" tIns="45720" rIns="91440" bIns="45720" rtlCol="0"/><a:lstStyle/><a:p><a:endParaRPr lang="ko-KR"/></a:p></p:txBody>
      </p:sp>
      <p:sp>
        <p:nvSpPr><p:cNvPr id="4" name="Slide Number Placeholder 3"/><p:cNvSpPr><a:spLocks noGrp="1"/></p:cNvSpPr><p:nvPr><p:ph type="sldNum" sz="quarter" idx="5"/></p:nvPr></p:nvSpPr>
        <p:spPr><a:xfrm><a:off x="3884613" y="8685213"/><a:ext cx="2971800" cy="458787"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr>
        <p:txBody><a:bodyPr vert="horz" lIns="91440" tIns="45720" rIns="91440" bIns="45720" rtlCol="0" anchor="b"/><a:lstStyle><a:lvl1pPr algn="r"><a:defRPr sz="1200"/></a:lvl1pPr></a:lstStyle><a:p><a:endParaRPr lang="ko-KR"/></a:p></p:txBody>
      </p:sp>
    </p:spTree>
  </p:cSld>
  <p:clrMap bg1="lt1" tx1="dk1" bg2="lt2" tx2="dk2" accent1="accent1" accent2="accent2" accent3="accent3" accent4="accent4" accent5="accent5" accent6="accent6" hlink="hlink" folHlink="folHlink"/>
  <p:notesStyle>
    <a:lvl1pPr marL="0" algn="l" defTabSz="914400" rtl="0" eaLnBrk="1" latinLnBrk="0" hangingPunct="1"><a:defRPr sz="1200" kern="1200"><a:solidFill><a:schemeClr val="tx1"/></a:solidFill><a:latin typeface="+mn-lt"/><a:ea typeface="+mn-ea"/><a:cs typeface="+mn-cs"/></a:defRPr></a:lvl1pPr>
  </p:notesStyle>
</p:notesMaster>`;
}

export function notesMasterRelsXml() {
  return `${XML_DECL}
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/theme" Target="../theme/theme2.xml"/>
</Relationships>`;
}

export function notesSlideXml(slideNumber, notesText, notesMeta = null) {
  const headerLine = notesMeta?.speakingTimeSec
    ? `[Estimated Speaking Time: ${Math.round(Number(notesMeta.speakingTimeSec))}s]`
    : "";
  const rawLines = [];
  if (headerLine) rawLines.push({ text: headerLine, bold: true });
  if (Array.isArray(notesMeta?.paragraphs) && notesMeta.paragraphs.length > 0) {
    for (const p of notesMeta.paragraphs) {
      if (typeof p === "string") rawLines.push({ text: p, bold: false });
      else rawLines.push({ text: String(p?.text ?? ""), bold: Boolean(p?.bold), italic: Boolean(p?.italic) });
    }
  } else {
    for (const line of String(notesText ?? "").split(/\r?\n/)) {
      rawLines.push({ text: line.trim(), bold: false });
    }
  }
  const paragraphs = rawLines
    .map((item) => {
      if (!item.text) {
        return `<a:p><a:endParaRPr lang="ko-KR" sz="1200"/></a:p>`;
      }
      const bAttr = item.bold ? ' b="1"' : "";
      const iAttr = item.italic ? ' i="1"' : "";
      return `<a:p><a:r><a:rPr lang="ko-KR" sz="1200"${bAttr}${iAttr} dirty="0"/><a:t>${escXml(item.text)}</a:t></a:r><a:endParaRPr lang="ko-KR" sz="1200"/></a:p>`;
    })
    .join("");

  return `${XML_DECL}
<p:notes xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">
  <p:cSld>
    <p:spTree>
      <p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr>
      <p:grpSpPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="0" cy="0"/><a:chOff x="0" y="0"/><a:chExt cx="0" cy="0"/></a:xfrm></p:grpSpPr>
      <p:sp>
        <p:nvSpPr><p:cNvPr id="2" name="Slide Image Placeholder 1"/><p:cNvSpPr><a:spLocks noGrp="1" noRot="1" noChangeAspect="1"/></p:cNvSpPr><p:nvPr><p:ph type="sldImg"/></p:nvPr></p:nvSpPr>
        <p:spPr><a:xfrm><a:off x="685800" y="1143000"/><a:ext cx="5486400" cy="3086100"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:noFill/><a:ln w="12700"><a:solidFill><a:prstClr val="black"/></a:solidFill></a:ln></p:spPr>
        <p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:endParaRPr lang="ko-KR"/></a:p></p:txBody>
      </p:sp>
      <p:sp>
        <p:nvSpPr><p:cNvPr id="3" name="Notes Placeholder 2"/><p:cNvSpPr><a:spLocks noGrp="1"/></p:cNvSpPr><p:nvPr><p:ph type="body" idx="1"/></p:nvPr></p:nvSpPr>
        <p:spPr><a:xfrm><a:off x="685800" y="4400550"/><a:ext cx="5486400" cy="3600450"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr>
        <p:txBody>
          <a:bodyPr/>
          <a:lstStyle/>
          ${paragraphs || '<a:p><a:endParaRPr lang="ko-KR"/></a:p>'}
        </p:txBody>
      </p:sp>
    </p:spTree>
  </p:cSld>
  <p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr>
</p:notes>`;
}

export function notesSlideRelsXml(slideNumber) {
  return `${XML_DECL}
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/notesMaster" Target="../notesMasters/notesMaster1.xml"/>
  <Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide" Target="../slides/slide${slideNumber}.xml"/>
</Relationships>`;
}
