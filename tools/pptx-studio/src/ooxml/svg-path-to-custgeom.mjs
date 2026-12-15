/** Convert SVG path data (`d` attribute) into native OOXML `<a:custGeom>` vector shapes. */
import { inToEmu } from "../xml-utils.mjs";

const CMD_RE = /([MmLlHhVvCcQqZz])|([-+]?(?:\d+\.?\d*|\.\d+)(?:[eE][-+]?\d+)?)/g;

export function parseSvgPathD(d) {
  const tokens = [];
  let match;
  CMD_RE.lastIndex = 0;
  while ((match = CMD_RE.exec(String(d ?? ""))) !== null) {
    tokens.push(match[1] ? { cmd: match[1] } : { num: Number(match[2]) });
  }
  const cmds = [];
  let i = 0;
  let cx = 0;
  let cy = 0;
  let sx = 0;
  let sy = 0;
  let active = null;
  const nextNum = () => (i < tokens.length && tokens[i].num !== undefined ? tokens[i++].num : 0);

  while (i < tokens.length) {
    if (tokens[i].cmd) {
      active = tokens[i++].cmd;
    }
    if (!active) break;
    if (active === "M" || active === "m") {
      const x = nextNum();
      const y = nextNum();
      cx = active === "m" ? cx + x : x;
      cy = active === "m" ? cy + y : y;
      sx = cx;
      sy = cy;
      cmds.push({ op: "M", x: cx, y: cy });
      active = active === "m" ? "l" : "L";
    } else if (active === "L" || active === "l") {
      const x = nextNum();
      const y = nextNum();
      cx = active === "l" ? cx + x : x;
      cy = active === "l" ? cy + y : y;
      cmds.push({ op: "L", x: cx, y: cy });
    } else if (active === "H" || active === "h") {
      const x = nextNum();
      cx = active === "h" ? cx + x : x;
      cmds.push({ op: "L", x: cx, y: cy });
    } else if (active === "V" || active === "v") {
      const y = nextNum();
      cy = active === "v" ? cy + y : y;
      cmds.push({ op: "L", x: cx, y: cy });
    } else if (active === "C" || active === "c") {
      const x1 = nextNum(), y1 = nextNum(), x2 = nextNum(), y2 = nextNum(), x = nextNum(), y = nextNum();
      const rel = active === "c";
      const p1x = rel ? cx + x1 : x1, p1y = rel ? cy + y1 : y1;
      const p2x = rel ? cx + x2 : x2, p2y = rel ? cy + y2 : y2;
      cx = rel ? cx + x : x;
      cy = rel ? cy + y : y;
      cmds.push({ op: "C", x1: p1x, y1: p1y, x2: p2x, y2: p2y, x: cx, y: cy });
    } else if (active === "Q" || active === "q") {
      const x1 = nextNum(), y1 = nextNum(), x = nextNum(), y = nextNum();
      const rel = active === "q";
      const p1x = rel ? cx + x1 : x1, p1y = rel ? cy + y1 : y1;
      cx = rel ? cx + x : x;
      cy = rel ? cy + y : y;
      cmds.push({ op: "Q", x1: p1x, y1: p1y, x: cx, y: cy });
    } else if (active === "Z" || active === "z") {
      cx = sx;
      cy = sy;
      cmds.push({ op: "Z" });
      active = null;
    } else {
      i += 1;
    }
  }
  return cmds;
}

export function svgPathToCustGeomXml(d, viewBox, widthIn, heightIn, options = {}) {
  const vb = viewBox ?? { x: 0, y: 0, w: 100, h: 100 };
  const vbW = Math.max(1e-4, Number(vb.w ?? 100));
  const vbH = Math.max(1e-4, Number(vb.h ?? 100));
  const vbX = Number(vb.x ?? 0);
  const vbY = Number(vb.y ?? 0);
  const pathW = Math.max(1, inToEmu(widthIn ?? 1));
  const pathH = Math.max(1, inToEmu(heightIn ?? 1));
  const mapX = (x) => Math.round(((x - vbX) / vbW) * pathW);
  const mapY = (y) => Math.round(((y - vbY) / vbH) * pathH);

  const cmds = parseSvgPathD(d);
  const xmlCmds = cmds.map((c) => {
    if (c.op === "M") return `<a:moveTo><a:pt x="${mapX(c.x)}" y="${mapY(c.y)}"/></a:moveTo>`;
    if (c.op === "L") return `<a:lnTo><a:pt x="${mapX(c.x)}" y="${mapY(c.y)}"/></a:lnTo>`;
    if (c.op === "C") {
      return `<a:cubicBezTo><a:pt x="${mapX(c.x1)}" y="${mapY(c.y1)}"/><a:pt x="${mapX(c.x2)}" y="${mapY(c.y2)}"/><a:pt x="${mapX(c.x)}" y="${mapY(c.y)}"/></a:cubicBezTo>`;
    }
    if (c.op === "Q") {
      return `<a:quadBezTo><a:pt x="${mapX(c.x1)}" y="${mapY(c.y1)}"/><a:pt x="${mapX(c.x)}" y="${mapY(c.y)}"/></a:quadBezTo>`;
    }
    if (c.op === "Z") return `<a:close/>`;
    return "";
  }).join("");

  const fillAttr = options.noFill ? ' fill="none"' : "";
  const strokeAttr = options.noStroke ? ' stroke="0"' : ' stroke="1"';
  return `<a:custGeom>
    <a:avLst/><a:gdLst/><a:ahLst/><a:cxnLst/>
    <a:rect l="0" t="0" r="r" b="b"/>
    <a:pathLst><a:path w="${pathW}" h="${pathH}"${fillAttr}${strokeAttr}>${xmlCmds}</a:path></a:pathLst>
  </a:custGeom>`;
}
