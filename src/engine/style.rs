//! Fase 3: parser CSS + seletores + cascata (subconjunto crescente).
//!
//! Objetivo de longo prazo: folhas de estilo completas com `@media`,
//! `@keyframes`, especificidade, herança e valores computados (WPT).

#![allow(dead_code)]

use std::collections::HashMap;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rule {
    pub selectors: Vec<String>,
    pub declarations: Vec<(String, String)>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Stylesheet {
    pub rules: Vec<Rule>,
}

/// Remove comentários `/* ... */` preservando strings.
fn strip_comments(input: &str) -> String {
    let chars: Vec<char> = input.chars().collect();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;
    let mut quote: Option<char> = None;
    while i < chars.len() {
        let c = chars[i];
        if let Some(q) = quote {
            out.push(c);
            if c == '\\' && i + 1 < chars.len() {
                i += 1;
                out.push(chars[i]);
            } else if c == q {
                quote = None;
            }
            i += 1;
            continue;
        }
        if c == '"' || c == '\'' {
            quote = Some(c);
            out.push(c);
            i += 1;
            continue;
        }
        if c == '/' && i + 1 < chars.len() && chars[i + 1] == '*' {
            i += 2;
            while i + 1 < chars.len() && !(chars[i] == '*' && chars[i + 1] == '/') {
                i += 1;
            }
            i = (i + 2).min(chars.len());
            continue;
        }
        out.push(c);
        i += 1;
    }
    out
}

/// Divide declarações por `;`, ignorando `;` dentro de strings ou funções.
fn split_declarations(input: &str) -> Vec<String> {
    let chars: Vec<char> = input.chars().collect();
    let mut parts = Vec::new();
    let mut current = String::new();
    let mut quote: Option<char> = None;
    let mut parens = 0usize;
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if let Some(q) = quote {
            current.push(c);
            if c == '\\' && i + 1 < chars.len() {
                i += 1;
                current.push(chars[i]);
            } else if c == q {
                quote = None;
            }
            i += 1;
            continue;
        }
        match c {
            '"' | '\'' => {
                quote = Some(c);
                current.push(c);
            }
            '(' => {
                parens += 1;
                current.push(c);
            }
            ')' => {
                if parens > 0 {
                    parens -= 1;
                }
                current.push(c);
            }
            ';' if parens == 0 => {
                parts.push(std::mem::take(&mut current));
            }
            _ => current.push(c),
        }
        i += 1;
    }
    if !current.trim().is_empty() {
        parts.push(current);
    }
    parts
}

/// Faz o parse de uma lista de declarações `propriedade: valor; ...`.
pub fn parse_declarations(input: &str) -> Vec<(String, String)> {
    let mut result = Vec::new();
    for part in split_declarations(input) {
        let part = part.trim();
        if part.is_empty() {
            continue;
        }
        if let Some((name, value)) = part.split_once(':') {
            let name = name.trim().to_ascii_lowercase();
            let value = value.trim().to_string();
            if !name.is_empty() && !value.is_empty() {
                result.push((name, value));
            }
        }
    }
    result
}

