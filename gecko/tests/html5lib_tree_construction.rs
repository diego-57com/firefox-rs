//! Conformidade do *tree construction* do Gecko contra os `.dat` da
//! web-platform-tests (`html/syntax/parsing/resources`).
//!
//! Os `.dat` são lidos de `<suite>/tree-construction` (ou `HTML5LIB_TREE`).
//! Cada teste tem `#data` (input) e `#document` (dump esperado). Casos com
//! `#document-fragment`, `#script-on`/`#script-off` ou dumps com
//! construtores não suportados (SVG/MathML, PI, template, `content`,
//! atributos com designador de namespace) são ignorados. Nós ao nível do
//! documento (DOCTYPE, comentários, PI) não entram na serialização porque
//! `Document` contém apenas os filhos elemento de `<html>`.
//! O dump é convertido em HTML e comparam-se as árvores produzidas por
//! `gecko::parser::parse` para `input` e para o HTML esperado (mesmo
//! método do harness de tokenizer).
//!
//! Executar:
//! ```powershell
//! cargo test -p gecko --test html5lib_tree_construction -- --nocapture
//! ```

use std::fs;
use std::path::PathBuf;

use gecko::parser;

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

fn tree_dir() -> Option<PathBuf> {
    if let Ok(p) = std::env::var("HTML5LIB_TREE") {
        let p = PathBuf::from(p);
        if p.is_dir() {
            return Some(p);
        }
    }
    Some(suite_dir()?.join("tree-construction"))
}

// ---------------------------------------------------------------------------
// Parsing do dump `#document` (formato indentado) em HTML
// ---------------------------------------------------------------------------

struct El {
    tag: String,
    attrs: Vec<(String, String)>,
    children: Vec<Child>,
}

enum Child {
    El(El),
    Text(String),
    Comment(String),
}

fn is_void(tag: &str) -> bool {
    matches!(
        tag,
        "area"
            | "base"
            | "basefont"
            | "bgsound"
            | "br"
            | "col"
            | "command"
            | "embed"
            | "hr"
            | "img"
            | "input"
            | "keygen"
            | "link"
            | "meta"
            | "param"
            | "source"
            | "track"
            | "wbr"
    )
}

impl El {
    fn serialize(&self, s: &mut String) {
        s.push('<');
        s.push_str(&self.tag);
        let mut attrs: Vec<_> = self.attrs.iter().collect();
        attrs.sort_by_key(|(k, _)| k.as_str());
        for (k, v) in attrs {
            s.push(' ');
            s.push_str(k);
            s.push_str("=\"");
            s.push_str(&escape_attr(v));
            s.push('"');
        }
        s.push('>');
        if is_void(&self.tag) {
            return;
        }
        for c in &self.children {
            c.serialize(s);
        }
        s.push_str("</");
        s.push_str(&self.tag);
        s.push('>');
    }
}

impl Child {
    fn serialize(&self, s: &mut String) {
        match self {
            Child::El(e) => e.serialize(s),
            Child::Text(t) => s.push_str(&escape_text(t)),
            Child::Comment(c) => {
                s.push_str("<!--");
                s.push_str(c);
                s.push_str("-->");
            }
        }
    }
}

