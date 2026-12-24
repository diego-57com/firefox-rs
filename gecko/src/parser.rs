//! Fase 2: tokenizer HTML5 + construção de árvore DOM (subconjunto crescente).
//!
//! Objetivo de longo prazo: passar os testes html5lib-tests de tree construction.
//! Por agora cobre: elementos, atributos, entidades, comentários, doctype,
//! elementos void, fecho implícito de tags, texto raw (`script`/`style`/`title`)
//! e criação implícita de `html`/`head`/`body`.

use std::collections::HashMap;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Node {
    Document(Vec<Node>),
    Element {
        tag: String,
        attrs: HashMap<String, String>,
        children: Vec<Node>,
    },
    Text(String),
    Comment(String),
}

#[allow(dead_code)]
impl Node {
    pub fn tag(&self) -> Option<&str> {
        match self {
            Node::Element { tag, .. } => Some(tag.as_str()),
            _ => None,
        }
    }

    pub fn children(&self) -> &[Node] {
        match self {
            Node::Document(children) | Node::Element { children, .. } => children,
            _ => &[],
        }
    }

    pub fn attr(&self, name: &str) -> Option<&str> {
        match self {
            Node::Element { attrs, .. } => attrs.get(name).map(String::as_str),
            _ => None,
        }
    }

    /// Concatena todo o texto descendente (equivalente a `textContent`).
    pub fn text_content(&self) -> String {
        let mut out = String::new();
        self.collect_text(&mut out);
        out
    }

    fn collect_text(&self, out: &mut String) {
        match self {
            Node::Text(t) => out.push_str(t),
            Node::Document(children) | Node::Element { children, .. } => {
                for child in children {
                    child.collect_text(out);
                }
            }
            Node::Comment(_) => {}
        }
    }

    /// Serializa de volta para HTML (útil para inspeção e testes).
    pub fn serialize(&self, out: &mut String) {
        match self {
            Node::Document(children) => {
                for child in children {
                    child.serialize(out);
                }
            }
            Node::Element {
                tag,
                attrs,
                children,
            } => {
                out.push('<');
                out.push_str(tag);
                let mut sorted: Vec<_> = attrs.iter().collect();
                sorted.sort_by_key(|(k, _)| *k);
                for (k, v) in sorted {
                    out.push(' ');
                    out.push_str(k);
                    out.push_str("=\"");
                    out.push_str(&escape_attr(v));
                    out.push('"');
                }
                out.push('>');
                if is_void(tag) {
                    return;
                }
                for child in children {
                    child.serialize(out);
                }
                out.push_str("</");
                out.push_str(tag);
                out.push('>');
            }
            Node::Text(t) => out.push_str(&escape_text(t)),
            Node::Comment(c) => {
                out.push_str("<!--");
                out.push_str(c);
                out.push_str("-->");
            }
        }
    }
}

fn escape_attr(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('<', "&lt;")
}

fn escape_text(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn is_void(tag: &str) -> bool {
    matches!(
        tag,
        "area"
            | "base"
            | "br"
            | "col"
            | "embed"
            | "hr"
            | "img"
            | "input"
            | "link"
            | "meta"
            | "param"
            | "source"
            | "track"
            | "wbr"
    )
}

fn is_raw_text(tag: &str) -> bool {
    matches!(
        tag,
        "script" | "style" | "title" | "textarea" | "xmp" | "noembed"
    )
}

fn is_head_tag(tag: &str) -> bool {
    matches!(
        tag,
        "base"
            | "basefont"
            | "bgsound"
            | "link"
            | "meta"
            | "noframes"
            | "script"
            | "style"
            | "template"
            | "title"
    )
}

#[derive(Debug)]
enum Token {
    Doctype,
    StartTag {
        name: String,
        attrs: Vec<(String, String)>,
        self_closing: bool,
    },
    EndTag {
        name: String,
    },
    Text(String),
    Comment(String),
}

fn is_name_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | ':' | '.')
}

