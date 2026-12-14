/**
 * Windows PowerPoint COM Design-DNA-Only local bridge for @fdai/pptx-studio.
 * Enables extracting reusable theme colors, typography scale, dark/light slide rhythm,
 * and layout blueprint geometry from RMS/MIP-protected local .pptx files that the user's
 * logged-in Microsoft PowerPoint session is already authorized to open.
 *
 * Security & DLP boundary:
 * - Opens ReadOnly with WithWindow=msoFalse.
 * - NEVER reads slide text, speaker notes, comments, or embedded media bytes.
 * - NEVER saves, exports, or writes any decrypted copy of the presentation to disk.
 * - Produces a Mode A DesignProfile v2 JSON only (templateCompatible: false).
 */
import { execFile } from "node:child_process";
import { access } from "node:fs/promises";
import { promisify } from "node:util";

const execFileAsync = promisify(execFile);

const WSL_POWERSHELL_PATH = "/mnt/c/Windows/System32/WindowsPowerShell/v1.0/powershell.exe";

let cachedPowershellPath;

function clamp(n, min, max) {
  return Math.max(min, Math.min(max, n));
}

function normHex(hex) {
  const clean = String(hex ?? "000000").replace(/^#/, "").trim().toUpperCase();
  return /^[0-9A-F]{6}$/.test(clean) ? clean : "000000";
}

function hexToRgb(hex) {
  const h = normHex(hex);
  return [
    parseInt(h.slice(0, 2), 16),
    parseInt(h.slice(2, 4), 16),
    parseInt(h.slice(4, 6), 16),
  ];
}

function rgbToHex(r, g, b) {
  return [r, g, b]
    .map((v) => clamp(Math.round(v), 0, 255).toString(16).padStart(2, "0"))
    .join("")
    .toUpperCase();
}

function hexLuminance(hex) {
  const [r, g, b] = hexToRgb(hex);
  return (0.2126 * r + 0.7152 * g + 0.0722 * b) / 255;
}

function hexSaturation(hex) {
  const [r, g, b] = hexToRgb(hex);
  const max = Math.max(r, g, b) / 255;
  const min = Math.min(r, g, b) / 255;
  return max === 0 ? 0 : (max - min) / max;
}

function mixHex(hexA, hexB, ratio) {
  const [r1, g1, b1] = hexToRgb(hexA);
  const [r2, g2, b2] = hexToRgb(hexB);
  const t = clamp(ratio, 0, 1);
  return rgbToHex(r1 * (1 - t) + r2 * t, g1 * (1 - t) + g2 * t, b1 * (1 - t) + b2 * t);
}

function numericMode(values, bucket = 0.05) {
  if (!values || values.length === 0) return null;
  const counts = new Map();
  for (const v of values) {
    const key = Math.round(v / bucket) * bucket;
    counts.set(key, (counts.get(key) ?? 0) + 1);
  }
  let bestKey = null;
  let bestCount = -1;
  for (const [k, c] of counts.entries()) {
    if (c > bestCount) {
      bestKey = k;
      bestCount = c;
    }
  }
  return bestKey !== null ? Number(bestKey.toFixed(2)) : null;
}

/**
 * Convert a WSL /mnt/<drive>/... path to a Windows <DRIVE>:\... path.
 * Passes already-Windows paths through cleanly.
 */
export function toWindowsPath(rawPath) {
  const trimmed = String(rawPath ?? "").trim().replace(/^["']|["']$/g, "");
  if (!trimmed) return "";
  if (/^[A-Za-z]:[\\/]/.test(trimmed)) {
    return trimmed.replaceAll("/", "\\");
  }
  const wslMatch = trimmed.match(/^\/mnt\/([a-zA-Z])\/(.*)$/);
  if (wslMatch) {
    const drive = wslMatch[1].toUpperCase();
    const rest = wslMatch[2].replaceAll("/", "\\");
    return `${drive}:\\${rest}`;
  }
  return trimmed;
}

/**
 * Detect whether Windows PowerShell is reachable from this runtime (Windows native or WSL).
 */
export async function resolvePowershellBinary() {
  if (cachedPowershellPath !== undefined) return cachedPowershellPath;
  if (process.platform === "win32") {
    cachedPowershellPath = "powershell.exe";
    return cachedPowershellPath;
  }
  try {
    await access(WSL_POWERSHELL_PATH);
    cachedPowershellPath = WSL_POWERSHELL_PATH;
    return cachedPowershellPath;
  } catch {
    try {
      await execFileAsync("which", ["powershell.exe"], { timeout: 3000 });
      cachedPowershellPath = "powershell.exe";
      return cachedPowershellPath;
    } catch {
      cachedPowershellPath = null;
      return null;
    }
  }
}

export async function isPowerPointComAvailable() {
  const ps = await resolvePowershellBinary();
  return Boolean(ps);
}

/**
 * Build the self-contained Design-DNA-Only PowerShell COM script.
 * Strictly avoids reading slide text, speaker notes, comments, or saving any decrypted files.
 */
function buildComInspectionScript({ winPath, coverSlideNumber = 1, contentSlideNumber = 0, maxSamples = 16 }) {
  const escapedPath = winPath.replaceAll("'", "''");
  const coverNum = Math.max(1, Number(coverSlideNumber) || 1);
  const contentNum = Number(contentSlideNumber) > 0 ? Number(contentSlideNumber) : 0;
  const sampleCap = clamp(Number(maxSamples) || 16, 4, 24);

  return `
$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8

function Convert-OleRgbToHex([int]$oleColor) {
  $r = $oleColor -band 0xFF
  $g = ($oleColor -shr 8) -band 0xFF
  $b = ($oleColor -shr 16) -band 0xFF
  return ("{0:X2}{1:X2}{2:X2}" -f $r, $g, $b)
}

function Read-FillSpec($fill) {
  if ($null -eq $fill) { return $null }
  try {
    $ft = [int]$fill.Type
    if ($ft -eq 1) {
      return @{
        kind = 'solid'
        hex = (Convert-OleRgbToHex ([int]$fill.ForeColor.RGB))
      }
    }
    if ($ft -eq 3) {
      $stops = @()
      try {
        $count = [int]$fill.GradientStops.Count
        for ($si = 1; $si -le $count; $si++) {
          $st = $fill.GradientStops.Item($si)
          $stops += @{
            pos = [Math]::Round([double]$st.Position * 100, 1)
            hex = (Convert-OleRgbToHex ([int]$st.Color.RGB))
          }
        }
      } catch {}
      $angle = 135
      try { $angle = [Math]::Round([double]$fill.GradientAngle, 1) } catch {}
      if ($stops.Count -ge 2) {
        return @{
          kind = 'gradient'
          angle = $angle
          stops = $stops
        }
      }
      return @{
        kind = 'solid'
        hex = (Convert-OleRgbToHex ([int]$fill.ForeColor.RGB))
      }
    }
    if ($ft -eq 6) {
      return @{ kind = 'picture' }
    }
  } catch {}
  return $null
}

$hadPpt = @(Get-Process -Name POWERPNT -ErrorAction SilentlyContinue).Count -gt 0
$app = New-Object -ComObject PowerPoint.Application
$pres = $null
try {
  $winPath = '${escapedPath}'
  $pres = $app.Presentations.Open($winPath, -1, 0, 0)
  $totalSlides = [int]$pres.Slides.Count
  $slideWidthIn = [Math]::Round(([double]$pres.PageSetup.SlideWidth) / 72.0, 3)
  $slideHeightIn = [Math]::Round(([double]$pres.PageSetup.SlideHeight) / 72.0, 3)

  $designsOut = @()
  $designCount = [int]$pres.Designs.Count
  for ($di = 1; $di -le $designCount; $di++) {
    $d = $pres.Designs.Item($di)
    $master = $d.SlideMaster
    $colors = @{}
    $slotKeys = @('dk1','lt1','dk2','lt2','accent1','accent2','accent3','accent4','accent5','accent6','hlink','folHlink')
    try {
      $cs = $master.Theme.ThemeColorScheme
      for ($ci = 1; $ci -le 12; $ci++) {
        $colors[$slotKeys[$ci - 1]] = Convert-OleRgbToHex ([int]$cs.Colors($ci).RGB)
      }
    } catch {}

    $majorLatin = ''
    $majorEa = ''
    $minorLatin = ''
    $minorEa = ''
    try {
      $fs = $master.Theme.ThemeFontScheme
      $majorLatin = [string]$fs.MajorFont.Item(1).Name
      $minorLatin = [string]$fs.MinorFont.Item(1).Name
      try { $majorEa = [string]$fs.MajorFont.Item(2).Name } catch {}
      try { $minorEa = [string]$fs.MinorFont.Item(2).Name } catch {}
    } catch {}

    $masterBg = $null
    try { $masterBg = Read-FillSpec $master.Background.Fill } catch {}

    $layoutsOut = @()
    try {
      $lCount = [int]$master.CustomLayouts.Count
      $lLimit = [Math]::Min($lCount, 32)
      for ($li = 1; $li -le $lLimit; $li++) {
        $lay = $master.CustomLayouts.Item($li)
        $phs = @()
        try {
          foreach ($sh in $lay.Shapes) {
            if ([int]$sh.Type -eq 14) {
              $pt = 0
              try { $pt = [int]$sh.PlaceholderFormat.Type } catch {}
              $phs += @{
                typeCode = $pt
                x = [Math]::Round(([double]$sh.Left) / 72.0, 2)
                y = [Math]::Round(([double]$sh.Top) / 72.0, 2)
                w = [Math]::Round(([double]$sh.Width) / 72.0, 2)
                h = [Math]::Round(([double]$sh.Height) / 72.0, 2)
              }
            }
          }
        } catch {}
        $layoutsOut += @{
          name = [string]$lay.Name
          placeholderCount = $phs.Count
          placeholders = $phs
        }
      }
    } catch {}

    $designsOut += @{
      index = ($di - 1)
      name = [string]$d.Name
      colors = $colors
      fonts = @{
        majorLatin = $majorLatin
        majorEa = $majorEa
        minorLatin = $minorLatin
        minorEa = $minorEa
      }
      masterBg = $masterBg
      layoutCount = [int]$master.CustomLayouts.Count
      layouts = $layoutsOut
    }
  }

  $sampleSet = New-Object 'System.Collections.Generic.HashSet[int]'
  if ($totalSlides -gt 0) {
    [void]$sampleSet.Add(1)
    [void]$sampleSet.Add($totalSlides)
    if (${coverNum} -ge 1 -and ${coverNum} -le $totalSlides) { [void]$sampleSet.Add(${coverNum}) }
    if (${contentNum} -ge 1 -and ${contentNum} -le $totalSlides) { [void]$sampleSet.Add(${contentNum}) }
    if ($totalSlides -le ${sampleCap}) {
      for ($s = 1; $s -le $totalSlides; $s++) { [void]$sampleSet.Add($s) }
    } else {
      $step = [double]$totalSlides / [double](${sampleCap} - 2)
      for ($k = 0; $k -lt ${sampleCap} - 2; $k++) {
        $idx = [Math]::Min($totalSlides, [Math]::Max(1, [int][Math]::Floor(1 + $k * $step)))
        [void]$sampleSet.Add($idx)
      }
    }
  }
  $sampleIndices = @($sampleSet | Sort-Object)

  $slidesOut = @()
  $designSlideCounts = @{}
  for ($si = 1; $si -le $totalSlides; $si++) {
    try {
      $dIdx = ([int]$pres.Slides.Item($si).Design.Index) - 1
      if ($designSlideCounts.ContainsKey($dIdx)) { $designSlideCounts[$dIdx] += 1 } else { $designSlideCounts[$dIdx] = 1 }
    } catch {}
  }

  foreach ($sIdx in $sampleIndices) {
    $sl = $pres.Slides.Item($sIdx)
    $dIdx = 0
    $layoutName = ''
    try { $dIdx = ([int]$sl.Design.Index) - 1 } catch {}
    try { $layoutName = [string]$sl.CustomLayout.Name } catch {}

    $bgSpec = $null
    try {
      if (-not $sl.FollowMasterBackground) {
        $bgSpec = Read-FillSpec $sl.Background.Fill
      }
    } catch {}
    if ($null -eq $bgSpec) {
      try {
        if (-not $sl.CustomLayout.FollowMasterBackground) {
          $bgSpec = Read-FillSpec $sl.CustomLayout.Background.Fill
        }
      } catch {}
    }

    $marginsX = @()
    $marginsTop = @()
    $lineWidthsPt = @()
    $radii = @()
    $shadows = @()
    $fillHexes = @()
    $fontSamples = @()
    $shapeCount = 0

    try {
      foreach ($sh in $sl.Shapes) {
        $shapeCount += 1
        if ($shapeCount -gt 45) { break }
        $xIn = ([double]$sh.Left) / 72.0
        $yIn = ([double]$sh.Top) / 72.0
        $wIn = ([double]$sh.Width) / 72.0
        if ($wIn -ge 2.0) {
          if ($xIn -ge 0.25 -and $xIn -le 1.25) { $marginsX += [Math]::Round($xIn, 3) }
          if ($yIn -ge 0.25 -and $yIn -le 1.15) { $marginsTop += [Math]::Round($yIn, 3) }
        }
        try {
          if ([int]$sh.Fill.Visible -eq -1 -and [int]$sh.Fill.Type -eq 1) {
            $fillHexes += (Convert-OleRgbToHex ([int]$sh.Fill.ForeColor.RGB))
          }
        } catch {}
        try {
          if ([int]$sh.Line.Visible -eq -1) {
            $lw = [double]$sh.Line.Weight
            if ($lw -ge 0.2 -and $lw -le 3.0) { $lineWidthsPt += [Math]::Round($lw, 2) }
          }
        } catch {}
        try {
          if ([int]$sh.AutoShapeType -eq 5 -and $sh.Adjustments.Count -ge 1) {
            $adj = [double]$sh.Adjustments.Item(1)
            $ooxmlAdj = [int][Math]::Round($adj * 100000)
            if ($ooxmlAdj -ge 1500 -and $ooxmlAdj -le 24000) { $radii += $ooxmlAdj }
          }
        } catch {}
        try {
          if ([int]$sh.Shadow.Visible -eq -1) {
            $blur = 12.0
            $dist = 4.0
            try { $blur = [double]$sh.Shadow.Blur } catch {}
            try { $dist = [Math]::Abs([double]$sh.Shadow.OffsetY) } catch {}
            $shadows += @{
              blurPt = [Math]::Round($blur, 1)
              distPt = [Math]::Round($dist, 1)
            }
          }
        } catch {}
        # Strictly typography metadata ONLY — never read .TextFrame.TextRange.Text
        try {
          if ([int]$sh.HasTextFrame -eq -1 -and [int]$sh.TextFrame.HasText -eq -1) {
            $tr = $sh.TextFrame.TextRange
            $f = $tr.Font
            $sz = [double]$f.Size
            $fName = [string]$f.Name
            $fEa = ''
            try { $fEa = [string]$f.NameFarEast } catch {}
            $fHex = ''
            try { $fHex = Convert-OleRgbToHex ([int]$f.Color.RGB) } catch {}
            if ($sz -gt 0 -and $sz -lt 200) {
              $fontSamples += @{
                name = $fName
                nameEa = $fEa
                sizePt = [Math]::Round($sz, 1)
                colorHex = $fHex
              }
            }
          }
        } catch {}
      }
    } catch {}

    $slidesOut += @{
      slideNumber = $sIdx
      designIndex = $dIdx
      layoutName = $layoutName
      shapeCount = $shapeCount
      bg = $bgSpec
      marginsX = $marginsX
      marginsTop = $marginsTop
      lineWidthsPt = $lineWidthsPt
      radii = $radii
      shadows = $shadows
      fillHexes = $fillHexes
      fontSamples = $fontSamples
    }
  }

  for ($i = 0; $i -lt $designsOut.Count; $i++) {
    $designsOut[$i]['slideCount'] = if ($designSlideCounts.ContainsKey($i)) { $designSlideCounts[$i] } else { 0 }
  }

  $payload = @{
    ok = $true
    slideWidthIn = $slideWidthIn
    slideHeightIn = $slideHeightIn
    totalSlides = $totalSlides
    designs = $designsOut
    slides = $slidesOut
  }
  $payload | ConvertTo-Json -Depth 8 -Compress
} finally {
  if ($pres -ne $null) { try { $pres.Close() } catch {} }
  if (-not $hadPpt -and $app -ne $null) {
    try { if ($app.Presentations.Count -eq 0) { $app.Quit() } } catch {}
  }
}
`;
}

/**
 * Execute the Design-DNA-Only PowerPoint COM snapshot extractor.
 * @param {string} filePath
 * @param {object} [options]
 */
export async function extractDesignSnapshotViaCom(filePath, options = {}) {
  const psBin = await resolvePowershellBinary();
  if (!psBin) {
    throw new Error(
      "Windows PowerPoint COM bridge is unavailable in this environment (powershell.exe not found). Export a .thmx theme from PowerPoint instead.",
    );
  }
  const winPath = toWindowsPath(filePath);
  const script = buildComInspectionScript({
    winPath,
    coverSlideNumber: options.coverSlideNumber ?? 1,
    contentSlideNumber: options.contentSlideNumber ?? 0,
    maxSamples: options.maxSamples ?? 16,
  });
  const encoded = Buffer.from(script, "utf16le").toString("base64");

  let stdout = "";
  let stderr = "";
  try {
    const res = await execFileAsync(
      psBin,
      ["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-EncodedCommand", encoded],
      {
        timeout: options.timeoutMs ?? 45_000,
        maxBuffer: 8 * 1024 * 1024,
      },
    );
    stdout = String(res.stdout ?? "").trim();
    stderr = String(res.stderr ?? "").trim();
  } catch (err) {
    const detail = String(err?.stderr || err?.stdout || err?.message || "PowerPoint COM error").trim();
    throw new Error(
      `PowerPoint COM 디자인 추출 실패: ${detail.slice(0, 320)}. (RMS 정책상 COM 접근이 차단된 경우 PowerPoint에서 [디자인 > 현재 테마 저장(.thmx)]으로 내보내어 열어 주세요.)`,
    );
  }

  const jsonStart = stdout.indexOf("{");
  if (jsonStart < 0) {
    throw new Error(`PowerPoint COM returned unexpected output: ${(stderr || stdout).slice(0, 240)}`);
  }
  const parsed = JSON.parse(stdout.slice(jsonStart));
  if (!parsed?.ok) {
    throw new Error(parsed?.error ?? "PowerPoint COM snapshot failed.");
  }
  return parsed;
}

function normalizeComBg(rawBg) {
  if (!rawBg || typeof rawBg !== "object") return null;
  if (rawBg.kind === "solid" && rawBg.hex) {
    const hex = normHex(rawBg.hex);
    return { kind: "solid", fill: { hex, alpha: 1 }, luminance: hexLuminance(hex) };
  }
  if (rawBg.kind === "gradient" && Array.isArray(rawBg.stops) && rawBg.stops.length >= 2) {
    const stops = rawBg.stops.map((s) => ({
      pos: Number(s.pos ?? 0),
      hex: normHex(s.hex),
    }));
    const avgLum = stops.reduce((sum, s) => sum + hexLuminance(s.hex), 0) / stops.length;
    return {
      kind: "gradient",
      fill: { type: "linear", angle: Number(rawBg.angle ?? 135), stops },
      luminance: avgLum,
    };
  }
  if (rawBg.kind === "picture") {
    return { kind: "picture", fill: null, luminance: null };
  }
  return null;
}

/**
 * Pure synchronous converter from a PowerPoint COM snapshot to a canonical DesignProfile v2.
 */
export function buildDesignProfileFromComSnapshot(snapshot, options = {}) {
  const rawDesigns = Array.isArray(snapshot?.designs) ? snapshot.designs : [];
  if (rawDesigns.length === 0) {
    throw new Error("PowerPoint COM snapshot contained no slide master designs.");
  }

  const sortedDesigns = [...rawDesigns].sort((a, b) => (b.slideCount ?? 0) - (a.slideCount ?? 0));
  const requestedMasterIdx = Number.isInteger(Number(options.masterIndex))
    ? clamp(Number(options.masterIndex), 0, Math.max(0, sortedDesigns.length - 1))
    : 0;
  const activeDesign = sortedDesigns[requestedMasterIdx] ?? sortedDesigns[0];

  const colors = {};
  for (const [k, v] of Object.entries(activeDesign.colors ?? {})) {
    if (v) colors[k] = normHex(v);
  }
  const schemeName = activeDesign.name || "PowerPoint Theme";
  const themeFonts = {
    major: activeDesign.fonts?.majorLatin || "Segoe UI",
    minor: activeDesign.fonts?.minorLatin || activeDesign.fonts?.majorLatin || "Segoe UI",
    majorEa: activeDesign.fonts?.majorEa || "",
    minorEa: activeDesign.fonts?.minorEa || "",
  };

  const slides = Array.isArray(snapshot?.slides) ? snapshot.slides : [];
  const masterBg = normalizeComBg(activeDesign.masterBg);
  const defaultBgHex = colors.lt1 ?? "FFFFFF";
  const defaultBgLum = hexLuminance(defaultBgHex);

  const fillCounts = new Map();
  const radii = [];
  const lineWidthsPt = [];
  const marginsX = [];
  const marginsTop = [];
  const displayFonts = new Map();
  const bodyFonts = new Map();
  const serifFonts = new Map();
  const titleSizesPt = [];
  const bodySizesPt = [];
  const shadows = [];
  const bgObservations = [];

  for (const sl of slides) {
    const slideNum = Number(sl.slideNumber ?? 0);
    const slideBg = normalizeComBg(sl.bg);
    const effBg = slideBg ?? masterBg ?? {
      kind: "solid",
      fill: { hex: defaultBgHex, alpha: 1 },
      luminance: defaultBgLum,
    };

    const textLums = (sl.fontSamples ?? [])
      .map((f) => (f.colorHex ? hexLuminance(normHex(f.colorHex)) : null))
      .filter((v) => v !== null);
    const avgTextLum = textLums.length > 0 ? textLums.reduce((a, b) => a + b, 0) / textLums.length : null;

    let isDark = false;
    if (effBg.luminance !== null) {
      isDark = effBg.luminance < 0.42;
    } else if (avgTextLum !== null) {
      isDark = avgTextLum > 0.62;
    } else {
      isDark = defaultBgLum < 0.42;
    }

    const lName = String(sl.layoutName ?? "");
    const roleGuess =
      slideNum === Number(options.coverSlideNumber ?? 1)
        ? "cover"
        : /section|divider|chapter/i.test(lName)
          ? "section"
          : "content";

    bgObservations.push({
      slideNumber: slideNum,
      role: roleGuess,
      isDark,
      bg: effBg,
      layoutName: lName,
    });

    for (const hex of sl.fillHexes ?? []) {
      const h = normHex(hex);
      fillCounts.set(h, (fillCounts.get(h) ?? 0) + 1);
    }
    for (const r of sl.radii ?? []) {
      const adj = Number(r);
      if (adj >= 1500 && adj <= 24000) radii.push(adj);
    }
    for (const lw of sl.lineWidthsPt ?? []) {
      const pt = Number(lw);
      if (pt >= 0.2 && pt <= 3.0) lineWidthsPt.push(Number(pt.toFixed(2)));
    }
    for (const mx of sl.marginsX ?? []) {
      const v = Number(mx);
      if (v >= 0.25 && v <= 1.25) marginsX.push(v);
    }
    for (const mt of sl.marginsTop ?? []) {
      const v = Number(mt);
      if (v >= 0.25 && v <= 1.15) marginsTop.push(v);
    }
    for (const sh of sl.shadows ?? []) {
      shadows.push({
        blurPt: clamp(Number(sh.blurPt ?? 12), 4, 28),
        distPt: clamp(Number(sh.distPt ?? 4), 1, 12),
        hex: "0F172A",
        alpha: 0.1,
      });
    }
    for (const fs of sl.fontSamples ?? []) {
      const sz = Number(fs.sizePt ?? 0);
      const face = String(fs.name ?? "").trim();
      if (sz >= 22 && sz <= 72) {
        titleSizesPt.push(sz);
        if (face) {
          if (/serif|georgia|garamond|cambria|times|batang|myungjo/i.test(face)) {
            serifFonts.set(face, (serifFonts.get(face) ?? 0) + 1);
          } else {
            displayFonts.set(face, (displayFonts.get(face) ?? 0) + 1);
          }
        }
      } else if (sz >= 8 && sz <= 18) {
        bodySizesPt.push(sz);
        if (face && !/serif|georgia|garamond/i.test(face)) {
          bodyFonts.set(face, (bodyFonts.get(face) ?? 0) + 1);
        }
      }
    }
  }

  const candidateAccents = [
    colors.accent1,
    colors.accent2,
    colors.accent3,
    colors.accent4,
    colors.accent5,
    ...[...fillCounts.entries()]
      .sort((a, b) => b[1] - a[1])
      .map(([hex]) => hex)
      .slice(0, 14),
  ].filter(Boolean);

  const chromatic = [];
  for (const hex of candidateAccents) {
    if (!chromatic.includes(hex) && hexSaturation(hex) >= 0.24 && hexLuminance(hex) > 0.08 && hexLuminance(hex) < 0.88) {
      chromatic.push(hex);
    }
  }

  const primaryAccent = chromatic[0] ?? colors.accent1 ?? "0078D4";
  const secondaryAccent = chromatic[1] ?? colors.accent2 ?? mixHex(primaryAccent, "10B981", 0.45);
  const tertiaryAccent = chromatic[2] ?? colors.accent3 ?? mixHex(primaryAccent, "6366F1", 0.5);

  const dk1 = colors.dk1 ?? "1A1A1A";
  const lt1 = colors.lt1 ?? "FFFFFF";
  const lt2 = colors.lt2 && hexLuminance(colors.lt2) > 0.72 ? colors.lt2 : mixHex(lt1, primaryAccent, 0.06);
  const darkBase =
    colors.dk2 && hexLuminance(colors.dk2) < 0.24
      ? colors.dk2
      : hexLuminance(dk1) < 0.24
        ? mixHex(dk1, primaryAccent, 0.08)
        : "0E1726";

  const coverObs =
    bgObservations.find((o) => o.slideNumber === Number(options.coverSlideNumber ?? 1)) ??
    bgObservations.find((o) => o.role === "cover") ??
    bgObservations[0];
  const sectionObsList = bgObservations.filter((o) => o.role === "section");
  const contentObsList = options.contentSlideNumber
    ? bgObservations.filter((o) => o.slideNumber === Number(options.contentSlideNumber))
    : bgObservations.filter((o) => o.role === "content");

  const coverDark = coverObs ? coverObs.isDark : defaultBgLum < 0.42;
  const contentDarkRatio =
    contentObsList.length > 0
      ? contentObsList.filter((o) => o.isDark).length / contentObsList.length
      : defaultBgLum < 0.42
        ? 1
        : 0;
  const contentDark = contentDarkRatio >= 0.55;
  const chapterDark =
    sectionObsList.length > 0
      ? sectionObsList.filter((o) => o.isDark).length / sectionObsList.length >= 0.5
      : coverDark;
  const archDark = contentDark || coverDark;

  const firstDarkGrad = bgObservations.find((o) => o.isDark && o.bg?.kind === "gradient")?.bg?.fill ?? null;
  const firstDarkSolid = bgObservations.find((o) => o.isDark && o.bg?.kind === "solid")?.bg?.fill?.hex ?? null;
  const firstLightGrad = bgObservations.find((o) => !o.isDark && o.bg?.kind === "gradient")?.bg?.fill ?? null;
  const firstLightSolid = bgObservations.find((o) => !o.isDark && o.bg?.kind === "solid")?.bg?.fill?.hex ?? null;

  const effectiveDarkBase = firstDarkSolid && hexLuminance(firstDarkSolid) < 0.3 ? firstDarkSolid : darkBase;
  const effectiveLightBase = firstLightSolid && hexLuminance(firstLightSolid) > 0.78 ? firstLightSolid : lt1;
  const softWash = mixHex(effectiveLightBase, primaryAccent, 0.08);
  const softWash2 = mixHex(effectiveLightBase, secondaryAccent, 0.11);

  const darkCanvas = firstDarkGrad ?? {
    type: "linear",
    angle: 135,
    stops: [
      { pos: 0, hex: effectiveDarkBase },
      { pos: 55, hex: mixHex(effectiveDarkBase, primaryAccent, 0.16) },
      { pos: 100, hex: mixHex(effectiveDarkBase, secondaryAccent, 0.14) },
    ],
  };

  const lightCanvas = firstLightGrad ?? {
    type: "linear",
    angle: 145,
    stops: [
      { pos: 0, hex: effectiveLightBase },
      { pos: 60, hex: lt2 },
      { pos: 100, hex: softWash },
    ],
  };

  const chapterLightCanvas = {
    type: "linear",
    angle: 135,
    stops: [
      { pos: 0, hex: effectiveLightBase },
      { pos: 48, hex: softWash },
      { pos: 100, hex: softWash2 },
    ],
  };

  const topKey = (m, fallback) => {
    const sorted = [...m.entries()].sort((a, b) => b[1] - a[1]);
    return sorted[0]?.[0] ?? fallback;
  };
  const latinDisplay = topKey(displayFonts, themeFonts.major || "Segoe UI");
  const latinBody = topKey(bodyFonts, themeFonts.minor || latinDisplay);
  const detectedSerif = topKey(serifFonts, "");
  const latinSerif = detectedSerif || "Georgia";
  const serifPairing = Boolean(detectedSerif) || /copilot|editorial|serif/i.test(schemeName);

  const isKoDisplay = /pretendard|malgun|noto sans kr|apple sd|nanum|gothic/i.test(themeFonts.majorEa || latinDisplay);
  const isKoBody = /pretendard|malgun|noto sans kr|apple sd|nanum|gothic/i.test(themeFonts.minorEa || latinBody);
  const sansDisplay = isKoDisplay ? (themeFonts.majorEa || latinDisplay) : "Pretendard";
  const sansBody = isKoBody ? (themeFonts.minorEa || latinBody) : "Pretendard";

  titleSizesPt.sort((a, b) => a - b);
  bodySizesPt.sort((a, b) => a - b);
  const median = (arr, fb) => (arr.length > 0 ? arr[Math.floor(arr.length / 2)] : fb);
  const p75 = (arr, fb) => (arr.length > 0 ? arr[Math.min(arr.length - 1, Math.floor(arr.length * 0.75))] : fb);

  const typography = {
    coverTitlePt: clamp(Math.round(p75(titleSizesPt, 44)), 36, 48),
    sectionTitlePt: clamp(Math.round(median(titleSizesPt, 36)), 30, 40),
    slideTitlePt: clamp(Math.round(median(titleSizesPt, 30) * 0.85), 24, 31),
    subtitlePt: clamp(Math.round(median(bodySizesPt, 14) * 1.05), 12.5, 15.5),
    cardTitlePt: clamp(Math.round(median(bodySizesPt, 14)), 13, 15.5),
    bodyPt: clamp(Number((median(bodySizesPt, 12) * 0.96).toFixed(1)), 10.5, 13),
    captionPt: clamp(Number((median(bodySizesPt, 10) * 0.85).toFixed(1)), 8.5, 10.5),
    serifPairing,
  };

  radii.sort((a, b) => a - b);
  const cardRadius = radii.length > 0 ? radii[Math.floor(radii.length / 2)] : 7500;
  const rawMarginX = numericMode(marginsX, 0.04);
  const marginXIn = clamp(rawMarginX ?? 0.72, 0.48, 0.96);
  const rawMarginTop = numericMode(marginsTop, 0.04);
  const marginTopIn = clamp(rawMarginTop ?? 0.56, 0.42, 0.78);
  const rawBorderPt = numericMode(lineWidthsPt, 0.05);
  const cardBorderWidthPt = clamp(rawBorderPt ?? 0.65, 0.25, 1.35);

  // PowerPoint placeholder type codes: 13 = ppPlaceholderSlideNumber, 15 = ppPlaceholderFooter
  let footerStyle = "split-right";
  let footerYIn = 7.06;
  for (const lay of activeDesign.layouts ?? []) {
    for (const ph of lay.placeholders ?? []) {
      if (ph.typeCode === 13 && typeof ph.x === "number" && ph.x < 2.0) {
        footerStyle = "left-number";
      }
      if (ph.typeCode === 15 && typeof ph.y === "number" && ph.y >= 6.7 && ph.y <= 7.25) {
        footerYIn = clamp(Number(ph.y.toFixed(2)), 6.86, 7.12);
      }
    }
  }

  const cardShadowEnabled = shadows.length >= Math.max(2, Math.floor(slides.length * 0.25));
  const avgShadow =
    shadows.length > 0
      ? {
          blurPt: Number((shadows.reduce((s, x) => s + x.blurPt, 0) / shadows.length).toFixed(1)),
          distPt: Number((shadows.reduce((s, x) => s + x.distPt, 0) / shadows.length).toFixed(1)),
          angleDeg: 90,
          hex: "0F172A",
          alpha: 0.1,
        }
      : { blurPt: 14, distPt: 4, angleDeg: 90, hex: "0F172A", alpha: 0.07 };

  const slugBase = (options.id ?? options.name ?? schemeName)
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, "-")
    .replace(/^-|-$/g, "") || "com-style";
  const id = slugBase.startsWith("imported-") ? slugBase : `imported-${slugBase}`;

  const darkAccentText = hexLuminance(primaryAccent) < 0.42 ? mixHex(primaryAccent, "FFFFFF", 0.45) : primaryAccent;
  const lightAccentText = hexLuminance(primaryAccent) > 0.65 ? mixHex(primaryAccent, "000000", 0.35) : primaryAccent;

  return {
    id,
    name: options.name ?? `${schemeName} (PowerPoint COM)`,
    description: `Design DNA v2 via PowerPoint COM (design-only; ${snapshot.totalSlides ?? 0} slides, ${sortedDesigns.length} masters; ${latinDisplay} / ${latinBody}; ${contentDark ? "Dark" : "Light"} body).`,
    profileVersion: 2,
    sourceMeta: {
      extracted: true,
      sourceKind: "pptx-protected",
      extractionMethod: "powerpoint-com-design-only",
      templateCompatible: false,
      schemeName,
      sourcePath: options.sourcePath ?? null,
      sizeBytes: Number(options.sizeBytes ?? 0),
      slideSizeIn: {
        width: Number(snapshot.slideWidthIn ?? 13.333),
        height: Number(snapshot.slideHeightIn ?? 7.5),
      },
      totalSlides: Number(snapshot.totalSlides ?? slides.length),
      sampledSlides: slides.length,
      activeMasterIndex: requestedMasterIdx,
      activeMasterPath: `com:design/${activeDesign.index ?? 0}`,
      activeThemePath: `com:theme/${activeDesign.index ?? 0}`,
      coverSlideNumber: Number(options.coverSlideNumber ?? 1),
      contentSlideNumber: options.contentSlideNumber ? Number(options.contentSlideNumber) : null,
      originalFonts: {
        major: themeFonts.major,
        minor: themeFonts.minor,
        detectedDisplay: latinDisplay,
        detectedBody: latinBody,
        detectedSerif: detectedSerif || null,
      },
      detectedAccents: chromatic.slice(0, 6),
      thumbnailDataUrl: null,
      masters: sortedDesigns.map((d, idx) => ({
        index: idx,
        masterPath: `com:design/${d.index ?? idx}`,
        themePath: `com:theme/${d.index ?? idx}`,
        themeName: d.name || `Design #${idx + 1}`,
        slideCount: Number(d.slideCount ?? 0),
        layoutCount: Number(d.layoutCount ?? (d.layouts?.length ?? 0)),
        layouts: (d.layouts ?? []).slice(0, 24).map((l, lIdx) => ({
          path: `com:layout/${idx}/${lIdx}`,
          name: l.name ?? `Layout ${lIdx + 1}`,
          role: /section|divider/i.test(l.name ?? "") ? "section" : /title/i.test(l.name ?? "") ? "title" : "content",
          usageCount: 0,
          placeholderCount: Number(l.placeholderCount ?? 0),
          hasExplicitBg: false,
          hasBgImage: false,
        })),
      })),
      slideRhythmSample: bgObservations.slice(0, 12).map((o) => ({
        slideNumber: o.slideNumber,
        role: o.role,
        isDark: o.isDark,
        bgKind: o.bg?.kind ?? "solid",
        layoutName: o.layoutName,
      })),
    },
    layout: {
      coverDark,
      chapterDark,
      contentDark,
      archDark,
      cardRadius,
      cardBorderWidthPt,
      cardShadowEnabled,
      marginXIn,
      marginTopIn,
      footerYIn,
      footerStyle,
      uiFrameStyle: contentDark ? "dark-frame" : "glass-light",
      closingCardDark: true,
    },
    typography,
    fonts: {
      sansDisplay,
      sansBody,
      serifAccent: "Noto Serif KR",
      latinDisplay,
      latinBody,
      latinSerif,
      latinFallbackSans: latinDisplay || "Segoe UI",
      latinFallbackSerif: latinSerif || "Georgia",
    },
    palette: {
      dk1,
      lt1,
      dk2: effectiveDarkBase,
      lt2,
      accent1: primaryAccent,
      accent2: secondaryAccent,
      accent3: tertiaryAccent,
      accent4: colors.accent4 ?? tertiaryAccent,
      accent5: colors.accent5 ?? "F59E0B",
      accent6: colors.accent6 ?? "64748B",
      hlink: colors.hlink ?? primaryAccent,
      folHlink: colors.folHlink ?? tertiaryAccent,
    },
    surfaces: {
      darkCanvas,
      lightCanvas,
      chapterLightCanvas,
      darkCard: { hex: mixHex(effectiveDarkBase, "1E293B", 0.38), alpha: 0.92 },
      darkCardBorder: { hex: primaryAccent, alpha: 0.28 },
      lightCard: { hex: "FFFFFF", alpha: 0.97 },
      lightCardBorder: { hex: mixHex(lt2, dk1, 0.14), alpha: 0.9 },
      pillDarkBg: { hex: primaryAccent, alpha: 0.18 },
      pillDarkBorder: { hex: primaryAccent, alpha: 0.42 },
      pillLightBg: { hex: softWash, alpha: 1.0 },
      pillLightBorder: { hex: primaryAccent, alpha: 0.3 },
      orbPrimary: mixHex("FFFFFF", primaryAccent, 0.28),
      orbSecondary: mixHex("FFFFFF", secondaryAccent, 0.24),
      orbTertiary: mixHex("FFFFFF", tertiaryAccent, 0.22),
    },
    text: {
      onDarkPrimary: "F8FAFC",
      onDarkSecondary: "CBD5E1",
      onDarkMuted: "94A3B8",
      onDarkAccent: darkAccentText,
      onLightPrimary: hexLuminance(dk1) < 0.25 ? dk1 : "1A1A1A",
      onLightSecondary: "3F3F46",
      onLightMuted: "6B7280",
      onLightAccent: lightAccentText,
    },
    shadows: {
      floatingUi: { blurPt: 24, distPt: 6, angleDeg: 90, hex: "0F172A", alpha: 0.14 },
      cardLight: cardShadowEnabled ? avgShadow : null,
      cardDark: { blurPt: 18, distPt: 5, angleDeg: 90, hex: "020617", alpha: 0.32 },
    },
  };
}

/**
 * End-to-end helper: invoke Windows PowerPoint COM in design-only mode and return DesignProfile v2.
 */
export async function extractDesignProfileViaCom(filePath, options = {}) {
  const snapshot = await extractDesignSnapshotViaCom(filePath, options);
  return buildDesignProfileFromComSnapshot(snapshot, {
    ...options,
    sourcePath: filePath,
  });
}
