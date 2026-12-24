//! Funções puras do host WebExtensions verificadas por `rust-anything`
//! (`ui/api-helpers.js` → `ui/rust/api-helpers-rs`, `gate` aprovado com
//! 404 casos + 158 entradas held-out), integradas no motor que compila o `.exe`.
//!
//! Semântica ECMAScript sobre `serde_json::Value` para `ToString`, truthiness
//! e `undefined` (marcador `{"$undefined": true}`).

#![forbid(unsafe_code)]

use serde_json::{Map, Number, Value, json};

/// Representação JSON de `undefined` usada pelo bridge de verificação.
pub fn undefined() -> Value {
    json!({ "$undefined": true })
}

fn is_undefined(v: &Value) -> bool {
    matches!(v, Value::Object(m) if m.len() == 1 && m.get("$undefined") == Some(&Value::Bool(true)))
}

/// `ToBoolean` da spec ECMAScript sobre um valor JSON.
fn truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|f| f != 0.0 && !f.is_nan()),
        Value::String(s) => !s.is_empty(),
        Value::Object(m) if m.len() == 1 && m.get("$undefined") == Some(&Value::Bool(true)) => {
            false
        }
        _ => !is_undefined(v),
    }
}

/// Formatação de número segundo ECMA-262 (sem exponencial entre 1e-6 e 1e21).
fn num_to_js(n: &Number) -> String {
    if n.as_f64().is_some_and(|f| f == 0.0) {
        return "0".into();
    }
    let s = n.to_string();
    let Some((m, e)) = s.split_once('e') else {
        return s;
    };
    let Ok(exp) = e.parse::<i32>() else {
        return s;
    };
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

/// `ToString` da spec ECMAScript sobre um valor JSON.
pub fn js_to_string(v: &Value) -> String {
    match v {
        Value::Null => "null".into(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => num_to_js(n),
        Value::String(s) => s.clone(),
        Value::Array(a) => a
            .iter()
            .map(|x| {
                if x.is_null() {
                    String::new()
                } else {
                    js_to_string(x)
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
        .unwrap_or_else(undefined)
}

/// `runtime.getURL(path)` — constrói `moz-extension://<id>/<path>`.
pub fn extension_url(id: Value, p: Value) -> Result<Value, String> {
    let s = match &p {
        Value::String(s) => s.clone(),
        other => js_to_string(other),
    };
    Ok(json!(format!(
        "moz-extension://{}/{}",
        js_to_string(&id),
        s.strip_prefix('/').unwrap_or(&s)
    )))
}

/// `tabs.remove(ids)` — normaliza um id ou lista de ids para array.
pub fn normalize_ids(ids: Value) -> Result<Value, String> {
    Ok(match ids {
        Value::Array(a) => Value::Array(a),
        v => Value::Array(vec![v]),
    })
}

/// `contextMenus.create(props)` — id do item (`props.id || props.title`).
pub fn menu_key(p: Value) -> Result<Value, String> {
    if p.is_null() {
        return Err("TypeError: Cannot read properties of null (reading 'id')".into());
    }
    let id = prop(&p, "id");
    if truthy(&id) {
        return Ok(id);
    }
    let title = prop(&p, "title");
    Ok(if truthy(&title) { title } else { undefined() })
}

/// `notifications.create(id, options)` — normaliza argumentos da API.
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replays_rust_anything_recorded_cases() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../ui/rust/api-helpers-rs/cases.jsonl"
        );
        let content = std::fs::read_to_string(path).expect("cases.jsonl do gate");
        let mut total = 0usize;
        for line in content.lines().filter(|l| !l.trim().is_empty()) {
            let case: Value = serde_json::from_str(line).expect("caso JSON válido");
            let result = match case["fn"].as_str().unwrap_or("") {
                "extensionUrl" => extension_url(case["args"][0].clone(), case["args"][1].clone()),
                "normalizeIds" => normalize_ids(case["args"][0].clone()),
                "menuKey" => menu_key(case["args"][0].clone()),
                "normalizeNotificationArgs" => {
                    normalize_notification_args(case["args"][0].clone(), case["args"][1].clone())
                }
                other => panic!("função desconhecida: {other}"),
            };
            total += 1;
            match (result, case.get("ok"), case.get("error")) {
                (Ok(v), Some(expected), _) => assert_eq!(&v, expected, "caso {total}"),
                (Err(e), _, Some(expected)) => {
                    let want = format!("TypeError: {}", expected.as_str().unwrap_or(""));
                    assert_eq!(e, want, "caso {total}");
                }
                (got, _, _) => panic!("caso {total}: resultado inesperado {got:?}"),
            }
        }
        assert_eq!(total, 404, "todos os casos do gate devem ser reexecutados");
    }
}
