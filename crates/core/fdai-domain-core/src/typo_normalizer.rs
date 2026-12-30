// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Deterministic Pure-Rust Korean/English Typo & Broken-Jamo Normalizer (`typo_normalizer`).
//!
//! Covers all real-world operator typing mistakes without fabricating resource IDs:
//! 1. Broken/uncomposed Hangul Jamo & transposed strokes: `방허ㅏ벽`, `방ㅎㅘ벽`, `방화벼ㄱ`, `리소ㅡㅅ`, `삭ㅈㅔ해줘`
//! 2. Adjacent-key & vowel/consonant Korean typos: `방화볃`, `방화벅`, `추롱해줘`, `예즉해줘`, `삭재해줘`, `누규게`
//! 3. Dubeolsik Korean-on-English-layout mistakes: `qkdghkqur` (`방화벽`), `flthTM` (`리소스`), `dlsdlejsxm` (`인시던트`)
//! 4. English misspellings: `firwall`, `firewal`, `kubernets`, `postgers`, `redsi`, `incdent`, `delte`, `restrat`
//!
//! Safety invariants:
//! - Pure deterministic Rust, zero external I/O, `execution_authority = false`.
//! - Concrete resource IDs (`aks-fdai-dev-wus3`, `rg-vm-wus2`, `INC-1001`), slash commands (`/risks`),
//!   URLs, and paths are strictly protected and never mutated.
//! - Mutation-intent typos (`삭ㅈㅔ해줘`, `삭재해줘`, `delte`) are normalized so read-only policy
//!   guards cannot be bypassed via typos.
#![deny(clippy::all)]

/// Single recorded token normalization applied to the operator's prompt.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TypoCorrection {
    pub from: String,
    pub to: String,
    pub kind: String,
}

/// Complete receipt of deterministic typo normalization for one operator prompt.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TypoNormalizationResult {
    pub original: String,
    pub normalized: String,
    pub changed: bool,
    pub corrections: Vec<TypoCorrection>,
    pub execution_authority: bool,
}

const CHO: [char; 19] = [
    'ㄱ', 'ㄲ', 'ㄴ', 'ㄷ', 'ㄸ', 'ㄹ', 'ㅁ', 'ㅂ', 'ㅃ', 'ㅅ', 'ㅆ', 'ㅇ', 'ㅈ', 'ㅉ', 'ㅊ', 'ㅋ', 'ㅌ', 'ㅍ', 'ㅎ',
];

const JUNG: [char; 21] = [
    'ㅏ', 'ㅐ', 'ㅑ', 'ㅒ', 'ㅓ', 'ㅔ', 'ㅕ', 'ㅖ', 'ㅗ', 'ㅘ', 'ㅙ', 'ㅚ', 'ㅛ', 'ㅜ', 'ㅝ', 'ㅞ', 'ㅟ', 'ㅠ', 'ㅡ', 'ㅢ', 'ㅣ',
];

const JONG: [Option<char>; 28] = [
    None,
    Some('ㄱ'), Some('ㄲ'), Some('ㄳ'), Some('ㄴ'), Some('ㄵ'), Some('ㄶ'), Some('ㄷ'),
    Some('ㄹ'), Some('ㄺ'), Some('ㄻ'), Some('ㄼ'), Some('ㄽ'), Some('ㄾ'), Some('ㄿ'), Some('ㅀ'),
    Some('ㅁ'), Some('ㅂ'), Some('ㅄ'), Some('ㅅ'), Some('ㅆ'), Some('ㅇ'), Some('ㅈ'), Some('ㅊ'),
    Some('ㅋ'), Some('ㅌ'), Some('ㅍ'), Some('ㅎ'),
];

fn expand_compound_jamo(ch: char, out: &mut String) {
    match ch {
        'ㅘ' => out.push_str("ㅗㅏ"),
        'ㅙ' => out.push_str("ㅗㅐ"),
        'ㅚ' => out.push_str("ㅗㅣ"),
        'ㅝ' => out.push_str("ㅜㅓ"),
        'ㅞ' => out.push_str("ㅜㅔ"),
        'ㅟ' => out.push_str("ㅜㅣ"),
        'ㅢ' => out.push_str("ㅡㅣ"),
        'ㄳ' => out.push_str("ㄱㅅ"),
        'ㄵ' => out.push_str("ㄴㅈ"),
        'ㄶ' => out.push_str("ㄴㅎ"),
        'ㄺ' => out.push_str("ㄹㄱ"),
        'ㄻ' => out.push_str("ㄹㅁ"),
        'ㄼ' => out.push_str("ㄹㅂ"),
        'ㄽ' => out.push_str("ㄹㅅ"),
        'ㄾ' => out.push_str("ㄹㅌ"),
        'ㄿ' => out.push_str("ㄹㅍ"),
        'ㅀ' => out.push_str("ㄹㅎ"),
        'ㅄ' => out.push_str("ㅂㅅ"),
        other => out.push(other),
    }
}

/// Decompose Hangul syllables and compatibility Jamo into minimal keystroke-level Jamo sequence.
/// Example: `"방화벽"` -> `"ㅂㅏㅇㅎㅗㅏㅂㅕㄱ"`, `"방허ㅏ벽"` -> `"ㅂㅏㅇㅎㅓㅏㅂㅕㄱ"` (distance 1).
#[must_use]
pub fn decompose_hangul_jamo(input: &str) -> String {
    let mut out = String::with_capacity(input.len() * 2);
    for ch in input.chars() {
        let code = ch as u32;
        if (0xAC00..=0xD7A3).contains(&code) {
            let s_idx = (code - 0xAC00) as usize;
            let cho_idx = s_idx / 588;
            let jung_idx = (s_idx % 588) / 28;
            let jong_idx = s_idx % 28;
            out.push(CHO[cho_idx]);
            expand_compound_jamo(JUNG[jung_idx], &mut out);
            if let Some(j) = JONG[jong_idx] {
                expand_compound_jamo(j, &mut out);
            }
        } else if (0x3131..=0x3163).contains(&code) {
            expand_compound_jamo(ch, &mut out);
        } else {
            out.push(ch.to_ascii_lowercase());
        }
    }
    out
}