fn decode_entities(input: &str) -> String {
    let chars: Vec<char> = input.chars().collect();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;
    while i < chars.len() {
        if chars[i] != '&' {
            out.push(chars[i]);
            i += 1;
            continue;
        }
        let mut j = i + 1;
        while j < chars.len() && chars[j] != ';' && j - i < 12 {
            j += 1;
        }
        if j >= chars.len() || chars[j] != ';' {
            out.push('&');
            i += 1;
            continue;
        }
        let entity: String = chars[i + 1..j].iter().collect();
        let replacement = if let Some(hex) = entity
            .strip_prefix("#x")
            .or_else(|| entity.strip_prefix("#X"))
        {
            u32::from_str_radix(hex, 16).ok().and_then(char::from_u32)
        } else if let Some(dec) = entity.strip_prefix('#') {
            dec.parse::<u32>().ok().and_then(char::from_u32)
        } else {
            match entity.as_str() {
                "amp" => Some('&'),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "quot" => Some('"'),
                "apos" => Some('\''),
                "nbsp" => Some('\u{00A0}'),
                _ => None,
            }
        };
        if let Some(ch) = replacement {
            out.push(ch);
            i = j + 1;
        } else {
            out.push('&');
            i += 1;
        }
    }
    out
}

fn starts_with_at(chars: &[char], pos: usize, needle: &str) -> bool {
    let n: Vec<char> = needle.chars().collect();
    chars.len() >= pos + n.len() && chars[pos..pos + n.len()] == n[..]
}

fn tokenize(input: &str) -> Vec<Token> {
    let chars: Vec<char> = input.chars().collect();
    let mut tokens = Vec::new();
    let mut i = 0;
    let mut raw_tag: Option<String> = None;

    while i < chars.len() {
        // Texto raw: tudo até `</tag` é texto literal.
        if let Some(tag) = &raw_tag {
            let close = format!("</{}", tag);
            if starts_with_at(&chars, i, &close) {
                raw_tag = None;
                continue;
            }
            let mut text = String::new();
            while i < chars.len() && !starts_with_at(&chars, i, &close) {
                text.push(chars[i]);
                i += 1;
            }
            if !text.is_empty() {
                tokens.push(Token::Text(text));
            }
            continue;
        }

        if chars[i] != '<' {
            let mut text = String::new();
            while i < chars.len() && chars[i] != '<' {
                text.push(chars[i]);
                i += 1;
            }
            tokens.push(Token::Text(decode_entities(&text)));
            continue;
        }

        if starts_with_at(&chars, i, "<!--") {
            i += 4;
            let mut comment = String::new();
            while i + 2 < chars.len() && !starts_with_at(&chars, i, "-->") {
                comment.push(chars[i]);
                i += 1;
            }
            i = (i + 3).min(chars.len());
            tokens.push(Token::Comment(comment));
            continue;
        }

        if starts_with_at(&chars, i, "<!") || starts_with_at(&chars, i, "<?") {
            while i < chars.len() && chars[i] != '>' {
                i += 1;
            }
            if i < chars.len() {
                i += 1;
            }
            tokens.push(Token::Doctype);
            continue;
        }

        let is_end = starts_with_at(&chars, i, "</");
        i += if is_end { 2 } else { 1 };

        let mut name = String::new();
        while i < chars.len() && is_name_char(chars[i]) {
            name.push(chars[i].to_ascii_lowercase());
            i += 1;
        }
        if name.is_empty() {
            // '<' literal
            continue;
        }

        if is_end {
            while i < chars.len() && chars[i] != '>' {
                i += 1;
            }
            if i < chars.len() {
                i += 1;
            }
            tokens.push(Token::EndTag { name });
            continue;
        }

        let mut attrs: Vec<(String, String)> = Vec::new();
        let mut self_closing = false;
        loop {
            while i < chars.len() && chars[i].is_whitespace() {
                i += 1;
            }
            if i >= chars.len() {
                break;
            }
            if chars[i] == '>' {
                i += 1;
                break;
            }
            if chars[i] == '/' {
                self_closing = true;
                i += 1;
                if i < chars.len() && chars[i] == '>' {
                    i += 1;
                    break;
                }
                continue;
            }
            let mut attr_name = String::new();
            while i < chars.len()
                && is_name_char(chars[i])
                && chars[i] != '='
                && !chars[i].is_whitespace()
                && chars[i] != '>'
                && chars[i] != '/'
            {
                attr_name.push(chars[i].to_ascii_lowercase());
                i += 1;
            }
            if attr_name.is_empty() {
                i += 1;
                continue;
            }
            while i < chars.len() && chars[i].is_whitespace() {
                i += 1;
            }
            let mut value = String::new();
            if i < chars.len() && chars[i] == '=' {
                i += 1;
                while i < chars.len() && chars[i].is_whitespace() {
                    i += 1;
                }
                if i < chars.len() && (chars[i] == '"' || chars[i] == '\'') {
                    let quote = chars[i];
                    i += 1;
                    while i < chars.len() && chars[i] != quote {
                        value.push(chars[i]);
                        i += 1;
                    }
                    if i < chars.len() {
                        i += 1;
                    }
                } else {
                    while i < chars.len()
                        && !chars[i].is_whitespace()
                        && chars[i] != '>'
                        && chars[i] != '/'
                    {
                        value.push(chars[i]);
                        i += 1;
                    }
                }
            }
            if !attrs.iter().any(|(k, _)| k == &attr_name) {
                attrs.push((attr_name, decode_entities(&value)));
            }
        }

        if is_raw_text(&name) && !self_closing {
            raw_tag = Some(name.clone());
        }
        tokens.push(Token::StartTag {
            name,
            attrs,
            self_closing,
        });
    }

    tokens
}

