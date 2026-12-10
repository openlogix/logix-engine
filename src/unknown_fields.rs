//! The fields of a JSON value that a type doesn't know, found from the
//! type's JSON schema.
//!
//! The board and FPGA types read unknown fields without an error, so an
//! engine keeps reading catalog releases that add fields (Logix Catalog only
//! adds). What reads them decides what an unknown field means: the catalog
//! logs and ignores it, a custom board reports it as a problem, since it's
//! most likely a typo.

use serde_json::Value;

/// The JSON pointers of the fields in `value` that `schema` (a whole schema,
/// with its `$defs`) doesn't name, in the order they appear.
pub fn find(schema: &Value, value: &Value) -> Vec<String> {
    let mut out = Vec::new();
    walk(schema, schema, value, "", &mut out);
    out.dedup();
    out
}

/// The schema of `T`, for `find`.
pub fn schema_of<T: schemars::JsonSchema>() -> Value {
    serde_json::to_value(schemars::schema_for!(T)).unwrap_or_default()
}

fn walk(root: &Value, schema: &Value, value: &Value, path: &str, out: &mut Vec<String>) {
    let mut parts = Vec::new();
    collect(root, schema, value, &mut parts);
    match value {
        Value::Object(map) => {
            let mut open = false;
            let mut named = false;
            let mut extra = None;
            for p in &parts {
                named |= p.get("properties").is_some();
                match p.get("additionalProperties") {
                    Some(s @ Value::Object(_)) => extra = Some(s),
                    Some(Value::Bool(true)) => open = true,
                    _ => {}
                }
                open |= p.get("patternProperties").is_some();
            }
            for (key, v) in map {
                let child = format!("{path}/{}", key.replace('~', "~0").replace('/', "~1"));
                let known = parts
                    .iter()
                    .find_map(|p| p.get("properties").and_then(|ps| ps.get(key)));
                match (known, extra) {
                    (Some(s), _) | (None, Some(s)) => walk(root, s, v, &child, out),
                    (None, None) if named && !open => out.push(child),
                    _ => {}
                }
            }
        }
        Value::Array(items) => {
            if let Some(s) = parts.iter().find_map(|p| p.get("items")) {
                for (n, v) in items.iter().enumerate() {
                    walk(root, s, v, &format!("{path}/{n}"), out);
                }
            }
        }
        _ => {}
    }
}

/// `schema` and the schemas it stands for with `value`: its `$ref`, its
/// `allOf`, and the `oneOf` or `anyOf` branches `value` fits.
fn collect<'a>(root: &'a Value, schema: &'a Value, value: &Value, out: &mut Vec<&'a Value>) {
    out.push(schema);
    if let Some(target) = schema
        .get("$ref")
        .and_then(Value::as_str)
        .and_then(|r| r.strip_prefix('#'))
        .and_then(|p| root.pointer(p))
    {
        collect(root, target, value, out);
    }
    for s in schema
        .get("allOf")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        collect(root, s, value, out);
    }
    for key in ["oneOf", "anyOf"] {
        let Some(branches) = schema.get(key).and_then(Value::as_array) else {
            continue;
        };
        let fitting: Vec<&Value> = branches.iter().filter(|b| fits(root, b, value)).collect();
        let chosen = if fitting.is_empty() {
            branches.iter().collect()
        } else {
            fitting
        };
        for b in chosen {
            collect(root, b, value, out);
        }
    }
}

/// Whether `value` fits a branch: an object fits one whose constant fields
/// (such as a resource's `type`) it has, with those values.
fn fits(root: &Value, branch: &Value, value: &Value) -> bool {
    let Value::Object(map) = value else {
        return true;
    };
    let mut parts = Vec::new();
    collect(root, branch, &Value::Null, &mut parts);
    let mut object = false;
    for p in parts {
        object |= p.get("type").and_then(Value::as_str) == Some("object")
            || p.get("properties").is_some();
        for (key, s) in p
            .get("properties")
            .and_then(Value::as_object)
            .into_iter()
            .flatten()
        {
            if let Some(c) = s.get("const")
                && map.get(key) != Some(c)
            {
                return false;
            }
        }
    }
    object
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn board_fields_new_and_misspelled() {
        let schema = schema_of::<crate::catalog::BoardDefinition>();
        let board = json!({
            "name": "B", "fpga_id": "f", "color": "red",
            "requires": [
                { "type": "drive", "name": "g", "pins": ["3"], "level": "high", "why": "w", "hue": 1 },
                { "type": "setup", "text": "Short JP2" }
            ],
            "variants": [{ "selector": { "connection": "usb", "port": 1 }, "tested": true, "speed": 1 }],
            "resources": {
                "led": { "type": "leds", "pins": ["1"], "active": "high", "glow": true },
                "clk": { "type": "clock", "pin": "2", "mhz": 12, "activ": "high" }
            }
        });
        assert_eq!(
            find(&schema, &board),
            [
                "/color",
                "/requires/0/hue",
                "/variants/0/selector/port",
                "/variants/0/speed",
                "/resources/led/glow",
                "/resources/clk/activ"
            ]
        );
    }
}
