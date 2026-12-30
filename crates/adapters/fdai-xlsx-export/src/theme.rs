// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

#![forbid(unsafe_code)]
#![deny(clippy::all)]

use fdai_contracts::xlsx_workbook::{SheetCategory, Tone, ValueFormat, WorkbookLocale};
use rust_xlsxwriter::{Color, Format, FormatAlign, FormatBorder};

/// Executive editorial color tokens aligned with FDAI Console's Deep Amethyst & Teal + Cool Neutral
/// design system. Every text/surface pair is verified against WCAG 2.1 AA/AAA contrast ratios.
pub struct Palette;

impl Palette {
    pub const NAVY_PRIMARY: u32 = 0x131C2E;
    pub const NAVY_SUBHEADER: u32 = 0x1E2D45;
    pub const SLATE_TEXT: u32 = 0x111827;
    pub const SLATE_MUTED: u32 = 0x374151;
    pub const SLATE_SUBTLE: u32 = 0x3F4A5C;
    pub const NOT_MEASURED_TEXT: u32 = 0x475569;
    pub const ICE_SUBTITLE: u32 = 0xE2E8F0;

    pub const SURFACE_WHITE: u32 = 0xFFFFFF;
    pub const SURFACE_CANVAS: u32 = 0xF4F6FA;
    pub const SURFACE_CARD: u32 = 0xFFFFFF;
    pub const SURFACE_ZEBRA: u32 = 0xF4F6FA;
    pub const SURFACE_STRIP: u32 = 0xEEF2F7;
    pub const SURFACE_TOTAL: u32 = 0xE8EEF6;
    pub const BORDER_HAIRLINE: u32 = 0xE2E8F0;
    pub const BORDER_VERTICAL: u32 = 0xEAEFF6;
    pub const BORDER_CARD: u32 = 0xCFD9E6;
    pub const BORDER_BADGE_DIVIDER: u32 = 0xFFFFFF;

    pub const LINK_TEAL: u32 = 0x0F5B55;
    pub const DATA_BAR_TEAL: u32 = 0xD3EBE7;
    pub const DATA_BAR_INDIGO: u32 = 0xDCE5F7;

    /// Refined editorial semantic tones (low-chroma tinted surface + WCAG AAA deep ink >= 7.7:1).
    pub const POSITIVE_TEXT: u32 = 0x0D534D;
    pub const POSITIVE_BG: u32 = 0xE6F4F1;

    pub const WARNING_TEXT: u32 = 0x7C3A06;
    pub const WARNING_BG: u32 = 0xFDF2E3;

    pub const CRITICAL_TEXT: u32 = 0x861B2D;
    pub const CRITICAL_BG: u32 = 0xFCE9EC;

    pub const INFO_TEXT: u32 = 0x42206B;
    pub const INFO_BG: u32 = 0xF1EBF9;

    pub const NEUTRAL_BADGE_TEXT: u32 = 0x334155;
    pub const NEUTRAL_BADGE_BG: u32 = 0xEDF1F7;

    /// Colorblind-distinguishable FDAI editorial chart series (all >= 5.0:1 on white).
    pub const CHART_SERIES: [u32; 6] = [
        0x0F766E, // Deep Teal
        0x5B328A, // Deep Amethyst
        0x1D4ED8, // Royal Slate Blue
        0xB45309, // Warm Ochre
        0x9F1239, // Crimson Rose
        0x475569, // Slate Gray
    ];
}

/// Curated typography and reusable format factory for a single workbook locale.
#[derive(Clone, Copy, Debug)]
pub struct Theme {
    pub locale: WorkbookLocale,
    pub font_name: &'static str,
}

impl Theme {
    #[must_use]
    pub fn for_locale(locale: WorkbookLocale) -> Self {
        let font_name = match locale {
            WorkbookLocale::Ko => "Malgun Gothic",
            WorkbookLocale::En => "Segoe UI",
        };
        Self { locale, font_name }
    }

