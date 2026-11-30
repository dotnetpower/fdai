      function extractScorecardRatio(sc) {
        var hlTxt = String(sc.headline || "—");
        var dtTxt = String(sc.detail || "");
        if (/미측정|미수집/.test(hlTxt)) return { unmeasured: true, ratio: null, label: "" };
        if (typeof sc.ratio === "number" && Number.isFinite(sc.ratio)) {
          return { unmeasured: false, ratio: Math.max(0, Math.min(1, sc.ratio)), label: sc.ratioLabel || ((sc.ratio * 100).toFixed(1) + "%") };
        }
        var hlPct = hlTxt.match(/(\d+(?:\.\d+)?)\s*%/);
        if (hlPct) {
          var r1 = Math.max(0, Math.min(1, Number(hlPct[1]) / 100));
          return { unmeasured: false, ratio: r1, label: hlPct[1] + "%" };
        }
        var hlFrac = hlTxt.match(/([\d,]+)\s*\/\s*([\d,]+)/);
        if (hlFrac) {
          var n1 = Number(hlFrac[1].replace(/,/g, ""));
          var d1 = Number(hlFrac[2].replace(/,/g, ""));
          if (d1 > 0) return { unmeasured: false, ratio: Math.max(0, Math.min(1, n1 / d1)), label: ((n1 / d1) * 100).toFixed(1) + "%" };
        }
        var dtFrac = dtTxt.match(/총\s*([\d,]+)\s*건\s*중[^0-9]*([\d,]+)\s*건/);
        if (dtFrac) {
          var d2 = Number(dtFrac[1].replace(/,/g, ""));
          var n2 = Number(dtFrac[2].replace(/,/g, ""));
          if (d2 > 0) return { unmeasured: false, ratio: Math.max(0, Math.min(1, n2 / d2)), label: "전체 " + fmtNum(d2) + "건 중 " + ((n2 / d2) * 100).toFixed(1) + "%" };
        }
        return { unmeasured: false, ratio: null, label: "" };
      }
      function sortEditorialDecisions(list) {
        function rankDec(d) {
          var title = String(d.title || "");
          var reason = String(d.reason || "");
          var sev = String(d.severity || "");
          if (/진행 중 장애|INC-/i.test(title)) return 1;
          if (/높음|긴급|critical|high/i.test(sev) || /심각도\s*(높음|긴급)/.test(reason)) {
            return String(d.kind || "") === "승인 대기" ? 2 : 3;
          }
          if (/코드 보안|취약점/.test(title)) return 3;
          if (/보통|medium/i.test(sev) || /심각도\s*보통/.test(reason)) return 4;
          return 5;
        }
        return list.slice().sort(function (a, b) {
          var ra = rankDec(a);
          var rb = rankDec(b);
          if (ra !== rb) return ra - rb;
          var ca = Number((String(a.title || "").match(/([\d,]+)\s*건/) || [0, 0])[1].toString().replace(/,/g, "")) || 0;
          var cb = Number((String(b.title || "").match(/([\d,]+)\s*건/) || [0, 0])[1].toString().replace(/,/g, "")) || 0;
          return cb - ca;
        });
      }
      function extractFindingAnchor(line, idx) {
        var s = fmtInlineNumbersKo(line);
        if (idx === 0) {
          var mPct = s.match(/감시 전용 비중은\s*([\d.]+%|미측정)/);
          if (mPct) return { value: mPct[1], caption: "감시 전용 비중" };
          var mAssets = s.match(/([\d,]+개)\s*연결 자산/);
          if (mAssets) return { value: mAssets[1], caption: "관측 연결 자산" };
        }
        if (idx === 1) {
          var mHil = s.match(/승인 대기\s*([\d,]+건)/);
          var mSec = s.match(/중요·높음\s*([\d,]+건)/);
          if (mHil && mSec) return { value: mHil[1] + " · " + mSec[1], caption: "승인 대기 · 보안" };
          if (mHil) return { value: mHil[1], caption: "담당자 승인 대기" };
        }
        if (idx === 2) {
          var mCov = s.match(/([\d,]+\s*\/\s*[\d,]+건)/);
          if (mCov) return { value: mCov[1], caption: "탐지 완료 확인" };
          return { value: "미수집 분리", caption: "0 대체 금지" };
        }
        var anyM = s.match(/([\d,.]+(?:%|건|개))/);
        return anyM ? { value: anyM[1], caption: "핵심 실측치" } : { value: "실측", caption: "원장 기준" };
      }

      var meta = currentExportBoundaryMeta();
      var hash = contentHash || "미계산";
      var metrics = (rep.metricsByWin && (rep.metricsByWin[repState.win] || rep.metricsByWin["7d"])) || [];
      var highlights = Array.isArray(rep.executiveHighlights) ? rep.executiveHighlights : [];
      var scorecards = Array.isArray(rep.scorecards) ? rep.scorecards : [];
      var decisions = sortEditorialDecisions(Array.isArray(rep.decisions) ? rep.decisions : []);
      var charts = rep.charts || {};
      var blindSpots = Array.isArray(rep.blindSpots) ? rep.blindSpots : [];
      var rows = Array.isArray(rep.rows) ? rep.rows : [];
      var sources = Array.isArray(rep.sources) ? rep.sources : [];
      var genDateObj = parseIsoDateSafe(rep.generatedAt);
      var genTime = rep.generatedAt ? fmtPdfDateTime(rep.generatedAt, false) : "미측정";
      var exportedAt = fmtPdfDateTime(meta.exported_at, false);
      var winLabel = windowLabelKo(repState.win);
      var scopeLabel = hzShortSub(repState.scope);
      var cleanTitle = hzClean(String(rep.title || "FDAI 자율 운영 현황 보고서").replace(/경영진\s*/g, ""));
      var cleanCat = hzClean(String(rep.category || "종합 운영 요약").replace(/경영진\s*/g, ""));
      var reportDocCode = "RPT-" + (pdfVariant === "detailed" ? "DTL-" : "EXC-") + String(rep.id || "EXEC").toUpperCase().replace(/[^A-Z0-9]/g, "").slice(0, 8) + "-" + String(repState.win || "7d").toUpperCase();
      var modeEditionCode = pdfVariant === "detailed"
        ? (meta.export_mode === "live" ? "FDAI DETAILED REPORT  ·  LIVE" : "FDAI DETAILED REPORT  ·  SAMPLE")
        : (meta.export_mode === "live" ? "FDAI EXECUTIVE SUMMARY  ·  LIVE" : "FDAI EXECUTIVE SUMMARY  ·  SAMPLE");
      var modeBadgeKo = meta.export_mode === "live" ? "실제 운영 기준 · LIVE" : "시연용 예시 · SAMPLE";
      var secNo = 0;
      var figNo = 0;
      var bookmarks = [{ title: pdfT("표지 · " + cleanTitle), pageIndex: 0 }];

      /* Low-Saturation Gartner Editorial Palette (85% Ink/Slate · 10% Deep Steel Blue · 5% Muted Semantic) */
      var BRAND = {
        coverTop: "#0B1220",
        coverMid: "#111C2E",
        coverBot: "#16243B",
        steelBlue: "#1B3B6F",
        ink: "#0F172A",
        body: "#1E293B",
        muted: "#475569",
        soft: "#64748B",
        ruleDark: "#0F172A",
        ruleMid: "#94A3B8",
        ruleLight: "#E2E8F0",
        mist: "#F8FAFC",
        surface: "#F1F5F9"
      };

      var TONE_COLOR = {
        live: { fg: "#0F766E", bar: "#0F766E" },
        human: { fg: "#92400E", bar: "#B45309" },
        sec: { fg: "#9F1239", bar: "#9F1239" },
        sre: { fg: "#3730A3", bar: "#4338CA" },
        auto: { fg: "#1B3B6F", bar: "#1B3B6F" },
        neutral: { fg: "#475569", bar: "#64748B" }
      };
      function tonePal(t) { return TONE_COLOR[safeTone(t)] || TONE_COLOR.neutral; }

      var canvases = [];
      var ctx = null;
      var y = M;

      function makePageCanvas() {
        var cv = document.createElement("canvas");
        cv.width = W * SCALE;
        cv.height = H * SCALE;
        var c = cv.getContext("2d");
        c.scale(SCALE, SCALE);
        c.textBaseline = "top";
        var rawFillText = c.fillText.bind(c);
        var rawMeasureText = c.measureText.bind(c);
        c.fillText = function (txt, px, py, maxW) {
          var tr = pdfT(txt);
          return maxW !== undefined ? rawFillText(tr, px, py, maxW) : rawFillText(tr, px, py);
        };
        c.measureText = function (txt) {
          return rawMeasureText(pdfT(txt));
        };
        return { cv: cv, c: c };
      }

      function drawHLine(c, x1, y1, x2, color, lw) {
        c.strokeStyle = color || BRAND.ruleLight;
        c.lineWidth = lw || 1;
        c.beginPath();
        c.moveTo(x1, y1);
        c.lineTo(x2, y1);
        c.stroke();
      }

      function drawDoubleRule(c, x1, y1, x2, topColor, botColor) {
        drawHLine(c, x1, y1, x2, topColor || BRAND.ruleDark, 1.5);
        drawHLine(c, x1, y1 + 3.2, x2, botColor || BRAND.ruleMid, 0.6);
      }

      function drawVLine(c, x1, y1, y2, color, lw) {
        c.strokeStyle = color || BRAND.ruleLight;
        c.lineWidth = lw || 1;
        c.beginPath();
        c.moveTo(x1, y1);
        c.lineTo(x1, y2);
        c.stroke();
      }

      function drawTrackedText(c, text, x, py, spacing) {
        var s = pdfT(String(text || ""));
        var sp = Number(spacing || 0);
        if (!sp || s.length <= 1) {
          c.fillText(s, x, py);
          return c.measureText(s).width;
        }
        var curX = x;
        for (var i = 0; i < s.length; i++) {
          var ch = s.charAt(i);
          c.fillText(ch, curX, py);
          curX += c.measureText(ch).width + (i < s.length - 1 ? sp : 0);
        }
        return curX - x;
      }

      function measureTrackedText(c, text, spacing) {
        var s = pdfT(String(text || ""));
        var sp = Number(spacing || 0);
        if (!sp || s.length <= 1) return c.measureText(s).width;
        var w = 0;
        for (var i = 0; i < s.length; i++) {
          w += c.measureText(s.charAt(i)).width + (i < s.length - 1 ? sp : 0);
        }
        return w;
      }

      function drawRichBodyLines(c, text, x, startY, maxW, lineH, baseFont, boldFont, baseColor, boldColor) {
        c.font = baseFont;
        var fullTranslated = pdfT(String(text || ""));
        var lines = wrapCanvasLines(c, fullTranslated, maxW);
        var numRe = isPdfEn()
          ? /(\d{1,3}(?:,\d{3})*(?:\.\d+)?(?:\s*\/\s*\d{1,3}(?:,\d{3})*)?(?:%|d\b|h\b|m\b|s\b|x\b)?)/g
          : /(\d{1,3}(?:,\d{3})*(?:\.\d+)?(?:\s*\/\s*\d{1,3}(?:,\d{3})*)?(?:%|건|개|회|시간|분|초))/g;
        lines.forEach(function (ln, li) {
          var ly = startY + li * lineH;
          var curX = x;
          var last = 0;
          numRe.lastIndex = 0;
          var m;
          while ((m = numRe.exec(ln)) !== null) {
            if (m.index > last) {
              var plainSeg = ln.slice(last, m.index);
              c.font = baseFont;
              c.fillStyle = baseColor || BRAND.body;
              c.fillText(plainSeg, curX, ly);
              curX += c.measureText(plainSeg).width;
            }
            var numSeg = m[0];
            c.font = boldFont;
            c.fillStyle = boldColor || BRAND.ink;
            c.fillText(numSeg, curX, ly);
            curX += c.measureText(numSeg).width;
            last = numRe.lastIndex;
          }
          if (last < ln.length) {
            c.font = baseFont;
            c.fillStyle = baseColor || BRAND.body;
            c.fillText(ln.slice(last), curX, ly);
          }
        });
        return lines.length;
      }

      function drawHatchedRect(c, rx, ry, rw, rh) {
        c.save();
        c.fillStyle = BRAND.mist;
        c.fillRect(rx, ry, rw, rh);
        c.beginPath();
        c.rect(rx, ry, rw, rh);
        c.clip();
        c.strokeStyle = "#CBD5E1";
        c.lineWidth = 1.1;
        for (var hx = rx - rh; hx < rx + rw + rh; hx += 8) {
          c.beginPath();
          c.moveTo(hx, ry + rh);
          c.lineTo(hx + rh, ry);
          c.stroke();
        }
        c.restore();
        c.strokeStyle = BRAND.ruleMid;
        c.lineWidth = 0.8;
        c.strokeRect(rx, ry, rw, rh);
      }

      function drawFdaiFallbackMark(c, x, py, w, h, alpha) {
        c.save();
        if (alpha !== undefined) c.globalAlpha = alpha;
        var g = c.createLinearGradient(x, py, x + w, py + h);
        g.addColorStop(0, "#94A3B8");
        g.addColorStop(0.55, "#64748B");
        g.addColorStop(1, "#334155");
        c.fillStyle = g;
        var sx = w / 64;
        var sy = h / 42;
        c.beginPath();
        c.moveTo(x + 12 * sx, py + 39 * sy);
        c.lineTo(x + 50 * sx, py + 39 * sy);
        c.arc(x + 50 * sx, py + 26 * sy, 13 * sy, Math.PI * 0.5, -Math.PI * 0.5, true);
        c.arc(x + 34 * sx, py + 15 * sy, 14 * sy, 0, Math.PI, true);
        c.arc(x + 15 * sx, py + 28 * sy, 11 * sy, -Math.PI * 0.6, Math.PI * 0.5, true);
        c.closePath();
        c.fill();
        c.restore();
      }

      function createDetailPage() {
        var pair = makePageCanvas();
        var cv = pair.cv;
        var c = pair.c;
        c.fillStyle = "#FFFFFF";
        c.fillRect(0, 0, W, H);
        canvases.push(cv);
        ctx = c;

        /* Clean Single-Rule Editorial Running Header (zero duplicate/colored top bars) */
        drawHLine(ctx, M, 52, W - M, BRAND.ruleDark, 1.2);
        ctx.fillStyle = BRAND.ink;
        ctx.font = "700 12.5px " + FONT_SANS;
        var brandW = drawTrackedText(ctx, "FDAI", M, 65, 1.4);
        ctx.fillStyle = BRAND.ruleMid;
        ctx.fillText("  |  ", M + brandW, 65);
        var titleX = M + brandW + ctx.measureText("  |  ").width;
        ctx.fillStyle = BRAND.muted;
        ctx.font = "600 12.5px " + FONT_SANS;
        ctx.fillText(cleanTitle, titleX, 65);

        var rightMeta = winLabel + "  ·  기준 " + genTime;
        ctx.font = "500 12px " + FONT_SANS;
        ctx.fillStyle = BRAND.soft;
        ctx.fillText(rightMeta, W - M - ctx.measureText(rightMeta).width, 66);
        drawHLine(ctx, M, 92, W - M, BRAND.ruleLight, 0.8);
        y = 122;
      }

      function ensureSpace(needH) {
        if (y + needH > H - 96) {
          createDetailPage();
        }
      }

      function drawSectionHeading(title, subRight, minBodyH, leadInsight) {
        secNo += 1;
        var leadH = leadInsight ? 30 : 0;
        ensureSpace(70 + leadH + (minBodyH || 90));
        bookmarks.push({ title: String(secNo).padStart(2, "0") + ". " + pdfT(title), pageIndex: canvases.length - 1 });

        ctx.fillStyle = BRAND.steelBlue;
        ctx.font = "700 12px " + FONT_SANS;
        drawTrackedText(ctx, "SECTION " + String(secNo).padStart(2, "0"), M, y, 1.8);
        y += 19;

        ctx.fillStyle = BRAND.ink;
        ctx.font = "700 22.5px " + FONT_SERIF;
        ctx.fillText(title, M, y);
        if (subRight) {
          ctx.fillStyle = BRAND.soft;
          ctx.font = "500 12px " + FONT_SANS;
          var sw = ctx.measureText(subRight).width;
          ctx.fillText(subRight, W - M - sw, y + 8);
        }
        y += 32;
        drawHLine(ctx, M, y, W - M, BRAND.ruleDark, 1.2);
        y += 14;
        if (leadInsight) {
          ctx.fillStyle = BRAND.muted;
          ctx.font = "500 13.5px " + FONT_SANS;
          var leadLines = wrapCanvasLines(ctx, fmtInlineNumbersKo(leadInsight), CW).slice(0, 2);
          leadLines.forEach(function (ll) {
            ctx.fillText(ll, M, y);
            y += 20;
          });
          y += 6;
        }
      }

      function drawStatusMarker(x, py, text, tone) {
        var pal = tonePal(tone);
        ctx.fillStyle = pal.bar;
        ctx.fillRect(x, py + 4, 6, 6);
        ctx.fillStyle = pal.fg;
        ctx.font = "700 12.5px " + FONT_SANS;
        ctx.fillText(text, x + 12, py);
      }

      /* ===================================================================== */
      /* PAGE 1: CALM DEEP SLATE EDITORIAL COVER (4-ZONE GOLDEN PROPORTION)    */
      /* ===================================================================== */
      (function renderEditorialCoverPage() {
        var pair = makePageCanvas();
        var cv = pair.cv;
        var c = pair.c;

        /* Matte Low-Saturation Calm Deep Slate background (no bright PPT cobalt wash) */
        var bgGrad = c.createLinearGradient(0, 0, W, H);
        bgGrad.addColorStop(0.0, BRAND.coverTop);
        bgGrad.addColorStop(0.52, BRAND.coverMid);
        bgGrad.addColorStop(1.0, BRAND.coverBot);
        c.fillStyle = bgGrad;
        c.fillRect(0, 0, W, H);

        /* Outer margin architectural hairlines only (zero vertical line cutting through title) */
        drawVLine(c, M, 56, H - 56, "rgba(226, 232, 240, 0.08)", 0.8);
        drawVLine(c, W - M, 56, H - 56, "rgba(226, 232, 240, 0.08)", 0.8);
        drawHLine(c, M, 168, W - M, "rgba(226, 232, 240, 0.14)", 0.8);

        /* Ultra-subtle top-right brand mark watermark (kept well clear of body copy) */
        if (logoImg && logoImg.naturalWidth > 0) {
          c.save();
          c.globalAlpha = 0.05;
          var wmW = 380;
          var wmH = Math.round(wmW * (logoImg.naturalHeight / logoImg.naturalWidth));
          c.drawImage(logoImg, W - M - wmW + 24, 210, wmW, wmH);
          c.restore();
        } else {
          drawFdaiFallbackMark(c, W - M - 360, 220, 360, 220, 0.05);
        }

        /* Zone 1: Top Publication Masthead (y = 78..154) */
        var logoY = 82;
        var textStartX = M + 20;
        if (logoImg && logoImg.naturalWidth > 0) {
          var lw = 58;
          var lh = Math.round(lw * (logoImg.naturalHeight / logoImg.naturalWidth));
          c.drawImage(logoImg, M + 20, logoY + 4, lw, lh);
          drawVLine(c, M + 20 + lw + 16, logoY + 6, logoY + lh + 2, "rgba(226, 232, 240, 0.25)", 1);
          textStartX = M + 20 + lw + 32;
        } else {
          drawFdaiFallbackMark(c, M + 20, logoY + 4, 54, 34, 0.9);
          drawVLine(c, M + 90, logoY + 6, logoY + 38, "rgba(226, 232, 240, 0.25)", 1);
          textStartX = M + 106;
        }
        c.fillStyle = "#F8FAFC";
        c.font = "700 21px " + FONT_SANS;
        drawTrackedText(c, "FDAI", textStartX, logoY + 2, 1.8);
        c.fillStyle = "#94A3B8";
        c.font = "600 12px " + FONT_SANS;
        drawTrackedText(c, "AUTONOMOUS CLOUD OPERATIONS", textStartX, logoY + 29, 1.1);

        /* Monochrome double-ruled edition stamp on top-right (zero colored top bar) */
        c.font = "700 12px " + FONT_SANS;
        var edW = Math.ceil(measureTrackedText(c, modeEditionCode, 1.4));
        var edX = W - M - 20 - edW;
        drawHLine(c, edX, logoY + 4, W - M - 20, "rgba(226, 232, 240, 0.45)", 1.2);
        c.fillStyle = "#E2E8F0";
        drawTrackedText(c, modeEditionCode, edX, logoY + 12, 1.4);
        c.font = "500 12px " + FONT_SANS;
        c.fillStyle = "#94A3B8";
        var docCodeLine = modeBadgeKo + "  ·  " + reportDocCode;
        c.fillText(docCodeLine, W - M - 20 - c.measureText(docCodeLine).width, logoY + 31);
        drawHLine(c, edX, logoY + 52, W - M - 20, "rgba(226, 232, 240, 0.18)", 0.8);

        /* Zone 2: Hero Editorial Title & BLUF Executive Verdict (y = 248..620) */
        var ty = 256;
        var innerX = M + 24;
        var innerCW = CW - 48;
        c.fillStyle = "#94A3B8";
        c.font = "700 12.5px " + FONT_SANS;
        var coverTrackLabel = pdfVariant === "detailed"
          ? "FDAI DETAILED OPERATIONAL REPORT  ·  상세 운영 · 거버넌스 보고서"
          : "FDAI EXECUTIVE SUMMARY  ·  운영 현황 요약 보고서";
        drawTrackedText(c, coverTrackLabel, innerX, ty, 1.4);
        ty += 32;

        c.fillStyle = "#F8FAFC";
        c.font = "700 48px " + FONT_SERIF;
        var coverTitleLines = wrapCanvasLines(c, cleanTitle, innerCW - 60).slice(0, 3);
        coverTitleLines.forEach(function (ln) {
          c.fillText(ln, innerX, ty);
          ty += 64;
        });

        ty += 12;
        c.fillStyle = "#CBD5E1";
        c.font = "400 17.5px " + FONT_SANS;
        var baseDesc = "변경 불가 운영 이력과 실시간 연결 자산 데이터를 기반으로 집계된 읽기 전용 운영 분석 보고서입니다.";
        var rawQual = String(rep.scopeQualifier || "").trim();
        var coverSub = (rawQual && rawQual.length > 16) ? (baseDesc + " (" + rawQual + ")") : baseDesc;
        wrapCanvasLines(c, fmtInlineNumbersKo(coverSub), innerCW - 40).slice(0, 2).forEach(function (ln) {
          c.fillText(ln, innerX, ty);
          ty += 28;
        });

        /* Executive Verdict Callout (top/bottom hairlines only, zero left colored rail) */
        var verdictRaw = highlights.length > 0
          ? fmtInlineNumbersKo(String(highlights[1] || highlights[0] || "").replace(/^[^:]{1,22}:\s*/, ""))
          : ("기간 " + winLabel + " 기준 " + scopeLabel + " 실제 운영 요약입니다.");
        ty += 34;
        drawHLine(c, innerX, ty, innerX + innerCW, "rgba(226, 232, 240, 0.34)", 1.2);
        ty += 18;
        c.fillStyle = "#94A3B8";
        c.font = "700 12px " + FONT_SANS;
        drawTrackedText(c, "KEY TAKEAWAY  ·  핵심 판단 요약", innerX, ty, 1.5);
        ty += 24;
        c.fillStyle = "#F1F5F9";
        c.font = "500 16px " + FONT_SANS;
        wrapCanvasLines(c, verdictRaw, innerCW - 16).slice(0, 3).forEach(function (vl) {
          c.fillText(vl, innerX, ty);
          ty += 25;
        });
        ty += 14;
        drawHLine(c, innerX, ty, innerX + innerCW, "rgba(226, 232, 240, 0.16)", 0.8);

        if (meta.sample_boundary) {
          ty += 18;
          c.fillStyle = "#FDE68A";
          c.font = "600 13.5px " + FONT_SANS;
          c.fillText("SAMPLE EDITION · 본 문서는 시연용 표본 데이터이며 실제 운영 원장을 입증하지 않습니다.", innerX, ty);
          ty += 28;
        }

        /* Zone 3: In This Report — Editorial Table of Contents (fills former dead void, no duplicate KPIs) */
        var tocY = Math.max(ty + 54, 720);
        c.fillStyle = "#94A3B8";
        c.font = "700 12px " + FONT_SANS;
        drawTrackedText(c, "IN THIS REPORT  ·  보고서 구성 안내", innerX, tocY, 1.6);
        tocY += 24;
        drawHLine(c, innerX, tocY, innerX + innerCW, "rgba(226, 232, 240, 0.28)", 1);
        tocY += 18;

        var tocEntries = [];
        if (highlights.length > 0 || scorecards.length > 0 || metrics.length > 0) {
          tocEntries.push({
            no: "01",
            title: "핵심 분석 요약 · 4대 운영 영역 · 자동화 통제 모드",
            desc: "규칙 기반 실제 수집 데이터 요약, 영역별 현황 및 최근 기간 통제 비중",
            page: "P.02"
          });
        }
        if (decisions.length > 0 || (Array.isArray(charts.scope_distribution) && charts.scope_distribution.length > 0) || (Array.isArray(charts.risk_breakdown) && charts.risk_breakdown.length > 0)) {
          tocEntries.push({
            no: "02",
            title: "우선 조치 · 승인 대기 및 시각화 분석",
            desc: "심각도 우선순위 기반 검토 요청 표, 리소스 그룹 자산 분포(상위 6개) 및 리스크 현황",
            page: "P.03"
          });
        }
        tocEntries.push({
          no: String(tocEntries.length + 1).padStart(2, "0"),
          title: "영역별 상세 점검 · 미수집 항목 및 문서 위변조 확인 정보",
          desc: "영역별 점검 결과 분해, 미수집 항목 보완 안내 및 SHA-256 문서 위변조 확인 코드",
          page: "P.0" + (tocEntries.length + 2)
        });
        if (pdfVariant === "detailed") {
          tocEntries.push({
            no: String(tocEntries.length + 1).padStart(2, "0"),
            title: "문제 리소스 상세 · 모니터링 자산 · 판테온 활동 · FDAI 원칙 증명",
            desc: "장애·코드 보안·승인 대기·이상 탐지 전체, Azure 자산 분포, 관측 커버리지 및 보관 정책",
            page: "P.0" + (tocEntries.length + 2) + "+"
          });
        }

        tocEntries.forEach(function (te, ti) {
          c.fillStyle = "#94A3B8";
          c.font = "700 22px " + FONT_SERIF;
          c.fillText(te.no, innerX, tocY + 2);

          c.fillStyle = "#F8FAFC";
          c.font = "600 16px " + FONT_SANS;
          c.fillText(te.title, innerX + 52, tocY);

          c.fillStyle = "#94A3B8";
          c.font = "400 13.5px " + FONT_SANS;
          c.fillText(te.desc, innerX + 52, tocY + 24);

          c.fillStyle = "#CBD5E1";
          c.font = "600 13px " + FONT_MONO;
          c.fillText(te.page, innerX + innerCW - c.measureText(te.page).width, tocY + 4);

          tocY += 62;
          if (ti < tocEntries.length - 1) {
            drawHLine(c, innerX, tocY - 12, innerX + innerCW, "rgba(226, 232, 240, 0.12)", 0.8);
          }
        });

        /* Detailed Cover: 5-Principle FDAI Constitutional Strip */
        if (pdfVariant === "detailed") {
          var pBarY = 1344;
          drawHLine(c, innerX, pBarY, innerX + innerCW, "rgba(226, 232, 240, 0.22)", 0.8);
          c.fillStyle = "#CBD5E1";
          c.font = "600 12px " + FONT_SANS;
          var pText = "Intent & Ontology-Grounded  ·  Deterministic-First  ·  Safely Autonomous  ·  Effect-Verified  ·  Zero-Substitution";
          c.fillText(pText, innerX, pBarY + 18);
        }

        /* Zone 4: Publication Metadata Table (Full-year timestamps, 4 balanced columns) */
        var my = 1410;
        drawHLine(c, innerX, my, innerX + innerCW, "rgba(226, 232, 240, 0.30)", 1.2);
        var metaCols = [
          { k: "분석 기간", v: winLabel },
          { k: "대상 범위", v: scopeLabel },
          { k: "기준 시각", v: genTime },
          { k: "기록 정상 여부", v: rep.integritySummary || (rep.status || "수집 완료") }
        ];
        var mColW = Math.floor(innerCW / 4);
        metaCols.forEach(function (mc, idx) {
          var mx = innerX + idx * mColW;
          var pl = idx === 0 ? 0 : 18;
          if (idx > 0) drawVLine(c, mx, my + 16, my + 86, "rgba(226, 232, 240, 0.14)", 0.8);
          c.fillStyle = "#94A3B8";
          c.font = "600 12px " + FONT_SANS;
          c.fillText(mc.k, mx + pl, my + 18);
          c.fillStyle = "#F8FAFC";
          c.font = "600 14px " + FONT_SANS;
          wrapCanvasLines(c, mc.v, mColW - pl - 12).slice(0, 2).forEach(function (vl, vli) {
            c.fillText(vl, mx + pl, my + 42 + vli * 20);
          });
        });

        /* Cover Bottom Colophon */
        var cyFoot = H - 102;
        drawHLine(c, innerX, cyFoot, innerX + innerCW, "rgba(226, 232, 240, 0.18)", 0.8);
        c.fillStyle = "#94A3B8";
        c.font = "500 12px " + FONT_SANS;
        c.fillText("발행: " + cleanTitle + "   ·   내보내기: " + exportedAt + "   ·   읽기 전용 · 내부 운영 검토용", innerX, cyFoot + 18);
        var hashShort = "SHA-256 " + String(hash).replace(/^sha256:/, "").slice(0, 16);
        c.font = "500 12px " + FONT_MONO;
        c.fillStyle = "#CBD5E1";
        c.fillText(hashShort, innerX + innerCW - c.measureText(hashShort).width, cyFoot + 18);

        canvases.push(cv);
      })();

      /* ===================================================================== */
      /* PAGE 2: EXECUTIVE SUMMARY · 4-PILLAR POSTURE · FIGURE 01 AUTONOMY     */
      /* ===================================================================== */
      createDetailPage();

      var scopeDist = Array.isArray(charts.scope_distribution) ? charts.scope_distribution : [];
      var autoDist = Array.isArray(charts.autonomy_breakdown) ? charts.autonomy_breakdown : [];
      var riskDist = Array.isArray(charts.risk_breakdown) ? charts.risk_breakdown : [];

      /* ===== SECTION 01: KEY FINDINGS (SERIF INDEX + BOLD NUMBERS + KPI ANCHOR) ===== */
      if (highlights.length > 0) {
        var sec1Lead = "실측 원장과 온톨로지 투영에서 도출된 핵심 운영 사실 3가지를 요약합니다.";
        drawSectionHeading("핵심 분석 요약", "결정론적 실측 사실 기반 · 종합 점수 합성 없음", 160, sec1Lead);
        var anchorColW = 196;
        var bodyMaxW = CW - 66 - anchorColW - 28;
        highlights.forEach(function (rawLine, idx) {
          var line = fmtInlineNumbersKo(String(rawLine || "").replace(/경영진·/g, "").replace(/경영진\s*/g, ""));
          var colonIdx = line.indexOf(":");
          var leadTopic = colonIdx > 0 && colonIdx < 24 ? line.slice(0, colonIdx).trim() : "";
          var restBody = leadTopic ? line.slice(colonIdx + 1).trim() : line;
          var anchor = extractFindingAnchor(line, idx);

          ctx.font = "400 14.5px " + FONT_SANS;
          var wrappedCount = wrapCanvasLines(ctx, restBody, bodyMaxW).length;
          var rowH = (leadTopic ? 24 : 0) + wrappedCount * 23 + 22;
          ensureSpace(rowH + 14);

          /* Editorial serif index numeral */
          ctx.fillStyle = BRAND.steelBlue;
          ctx.font = "700 25px " + FONT_SERIF;
          ctx.fillText(String(idx + 1).padStart(2, "0"), M, y + 2);

          var textY = y;
          if (leadTopic) {
            ctx.fillStyle = BRAND.ink;
            ctx.font = "700 15.5px " + FONT_SANS;
            ctx.fillText(leadTopic, M + 58, textY);
            textY += 24;
          }
          var drawnLines = drawRichBodyLines(
            ctx, restBody, M + 58, textY, bodyMaxW, 23,
            "400 14.5px " + FONT_SANS,
            "700 14.5px " + FONT_SANS,
            BRAND.body, BRAND.ink
          );
          textY += drawnLines * 23;

          /* Right-aligned KPI Anchor Callout separated by subtle hairline */
          var ax = W - M - anchorColW;
          drawVLine(ctx, ax - 16, y + 4, Math.max(y + 52, textY - 4), BRAND.ruleLight, 1);
          ctx.fillStyle = BRAND.ink;
          ctx.font = "700 17px " + FONT_SANS;
          var av = wrapCanvasLines(ctx, anchor.value, anchorColW)[0];
          ctx.fillText(av, W - M - ctx.measureText(av).width, y + 6);
          ctx.fillStyle = BRAND.soft;
          ctx.font = "500 12px " + FONT_SANS;
          ctx.fillText(anchor.caption, W - M - ctx.measureText(anchor.caption).width, y + 32);

          y = Math.max(y + 58, textY + 12);
          drawHLine(ctx, M, y, W - M, idx === highlights.length - 1 ? BRAND.ruleMid : BRAND.ruleLight, 0.8);
          y += 16;
        });
        y += 16;
      }

      /* ===== SECTION 02: 4-PILLAR EDITORIAL MATRIX (HONEST RATIO-ONLY METERS) ===== */
      if (scorecards.length > 0) {
        drawSectionHeading("4대 운영 영역 실측 현황", "실측 비율 지표만 막대 표기 · 미측정 항목 0 대체 금지", 280);
        var halfW = Math.floor(CW / 2);
        for (var si = 0; si < scorecards.length; si += 2) {
          var pairSc = scorecards.slice(si, si + 2);
          var cellH = 148;
          ensureSpace(cellH + 14);
          pairSc.forEach(function (sc, pi) {
            var sx = M + pi * halfW;
            var padX = pi === 0 ? 0 : 28;
            var innerW = halfW - padX - (pi === 0 ? 28 : 0);
            var pal = tonePal(sc.tone);
            if (pi === 1) {
              drawVLine(ctx, sx, y + 14, y + cellH - 14, BRAND.ruleLight, 0.8);
            }

            /* Crisp square dot + area label + scope */
            ctx.fillStyle = pal.bar;
            ctx.fillRect(sx + padX, y + 21, 7, 7);
            ctx.fillStyle = BRAND.muted;
            ctx.font = "700 13.5px " + FONT_SANS;
            ctx.fillText(sc.area || "", sx + padX + 15, y + 16);

            var sl = sc.scope_label || sc.scopeLabel || "";
            if (sl) {
              ctx.font = "500 12px " + FONT_SANS;
              ctx.fillStyle = BRAND.soft;
              ctx.fillText(sl, sx + padX + innerW - ctx.measureText(sl).width, y + 17);
            }

            /* Editorial bold headline metric */
            var hlTxt = fmtInlineNumbersKo(sc.headline || "—");
            ctx.fillStyle = BRAND.ink;
            ctx.font = "700 26px " + FONT_SANS;
            ctx.fillText(wrapCanvasLines(ctx, hlTxt, innerW)[0], sx + padX, y + 42);

            /* Honest visual indicator: proportional bar ONLY when genuine ratio exists, hatched when unmeasured, zero stray lines otherwise */
            var ratioInfo = extractScorecardRatio(sc);
            var barY = y + 82;
            var hasBar = false;
            if (ratioInfo.unmeasured) {
              drawHatchedRect(ctx, sx + padX, barY, innerW, 6);
              hasBar = true;
            } else if (ratioInfo.ratio !== null) {
              ctx.fillStyle = BRAND.surface;
              ctx.fillRect(sx + padX, barY, innerW, 5);
              ctx.fillStyle = pal.bar;
              ctx.fillRect(sx + padX, barY, Math.max(6, Math.round(innerW * ratioInfo.ratio)), 5);
              if (ratioInfo.label) {
                ctx.fillStyle = pal.fg;
                ctx.font = "600 12px " + FONT_SANS;
                ctx.fillText(ratioInfo.label, sx + padX + innerW - ctx.measureText(ratioInfo.label).width, y + 52);
              }
              hasBar = true;
            }

            /* Detail copy with clean thousands commas */
            var detailY = hasBar ? (y + 98) : (y + 84);
            ctx.fillStyle = BRAND.muted;
            ctx.font = "400 13px " + FONT_SANS;
            wrapCanvasLines(ctx, fmtInlineNumbersKo(sc.detail || ""), innerW).slice(0, 2).forEach(function (dl, dli) {
              ctx.fillText(dl, sx + padX, detailY + dli * 19);
            });
          });
          y += cellH;
          if (si + 2 < scorecards.length) {
            drawHLine(ctx, M, y, W - M, BRAND.ruleLight, 0.7);
          }
        }
        y += 26;
      } else if (metrics.length > 0) {
        drawSectionHeading("핵심 실측 지표", "미수집 항목 0 대체 금지", 160);
        var mCols = Math.min(3, metrics.length);
        var mW = Math.floor(CW / mCols);
        for (var mi = 0; mi < metrics.length; mi += mCols) {
          var mSlice = metrics.slice(mi, mi + mCols);
          var mH = 128;
          ensureSpace(mH + 14);
          mSlice.forEach(function (m, idx) {
            var cx = M + idx * mW;
            var pL = idx === 0 ? 0 : 22;
            var inW = mW - pL - (idx < mCols - 1 ? 20 : 0);
            if (idx > 0) drawVLine(ctx, cx, y + 14, y + mH - 14, BRAND.ruleLight, 0.8);
            ctx.fillStyle = BRAND.muted;
            ctx.font = "600 13.5px " + FONT_SANS;
            ctx.fillText(wrapCanvasLines(ctx, m.k, inW)[0], cx + pL, y + 18);
            ctx.fillStyle = m.unavail ? BRAND.soft : BRAND.ink;
            ctx.font = "700 25px " + FONT_SANS;
            ctx.fillText(wrapCanvasLines(ctx, fmtInlineNumbersKo(m.v), inW)[0], cx + pL, y + 46);
            ctx.fillStyle = BRAND.soft;
            ctx.font = "400 12.5px " + FONT_SANS;
            wrapCanvasLines(ctx, fmtInlineNumbersKo(m.note), inW).slice(0, 2).forEach(function (nl, nli) {
              ctx.fillText(nl, cx + pL, y + 84 + nli * 18);
            });
          });
          y += mH;
          drawHLine(ctx, M, y, W - M, BRAND.ruleMid, 0.8);
        }
        y += 28;
      }

      /* ===== FIGURE 01 ON PAGE 2: AUTONOMY CONTROL MODE BREAKDOWN (BALANCES PAGE 2 DENSITY) ===== */
      if (autoDist.length > 0) {
        ensureSpace(176);
        figNo += 1;
        ctx.fillStyle = BRAND.steelBlue;
        ctx.font = "700 12px " + FONT_SANS;
        drawTrackedText(ctx, "FIGURE " + String(figNo).padStart(2, "0"), M, y, 1.8);
        y += 18;
        ctx.fillStyle = BRAND.ink;
        ctx.font = "700 16px " + FONT_SANS;
        ctx.fillText("자율 운영 통제 모드 구성 (" + winLabel + ")", M, y);
        var totalAuto = autoDist.reduce(function (acc, x) { return acc + Number(x.value || 0); }, 0);
        var totTxt = "총 " + fmtNum(totalAuto) + "건 실측";
        ctx.fillStyle = BRAND.muted;
        ctx.font = "600 12.5px " + FONT_SANS;
        ctx.fillText(totTxt, W - M - ctx.measureText(totTxt).width, y + 2);
        y += 23;
        ctx.fillStyle = BRAND.soft;
        ctx.font = "400 12px " + FONT_SANS;
        ctx.fillText("단위: 건 · 최근 기간 내 변경 불가 운영 이력의 실행 모드별 분포", M, y);
        y += 24;

        var barH = 26;
        if (totalAuto <= 0) {
          drawHatchedRect(ctx, M, y, CW, barH);
        } else {
          ctx.fillStyle = BRAND.surface;
          ctx.fillRect(M, y, CW, barH);
          var curX = M;
          autoDist.forEach(function (seg) {
            var v = Number(seg.value || 0);
            if (v <= 0) return;
            var frac = v / totalAuto;
            var sw = Math.max(8, Math.round(frac * CW));
            if (curX + sw > M + CW) sw = M + CW - curX;
            ctx.fillStyle = tonePal(seg.tone).bar;
            ctx.fillRect(curX, y, sw, barH);
            if (sw >= 170) {
              var inlineLbl = seg.label + "  " + Math.round(frac * 100) + "% (" + fmtNum(v) + "건)";
              ctx.fillStyle = "#FFFFFF";
              ctx.font = "600 12px " + FONT_SANS;
              ctx.fillText(inlineLbl, curX + 12, y + 6);
            }
            curX += sw;
          });
        }
        y += barH + 14;

        /* Structured 3-column quantitative legend */
        var legColW = Math.floor(CW / Math.max(1, autoDist.length));
        autoDist.forEach(function (seg, li) {
          var lx = M + li * legColW;
          var pal = tonePal(seg.tone);
          var pct = totalAuto > 0 ? ((Number(seg.value || 0) / totalAuto) * 100).toFixed(1).replace(/\.0$/, "") + "%" : "0%";
          ctx.fillStyle = pal.bar;
          ctx.fillRect(lx, y + 4, 8, 8);
          ctx.fillStyle = BRAND.ink;
          ctx.font = "600 12.5px " + FONT_SANS;
          ctx.fillText(seg.label, lx + 14, y);
          ctx.fillStyle = BRAND.muted;
          ctx.font = "500 12px " + FONT_SANS;
          ctx.fillText(fmtNum(seg.value || 0) + "건 (" + pct + ")", lx + 14, y + 18);
        });
        y += 44;
        ctx.fillStyle = BRAND.soft;
        ctx.font = "400 12px " + FONT_SANS;
        ctx.fillText("출처: FDAI 변경 불가 운영 이력 (기준: " + genTime + ")", M, y);
        y += 22;
      }

      /* ===================================================================== */
      /* PAGE 3: ACTIONABLE GOVERNANCE & VISUAL ANALYTICS (INTENTIONAL SPREAD) */
      /* ===================================================================== */
      if (decisions.length > 0 && y > 420) {
        createDetailPage();
      }

      /* ===== SECTION 03: PRIORITIZED DECISIONS & REVIEW TABLE (BOOKTABS · MICRO-HAIRLINE) ===== */
      if (decisions.length > 0) {
        var sec3Lead = "진행 중 장애 및 고위험 승인 대기 항목을 우선순위 순으로 정렬했습니다.";
        drawSectionHeading("주요 승인 대기 · 검토 요청 사항", "심각도 우선 정렬 · 승인 대기와 검토 권고 분리", 170, sec3Lead);
        var dCols = [132, Math.floor(CW * 0.34), Math.floor(CW * 0.32), CW - 132 - Math.floor(CW * 0.34) - Math.floor(CW * 0.32)];
        var dHeads = ["구분 · 심각도", "결정 · 검토 사항", "핵심 사유 및 영향", "담당 · 시점"];
        function drawDecHeader() {
          ensureSpace(46);
          drawHLine(ctx, M, y, W - M, BRAND.ruleDark, 1.2);
          ctx.fillStyle = BRAND.mist;
          ctx.fillRect(M, y + 2, CW, 34);
          ctx.fillStyle = BRAND.ink;
          ctx.font = "700 12px " + FONT_SANS;
          var hx = M;
          dHeads.forEach(function (h, hi) {
            drawTrackedText(ctx, h, hx + 8, y + 14, 0.5);
            hx += dCols[hi];
          });
          y += 38;
          drawHLine(ctx, M, y, W - M, BRAND.ruleMid, 0.8);
        }
        drawDecHeader();

        var hasHilApprovalRow = false;
        decisions.forEach(function (dec, di) {
          var isHil = String(dec.kind || "") === "승인 대기";
          if (isHil) hasHilApprovalRow = true;
          var rawDue = dec.due_at || dec.dueAt || "";
          var dueDateObj = parseIsoDateSafe(rawDue);
          var dueDisp;
          if (dueDateObj) {
            var shortStr = fmtPdfDateShort(rawDue);
            if (isHil && genDateObj && dueDateObj.getTime() < genDateObj.getTime()) {
              var overDays = Math.max(1, Math.floor((genDateObj.getTime() - dueDateObj.getTime()) / 86400000));
              dueDisp = "기한 초과 (+" + overDays + "일)\n" + shortStr;
            } else if (dec.timeKind === "opened" || (!isHil && genDateObj && dueDateObj.getTime() < genDateObj.getTime())) {
              dueDisp = "발생 " + shortStr;
            } else {
              dueDisp = "만료 " + shortStr;
            }
          } else {
            dueDisp = rawDue || "기한 미지정";
          }

          var cleanDecTitle = humanizePdfTechText(dec.title || "—");
          var cleanReason = humanizePdfTechText(dec.reason || "").replace(/^심각도\s*[가-힣]+\s*·\s*/, "");
          var cleanImpact = humanizePdfTechText(dec.impact || "");
          var reasonFull = cleanReason + (cleanImpact ? (" · " + cleanImpact) : "");
          var cleanOwner = humanizePdfTechText(dec.owner || "담당 미지정");
          var ownerFull = cleanOwner + "\n" + dueDisp;
          var sevLbl = dec.severity || (String(dec.reason || "").match(/심각도\s*([가-힣]+)/) || ["", ""])[1] || (dec.tone === "sec" ? "높음" : "보통");

          ctx.font = "500 13.5px " + FONT_SANS;
          var c1 = wrapCanvasLines(ctx, cleanDecTitle, dCols[1] - 18);
          ctx.font = "400 13px " + FONT_SANS;
          var c2 = wrapCanvasLines(ctx, reasonFull, dCols[2] - 18);
          ctx.font = "500 12.5px " + FONT_SANS;
          var c3 = wrapCanvasLines(ctx, ownerFull, dCols[3] - 16);
          var maxL = Math.max(c1.length, c2.length, c3.length, 2);
          var rH = Math.max(58, maxL * 21 + 26);
          if (y + rH > H - 96) {
            drawHLine(ctx, M, y, W - M, BRAND.ruleDark, 1.2);
            createDetailPage();
            drawDecHeader();
          }

          drawStatusMarker(M + 8, y + 14, dec.kind || "검토 권고", dec.tone || "human");
          ctx.fillStyle = BRAND.soft;
          ctx.font = "500 12px " + FONT_SANS;
          ctx.fillText("심각도 " + sevLbl, M + 20, y + 34);

          var x1 = M + dCols[0];
          ctx.fillStyle = BRAND.ink;
          ctx.font = "600 13.5px " + FONT_SANS;
          c1.forEach(function (ln, li) { ctx.fillText(ln, x1 + 8, y + 13 + li * 21); });
          var x2 = x1 + dCols[1];
          ctx.fillStyle = BRAND.body;
          ctx.font = "400 13px " + FONT_SANS;
          c2.forEach(function (ln, li) { ctx.fillText(ln, x2 + 8, y + 13 + li * 21); });
          var x3 = x2 + dCols[2];
          c3.forEach(function (ln, li) {
            var isOverdueLn = ln.indexOf("기한 초과") === 0;
            ctx.fillStyle = isOverdueLn ? TONE_COLOR.sec.fg : (li === 0 ? BRAND.body : BRAND.soft);
            ctx.font = (isOverdueLn ? "700 " : (li === 0 ? "500 " : "400 ")) + "12.5px " + FONT_SANS;
            ctx.fillText(ln, x3 + 8, y + 13 + li * 20);
          });
          y += rH;
          drawHLine(ctx, M, y, W - M, di === decisions.length - 1 ? BRAND.ruleDark : BRAND.ruleLight, di === decisions.length - 1 ? 1.2 : 0.7);
        });
        if (hasHilApprovalRow) {
          y += 10;
          ctx.fillStyle = BRAND.soft;
          ctx.font = "400 12px " + FONT_SANS;
          ctx.fillText("* 승인 원칙: 미응답 항목은 자동 승인되지 않으며, 모든 승인 대기 항목은 담당자의 직접 승인 또는 반려가 필요합니다.", M, y);
          y += 22;
        }
        y += 20;
      }

      /* ===== SECTION 04: VISUAL ANALYTICS (NON-CROSSING GRIDLINES · X-AXIS TICKS · % SHARES · SOURCES) ===== */
      if (scopeDist.length > 0 || riskDist.length > 0) {
        var totalObservedAssets = 0;
        scorecards.forEach(function (sc) {
          var m = String(sc.headline || "").match(/([\d,]+)\s*개\s*자산/);
          if (m) totalObservedAssets = Number(m[1].replace(/,/g, "")) || 0;
        });
        if (!totalObservedAssets) {
          metrics.forEach(function (mt) {
            if (/자산|리소스/.test(String(mt.k || ""))) {
              var m2 = String(mt.v || "").match(/([\d,]+)/);
              if (m2) totalObservedAssets = Number(m2[1].replace(/,/g, "")) || 0;
            }
          });
        }

        function niceAxisMax(v) {
          var n = Math.max(1, Number(v || 1));
          if (n <= 10) return Math.ceil(n / 2) * 2;
          if (n <= 60) return Math.ceil(n / 10) * 10;
          if (n <= 200) return Math.ceil(n / 25) * 25;
          var mag = Math.pow(10, Math.floor(Math.log10(n)));
          return Math.ceil(n / (mag * 0.5)) * (mag * 0.5);
        }

        function drawEditorialBarFigure(cx, cy, bw, title, baseSubtitle, items, defaultTone, sourceNote, opts) {
          opts = opts || {};
          figNo += 1;
          ctx.fillStyle = BRAND.steelBlue;
          ctx.font = "700 12px " + FONT_SANS;
          drawTrackedText(ctx, "FIGURE " + String(figNo).padStart(2, "0"), cx, cy, 1.8);
          ctx.fillStyle = BRAND.ink;
          ctx.font = "700 15.5px " + FONT_SANS;
          ctx.fillText(title, cx, cy + 19);

          var list = items.slice(0, 6);
          var hasUnmeasured = list.some(function (it) { return it.value === null || it.value === undefined; });
          var subtitle = baseSubtitle + (hasUnmeasured ? " · 미측정 항목은 해치 트랙 표기" : "");
          ctx.fillStyle = BRAND.soft;
          ctx.font = "400 12px " + FONT_SANS;
          ctx.fillText(subtitle, cx, cy + 41);

          /* Left-label (36%) + Right-plot (64%) -> vertical gridlines NEVER cross label text */
          var labelW = Math.round(bw * 0.36);
          var valColW = opts.showPct ? 96 : 64;
          var plotX = cx + labelW + 10;
          var plotW = Math.max(100, bw - labelW - 10 - valColW - 8);
          var plotTop = cy + 68;
          var rowStep = 36;
          var plotH = list.length * rowStep;

          var rawMax = 1;
          list.forEach(function (it) {
            if (typeof it.value === "number" && it.value > rawMax) rawMax = it.value;
          });
          var axisMax = niceAxisMax(rawMax);

          /* Vertical reference gridlines strictly inside plot area */
          [0, 0.25, 0.5, 0.75, 1.0].forEach(function (ratio) {
            var gx = plotX + Math.round(plotW * ratio);
            drawVLine(ctx, gx, plotTop - 4, plotTop + plotH - 4, ratio === 0 ? BRAND.ruleMid : BRAND.ruleLight, ratio === 0 ? 1 : 0.7);
          });

          var iy = plotTop;
          list.forEach(function (it) {
            var isNull = it.value === null || it.value === undefined;
            var valNum = isNull ? 0 : Number(it.value || 0);
            var pal = tonePal(it.tone || defaultTone || "auto");

            ctx.fillStyle = BRAND.body;
            ctx.font = "500 12.5px " + FONT_SANS;
            var lbl = wrapCanvasLines(ctx, it.label || "-", labelW - 4)[0];
            ctx.fillText(lbl, cx, iy + 5);

            var barTop = iy + 7;
            var barH = 12;
            if (isNull) {
              drawHatchedRect(ctx, plotX, barTop, plotW, barH);
            } else {
              ctx.fillStyle = BRAND.surface;
              ctx.fillRect(plotX, barTop, plotW, barH);
              if (valNum > 0) {
                var fillW = Math.max(8, Math.round((valNum / axisMax) * plotW));
                ctx.fillStyle = pal.bar;
                ctx.fillRect(plotX, barTop, Math.min(plotW, fillW), barH);
              }
            }

            var valTxt = isNull ? "미측정" : (fmtNum(valNum) + (it.unit || ""));
            if (!isNull && opts.showPct && opts.totalDenom > 0) {
              valTxt += " (" + ((valNum / opts.totalDenom) * 100).toFixed(1) + "%)";
            }
            ctx.fillStyle = isNull ? BRAND.soft : BRAND.ink;
            ctx.font = "700 12px " + FONT_SANS;
            ctx.fillText(valTxt, cx + bw - ctx.measureText(valTxt).width, iy + 6);
            iy += rowStep;
          });

          /* X-axis bottom baseline & numeric scale ticks (0, mid, max) */
          var axisY = plotTop + plotH - 4;
          drawHLine(ctx, plotX, axisY, plotX + plotW, BRAND.ruleMid, 0.9);
          var ticks = [
            { r: 0, v: "0" },
            { r: 0.5, v: fmtNum(Math.round(axisMax * 0.5)) },
            { r: 1.0, v: fmtNum(axisMax) }
          ];
          ctx.fillStyle = BRAND.soft;
          ctx.font = "500 12px " + FONT_MONO;
          ticks.forEach(function (tk) {
            var tx = plotX + Math.round(plotW * tk.r);
            var tw = ctx.measureText(tk.v).width;
            var drawX = tk.r === 0 ? tx : (tk.r === 1 ? (tx - tw) : (tx - tw / 2));
            ctx.fillText(tk.v, drawX, axisY + 5);
          });

          var footY = axisY + 24;
          if (opts.summaryNote) {
            ctx.fillStyle = BRAND.muted;
            ctx.font = "500 12px " + FONT_SANS;
            wrapCanvasLines(ctx, opts.summaryNote, bw).slice(0, 2).forEach(function (sn) {
              ctx.fillText(sn, cx, footY);
              footY += 17;
            });
          }
          if (opts.takeawayTitle && opts.takeawayBody) {
            footY += 8;
            drawHLine(ctx, cx, footY, cx + bw, BRAND.ruleMid, 0.8);
            footY += 10;
            ctx.fillStyle = BRAND.steelBlue;
            ctx.font = "700 12px " + FONT_SANS;
            drawTrackedText(ctx, opts.takeawayTitle, cx, footY, 1.2);
            footY += 18;
            ctx.fillStyle = BRAND.body;
            ctx.font = "400 12.5px " + FONT_SANS;
            wrapCanvasLines(ctx, opts.takeawayBody, bw).slice(0, 3).forEach(function (tb) {
              ctx.fillText(tb, cx, footY);
              footY += 18;
            });
            footY += 4;
          }
          if (sourceNote) {
            ctx.fillStyle = BRAND.soft;
            ctx.font = "400 12px " + FONT_SANS;
            ctx.fillText("출처: " + sourceNote, cx, footY + 4);
            footY += 20;
          }
          return footY - cy;
        }

        var top6Sum = scopeDist.slice(0, 6).reduce(function (a, x) { return a + Number(x.value || 0); }, 0);
        var effectiveTotalAssets = Math.max(totalObservedAssets, top6Sum);
        var scopeSummaryNote = effectiveTotalAssets > 0 && scopeDist.length > 0
          ? ("상위 " + Math.min(6, scopeDist.length) + "개 그룹이 전체 " + fmtNum(effectiveTotalAssets) + "개 자산 중 " + fmtNum(top6Sum) + "개(" + ((top6Sum / effectiveTotalAssets) * 100).toFixed(1) + "%) 차지" + (effectiveTotalAssets > top6Sum ? (" · 기타 " + fmtNum(effectiveTotalAssets - top6Sum) + "개") : ""))
          : "";
        var topRisk = riskDist.slice().sort(function (a, b) { return Number(b.value || 0) - Number(a.value || 0); })[0];
        var riskTakeaway = topRisk
          ? ("가장 높은 비중은 '" + topRisk.label + "' (" + fmtNum(topRisk.value || 0) + "건)이며, 1~2건 소수 항목도 진행 중 장애 여부를 우선 확인해야 합니다.")
          : "실측된 주요 운영·보안 리스크 항목이 집계되었습니다.";

        var firstChartNeed = Math.max(scopeDist.length, riskDist.length, 4) * 38 + 140;
        var sec4Lead = "리소스 그룹별 자산 집중도와 주요 운영·보안 리스크 분포를 비교합니다.";
        drawSectionHeading("시각화 분석", "기준 시각 " + genTime, firstChartNeed, sec4Lead);

        if (scopeDist.length > 0 && riskDist.length > 0) {
          var colGap = 40;
          var figHalfW = Math.floor((CW - colGap) / 2);
          var leftH = drawEditorialBarFigure(
            M, y, figHalfW,
            "리소스 그룹별 자산 분포 (Top 6)",
            "단위: 개 · 온톨로지 실측 인벤토리",
            scopeDist, "auto",
            "FDAI 온톨로지 인벤토리 (" + genTime + ")",
            { showPct: effectiveTotalAssets > 0, totalDenom: effectiveTotalAssets, summaryNote: scopeSummaryNote }
          );
          var rightH = drawEditorialBarFigure(
            M + figHalfW + colGap, y, figHalfW,
            "주요 운영 · 보안 리스크 현황",
            "단위: 건 · 실시간 운영·보안 집계",
            riskDist, "sec",
            "FDAI 보안·승인·장애 투영 (" + genTime + ")",
            { takeawayTitle: "KEY TAKEAWAY · 핵심 해석", takeawayBody: riskTakeaway }
          );
          var maxFigH = Math.max(leftH, rightH);
          drawVLine(ctx, M + figHalfW + Math.floor(colGap / 2), y, y + maxFigH - 6, BRAND.ruleLight, 0.8);
          y += maxFigH + 18;
        } else if (scopeDist.length > 0) {
          var sH = drawEditorialBarFigure(
            M, y, CW,
            "리소스 그룹별 자산 분포",
            "단위: 개 · 온톨로지 실측 인벤토리",
            scopeDist, "auto",
            "FDAI 온톨로지 인벤토리 (" + genTime + ")",
            { showPct: effectiveTotalAssets > 0, totalDenom: effectiveTotalAssets, summaryNote: scopeSummaryNote }
          );
          y += sH + 18;
        } else if (riskDist.length > 0) {
          var rH2 = drawEditorialBarFigure(
            M, y, CW,
            "주요 운영 · 보안 리스크 현황",
            "단위: 건 · 실시간 운영·보안 집계",
            riskDist, "sec",
            "FDAI 보안·승인·장애 투영 (" + genTime + ")",
            { takeawayTitle: "KEY TAKEAWAY · 핵심 해석", takeawayBody: riskTakeaway }
          );
          y += rH2 + 18;
        }
      }

      /* ===================================================================== */
      /* PAGE 4: VERIFICATION AUDIT · BLIND SPOTS · PROVENANCE COLOPHON        */
      /* ===================================================================== */
      if (canvases.length >= 3 && y > 480 && (rows.length > 0 || blindSpots.length > 0)) {
        createDetailPage();
      }

      /* ===== SECTION 05: VERIFICATION BREAKDOWN TABLE (AGENT ROLES · STATUS · NO BROKEN MONO KOREAN) ===== */
      var formattedRowTimes = rows.map(function (rw) {
        return parseIsoDateSafe(rw.asOf) ? fmtPdfDateShort(rw.asOf) : (rw.asOf || "—");
      });
      var allRowsSameTime = formattedRowTimes.length > 1 && formattedRowTimes.every(function (t) { return t === formattedRowTimes[0]; });
      var sec5Right = allRowsSameTime ? ("확인 시각: " + formattedRowTimes[0] + " KST") : "실제 운영 데이터 기준 (읽기 전용)";
      drawSectionHeading("단계별 검증 · 항목 분해 표", sec5Right, 150);

      var colWidths = allRowsSameTime
        ? [Math.floor(CW * 0.24), Math.floor(CW * 0.23), Math.floor(CW * 0.40), CW - Math.floor(CW * 0.24) - Math.floor(CW * 0.23) - Math.floor(CW * 0.40)]
        : [Math.floor(CW * 0.23), Math.floor(CW * 0.21), Math.floor(CW * 0.37), CW - Math.floor(CW * 0.23) - Math.floor(CW * 0.21) - Math.floor(CW * 0.37)];
      var headers = allRowsSameTime
        ? ["검증 항목", "담당 에이전트 · 역할", "실측 결과 요약", "검증 상태"]
        : ["검증 항목", "담당 에이전트 · 역할", "실측 결과 요약", "기준 시각 (KST)"];

      function classifyVerifyRowStatus(resTxt) {
        var s = String(resTxt || "");
        if (/결손\s*[1-9]|경고|위변조|실패/.test(s)) return { label: "확인 필요", tone: "sec" };
        if (/진행 중\s*[1-9]|승인 대기\s*[1-9]|중요·높음\s*[1-9]/.test(s)) return { label: "주의 · 검토", tone: "human" };
        if (/미측정|미수집/.test(s)) return { label: "미측정", tone: "neutral" };
        return { label: "정상 검증", tone: "live" };
      }