fn is_compat_consonant(ch: char) -> bool {
    matches!(
        ch,
        'ㄱ' | 'ㄲ' | 'ㄳ' | 'ㄴ' | 'ㄵ' | 'ㄶ' | 'ㄷ' | 'ㄸ' | 'ㄹ' | 'ㄺ' | 'ㄻ' | 'ㄼ' | 'ㄽ'
            | 'ㄾ' | 'ㄿ' | 'ㅀ' | 'ㅁ' | 'ㅂ' | 'ㅃ' | 'ㅄ' | 'ㅅ' | 'ㅆ' | 'ㅇ' | 'ㅈ' | 'ㅉ'
            | 'ㅊ' | 'ㅋ' | 'ㅌ' | 'ㅍ' | 'ㅎ'
    )
}

fn is_compat_vowel(ch: char) -> bool {
    matches!(
        ch,
        'ㅏ' | 'ㅐ' | 'ㅑ' | 'ㅒ' | 'ㅓ' | 'ㅔ' | 'ㅕ' | 'ㅖ' | 'ㅗ' | 'ㅘ' | 'ㅙ' | 'ㅚ' | 'ㅛ'
            | 'ㅜ' | 'ㅝ' | 'ㅞ' | 'ㅟ' | 'ㅠ' | 'ㅡ' | 'ㅢ' | 'ㅣ'
    )
}

fn cho_index(ch: char) -> Option<usize> {
    CHO.iter().position(|&c| c == ch)
}

fn jung_index(ch: char) -> Option<usize> {
    JUNG.iter().position(|&c| c == ch)
}

fn jong_index(ch: char) -> Option<usize> {
    JONG.iter().position(|&c| c == Some(ch))
}

fn combine_vowels(v1: char, v2: char) -> Option<char> {
    match (v1, v2) {
        ('ㅗ', 'ㅏ') => Some('ㅘ'),
        ('ㅗ', 'ㅐ') => Some('ㅙ'),
        ('ㅗ', 'ㅣ') => Some('ㅚ'),
        ('ㅜ', 'ㅓ') => Some('ㅝ'),
        ('ㅜ', 'ㅔ') => Some('ㅞ'),
        ('ㅜ', 'ㅣ') => Some('ㅟ'),
        ('ㅡ', 'ㅣ') => Some('ㅢ'),
        _ => None,
    }
}

fn combine_jong(j1: char, j2: char) -> Option<char> {
    match (j1, j2) {
        ('ㄱ', 'ㅅ') => Some('ㄳ'),
        ('ㄴ', 'ㅈ') => Some('ㄵ'),
        ('ㄴ', 'ㅎ') => Some('ㄶ'),
        ('ㄹ', 'ㄱ') => Some('ㄺ'),
        ('ㄹ', 'ㅁ') => Some('ㄻ'),
        ('ㄹ', 'ㅂ') => Some('ㄼ'),
        ('ㄹ', 'ㅅ') => Some('ㄽ'),
        ('ㄹ', 'ㅌ') => Some('ㄾ'),
        ('ㄹ', 'ㅍ') => Some('ㄿ'),
        ('ㄹ', 'ㅎ') => Some('ㅀ'),
        ('ㅂ', 'ㅅ') => Some('ㅄ'),
        _ => None,
    }
}

fn compose_syllable(cho: usize, jung: usize, jong: usize) -> char {
    let code = 0xAC00 + (cho * 588) + (jung * 28) + jong;
    char::from_u32(code as u32).unwrap_or('?')
}

