// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Checks the parameters of an action against the arguments that its declaration allows.
//!
//! The declarations use a small part of JSON Schema, and this module knows exactly that part.
//! [`change::plan`](crate::change::plan) still checks what a schema cannot say.

use serde_json::Value;

/// Keywords that describe an argument and check nothing here. `plan` checks the form of a text.
const NOTES: [&str; 4] = ["description", "default", "pattern", "x-fdai-audit-safe"];
const CHECKED: [&str; 12] = [
    "type", "enum", "required", "properties", "additionalProperties", "items", "minItems", "maxItems",
    "minLength", "maxLength", "minimum", "maximum",
];

/// The first argument that the declaration does not allow, as a stable code such as
/// `argument_unknown:port`. Without a schema the action takes no parameters that could be checked.
#[must_use]
pub fn problem(schema: &Value, parameters: &Value) -> Option<String> {
    if !schema.is_object() {
        return None;
    }
    let none = Value::Object(serde_json::Map::new());
    let given = if parameters.is_null() { &none } else { parameters };
    check(schema, given, "parameters").err()
}

/// A keyword of the schema that nothing checks, so a declaration cannot promise it by mistake.
#[must_use]
pub fn unknown_keyword(schema: &Value) -> Option<&str> {
    let fields = schema.as_object()?;
    let unknown = fields.keys().find(|key| !CHECKED.contains(&key.as_str()) && !NOTES.contains(&key.as_str()));
    let inner = fields.get("properties").and_then(Value::as_object).into_iter().flat_map(|all| all.values());
    unknown.map(String::as_str).or_else(|| inner.chain(fields.get("items")).find_map(unknown_keyword))
}

fn check(schema: &Value, value: &Value, name: &str) -> Result<(), String> {
    let invalid = || format!("argument_invalid:{name}");
    let fits = |kind: &str| match kind {
        "object" => value.is_object(),
        "array" => value.is_array(),
        "string" => value.is_string(),
        "integer" => value.is_i64() || value.is_u64(),
        "number" => value.is_number(),
        "boolean" => value.is_boolean(),
        _ => false,
    };
    if schema["type"].as_str().is_some_and(|kind| !fits(kind))
        || schema["enum"].as_array().is_some_and(|all| !all.contains(value))
    {
        return Err(invalid());
    }
    let within = |size: usize, least: &str, most: &str| {
        let limit = |key: &str| schema[key].as_u64().and_then(|limit| usize::try_from(limit).ok());
        limit(least).is_none_or(|least| size >= least) && limit(most).is_none_or(|most| size <= most)
    };
    let sized = match value {
        Value::String(text) => within(text.chars().count(), "minLength", "maxLength"),
        Value::Array(items) => within(items.len(), "minItems", "maxItems"),
        Value::Number(number) => number.as_f64().is_some_and(|number| {
            schema["minimum"].as_f64().is_none_or(|least| number >= least)
                && schema["maximum"].as_f64().is_none_or(|most| number <= most)
        }),
        _ => true,
    };
    if !sized {
        return Err(invalid());
    }
    for item in value.as_array().into_iter().flatten().filter(|_| schema["items"].is_object()) {
        check(&schema["items"], item, name)?;
    }
    let Some(fields) = value.as_object() else { return Ok(()) };
    let known = &schema["properties"];
    for required in schema["required"].as_array().into_iter().flatten().filter_map(Value::as_str) {
        if fields.get(required).is_none_or(Value::is_null) {
            return Err(format!("argument_missing:{required}"));
        }
    }
    for (field, value) in fields.iter().filter(|(_, value)| !value.is_null()) {
        match known.get(field) {
            Some(schema) => check(schema, value, field)?,
            None if schema["additionalProperties"] == false => return Err(format!("argument_unknown:{field}")),
            None => {}
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn an_argument_that_the_declaration_does_not_allow_is_named() {
        let schema = json!({"type": "object", "additionalProperties": false, "required": ["port"], "properties": {
            "port": {"type": "integer", "minimum": 1, "maximum": 65535},
            "rule": {"type": "object", "additionalProperties": false, "properties": {"access": {"enum": ["Allow", "Deny"]}}},
            "servers": {"type": "array", "maxItems": 1, "items": {"type": "string", "minLength": 2}},
        }});
        let found = |parameters: Value| problem(&schema, &parameters);
        assert_eq!(found(json!({"port": 22, "rule": {"access": "Deny"}, "servers": ["ab"]})), None);
        assert_eq!(found(Value::Null), Some(String::from("argument_missing:port")));
        assert_eq!(found(json!({"port": "22"})), Some(String::from("argument_invalid:port")));
        assert_eq!(found(json!({"port": 70000})), Some(String::from("argument_invalid:port")));
        assert_eq!(found(json!({"port": 1, "host": "a"})), Some(String::from("argument_unknown:host")));
        assert_eq!(found(json!({"port": 1, "host": null})), None);
        assert_eq!(found(json!({"port": 1, "rule": {"access": "Maybe"}})), Some(String::from("argument_invalid:access")));
        assert_eq!(found(json!({"port": 1, "servers": ["a"]})), Some(String::from("argument_invalid:servers")));
        assert_eq!(problem(&Value::Null, &json!({"a": 1})), None);
        assert_eq!(unknown_keyword(&json!({"properties": {"a": {"oneOf": []}}})), Some("oneOf"));
        assert_eq!(unknown_keyword(&schema), None);
    }
}