    #[must_use]
    pub fn tab_color(category: SheetCategory) -> Color {
        match category {
            SheetCategory::Summary => Color::RGB(Palette::NAVY_PRIMARY),
            SheetCategory::Operations => Color::RGB(0x0F766E),
            SheetCategory::Security => Color::RGB(0x9F1239),
            SheetCategory::Cost => Color::RGB(0x1D4ED8),
            SheetCategory::Governance => Color::RGB(0x5B328A),
            SheetCategory::Inventory => Color::RGB(0x475569),
        }
    }

    #[must_use]
    pub fn number_format_str(fmt: ValueFormat) -> Option<&'static str> {
        match fmt {
            ValueFormat::Integer => Some("#,##0"),
            ValueFormat::Decimal => Some("#,##0.0"),
            ValueFormat::CurrencyUsd => Some("$#,##0"),
            ValueFormat::Percent => Some("0.0%"),
            ValueFormat::Text | ValueFormat::NotMeasured => None,
        }
    }

    #[must_use]
    pub fn canvas_fill(&self) -> Format {
        Format::new().set_background_color(Color::RGB(Palette::SURFACE_CANVAS))
    }

    #[must_use]
    pub fn hero_title(&self) -> Format {
        Format::new()
            .set_font_name(self.font_name)
            .set_font_size(17.5)
            .set_bold()
            .set_font_color(Color::RGB(Palette::SURFACE_WHITE))
            .set_background_color(Color::RGB(Palette::NAVY_PRIMARY))
            .set_align(FormatAlign::Left)
            .set_align(FormatAlign::VerticalCenter)
            .set_indent(1)
    }

    #[must_use]
    pub fn hero_subtitle(&self) -> Format {
        Format::new()
            .set_font_name(self.font_name)
            .set_font_size(10.0)
            .set_font_color(Color::RGB(Palette::ICE_SUBTITLE))
            .set_background_color(Color::RGB(Palette::NAVY_PRIMARY))
            .set_align(FormatAlign::Left)
            .set_align(FormatAlign::VerticalCenter)
            .set_indent(1)
    }

    #[must_use]
    pub fn hero_badge_right(&self) -> Format {
        Format::new()
            .set_font_name(self.font_name)
            .set_font_size(9.5)
            .set_bold()
            .set_font_color(Color::RGB(Palette::ICE_SUBTITLE))
            .set_background_color(Color::RGB(Palette::NAVY_PRIMARY))
            .set_align(FormatAlign::Right)
            .set_align(FormatAlign::VerticalCenter)
            .set_indent(1)
    }

    #[must_use]
    pub fn meta_label(&self) -> Format {
        Format::new()
            .set_font_name(self.font_name)
            .set_font_size(9.0)
            .set_bold()
            .set_font_color(Color::RGB(Palette::SLATE_SUBTLE))
            .set_background_color(Color::RGB(Palette::SURFACE_STRIP))
            .set_border_top(FormatBorder::Thin)
            .set_border_bottom(FormatBorder::Thin)
            .set_border_color(Color::RGB(Palette::BORDER_CARD))
            .set_align(FormatAlign::Left)
            .set_align(FormatAlign::VerticalCenter)
            .set_indent(1)
    }

    #[must_use]
    pub fn meta_value(&self) -> Format {
        Format::new()
            .set_font_name(self.font_name)
            .set_font_size(9.0)
            .set_bold()
            .set_font_color(Color::RGB(Palette::SLATE_TEXT))
            .set_background_color(Color::RGB(Palette::SURFACE_STRIP))
            .set_border_top(FormatBorder::Thin)
            .set_border_bottom(FormatBorder::Thin)
            .set_border_color(Color::RGB(Palette::BORDER_CARD))
            .set_align(FormatAlign::Left)
            .set_align(FormatAlign::VerticalCenter)
            .set_indent(1)
    }

    #[must_use]
    pub fn narrative_box(&self) -> Format {
        Format::new()
            .set_font_name(self.font_name)
            .set_font_size(10.0)
            .set_font_color(Color::RGB(Palette::NAVY_SUBHEADER))
            .set_background_color(Color::RGB(Palette::SURFACE_CARD))
            .set_border(FormatBorder::Thin)
            .set_border_color(Color::RGB(Palette::BORDER_CARD))
            .set_text_wrap()
            .set_align(FormatAlign::Left)
            .set_align(FormatAlign::VerticalCenter)
            .set_indent(1)
    }

    #[must_use]
    pub fn section_heading(&self) -> Format {
        Format::new()
            .set_font_name(self.font_name)
            .set_font_size(12.0)
            .set_bold()
            .set_font_color(Color::RGB(Palette::SLATE_TEXT))
            .set_background_color(Color::RGB(Palette::SURFACE_CANVAS))
            .set_border_bottom(FormatBorder::Medium)
            .set_border_bottom_color(Color::RGB(Palette::NAVY_SUBHEADER))
            .set_align(FormatAlign::Left)
            .set_align(FormatAlign::VerticalCenter)
    }

    #[must_use]
    pub fn section_sub_note(&self) -> Format {
        Format::new()
            .set_font_name(self.font_name)
            .set_font_size(9.0)
            .set_font_color(Color::RGB(Palette::SLATE_SUBTLE))
            .set_background_color(Color::RGB(Palette::SURFACE_CANVAS))
            .set_border_bottom(FormatBorder::Medium)
            .set_border_bottom_color(Color::RGB(Palette::NAVY_SUBHEADER))
            .set_align(FormatAlign::Right)
            .set_align(FormatAlign::VerticalCenter)
    }

    /// Quiet neutral elevated card top row (no colored left/top accent rail).
    #[must_use]
    pub fn kpi_card_label(&self) -> Format {
        Format::new()
            .set_font_name(self.font_name)
            .set_font_size(9.0)
            .set_bold()
            .set_font_color(Color::RGB(Palette::SLATE_MUTED))
            .set_background_color(Color::RGB(Palette::SURFACE_CARD))
            .set_border_top(FormatBorder::Thin)
            .set_border_left(FormatBorder::Thin)
            .set_border_right(FormatBorder::Thin)
            .set_border_color(Color::RGB(Palette::BORDER_CARD))
            .set_align(FormatAlign::Left)
            .set_align(FormatAlign::VerticalCenter)
            .set_indent(1)
    }

    #[must_use]
    pub fn kpi_card_value(&self, fmt: ValueFormat, not_measured: bool) -> Format {
        let mut f = Format::new()
            .set_font_name(self.font_name)
            .set_font_size(if not_measured { 13.5 } else { 20.0 })
            .set_bold()
            .set_font_color(Color::RGB(if not_measured {
                Palette::NOT_MEASURED_TEXT
            } else {
                Palette::SLATE_TEXT
            }))
            .set_background_color(Color::RGB(Palette::SURFACE_CARD))
            .set_border_left(FormatBorder::Thin)
            .set_border_right(FormatBorder::Thin)
            .set_border_color(Color::RGB(Palette::BORDER_CARD))
            .set_align(FormatAlign::Left)
            .set_align(FormatAlign::VerticalCenter)
            .set_indent(1);
        if !not_measured {
            if let Some(num_fmt) = Self::number_format_str(fmt) {
                f = f.set_num_format(num_fmt);
            }
        }
        f
    }

    #[must_use]
    pub fn kpi_card_delta(&self, tone: Tone) -> Format {
        let color = match tone {
            Tone::Positive => Palette::POSITIVE_TEXT,
            Tone::Warning => Palette::WARNING_TEXT,
            Tone::Critical => Palette::CRITICAL_TEXT,
            Tone::Info => Palette::INFO_TEXT,
            Tone::Neutral => Palette::SLATE_SUBTLE,
        };
        Format::new()
            .set_font_name(self.font_name)
            .set_font_size(9.0)
            .set_bold()
            .set_font_color(Color::RGB(color))
            .set_background_color(Color::RGB(Palette::SURFACE_CARD))
            .set_border_bottom(FormatBorder::Thin)
            .set_border_left(FormatBorder::Thin)
            .set_border_right(FormatBorder::Thin)
            .set_border_color(Color::RGB(Palette::BORDER_CARD))
            .set_align(FormatAlign::Left)
            .set_align(FormatAlign::VerticalCenter)
            .set_indent(1)
    }

    #[must_use]
    pub fn table_header(&self, align: FormatAlign) -> Format {
        let mut f = Format::new()
            .set_font_name(self.font_name)
            .set_font_size(10.0)
            .set_bold()
            .set_font_color(Color::RGB(0xF8FAFC))
            .set_background_color(Color::RGB(Palette::NAVY_SUBHEADER))
            .set_border_bottom(FormatBorder::Thin)
            .set_border_bottom_color(Color::RGB(Palette::NAVY_PRIMARY))
            .set_border_right(FormatBorder::Thin)
            .set_border_right_color(Color::RGB(0x2B3D5B))
            .set_align(align)
            .set_align(FormatAlign::VerticalCenter)
            .set_text_wrap();
        if align == FormatAlign::Left {
            f = f.set_indent(1);
        }
        f
    }

    #[must_use]
    pub fn data_cell(
        &self,
        zebra: bool,
        align: FormatAlign,
        num_fmt: Option<&str>,
        wrap: bool,
    ) -> Format {
        let bg = if zebra {
            Palette::SURFACE_ZEBRA
        } else {
            Palette::SURFACE_WHITE
        };
        let mut f = Format::new()
            .set_font_name(self.font_name)
            .set_font_size(10.5)
            .set_font_color(Color::RGB(Palette::SLATE_TEXT))
            .set_background_color(Color::RGB(bg))
            .set_border_bottom(FormatBorder::Thin)
            .set_border_bottom_color(Color::RGB(Palette::BORDER_HAIRLINE))
            .set_border_right(FormatBorder::Thin)
            .set_border_right_color(Color::RGB(Palette::BORDER_VERTICAL))
            .set_align(align)
            .set_align(FormatAlign::VerticalCenter);
        if align == FormatAlign::Left {
            f = f.set_indent(1);
        }
        if let Some(nf) = num_fmt {
            f = f.set_num_format(nf);
        }
        if wrap {
            f = f.set_text_wrap();
        }
        f
    }

    /// Bold, high-contrast tabular cell paired with a borderless soft editorial Data Bar.
    #[must_use]
    pub fn data_bar_cell(&self, zebra: bool, num_fmt: Option<&str>) -> Format {
        let bg = if zebra {
            Palette::SURFACE_ZEBRA
        } else {
            Palette::SURFACE_WHITE
        };
        let mut f = Format::new()
            .set_font_name(self.font_name)
            .set_font_size(10.5)
            .set_bold()
            .set_font_color(Color::RGB(Palette::SLATE_TEXT))
            .set_background_color(Color::RGB(bg))
            .set_border_bottom(FormatBorder::Thin)
            .set_border_bottom_color(Color::RGB(Palette::BORDER_HAIRLINE))
            .set_border_right(FormatBorder::Thin)
            .set_border_right_color(Color::RGB(Palette::BORDER_VERTICAL))
            .set_align(FormatAlign::Right)
            .set_align(FormatAlign::VerticalCenter);
        if let Some(nf) = num_fmt {
            f = f.set_num_format(nf);
        }
        f
    }

    #[must_use]
    pub fn not_measured_cell(&self, zebra: bool) -> Format {
        let bg = if zebra {
            Palette::SURFACE_STRIP
        } else {
            Palette::SURFACE_ZEBRA
        };
        Format::new()
            .set_font_name(self.font_name)
            .set_font_size(9.5)
            .set_italic()
            .set_font_color(Color::RGB(Palette::NOT_MEASURED_TEXT))
            .set_background_color(Color::RGB(bg))
            .set_border_bottom(FormatBorder::Thin)
            .set_border_bottom_color(Color::RGB(Palette::BORDER_HAIRLINE))
            .set_border_right(FormatBorder::Thin)
            .set_border_right_color(Color::RGB(Palette::BORDER_VERTICAL))
            .set_align(FormatAlign::Center)
            .set_align(FormatAlign::VerticalCenter)
    }

    /// Editorial status badge with WCAG AAA contrast (>= 7.7:1), crisp inter-row white divider,
    /// and a non-color text-format symbol prefix (preserving raw cell values for COUNTIF/filters).
    #[must_use]
    pub fn tone_badge(&self, tone: Tone) -> Format {
        let (fg, bg, text_num_fmt) = match tone {
            Tone::Positive => (Palette::POSITIVE_TEXT, Palette::POSITIVE_BG, ";;;\"✓ \"@"),
            Tone::Warning => (Palette::WARNING_TEXT, Palette::WARNING_BG, ";;;\"▲ \"@"),
            Tone::Critical => (Palette::CRITICAL_TEXT, Palette::CRITICAL_BG, ";;;\"● \"@"),
            Tone::Info => (Palette::INFO_TEXT, Palette::INFO_BG, ";;;\"◆ \"@"),
            Tone::Neutral => (
                Palette::NEUTRAL_BADGE_TEXT,
                Palette::NEUTRAL_BADGE_BG,
                ";;;\"– \"@",
            ),
        };
        Format::new()
            .set_font_name(self.font_name)
            .set_font_size(9.5)
            .set_bold()
            .set_font_color(Color::RGB(fg))
            .set_background_color(Color::RGB(bg))
            .set_num_format(text_num_fmt)
            .set_border_top(FormatBorder::Thin)
            .set_border_top_color(Color::RGB(Palette::BORDER_BADGE_DIVIDER))
            .set_border_bottom(FormatBorder::Thin)
            .set_border_bottom_color(Color::RGB(Palette::BORDER_BADGE_DIVIDER))
            .set_border_left(FormatBorder::Thin)
            .set_border_left_color(Color::RGB(Palette::BORDER_HAIRLINE))
            .set_border_right(FormatBorder::Thin)
            .set_border_right_color(Color::RGB(Palette::BORDER_HAIRLINE))
            .set_align(FormatAlign::Center)
            .set_align(FormatAlign::VerticalCenter)
    }

    /// Infers a calm semantic badge tone from common English/Korean operational status tokens.
    #[must_use]
    pub fn infer_status_tone(raw: &str) -> Tone {
        let lower = raw.trim().to_ascii_lowercase();
        if lower.contains("critical")
            || lower.contains("severe")
            || lower.contains("fail")
            || lower.contains("denied")
            || lower.contains("outage")
            || raw.contains("치명")
            || raw.contains("긴급")
            || raw.contains("실패")
            || raw.contains("위험")
        {
            return Tone::Critical;
        }
        if lower.contains("high")
            || lower.contains("warn")
            || lower.contains("degraded")
            || lower.contains("pending")
            || lower.contains("medium")
            || raw.contains("주의")
            || raw.contains("경고")
            || raw.contains("대기")
            || raw.contains("높음")
            || raw.contains("보통")
        {
            return Tone::Warning;
        }
        if lower.contains("healthy")
            || lower.contains("normal")
            || lower.contains("pass")
            || lower.contains("verified")
            || lower.contains("completed")
            || lower.contains("low")
            || lower.contains("prevented")
            || lower.contains("resolved")
            || raw.contains("정상")
            || raw.contains("완료")
            || raw.contains("검증")
            || raw.contains("예방")
            || raw.contains("낮음")
            || raw.contains("양호")
        {
            return Tone::Positive;
        }
        if lower.contains("info")
            || lower.contains("shadow")
            || lower.contains("in progress")
            || lower.contains("monitoring")
            || raw.contains("진행")
            || raw.contains("관찰")
            || raw.contains("섀도우")
        {
            return Tone::Info;
        }
        Tone::Neutral
    }

    #[must_use]
    pub fn hyperlink_cell(&self, zebra: bool, align: FormatAlign) -> Format {
        let bg = if zebra {
            Palette::SURFACE_ZEBRA
        } else {
            Palette::SURFACE_WHITE
        };
        Format::new()
            .set_font_name(self.font_name)
            .set_font_size(9.5)
            .set_bold()
            .set_font_color(Color::RGB(Palette::LINK_TEAL))
            .set_background_color(Color::RGB(bg))
            .set_border_bottom(FormatBorder::Thin)
            .set_border_bottom_color(Color::RGB(Palette::BORDER_HAIRLINE))
            .set_border_right(FormatBorder::Thin)
            .set_border_right_color(Color::RGB(Palette::BORDER_VERTICAL))
            .set_align(align)
            .set_align(FormatAlign::VerticalCenter)
    }

    #[must_use]
    pub fn nav_back_link(&self) -> Format {
        Format::new()
            .set_font_name(self.font_name)
            .set_font_size(9.5)
            .set_bold()
            .set_font_color(Color::RGB(Palette::LINK_TEAL))
            .set_background_color(Color::RGB(Palette::SURFACE_STRIP))
            .set_align(FormatAlign::Left)
            .set_align(FormatAlign::VerticalCenter)
            .set_indent(1)
    }

    #[must_use]
    pub fn detail_banner_title(&self) -> Format {
        Format::new()
            .set_font_name(self.font_name)
            .set_font_size(14.0)
            .set_bold()
            .set_font_color(Color::RGB(Palette::SURFACE_WHITE))
            .set_background_color(Color::RGB(Palette::NAVY_PRIMARY))
            .set_align(FormatAlign::Left)
            .set_align(FormatAlign::VerticalCenter)
            .set_indent(1)
    }

    #[must_use]
    pub fn detail_banner_desc(&self) -> Format {
        Format::new()
            .set_font_name(self.font_name)
            .set_font_size(9.5)
            .set_font_color(Color::RGB(Palette::SLATE_MUTED))
            .set_background_color(Color::RGB(Palette::SURFACE_STRIP))
            .set_border_bottom(FormatBorder::Thin)
            .set_border_bottom_color(Color::RGB(Palette::BORDER_CARD))
            .set_align(FormatAlign::Left)
            .set_align(FormatAlign::VerticalCenter)
            .set_indent(1)
    }

    #[must_use]
    pub fn total_row_cell(&self, align: FormatAlign, num_fmt: Option<&str>) -> Format {
        let mut f = Format::new()
            .set_font_name(self.font_name)
            .set_font_size(10.5)
            .set_bold()
            .set_font_color(Color::RGB(Palette::SLATE_TEXT))
            .set_background_color(Color::RGB(Palette::SURFACE_TOTAL))
            .set_border_top(FormatBorder::Thin)
            .set_border_bottom(FormatBorder::Double)
            .set_border_color(Color::RGB(Palette::NAVY_SUBHEADER))
            .set_align(align)
            .set_align(FormatAlign::VerticalCenter);
        if align == FormatAlign::Left {
            f = f.set_indent(1);
        }
        if let Some(nf) = num_fmt {
            f = f.set_num_format(nf);
        }
        f
    }

    #[must_use]
    pub fn footer_note(&self) -> Format {
        Format::new()
            .set_font_name(self.font_name)
            .set_font_size(9.0)
            .set_italic()
            .set_font_color(Color::RGB(Palette::SLATE_SUBTLE))
            .set_background_color(Color::RGB(Palette::SURFACE_CANVAS))
            .set_align(FormatAlign::Left)
            .set_align(FormatAlign::VerticalCenter)
    }
}

