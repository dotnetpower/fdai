/** Aspect ratio presets and slide dimension resolver shared by OOXML compiler and HTML Canvas. */
import { inToEmu } from "../xml-utils.mjs";

export const ASPECT_RATIO_PRESETS = Object.freeze({
  "16:9": { id: "16:9", label: "Widescreen 16:9", widthIn: 13.333333, heightIn: 7.5, formatName: "On-screen Show (16:9)" },
  "16:10": { id: "16:10", label: "Widescreen 16:10", widthIn: 10, heightIn: 6.25, formatName: "On-screen Show (16:10)" },
  "4:3": { id: "4:3", label: "Standard 4:3", widthIn: 10, heightIn: 7.5, formatName: "On-screen Show (4:3)" },
  "9:16": { id: "9:16", label: "Portrait Mobile 9:16", widthIn: 5.625, heightIn: 10, formatName: "Portrait (9:16)" },
  "A4-landscape": { id: "A4-landscape", label: "A4 Landscape", widthIn: 11.693, heightIn: 8.268, formatName: "A4 Paper (210x297 mm)" },
  "A4-portrait": { id: "A4-portrait", label: "A4 Portrait", widthIn: 8.268, heightIn: 11.693, formatName: "A4 Paper (210x297 mm)" },
});

export function resolveSlideDimensions(aspectRatio = "16:9") {
  if (aspectRatio && typeof aspectRatio === "object" && Number.isFinite(aspectRatio.widthIn) && Number.isFinite(aspectRatio.heightIn)) {
    const widthIn = Math.max(2, Math.min(56, Number(aspectRatio.widthIn)));
    const heightIn = Math.max(2, Math.min(56, Number(aspectRatio.heightIn)));
    return {
      id: aspectRatio.id ?? "custom",
      label: aspectRatio.label ?? "Custom",
      widthIn,
      heightIn,
      widthEmu: inToEmu(widthIn),
      heightEmu: inToEmu(heightIn),
      formatName: aspectRatio.formatName ?? "Custom",
    };
  }
  const rawKey = String(aspectRatio ?? "16:9").trim();
  const preset =
    ASPECT_RATIO_PRESETS[rawKey] ??
    Object.values(ASPECT_RATIO_PRESETS).find((p) => p.id.toLowerCase() === rawKey.toLowerCase()) ??
    ASPECT_RATIO_PRESETS["16:9"];
  return {
    ...preset,
    widthEmu: inToEmu(preset.widthIn),
    heightEmu: inToEmu(preset.heightIn),
  };
}
