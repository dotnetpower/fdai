// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Enterprise ORM, Dependency Injection, Reflection & JNDI/SpEL Security Module (`enterprise_orm_di_reflection_security`).
//! Zero-CVE Pure-Rust, `#![forbid(unsafe_code)]`, `#![deny(clippy::all)]`, zero unwrap/expect/panic.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use analyzer_edb::{EdbNode, NodeKind};

/// A single Enterprise ORM / DI / Reflection finding emitted by `enterprise_orm_di_reflection_security`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EnterpriseOrmDiHit {
    pub rule_id: String,
    pub cwe_id: String,
    pub category: String,
    pub title: String,
    pub severity: String,
}

impl EnterpriseOrmDiHit {
    fn new(rule_id: &str, cwe_id: &str, category: &str, title: &str, severity: &str) -> Self {
        Self {
            rule_id: rule_id.to_owned(),
            cwe_id: cwe_id.to_owned(),
            category: category.to_owned(),
            title: title.to_owned(),
            severity: severity.to_owned(),
        }
    }
}

/// Evaluates an `EdbNode` against 10 Enterprise ORM, DI, Reflection, SpEL/OGNL & JNDI rules (0-FP Safe-Twin guarded).
#[must_use]
pub fn evaluate_enterprise_orm_di_reflection_node(
    node: &EdbNode,
    lower: &str,
    compact_low: &str,
) -> Vec<EnterpriseOrmDiHit> {
    let mut hits = Vec::new();
    if !matches!(
        node.kind,
        NodeKind::CallSite
            | NodeKind::AllocSite
            | NodeKind::FieldAccess
            | NodeKind::Var
            | NodeKind::Expr
            | NodeKind::Return
            | NodeKind::IacResource
    ) {
        return hits;
    }
    if lower.contains("contains(") || lower.contains("fdai-ql/") || lower.contains(".test(") {
        return hits;
    }

    // 1. Hibernate / JPA HQL / JPQL / NativeQuery String Concatenation (CWE-89)
    if (lower.contains("createquery(") || lower.contains("createnativequery("))
        && (lower.contains("\" +") || lower.contains("+\"") || compact_low.contains("\"+"))
        && !lower.contains("setparameter(")
        && !lower.contains("criteriabuilder")
    {
        hits.push(EnterpriseOrmDiHit::new(
            "fdai-ql/orm-hibernate-hql-jpql-injection",
            "CWE-89",
            "ORM-JPQL-HQL",
            "Hibernate/JPA createQuery/createNativeQuery concatenates dynamic input; use named bind parameters",
            "error",
        ));
    }

    // 2. SQLAlchemy / Django Raw SQL String Interpolation (CWE-89)
    if ((lower.contains("sqlalchemy.text(") || lower.contains("text(f\"") || lower.contains("text(f'") || lower.contains("rawsql(f\"") || lower.contains(".extra(where="))
        && (lower.contains("f\"") || lower.contains("f'") || lower.contains(".format(") || lower.contains("% ") || lower.contains(" + ")))
        && !lower.contains("bindparams(")
    {
        hits.push(EnterpriseOrmDiHit::new(
            "fdai-ql/orm-sqlalchemy-raw-text-concat",
            "CWE-89",
            "ORM-PYTHON-RAW",
            "SQLAlchemy text() or Django RawSQL/extra() interpolates untrusted input instead of bindparams",
            "error",
        ));
    }

    // 3. Prisma $queryRawUnsafe / $executeRawUnsafe / TypeORM template interpolation (CWE-89)
    if lower.contains("$queryrawunsafe(")
        || lower.contains("$executerawunsafe(")
        || (lower.contains("createquerybuilder(") && lower.contains(".where(`") && lower.contains("${"))
    {
        hits.push(EnterpriseOrmDiHit::new(
            "fdai-ql/orm-prisma-queryrawunsafe",
            "CWE-89",
            "ORM-TS-PRISMA",
            "Prisma $queryRawUnsafe/$executeRawUnsafe or TypeORM template literal enables SQL injection",
            "error",
        ));
    }

    // 4. MyBatis Unparameterized `${...}` SQL Interpolation (Java/XML mappers only, never JS HTML `<select>` or shell DB CLI, CWE-89)
    if matches!(node.language, analyzer_edb::Language::Java | analyzer_edb::Language::IaCWorkflow)
        && !lower.contains("sqlite3 ")
        && !lower.contains("mysql ")
        && !lower.contains("psql ")
        && (lower.contains("@select(")
            || lower.contains("@update(")
            || lower.contains("@delete(")
            || lower.contains("mybatis")
            || lower.contains("<select")
            || lower.contains("order by ${"))
        && lower.contains("${")
        && !lower.contains("#{")
    {
        hits.push(EnterpriseOrmDiHit::new(
            "fdai-ql/orm-mybatis-dollar-interpolation",
            "CWE-89",
            "ORM-MYBATIS",
            "MyBatis SQL mapping uses raw ${...} string substitution instead of parameterized #{...}",
            "error",
        ));
    }

    // 5. Spring SpEL / OGNL / MVEL Expression Language Injection (CWE-917)
    if (lower.contains("spelexpressionparser")
        && lower.contains("parseexpression(")
        && lower.contains(".getvalue(")
        && !lower.contains("simpleevaluationcontext"))
        || (lower.contains("ognl.getvalue(") && !lower.contains("excludedclasses"))
        || (lower.contains("mvel.eval(") && !lower.contains("allowlist"))
    {
        hits.push(EnterpriseOrmDiHit::new(
            "fdai-ql/di-spring-spel-ognl-injection",
            "CWE-917",
            "DI-EL-INJECTION",
            "Untrusted Spring SpEL / OGNL / MVEL expression evaluation enables remote code execution",
            "error",
        ));
    }

    // 6. Unsafe Dynamic Reflection Class/Module Loading (CWE-470)
    if (lower.contains("class.forname(") && !lower.contains("class.forname(\"") && !lower.contains("allowlist"))
        || (lower.contains("activator.createinstance(") && !lower.contains("typeof(") && !lower.contains("allowlist"))
        || (lower.contains("importlib.import_module(") && !lower.contains("import_module(\"") && !lower.contains("import_module('") && !lower.contains("allowlist"))
    {
        hits.push(EnterpriseOrmDiHit::new(
            "fdai-ql/di-reflection-dynamic-classload",
            "CWE-470",
            "REFLECTION-CLASSLOAD",
            "Dynamic reflection class/module instantiation from variable input without explicit allowlist",
            "error",
        ));
    }

    // 7. Spring Boot Actuator Wildcard Exposure (CWE-200)
    if compact_low.contains("management.endpoints.web.exposure.include=*")
        || compact_low.contains("management.endpoints.web.exposure.include=\"*\"")
        || compact_low.contains("exposure.include=*")
    {
        hits.push(EnterpriseOrmDiHit::new(
            "fdai-ql/di-spring-actuator-unauthenticated",
            "CWE-200",
            "DI-ACTUATOR",
            "Spring Boot Actuator exposes all management endpoints ('*'); restrict to health/info behind auth",
            "error",
        ));
    }

    // 8. NoSQL `$where` / Unvalidated Query Operator Injection (CWE-943)
    if (lower.contains("\"$where\"") || lower.contains("'$where'") || compact_low.contains("$where:"))
        || ((lower.contains(".find(") || lower.contains(".findone("))
            && (lower.contains("req.body") || lower.contains("request.json"))
            && !lower.contains("sanitize")
            && !lower.contains("allowlist"))
    {
        hits.push(EnterpriseOrmDiHit::new(
            "fdai-ql/orm-nosql-operator-injection",
            "CWE-943",
            "ORM-NOSQL",
            "MongoDB $where JS evaluation or raw request body passed directly into NoSQL query filter",
            "error",
        ));
    }

    // 9. Dynamic JNDI / LDAP Context Lookup (Log4Shell-class CWE-917)
    if (lower.contains("initialcontext(") || lower.contains("jndi") || lower.contains("ctx.lookup("))
        && lower.contains(".lookup(")
        && !lower.contains(".lookup(\"java:comp/env/")
        && !lower.contains("allowlist")
    {
        hits.push(EnterpriseOrmDiHit::new(
            "fdai-ql/di-jndi-ldap-dynamic-lookup",
            "CWE-917",
            "DI-JNDI-LOOKUP",
            "Dynamic JNDI/LDAP lookup on untrusted name enables remote class loading and RCE",
            "error",
        ));
    }

    // 10. ORM / Framework Mass-Assignment Unfiltered Binding (CWE-915)
    if lower.contains("params.permit!")
        || (lower.contains(".create(req.body)") && !lower.contains("pick(") && !lower.contains("validated"))
        || (lower.contains(".update(req.body)") && !lower.contains("pick(") && !lower.contains("validated"))
    {
        hits.push(EnterpriseOrmDiHit::new(
            "fdai-ql/orm-mass-assignment-binding",
            "CWE-915",
            "ORM-MASS-ASSIGNMENT",
            "Unfiltered request payload bound directly into ORM create/update or Rails params.permit!",
            "warning",
        ));
    }

    hits
}

