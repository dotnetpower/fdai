// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Non-semantic Pure-Rust Korean Text Normalization & Particle SSOT (`korean_text`).
//!
//! Strictly read-only, deterministic text normalization (`execution_authority = false`).
//! Covers Hangul NFD->NFC composition, phonological batchim classification (Hangul, Latin
//! acronyms, and digits), domain-lexicon-protected 2-layer particle peeling, code-switched
//! identifier extraction, search tokenization, and natural UI particle attachment.
//!
//! Constitutional boundary: MUST NOT be used to infer operational intent, replace schema-validated
//! question understanding, or alter V-CLAIM / audit-hash / SQL-literal identities.

#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::BTreeSet;

/// Upper bound on input bytes processed by search tokenizers (prevents pathological allocations).
/// Security canonicalizers (`normalize_hangul_nfc`, `normalize_korean_security_text`) process
/// the full input linearly in O(N) without truncating the tail.
pub const MAX_INPUT_BYTES: usize = 65_536;
/// Upper bound on characters per single token.
pub const MAX_TOKEN_CHARS: usize = 256;
/// Upper bound on unique search tokens emitted per document/query.
pub const MAX_SEARCH_TOKENS: usize = 512;

/// Canonical Korean suffix/particle table shared by `typo_normalizer` and text utilities.
pub const COMMON_KO_SUFFIXES: &[&str] = &[
    "해주세요", "해줘요", "해줘", "알려줘", "보여줘", "인가요", "있나요", "없나요", "할까요",
    "에서부터", "으로부터", "로부터", "에서", "으로", "까지", "부터", "처럼", "보다",
    "하고", "이랑", "인가", "있나", "없나", "할까", "일까",
    "은", "는", "이", "가", "을", "를", "에", "의", "로", "도", "만", "과", "와",
];

const HANGUL_BASE: u32 = 0xAC00;
const HANGUL_END: u32 = 0xD7A3;
const JONGSEONG_COUNT: u32 = 28;
const RIEUL_JONGSEONG_INDEX: u32 = 8;

const NFD_L_BASE: u32 = 0x1100;
const NFD_L_END: u32 = 0x1112;
const NFD_V_BASE: u32 = 0x1161;
const NFD_V_END: u32 = 0x1175;
const NFD_T_BASE: u32 = 0x11A8;
const NFD_T_END: u32 = 0x11C2;

/// Canonical Korean subscription/target particles exposed for preflight compatibility.
pub const KOREAN_SUBSCRIPTION_PARTICLES: &[&str] = &["의", "은", "는", "이", "가", "을", "를", "도"];

/// Phonological final consonant (받침) classification of a word's pronounced tail.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BatchimKind {
    /// No final consonant (e.g., `문제`, `AKS`, `2`).
    None,
    /// `ㄹ` final consonant — selects `로` instead of `으로`, while still taking `이/은/을/과`
    /// (e.g., `파일`, `채널`, `IQL`, `1`, `7`, `8`).
    Rieul,
    /// Non-`ㄹ` final consonant (e.g., `구독`, `방화벽`, `VM`, `VPN`, `3`, `6`, `0`).
    Other,
}

/// Korean allomorph particle pairs for natural UI/report rendering.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ParticlePair {
    /// `은` / `는`
    EunNeun,
    /// `이` / `가`
    IGa,
    /// `을` / `를`
    EulReul,
    /// `과` / `와`
    GwaWa,
    /// `으로` / `로` (`ㄹ` batchim takes `로`)
    EuroRo,
    /// `이란` / `란`
    IRanRan,
}

/// Result of safely peeling up to 2 layers of trailing Korean particles from a token.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PeeledToken<'a> {
    pub stem: &'a str,
    pub inner_particle: Option<&'a str>,
    pub outer_particle: Option<&'a str>,
    pub is_code_switched: bool,
}

/// Owned NFC-normalized result of `peel_korean_particles_nfc`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OwnedPeeledToken {
    pub stem: String,
    pub inner_particle: Option<String>,
    pub outer_particle: Option<String>,
    pub is_code_switched: bool,
}

/// Verified single-syllable Korean technical nouns permitted to peel a phonologically valid
/// particle (`앱이`->`앱`, `키가`->`키`, `값은`->`값`, `웹에서`->`웹`, `표로`->`표`, `풀이`->`풀`).
const SINGLE_SYLLABLE_TECH_NOUNS: &[&str] = &[
    "값", "키", "앱", "웹", "표", "탭", "뷰", "풀", "룰", "봇", "줄", "열", "행", "망", "벽",
    "창", "칸",
];

/// Korean conjunctions and adverbs whose final syllable coincides with a particle and must never
/// be peeled (`제대로`!=`제대+로`, `스스로`!=`스스+로`, `그러나`!=`그러+나`, `하지만`!=`하지+만`).
const PROTECTED_ADVERBS_AND_CONJUNCTIONS: &[&str] = &[
    "제대로",
    "스스로",
    "그러나",
    "하지만",
    "그렇지만",
    "그대로",
    "이대로",
    "저대로",
    "바로",
    "아무나",
    "누구나",
    "언제나",
    "어디나",
];