struct OpenElement {
    tag: String,
    attrs: HashMap<String, String>,
    children: Vec<Node>,
}

impl OpenElement {
    fn new(tag: &str) -> Self {
        Self {
            tag: tag.to_string(),
            attrs: HashMap::new(),
            children: Vec::new(),
        }
    }
}

fn pop_into_parent(open: &mut Vec<OpenElement>) {
    let finished = open.pop().unwrap();
    let node = Node::Element {
        tag: finished.tag,
        attrs: finished.attrs,
        children: finished.children,
    };
    open.last_mut().unwrap().children.push(node);
}

fn close_head(open: &mut Vec<OpenElement>) {
    while open.len() > 1 && open.last().unwrap().tag != "head" {
        pop_into_parent(open);
    }
    if open.last().map(|e| e.tag.as_str()) == Some("head") {
        pop_into_parent(open);
    }
}

fn append_text(open: &mut [OpenElement], text: String) {
    if text.is_empty() {
        return;
    }
    open.last_mut().unwrap().children.push(Node::Text(text));
}

/// Faz o parse de um documento HTML e devolve a raiz `Document`.
pub fn parse(html: &str) -> Node {
    let html = html.strip_prefix('\u{FEFF}').unwrap_or(html);
    let tokens = tokenize(html);
    let mut open: Vec<OpenElement> = vec![OpenElement::new("html")];
    let mut body_opened = false;

    for token in tokens {
        match token {
            Token::Doctype => {}
            Token::Comment(c) => {
                open.last_mut().unwrap().children.push(Node::Comment(c));
            }
            Token::Text(text) => {
                if open.len() == 1 && text.trim().is_empty() {
                    continue;
                }
                if !body_opened && open.len() == 1 && text.trim().is_empty() {
                    continue;
                }
                if open.last().unwrap().tag == "head" && text.trim().is_empty() {
                    continue;
                }
                append_text(&mut open, text);
            }
            Token::StartTag {
                name,
                attrs,
                self_closing,
            } => {
                let attrs: HashMap<String, String> = attrs.into_iter().collect();

                if name == "html" {
                    open[0].attrs.extend(attrs);
                    continue;
                }

                if name == "head" {
                    if !body_opened {
                        if open.last().unwrap().tag != "head" {
                            open.push(OpenElement::new("head"));
                        }
                        open.last_mut().unwrap().attrs.extend(attrs);
                    }
                    continue;
                }

                if name == "body" {
                    close_head(&mut open);
                    if open.len() == 1 {
                        open.push(OpenElement::new("body"));
                    }
                    open.last_mut().unwrap().attrs.extend(attrs);
                    body_opened = true;
                    continue;
                }

                if is_head_tag(&name) && !body_opened {
                    if open.last().unwrap().tag != "head" {
                        open.push(OpenElement::new("head"));
                    }
                } else {
                    if open.last().unwrap().tag == "head" {
                        close_head(&mut open);
                    }
                    if !body_opened {
                        open.push(OpenElement::new("body"));
                        body_opened = true;
                    }
                }

                // Fecho implícito de `<p>` antes de certos blocos.
                if matches!(
                    name.as_str(),
                    "div" | "p" | "section" | "article" | "ul" | "ol" | "h1" | "h2" | "h3"
                ) && open.last().unwrap().tag == "p"
                {
                    pop_into_parent(&mut open);
                }

                open.push(OpenElement {
                    tag: name.clone(),
                    attrs,
                    children: Vec::new(),
                });
                if self_closing || is_void(&name) {
                    pop_into_parent(&mut open);
                }
            }
            Token::EndTag { name } => {
                if matches!(name.as_str(), "html" | "body") {
                    // Não fechamos a raiz implícita durante o parse.
                    continue;
                }
                if name == "head" {
                    close_head(&mut open);
                    continue;
                }
                if let Some(pos) = open.iter().rposition(|e| e.tag == name) {
                    while open.len() > pos {
                        pop_into_parent(&mut open);
                    }
                }
            }
        }
    }

    while open.len() > 1 {
        pop_into_parent(&mut open);
    }
    Node::Document(open.pop().unwrap().children)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn find<'a>(node: &'a Node, tag: &str) -> Option<&'a Node> {
        if node.tag() == Some(tag) {
            return Some(node);
        }
        for child in node.children() {
            if let Some(found) = find(child, tag) {
                return Some(found);
            }
        }
        None
    }

    #[test]
    fn implicit_structure_and_text() {
        let doc = parse("<!doctype html><p>Olá <b>mundo</b></p>");
        let body = find(&doc, "body").expect("body implícito");
        let p = find(body, "p").expect("p");
        assert_eq!(p.text_content(), "Olá mundo");
        assert_eq!(find(p, "b").unwrap().text_content(), "mundo");
    }

    #[test]
    fn attributes_and_entities() {
        let doc =
            parse(r#"<a href="https://x.pt/?a=1&amp;b=2" title='Olá &quot;mundo&quot;'>link</a>"#);
        let a = find(&doc, "a").unwrap();
        assert_eq!(a.attr("href"), Some("https://x.pt/?a=1&b=2"));
        assert_eq!(a.attr("title"), Some("Olá \"mundo\""));
    }

    #[test]
    fn void_elements() {
        let doc = parse("<div><br><img src='a.png'><input disabled></div>");
        let div = find(&doc, "div").unwrap();
        assert_eq!(div.children().len(), 3);
        assert_eq!(div.children()[0].tag(), Some("br"));
        assert_eq!(div.children()[1].attr("src"), Some("a.png"));
        assert_eq!(div.children()[2].attr("disabled"), Some(""));
    }

    #[test]
    fn raw_script_is_not_parsed() {
        let doc = parse("<script>if (a < b && c > 0) { console.log('</div>'); }</script><p>ok</p>");
        let script = find(&doc, "script").unwrap();
        assert!(script.text_content().contains("a < b"));
        assert!(script.children().iter().all(|n| matches!(n, Node::Text(_))));
        assert_eq!(find(&doc, "p").unwrap().text_content(), "ok");
    }

    #[test]
    fn comments_and_implicit_p_close() {
        let doc = parse("<!-- nota --><p>um<p>dois");
        let body = find(&doc, "body").unwrap();
        assert_eq!(
            body.children()
                .iter()
                .filter(|n| n.tag() == Some("p"))
                .count(),
            2
        );
    }

    #[test]
    fn body_is_implicit_after_head() {
        let doc = parse("<head><title>T</title></head><p>corpo</p>");
        let body = find(&doc, "body").expect("body implícito após head");
        assert_eq!(find(body, "p").unwrap().text_content(), "corpo");
        assert_eq!(find(&doc, "title").unwrap().text_content(), "T");
    }

    #[test]
    fn numeric_entities() {
        let doc = parse("<p>&#65;&#x42;&#x1F600;</p>");
        assert_eq!(find(&doc, "p").unwrap().text_content(), "AB😀");
    }
}
