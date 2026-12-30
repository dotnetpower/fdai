// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Data Engineering & MLOps Pipeline Security Module (`data_mlops_pipeline_security`).
//! Covers Airflow, Spark, MLflow, Jupyter, Databricks, Snowflake, Ray, Dask, Gradio, dbt & Feature Stores.
//! Zero-CVE Pure-Rust, `#![forbid(unsafe_code)]`, `#![deny(clippy::all)]`, zero unwrap/expect/panic.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use analyzer_edb::{EdbNode, NodeKind};

/// A single Data Engineering / MLOps pipeline security finding emitted by `data_mlops_pipeline_security`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DataMlopsPipelineHit {
    pub rule_id: String,
    pub cwe_id: String,
    pub pipeline_stage: String,
    pub title: String,
    pub severity: String,
    pub requires_redaction: bool,
}

impl DataMlopsPipelineHit {
    fn new(
        rule_id: &str,
        cwe_id: &str,
        pipeline_stage: &str,
        title: &str,
        severity: &str,
        requires_redaction: bool,
    ) -> Self {
        Self {
            rule_id: rule_id.to_owned(),
            cwe_id: cwe_id.to_owned(),
            pipeline_stage: pipeline_stage.to_owned(),
            title: title.to_owned(),
            severity: severity.to_owned(),
            requires_redaction,
        }
    }
}

/// Evaluates an EDB node against 10 Data Engineering & MLOps pipeline security rules.
#[must_use]
pub fn evaluate_data_mlops_node(
    node: &EdbNode,
    raw_snip: &str,
    lower: &str,
    compact_low: &str,
) -> Vec<DataMlopsPipelineHit> {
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

    // 1. Airflow BashOperator Template Injection RCE (CWE-78)
    if (lower.contains("bashoperator(") || lower.contains("bash_command"))
        && (lower.contains("dag_run.conf") || lower.contains("{{ params."))
        && !lower.contains("shlex.quote")
    {
        hits.push(DataMlopsPipelineHit::new(
            "fdai-ql/mlops-airflow-bash-templating-rce",
            "CWE-78",
            "Airflow-DAG",
            "Airflow BashOperator interpolates untrusted dag_run.conf/params directly into shell command",
            "error",
            false,
        ));
    }

    // 2. PySpark / Scala Spark Dynamic SQL Injection (CWE-89)
    if (lower.contains("spark.sql(f\"")
        || lower.contains("spark.sql(f'")
        || (lower.contains("spark.sql(") && lower.contains('+')))
        && !lower.contains("args=")
    {
        hits.push(DataMlopsPipelineHit::new(
            "fdai-ql/mlops-spark-sql-injection",
            "CWE-89",
            "Apache-Spark",
            "Spark spark.sql() interpolates dynamic strings without parameterized args binding",
            "error",
            false,
        ));
    }

    // 3. MLflow / Model Registry Untrusted Local/HTTP Artifact URI (CWE-22)
    if (lower.contains("download_artifacts(") || lower.contains("mlflow.register_model("))
        && (lower.contains("file://") || (lower.contains("http://") && !lower.contains("127.0.0.1")))
        && !lower.contains("allowlist")
    {
        hits.push(DataMlopsPipelineHit::new(
            "fdai-ql/mlops-mlflow-artifact-traversal",
            "CWE-22",
            "MLflow-Registry",
            "MLflow artifact/model loader uses unvalidated file:// or cleartext http:// URI",
            "error",
            false,
        ));
    }

    // 4. Jupyter Notebook/Lab Disabled Token Auth or XSRF (CWE-306)
    if compact_low.contains("notebookapp.token=''")
        || compact_low.contains("notebookapp.token=\"\"")
        || compact_low.contains("serverapp.token=''")
        || compact_low.contains("serverapp.token=\"\"")
        || compact_low.contains("disable_check_xsrf=true")
    {
        hits.push(DataMlopsPipelineHit::new(
            "fdai-ql/mlops-jupyter-no-token-auth",
            "CWE-306",
            "Jupyter-Notebook",
            "Jupyter server disables authentication token or XSRF protection enabling unauthenticated RCE",
            "error",
            false,
        ));
    }

    // 5. Databricks Personal Access Token Literal (Strictly Redacted!, CWE-798)
    let has_dapi_token = raw_snip.contains("dapi")
        && raw_snip.len() >= 36
        && !lower.contains("example")
        && !lower.contains("redacted")
        && !lower.contains("contains(")
        && raw_snip
            .split("dapi")
            .nth(1)
            .is_some_and(|rest| rest.len() >= 24 && rest.as_bytes().iter().take(24).all(u8::is_ascii_hexdigit));
    if has_dapi_token {
        hits.push(DataMlopsPipelineHit::new(
            "fdai-ql/mlops-databricks-token-literal",
            "CWE-798",
            "Databricks",
            "Hardcoded Databricks Personal Access Token (dapi...) detected in source (redacted)",
            "error",
            true,
        ));
    }

    // 6. Snowflake Dynamic SQL or Unencrypted External Stage (CWE-89)
    if (lower.contains("session.sql(f\"") || lower.contains("session.sql(f'"))
        && !lower.contains("params=")
    {
        hits.push(DataMlopsPipelineHit::new(
            "fdai-ql/mlops-snowflake-dynamic-sql",
            "CWE-89",
            "Snowflake",
            "Snowflake Snowpark session.sql() formats dynamic SQL without params binding",
            "error",
            false,
        ));
    }

    // 7. Ray / Dask Unauthenticated Remote Distributed Cluster (CWE-306)
    if (lower.contains("ray.init(")
        && lower.contains("ray://")
        && !lower.contains("127.0.0.1")
        && !lower.contains("localhost")
        && !lower.contains("tls"))
        || (lower.contains("dask") && lower.contains("tcp://") && !lower.contains("security("))
    {
        hits.push(DataMlopsPipelineHit::new(
            "fdai-ql/mlops-ray-dask-unauth-cluster",
            "CWE-306",
            "Ray-Dask-Cluster",
            "Remote Ray/Dask distributed compute cluster connected without TLS/Security authentication",
            "error",
            false,
        ));
    }

    // 8. Gradio / TensorBoard / Model Serving Public Share Without Auth (CWE-200)
    if (lower.contains(".launch(") && compact_low.contains("share=true") && !lower.contains("auth="))
        || (lower.contains("tensorboard") && lower.contains("--bind_all") && !lower.contains("auth"))
    {
        hits.push(DataMlopsPipelineHit::new(
            "fdai-ql/mlops-public-model-ui-no-auth",
            "CWE-200",
            "Model-Serving-UI",
            "Gradio/TensorBoard exposes public tunnel (share=True / --bind_all) without authentication",
            "warning",
            false,
        ));
    }

    // 9. dbt / Jinja Macro Unescaped SQL Execution (CWE-89)
    if lower.contains("run_query(") && (lower.contains("var(") || lower.contains("| safe")) {
        hits.push(DataMlopsPipelineHit::new(
            "fdai-ql/mlops-dbt-macro-unsafe-sql",
            "CWE-89",
            "dbt-Warehouse",
            "dbt macro passes unescaped var() or | safe filter into run_query() SQL execution",
            "warning",
            false,
        ));
    }

    // 10. Feature Store Raw PII Ingestion Without Privacy Transform (CWE-359)
    if (lower.contains("featureview(") || lower.contains("feature_store.push(") || lower.contains("ingest_features("))
        && (lower.contains("raw_ssn") || lower.contains("raw_email") || lower.contains("raw_phone"))
        && !lower.contains("hash_pii")
        && !lower.contains("differential_privacy")
    {
        hits.push(DataMlopsPipelineHit::new(
            "fdai-ql/mlops-feature-store-pii-leak",
            "CWE-359",
            "Feature-Store",
            "ML Feature Store ingests raw PII columns without hashing or differential privacy transform",
            "warning",
            false,
        ));
    }

    hits
}

