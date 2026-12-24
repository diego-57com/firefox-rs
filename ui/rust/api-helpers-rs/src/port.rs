//! Rust port of `api-helpers.js` (semântica ECMAScript sobre `serde_json::Value`).

#![forbid(unsafe_code)]

use serde_json::{Map, Number, Value, json};

fn undef() -> Value {
    json!({"$undefined": true})
}

fn truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|f| f != 0.0 && !f.is_nan()),
        Value::String(s) => !s.is_empty(),
        Value::Object(m) if m.len() == 1 && m.get("$undefined") == Some(&Value::Bool(true)) => {
            false
        }
        _ => true,
    }
}

fn num(n: &Number) -> String {
    if n.as_f64().is_some_and(|f| f == 0.0) {
        return "0".into();
    }
    let s = n.to_string();
    let Some((m, e)) = s.split_once('e') else {
        return s;
    };
    let Ok(exp) = e.parse::<i32>() else { return s };
    if !(-6..21).contains(&exp) {
        return format!("{m}e{}{}", if exp >= 0 { "+" } else { "" }, exp);
    }
    let neg = m.starts_with('-');
    let body = m.trim_start_matches('-');
    let d: String = body.chars().filter(|&c| c != '.').collect();
    let dot = body.find('.').unwrap_or(d.len());
    let p = dot as i32 + exp;
    let out = if p <= 0 {
        format!("0.{}{}", "0".repeat((-p) as usize), d)
    } else if p >= d.len() as i32 {
        format!("{}{}", d, "0".repeat((p - d.len() as i32) as usize))
    } else {
        format!("{}.{}", &d[..p as usize], &d[p as usize..])
    };
    if neg { format!("-{out}") } else { out }
}

fn to_string(v: &Value) -> String {
    match v {
        Value::Null => "null".into(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => num(n),
        Value::String(s) => s.clone(),
        Value::Array(a) => a
            .iter()
            .map(|x| {
                if x.is_null() {
                    String::new()
                } else {
                    to_string(x)
                }
            })
            .collect::<Vec<_>>()
            .join(","),
        Value::Object(_) => "[object Object]".into(),
    }
}

fn prop(o: &Value, k: &str) -> Value {
    o.as_object()
        .and_then(|m| m.get(k))
        .cloned()
        .unwrap_or_else(undef)
}

pub fn extension_url(id: Value, p: Value) -> Result<Value, String> {
    let s = match &p {
        Value::String(s) => s.clone(),
        other => to_string(other),
    };
    Ok(json!(format!(
        "moz-extension://{}/{}",
        to_string(&id),
        s.strip_prefix('/').unwrap_or(&s)
    )))
}

pub fn normalize_ids(ids: Value) -> Result<Value, String> {
    Ok(match ids {
        Value::Array(a) => Value::Array(a),
        v => Value::Array(vec![v]),
    })
}

pub fn menu_key(p: Value) -> Result<Value, String> {
    if p.is_null() {
        return Err("TypeError: Cannot read properties of null (reading 'id')".into());
    }
    let id = prop(&p, "id");
    if truthy(&id) {
        return Ok(id);
    }
    let title = prop(&p, "title");
    Ok(if truthy(&title) { title } else { undef() })
}

pub fn normalize_notification_args(id: Value, options: Value) -> Result<Value, String> {
    let (id, o) = if matches!(id, Value::Object(_) | Value::Array(_)) {
        (Value::String(String::new()), id)
    } else {
        (id, options)
    };
    let o = if truthy(&o) {
        o
    } else {
        Value::Object(Map::new())
    };
    let pick = |k: &str, d: &str| {
        let v = prop(&o, k);
        if truthy(&v) {
            v
        } else {
            Value::String(d.into())
        }
    };
    let mut m = Map::new();
    m.insert(
        "id".into(),
        if truthy(&id) {
            id
        } else {
            Value::String(String::new())
        },
    );
    m.insert("title".into(), pick("title", ""));
    m.insert("message".into(), pick("message", ""));
    m.insert("type".into(), pick("type", "basic"));
    m.insert("iconUrl".into(), pick("iconUrl", ""));
    Ok(Value::Object(m))
}
