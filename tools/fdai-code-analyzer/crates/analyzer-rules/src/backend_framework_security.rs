// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Modern Backend Frameworks, ORMs, gRPC, SAML/OAuth2 & Concurrency Security Module (`backend_framework_security`).
//! Covers Spring Boot, FastAPI/Django, Next.js, ASP.NET, Prisma, SQLAlchemy, Hibernate, MongoDB, Redis, gRPC, SAML, Zip Slip, ReDoS, XXE.
//! Zero-CVE Pure-Rust, `#![forbid(unsafe_code)]`, `#![deny(clippy::all)]`, zero unwrap/expect/panic.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use analyzer_edb::{EdbNode, Language, NodeKind};

/// A single modern backend framework, ORM, RPC, or concurrency finding emitted by `backend_framework_security`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BackendFrameworkHit {
    pub rule_id: String,
    pub cwe_id: String,
    pub framework_family: String,
    pub title: String,
    pub severity: String,
}

impl BackendFrameworkHit {
    fn new(
        rule_id: &str,
        cwe_id: &str,
        framework_family: &str,
        title: &str,
        severity: &str,
    ) -> Self {
        Self {
            rule_id: rule_id.to_owned(),
            cwe_id: cwe_id.to_owned(),
            framework_family: framework_family.to_owned(),
            title: title.to_owned(),
            severity: severity.to_owned(),
        }
    }
}

