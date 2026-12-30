// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Enterprise Deserialization, Server-Side Template Injection (SSTI) & XXE Security Module (`deserialization_template_ssti_security`).
//! Zero-CVE Pure-Rust, `#![forbid(unsafe_code)]`, `#![deny(clippy::all)]`, zero unwrap/expect/panic.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use analyzer_edb::{EdbNode, NodeKind};

/// A single Deserialization / SSTI / XXE finding emitted by `deserialization_template_ssti_security`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DeserSstiXxeHit {
    pub rule_id: String,
    pub cwe_id: String,
    pub category: String,
    pub title: String,
    pub severity: String,
}

impl DeserSstiXxeHit {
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

/// Evaluates an `EdbNode` against 10 Deserialization, SSTI & XXE security rules (0-FP Safe-Twin guarded).
#[must_use]
pub fn evaluate_deser_ssti_xxe_node(
    node: &EdbNode,
    lower: &str,
    compact_low: &str,
) -> Vec<DeserSstiXxeHit> {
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
    if lower.contains("contains(") || lower.contains("fdai-ql/") || lower.contains(".test(") {
        return hits;
    }

    // 1. Jinja2 SSTI / autoescape=False (CWE-1336)
    if (lower.contains("jinja2.environment(") && compact_low.contains("autoescape=false"))
        || (lower.contains("jinja2.template(") && !lower.contains("sandboxedenvironment") && !lower.contains("jinja2.template(\"") && !lower.contains("jinja2.template('"))
        || (lower.contains("template(") && lower.contains(".render(") && !lower.contains("render_template(") && !lower.contains("sandboxedenvironment") && !lower.contains("template(\"") && !lower.contains("template('"))
    {
        hits.push(DeserSstiXxeHit::new(
            "fdai-ql/ssti-jinja2-autoescape-off",
            "CWE-1336",
            "SSTI-PYTHON",
            "Jinja2 Environment disables autoescape or compiles untrusted template string (SSTI/XSS)",
            "error",
        ));
    }

    // 2. Java FreeMarker / Velocity / Thymeleaf SSTI (CWE-1336)
    if (lower.contains("velocity.evaluate(") && !lower.contains("secureuberspector"))
        || (lower.contains("new template(") && lower.contains("stringreader(") && !lower.contains("templateclassresolver.allows_nothing"))
        || (lower.contains("thymeleaf") && lower.contains("__${"))
    {
        hits.push(DeserSstiXxeHit::new(
            "fdai-ql/ssti-freemarker-velocity-thymeleaf",
            "CWE-1336",
            "SSTI-JVM",
            "FreeMarker/Velocity/Thymeleaf evaluates untrusted template expression enabling SSTI RCE",
            "error",
        ));
    }

    // 3. Node.js EJS / Pug / Handlebars untrusted template compilation (CWE-1336)
    if (lower.contains("ejs.render(") && !lower.contains("ejs.render(\"") && !lower.contains("ejs.render('"))
        || (lower.contains("pug.compile(") && !lower.contains("pug.compile(\"") && !lower.contains("pug.compile('"))
        || (lower.contains("handlebars.compile(") && !lower.contains("handlebars.compile(\"") && !lower.contains("handlebars.compile('"))
    {
        hits.push(DeserSstiXxeHit::new(
            "fdai-ql/ssti-pug-ejs-handlebars-compile",
            "CWE-1336",
            "SSTI-NODE",
            "Node.js template engine (EJS/Pug/Handlebars) compiles untrusted template source (SSTI RCE)",
            "error",
        ));
    }

    // 4. Java Jackson Polymorphic Default Typing RCE (CVE-2017-7525 class, CWE-502)
    if lower.contains("enabledefaulttyping(")
        || (lower.contains("activatedefaulttyping(") && lower.contains("laissezfairesubtypevalidator"))
    {
        hits.push(DeserSstiXxeHit::new(
            "fdai-ql/deser-java-jackson-default-typing",
            "CWE-502",
            "DESER-JVM",
            "Jackson enableDefaultTyping() / LaissezFaireSubTypeValidator enables polymorphic gadget RCE",
            "error",
        ));
    }

    // 5. Java SnakeYAML & Python PyYAML Unsafe Loader Deserialization (CVE-2020-14343 / CVE-2022-1471, CWE-502)
    if ((compact_low.contains("newyaml().load(") || (lower.contains("new yaml()") && lower.contains(".load(")))
        && !lower.contains("safeconstructor"))
        || (lower.contains("yaml.load(")
            && (lower.contains("fullloader") || lower.contains("unsafeloader"))
            && !lower.contains("safeloader"))
    {
        hits.push(DeserSstiXxeHit::new(
            "fdai-ql/deser-snakeyaml-unsafe-constructor",
            "CWE-502",
            "DESER-YAML",
            "Unsafe YAML loader (PyYAML FullLoader/UnsafeLoader or SnakeYAML without SafeConstructor) allows arbitrary object instantiation",
            "error",
        ));
    }

    // 6. PHP Unsafe unserialize() / Phar Deserialization (CWE-502)
    //    For `Language::Php`, taint- and HMAC-aware deserialization analysis runs in `polyglot_script_sast_security.rs`;
    //    keep this structural fallback for non-PHP / polyglot snippets while inspecting only the post-paren argument slice.
    if node.language != analyzer_edb::Language::Php {
        if let Some((_, after_unser)) = lower.split_once("unserialize(") {
            if after_unser.contains('$')
                && !compact_low.contains("allowed_classes'=>false")
                && !compact_low.contains("allowed_classes\"=>false")
                && !compact_low.contains("allowed_classes'=>[")
                && !compact_low.contains("allowed_classes\"=>[")
            {
                hits.push(DeserSstiXxeHit::new(
                    "fdai-ql/deser-php-unserialize-phar",
                    "CWE-502",
                    "DESER-PHP",
                    "PHP unserialize() without allowed_classes => false enables object injection / Phar RCE",
                    "error",
                ));
            }
        }
    }

    // 7. Ruby Marshal.load / Non-Python YAML.load RCE (Python `yaml.load` is tracked via IFDS taint to preserve 0-FP on constant YAML, CWE-502)
    if (lower.contains("marshal.load(")
        || (node.language != analyzer_edb::Language::Python && lower.contains("yaml.load(")))
        && !lower.contains("safe_load")
        && !lower.contains("safeloader")
    {
        hits.push(DeserSstiXxeHit::new(
            "fdai-ql/deser-ruby-marshal-yaml-load",
            "CWE-502",
            "DESER-RUBY-YAML",
            "Unsafe Marshal.load() or YAML.load() without SafeLoader enables arbitrary code execution",
            "error",
        ));
    }

    // 8. .NET BinaryFormatter / LosFormatter / NetDataContractSerializer RCE (CWE-502)
    if lower.contains("binaryformatter")
        || lower.contains("losformatter")
        || lower.contains("netdatacontractserializer")
        || lower.contains("soapformatter")
    {
        hits.push(DeserSstiXxeHit::new(
            "fdai-ql/deser-dotnet-binaryformatter-losformatter",
            "CWE-502",
            "DESER-DOTNET",
            "Deprecated .NET BinaryFormatter/LosFormatter/SoapFormatter enables deserialization RCE",
            "error",
        ));
    }

    // 9. Explicit XXE Entity Expansion Enabled (CWE-611; skip when LIBXML_NONET disables network access)
    if (lower.contains("libxml_noent") && !lower.contains("libxml_nonet"))
        || compact_low.contains("resolve_entities=true")
        || (lower.contains("disallow-doctype-decl") && lower.contains("false"))
        || compact_low.contains("xmlresolver=newxmlurlresolver(")
    {
        hits.push(DeserSstiXxeHit::new(
            "fdai-ql/xxe-libxml-dtd-external-entities",
            "CWE-611",
            "XXE-PARSER",
            "XML parser explicitly enables DTD / external entity resolution (XXE file disclosure/SSRF)",
            "error",
        ));
    }

    // 10. Python dill / cloudpickle / jsonpickle / yaml.unsafe_load RCE (standard `pickle.loads` is tracked via IFDS taint for 0-FP on safe constants, CWE-502)
    if lower.contains("dill.loads(")
        || lower.contains("dill.load(")
        || lower.contains("cloudpickle.loads(")
        || lower.contains("jsonpickle.decode(")
        || lower.contains("yaml.unsafe_load(")
    {
        hits.push(DeserSstiXxeHit::new(
            "fdai-ql/deser-pickle-dill-cloudpickle-rce",
            "CWE-502",
            "DESER-PYTHON",
            "Python pickle/dill/cloudpickle/jsonpickle/yaml.unsafe_load enables arbitrary code execution",
            "error",
        ));
    }

    hits
}

/// Returns the 6 Deserialization, SSTI & XXE coverage categories.
#[must_use]
pub fn deser_ssti_xxe_coverage() -> &'static [&'static str] {
    &[
        "SSTI-PYTHON",
        "SSTI-JVM",
        "SSTI-NODE",
        "DESER-JVM-SNAKEYAML-JACKSON",
        "DESER-DOTNET-PHP-RUBY-PYTHON",
        "XXE-PARSER",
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
            language: Language::Python,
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
    fn covers_all_10_deser_ssti_xxe_rules_with_zero_fp_safe_twins() {
        assert_eq!(deser_ssti_xxe_coverage().len(), 6);
        let n = test_node();
        let vuln_cases = [
            ("env = jinja2.Environment(autoescape=False)", "fdai-ql/ssti-jinja2-autoescape-off"),
            ("Velocity.evaluate(ctx, writer, \"t\", userTemplate)", "fdai-ql/ssti-freemarker-velocity-thymeleaf"),
            ("ejs.render(req.query.tpl, data)", "fdai-ql/ssti-pug-ejs-handlebars-compile"),
            ("mapper.enableDefaultTyping(ObjectMapper.DefaultTyping.NON_FINAL)", "fdai-ql/deser-java-jackson-default-typing"),
            ("new Yaml().load(userYaml)", "fdai-ql/deser-snakeyaml-unsafe-constructor"),
            ("unserialize($_POST['payload'])", "fdai-ql/deser-php-unserialize-phar"),
            ("Marshal.load(raw_bytes)", "fdai-ql/deser-ruby-marshal-yaml-load"),
            ("new BinaryFormatter().Deserialize(stream)", "fdai-ql/deser-dotnet-binaryformatter-losformatter"),
            ("lxml.etree.XMLParser(resolve_entities=True)", "fdai-ql/xxe-libxml-dtd-external-entities"),
            ("yaml.unsafe_load(payload)", "fdai-ql/deser-pickle-dill-cloudpickle-rce"),
        ];
        for (src, expected_rule) in vuln_cases {
            let low = src.to_ascii_lowercase();
            let hits = evaluate_deser_ssti_xxe_node(&n, &low, &low.replace(' ', ""));
            assert!(
                hits.iter().any(|h| h.rule_id == expected_rule),
                "expected `{expected_rule}` for `{src}`, got {hits:?}"
            );
        }

        let safe_twins = [
            "env = jinja2.Environment(autoescape=True)",
            "cfg.setNewBuiltinClassResolver(TemplateClassResolver.ALLOWS_NOTHING_RESOLVER)",
            "ejs.render('<h1><%= title %></h1>', { title: safe })",
            "mapper.activateDefaultTyping(BasicPolymorphicTypeValidator.builder().build())",
            "new Yaml(new SafeConstructor(new LoaderOptions())).load(userYaml)",
            "unserialize($data, ['allowed_classes' => false])",
            "yaml.safe_load(raw_yaml)",
            "JsonSerializer.Deserialize<Order>(jsonPayload)",
            "lxml.etree.XMLParser(resolve_entities=False, no_network=True)",
            "json.loads(payload)",
        ];
        for src in safe_twins {
            let low = src.to_ascii_lowercase();
            let hits = evaluate_deser_ssti_xxe_node(&n, &low, &low.replace(' ', ""));
            assert!(hits.is_empty(), "unexpected FP for safe twin `{src}`: {hits:?}");
        }
    }
}