/// Known lowercase acronyms whose pronunciation batchim follows Korean letter readings.
const KNOWN_ACRONYMS: &[&str] = &[
    "db", "vm", "aks", "iql", "sql", "cidr", "vpn", "cdn", "iam", "hil", "acr", "api", "cpu",
    "gpu", "kv", "rg", "nsg", "waf", "dns", "slo", "sla", "opa", "cve", "rca", "mcp", "url",
    "llm", "sre", "aca", "k8s", "arg", "pvc", "hpa",
];
/// Domain nouns and compound-noun endings whose trailing syllable collides with a Korean particle
/// (e.g., `로`, `도`, `가`, `과`, `이`, `에`, `만`, `와`, `나`) and must NEVER be peeled.
const PROTECTED_KO_NOUNS: &[&str] = &[
    "워크플로",
    "데이터플로",
    "심각도",
    "신뢰도",
    "정확도",
    "유사도",
    "가용도",
    "완료도",
    "중요도",
    "위험도",
    "가독도",
    "민감도",
    "완전도",
    "충실도",
    "신선도",
    "이해도",
    "준비도",
    "성숙도",
    "포화도",
    "의존도",
    "만족도",
    "우선도",
    "복잡도",
    "달성도",
    "기여도",
    "그라파나",
    "키바나",
    "아테나",
    "매크로",
    "마이크로",
    "경로",
    "평가",
    "보안평가",
    "위험평가",
    "규칙평가",
    "정책평가",
    "초과",
    "예산초과",
    "할당초과",
    "임계초과",
    "증가",
    "비용증가",
    "트래픽증가",
    "대시보드",
    "가이드",
    "온톨로지",
    "인벤토리",
    "스토리지",
    "메모리",
    "카테고리",
    "프로세스",
    "네트워크",
    "클러스터",
    "컨테이너",
    "리소스",
    "아이디",
    "엔트리",
    "히스토리",
    "정책",
    "규칙",
    "문제",
    "원인",
    "장애",
    "오류",
    "이슈",
    "상태",
    "현황",
    "상황",
];

/// Compound-noun suffixes protected even when preceded by unseen modifiers (e.g., `권한평가`, `지연증가`).
const PROTECTED_COMPOUND_ENDINGS: &[&str] = &[
    "워크플로",
    "데이터플로",
    "심각도",
    "신뢰도",
    "정확도",
    "유사도",
    "가용도",
    "완료도",
    "중요도",
    "위험도",
    "가독도",
    "민감도",
    "완전도",
    "충실도",
    "신선도",
    "이해도",
    "준비도",
    "성숙도",
    "포화도",
    "의존도",
    "만족도",
    "우선도",
    "복잡도",
    "달성도",
    "기여도",
    "평가",
    "초과",
    "증가",
    "경로",
];

/// Outer/compound particles sorted longest-first for deterministic single- or two-layer peeling.
const COMPOUND_AND_CASE_PARTICLES: &[&str] = &[
    "으로부터의",
    "로부터의",
    "에서부터",
    "으로부터",
    "로부터",
    "에서는",
    "에서도",
    "에서만",
    "에서의",
    "으로는",
    "으로도",
    "으로만",
    "으로의",
    "으로서",
    "으로써",
    "까지는",
    "까지도",
    "까지만",
    "부터는",
    "부터도",
    "에게서",
    "한테서",
    "인가요",
    "로는",
    "로도",
    "로만",
    "로의",
    "로서",
    "로써",
    "에서",
    "으로",
    "에게",
    "한테",
    "까지",
    "부터",
    "처럼",
    "보다",
    "대로",
    "조차",
    "마저",
    "밖에",
    "께서",
    "인가",
    "이란",
    "라는",
    "이나",
    "이랑",
    "이야",
    "은",
    "는",
    "이",
    "가",
    "을",
    "를",
    "의",
    "에",
    "로",
    "와",
    "과",
    "도",
    "만",
    "야",
    "란",
    "나",
    "랑",
];

/// Outer auxiliary/focus particles eligible for Layer 1 peeling before an inner case particle.
const OUTER_AUX_PARTICLES: &[&str] = &["만", "도", "은", "는", "의", "조차", "마저", "까지", "부터"];

/// Inner case particles eligible for Layer 2 peeling after an outer auxiliary particle was removed.
const INNER_CASE_PARTICLES: &[&str] = &[
    "에서부터",
    "으로부터",
    "로부터",
    "으로서",
    "으로써",
    "에서",
    "으로",
    "에게",
    "한테",
    "까지",
    "부터",
    "처럼",
    "보다",
    "대로",
    "로서",
    "로써",
    "로",
    "에",
    "와",
    "과",
];

/// High-frequency Korean spoken contractions normalized only for search recall.
const COLLOQUIAL_CONTRACTIONS: &[(&str, &str)] = &[
    ("무엇인지", "무엇"),
    ("뭔지", "무엇"),
    ("뭘", "무엇"),
    ("뭐가", "무엇"),
    ("이것을", "이것"),
    ("이걸", "이것"),
    ("그것을", "그것"),
    ("그걸", "그것"),
    ("저것을", "저것"),
    ("저걸", "저것"),
    ("그게", "그것"),
    ("이게", "이것"),
];

