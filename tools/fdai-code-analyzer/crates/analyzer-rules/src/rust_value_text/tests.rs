// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Tests of the value reading in `rust_value_text`.

use super::*;

/// Runs `check` on the first function of `src`.
fn on<R>(src: &str, check: impl Fn(&FnText<'_>) -> R) -> R {
    let facts = RustFacts::of_files(vec![src]);
    check(&FnText::at_line(&facts, src, 1))
}

#[test]
fn tells_sql_from_sentences() {
    for sql in [
        "SELECT id FROM t WHERE x = '{}'",
        "select * from t where id = {id}",
        " AND name = '{}'",
        " ORDER BY {}",
        "UPDATE t SET a = {a}",
        "tags LIKE '%{}%'",
    ] {
        assert!(is_sql_text(sql), "{sql}");
    }
    for prose in [
        "Select an allowed region from the list and retry {code}",
        "Update {name} and set it again",
        "Phase 2 failed for {id} and was rolled back",
        "check: {n} files differ, update them",
    ] {
        assert!(!is_sql_text(prose), "{prose}");
    }
}

#[test]
fn quoted_numbers_and_constants_are_inert_but_raw_text_is_not() {
    let src = r##"fn list(tenant: &str, limit: i64, order: &str) -> String {
        let tenant_lit = pg_quote_literal(tenant);
        let limit = limit.clamp(1, 100);
        let mut clauses = vec![format!("tenant = {tenant_lit}")];
        if limit > 3 { clauses.push("active".to_string()); }
        let where_sql = clauses.join(" AND ");
        let dir = match limit { 1 => "ASC", _ => "DESC" };
        let mut raw = Vec::new();
        raw.push(format!("name = '{order}'"));
        let raw_sql = raw.join(" OR ");
    }"##;
    let facts = RustFacts::of_files(vec![src]);
    let t = FnText::at_line(&facts, src, 1);
    assert!(!t.formats_unquoted_sql(r#"format!("SELECT * FROM {TABLE} WHERE {where_sql} ORDER BY id {dir} LIMIT {limit}")"#));
    assert!(!t.formats_unquoted_sql(r#"format!("SELECT {} FROM t WHERE a = '{}'", tenant.len(), tenant.replace('\'', "''"))"#));
    assert!(t.formats_unquoted_sql(r#"format!("SELECT * FROM t ORDER BY {order}")"#));
    assert!(t.formats_unquoted_sql(r#"format!("SELECT * FROM t WHERE x = '{}'", tenant)"#));
    assert!(t.formats_unquoted_sql(r#"format!("SELECT * FROM t WHERE {raw_sql}")"#));
}

#[test]
fn a_later_unquoted_append_spoils_the_variable() {
    let src = "fn f(name: &str) { let mut sql = String::from(\"SELECT 1 FROM t WHERE a = 1\"); sql.push_str(name); }";
    assert!(!on(src, |t| t.is_inert("&sql")));
    let safe = "fn f(name: &str) { let mut sql = String::from(\"SELECT 1\"); sql.push_str(\" FROM t\"); }";
    assert!(on(safe, |t| t.is_inert("&sql")));
}

#[test]
fn shadowing_a_parameter_keeps_its_origin() {
    let quoted = "fn f(id: &str) { let id = quote_literal(id); }";
    assert!(on(quoted, |t| t.is_inert("id")));
    let trimmed = "fn f(id: &str) { let id = id.trim(); }";
    assert!(!on(trimmed, |t| t.is_inert("id")));
}

/// Whether the last `format!` of the first function builds SQL around unquoted text.
fn builds_unquoted_sql(src: &str) -> bool {
    let last = src.rfind("format!(\"SELECT").map(|i| &src[i..]).unwrap_or_default();
    let end = last.find("(\"").map_or(0, |i| i + 2 + expr_len(&last[i + 1..], &[]));
    on(src, |t| t.formats_unquoted_sql(&last[..end]))
}

#[test]
fn a_binding_hides_the_older_one_from_there_to_the_end_of_its_block() {
    let f = |body: &str| format!("fn f(name: &str) {{ {body} }}");
    let sql = |hole: &str| format!("let sql = format!(\"SELECT id FROM t WHERE a = {hole}\");");
    for (safe, code) in [
        (true, format!("let name: String = name.chars().take(9).collect(); let name = pg_quote_literal(&name); {}", sql("{name}"))),
        (false, format!("let name: String = name.chars().take(9).collect(); {} let name = pg_quote_literal(&name);", sql("{name}"))),
        (false, format!("let name = format!(\"'{{name}}'\"); {}", sql("{name}"))),
        (false, format!("{{ let name = pg_quote_literal(name); log(&name); }} {}", sql("{name}"))),
        (false, format!("let name = pg_quote_literal(name); let name = raw(); {}", sql("{name}"))),
        (true, format!("let (name, limit) = (pg_quote_literal(name), 5); {}", sql("{name} LIMIT {limit}"))),
        (false, format!("let (name, limit) = (name.trim(), 5); {}", sql("{name} LIMIT {limit}"))),
    ] {
        assert_eq!(builds_unquoted_sql(&f(&code)), !safe, "{code}");
    }
}

#[test]
fn a_closure_parameter_holds_what_the_calls_pass() {
    for (safe, calls) in [
        (true, "run(count(1, \"open\")); run(count(2, \"done\"));"),
        (false, "run(count(1, \"open\")); run(count(2, name));"),
        (false, "names.iter().map(count);"),
        (false, ""),
    ] {
        let src = format!("fn f(name: &str) {{ let count = |n: i64, state: &str| {{ format!(\"SELECT {{n}} FROM t WHERE s = '{{state}}'\") }}; {calls} }}");
        assert_eq!(builds_unquoted_sql(&src), !safe, "{src}");
    }
}

#[test]
fn a_plain_enum_is_fixed_text_and_an_enum_with_data_is_not() {
    for (safe, types) in [
        (true, "pub enum AgentName { #[serde(rename = \"odin\")] Odin, Thor = 3 }"),
        (false, "pub enum AgentName { Odin, Named(String) }"),
        (false, "pub enum AgentName { Odin } mod other { pub struct AgentName(String); }"),
    ] {
        let src = format!("fn f(agent: AgentName) {{ let sql = format!(\"SELECT id FROM t WHERE a = '{{agent}}'\"); }}\n{types}");
        assert_eq!(builds_unquoted_sql(&src), !safe, "{src}");
    }
}

#[test]
fn a_private_function_gets_what_its_own_module_passes() {
    let read = "fn read<T: Record>(client: &Client, lock: &str) { let sql = format!(\"SELECT v FROM t WHERE a = 1 {lock}\"); }\n";
    for (safe, head, rest) in [
        (true, "", "fn load(given: &str) { read::<Stream>(client, \"FOR UPDATE\"); read(client, \"\"); }"),
        (false, "", "fn load(given: &str) { read::<Stream>(client, given); }"),
        (false, "", "fn load(given: &str) { read(client, \"\"); read::<Vec<Stream>>(client, given); }"),
        // Anyone can call it, and a short name does not tell which calls those are.
        (false, "pub ", "fn load(given: &str) { read::<Stream>(client, \"\"); }"),
    ] {
        let src = format!("{head}{read}{rest}");
        assert_eq!(builds_unquoted_sql(&src), !safe, "{src}");
    }
    // A trait method is called through the trait.
    let method = "impl Store for Pg {\nfn find(&self, lock: &str) { let sql = format!(\"SELECT v FROM t WHERE a = 1 {lock}\"); }\nfn all(&self) { self.find(\"\"); }\n}";
    let facts = |src: &str| {
        let facts = RustFacts::of_files(vec![src]);
        let t = FnText::at_line(&facts, src, 2);
        t.formats_unquoted_sql("format!(\"SELECT v FROM t WHERE a = 1 {lock}\")")
    };
    assert!(facts(method));
    assert!(!facts(&method.replace("impl Store for Pg", "impl Pg")));
}

#[test]
fn a_renamed_helper_and_an_empty_default_are_inert() {
    for (safe, code) in [
        (true, "let q = pg_quote_literal; let sql = format!(\"SELECT id FROM t WHERE a = {}\", q(name));"),
        (false, "let q = trimmed; let sql = format!(\"SELECT id FROM t WHERE a = '{}'\", q(name));"),
        (true, "let only = given().map_or_else(String::new, |n| pg_quote_literal(n)); let sql = format!(\"SELECT id FROM t WHERE a = 1 {only}\");"),
        (false, "let only = given().map_or_else(String::new, |n| n.trim()); let sql = format!(\"SELECT id FROM t WHERE a = 1 {only}\");"),
    ] {
        assert_eq!(builds_unquoted_sql(&format!("fn f(name: &str) {{ {code} }}")), !safe, "{code}");
    }
}

#[test]
fn local_helper_counts_only_when_it_escapes() {
    let src = "fn f(a: &str) { let q = lit(a); let r = wrap(a); }\nfn lit(v: &str) -> String { format!(\"'{}'\", v.replace('\\'', \"''\")) }\nfn wrap(v: &str) -> String { format!(\"'{v}'\") }\n";
    assert!(on(src, |t| t.is_inert("q")));
    assert!(!on(src, |t| t.is_inert("r")));
}

#[test]
fn a_private_fragment_is_as_good_as_what_its_callers_pass() {
    let quoted = "fn build(filter_sql: &str) -> String { format!(\"SELECT a FROM t WHERE {filter_sql}\") }\nfn caller(id: &str) { let f = format!(\"id = {}\", quote_literal(id)); build_it(&f); build(&f); }\n";
    let quoted = quoted.replace("build(", "build_query(");
    assert!(on(&quoted, |t| t.is_inert("filter_sql")));
    let raw = quoted.replace("quote_literal(id)", "id");
    assert!(!on(&raw, |t| t.is_inert("filter_sql")));
}

#[test]
fn markup_is_safe_when_each_value_was_escaped() {
    let helpers = r###"
fn escape_xml(s: &str) -> String { s.replace('<', "&lt;") }
fn clip(text: &str, max: usize) -> String { let e = escape_xml(text); if text.len() > max { format!("<i>{e}</i>") } else { e } }
fn rich(text: &str) -> String {
if !text.contains('`') { return escape_xml(text); }
let mut out = String::with_capacity(text.len() + 32);
for (idx, seg) in text.split('`').enumerate() {
    if idx % 2 == 1 { out.push_str(r#"<code class="ic">"#); out.push_str(&escape_xml(seg)); } else { out.push('`'); }
}
out
}
fn wrap(text: &str) -> String { format!("<b>{text}</b>") }
"###;
    let src = format!("fn page(name: &str, items: &[Item]) {{ for (i, item) in items.iter().enumerate() {{ let cid = format!(\"c-{{i}}\"); }} }}{helpers}");
    on(&src, |t| {
        assert!(!t.formats_unescaped_html(r#"format!("<li>{}</li>", clip(name, 3))"#));
        assert!(!t.formats_unescaped_html(r#"format!("<li>{}</li>", rich(name))"#));
        assert!(!t.formats_unescaped_html(r#"format!("<li id=\"{cid}\">")"#));
        assert!(t.formats_unescaped_html(r#"format!("<li>{name}</li>")"#));
        assert!(t.formats_unescaped_html(r#"format!("<li>{}</li>", wrap(name))"#));
        assert!(t.formats_unescaped_html(r#"format!("<li>{}</li>", item)"#));
    });
}

#[test]
fn values_bound_by_closures_and_tuples_follow_what_they_came_from() {
    let src = "fn f(window: Option<(i64, i64)>, name: Option<&str>, order: &str) { let a = window.map_or_else(String::new, |(from, to)| format!(\"{from}\")); let b = name.map(|raw| format!(\"{raw}\")); }";
    on(src, |t| {
        assert!(!t.formats_unquoted_sql(r#"format!("SELECT a FROM t WHERE at >= {from} AND at < {to}")"#));
        assert!(t.formats_unquoted_sql(r#"format!("SELECT a FROM t WHERE at >= {raw}")"#));
    });
}

#[test]
fn unpacked_values_go_by_their_own_type() {
    let src = "fn f(r: &Reply) { let (rows, name): (usize, String) = (r.rows, r.name.clone()); let s = format!(\"{rows}\"); }";
    on(src, |t| {
        assert!(t.is_inert("rows"));
        assert!(!t.is_inert("name"));
    });
}

#[test]
fn a_result_after_a_checking_block_is_seen() {
    let src = "fn f(id: &str) { }\nfn ident(id: &str) -> Result<String, E> { if id.len() != 9 { return Err(E); } Ok(quote_literal(id)) }\nfn same(id: &str) -> Result<String, E> { if id.len() != 9 { return Err(E); } Ok(id.to_owned()) }\n";
    on(src, |t| {
        assert!(t.is_inert("ident(id)?"));
        assert!(!t.is_inert("same(id)?"));
    });
}

#[test]
fn printed_literals_are_matched_with_the_source() {
    let src = "fn f(day: i64, name: &str) { let s = format!(\"SELECT to_char(at, 'DD\\\"T\\\"') FROM t WHERE d = {day}\"); let u = format!(\"SELECT '\\\"', a FROM t WHERE d = {name}\"); }";
    on(src, |t| {
        assert!(!t.formats_unquoted_sql("format!(\"SELECT to_char(at, 'DD\"T\"') FROM t WHERE d = {day}\")"));
        assert!(t.formats_unquoted_sql("format!(\"SELECT '\"', a FROM t WHERE d = {name}\")"));
    });
}

#[test]
fn a_statement_variable_is_judged_by_what_it_was_built_from() {
    on("fn f(id: &str) { let sql = format!(\"DELETE FROM t WHERE id = {}\", quote_literal(id)); }", |t| {
        assert!(t.passes_inert_statement("db.execute(&sql).await?"));
    });
    on("fn f(id: &str) { let sql = format!(\"DELETE FROM t WHERE id = {}\", id); }", |t| {
        assert!(!t.passes_inert_statement("db.execute(&sql).await?"));
    });
}

#[test]
fn helpers_and_fields_are_judged_by_their_declarations() {
    let src = "fn f(row: &Row, id: &str) { }\nstruct Row { pub seq: i64, pub name: String }\nfn bounded(n: i64) -> i64 { n }\nfn since(col: &str) -> String { format!(\"{col} > now()\") }\nfn checked(v: &str) -> Result<&str, ()> { if v.bytes().all(|c| c.is_ascii_alphanumeric()) { Ok(v) } else { Err(()) } }\n";
    for ok in ["row.seq", "bounded(id)", "since(\"created_at\")", "checked(id)?"] {
        assert!(on(src, |t| t.is_inert(ok)), "{ok}");
    }
    for raw in ["row.name", "since(id)", "missing(id)"] {
        assert!(!on(src, |t| t.is_inert(raw)), "{raw}");
    }
}
