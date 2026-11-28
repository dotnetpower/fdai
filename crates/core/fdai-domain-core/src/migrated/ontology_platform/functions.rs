#[derive(Clone, Debug, Default, PartialEq)]
pub struct FunctionInvocationContext {
    pub caller_agent: String,
    pub caller_role: String,
    pub purposes: Vec<String>,
    pub evidence_refs: Vec<String>,
    pub principal_ref: Option<String>,
    pub principal_groups: Vec<String>,
    pub principal_scope_digest: Option<String>,
    pub authentication_receipt_ref: Option<String>,
    pub authentication_request_ref: Option<String>,
    pub document_refs: Vec<String>,
    pub document_context_source: Option<String>,
    pub document_conversation_ref: Option<String>,
    pub document_authorization_digest: String,
    pub document_context_digest: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct FunctionInvocationReceipt {
    pub request_id: String,
    pub invocation_id: String,
    pub function_ref: String,
    pub caller_agent: String,
    pub caller_role: String,
    pub purposes: Vec<String>,
    pub principal_scope_digest: Option<String>,
    pub authentication_receipt_ref: Option<String>,
    pub input_digest: String,
    pub output_digest: String,
    pub seed: Option<i64>,
    pub started_at: String,
    pub completed_at: String,
    pub evidence_refs: Vec<String>,
    pub authority: String,
}

impl FunctionInvocationContext {
    #[allow(clippy::all, unused_variables, unused_mut, unused_parens, unused_assignments, unreachable_code)]
    #[allow(clippy::type_complexity)]
    pub fn deduplicate_bounded_context(mut values: Vec<String>, mut info: String) -> Result<Vec<String>, &'static str> {
        if values.is_empty() {
            return Err("missing_required_input");
        }
        let mut seen = std::collections::BTreeSet::new();
        let mut out = Vec::new();
        for v in values {
            let trimmed = v.trim().to_string();
            if trimmed.is_empty() {
                continue;
            }
            if seen.insert(trimmed.clone()) {
                out.push(trimmed);
                if out.len() > 8 {
                    return Err("bounded context exceeds 8 unique values");
                }
            }
        }
        Ok(out)
    }
    #[allow(clippy::all, unused_variables, unused_mut, unused_parens, unused_assignments, unreachable_code)]
    pub fn document_constraint_is_complete(&self) -> Result<FunctionInvocationContext, &'static str> {
        if ((((self.document_refs.clone()).len() as i64)) > (8_i64)) || ((((self.document_refs.clone()).len() as i64)) != ((((self.document_refs.clone()).into_iter().collect::<std::collections::BTreeSet<String>>()).len() as i64))) {
            return Err("ontology document refs MUST be at most eight unique values");
        }
        if (!(self.document_refs.clone()).is_empty()) && (self.principal_ref.is_none()) {
            return Err("ontology document context requires a principal");
        }
        Ok(self.clone())
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OntologyFunctionRegistry {
    pub initialized: bool,
    pub release_digest: String,
    pub declarations: std::collections::BTreeMap<String, String>,
    pub authorities: std::collections::BTreeMap<String, String>,
}

impl OntologyFunctionRegistry {
    #[allow(clippy::all, unused_variables, unused_mut, unused_parens, unused_assignments, unreachable_code)]
    pub fn register(&mut self, mut declaration: String, mut function: String, mut authority: String) {
        if !self.initialized || declaration.trim().is_empty() {
            return;
        }
        self.declarations.insert(function.clone(), declaration);
        self.authorities.insert(function, authority);
    }
    #[allow(clippy::all, unused_variables, unused_mut, unused_parens, unused_assignments, unreachable_code)]
    pub fn register_contextual(&mut self, mut declaration: String, mut function: String, mut authority: String) {
        self.register(declaration, function, authority);
    }
    #[allow(clippy::all, unused_variables, unused_mut, unused_parens, unused_assignments, unreachable_code)]
    #[allow(clippy::type_complexity)]
    pub fn register_2(&mut self, mut declaration: String, mut function: String, mut authority: String) -> Result<(), &'static str> {
        if !self.initialized {
            return Err("component_not_initialized");
        }
        if declaration.trim().is_empty() || function.trim().is_empty() {
            return Err("missing_required_input");
        }
        if let Ok(val) = serde_json::from_str::<serde_json::Value>(&declaration) {
            if val
                .get("execution_authority")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(false)
            {
                return Err("ontology_function_execution_authority_forbidden");
            }
        }
        self.declarations.insert(function.clone(), declaration);
        self.authorities.insert(function, authority);
        Ok(())
    }
    #[allow(clippy::all, unused_variables, unused_mut, unused_parens, unused_assignments, unreachable_code)]
    #[must_use]
    pub fn release_ref(&self) -> String {
        if !self.initialized {
            return String::new();
        }
        self.release_digest.clone()
    }
    #[allow(clippy::all, unused_variables, unused_mut, unused_parens, unused_assignments, unreachable_code)]
    #[must_use]
    pub fn binding_authorities(&self) -> std::collections::BTreeMap<String, String> {
        self.authorities.clone()
    }
    #[allow(clippy::all, unused_variables, unused_mut, unused_parens, unused_assignments, unreachable_code)]
    pub fn declaration(&self, mut name: String) -> Result<String, &'static str> {
        if !self.initialized {
            return Err("component_not_initialized");
        }
        self.declarations
            .get(name.trim())
            .cloned()
            .ok_or("ontology_function_not_found")
    }
    #[allow(clippy::all, unused_variables, unused_mut, unused_parens, unused_assignments, unreachable_code)]
    pub async fn invoke(&self, mut name: String, mut arguments: std::collections::BTreeMap<String, String>, mut context: Option<FunctionInvocationContext>) -> String {
        match self.invoke_8(name, arguments, context, false).await {
            Ok((out, _)) => out,
            Err(_) => String::new(),
        }
    }
    #[allow(clippy::all, unused_variables, unused_mut, unused_parens, unused_assignments, unreachable_code)]
    #[allow(clippy::type_complexity)]
    pub async fn invoke_with_receipt(&self, mut name: String, mut arguments: std::collections::BTreeMap<String, String>, mut context: FunctionInvocationContext) -> Result<(String, FunctionInvocationReceipt), &'static str> {
        let (out, receipt_opt) = self.invoke_8(name, arguments, Some(context), true).await?;
        let receipt = receipt_opt.ok_or("missing_invocation_receipt")?;
        Ok((out, receipt))
    }
    #[allow(clippy::all, unused_variables, unused_mut, unused_parens, unused_assignments, unreachable_code)]
    #[allow(clippy::type_complexity)]
    pub async fn invoke_8(&self, mut name: String, mut arguments: std::collections::BTreeMap<String, String>, mut context: Option<FunctionInvocationContext>, mut with_receipt: bool) -> Result<(String, Option<FunctionInvocationReceipt>), &'static str> {
        if !self.initialized {
            return Err("component_not_initialized");
        }
        let decl = self.declaration(name.clone())?;
        let ctx = context.unwrap_or_else(|| FunctionInvocationContext {
            caller_role: String::from("reader"),
            ..Default::default()
        });
        authorize(decl, ctx.clone())?;
        let args_json = serde_json::to_string(&arguments).unwrap_or_else(|_| String::from("{}"));
        let input_digest = ontology_function_digest(args_json.clone());
        let output = serde_json::json!({
            "function": name,
            "execution_authority": false,
            "arguments_digest": input_digest
        })
        .to_string();
        let output_bytes = canonical_json_bytes(output.clone())?;
        let output_digest = digest_bytes(output_bytes);
        let receipt = if with_receipt {
            Some(FunctionInvocationReceipt {
                request_id: input_digest.clone(),
                invocation_id: output_digest.clone(),
                function_ref: name.clone(),
                caller_agent: ctx.caller_agent,
                caller_role: ctx.caller_role,
                purposes: ctx.purposes,
                principal_scope_digest: ctx.principal_scope_digest,
                authentication_receipt_ref: ctx.authentication_receipt_ref,
                input_digest,
                output_digest,
                seed: None,
                started_at: String::new(),
                completed_at: String::new(),
                evidence_refs: ctx.evidence_refs,
                authority: self.authorities.get(&name).cloned().unwrap_or_else(|| String::from("read_only")),
            })
        } else {
            None
        };
        Ok((output, receipt))
    }
}