/// Faz o parse de uma folha de estilo completa.
pub fn parse(css: &str) -> Stylesheet {
    let css = strip_comments(css);
    let chars: Vec<char> = css.chars().collect();
    let mut rules = Vec::new();
    let mut i = 0;

    while i < chars.len() {
        // Saltar whitespace
        while i < chars.len() && chars[i].is_whitespace() {
            i += 1;
        }
        if i >= chars.len() {
            break;
        }

        // At-rule (@media, @import, @keyframes...): ignorar por agora
        if chars[i] == '@' {
            while i < chars.len() && chars[i] != '{' && chars[i] != ';' {
                i += 1;
            }
            if i < chars.len() && chars[i] == ';' {
                i += 1;
                continue;
            }
            if i < chars.len() && chars[i] == '{' {
                let mut depth = 1;
                i += 1;
                while i < chars.len() && depth > 0 {
                    if chars[i] == '{' {
                        depth += 1;
                    } else if chars[i] == '}' {
                        depth -= 1;
                    }
                    i += 1;
                }
            }
            continue;
        }

        // Ler pré-selector até '{'
        let mut prelude = String::new();
        while i < chars.len() && chars[i] != '{' && chars[i] != '}' {
            prelude.push(chars[i]);
            i += 1;
        }
        if i >= chars.len() || chars[i] == '}' {
            i += 1;
            continue;
        }
        i += 1; // consumir '{'

        // Ler corpo até '}' (respeitando strings e parênteses)
        let mut body = String::new();
        let mut quote: Option<char> = None;
        let mut parens = 0usize;
        while i < chars.len() {
            let c = chars[i];
            if let Some(q) = quote {
                body.push(c);
                if c == '\\' && i + 1 < chars.len() {
                    i += 1;
                    body.push(chars[i]);
                } else if c == q {
                    quote = None;
                }
                i += 1;
                continue;
            }
            if c == '"' || c == '\'' {
                quote = Some(c);
                body.push(c);
                i += 1;
                continue;
            }
            if c == '(' {
                parens += 1;
            } else if c == ')' && parens > 0 {
                parens -= 1;
            } else if c == '}' && parens == 0 {
                i += 1;
                break;
            }
            body.push(c);
            i += 1;
        }

        let selectors: Vec<String> = prelude
            .split(',')
            .map(|s| s.trim().split_whitespace().collect::<Vec<_>>().join(" "))
            .filter(|s| !s.is_empty())
            .collect();
        let declarations = parse_declarations(&body);
        if !selectors.is_empty() && !declarations.is_empty() {
            rules.push(Rule {
                selectors,
                declarations,
            });
        }
    }

    Stylesheet { rules }
}

/// Especificidade simples: (ids, classes/atributos, tags).
pub fn specificity(selector: &str) -> (u32, u32, u32) {
    let mut ids = 0;
    let mut classes = 0;
    let mut tags = 0;
    for token in selector.split_whitespace() {
        // Contar apenas o último composto do seletor (simplificação da Fase 3)
        let mut buf = String::new();
        for c in token.chars() {
            if matches!(c, '#' | '.' | '[') && !buf.is_empty() {
                classify(&buf, &mut ids, &mut classes, &mut tags);
                buf.clear();
            }
            buf.push(c);
        }
        if !buf.is_empty() {
            classify(&buf, &mut ids, &mut classes, &mut tags);
        }
    }
    (ids, classes, tags)
}

fn classify(part: &str, ids: &mut u32, classes: &mut u32, tags: &mut u32) {
    if part.starts_with('#') {
        *ids += 1;
    } else if part.starts_with('.') || part.starts_with('[') || part.ends_with(')') {
        *classes += 1;
    } else if part != "*" {
        *tags += 1;
    }
}

/// Verifica se um seletor composto (ex.: `div.card#main`) corresponde a um elemento.
pub fn matches_simple(selector: &str, tag: &str, attrs: &HashMap<String, String>) -> bool {
    let mut cursor = 0;
    let chars: Vec<char> = selector.chars().collect();
    let mut tag_checked = false;

    while cursor < chars.len() {
        match chars[cursor] {
            '*' => {
                cursor += 1;
            }
            '#' | '.' | '[' => {
                let kind = chars[cursor];
                cursor += 1;
                let mut name = String::new();
                while cursor < chars.len()
                    && !matches!(chars[cursor], '#' | '.' | '[')
                    && chars[cursor] != '='
                    && chars[cursor] != ']'
                {
                    name.push(chars[cursor]);
                    cursor += 1;
                }
                match kind {
                    '#' => {
                        if attrs.get("id").map(String::as_str) != Some(name.as_str()) {
                            return false;
                        }
                    }
                    '.' => {
                        let has_class = attrs
                            .get("class")
                            .map(|c| c.split_whitespace().any(|x| x == name))
                            .unwrap_or(false);
                        if !has_class {
                            return false;
                        }
                    }
                    '[' => {
                        if cursor < chars.len() && chars[cursor] == '=' {
                            cursor += 1;
                            let mut value = String::new();
                            while cursor < chars.len() && chars[cursor] != ']' {
                                value.push(chars[cursor]);
                                cursor += 1;
                            }
                            if cursor < chars.len() {
                                cursor += 1;
                            }
                            if attrs.get(&name) != Some(&value) {
                                return false;
                            }
                        } else if !attrs.contains_key(&name) {
                            return false;
                        }
                    }
                    _ => {}
                }
            }
            _ => {
                let mut name = String::new();
                while cursor < chars.len()
                    && !matches!(chars[cursor], '#' | '.' | '[')
                    && !chars[cursor].is_whitespace()
                {
                    name.push(chars[cursor]);
                    cursor += 1;
                }
                if tag_checked || name != tag {
                    return false;
                }
                tag_checked = true;
            }
        }
    }
    true
}