/// Returns the 6 MLOps & Data Engineering pipeline security domains covered by FDAI.
#[must_use]
pub fn mlops_pipeline_coverage() -> &'static [&'static str] {
    &[
        "ORCHESTRATION-AIRFLOW",
        "COMPUTE-SPARK-RAY-DASK",
        "REGISTRY-MLFLOW",
        "NOTEBOOK-JUPYTER-DATABRICKS",
        "WAREHOUSE-SNOWFLAKE-DBT",
        "FEATURE-STORE-PRIVACY",
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use analyzer_edb::{Language, SourceSpan, SymId};

    fn ml_node() -> EdbNode {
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
    fn covers_all_10_data_mlops_rules_with_redaction_and_zero_fp_safe_twins() {
        assert_eq!(mlops_pipeline_coverage().len(), 6);
        let fake_dapi = concat!("token = '", "dapi", "0123456789abcdef0123456789abcdef'");
        let cases = [
            ("BashOperator(task_id='t', bash_command='echo {{ dag_run.conf.cmd }}')", "fdai-ql/mlops-airflow-bash-templating-rce", false),
            ("spark.sql(f'SELECT * FROM events WHERE id={uid}')", "fdai-ql/mlops-spark-sql-injection", false),
            ("mlflow.artifacts.download_artifacts('file:///etc/passwd')", "fdai-ql/mlops-mlflow-artifact-traversal", false),
            ("jupyter_cfg(NotebookApp.token='')", "fdai-ql/mlops-jupyter-no-token-auth", false),
            (fake_dapi, "fdai-ql/mlops-databricks-token-literal", true),
            ("session.sql(f'SELECT * FROM orders WHERE k={k}')", "fdai-ql/mlops-snowflake-dynamic-sql", false),
            ("ray.init(address='ray://cluster.prod.internal:10001')", "fdai-ql/mlops-ray-dask-unauth-cluster", false),
            ("demo.launch(share=True)", "fdai-ql/mlops-public-model-ui-no-auth", false),
            ("run_query('SELECT ' ~ var('tbl') | safe)", "fdai-ql/mlops-dbt-macro-unsafe-sql", false),
            ("feature_store.push('users', raw_ssn=df['ssn'])", "fdai-ql/mlops-feature-store-pii-leak", false),
        ];
        for (code, expected, expect_redact) in cases {
            let n = ml_node();
            let low = code.to_ascii_lowercase();
            let compact = low.replace(' ', "");
            let hits = evaluate_data_mlops_node(&n, code, &low, &compact);
            let m = hits.iter().find(|h| h.rule_id == expected);
            assert!(m.is_some(), "expected {expected} for: {code}");
            assert_eq!(m.map(|h| h.requires_redaction), Some(expect_redact));
        }

        let safe_twins = [
            "spark.sql('SELECT * FROM events WHERE id = :uid', args={'uid': uid})",
            "demo.launch(share=False)",
            "demo.launch(share=True, auth=('admin', pw))",
            "session.sql('SELECT * FROM orders WHERE k = ?', params=[k])",
            "feature_store.push('users', hash_pii(raw_ssn))",
        ];
        for safe in safe_twins {
            let n = ml_node();
            let low = safe.to_ascii_lowercase();
            let compact = low.replace(' ', "");
            let hits = evaluate_data_mlops_node(&n, safe, &low, &compact);
            assert!(hits.is_empty(), "Safe-Twin produced FP for `{safe}`: {hits:?}");
        }
    }
}