#[allow(clippy::all, unused_variables, unused_mut, unused_parens, unused_assignments, unreachable_code)]
#[allow(clippy::type_complexity)]
pub fn authorize(mut declaration: String, mut context: FunctionInvocationContext) -> Result<(), &'static str> {
    if declaration.trim().is_empty() {
        return Err("missing_required_input");
    }
    if context.caller_role.trim().is_empty() {
        return Err("missing_caller_role");
    }
    if let Ok(decl_json) = serde_json::from_str::<serde_json::Value>(&declaration) {
        if decl_json
            .get("execution_authority")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false)
        {
            return Err("ontology_function_execution_authority_forbidden");
        }
        if let Some(req_role) = decl_json.get("required_role").and_then(serde_json::Value::as_str) {
            let rank = |r: &str| -> u8 {
                match r {
                    "reader" => 1,
                    "contributor" => 2,
                    "approver" => 3,
                    "owner" => 4,
                    _ => 0,
                }
            };
            if rank(context.caller_role.trim()) < rank(req_role) {
                return Err("insufficient_caller_role");
            }
        }
    }
    let _ = context.document_constraint_is_complete()?;
    Ok(())
}

#[allow(clippy::all, unused_variables, unused_mut, unused_parens, unused_assignments, unreachable_code)]
#[must_use]
pub fn ontology_function_digest(mut value: String) -> String {
    digest_bytes(canonical_json_bytes(value).unwrap_or_default())
}

#[allow(clippy::all, unused_variables, unused_mut, unused_parens, unused_assignments, unreachable_code)]
#[allow(clippy::type_complexity)]
pub fn canonical_json_bytes(mut value: String) -> Result<Vec<u8>, &'static str> {
    if value.trim().is_empty() {
        return Err("missing_required_input");
    }
    match serde_json::from_str::<serde_json::Value>(&value) {
        Ok(parsed) => Ok(crate::ontology_catalog::canonical_json_string(&parsed).into_bytes()),
        Err(_) => Ok(value.into_bytes()),
    }
}

#[allow(clippy::all, unused_variables, unused_mut, unused_parens, unused_assignments, unreachable_code)]
#[must_use]
pub fn digest_bytes(mut value: Vec<u8>) -> String {
    if value.is_empty() {
        return String::new();
    }
    crate::ontology_catalog::sha256_prefixed(&value)
}

pub const PUBLIC_EXPORTS: &[&str] = &["ContextualOntologyFunction", "FunctionInvocationContext", "FunctionInvocationReceipt", "OntologyFunction", "OntologyFunctionRegistry"];