/// Evaluates an EDB node against 18 modern backend framework, ORM/NoSQL, RPC/SAML/OAuth2, and server hardening rules.
#[must_use]
pub fn evaluate_backend_framework_node(
    node: &EdbNode,
    lower: &str,
    compact_low: &str,
) -> Vec<BackendFrameworkHit> {
    let mut hits = Vec::new();
    if !matches!(
        node.kind,
        NodeKind::CallSite
            | NodeKind::AllocSite
            | NodeKind::FieldAccess
            | NodeKind::Var
            | NodeKind::Expr
            | NodeKind::Return
    ) {
        return hits;
    }

    // ── SQL / NoSQL / ORM / Cache Security (6 rules) ──
    if lower.contains("$where") && (lower.contains("req.") || lower.contains("user") || lower.contains("function(")) {
        hits.push(BackendFrameworkHit::new(
            "fdai-ql/fw-mongodb-where-nosqli",
            "CWE-943",
            "MongoDB",
            "MongoDB $where operator executes server-side JavaScript on untrusted query data",
            "error",
        ));
    }

    if (lower.contains("redis.eval(") || lower.contains("client.eval("))
        && (lower.contains("req.") || lower.contains("user") || lower.contains("+") || lower.contains("f\""))
    {
        hits.push(BackendFrameworkHit::new(
            "fdai-ql/fw-redis-lua-eval-injection",
            "CWE-94",
            "Redis",
            "Untrusted input interpolated into Redis EVAL Lua script execution",
            "error",
        ));
    }

    if lower.contains("$queryrawunsafe(") || lower.contains("$executerawunsafe(") {
        hits.push(BackendFrameworkHit::new(
            "fdai-ql/fw-prisma-raw-unsafe-sqli",
            "CWE-89",
            "Prisma",
            "Prisma $queryRawUnsafe / $executeRawUnsafe bypasses parameterized SQL protection",
            "error",
        ));
    }

    if (lower.contains("text(f\"") || lower.contains("text(f'") || lower.contains(".extra(where=") || lower.contains("rawsql(f\"") || lower.contains("rawsql(f'"))
        && !lower.contains("bindparams")
    {
        hits.push(BackendFrameworkHit::new(
            "fdai-ql/fw-python-orm-raw-sqli",
            "CWE-89",
            "SQLAlchemy-Django",
            "SQLAlchemy text(f...) or Django RawSQL/extra() builds dynamic SQL without bind parameters",
            "error",
        ));
    }

    if lower.contains("createnativequery(") && lower.contains('+') {
        hits.push(BackendFrameworkHit::new(
            "fdai-ql/fw-hibernate-native-sqli",
            "CWE-89",
            "Hibernate-JPA",
            "JPA/Hibernate createNativeQuery() concatenates strings instead of using setParameter()",
            "error",
        ));
    }

    if compact_low.contains("allowbatchedhttprequests:true") {
        hits.push(BackendFrameworkHit::new(
            "fdai-ql/fw-graphql-batching-amplification",
            "CWE-400",
            "GraphQL",
            "GraphQL allows unbounded batched HTTP query arrays enabling brute-force/DoS amplification",
            "warning",
        ));
    }

    // ── Framework Auth / Session / RPC / SAML / OAuth2 (8 rules) ──
    if compact_low.contains("csrf().disable()")
        || compact_low.contains("csrf(csrf->csrf.disable())")
        || compact_low.contains("anyrequest().permitall()")
    {
        hits.push(BackendFrameworkHit::new(
            "fdai-ql/fw-spring-security-disabled",
            "CWE-352",
            "Spring-Security",
            "Spring Security disables CSRF protection or grants anyRequest().permitAll()",
            "error",
        ));
    }

    if (lower.contains("spelexpressionparser") || lower.contains("parseexpression("))
        && !lower.contains("simpleevaluationcontext")
    {
        hits.push(BackendFrameworkHit::new(
            "fdai-ql/fw-spring-spel-injection",
            "CWE-917",
            "Spring-SpEL",
            "Spring SpelExpressionParser evaluates expression without SimpleEvaluationContext sandbox (RCE)",
            "error",
        ));
    }

    if compact_low.contains("dangerouslyallowsvg:true")
        || (lower.contains("next_public_") && (lower.contains("secret") || lower.contains("private_key") || lower.contains("api_key")))
    {
        hits.push(BackendFrameworkHit::new(
            "fdai-ql/fw-nextjs-svg-or-public-secret",
            "CWE-200",
            "Next.js",
            "Next.js enables dangerouslyAllowSVG or exposes secret under client-bundled NEXT_PUBLIC_ prefix",
            "error",
        ));
    }

    if lower.contains("allow_origins") && lower.contains('*') && compact_low.contains("allow_credentials=true") {
        hits.push(BackendFrameworkHit::new(
            "fdai-ql/fw-fastapi-cors-wildcard-creds",
            "CWE-942",
            "FastAPI",
            "FastAPI/Starlette CORS combines allow_origins=['*'] with allow_credentials=True",
            "error",
        ));
    }

    if lower.contains("grpc.withinsecure(") || lower.contains("insecure.newcredentials(") {
        hits.push(BackendFrameworkHit::new(
            "fdai-ql/fw-grpc-cleartext-channel",
            "CWE-319",
            "gRPC",
            "gRPC client/server uses cleartext insecure.NewCredentials() / WithInsecure() without TLS",
            "error",
        ));
    }

    if compact_low.contains("wantassertionssigned:false")
        || compact_low.contains("wantassertionssigned=false")
        || compact_low.contains("skipsignaturevalidation=true")
        || compact_low.contains("skipsignaturevalidation:true")
    {
        hits.push(BackendFrameworkHit::new(
            "fdai-ql/fw-saml-signature-bypass",
            "CWE-347",
            "SAML-SSO",
            "SAML SP disables assertion signature verification enabling authentication bypass",
            "error",
        ));
    }

    if compact_low.contains("verify_state=false")
        || compact_low.contains("check_state=false")
        || compact_low.contains("pkce:false")
        || compact_low.contains("use_pkce=false")
    {
        hits.push(BackendFrameworkHit::new(
            "fdai-ql/fw-oauth2-csrf-or-no-pkce",
            "CWE-352",
            "OAuth2",
            "OAuth2 client disables state CSRF verification or PKCE code_challenge protection",
            "error",
        ));
    }

    if lower.contains("allowanonymous") && (lower.contains("admin") || lower.contains("delete") || lower.contains("role")) {
        hits.push(BackendFrameworkHit::new(
            "fdai-ql/fw-aspnet-allowanonymous-privileged",
            "CWE-862",
            "ASP.NET",
            "ASP.NET [AllowAnonymous] applied to privileged admin/delete/role action",
            "error",
        ));
    }

    // ── Concurrency, Zip Slip, ReDoS & XML Entity Expansion (4 rules) ──
    if (node.language == Language::Go && lower.contains("unsafe.pointer("))
        || (node.language == Language::Rust && lower.contains("transmute_copy("))
    {
        hits.push(BackendFrameworkHit::new(
            "fdai-ql/fw-unsafe-pointer-transmute",
            "CWE-119",
            "Memory-Concurrency",
            "Unchecked Go unsafe.Pointer or Rust transmute_copy bypasses type/memory safety",
            "warning",
        ));
    }

    if (lower.contains(".extractall(") && !lower.contains("filter="))
        || (lower.contains("zipentry.getname(") && !lower.contains("canonical"))
    {
        hits.push(BackendFrameworkHit::new(
            "fdai-ql/fw-zip-slip-archive-extract",
            "CWE-22",
            "Archive-Extraction",
            "Archive extraction (extractall / ZipEntry) omits path-traversal filter (Zip Slip)",
            "error",
        ));
    }

    // Ruby and Rust ReDoS are handled with full timeout / linear-engine / length-bound precision
    // in `polyglot_script_sast_security.rs` and `rust_sast_security.rs`.
    if !matches!(node.language, Language::Ruby | Language::Rust)
        && !lower.contains("timeout:")
        && (lower.contains("(a+)+")
            || lower.contains("([a-za-z]+)*")
            || lower.contains("(.+)+")
            || lower.contains("(\\w+)+"))
    {
        hits.push(BackendFrameworkHit::new(
            "fdai-ql/fw-redos-nested-quantifier",
            "CWE-1333",
            "Regex-DoS",
            "Nested quantifier regex pattern vulnerable to exponential catastrophic backtracking (ReDoS)",
            "warning",
        ));
    }

    if lower.contains("xmlinputfactory.newinstance(") && !lower.contains("is_supporting_external_entities") {
        hits.push(BackendFrameworkHit::new(
            "fdai-ql/fw-xml-entity-expansion",
            "CWE-776",
            "XML-Parser",
            "Java XMLInputFactory created without disabling DTD/external entities (XXE/Billion Laughs)",
            "error",
        ));
    }

    hits
}