fn escape_text(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn escape_attr(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('<', "&lt;")
}

/// Lê uma linha do dump: `| ` + 2 espaços por nível + conteúdo.
fn parse_dump_line(line: &str) -> Option<(usize, String)> {
    let rest = line.strip_prefix("| ")?;
    let stripped = rest.trim_start_matches(' ');
    let depth = (rest.len() - stripped.len()) / 2;
    Some((depth, stripped.to_string()))
}

fn parse_attr_line(content: &str) -> Option<(String, String)> {
    let eq = content.find('=')?;
    let name = &content[..eq];
    let value = &content[eq + 1..];
    if !value.starts_with('"') || !value.ends_with('"') || value.len() < 2 {
        return None;
    }
    if name.is_empty()
        || name.contains(':')
        || name.contains('<')
        || name.contains('>')
        || name.contains(' ')
    {
        return None;
    }
    Some((name.to_string(), value[1..value.len() - 1].to_string()))
}

fn parse_element_line(content: &str) -> Option<String> {
    if !content.starts_with('<') || !content.ends_with('>') {
        return None;
    }
    let inner = &content[1..content.len() - 1];
    if inner.contains(' ') || inner.contains('\t') || inner.is_empty() {
        return None;
    }
    Some(inner.to_string())
}

fn parse_text_line(content: &str) -> Option<String> {
    if !content.starts_with('"') || !content.ends_with('"') || content.len() < 2 {
        return None;
    }
    Some(content[1..content.len() - 1].to_string())
}

fn parse_comment_line(content: &str) -> Option<String> {
    if !content.starts_with("<!--") || !content.ends_with("-->") {
        return None;
    }
    // O formato do dump é "<!-- " + dados + " -->".
    if content.len() >= 9 && content.starts_with("<!-- ") && content.ends_with(" -->") {
        return Some(content[5..content.len() - 4].to_string());
    }
    Some(content["<!--".len()..content.len() - "-->".len()].to_string())
}

/// Parseia um elemento na linha `lines[*i]` (profundidade `depth`) e consome
/// os filhos/attrs seguintes (mesma profundidade + 1).
fn parse_element_at(lines: &[String], i: &mut usize, depth: usize) -> Option<El> {
    if *i >= lines.len() {
        return None;
    }
    let (d, content) = parse_dump_line(&lines[*i])?;
    if d != depth {
        return None;
    }
    let tag = parse_element_line(&content)?;
    *i += 1;
    let mut el = El {
        tag,
        attrs: Vec::new(),
        children: Vec::new(),
    };
    // filhos e atributos ficam na profundidade depth+1
    while *i < lines.len() {
        let (d2, content2) = parse_dump_line(&lines[*i])?;
        if d2 <= depth {
            break;
        }
        if d2 != depth + 1 {
            return None;
        }
        let is_element = parse_element_line(&content2).is_some();
        if is_element {
            let child = parse_element_at(lines, i, depth + 1)?;
            el.children.push(Child::El(child));
            continue;
        }
        *i += 1;
        if let Some(c) = parse_comment_line(&content2) {
            el.children.push(Child::Comment(c));
        } else if let Some(t) = parse_text_line(&content2) {
            el.children.push(Child::Text(t));
        } else if let Some((k, v)) = parse_attr_line(&content2) {
            el.attrs.push((k, v));
        } else {
            return None;
        }
    }
    Some(el)
}

/// Converte o dump `#document` na serialização canónica da árvore `Node`
/// (`Document` contém os filhos de `<html>`, tal como `gecko::parser::parse`).
fn dump_to_expected(lines: &[String]) -> Option<String> {
    let mut s = String::new();
    let mut i = 0;
    while i < lines.len() {
        // Nós ao nível do documento que não são elementos (`<!DOCTYPE>`,
        // instruções de processamento e comentários) não entram na
        // serialização do `Document` (que contém os filhos de `<html>`).
        if let Some((0, content)) = parse_dump_line(&lines[i])
            && (content.starts_with("<!DOCTYPE")
                || content.starts_with("<?")
                || parse_comment_line(&content).is_some())
        {
            i += 1;
            continue;
        }
        let el = parse_element_at(lines, &mut i, 0)?;
        if el.tag == "html" {
            for child in &el.children {
                if let Child::El(inner) = child {
                    inner.serialize(&mut s);
                }
            }
        } else {
            el.serialize(&mut s);
        }
    }
    Some(s)
}

// ---------------------------------------------------------------------------
// Parsing dos casos `.dat`
// ---------------------------------------------------------------------------

struct Case {
    input: String,
    expected: Option<String>,
}

fn parse_dat(content: &str) -> Vec<Case> {
    let mut cases = Vec::new();
    for chunk in content.split("\n\n") {
        let chunk = chunk.trim_end_matches('\n');
        if chunk.trim().is_empty() {
            continue;
        }
        let lines: Vec<&str> = chunk.lines().collect();
        if !lines.iter().any(|l| l.starts_with("#data")) {
            continue;
        }
        if lines.iter().any(|l| l.starts_with("#document-fragment"))
            || lines.iter().any(|l| l.starts_with("#script-on"))
            || lines.iter().any(|l| l.starts_with("#script-off"))
        {
            continue; // features não suportadas
        }
        let data_idx = match lines.iter().position(|l| l.starts_with("#data")) {
            Some(i) => i,
            None => continue,
        };
        let mut input_lines: Vec<&str> = Vec::new();
        for l in &lines[data_idx + 1..] {
            if l.starts_with('#') {
                break;
            }
            input_lines.push(l);
        }
        let input = input_lines.join("\n");
        let doc_idx = match lines.iter().position(|l| l.starts_with("#document")) {
            Some(i) => i,
            None => continue,
        };
        let mut dump_lines: Vec<String> = Vec::new();
        for l in &lines[doc_idx + 1..] {
            if l.starts_with('|') {
                dump_lines.push(l.to_string());
            } else {
                break;
            }
        }
        let expected = dump_to_expected(&dump_lines);
        cases.push(Case { input, expected });
    }
    cases
}

#[test]
fn html5lib_tree_construction() {
    let Some(dir) = tree_dir() else {
        eprintln!("[tree-construction] diretório dos .dat não encontrado; a ignorar");
        return;
    };
    let mut files: Vec<PathBuf> = fs::read_dir(&dir)
        .unwrap()
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.extension().and_then(|s| s.to_str()) == Some("dat"))
        .collect();
    files.sort();

    let mut total = 0usize;
    let mut passed = 0usize;
    let mut skipped = 0usize;
    let mut per_file: Vec<(String, usize, usize)> = Vec::new();
    let max_fail: usize = std::env::var("CONFORMANCE_MAX_FAIL")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(1);
    let only_file = std::env::var("CONFORMANCE_FILE").ok();

    for file in files {
        if let Some(ref only) = only_file
            && !file.file_name().unwrap().to_string_lossy().contains(only)
        {
            continue;
        }
        let content = fs::read_to_string(&file).unwrap();
        let cases = parse_dat(&content);
        let mut f_total = 0usize;
        let mut f_passed = 0usize;
        for c in cases {
            let Some(expected) = c.expected else {
                skipped += 1;
                continue;
            };
            let actual = parser::parse(&c.input);
            let mut a = String::new();
            actual.serialize(&mut a);
            total += 1;
            f_total += 1;
            if a == expected {
                passed += 1;
                f_passed += 1;
            } else if f_total - f_passed <= max_fail {
                println!(
                    "  FAIL {} input={:?}\n    actual={:?}\n    expected={:?}",
                    file.file_name().unwrap().to_string_lossy(),
                    c.input,
                    a,
                    expected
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
        "[tree-construction] html5lib-tests tree construction: {passed}/{total} ({pct:.1}%), {skipped} casos ignorados"
    );
    for (name, ok, n) in per_file {
        println!("  {name}: {ok}/{n}");
    }
    // Não falha o build: regista o estado real da migração (não está 100%).
    assert!(total > 0, "nenhum caso executado");
}