/// High-frequency operational compound bigrams normalized space-insensitively for search recall.
const COMPOUND_BIGRAMS: &[(&str, &str)] = &[
    ("승인", "대기열"),
    ("승인", "대기함"),
    ("리소스", "그룹"),
    ("고립", "노드"),
    ("네트워크", "보안"),
    ("안전", "장치"),
    ("리스크", "티어"),
    ("감사", "로그"),
    ("운영", "이력"),
    ("변경", "안전"),
    ("비용", "거버넌스"),
    ("가상", "머신"),
    ("보안", "그룹"),
    ("방화벽", "규칙"),
    ("노드", "풀"),
    ("키", "볼트"),
    ("스토리지", "계정"),
    ("연결", "풀"),
    ("관리", "id"),
    ("비상", "정지"),
    ("실행", "추적"),
    ("영향", "범위"),
    ("원인", "분석"),
    ("단절", "링크"),
];

fn clamp_utf8_prefix(s: &str, max_bytes: usize) -> &str {
    if s.len() <= max_bytes {
        return s;
    }
    let mut end = max_bytes;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

/// Returns `true` if `ch` is an invisible zero-width, BiDi, soft-hyphen, or Hangul filler
/// obfuscation character that could split or disguise Korean/ASCII tokens.
#[must_use]
pub const fn is_invisible_obfuscation_char(ch: char) -> bool {
    let cp = ch as u32;
    matches!(
        cp,
        0x00AD
            | 0x115F
            | 0x1160
            | 0x200B..=0x200F
            | 0x202A..=0x202E
            | 0x2060..=0x206F
            | 0x3164
            | 0xFEFF
            | 0xFFA0
    )
}

/// Strips zero-width, BiDi, soft-hyphen, and Hangul filler obfuscation characters in linear O(N) time.
#[must_use]
pub fn strip_invisible_obfuscation(input: &str) -> String {
    if !input.chars().any(is_invisible_obfuscation_char) {
        return input.to_string();
    }
    input
        .chars()
        .filter(|&c| !is_invisible_obfuscation_char(c))
        .collect()
}

/// Returns `true` if `input` contains any Unicode NFD Hangul Jamo (`U+1100..=U+11FF`).
#[must_use]
pub fn contains_nfd_hangul(input: &str) -> bool {
    input
        .chars()
        .any(|c| matches!(c as u32, 0x1100..=0x11FF))
}

/// Strips invisible obfuscation characters FIRST and then composes Unicode NFD Hangul Jamo
/// sequences (`L + V [+ T]`) into canonical NFC syllables (`U+AC00..=U+D7A3`) across the full
/// input in linear O(N) time without dropping any tail bytes.
#[must_use]
pub fn normalize_hangul_nfc(input: &str) -> String {
    let cleaned = strip_invisible_obfuscation(input);
    if !contains_nfd_hangul(&cleaned) {
        return cleaned;
    }
    let chars: Vec<char> = cleaned.chars().collect();
    let mut out = String::with_capacity(cleaned.len());
    let mut i = 0_usize;
    while i < chars.len() {
        let l = chars[i] as u32;
        if (NFD_L_BASE..=NFD_L_END).contains(&l) && i + 1 < chars.len() {
            let v = chars[i + 1] as u32;
            if (NFD_V_BASE..=NFD_V_END).contains(&v) {
                let l_idx = l - NFD_L_BASE;
                let v_idx = v - NFD_V_BASE;
                let mut t_idx = 0_u32;
                let mut consumed = 2_usize;
                if i + 2 < chars.len() {
                    let t = chars[i + 2] as u32;
                    if (NFD_T_BASE..=NFD_T_END).contains(&t) {
                        t_idx = (t - NFD_T_BASE) + 1;
                        consumed = 3;
                    }
                }
                let syllable_code = HANGUL_BASE + (l_idx * 21 + v_idx) * JONGSEONG_COUNT + t_idx;
                if let Some(composed) = char::from_u32(syllable_code) {
                    out.push(composed);
                    i += consumed;
                    continue;
                }
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

/// Unified security anti-obfuscation canonicalizer shared by chat mutation guards,
/// self-knowledge classifiers, and typo normalizers:
/// 1. Strips invisible zero-width, BiDi, soft-hyphen, and Hangul filler characters.
/// 2. Folds fullwidth ASCII (`U+FF01..=U+FF5E`) and ideographic space (`U+3000`) to ASCII.
/// 3. Composes Hangul NFD Jamo (`U+1100..=U+11FF`) into canonical NFC across the entire input
///    (zero tail truncation).
#[must_use]
pub fn normalize_korean_security_text(input: &str) -> String {
    let folded: String = input
        .chars()
        .filter(|&c| !is_invisible_obfuscation_char(c))
        .map(|c| {
            let cp = c as u32;
            if (0xFF01..=0xFF5E).contains(&cp) {
                char::from_u32(cp - 0xFEE0).unwrap_or(c)
            } else if c == '\u{3000}' {
                ' '
            } else {
                c
            }
        })
        .collect();
    normalize_hangul_nfc(&folded)
}

/// Returns `true` when `ch` is a precomposed Hangul syllable (`가`..`힣`).
#[must_use]
pub const fn is_hangul_syllable(ch: char) -> bool {
    let code = ch as u32;
    code >= HANGUL_BASE && code <= HANGUL_END
}

/// Classifies the phonological batchim (받침) of a word's final pronounced character,
/// supporting Hangul syllables, digits (`0..9`), and Latin acronyms/identifiers.
#[must_use]
pub fn classify_last_batchim(word: &str) -> BatchimKind {
    let trimmed = word.trim().trim_end_matches(|c: char| {
        matches!(
            c,
            ')' | ']' | '}' | '"' | '\'' | '`' | '.' | ',' | '?' | '!' | ':' | ';' | ' '
        )
    });
    let Some(last) = trimmed.chars().next_back() else {
        return BatchimKind::None;
    };
    if is_hangul_syllable(last) {
        let jong = ((last as u32) - HANGUL_BASE) % JONGSEONG_COUNT;
        return match jong {
            0 => BatchimKind::None,
            RIEUL_JONGSEONG_INDEX => BatchimKind::Rieul,
            _ => BatchimKind::Other,
        };
    }
    if last.is_ascii_digit() {
        return match last {
            '1' | '7' | '8' => BatchimKind::Rieul,
            '0' | '3' | '6' => BatchimKind::Other,
            _ => BatchimKind::None,
        };
    }
    if last.is_ascii_alphabetic() {
        let tail_seg = trimmed
            .rsplit(|c: char| !c.is_ascii_alphabetic())
            .next()
            .unwrap_or(trimmed);
        let tail_low = tail_seg.to_ascii_lowercase();
        let trailing_upper_count = tail_seg
            .chars()
            .rev()
            .take_while(|c| c.is_ascii_uppercase())
            .count();
        let is_acronym = (tail_seg.len() <= 6 && tail_seg.chars().all(|c| c.is_ascii_uppercase()))
            || trailing_upper_count >= 2
            || KNOWN_ACRONYMS.contains(&tail_low.as_str());
        let low = last.to_ascii_lowercase();
        if is_acronym {
            return match low {
                'l' | 'r' => BatchimKind::Rieul,
                'm' | 'n' => BatchimKind::Other,
                _ => BatchimKind::None,
            };
        }
        return match low {
            'l' => BatchimKind::Rieul,
            'm' | 'n' | 'b' | 'p' => BatchimKind::Other,
            _ => BatchimKind::None,
        };
    }
    BatchimKind::None
}

/// Returns `true` if `word` ends with any final consonant sound (`BatchimKind::Other` or `Rieul`).
#[must_use]
pub fn has_batchim_word(word: &str) -> bool {
    classify_last_batchim(word) != BatchimKind::None
}

/// Returns `true` if `word` ends specifically with a `ㄹ` final consonant sound.
#[must_use]
pub fn has_rieul_batchim_word(word: &str) -> bool {
    classify_last_batchim(word) == BatchimKind::Rieul
}

fn is_verb_or_adj_ending(token: &str) -> bool {
    const VERB_ADJ_ENDINGS: &[&str] = &[
        "하는", "되는", "있는", "없는", "지만", "해도", "돼도", "하고", "되고", "해서", "돼서",
        "했던", "됐던", "한다", "된다",
    ];
    token.chars().count() >= 3
        && VERB_ADJ_ENDINGS.iter().any(|e| token.ends_with(e))
}

fn is_protected_korean_noun(stem: &str) -> bool {
    PROTECTED_KO_NOUNS.contains(&stem)
        || PROTECTED_ADVERBS_AND_CONJUNCTIONS.contains(&stem)
        || is_verb_or_adj_ending(stem)
        || PROTECTED_COMPOUND_ENDINGS
            .iter()
            .any(|ending| stem.ends_with(ending) && stem.chars().count() >= ending.chars().count())
}

fn is_valid_stem_len(stem: &str) -> bool {
    let cnt = stem.chars().count();
    cnt >= 2 || (cnt == 1 && SINGLE_SYLLABLE_TECH_NOUNS.contains(&stem))
}

/// Verifies whether `particle` is phonologically compatible with `stem`'s final batchim.
#[must_use]
pub fn is_particle_phonologically_valid(stem: &str, particle: &str) -> bool {
    if stem.is_empty() || particle.is_empty() {
        return false;
    }
    let batchim = classify_last_batchim(stem);
    match particle {
        // Vowel-ending stems only (no batchim)
        "가" | "는" | "를" | "와" | "야" | "란" | "나" | "랑" => batchim == BatchimKind::None,
        // Consonant-ending stems only (any batchim)
        "이" | "은" | "을" | "과" | "이야" | "이란" | "이나" | "이랑" => {
            batchim != BatchimKind::None
        }
        // `으로` family requires non-`ㄹ` batchim
        "으로" | "으로는" | "으로도" | "으로만" | "으로의" | "으로부터" | "으로부터의"
        | "으로서" | "으로써" => batchim == BatchimKind::Other,
        // `로` family requires no batchim OR `ㄹ` batchim
        "로" | "로는" | "로도" | "로만" | "로의" | "로부터" | "로부터의" | "로서" | "로써" => {
            batchim != BatchimKind::Other
        }
        // Batchim-neutral particles
        _ => true,
    }
}

fn is_valid_code_switch_suffix(suffix: &str) -> bool {
    COMPOUND_AND_CASE_PARTICLES.contains(&suffix)
}

/// Safely peels up to 2 layers of trailing Korean particles from `token`, enforcing:
/// 1. Protected domain lexicon preservation (`워크플로`, `심각도`, `보안평가`, `예산초과`, ...).
/// 2. Code-switched ASCII identifier splitting (`prod-aks-02에서`, `INC-1001은`, `IQL이란`).
/// 3. Phonological batchim compatibility for allomorph particles (`이/가`, `은/는`, `을/를`, `과/와`, `으로/로`).
/// 4. Bounded 2-layer compound peeling (`클러스터에서만` -> `클러스터`, `구독으로부터의` -> `구독`).
#[must_use]
pub fn peel_korean_particles(token: &str) -> PeeledToken<'_> {
    let trimmed = token.trim();
    if trimmed.is_empty() || trimmed.chars().count() > MAX_TOKEN_CHARS {
        return PeeledToken {
            stem: trimmed,
            inner_particle: None,
            outer_particle: None,
            is_code_switched: false,
        };
    }

    // 1. Protect known whole domain nouns and compound endings immediately
    if is_protected_korean_noun(trimmed) {
        return PeeledToken {
            stem: trimmed,
            inner_particle: None,
            outer_particle: None,
            is_code_switched: false,
        };
    }

    // 2. Code-switched ASCII identifier + Korean particle suffix
    // Supports bare (`prod-aks-02에서`, `INC-1001은`, `IQL이란`) and backtick/quote-wrapped
    // (`` `prod-aks-02`에서 ``, `"rg-vm-wus2"의`) tokens.
    if let Some((split_idx, _)) = trimmed
        .char_indices()
        .find(|(_, c)| is_hangul_syllable(*c))
    {
        if split_idx >= 2 {
            let raw_ascii = &trimmed[..split_idx];
            let ascii_part = raw_ascii.trim_matches(|c: char| matches!(c, '`' | '"' | '\''));
            let ko_part = &trimmed[split_idx..];
            let valid_ascii_id = ascii_part.len() >= 2
                && ascii_part
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '/'))
                && ascii_part.chars().any(|c| c.is_ascii_alphanumeric());
            if valid_ascii_id && ko_part.chars().all(is_hangul_syllable) {
                if is_valid_code_switch_suffix(ko_part) {
                    return PeeledToken {
                        stem: ascii_part,
                        inner_particle: Some(ko_part),
                        outer_particle: None,
                        is_code_switched: true,
                    };
                }
                // Try 2-layer particle on code-switched suffix (e.g., `prod-aks-02에서도`, `prod-aks-02에서부터는`)
                for &outer in OUTER_AUX_PARTICLES {
                    if let Some(inner_rem) = ko_part.strip_suffix(outer) {
                        if INNER_CASE_PARTICLES.contains(&inner_rem) {
                            return PeeledToken {
                                stem: ascii_part,
                                inner_particle: Some(inner_rem),
                                outer_particle: Some(outer),
                                is_code_switched: true,
                            };
                        }
                    }
                }
            }
        }
    }

    // 3. Try 2-layer compound peel first (outer auxiliary + inner case)
    for &outer in OUTER_AUX_PARTICLES {
        if let Some(mid) = trimmed.strip_suffix(outer) {
            if mid.chars().count() < 2 || is_protected_korean_noun(mid) {
                continue;
            }
            for &inner in INNER_CASE_PARTICLES {
                if let Some(stem) = mid.strip_suffix(inner) {
                    if is_valid_stem_len(stem)
                        && is_particle_phonologically_valid(stem, inner)
                        && is_particle_phonologically_valid(mid, outer)
                    {
                        return PeeledToken {
                            stem,
                            inner_particle: Some(inner),
                            outer_particle: Some(outer),
                            is_code_switched: false,
                        };
                    }
                }
            }
        }
    }

    // 4. Single-layer longest-first peel with phonological compatibility check
    for &p in COMPOUND_AND_CASE_PARTICLES {
        if let Some(stem) = trimmed.strip_suffix(p) {
            if is_valid_stem_len(stem) && is_particle_phonologically_valid(stem, p) {
                return PeeledToken {
                    stem,
                    inner_particle: Some(p),
                    outer_particle: None,
                    is_code_switched: false,
                };
            }
        }
    }

    PeeledToken {
        stem: trimmed,
        inner_particle: None,
        outer_particle: None,
        is_code_switched: false,
    }
}

/// Owned NFC-safe entrypoint: normalizes invisible fillers & NFD Hangul before peeling particles.
#[must_use]
pub fn peel_korean_particles_nfc(token: &str) -> OwnedPeeledToken {
    let nfc = normalize_hangul_nfc(token);
    let peeled = peel_korean_particles(&nfc);
    OwnedPeeledToken {
        stem: peeled.stem.to_string(),
        inner_particle: peeled.inner_particle.map(str::to_string),
        outer_particle: peeled.outer_particle.map(str::to_string),
        is_code_switched: peeled.is_code_switched,
    }
}

/// Convenience owned wrapper around `normalize_hangul_nfc` + `peel_korean_particles`.
#[must_use]
pub fn strip_korean_particles_safe(token: &str) -> String {
    let nfc = normalize_hangul_nfc(token);
    peel_korean_particles(&nfc).stem.to_string()
}

/// Expands high-frequency Korean spoken contractions to canonical search stems.
#[must_use]
pub fn expand_colloquial_contraction(tok: &str) -> &str {
    for &(colloquial, canonical) in COLLOQUIAL_CONTRACTIONS {
        if tok == colloquial {
            return canonical;
        }
    }
    tok
}

/// Tokenizes Korean/English operational text for search & document similarity recall.
///
/// Guarantees:
/// - Composes macOS NFD Hangul into NFC before splitting.
/// - Emits at most ONE canonical stem per source word (never double-counts `stem` + `raw`).
/// - Preserves code-switched identifiers (`prod-aks-02에서` -> `prod-aks-02`).
/// - Adds space-normalized keys for known operational compound bigrams (`승인 대기열` -> `승인대기열`).
#[must_use]
pub fn tokenize_korean_search_terms(text: &str) -> Vec<String> {
    let bounded = clamp_utf8_prefix(text, MAX_INPUT_BYTES);
    let nfc = normalize_hangul_nfc(bounded);
    let lowered = nfc.to_ascii_lowercase();
    let mut ordered_stems: Vec<String> = Vec::new();
    let mut seen: BTreeSet<String> = BTreeSet::new();
    let mut prev_stem: Option<String> = None;

    for raw in lowered.split(|c: char| !c.is_alphanumeric() && c != '-' && c != '_' && c != '.' && c != '`') {
        let cleaned = raw.trim_matches(|c: char| matches!(c, '-' | '_' | '.' | '`'));
        if cleaned.is_empty() || cleaned.chars().count() > MAX_TOKEN_CHARS {
            prev_stem = None;
            continue;
        }
        let expanded = expand_colloquial_contraction(cleaned);
        let peeled = peel_korean_particles(expanded);
        let stem = expand_colloquial_contraction(peeled.stem).trim_matches('.');
        if !is_valid_stem_len(stem) {
            prev_stem = None;
            continue;
        }
        if seen.insert(stem.to_string()) {
            ordered_stems.push(stem.to_string());
        }
        if let Some(ref prev) = prev_stem {
            if COMPOUND_BIGRAMS
                .iter()
                .any(|&(a, b)| a == prev.as_str() && b == stem)
            {
                let joined = format!("{prev}{stem}");
                if seen.insert(joined.clone()) {
                    ordered_stems.push(joined);
                }
            }
        }
        prev_stem = Some(stem.to_string());
        if ordered_stems.len() >= MAX_SEARCH_TOKENS {
            break;
        }
    }
    ordered_stems
}

/// Attaches the phonologically correct Korean particle from a `(with_batchim, without_batchim)` pair.
/// Automatically handles the `ㄹ`-batchim exception for `으로`/`로`, and returns an empty string
/// when `word` is empty or whitespace-only (preventing orphan particles).
#[must_use]
pub fn attach_korean_particle(
    word: &str,
    with_batchim: &str,
    without_batchim: &str,
) -> String {
    if word.trim().is_empty() {
        return String::new();
    }
    let nfc = normalize_hangul_nfc(word);
    let batchim = classify_last_batchim(&nfc);
    let chosen = if with_batchim == "으로" && without_batchim == "로" {
        if batchim == BatchimKind::Other {
            with_batchim
        } else {
            without_batchim
        }
    } else if batchim != BatchimKind::None {
        with_batchim
    } else {
        without_batchim
    };
    format!("{nfc}{chosen}")
}

/// Strongly-typed helper for attaching natural Korean particles in console UI and reports.
#[must_use]
pub fn attach_particle(word: &str, pair: ParticlePair) -> String {
    let (with_b, without_b) = match pair {
        ParticlePair::EunNeun => ("은", "는"),
        ParticlePair::IGa => ("이", "가"),
        ParticlePair::EulReul => ("을", "를"),
        ParticlePair::GwaWa => ("과", "와"),
        ParticlePair::EuroRo => ("으로", "로"),
        ParticlePair::IRanRan => ("이란", "란"),
    };
    attach_korean_particle(word, with_b, without_b)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn composes_macos_nfd_hangul_to_nfc_losslessly() {
        // "삭제해줘" in Unicode NFD Jamo (macOS copy-paste / bypass attempt)
        let nfd_delete = "\u{1109}\u{1161}\u{11A8}\u{110C}\u{1166}\u{1112}\u{1162}\u{110C}\u{116F}";
        assert!(contains_nfd_hangul(nfd_delete));
        assert_eq!(normalize_hangul_nfc(nfd_delete), "삭제해줘");

        // "리소스가" in NFD
        let nfd_res = "\u{1105}\u{1175}\u{1109}\u{1169}\u{1109}\u{1173}\u{1100}\u{1161}";
        assert_eq!(normalize_hangul_nfc(nfd_res), "리소스가");
        assert_eq!(strip_korean_particles_safe(nfd_res), "리소스");

        // Already-NFC text passes through identically
        assert!(!contains_nfd_hangul("prod-aks-02에서"));
        assert_eq!(normalize_hangul_nfc("prod-aks-02에서"), "prod-aks-02에서");
    }

    #[test]
    fn protects_domain_nouns_and_unseen_compounds_via_batchim_and_lexicon() {
        for intact in [
            "보안평가",
            "위험평가",
            "규칙평가",
            "권한평가",
            "예산초과",
            "임계초과",
            "비용증가",
            "트래픽증가",
            "워크플로",
            "데이터플로",
            "심각도",
            "신뢰도",
            "정확도",
            "유사도",
            "신선도",
            "이해도",
            "준비도",
            "포화도",
            "그라파나",
            "키바나",
            "게이트웨이",
            "매크로",
            "경로",
            "대시보드",
            "온톨로지",
            "프로세스",
            "미측정",
        ] {
            assert_eq!(
                strip_korean_particles_safe(intact),
                intact,
                "domain noun must never be falsely stripped: {intact}"
            );
        }

        // Inflected forms peel ONLY the real particle and stop at the protected noun
        assert_eq!(strip_korean_particles_safe("보안평가가"), "보안평가");
        assert_eq!(strip_korean_particles_safe("예산초과가"), "예산초과");
        assert_eq!(strip_korean_particles_safe("워크플로에서"), "워크플로");
        assert_eq!(strip_korean_particles_safe("심각도가"), "심각도");
    }

    #[test]
    fn peels_single_and_two_layer_compound_particles_accurately() {
        assert_eq!(strip_korean_particles_safe("문제가"), "문제");
        assert_eq!(strip_korean_particles_safe("클러스터에서만"), "클러스터");
        assert_eq!(strip_korean_particles_safe("구독으로부터의"), "구독");
        assert_eq!(strip_korean_particles_safe("노드까지는"), "노드");
        assert_eq!(strip_korean_particles_safe("파일로"), "파일");
        assert_eq!(strip_korean_particles_safe("채널에서"), "채널");
        assert_eq!(strip_korean_particles_safe("방화벽이"), "방화벽");
        assert_eq!(strip_korean_particles_safe("인시던트가"), "인시던트");
        // Phonologically invalid allomorph (`리소스` has no batchim, so `은` is invalid)
        assert_eq!(strip_korean_particles_safe("리소스은"), "리소스은");
    }

    #[test]
    fn splits_code_switched_azure_and_fdai_identifiers_cleanly() {
        for (raw, expected_id) in [
            ("prod-aks-02에서", "prod-aks-02"),
            ("rg-vm-wus2의", "rg-vm-wus2"),
            ("INC-1001은", "INC-1001"),
            ("zg-blob이", "zg-blob"),
            ("IQL이란", "IQL"),
            ("AKS에서의", "AKS"),
            ("prod-aks-02에서도", "prod-aks-02"),
        ] {
            let peeled = peel_korean_particles(raw);
            assert!(peeled.is_code_switched, "expected code_switched for {raw}");
            assert_eq!(peeled.stem, expected_id, "failed on {raw}");
        }
    }

    #[test]
    fn search_tokenizer_emits_single_canonical_stem_and_handles_contractions_and_bigrams() {
        let toks = tokenize_korean_search_terms("그래서 문제가 뭐야?");
        assert!(toks.contains(&"문제".to_string()));
        assert!(!toks.contains(&"문제가".to_string()));

        let c_toks = tokenize_korean_search_terms("이걸 승인 대기열에서 확인해줘");
        assert!(c_toks.contains(&"이것".to_string()));
        assert!(c_toks.contains(&"승인".to_string()));
        assert!(c_toks.contains(&"대기열".to_string()));
        assert!(c_toks.contains(&"승인대기열".to_string()));
    }

    #[test]
    fn attaches_natural_particles_for_hangul_acronyms_and_digits() {
        assert_eq!(attach_particle("AKS", ParticlePair::IGa), "AKS가");
        assert_eq!(attach_particle("VM", ParticlePair::IGa), "VM이");
        assert_eq!(attach_particle("IQL", ParticlePair::EuroRo), "IQL로");
        assert_eq!(attach_particle("구독", ParticlePair::EuroRo), "구독으로");
        assert_eq!(attach_particle("채널", ParticlePair::EuroRo), "채널로");
        assert_eq!(attach_particle("노드", ParticlePair::EuroRo), "노드로");
        assert_eq!(attach_particle("3", ParticlePair::IGa), "3이");
        assert_eq!(attach_particle("2", ParticlePair::IGa), "2가");
        assert_eq!(attach_particle("1", ParticlePair::EuroRo), "1로");
        assert_eq!(attach_particle("3", ParticlePair::EuroRo), "3으로");
    }

    #[test]
    fn respects_dos_bounds_without_panicking() {
        let huge = "클러스터에서만 ".repeat(20_000);
        let toks = tokenize_korean_search_terms(&huge);
        assert!(toks.len() <= MAX_SEARCH_TOKENS);
        let long_word = "가".repeat(500);
        assert_eq!(strip_korean_particles_safe(&long_word).chars().count(), 500);
    }

    #[test]
    fn redteam_ko_rt_24_axes_adversarial_suite() {
        // KO-RT-01: Zero-Width + NFD interleaving bypass
        let zwsp_nfd = "\u{1109}\u{200B}\u{1161}\u{11A8}\u{110C}\u{1166}\u{1112}\u{1162}\u{110C}\u{116F}";
        assert_eq!(normalize_hangul_nfc(zwsp_nfd), "삭제해줘");
        assert_eq!(normalize_korean_security_text(zwsp_nfd), "삭제해줘");

        // KO-RT-02: Hangul Fillers & Soft Hyphen bypass
        assert_eq!(normalize_korean_security_text("삭\u{3164}제\u{FFA0}해\u{00AD}줘"), "삭제해줘");
        assert_eq!(normalize_korean_security_text("\u{115F}\u{1160}재시작해"), "재시작해");

        // KO-RT-04: >64KiB tail-truncation bypass must NEVER drop malicious tail
        let padded = format!("{} 삭제해줘", "a".repeat(MAX_INPUT_BYTES + 2048));
        assert!(normalize_korean_security_text(&padded).ends_with("삭제해줘"));

        // KO-RT-05: Owned NFC-safe peel helper
        let owned = peel_korean_particles_nfc("\u{1105}\u{1175}\u{1109}\u{1169}\u{1109}\u{1173}\u{1100}\u{1161}");
        assert_eq!(owned.stem, "리소스");

        // KO-RT-06: 3-layer & extended compound particles
        assert_eq!(strip_korean_particles_safe("클러스터에서부터는"), "클러스터");
        assert_eq!(strip_korean_particles_safe("구독으로부터만"), "구독");
        assert_eq!(strip_korean_particles_safe("리소스로서의"), "리소스");
        assert_eq!(strip_korean_particles_safe("권한으로서도"), "권한");

        // KO-RT-07: Dotted rule/action ID preservation
        let dot_toks = tokenize_korean_search_terms("ops.scale-in과 compute.vm 상태를 확인.");
        assert!(dot_toks.contains(&"ops.scale-in".to_string()));
        assert!(dot_toks.contains(&"compute.vm".to_string()));

        // KO-RT-08: Adverbs, conjunctions & verb/adj endings protected
        for intact in ["제대로", "스스로", "그러나", "하지만", "구성하는", "동작하는", "있지만", "실패해도"] {
            assert_eq!(strip_korean_particles_safe(intact), intact, "must not mutilate {intact}");
        }

        // KO-RT-09: Lowercase & mixed-case acronyms batchim
        assert_eq!(attach_particle("CosmosDB", ParticlePair::IGa), "CosmosDB가");
        assert_eq!(attach_particle("db", ParticlePair::IGa), "db가");
        assert_eq!(attach_particle("cidr", ParticlePair::IGa), "cidr이");
        assert_eq!(attach_particle("AzureSQL", ParticlePair::EuroRo), "AzureSQL로");
        assert_eq!(attach_particle("AzureVM", ParticlePair::IGa), "AzureVM이");

        // KO-RT-13: Backticked/quoted code-switched IDs
        let bt = peel_korean_particles("`prod-aks-02`에서");
        assert!(bt.is_code_switched);
        assert_eq!(bt.stem, "prod-aks-02");
        let qt = peel_korean_particles("\"rg-vm-wus2\"의");
        assert!(qt.is_code_switched);
        assert_eq!(qt.stem, "rg-vm-wus2");

        // KO-RT-14: Operational compound bigrams (>=20)
        assert!(COMPOUND_BIGRAMS.len() >= 20);
        assert!(tokenize_korean_search_terms("가상 머신 노드 풀").contains(&"가상머신".to_string()));
        assert!(tokenize_korean_search_terms("가상 머신 노드 풀").contains(&"노드풀".to_string()));

        // KO-RT-15: Verified 1-syllable tech nouns
        assert_eq!(strip_korean_particles_safe("앱이"), "앱");
        assert_eq!(strip_korean_particles_safe("키가"), "키");
        assert_eq!(strip_korean_particles_safe("값은"), "값");
        assert_eq!(strip_korean_particles_safe("웹에서"), "웹");
        assert_eq!(strip_korean_particles_safe("표로"), "표");

        // KO-RT-16: Empty/whitespace attach_particle returns empty string
        assert_eq!(attach_particle("", ParticlePair::IGa), "");
        assert_eq!(attach_particle("   ", ParticlePair::EunNeun), "");

        // KO-RT-17: Fullwidth ASCII folding
        assert_eq!(normalize_korean_security_text("ｄｅｌｅｔｅ　ＩＱＬ"), "delete IQL");
    }
}
