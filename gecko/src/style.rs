//! Fase 3: parser CSS + seletores + cascata + herança (subconjunto crescente).
//!
//! Objetivo de longo prazo: folhas de estilo completas com `@media`,
//! `@keyframes`, valores computados e WPT (Web Platform Tests).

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

/// Elemento simplificado usado para matching de seletores.
#[derive(Debug, Clone, Copy)]
pub struct Element<'a> {
    pub tag: &'a str,
    pub attrs: &'a HashMap<String, String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Combinator {
    /// Primeiro composto do seletor
    Root,
    /// `A B`
    Descendant,
    /// `A > B`
    Child,
    /// `A + B`
    Plus,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Compound {
    pub combinator: Combinator,
    pub selector: String,
}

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
                parens = parens.saturating_sub(1);
                current.push(c);
            }
            ';' if parens == 0 => parts.push(std::mem::take(&mut current)),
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
        while i < chars.len() && chars[i].is_whitespace() {
            i += 1;
        }
        if i >= chars.len() {
            break;
        }

        // At-rules (@media, @import, @keyframes...): ignoradas na Fase 3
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

        let mut prelude = String::new();
        while i < chars.len() && chars[i] != '{' && chars[i] != '}' {
            prelude.push(chars[i]);
            i += 1;
        }
        if i >= chars.len() || chars[i] == '}' {
            i += 1;
            continue;
        }
        i += 1;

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
            .map(|s| s.trim().to_string())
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

/// Decompõe um seletor em compostos + combinadores (da esquerda para a direita).
pub fn parse_selector(selector: &str) -> Vec<Compound> {
    let chars: Vec<char> = selector.chars().collect();
    let mut parts = Vec::new();
    let mut buf = String::new();
    let mut combinator = Combinator::Root;
    let mut i = 0;

    while i < chars.len() {
        let c = chars[i];
        if c.is_whitespace() || c == '>' || c == '+' {
            let next = if c == '>' {
                Combinator::Child
            } else if c == '+' {
                Combinator::Plus
            } else {
                Combinator::Descendant
            };
            if !buf.is_empty() {
                parts.push(Compound {
                    combinator,
                    selector: std::mem::take(&mut buf),
                });
                combinator = next;
            } else if next != Combinator::Descendant {
                combinator = next;
            }
            // Consumir espaços seguintes (mas não '>' ou '+')
            if c.is_whitespace() {
                while i + 1 < chars.len() && chars[i + 1].is_whitespace() {
                    i += 1;
                }
            }
            i += 1;
            continue;
        }
        buf.push(c);
        i += 1;
    }
    if !buf.is_empty() {
        parts.push(Compound {
            combinator,
            selector: buf,
        });
    }
    parts
}

