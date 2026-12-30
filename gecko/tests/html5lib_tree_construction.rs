//! Conformidade do *tree construction* do Gecko contra os `.dat` da
//! web-platform-tests (`html/syntax/parsing/resources`).
//!
//! Os `.dat` são lidos de `<suite>/tree-construction` (ou `HTML5LIB_TREE`).
//! Cada teste tem `#data` (input) e `#document` (dump esperado). Casos com
//! `#document-fragment` e `#script-on`/`#script-off` são ignorados. Elementos
//! e atributos em namespaces (SVG/MathML) são suportados (`<svg local>`,
//! `<math local>`, `xlink href`, `xml lang`), bem como o conteúdo de
//! `<template>` (o pseudo-nó `content` do dump). Nós ao nível do documento
//! (DOCTYPE, comentários, PI) e filhos não-elemento de `<html>` não entram na
//! serialização porque `Document` contém apenas os filhos elemento de
//! `<html>`.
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

use gecko::parser::{self, Namespace};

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
    foreign: bool,
    attrs: Vec<(String, String)>,
    children: Vec<Child>,
}

enum Child {
    El(El),
    Text(String),
    Comment(String),
    Pi { target: String, data: String },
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
        if !self.foreign && is_void(&self.tag) {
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
            Child::Pi { target, data } => {
                s.push_str("<?");
                s.push_str(target);
                s.push(' ');
                s.push_str(data);
                s.push_str("?>");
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
    if name.is_empty() || name.contains('>') {
        return None;
    }
    // O dump escreve atributos com namespace como `prefixo local="valor"`;
    // a serialização do `Node` usa o nome qualificado `prefixo:local`.
    let key = if let Some((prefix, local)) = name.split_once(' ') {
        if prefix.is_empty() || local.is_empty() || local.contains(' ') {
            return None;
        }
        format!("{prefix}:{local}")
    } else {
        name.to_string()
    };
    Some((key, value[1..value.len() - 1].to_string()))
}

/// Devolve `(tag local, é_foreign)`. O dump prefixa elementos SVG/MathML com
/// `svg ` / `math `; a árvore `Node` guarda o nome local já ajustado.
fn parse_element_line(content: &str) -> Option<(String, bool)> {
    let inner = content.strip_prefix('<')?.strip_suffix('>')?;
    if inner.is_empty() || inner.contains('\t') || inner.starts_with('!') || inner.starts_with('?')
    {
        return None;
    }
    if let Some((ns, local)) = inner.split_once(' ') {
        if !matches!(ns, "svg" | "math") || local.is_empty() || local.contains(' ') {
            return None;
        }
        return Some((local.to_string(), true));
    }
    Some((inner.to_string(), false))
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

/// Lê uma instrução de processamento do dump: `<?target data?>` (a spec
/// serializa sempre com um espaço entre o alvo e os dados, mesmo vazios).
fn parse_pi_line(content: &str) -> Option<(String, String)> {
    let inner = content.strip_prefix("<?")?.strip_suffix("?>")?;
    let (target, data) = inner.split_once(' ')?;
    if target.is_empty() {
        return None;
    }
    Some((target.to_string(), data.to_string()))
}

/// Consome um filho ou atributo na linha `content` (profundidade `depth`),
/// avançando `*i` o número de linhas gasto (um elemento recursivo pode gastar
/// várias).
fn parse_dump_child(
    lines: &[String],
    i: &mut usize,
    depth: usize,
    content: &str,
    el: &mut El,
) -> Option<()> {
    if let Some((target, data)) = parse_pi_line(content) {
        *i += 1;
        el.children.push(Child::Pi { target, data });
        return Some(());
    }
    if parse_element_line(content).is_some() {
        let child = parse_element_at(lines, i, depth)?;
        el.children.push(Child::El(child));
        return Some(());
    }
    *i += 1;
    if let Some(c) = parse_comment_line(content) {
        el.children.push(Child::Comment(c));
    } else if let Some(t) = parse_text_line(content) {
        el.children.push(Child::Text(t));
    } else if let Some((k, v)) = parse_attr_line(content) {
        el.attrs.push((k, v));
    } else {
        return None;
    }
    Some(())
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
    let (tag, foreign) = parse_element_line(&content)?;
    *i += 1;
    let mut el = El {
        tag,
        foreign,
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
        // O dump representa o *template contents* como um pseudo-nó `content`
        // cujos filhos aparecem na profundidade depth+2. A árvore `Node` expõe
        // esses filhos diretamente sob `<template>`.
        if content2 == "content" && el.tag == "template" && !el.foreign {
            *i += 1;
            while *i < lines.len() {
                let (d3, content3) = parse_dump_line(&lines[*i])?;
                if d3 <= depth + 1 {
                    break;
                }
                if d3 != depth + 2 {
                    return None;
                }
                parse_dump_child(lines, i, depth + 2, &content3, &mut el)?;
            }
            continue;
        }
        parse_dump_child(lines, i, depth + 1, &content2, &mut el)?;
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

/// Converte um dump `#document` de um caso `#document-fragment` na
/// serialização do `DocumentFragment` devolvido por `parse_fragment` (todos os
/// nós de topo, incluindo texto, comentários e PI).
fn dump_to_fragment_expected(lines: &[String]) -> Option<String> {
    let mut s = String::new();
    let mut i = 0;
    while i < lines.len() {
        let (d, content) = parse_dump_line(&lines[i])?;
        if d != 0 {
            return None;
        }
        if let Some((target, data)) = parse_pi_line(&content) {
            Child::Pi { target, data }.serialize(&mut s);
            i += 1;
        } else if parse_element_line(&content).is_some() {
            let el = parse_element_at(lines, &mut i, 0)?;
            Child::El(el).serialize(&mut s);
        } else {
            i += 1;
            if let Some(c) = parse_comment_line(&content) {
                Child::Comment(c).serialize(&mut s);
            } else {
                let t = parse_text_line(&content)?;
                Child::Text(t).serialize(&mut s);
            }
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
    fragment: Option<(Namespace, String)>,
    scripting: bool,
}

/// Junta linhas de continuação do dump (texto, comentários e PI com quebras
/// de linha) à última linha iniciada por `| `.
fn join_dump_continuations(lines: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for l in lines {
        if l.starts_with("| ") || out.is_empty() {
            out.push(l.clone());
        } else if let Some(last) = out.last_mut() {
            last.push('\n');
            last.push_str(l);
        }
    }
    out
}

fn parse_dat(content: &str) -> Vec<Case> {
    // Divisão por '\n' (sem `.lines()`) para preservar CR dentro dos dados e
    // do dump; o formato `.dat` só usa LF como separador de linhas.
    let lines: Vec<&str> = content.split('\n').collect();
    // Um teste começa numa linha `#data` ou `#description` (um `#data` só
    // aparece no início de um teste; pode haver linhas em branco nos dados).
    let mut starts: Vec<usize> = lines
        .iter()
        .enumerate()
        .filter(|(_, l)| **l == "#data" || l.starts_with("#description"))
        .map(|(k, _)| k)
        .collect();
    starts.push(lines.len());
    let mut cases = Vec::new();
    for pair in starts.windows(2) {
        let block = &lines[pair[0]..pair[1]];
        let Some(data_idx) = block.iter().position(|l| *l == "#data") else {
            continue;
        };
        let Some(errors_rel) = block[data_idx + 1..].iter().position(|l| *l == "#errors") else {
            continue;
        };
        let errors_idx = data_idx + 1 + errors_rel;
        let input = block[data_idx + 1..errors_idx].join("\n");
        let scripting = block.contains(&"#script-on");
        let Some(doc_rel) = block[errors_idx + 1..]
            .iter()
            .position(|l| *l == "#document")
        else {
            continue;
        };
        let doc_idx = errors_idx + 1 + doc_rel;
        let fragment = block[errors_idx + 1..doc_idx]
            .iter()
            .position(|l| *l == "#document-fragment")
            .map(|rel| {
                let ctx = block[errors_idx + 1 + rel + 1].trim();
                match ctx.split_once(' ') {
                    Some(("svg", rest)) => (Namespace::Svg, rest.to_string()),
                    Some(("math", rest)) => (Namespace::MathMl, rest.to_string()),
                    _ => (Namespace::Html, ctx.to_string()),
                }
            });
        let mut end = block.len();
        while end > doc_idx + 1 && block[end - 1].is_empty() {
            end -= 1;
        }
        let raw_dump: Vec<String> = block[doc_idx + 1..end]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let dump_lines = join_dump_continuations(&raw_dump);
        // Casos `#script-on` com `<script>` exigem execução de scripts durante
        // a análise (document.write, mutações no DOM); ficam fora do total.
        let expected = if scripting && input.to_ascii_lowercase().contains("<script") {
            None
        } else if fragment.is_some() {
            dump_to_fragment_expected(&dump_lines)
        } else {
            dump_to_expected(&dump_lines)
        };
        cases.push(Case {
            input,
            expected,
            fragment,
            scripting,
        });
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
            let actual = match &c.fragment {
                Some((ns, tag)) => {
                    parser::parse_fragment_with_scripting(&c.input, *ns, tag, c.scripting)
                }
                None => parser::parse_with_scripting(&c.input, c.scripting),
            };
            let mut a = String::new();
            actual.serialize(&mut a);
            total += 1;
            f_total += 1;
            if a == expected {
                passed += 1;
                f_passed += 1;
            } else if f_total - f_passed <= max_fail {
                println!(
                    "  FAIL {} {:?} input={:?}\n    actual={:?}\n    expected={:?}",
                    file.file_name().unwrap().to_string_lossy(),
                    c.fragment,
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
