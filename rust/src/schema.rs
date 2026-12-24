//! Checks a task's answer against the JSON Schema its caller gave. It knows the keywords
//! answers are described with (types, properties, required, items, enum and a few bounds), not
//! all of JSON Schema: a keyword it doesn't know is not checked.

use serde_json::Value;

/// The JSON in a model's final message, which may be wrapped in a code fence.
pub fn parse(text: &str) -> Result<Value, String> {
    let trimmed = text.trim();
    let inner = trimmed
        .strip_prefix("```")
        .and_then(|rest| rest.strip_suffix("```"))
        .map(|rest| rest.strip_prefix("json").unwrap_or(rest))
        .unwrap_or(trimmed);
    serde_json::from_str(inner.trim()).map_err(|e| format!("it is not JSON ({e})"))
}

fn kind(value: &Value) -> &'static str {
    match value {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(n) if n.is_i64() || n.is_u64() || n.as_f64().is_some_and(|f| f.fract() == 0.0) => "integer",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    }
}

/// Why `value` doesn't match `schema`, naming where, such as `items[2].path`.
pub fn check(schema: &Value, value: &Value) -> Result<(), String> {
    at(schema, value, "the answer")
}

fn at(schema: &Value, value: &Value, here: &str) -> Result<(), String> {
    let Some(schema) = schema.as_object() else { return Ok(()) };
    if let Some(wanted) = schema.get("type") {
        let wanted: Vec<&str> = match wanted {
            Value::String(one) => vec![one],
            Value::Array(many) => many.iter().filter_map(Value::as_str).collect(),
            _ => vec![],
        };
        let is = kind(value);
        if !wanted.is_empty() && !wanted.iter().any(|w| *w == is || (*w == "number" && is == "integer")) {
            return Err(format!("{here} must be {}, not {is}", wanted.join(" or ")));
        }
    }
    if let Some(Value::Array(allowed)) = schema.get("enum")
        && !allowed.contains(value)
    {
        return Err(format!("{here} must be one of {}", Value::Array(allowed.clone())));
    }
    if let Some(only) = schema.get("const")
        && only != value
    {
        return Err(format!("{here} must be {only}"));
    }
    for (key, pass) in [("anyOf", 1..=usize::MAX), ("oneOf", 1..=1)] {
        if let Some(Value::Array(options)) = schema.get(key)
            && !pass.contains(&options.iter().filter(|o| at(o, value, here).is_ok()).count())
        {
            return Err(format!("{here} doesn't match {key}"));
        }
    }
    let bound = |key: &str| schema.get(key).and_then(Value::as_f64);
    match value {
        Value::Object(map) => {
            let properties = schema.get("properties").and_then(Value::as_object);
            for name in schema
                .get("required")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
            {
                if !map.contains_key(name) {
                    return Err(format!("{here} is missing {name}"));
                }
            }
            for (name, inner) in map {
                let place = format!("{here}.{name}");
                match (properties.and_then(|p| p.get(name)), schema.get("additionalProperties")) {
                    (Some(known), _) => at(known, inner, &place)?,
                    (None, Some(Value::Bool(false))) => return Err(format!("{here} has an unknown key {name}")),
                    (None, Some(extra)) => at(extra, inner, &place)?,
                    (None, None) => {}
                }
            }
        }
        Value::Array(items) => {
            let count = items.len() as f64;
            if bound("minItems").is_some_and(|min| count < min) || bound("maxItems").is_some_and(|max| count > max) {
                return Err(format!("{here} has {count} items, outside what the schema allows"));
            }
            if let Some(each) = schema.get("items") {
                for (i, item) in items.iter().enumerate() {
                    at(each, item, &format!("{here}[{i}]"))?;
                }
            }
        }
        Value::String(text) => {
            let count = text.chars().count() as f64;
            if bound("minLength").is_some_and(|min| count < min) || bound("maxLength").is_some_and(|max| count > max) {
                return Err(format!("{here} is {count} characters, outside what the schema allows"));
            }
        }
        Value::Number(n) => {
            let n = n.as_f64().unwrap_or(0.0);
            if bound("minimum").is_some_and(|min| n < min) || bound("maximum").is_some_and(|max| n > max) {
                return Err(format!("{here} is {n}, outside what the schema allows"));
            }
        }
        _ => {}
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn says_where_an_answer_differs_from_its_schema() {
        let schema = json!({"type": "object", "required": ["port", "files"], "additionalProperties": false, "properties": {
            "port": {"type": "integer", "minimum": 1}, "files": {"type": "array", "items": {"type": "string"}}, "kind": {"enum": ["dev", "prod"]}}});
        assert_eq!(check(&schema, &json!({"port": 7341, "files": ["a"], "kind": "dev"})), Ok(()));
        assert_eq!(check(&schema, &json!({"port": 7341})).unwrap_err(), "the answer is missing files");
        assert_eq!(
            check(&schema, &json!({"port": "7341", "files": []})).unwrap_err(),
            "the answer.port must be integer, not string"
        );
        assert_eq!(
            check(&schema, &json!({"port": 1, "files": ["a", 2]})).unwrap_err(),
            "the answer.files[1] must be string, not integer"
        );
        assert_eq!(
            check(&schema, &json!({"port": 1, "files": [], "x": 1})).unwrap_err(),
            "the answer has an unknown key x"
        );
        assert!(check(&schema, &json!({"port": 1, "files": [], "kind": "test"})).is_err());
        assert!(check(&json!({"type": "number"}), &json!(3)).is_ok());
    }

    #[test]
    fn reads_json_out_of_a_code_fence() {
        assert_eq!(parse("```json\n{\"a\": 1}\n```").unwrap(), json!({"a": 1}));
        assert_eq!(parse(" [1] ").unwrap(), json!([1]));
        assert!(parse("The port is 7341").is_err());
    }
}