/// Especificidade `(ids, classes/atributos/pseudo, tags)` de um seletor.
pub fn specificity(selector: &str) -> (u32, u32, u32) {
    let mut ids = 0;
    let mut classes = 0;
    let mut tags = 0;
    for part in parse_selector(selector) {
        let mut buf = String::new();
        for c in part.selector.chars() {
            if matches!(c, '#' | '.' | '[' | ':') && !buf.is_empty() {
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
    } else if part.starts_with('.') || part.starts_with('[') || part.starts_with(':') {
        *classes += 1;
    } else if part != "*" {
        *tags += 1;
    }
}

/// Verifica se um composto (ex.: `div.card#main`) corresponde a um elemento.
pub fn matches_simple(selector: &str, tag: &str, attrs: &HashMap<String, String>) -> bool {
    let chars: Vec<char> = selector.chars().collect();
    let mut cursor = 0;
    let mut tag_checked = false;

    while cursor < chars.len() {
        match chars[cursor] {
            '*' => cursor += 1,
            '#' | '.' | '[' | ':' => {
                let kind = chars[cursor];
                cursor += 1;
                let mut name = String::new();
                while cursor < chars.len()
                    && !matches!(chars[cursor], '#' | '.' | '[' | ':')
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
                        if cursor < chars.len() && chars[cursor] == ']' {
                            cursor += 1;
                        }
                    }
                    _ => {}
                }
            }
            _ => {
                let mut name = String::new();
                while cursor < chars.len()
                    && !matches!(chars[cursor], '#' | '.' | '[' | ':')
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

/// Corresponde a um seletor completo ao elemento alvo e aos seus ancestrais.
///
/// `chain` contém do elemento raiz até ao alvo (inclusive).
/// `prev_sibling` é o irmão anterior imediato do alvo, quando existe.
pub fn matches_selector(
    selector: &str,
    chain: &[Element<'_>],
    prev_sibling: Option<Element<'_>>,
) -> bool {
    let parts = parse_selector(selector);
    if parts.is_empty() || chain.is_empty() {
        return false;
    }
    let last = parts.len() - 1;
    let target = chain[chain.len() - 1];
    if !matches_simple(&parts[last].selector, target.tag, target.attrs) {
        return false;
    }

    let mut idx = chain.len() - 1;
    for j in (0..last).rev() {
        let comb = parts[j + 1].combinator;
        let sel = &parts[j].selector;
        match comb {
            Combinator::Child => {
                if idx == 0 {
                    return false;
                }
                idx -= 1;
                let e = chain[idx];
                if !matches_simple(sel, e.tag, e.attrs) {
                    return false;
                }
            }
            Combinator::Descendant => {
                let mut found = None;
                for k in (0..idx).rev() {
                    let e = chain[k];
                    if matches_simple(sel, e.tag, e.attrs) {
                        found = Some(k);
                        break;
                    }
                }
                match found {
                    Some(k) => idx = k,
                    None => return false,
                }
            }
            Combinator::Plus => {
                // Fase 3: `+` suportado para o alvo imediato
                if idx != chain.len() - 1 {
                    return false;
                }
                match prev_sibling {
                    Some(e) => {
                        if !matches_simple(sel, e.tag, e.attrs) {
                            return false;
                        }
                    }
                    None => return false,
                }
            }
            Combinator::Root => return false,
        }
    }
    true
}

/// Propriedades herdadas por defeito.
pub fn is_inherited(property: &str) -> bool {
    matches!(
        property,
        "color"
            | "font-family"
            | "font-size"
            | "font-style"
            | "font-weight"
            | "line-height"
            | "letter-spacing"
            | "text-align"
            | "visibility"
            | "cursor"
    )
}

/// Calcula o mapa de propriedades aplicáveis a um elemento (cascata + herança).
pub fn compute_style(
    sheet: &Stylesheet,
    chain: &[Element<'_>],
    prev_sibling: Option<Element<'_>>,
    parent_style: Option<&HashMap<String, String>>,
) -> HashMap<String, String> {
    let mut computed = HashMap::new();
    if let Some(parent) = parent_style {
        for (k, v) in parent {
            if is_inherited(k) {
                computed.insert(k.clone(), v.clone());
            }
        }
    }

    type Match<'a> = ((u32, u32, u32), usize, &'a str, &'a str);
    let mut matched: Vec<Match<'_>> = Vec::new();
    for (order, rule) in sheet.rules.iter().enumerate() {
        for sel in &rule.selectors {
            if matches_selector(sel, chain, prev_sibling) {
                let spec = specificity(sel);
                for (name, value) in &rule.declarations {
                    matched.push((spec, order, name, value));
                }
            }
        }
    }
    matched.sort_by_key(|(spec, order, _, _)| (*spec, *order));
    for (_, _, name, value) in matched {
        computed.insert(name.to_string(), value.to_string());
    }
    computed
}

#[cfg(test)]
mod tests {
    use super::*;

    fn attrs(pairs: &[(&str, &str)]) -> HashMap<String, String> {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    #[test]
    fn parses_rules_and_comments() {
        let sheet =
            parse("/* nota */ body { color: #fff; font-size: 14px; } h1, h2 { margin: 0; }");
        assert_eq!(sheet.rules.len(), 2);
        assert_eq!(sheet.rules[0].selectors, vec!["body"]);
        assert_eq!(
            sheet.rules[0].declarations[0],
            ("color".into(), "#fff".into())
        );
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
        let a = attrs(&[("id", "main"), ("class", "card ativo")]);
        assert!(matches_simple("div.card#main", "div", &a));
        assert!(!matches_simple("span.card", "div", &a));
        assert!(!matches_simple("div.outro", "div", &a));
        assert!(!matches_simple("[data-x=1]", "div", &a));
        assert!(matches_simple("[data-x]", "div", &attrs(&[("data-x", "")])));
    }

    #[test]
    fn cascade_respects_specificity() {
        let sheet = parse("p { color: blue; } .x { color: green; } #a { color: red; }");
        let a = attrs(&[("class", "x"), ("id", "a")]);
        let style = compute_style(
            &sheet,
            &[Element {
                tag: "p",
                attrs: &a,
            }],
            None,
            None,
        );
        assert_eq!(style.get("color").map(String::as_str), Some("red"));
        assert_eq!(specificity("#a"), (1, 0, 0));
        assert_eq!(specificity(".x"), (0, 1, 0));
    }

    #[test]
    fn descendant_and_child_combinators() {
        let sheet = parse("div p { color: blue; } div > p { font-weight: bold; }");
        let body = attrs(&[]);
        let div = attrs(&[("class", "box")]);
        let p = attrs(&[]);
        let chain = [
            Element {
                tag: "body",
                attrs: &body,
            },
            Element {
                tag: "div",
                attrs: &div,
            },
            Element {
                tag: "p",
                attrs: &p,
            },
        ];
        let style = compute_style(&sheet, &chain, None, None);
        assert_eq!(style.get("color").map(String::as_str), Some("blue"));
        assert_eq!(style.get("font-weight").map(String::as_str), Some("bold"));

        // Aninhamento mais profundo: `div > p` não deve aplicar
        let span = attrs(&[]);
        let deep = [
            Element {
                tag: "body",
                attrs: &body,
            },
            Element {
                tag: "div",
                attrs: &div,
            },
            Element {
                tag: "span",
                attrs: &span,
            },
            Element {
                tag: "p",
                attrs: &p,
            },
        ];
        let style_deep = compute_style(&sheet, &deep, None, None);
        assert_eq!(style_deep.get("color").map(String::as_str), Some("blue"));
        assert!(!style_deep.contains_key("font-weight"));
    }

    #[test]
    fn inheritance_of_color_and_not_of_margin() {
        let sheet = parse("body { color: teal; margin: 8px; }");
        let body_attrs = attrs(&[]);
        let p_attrs = attrs(&[]);
        let parent = compute_style(
            &sheet,
            &[Element {
                tag: "body",
                attrs: &body_attrs,
            }],
            None,
            None,
        );
        let child = compute_style(
            &sheet,
            &[
                Element {
                    tag: "body",
                    attrs: &body_attrs,
                },
                Element {
                    tag: "p",
                    attrs: &p_attrs,
                },
            ],
            None,
            Some(&parent),
        );
        assert_eq!(child.get("color").map(String::as_str), Some("teal"));
        assert!(!child.contains_key("margin"));
    }

    #[test]
    fn adjacent_sibling_combinator() {
        let sheet = parse("h1 + p { margin-top: 0; }");
        let a = attrs(&[]);
        let chain = [
            Element {
                tag: "body",
                attrs: &a,
            },
            Element {
                tag: "p",
                attrs: &a,
            },
        ];
        let h1 = Element {
            tag: "h1",
            attrs: &a,
        };
        let style = compute_style(&sheet, &chain, Some(h1), None);
        assert_eq!(style.get("margin-top").map(String::as_str), Some("0"));
        let style2 = compute_style(&sheet, &chain, None, None);
        assert!(!style2.contains_key("margin-top"));
    }
}