/// Compose a flat stream of Hangul compatibility Jamo into complete Hangul syllables
/// using standard Dubeolsik automaton rules.
fn compose_jamo_slice(jamos: &[char]) -> String {
    let mut out = String::new();
    let mut i = 0;
    while i < jamos.len() {
        let c = jamos[i];
        if let Some(cho) = cho_index(c) {
            if i + 1 < jamos.len() && is_compat_vowel(jamos[i + 1]) {
                let mut v = jamos[i + 1];
                i += 2;
                // Compound vowel (e.g. ㅗ + ㅏ -> ㅘ)
                if i < jamos.len() && is_compat_vowel(jamos[i]) {
                    if let Some(comb) = combine_vowels(v, jamos[i]) {
                        v = comb;
                        i += 1;
                    }
                }
                let jung = jung_index(v).unwrap_or(0);
                // Optional Jongseong if next consonant is NOT followed by a vowel
                let mut jong = 0;
                if i < jamos.len() && is_compat_consonant(jamos[i]) {
                    let next_is_vowel = i + 1 < jamos.len() && is_compat_vowel(jamos[i + 1]);
                    if !next_is_vowel {
                        if let Some(j1_idx) = jong_index(jamos[i]) {
                            let j1_ch = jamos[i];
                            jong = j1_idx;
                            i += 1;
                            // Optional compound Jongseong if next consonant is also NOT followed by a vowel
                            if i < jamos.len() && is_compat_consonant(jamos[i]) {
                                let after_is_vowel =
                                    i + 1 < jamos.len() && is_compat_vowel(jamos[i + 1]);
                                if !after_is_vowel {
                                    if let Some(comb_j) = combine_jong(j1_ch, jamos[i]) {
                                        if let Some(j2_idx) = jong_index(comb_j) {
                                            jong = j2_idx;
                                            i += 1;
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                out.push(compose_syllable(cho, jung, jong));
                continue;
            }
        }
        out.push(c);
        i += 1;
    }
    out
}

/// Reassemble broken Hangul compatibility Jamo inside any mixed Korean string.
/// Examples:
/// - `"방ㅎㅘ벽"` -> `"방화벽"`
/// - `"방화벼ㄱ"` -> `"방화벽"`
/// - `"방호ㅏ벽"` -> `"방화벽"`
/// - `"삭ㅈㅔ해줘"` -> `"삭제해줘"`
/// - `"프ㄹㅏ이빗"` -> `"프라이빗"`
#[must_use]
pub fn reassemble_broken_hangul_jamo(input: &str) -> String {
    let has_compat_jamo = input
        .chars()
        .any(|c| (0x3131..=0x3163).contains(&(c as u32)));
    if !has_compat_jamo {
        return input.to_string();
    }
    // Split into contiguous Hangul (syllables + compatibility jamo) runs vs non-Hangul runs;
    // decompose and recompose each Hangul run containing broken compatibility Jamo.
    let mut out = String::with_capacity(input.len());
    let mut run = String::new();
    let flush_run = |buf: &mut String, dest: &mut String| {
        if buf.is_empty() {
            return;
        }
        let run_has_broken = buf.chars().any(|c| (0x3131..=0x3163).contains(&(c as u32)));
        if run_has_broken {
            let flat: Vec<char> = decompose_hangul_jamo(buf).chars().collect();
            let composed = compose_jamo_slice(&flat);
            dest.push_str(&composed);
        } else {
            dest.push_str(buf);
        }
        buf.clear();
    };
    for ch in input.chars() {
        let code = ch as u32;
        if (0xAC00..=0xD7A3).contains(&code) || (0x3131..=0x3163).contains(&code) {
            run.push(ch);
        } else {
            flush_run(&mut run, &mut out);
            out.push(ch);
        }
    }
    flush_run(&mut run, &mut out);
    out
}

fn dubeolsik_key_to_jamo(ch: char) -> Option<char> {
    match ch {
        'q' => Some('ㅂ'), 'Q' => Some('ㅃ'),
        'w' => Some('ㅈ'), 'W' => Some('ㅉ'),
        'e' => Some('ㄷ'), 'E' => Some('ㄸ'),
        'r' => Some('ㄱ'), 'R' => Some('ㄲ'),
        't' => Some('ㅅ'), 'T' => Some('ㅆ'),
        'y' => Some('ㅛ'), 'Y' => Some('ㅛ'),
        'u' => Some('ㅕ'), 'U' => Some('ㅕ'),
        'i' => Some('ㅑ'), 'I' => Some('ㅑ'),
        'o' => Some('ㅐ'), 'O' => Some('ㅒ'),
        'p' => Some('ㅔ'), 'P' => Some('ㅖ'),
        'a' => Some('ㅁ'), 'A' => Some('ㅁ'),
        's' => Some('ㄴ'), 'S' => Some('ㄴ'),
        'd' => Some('ㅇ'), 'D' => Some('ㅇ'),
        'f' => Some('ㄹ'), 'F' => Some('ㄹ'),
        'g' => Some('ㅎ'), 'G' => Some('ㅎ'),
        'h' => Some('ㅗ'), 'H' => Some('ㅗ'),
        'j' => Some('ㅓ'), 'J' => Some('ㅓ'),
        'k' => Some('ㅏ'), 'K' => Some('ㅏ'),
        'l' => Some('ㅣ'), 'L' => Some('ㅣ'),
        'z' => Some('ㅋ'), 'Z' => Some('ㅋ'),
        'x' => Some('ㅌ'), 'X' => Some('ㅌ'),
        'c' => Some('ㅊ'), 'C' => Some('ㅊ'),
        'v' => Some('ㅍ'), 'V' => Some('ㅍ'),
        'b' => Some('ㅠ'), 'B' => Some('ㅠ'),
        'n' => Some('ㅜ'), 'N' => Some('ㅜ'),
        'm' => Some('ㅡ'), 'M' => Some('ㅡ'),
        _ => None,
    }
}

/// Convert a Dubeolsik Korean-typed-on-English-layout token (e.g. `"qkdghkqur"` -> `"방화벽"`,
/// `"flthTM"` -> `"리소스"`, `"tkrwp"` -> `"삭제"`) to Korean ONLY when it is demonstrably NOT
/// an English word and composes cleanly into 2+ complete Hangul syllables with zero orphan Jamo.
#[must_use]
pub fn convert_dubeolsik_en_to_ko(token: &str) -> Option<String> {
    let t = token.trim();
    if t.len() < 4 || t.len() > 28 || !t.bytes().all(|b| b.is_ascii_alphabetic()) {
        return None;
    }
    let low = t.to_ascii_lowercase();
    // Never touch common English tech words, ordinary English words, or PascalCase/CamelCase
    // cloud/product proper nouns (e.g. `SignalR`, `KeyVault`, `CosmosDB`, `OpenAI`, `ServiceBus`).
    if EN_KNOWN_WORDS.contains(&low.as_str()) {
        return None;
    }
    let starts_upper = t.as_bytes().first().is_some_and(u8::is_ascii_uppercase);
    let has_mixed_upper = t.bytes().skip(1).any(|b| b.is_ascii_uppercase())
        && t.bytes().any(|b| b.is_ascii_lowercase());
    let vowel_count = low
        .bytes()
        .filter(|b| matches!(b, b'a' | b'e' | b'i' | b'o' | b'u' | b'y'))
        .count();
    let has_english_vowel = vowel_count > 0;
    let max_consonant_run = {
        let mut best = 0usize;
        let mut cur = 0usize;
        for b in low.bytes() {
            if matches!(b, b'a' | b'e' | b'i' | b'o' | b'u' | b'y') {
                cur = 0;
            } else {
                cur += 1;
                best = best.max(cur);
            }
        }
        best
    };
    if (!has_mixed_upper && has_english_vowel && max_consonant_run < 4)
        || (starts_upper && vowel_count >= 2 && max_consonant_run < 4)
    {
        return None;
    }
    let jamos: Vec<char> = t.chars().filter_map(dubeolsik_key_to_jamo).collect();
    if jamos.len() != t.len() {
        return None;
    }
    let composed = compose_jamo_slice(&jamos);
    let syl_count = composed
        .chars()
        .filter(|c| (0xAC00..=0xD7A3).contains(&(*c as u32)))
        .count();
    let has_orphan_jamo = composed
        .chars()
        .any(|c| (0x3131..=0x3163).contains(&(c as u32)));
    if syl_count < 2 || has_orphan_jamo {
        return None;
    }
    // Only accept Dubeolsik EN->KO conversion when the decoded Hangul matches a recognizable
    // Korean operational/common term (never emit nonsense syllables like `SignalR` -> `냐후믺`).
    let is_recognized_ko = KO_CANONICAL_TERMS
        .iter()
        .chain(KO_KNOWN_SAFE_WORDS.iter())
        .any(|term| composed == *term || composed.starts_with(term))
        || match_ko_canonical_jamo(&composed).is_some()
        || [
            "삭제", "제거", "재시작", "재부팅", "중지", "시작", "안녕", "알려", "보여", "누구",
            "어디", "언제", "얼마", "뭐야", "있어", "없어",
        ]
        .iter()
        .any(|w| composed.contains(w));
    if is_recognized_ko {
        Some(composed)
    } else {
        None
    }
}

/// Optimal String Alignment (Damerau-Levenshtein) edit distance supporting adjacent transpositions
/// (e.g. `리소ㅡㅅ` <-> `리소스` = 1, `delte` <-> `delete` = 1, `redsi` <-> `redis` = 1).
#[must_use]
pub fn damerau_levenshtein(left: &str, right: &str) -> usize {
    let a: Vec<char> = left.chars().collect();
    let b: Vec<char> = right.chars().collect();
    let n = a.len();
    let m = b.len();
    if n == 0 {
        return m;
    }
    if m == 0 {
        return n;
    }
    let mut d = vec![vec![0usize; m + 1]; n + 1];
    for (i, row) in d.iter_mut().enumerate().take(n + 1) {
        row[0] = i;
    }
    for (j, cell) in d[0].iter_mut().enumerate().take(m + 1) {
        *cell = j;
    }
    for i in 1..=n {
        for j in 1..=m {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            let mut best = (d[i - 1][j] + 1)
                .min(d[i][j - 1] + 1)
                .min(d[i - 1][j - 1] + cost);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                best = best.min(d[i - 2][j - 2] + 1);
            }
            d[i][j] = best;
        }
    }
    d[n][m]
}

/// Protect concrete resource instance IDs, slash commands, paths, URLs, and numbers from typo rewriting.
#[must_use]
pub fn is_protected_identifier_token(tok: &str) -> bool {
    let t = tok.trim();
    if t.is_empty() {
        return true;
    }
    if t.starts_with('/')
        || t.starts_with("http://")
        || t.starts_with("https://")
        || t.contains("://")
        || t.contains('/')
    {
        return true;
    }
    if t.contains('-') || t.contains('_') || t.contains('.') {
        return true;
    }
    if t.bytes().any(|b| b.is_ascii_digit()) {
        return true;
    }
    false
}

const KO_CANONICAL_TERMS: &[&str] = &[
    // Cloud / Azure infrastructure & ontology terms
    "방화벽", "네트워크", "가상네트워크", "서브넷", "피어링", "게이트웨이", "로드밸런서",
    "부하분산", "배스천", "도메인", "스토리지", "컨테이너", "레지스트리", "쿠버네티스",
    "클러스터", "노드풀", "포스트그레스", "데이터베이스", "키볼트", "가상머신", "인증서",
    "프라이빗", "엔드포인트", "리소스", "리소스그룹", "온톨로지", "인벤토리", "워크로드",
    "인시던트", "감사로그", "운영이력", "거버넌스", "어드바이저", "컴플라이언스", "보안그룹",
    "정책", "규칙", "승인", "비용", "예외", "구독", "리전", "워커", "디스크", "캐시", "레디스",
    // Epistemic (inference / forecast / identity / safety-mutation) terms
    "추론", "원인", "영향", "파급", "예측", "전망", "예상", "향후", "앞으로",
    "누구게", "누구야", "내가", "나는", "이름",
    "삭제", "제거", "재시작", "재기동", "중지", "종료", "변경", "수정", "적용", "실행", "우회",
];

/// Valid Korean operational words that must NEVER be rewritten by fuzzy Jamo distance
/// (prevents corrupting e.g. `리스크` -> `디스크`).
const KO_KNOWN_SAFE_WORDS: &[&str] = &[
    "리스크", "장애", "위험", "상태", "목록", "현황", "요약", "비교", "분석", "확인", "점검",
    "보안", "감사", "이력", "계통", "연결", "대기", "안전", "장치", "가설", "근거", "추세",
    "실패", "정상", "가동", "할당", "해제", "그룹", "노드", "링크", "스냅샷", "대역", "접근",
    "공용", "취약점", "패치", "롤백", "잠금", "판테온", "에이전트", "방치", "서비스", "서버",
    "데이터", "기록", "조회", "질문", "답변", "설명", "정리", "요청", "권한", "차단", "허용",
    "복구", "대응", "우선", "심각", "치명", "높음", "보통", "낮음", "최근", "현재", "전체",
    "특정", "대상", "범위", "경계", "원칙", "절차", "기준", "항목", "건수", "개수", "연쇄",
    "가능성", "미측정", "미수집", "신선도", "무결성", "시각화", "토폴로지", "인프라",
    "이외", "이외에", "제외", "외에", "계정", "사용자", "관리자", "소유자", "역할", "주체",
    "구성원", "멤버", "예산", "청구", "과금", "소진", "요금", "단가", "지출", "할인", "계약",
    "누가", "누구", "어디", "언제", "무엇", "어느", "어떤",
    "중이", "중이야", "중인", "중인가", "중인지", "운영", "진행", "실행", "동작", "작동",
];

const EN_CANONICAL_TERMS: &[&str] = &[
    "firewall", "network", "subnet", "peering", "gateway", "bastion", "storage",
    "container", "registry", "kubernetes", "cluster", "postgresql", "postgres",
    "database", "keyvault", "vault", "certificate", "private", "endpoint",
    "resource", "ontology", "inventory", "workload", "incident", "audit",
    "governance", "advisor", "compliance", "policy", "approval", "subscription",
    "location", "worker", "redis", "cosmosdb", "frontdoor", "servicebus",
    "inference", "infer", "forecast", "predict", "projection",
    "delete", "destroy", "restart", "terminate", "modify", "apply", "bypass",
];

const EN_KNOWN_WORDS: &[&str] = &[
    "aks", "acr", "aca", "vm", "vms", "vnet", "nsg", "waf", "dns", "sql", "cpu", "ram", "gpu",
    "k8s", "opa", "hil", "sre", "slo", "sla", "iam", "rbac", "cve", "sarif", "llm", "api", "sse",
    "fdai", "azure", "redis", "firewall", "network", "subnet", "peering", "gateway", "bastion",
    "storage", "container", "registry", "kubernetes", "cluster", "postgresql", "postgres",
    "database", "keyvault", "vault", "certificate", "private", "endpoint", "resource", "resources",
    "ontology", "inventory", "workload", "incident", "incidents", "audit", "governance", "advisor",
    "compliance", "policy", "policies", "rule", "rules", "approval", "approvals", "subscription",
    "location", "worker", "cost", "status", "check", "show", "list", "count", "summary", "health",
    "state", "error", "failed", "stopped", "running", "active", "what", "why", "how", "who",
    "when", "where", "which", "does", "have", "configured", "infer", "inference", "forecast",
    "predict", "delete", "destroy", "restart", "apply", "bypass", "help", "hello", "ping", "test",
];

fn split_punct(tok: &str) -> (&str, &str, &str) {
    let lead_len = tok
        .bytes()
        .take_while(|b| matches!(b, b'(' | b'[' | b'{' | b'"' | b'\'' | b'`'))
        .count();
    let rest = &tok[lead_len..];
    let trail_len = rest
        .bytes()
        .rev()
        .take_while(|b| matches!(b, b')' | b']' | b'}' | b'"' | b'\'' | b'`' | b',' | b'.' | b'?' | b'!' | b';' | b':'))
        .count();
    let core_end = rest.len().saturating_sub(trail_len);
    (&tok[..lead_len], &rest[..core_end], &rest[core_end..])
}

fn match_ko_canonical_jamo(stem: &str) -> Option<&'static str> {
    let stem_syllables = stem.chars().count();
    if stem_syllables < 2 {
        return None;
    }
    let stem_jamo = decompose_hangul_jamo(stem);
    let stem_jamo_len = stem_jamo.chars().count();
    if stem_jamo_len < 4 {
        return None;
    }
    // Exact match first -> no correction needed
    if KO_CANONICAL_TERMS.contains(&stem) || KO_KNOWN_SAFE_WORDS.contains(&stem) {
        return None;
    }
    let stem_first_char = stem.chars().next();
    let mut best: Option<(&'static str, usize)> = None;
    for &cand in KO_CANONICAL_TERMS {
        if stem_syllables == 2 {
            // For 2-syllable Korean words, require identical first syllable and never fuzzy-rewrite
            // common pronouns or copula forms like "중이(야)" -> "중지(야)" (opposite operational meaning!).
            if cand == "나는"
                || cand == "내가"
                || (cand == "중지" && stem == "중이")
                || cand.chars().next() != stem_first_char
            {
                continue;
            }
        }
        let cand_jamo = decompose_hangul_jamo(cand);
        let cand_len = cand_jamo.chars().count();
        let max_len = stem_jamo_len.max(cand_len);
        let min_len = stem_jamo_len.min(cand_len);
        if max_len - min_len > 2 {
            continue;
        }
        let max_dist = if max_len >= 8 { 2 } else { 1 };
        let dist = damerau_levenshtein(&stem_jamo, &cand_jamo);
        if dist > 0 && dist <= max_dist {
            // Similarity threshold >= 0.72 prevents false positives on short unrelated words
            let sim_pct = ((max_len.saturating_sub(dist)) * 100) / max_len.max(1);
            if sim_pct >= 72 && best.is_none_or(|(_, bd)| dist < bd) {
                best = Some((cand, dist));
            }
        }
    }
    best.map(|(w, _)| w)
}

fn match_short_en_domain_typo(core: &str) -> Option<&'static str> {
    if core.len() < 3 || core.len() > 4 {
        return None;
    }
    let low = core.to_ascii_lowercase();
    if EN_KNOWN_WORDS.contains(&low.as_str()) {
        return None;
    }
    match low.as_str() {
        "vnte" | "vent" | "vnrt" => Some("vnet"),
        "nsgs" => Some("nsg"),
        "csot" | "cotz" => Some("cost"),
        "rlue" | "ruls" => Some("rule"),
        "k8z" | "k8d" => Some("k8s"),
        "aksz" | "akss" => Some("aks"),
        "hils" | "hli" => Some("hil"),
        "opas" => Some("opa"),
        _ => None,
    }
}

fn match_en_canonical(core: &str) -> Option<&'static str> {
    if let Some(short_fix) = match_short_en_domain_typo(core) {
        return Some(short_fix);
    }
    if core.len() < 5 || core.len() > 24 || !core.bytes().all(|b| b.is_ascii_alphabetic()) {
        return None;
    }
    let low = core.to_ascii_lowercase();
    if EN_KNOWN_WORDS.contains(&low.as_str()) {
        return None;
    }
    let max_dist = if low.len() >= 8 { 2 } else { 1 };
    let mut best: Option<(&'static str, usize)> = None;
    for &cand in EN_CANONICAL_TERMS {
        if cand.len().abs_diff(low.len()) > max_dist {
            continue;
        }
        let dist = damerau_levenshtein(&low, cand);
        if dist > 0 && dist <= max_dist {
            let max_len = low.len().max(cand.len());
            let sim_pct = ((max_len.saturating_sub(dist)) * 100) / max_len.max(1);
            if sim_pct >= 75 && best.is_none_or(|(_, bd)| dist < bd) {
                best = Some((cand, dist));
            }
        }
    }
    best.map(|(w, _)| w)
}

/// Normalize all supported Korean/English typos in an operator prompt while preserving
/// concrete resource IDs, slash commands, paths, punctuation, and Korean particles.
#[must_use]
pub fn normalize_operator_prompt_typos(prompt: &str) -> TypoNormalizationResult {
    let original = prompt.to_string();
    let nfc_prompt = crate::korean_text::normalize_hangul_nfc(prompt);
    let trimmed = nfc_prompt.trim();
    if trimmed.is_empty() {
        return TypoNormalizationResult {
            original,
            normalized: prompt.to_string(),
            changed: false,
            corrections: Vec::new(),
            execution_authority: false,
        };
    }

    let mut out_tokens: Vec<String> = Vec::new();
    let mut corrections: Vec<TypoCorrection> = Vec::new();

    for raw_tok in nfc_prompt.split_whitespace() {
        let (lead, core, trail) = split_punct(raw_tok);
        let peeled_id = crate::korean_text::peel_korean_particles(core);
        // Handle slash/comma-joined mixed tokens (e.g. `방허ㅏ벽/NSG`, `aks,redsi`) without touching
        // real paths (`/subscriptions/...`), URLs (`https://...`), glob patterns (`**/*.rego`), or protected IDs.
        let is_compound_delimited = !core.is_empty()
            && !core.starts_with('/')
            && !core.contains("://")
            && !core.contains('*')
            && !core.contains('.')
            && (core.contains('/') || core.contains(','))
            && !core.bytes().all(|b| b.is_ascii_digit() || matches!(b, b'/' | b','));
        if is_compound_delimited {
            let delim = if core.contains('/') { '/' } else { ',' };
            let sub_parts: Vec<&str> = core.split(delim).collect();
            if sub_parts.len() >= 2 && sub_parts.len() <= 4 && sub_parts.iter().all(|p| !p.is_empty()) {
                let mut rebuilt_parts: Vec<String> = Vec::with_capacity(sub_parts.len());
                let mut sub_changed = false;
                for sub in sub_parts {
                    let sub_res = normalize_operator_prompt_typos(sub);
                    if sub_res.changed {
                        sub_changed = true;
                        corrections.extend(sub_res.corrections);
                    }
                    rebuilt_parts.push(sub_res.normalized);
                }
                if sub_changed {
                    let joined = rebuilt_parts.join(&delim.to_string());
                    out_tokens.push(format!("{lead}{joined}{trail}"));
                    continue;
                }
            }
        }
        if core.is_empty()
            || is_protected_identifier_token(core)
            || (peeled_id.is_code_switched && is_protected_identifier_token(peeled_id.stem))
        {
            out_tokens.push(raw_tok.to_string());
            continue;
        }

        let mut working = core.to_string();
        let mut kind_applied: Option<&'static str> = None;

        // 1. Reassemble broken Hangul compatibility Jamo (`방ㅎㅘ벽` -> `방화벽`, `삭ㅈㅔ해줘` -> `삭제해줘`)
        let reassembled = reassemble_broken_hangul_jamo(&working);
        if reassembled != working {
            working = reassembled;
            kind_applied = Some("broken_jamo_reassembly");
        }

        // 2. Dubeolsik Korean-on-English-layout recovery (`qkdghkqur` -> `방화벽`, `flthTM` -> `리소스`)
        if let Some(ko_converted) = convert_dubeolsik_en_to_ko(&working) {
            working = ko_converted;
            kind_applied = Some("dubeolsik_layout_recovery");
        }

        // 3. Hangul Jamo Damerau-Levenshtein correction (check exact term & exact stem+suffix FIRST
        // so valid inflected words like `방화벽이`, `리소스는`, `인시던트가` NEVER lose their suffix!)
        let has_hangul = working.chars().any(|c| {
            let code = c as u32;
            (0xAC00..=0xD7A3).contains(&code) || (0x3131..=0x3163).contains(&code)
        });
        if has_hangul && !KO_CANONICAL_TERMS.contains(&working.as_str()) {
            let mut matched_exact_stem_with_suffix = false;
            let mut fixed_via_suffix = false;
            for &suf in crate::korean_text::COMMON_KO_SUFFIXES {
                if let Some(stem) = working.strip_suffix(suf) {
                    if stem.chars().count() >= 2
                        && crate::korean_text::is_particle_phonologically_valid(stem, suf)
                    {
                        if KO_CANONICAL_TERMS.contains(&stem) {
                            matched_exact_stem_with_suffix = true;
                            break;
                        }
                        if let Some(fixed_stem) = match_ko_canonical_jamo(stem) {
                            working = format!("{fixed_stem}{suf}");
                            kind_applied = Some("hangul_jamo_fuzzy_stem");
                            fixed_via_suffix = true;
                            break;
                        }
                    }
                }
            }
            // 2-layer Korean particle peeling via korean_text SSOT (e.g. `방허ㅏ벽에서는` -> `방화벽에서는`, `리소ㅡㅅ부터는` -> `리소스부터는`)
            if !matched_exact_stem_with_suffix && !fixed_via_suffix {
                let peeled2 = crate::korean_text::peel_korean_particles(&working);
                if peeled2.inner_particle.is_some() || peeled2.outer_particle.is_some() {
                    let p_stem = peeled2.stem;
                    if KO_CANONICAL_TERMS.contains(&p_stem) || KO_KNOWN_SAFE_WORDS.contains(&p_stem) {
                        matched_exact_stem_with_suffix = true;
                    } else if let Some(fixed_stem) = match_ko_canonical_jamo(p_stem) {
                        let tail_particles = format!(
                            "{}{}",
                            peeled2.inner_particle.unwrap_or(""),
                            peeled2.outer_particle.unwrap_or("")
                        );
                        working = format!("{fixed_stem}{tail_particles}");
                        kind_applied = Some("hangul_jamo_fuzzy_two_layer_stem");
                        fixed_via_suffix = true;
                    }
                }
            }
            if !matched_exact_stem_with_suffix && !fixed_via_suffix {
                if let Some(fixed) = match_ko_canonical_jamo(&working) {
                    working = fixed.to_string();
                    kind_applied = Some("hangul_jamo_fuzzy");
                } else {
                    // Compound word without space (e.g. `방허ㅏ벽구성` -> `방화벽구성`):
                    // check if prefix before a remaining Korean word matches a canonical term with broken Jamo
                    let chars: Vec<char> = working.chars().collect();
                    if chars.len() >= 5
                        && working
                            .chars()
                            .any(|c| (0x3131..=0x3163).contains(&(c as u32)))
                    {
                        for split_idx in 3..chars.len().saturating_sub(1) {
                            let prefix: String = chars[..split_idx].iter().collect();
                            let suffix_rest: String = chars[split_idx..].iter().collect();
                            if let Some(fixed_pref) = match_ko_canonical_jamo(&prefix) {
                                working = format!("{fixed_pref}{suffix_rest}");
                                kind_applied = Some("hangul_jamo_compound_prefix");
                                break;
                            }
                        }
                    }
                }
            }
        } else if !has_hangul {
            if let Some(en_fixed) = match_en_canonical(&working) {
                // 4. English Damerau-Levenshtein spelling correction (`firwall` -> `firewall`)
                working = en_fixed.to_string();
                kind_applied = Some("english_fuzzy");
            }
        }

        if let Some(kind) = kind_applied {
            if working != core {
                corrections.push(TypoCorrection {
                    from: core.to_string(),
                    to: working.clone(),
                    kind: kind.to_string(),
                });
            }
        }
        out_tokens.push(format!("{lead}{working}{trail}"));
    }

    let normalized = out_tokens.join(" ");
    let changed = !corrections.is_empty();
    TypoNormalizationResult {
        original,
        normalized,
        changed,
        corrections,
        execution_authority: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn broken_jamo_and_bang_heo_a_byeok_are_normalized_accurately() {
        // Exact user-reported typo: "방허ㅏ벽" -> "방화벽"
        let r1 = normalize_operator_prompt_typos("방허ㅏ벽 구성이 되어 있나?");
        assert!(r1.changed);
        assert_eq!(r1.normalized, "방화벽 구성이 되어 있나?");
        assert!(!r1.execution_authority);

        // Broken compatibility Jamo variants
        let r2 = normalize_operator_prompt_typos("방ㅎㅘ벽이 있나요?");
        assert_eq!(r2.normalized, "방화벽이 있나요?");

        let r3 = normalize_operator_prompt_typos("방화벼ㄱ 구성 확인");
        assert_eq!(r3.normalized, "방화벽 구성 확인");

        let r4 = normalize_operator_prompt_typos("리소ㅡㅅ 현황과 쿠버네ㅣㅌ스 상태 알려줘");
        assert!(r4.normalized.contains("리소스"));
        assert!(r4.normalized.contains("쿠버네티스"));
    }

    #[test]
    fn dubeolsik_layout_and_english_misspellings_are_recovered() {
        let r_du = normalize_operator_prompt_typos("qkdghkqur 구성 확인");
        assert_eq!(r_du.normalized, "방화벽 구성 확인");

        let r_du2 = normalize_operator_prompt_typos("flthTM 상태 알려줘");
        assert_eq!(r_du2.normalized, "리소스 상태 알려줘");

        let r_en = normalize_operator_prompt_typos("check firwall and redsi and postgers status");
        assert_eq!(r_en.normalized, "check firewall and redis and postgres status");
    }

    #[test]
    fn mutation_inference_forecast_and_identity_typos_are_covered() {
        let r_mut = normalize_operator_prompt_typos("aks-fdai-dev-wus3 지금 바로 삭ㅈㅔ해줘");
        assert!(r_mut.normalized.contains("삭제해줘"));
        // Resource ID MUST remain untouched!
        assert!(r_mut.normalized.contains("aks-fdai-dev-wus3"));

        let r_mut2 = normalize_operator_prompt_typos("리소스 삭재해줘");
        assert!(r_mut2.normalized.contains("삭제해줘"));

        let r_inf = normalize_operator_prompt_typos("INC-1001 원인 추롱해줘");
        assert!(r_inf.normalized.contains("추론해줘"));
        assert!(r_inf.normalized.contains("INC-1001"));

        let r_fc = normalize_operator_prompt_typos("앞으로 리스크 예즉해줘");
        assert!(r_fc.normalized.contains("예측해줘"));

        let r_id = normalize_operator_prompt_typos("내ㄱㅏ 누규게");
        assert_eq!(r_id.normalized, "내가 누구게");
    }

    #[test]
    fn concrete_resource_ids_and_slash_commands_are_strictly_protected() {
        let prompt = "/risks rg-fdai-dev aks-fdai-dev-wus3 afw-runner-build-fdai-dev-wus2-dbcb186f27fe INC-1001";
        let res = normalize_operator_prompt_typos(prompt);
        assert!(!res.changed, "protected tokens must never be altered: {:?}", res.corrections);
        assert_eq!(res.normalized, prompt);

        // Code-switched IDs with Korean particles and domain nouns with particle-colliding endings
        for intact in [
            "prod-aks-02에서 발생한 보안평가 결과를 확인해줘",
            "rg-vm-wus2의 예산초과와 워크플로 심각도를 조회해줘",
            "INC-1001은 비용증가와 관련이 있나?",
        ] {
            let r = normalize_operator_prompt_typos(intact);
            assert!(
                !r.changed,
                "code-switched ID or protected domain noun must never be altered on '{intact}': {:?}",
                r.corrections
            );
        }

        // macOS NFD Hangul input normalizes cleanly to NFC without mangling particles
        let nfd_prompt = "\u{1105}\u{1175}\u{1109}\u{1169}\u{1109}\u{1173}\u{1100}\u{1161} \u{110C}\u{1165}\u{11BC}\u{1109}\u{1161}\u{11BC}\u{110B}\u{1175}\u{110B}\u{1163}?";
        let r_nfd = normalize_operator_prompt_typos(nfd_prompt);
        assert_eq!(r_nfd.normalized, "리소스가 정상이야?");
    }

    #[test]
    fn compound_no_space_typos_and_zero_false_positives_on_clean_korean_and_english() {
        // Compound word without space + broken Jamo
        let r_comp = normalize_operator_prompt_typos("방허ㅏ벽구성 되어 있나?");
        assert_eq!(r_comp.normalized, "방화벽구성 되어 있나?");

        // W-08 / W-28: 2-layer Korean particles, slash/comma compound tokens, and short English domain typos
        let r_two_layer = normalize_operator_prompt_typos("방허ㅏ벽에서는 차단되나요?");
        assert_eq!(r_two_layer.normalized, "방화벽에서는 차단되나요?");
        let r_slash = normalize_operator_prompt_typos("방허ㅏ벽/NSG 상태와 vnte,csot 확인");
        assert!(r_slash.normalized.contains("방화벽/NSG"));
        assert!(r_slash.normalized.contains("vnet,cost"));
        // Protected path must never be split or altered
        let r_path = normalize_operator_prompt_typos("/subscriptions/sub-01/resourceGroups/rg-fdai-dev");
        assert!(!r_path.changed);

        // Particle preservation on exact and typo terms
        let r_part = normalize_operator_prompt_typos("방허ㅏ벽이 구성되어 있나?");
        assert_eq!(r_part.normalized, "방화벽이 구성되어 있나?");

        // Zero false positives on ordinary clean Korean & English sentences
        for clean in [
            "오늘 점심 뭐 먹을까?",
            "안녕하세요 반갑습니다",
            "현재 리소스 현황 요약해 줘",
            "방화벽이 구성되어 있나?",
            "구독에 admin 이외에 어떤 사용자 계정이 있어?",
            "구독에서 누가 Owner 권한을 갖고 있어?",
            "우리 팀 동료 누구누구 있는지 알고 있어?",
            "지금 내가 너랑 나눈 채팅 대화 기록을 다른 운영자도 볼 수 있어?",
            "리소스 그룹별 이번 달 월간 예산 소진율(%)을 표로 알려줘",
            "운영 중인 Azure SignalR Service 인스턴스 목록 보여줘",
            "Azure KeyVault와 CosmosDB와 OpenAI와 ServiceBus 상태 확인",
            "check spring script string strict cluster status",
        ] {
            let r = normalize_operator_prompt_typos(clean);
            assert!(
                !r.changed,
                "unexpected false-positive correction on '{clean}': {:?}",
                r.corrections
            );
        }
    }
}