/// Calcula as declarações aplicáveis a um elemento, ordenadas por especificidade.
pub fn cascade<'a>(
    sheet: &'a Stylesheet,
    tag: &str,
    attrs: &HashMap<String, String>,
) -> Vec<(&'a str, &'a str)> {
    let mut matched: Vec<((u32, u32, u32), usize, &'a str, &'a str)> = Vec::new();
    for (order, rule) in sheet.rules.iter().enumerate() {
        for sel in &rule.selectors {
            // Fase 3: apenas seletor composto (sem combinadores ainda)
            if sel.contains(' ') || sel.contains('>') || sel.contains('+') {
                continue;
            }
            if matches_simple(sel, tag, attrs) {
                let spec = specificity(sel);
                for (name, value) in &rule.declarations {
                    matched.push((spec, order, name, value));
                }
            }
        }
    }
    matched.sort_by_key(|(spec, order, _, _)| (*spec, *order));
    matched
        .into_iter()
        .map(|(_, _, name, value)| (name, value))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_rules_and_comments() {
        let sheet = parse("/* nota */ body { color: #fff; font-size: 14px; } h1, h2 { margin: 0; }");
        assert_eq!(sheet.rules.len(), 2);
        assert_eq!(sheet.rules[0].selectors, vec!["body"]);
        assert_eq!(sheet.rules[0].declarations[0], ("color".into(), "#fff".into()));
        assert_eq!(sheet.rules[1].selectors, vec!["h1", "h2"]);
    }

    #[test]
    fn keeps_strings_and_functions() {
        let sheet = parse("a { content: \"a; b\"; background: url(data:image/png;base64,AAA); }");
        assert_eq!(sheet.rules[0].declarations.len(), 2);
        assert_eq!(sheet.rules[0].declarations[0].1, "\"a; b\"");
    }

    #[test]
    fn skips_at_rules() {
        let sheet = parse("@media screen { p { color: red; } } p { color: blue; }");
        assert_eq!(sheet.rules.len(), 1);
        assert_eq!(sheet.rules[0].declarations[0].1, "blue");
    }

    #[test]
    fn matches_compound_selectors() {
        let mut attrs = HashMap::new();
        attrs.insert("id".into(), "main".into());
        attrs.insert("class".into(), "card ativo".into());
        assert!(matches_simple("div.card#main", "div", &attrs));
        assert!(!matches_simple("span.card", "div", &attrs));
        assert!(!matches_simple("div.outro", "div", &attrs));
        assert!(matches_simple("[data-x=1]", "div", &attrs) == false);
    }

    #[test]
    fn cascade_respects_specificity() {
        let sheet = parse("p { color: blue; } .x { color: green; } #a { color: red; }");
        let mut attrs = HashMap::new();
        attrs.insert("class".into(), "x".into());
        attrs.insert("id".into(), "a".into());
        let colors: Vec<_> = cascade(&sheet, "p", &attrs)
            .into_iter()
            .filter(|(k, _)| *k == "color")
            .map(|(_, v)| v)
            .collect();
        assert_eq!(colors, vec!["blue", "green", "red"]);
        assert_eq!(specificity("#a"), (1, 0, 0));
        assert_eq!(specificity(".x"), (0, 1, 0));
    }
}