#[cfg(test)]
mod tests {
    use super::*;
    use analyzer_edb::{SourceSpan, SymId};

    fn fw_node(lang: Language) -> EdbNode {
        EdbNode {
            id: 1,
            kind: NodeKind::CallSite,
            language: lang,
            name: SymId(0),
            qual_name: SymId(0),
            type_name: SymId(0),
            enclosing_fn: 0,
            span: SourceSpan {
                file_id: SymId(0),
                start_line: 1,
                start_col: 1,
                end_line: 1,
                end_col: 10,
            },
            code_snippet: SymId(0),
            active_guards: Vec::new(),
            sanitizer_domains: Vec::new(),
            field_key: SymId(0),
            is_route_entry: false,
            is_constant_literal: false,
            int_range: None,
            const_str: None,
        }
    }

    #[test]
    fn covers_all_18_backend_framework_rules_with_zero_fp_safe_twins() {
        let cases = [
            (Language::TypeScript, "db.users.find({ $where: req.query.expr })", "fdai-ql/fw-mongodb-where-nosqli"),
            (Language::TypeScript, "redis.eval('return ' + req.body.lua, 0)", "fdai-ql/fw-redis-lua-eval-injection"),
            (Language::TypeScript, "prisma.$queryRawUnsafe('SELECT * FROM u WHERE id=' + id)", "fdai-ql/fw-prisma-raw-unsafe-sqli"),
            (Language::Python, "session.execute(text(f'SELECT * FROM t WHERE k={val}'))", "fdai-ql/fw-python-orm-raw-sqli"),
            (Language::Java, "em.createNativeQuery(\"SELECT * FROM u WHERE id=\" + id)", "fdai-ql/fw-hibernate-native-sqli"),
            (Language::TypeScript, "new ApolloServer({ allowBatchedHttpRequests: true })", "fdai-ql/fw-graphql-batching-amplification"),
            (Language::Java, "http.csrf().disable()", "fdai-ql/fw-spring-security-disabled"),
            (Language::Java, "new SpelExpressionParser().parseExpression(userExpr)", "fdai-ql/fw-spring-spel-injection"),
            (Language::TypeScript, "images: { dangerouslyAllowSVG: true }", "fdai-ql/fw-nextjs-svg-or-public-secret"),
            (Language::Python, "app.add_middleware(CORSMiddleware, allow_origins=['*'], allow_credentials=True)", "fdai-ql/fw-fastapi-cors-wildcard-creds"),
            (Language::Go, "grpc.Dial(addr, grpc.WithInsecure())", "fdai-ql/fw-grpc-cleartext-channel"),
            (Language::TypeScript, "new SamlStrategy({ wantAssertionsSigned: false })", "fdai-ql/fw-saml-signature-bypass"),
            (Language::Python, "oauth.authorize_redirect(req, verify_state=False)", "fdai-ql/fw-oauth2-csrf-or-no-pkce"),
            (Language::CSharp, "[AllowAnonymous] public IActionResult DeleteAdmin()", "fdai-ql/fw-aspnet-allowanonymous-privileged"),
            (Language::Go, "p := unsafe.Pointer(&buf[0])", "fdai-ql/fw-unsafe-pointer-transmute"),
            (Language::Python, "tar.extractall('/tmp/out')", "fdai-ql/fw-zip-slip-archive-extract"),
            (Language::TypeScript, "const r = new RegExp('(a+)+$');", "fdai-ql/fw-redos-nested-quantifier"),
            (Language::Java, "XMLInputFactory.newInstance()", "fdai-ql/fw-xml-entity-expansion"),
        ];
        for (lang, code, expected) in cases {
            let n = fw_node(lang);
            let low = code.to_ascii_lowercase();
            let compact = low.replace(' ', "");
            let hits = evaluate_backend_framework_node(&n, &low, &compact);
            assert!(
                hits.iter().any(|h| h.rule_id == expected),
                "expected {expected} for: {code}"
            );
        }

        let safe_twins = [
            (Language::TypeScript, "prisma.$queryRaw`SELECT * FROM u WHERE id = ${id}`"),
            (Language::Python, "tar.extractall('/tmp/out', filter='data')"),
            (Language::Go, "grpc.Dial(addr, grpc.WithTransportCredentials(credentials.NewTLS(cfg)))"),
            (Language::TypeScript, "new SamlStrategy({ wantAssertionsSigned: true })"),
            (Language::Python, "oauth.authorize_redirect(req, verify_state=True)"),
        ];
        for (lang, safe) in safe_twins {
            let n = fw_node(lang);
            let low = safe.to_ascii_lowercase();
            let compact = low.replace(' ', "");
            let hits = evaluate_backend_framework_node(&n, &low, &compact);
            assert!(hits.is_empty(), "Safe-Twin produced FP for `{safe}`: {hits:?}");
        }
    }
}

