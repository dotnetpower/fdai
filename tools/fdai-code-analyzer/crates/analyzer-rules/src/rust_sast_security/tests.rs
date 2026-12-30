// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

use super::*;

#[cfg(test)]
mod tests {
    use super::*;
    use analyzer_frontends::{extract_units_to_edb, SourceUnit};

    #[test]
    fn rust_float_range_guard_turbofish_u32_and_nested_quantifier_redos() {
        let safe_float = r#"
pub fn handle(req: &Req) -> Resp {
    let amount: f64 = match req.param("amount").parse() { Ok(v) => v, Err(_) => return Resp::bad() };
    if amount <= 0.0 || amount >= 100_000.0 { return Resp::bad(); }
    let balance = 1000.0 - amount;
    Resp::ok(&format!("{}", balance))
}
"#;
        let safe_u32 = r#"
pub fn handle(req: &Req) -> Resp {
    let age = match req.param("age").parse::<u32>() { Ok(a) => a, Err(_) => return Resp::bad() };
    Resp::ok(&register_user(age))
}
fn register_user(age: u32) -> String { format!("{}", age) }
"#;
        let vuln_redos = r#"
use regex::Regex;
pub fn handle(req: &Req) -> Resp {
    let input = req.param("data");
    let re = Regex::new(r"^(a+)+$").unwrap();
    Resp::ok(&format!("{}", re.is_match(&input)))
}
"#;
        let units = vec![
            SourceUnit { path: "safe_float.rs".to_owned(), content: safe_float.to_owned(), language: Language::Rust },
            SourceUnit { path: "safe_u32.rs".to_owned(), content: safe_u32.to_owned(), language: Language::Rust },
            SourceUnit { path: "vuln_redos.rs".to_owned(), content: vuln_redos.to_owned(), language: Language::Rust },
        ];
        let edb = extract_units_to_edb(&units);
        let hits = evaluate_rust_sast_security(&edb, &mut Vec::new());
        let has = |file: &str, cwe: &str| {
            hits.iter().any(|(nid, _, c, _, _)| {
                *c == cwe && edb.sym(edb.nodes[*nid as usize].span.file_id) == file
            })
        };
        assert!(!has("safe_float.rs", "CWE-20"), "float range guard must suppress CWE-20");
        assert!(!has("safe_u32.rs", "CWE-20"), "parse::<u32>() error guard must suppress CWE-20");
        assert!(has("vuln_redos.rs", "CWE-1333"), "nested quantifier regex must trigger CWE-1333");
    }
}
