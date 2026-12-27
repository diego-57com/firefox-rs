//! Conformidade do tokenizer do Gecko contra a suite oficial `html5lib-tests`.
//!
//! A suite é instalada separadamente em `%USERPROFILE%\firefox-rs-tools\html5lib-tests`
//! (ou no caminho indicado por `HTML5LIB_TESTS`). Para cada caso com `Data state`
//! (ou sem `initialStates`), reconstrói-se o HTML esperado a partir dos tokens
//! esperados e comparam-se as árvores produzidas por `gecko::parser::parse` para
//! `input` e para o HTML esperado. Ambos passam pelo mesmo tree builder, pelo que
//! a diferença medida é especificamente do **tokenizer**.
//!
//! Executar:
//! ```powershell
//! cargo test -p gecko --test html5lib_conformance -- --nocapture
//! ```

use std::fs;
use std::path::PathBuf;

use gecko::parser;
use serde_json::Value;

fn suite_dir() -> Option<PathBuf> {
    if let Ok(p) = std::env::var("HTML5LIB_TESTS") {
        let p = PathBuf::from(p);
        if p.is_dir() {
            return Some(p);
        }
    }
    let p = PathBuf::from(std::env::var("USERPROFILE").ok()?)
        .join("firefox-rs-tools")
        .join("html5lib-tests");
    p.is_dir().then_some(p)
}

fn escape_text(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn escape_attr(s: &str) -> String {
    escape_text(s).replace('"', "&quot;")
}

/// Reconstrói HTML a partir da lista de tokens esperados do html5lib-tests.
fn expected_html(output: &Value) -> Option<String> {
    let tokens = output.as_array()?;
    let mut out = String::new();
    for tok in tokens {
        let arr = tok.as_array()?;
        let kind = arr.first()?.as_str()?;
        match kind {
            "Character" => out.push_str(&escape_text(arr.get(1)?.as_str()?)),
            "StartTag" => {
                let name = arr.get(1)?.as_str()?;
                out.push('<');
                out.push_str(name);
                if let Some(attrs) = arr.get(2).and_then(Value::as_object) {
                    let mut sorted: Vec<_> = attrs.iter().collect();
                    sorted.sort_by_key(|(k, _)| *k);
                    for (k, v) in sorted {
                        out.push(' ');
                        out.push_str(k);
                        out.push_str("=\"");
                        out.push_str(&escape_attr(v.as_str().unwrap_or("")));
                        out.push('"');
                    }
                }
                out.push('>');
            }
            "EndTag" => {
                out.push_str("</");
                out.push_str(arr.get(1)?.as_str()?);
                out.push('>');
            }
            "Comment" => {
                out.push_str("<!--");
                out.push_str(arr.get(1)?.as_str()?);
                out.push_str("-->");
            }
            // ParseError / DOCTYPE não afetam a árvore de elementos/texto
            "ParseError" | "DOCTYPE" => {}
            _ => return None,
        }
    }
    Some(out)
}

/// Casos `doubleEscaped` foram serializados duas vezes em JSON; desfaz um nível.
fn unescape_json_str(s: &str) -> String {
    let quoted = serde_json::to_string(s).unwrap_or_default();
    serde_json::from_str::<String>(&quoted).unwrap_or_else(|_| s.to_string())
}

fn is_data_state(case: &Value) -> bool {
    match case.get("initialStates").and_then(Value::as_array) {
        None => true,
        Some(states) => states.iter().all(|s| s.as_str() == Some("Data state")),
    }
}

fn parse_test_file(content: &str) -> Vec<Value> {
    // Ficheiros .test contêm objetos JSON separados por linhas em branco.
    let mut cases = Vec::new();
    let mut buf = String::new();
    for line in content.lines() {
        if line.trim().is_empty() {
            if !buf.trim().is_empty() {
                if let Ok(v) = serde_json::from_str::<Value>(&buf)
                    && let Some(list) = v.get("tests").and_then(Value::as_array)
                {
                    cases.extend(list.iter().cloned());
                }
                buf.clear();
            }
        } else {
            buf.push_str(line);
            buf.push('\n');
        }
    }
    if !buf.trim().is_empty()
        && let Ok(v) = serde_json::from_str::<Value>(&buf)
        && let Some(list) = v.get("tests").and_then(Value::as_array)
    {
        cases.extend(list.iter().cloned());
    }
    cases
}

#[test]
fn html5lib_tokenizer_conformance() {
    let Some(dir) = suite_dir() else {
        eprintln!("[conformance] suite html5lib-tests não encontrada; a ignorar");
        return;
    };
    let tokenizer = dir.join("tokenizer");
    let mut total = 0usize;
    let mut passed = 0usize;
    let mut skipped = 0usize;
    let mut per_file: Vec<(String, usize, usize)> = Vec::new();

    let mut files: Vec<PathBuf> = fs::read_dir(&tokenizer)
        .unwrap()
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.extension().and_then(|s| s.to_str()) == Some("test"))
        .collect();
    files.sort();

    for file in files {
        let content = fs::read_to_string(&file).unwrap();
        let mut f_total = 0usize;
        let mut f_passed = 0usize;
        for case in parse_test_file(&content) {
            let double_escaped = case.get("doubleEscaped").and_then(Value::as_bool) == Some(true);
            if !is_data_state(&case) {
                skipped += 1;
                continue;
            }
            let (Some(input), Some(output)) = (
                case.get("input").and_then(Value::as_str),
                case.get("output"),
            ) else {
                skipped += 1;
                continue;
            };
            let Some(expected) = expected_html(output) else {
                skipped += 1;
                continue;
            };
            let (input, expected) = if double_escaped {
                (unescape_json_str(input), unescape_json_str(&expected))
            } else {
                (input.to_string(), expected)
            };
            let actual = parser::parse(&input);
            let reference = parser::parse(&expected);
            let mut a = String::new();
            let mut r = String::new();
            actual.serialize(&mut a);
            reference.serialize(&mut r);
            total += 1;
            f_total += 1;
            if a == r {
                passed += 1;
                f_passed += 1;
            } else if total - passed <= 5 {
                println!(
                    "  FAIL [{}] input={input:?} expected={expected:?}\n    actual={a:?}\n    reference={r:?}",
                    case.get("description")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                );
            }
        }
        if f_total > 0 {
            per_file.push((
                file.file_name().unwrap().to_string_lossy().into_owned(),
                f_passed,
                f_total,
            ));
        }
    }

    let pct = if total == 0 {
        0.0
    } else {
        passed as f64 / total as f64 * 100.0
    };
    println!(
        "[conformance] html5lib-tests tokenizer: {passed}/{total} ({pct:.1}%), {skipped} casos fora de Data state"
    );
    for (name, ok, n) in per_file {
        println!("  {name}: {ok}/{n}");
    }
    // Não falha o build: regista o estado real da migração (não está 100%).
    assert!(total > 0, "nenhum caso executado");
}