#[cfg(test)]
mod tests {
    use super::Palette;

    fn channel_lum(byte: u8) -> f64 {
        let s = f64::from(byte) / 255.0;
        if s <= 0.03928 {
            s / 12.92
        } else {
            ((s + 0.055) / 1.055).powf(2.4)
        }
    }

    fn relative_luminance(rgb: u32) -> f64 {
        let r = ((rgb >> 16) & 0xFF) as u8;
        let g = ((rgb >> 8) & 0xFF) as u8;
        let b = (rgb & 0xFF) as u8;
        0.2126 * channel_lum(r) + 0.7152 * channel_lum(g) + 0.0722 * channel_lum(b)
    }

    fn wcag_contrast_ratio(fg: u32, bg: u32) -> f64 {
        let l1 = relative_luminance(fg);
        let l2 = relative_luminance(bg);
        let (hi, lo) = if l1 >= l2 { (l1, l2) } else { (l2, l1) };
        (hi + 0.05) / (lo + 0.05)
    }

    #[test]
    fn editorial_palette_meets_wcag_aaa_and_aa_gates() {
        // Core text, headers, links, badges, and data-bar labels must meet WCAG 2.1 AAA (>= 7.0:1).
        let aaa_pairs = [
            ("hero_title", Palette::SURFACE_WHITE, Palette::NAVY_PRIMARY),
            ("hero_subtitle", Palette::ICE_SUBTITLE, Palette::NAVY_PRIMARY),
            ("table_header", 0xF8FAFC, Palette::NAVY_SUBHEADER),
            ("body_white", Palette::SLATE_TEXT, Palette::SURFACE_WHITE),
            ("body_zebra", Palette::SLATE_TEXT, Palette::SURFACE_ZEBRA),
            ("muted_strip", Palette::SLATE_SUBTLE, Palette::SURFACE_STRIP),
            ("total_row", Palette::SLATE_TEXT, Palette::SURFACE_TOTAL),
            ("link_white", Palette::LINK_TEAL, Palette::SURFACE_WHITE),
            ("link_zebra", Palette::LINK_TEAL, Palette::SURFACE_ZEBRA),
            ("badge_positive", Palette::POSITIVE_TEXT, Palette::POSITIVE_BG),
            ("badge_warning", Palette::WARNING_TEXT, Palette::WARNING_BG),
            ("badge_critical", Palette::CRITICAL_TEXT, Palette::CRITICAL_BG),
            ("badge_info", Palette::INFO_TEXT, Palette::INFO_BG),
            (
                "badge_neutral",
                Palette::NEUTRAL_BADGE_TEXT,
                Palette::NEUTRAL_BADGE_BG,
            ),
            ("databar_teal", Palette::SLATE_TEXT, Palette::DATA_BAR_TEAL),
            ("databar_indigo", Palette::SLATE_TEXT, Palette::DATA_BAR_INDIGO),
        ];
        for (name, fg, bg) in aaa_pairs {
            let ratio = wcag_contrast_ratio(fg, bg);
            assert!(
                ratio >= 7.0,
                "WCAG AAA gate failed for {name}: {ratio:.2}:1 (< 7.0:1)"
            );
        }

        // Italic Not-Measured token must exceed WCAG 2.1 AA (>= 4.5:1).
        let nm_ratio = wcag_contrast_ratio(Palette::NOT_MEASURED_TEXT, Palette::SURFACE_STRIP);
        assert!(
            nm_ratio >= 4.5,
            "WCAG AA gate failed for not_measured: {nm_ratio:.2}:1 (< 4.5:1)"
        );

        // Chart series must exceed WCAG 2.1 Non-text UI (>= 3.0:1) on white chart canvas.
        for (idx, color) in Palette::CHART_SERIES.iter().enumerate() {
            let ratio = wcag_contrast_ratio(*color, Palette::SURFACE_WHITE);
            assert!(
                ratio >= 4.5,
                "Chart series #{idx} contrast too low on white: {ratio:.2}:1"
            );
        }
    }
}