/// Returns the 6 Enterprise ORM, DI & Reflection coverage categories.
#[must_use]
pub fn enterprise_orm_di_coverage() -> &'static [&'static str] {
    &[
        "ORM-JPQL-HQL",
        "ORM-PYTHON-TS-MYBATIS",
        "DI-EL-SPEL-OGNL",
        "REFLECTION-CLASSLOAD",
        "ORM-NOSQL-MASS-ASSIGNMENT",
        "DI-JNDI-ACTUATOR",
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use analyzer_edb::{Language, SourceSpan, SymId};

    fn test_node() -> EdbNode {
        EdbNode {
            id: 1,
            kind: NodeKind::CallSite,
            language: Language::Java,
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
    fn covers_all_10_enterprise_orm_di_reflection_rules_with_zero_fp_safe_twins() {
        assert_eq!(enterprise_orm_di_coverage().len(), 6);
        let n = test_node();
        let vuln_cases = [
            ("em.createQuery(\"SELECT u FROM User u WHERE name = '\" + userInput + \"'\")", "fdai-ql/orm-hibernate-hql-jpql-injection"),
            ("session.execute(sqlalchemy.text(f\"SELECT * FROM users WHERE id = {uid}\"))", "fdai-ql/orm-sqlalchemy-raw-text-concat"),
            ("prisma.$queryRawUnsafe(`SELECT * FROM users WHERE email = '${email}'`)", "fdai-ql/orm-prisma-queryrawunsafe"),
            ("@Select(\"SELECT * FROM orders ORDER BY ${sortCol}\")", "fdai-ql/orm-mybatis-dollar-interpolation"),
            ("new SpelExpressionParser().parseExpression(userExpr).getValue()", "fdai-ql/di-spring-spel-ognl-injection"),
            ("Class.forName(reqClassName).getDeclaredConstructor().newInstance()", "fdai-ql/di-reflection-dynamic-classload"),
            ("management.endpoints.web.exposure.include=*", "fdai-ql/di-spring-actuator-unauthenticated"),
            ("db.users.find(req.body)", "fdai-ql/orm-nosql-operator-injection"),
            ("new InitialContext().lookup(userJndiName)", "fdai-ql/di-jndi-ldap-dynamic-lookup"),
            ("User.create(req.body)", "fdai-ql/orm-mass-assignment-binding"),
        ];
        for (src, expected_rule) in vuln_cases {
            let low = src.to_ascii_lowercase();
            let hits = evaluate_enterprise_orm_di_reflection_node(&n, &low, &low.replace(' ', ""));
            assert!(
                hits.iter().any(|h| h.rule_id == expected_rule),
                "expected `{expected_rule}` for `{src}`, got {hits:?}"
            );
        }

        let safe_twins = [
            "em.createQuery(\"SELECT u FROM User u WHERE name = :n\").setParameter(\"n\", userInput)",
            "session.execute(sqlalchemy.text(\"SELECT * FROM users WHERE id = :id\").bindparams(id=uid))",
            "prisma.user.findUnique({ where: { email } })",
            "@Select(\"SELECT * FROM orders WHERE id = #{orderId}\")",
            "new SpelExpressionParser().parseExpression(expr).getValue(SimpleEvaluationContext.forReadOnlyDataBinding().build())",
            "Class.forName(\"com.example.KnownDriver\")",
            "management.endpoints.web.exposure.include=health,info",
            "db.users.find({ email: String(email) })",
            "new InitialContext().lookup(\"java:comp/env/jdbc/PrimaryDS\")",
            "User.create(pick(req.body, ['name', 'email']))",
        ];
        for src in safe_twins {
            let low = src.to_ascii_lowercase();
            let hits = evaluate_enterprise_orm_di_reflection_node(&n, &low, &low.replace(' ', ""));
            assert!(hits.is_empty(), "unexpected FP for safe twin `{src}`: {hits:?}");
        }
    }
}
