//! Fase 2: tokenizer HTML5 + construção de árvore DOM (subconjunto crescente).
//!
//! Objetivo de longo prazo: passar os testes html5lib-tests de tree construction.
//! Por agora cobre: elementos, atributos, entidades, comentários, doctype,
//! elementos void, fecho implícito de tags, texto raw (`script`/`style`/`title`)
//! e criação implícita de `html`/`head`/`body`.

use std::collections::HashMap;

use crate::entities;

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

fn is_raw_text(tag: &str) -> bool {
    matches!(
        tag,
        "script"
            | "style"
            | "title"
            | "textarea"
            | "xmp"
            | "noembed"
            | "plaintext"
            | "iframe"
            | "noframes"
    )
}

#[derive(Debug)]
pub(crate) enum Token {
    /// `true` quando é um `<!doctype html>` simples (modo sem quirks).
    Doctype(bool),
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

/// Remapeamento WHATWG de referências numéricas (0x80..=0x9F → Windows-1252).
fn numeric_char_ref(cp: u32) -> char {
    const C1: [u32; 32] = [
        0x20AC, 0x0081, 0x201A, 0x0192, 0x201E, 0x2026, 0x2020, 0x2021, 0x02C6, 0x2030, 0x0160,
        0x2039, 0x0152, 0x008D, 0x017D, 0x008F, 0x0090, 0x2018, 0x2019, 0x201C, 0x201D, 0x2022,
        0x2013, 0x2014, 0x02DC, 0x2122, 0x0161, 0x203A, 0x0153, 0x009D, 0x017E, 0x0178,
    ];
    let cp = match cp {
        0 => 0xFFFD,
        0x80..=0x9F => C1[(cp - 0x80) as usize],
        cp if cp > 0x10FFFF || (0xD800..=0xDFFF).contains(&cp) => 0xFFFD,
        cp => cp,
    };
    char::from_u32(cp).unwrap_or('\u{FFFD}')
}

/// Decodifica referências de caracteres HTML5 (WHATWG), em texto ou atributo.
fn decode_entities(input: &str, in_attr: bool) -> String {
    let mut out = String::with_capacity(input.len());
    let mut i = 0;
    while i < input.len() {
        let rest = &input[i..];
        if !rest.starts_with('&') {
            let ch = rest.chars().next().unwrap_or('&');
            out.push(ch);
            i += ch.len_utf8();
            continue;
        }
        let after = &rest[1..];
        // Referência numérica: &#...; ou &#x...; (o `;` é opcional).
        if let Some(num_rest) = after.strip_prefix('#') {
            let (hex, digits) = if let Some(h) = num_rest
                .strip_prefix('x')
                .or_else(|| num_rest.strip_prefix('X'))
            {
                (true, h)
            } else {
                (false, num_rest)
            };
            let end = digits
                .find(|c: char| {
                    if hex {
                        !c.is_ascii_hexdigit()
                    } else {
                        !c.is_ascii_digit()
                    }
                })
                .unwrap_or(digits.len());
            if end > 0 {
                let val = &digits[..end];
                let cp = if hex {
                    u32::from_str_radix(val, 16).unwrap_or(0x110000)
                } else {
                    val.parse::<u32>().unwrap_or(0x110000)
                };
                out.push(numeric_char_ref(cp));
                let mut next = end;
                if digits[end..].starts_with(';') {
                    next += 1;
                }
                i += 2 + usize::from(hex) + next;
                continue;
            }
        }
        // Referência nomeada: maior correspondência possível na tabela WHATWG.
        let max = entities::MAX_ENTITY_LEN.min(after.len());
        let mut matched: Option<(usize, &'static str)> = None;
        for len in (1..=max).rev() {
            if after.is_char_boundary(len)
                && let Some(repl) = entities::named_entity(&after[..len])
            {
                matched = Some((len, repl));
                break;
            }
        }
        if let Some((len, repl)) = matched {
            let semi = after[..len].ends_with(';');
            let following = after[len..].chars().next();
            // Em atributos, entidades legadas sem `;` não são decodificadas se
            // seguidas de `=` ou de um caractere alfanumérico ASCII.
            if in_attr && !semi && following.is_some_and(|c| c == '=' || c.is_ascii_alphanumeric())
            {
                out.push('&');
                i += 1;
                continue;
            }
            out.push_str(repl);
            i += 1 + len;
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

/// Fim válido de um elemento raw text: `</tag` seguido de whitespace, `/` ou `>`.
fn raw_close_at(chars: &[char], pos: usize, tag: &str) -> bool {
    let prefix = format!("</{tag}");
    if chars.len() < pos + prefix.len()
        || !chars[pos..pos + prefix.len()]
            .iter()
            .zip(prefix.chars())
            .all(|(a, b)| a.eq_ignore_ascii_case(&b))
    {
        return false;
    }
    match chars.get(pos + 2 + tag.len()) {
        None => false,
        Some(c) => c.is_whitespace() || *c == '/' || *c == '>',
    }
}

fn starts_with_at_ci(chars: &[char], pos: usize, needle: &str) -> bool {
    let n: Vec<char> = needle.chars().collect();
    chars.len() >= pos + n.len()
        && chars[pos..pos + n.len()]
            .iter()
            .zip(n)
            .all(|(a, b)| a.eq_ignore_ascii_case(&b))
}

/// Estados `script data`, `script data escaped` e `script data double escaped`.
fn tokenize_script(chars: &[char], i: &mut usize, tokens: &mut Vec<Token>) {
    #[derive(Clone, Copy, PartialEq, Eq)]
    enum St {
        Data,
        Escaped,
        DoubleEscaped,
    }
    let mut st = St::Data;
    let mut text = String::new();
    while *i < chars.len() {
        match st {
            St::Data => {
                if starts_with_at(chars, *i, "<!--") {
                    text.push_str("<!--");
                    *i += 4;
                    st = St::Escaped;
                } else if raw_close_at(chars, *i, "script") {
                    if !text.is_empty() {
                        tokens.push(Token::Text(
                            std::mem::take(&mut text).replace('\0', "\u{FFFD}"),
                        ));
                    }
                    *i += 2 + "script".len();
                    consume_end_tag_attrs(chars, i);
                    tokens.push(Token::EndTag {
                        name: "script".into(),
                    });
                    return;
                } else {
                    text.push(chars[*i]);
                    *i += 1;
                }
            }
            St::Escaped => {
                if starts_with_at(chars, *i, "-->") {
                    text.push_str("-->");
                    *i += 3;
                    st = St::Data;
                } else if starts_with_at_ci(chars, *i, "<script")
                    && matches!(chars.get(*i + 7), Some(c) if c.is_whitespace() || *c == '/' || *c == '>')
                {
                    text.push_str(&chars[*i..*i + 7].iter().collect::<String>());
                    *i += 7;
                    st = St::DoubleEscaped;
                } else if raw_close_at(chars, *i, "script") {
                    if !text.is_empty() {
                        tokens.push(Token::Text(
                            std::mem::take(&mut text).replace('\0', "\u{FFFD}"),
                        ));
                    }
                    *i += 2 + "script".len();
                    consume_end_tag_attrs(chars, i);
                    tokens.push(Token::EndTag {
                        name: "script".into(),
                    });
                    return;
                } else {
                    text.push(chars[*i]);
                    *i += 1;
                }
            }
            St::DoubleEscaped => {
                if starts_with_at(chars, *i, "-->") {
                    text.push_str("-->");
                    *i += 3;
                    st = St::Escaped;
                } else if raw_close_at(chars, *i, "script") {
                    text.push_str(&chars[*i..*i + 8].iter().collect::<String>());
                    *i += 8;
                    st = St::Escaped;
                } else {
                    text.push(chars[*i]);
                    *i += 1;
                }
            }
        }
    }
    if !text.is_empty() {
        tokens.push(Token::Text(text.replace('\0', "\u{FFFD}")));
    }
}

fn consume_end_tag_attrs(chars: &[char], i: &mut usize) {
    let mut quote: Option<char> = None;
    while *i < chars.len() {
        match (quote, chars[*i]) {
            (Some(q), c) if c == q => quote = None,
            (None, '"') | (None, '\'') => quote = Some(chars[*i]),
            (None, '>') => {
                *i += 1;
                break;
            }
            _ => {}
        }
        *i += 1;
    }
}

pub(crate) fn tokenize(input: &str) -> Vec<Token> {
    let chars: Vec<char> = input.chars().collect();
    let mut tokens = Vec::new();
    let mut i = 0;
    let mut raw_tag: Option<String> = None;

    while i < chars.len() {
        // Texto raw: tudo até `</tag` é texto literal.
        if let Some(tag) = &raw_tag {
            let tag = tag.clone();
            if tag == "script" {
                raw_tag = None;
                tokenize_script(&chars, &mut i, &mut tokens);
                continue;
            }
            if tag == "plaintext" {
                raw_tag = None;
                let rest: String = chars[i..].iter().collect();
                tokens.push(Token::Text(rest.replace('\0', "\u{FFFD}")));
                i = chars.len();
                continue;
            }
            if raw_close_at(&chars, i, &tag) {
                raw_tag = None;
                continue;
            }
            let mut text = String::new();
            while i < chars.len() && !raw_close_at(&chars, i, &tag) {
                text.push(chars[i]);
                i += 1;
            }
            if !text.is_empty() {
                let text = text.replace('\0', "\u{FFFD}");
                let text = if matches!(tag.as_str(), "title" | "textarea") {
                    decode_entities(&text, false)
                } else {
                    text
                };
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
            tokens.push(Token::Text(decode_entities(&text, false)));
            continue;
        }

        if starts_with_at(&chars, i, "<!--") {
            i += 4;
            // Abrupt-closing-of-empty-comment: `<!-->` e `<!--->`.
            if i < chars.len() && chars[i] == '>' {
                i += 1;
                tokens.push(Token::Comment(String::new()));
                continue;
            }
            if i + 1 < chars.len() && chars[i] == '-' && chars[i + 1] == '>' {
                i += 2;
                tokens.push(Token::Comment(String::new()));
                continue;
            }
            let mut comment = String::new();
            loop {
                if starts_with_at(&chars, i, "-->") || starts_with_at(&chars, i, "--!>") {
                    break;
                }
                if i >= chars.len() {
                    break;
                }
                comment.push(chars[i]);
                i += 1;
            }
            let skip = if starts_with_at(&chars, i, "--!>") {
                4
            } else {
                3
            };
            i = (i + skip).min(chars.len());
            tokens.push(Token::Comment(comment.replace('\0', "\u{FFFD}")));
            continue;
        }

        // CDATA fora de contexto estrangeiro é um comentário "bogus" WHATWG.
        if starts_with_at(&chars, i, "<![CDATA[") {
            i += 9;
            let mut content = String::from("[CDATA[");
            while i < chars.len() && chars[i] != '>' {
                content.push(chars[i]);
                i += 1;
            }
            if i < chars.len() {
                i += 1;
            }
            tokens.push(Token::Comment(content));
            continue;
        }

        if starts_with_at(&chars, i, "<!")
            && !starts_with_at(&chars, i, "<!--")
            && !starts_with_at(&chars, i, "<![CDATA[")
            && i + 9 <= chars.len()
            && chars[i + 2..i + 9]
                .iter()
                .map(|c| c.to_ascii_lowercase())
                .eq("doctype".chars())
        {
            let start = i + 2;
            while i < chars.len() && chars[i] != '>' {
                i += 1;
            }
            let raw: String = chars[start..i].iter().collect();
            let html5 = raw
                .trim()
                .strip_prefix("doctype")
                .or_else(|| {
                    raw.trim()
                        .get(..7)
                        .filter(|p| p.eq_ignore_ascii_case("doctype"))
                        .map(|_| raw.trim().get(7..).unwrap_or(""))
                })
                .is_some_and(|rest| rest.trim().eq_ignore_ascii_case("html"));
            if i < chars.len() {
                i += 1;
            }
            tokens.push(Token::Doctype(html5));
            continue;
        }

        // Comentário bogus WHATWG (`<?...>`, `<!...>` mal formado).
        if starts_with_at(&chars, i, "<!") || starts_with_at(&chars, i, "<?") {
            let is_pi = starts_with_at(&chars, i, "<?");
            let mut data = String::new();
            i += if is_pi { 1 } else { 2 };
            while i < chars.len() && chars[i] != '>' {
                data.push(chars[i]);
                i += 1;
            }
            if i < chars.len() {
                i += 1;
                tokens.push(Token::Comment(data.replace('\0', "\u{FFFD}")));
            } else if is_pi
                && (data == "?" || data.chars().nth(1).is_some_and(|c| c.is_ascii_alphabetic()))
            {
                // `<?nome` truncado no EOF: a spec descarta a instrução de
                // processamento incompleta em vez de a tornar comentário.
            } else {
                tokens.push(Token::Comment(data.replace('\0', "\u{FFFD}")));
            }
            continue;
        }

        let is_end = starts_with_at(&chars, i, "</");
        if !is_end && !chars.get(i + 1).is_some_and(|c| c.is_ascii_alphabetic()) {
            // `<` seguido de algo que não inicia uma tag é texto literal.
            tokens.push(Token::Text("<".to_string()));
            i += 1;
            continue;
        }
        i += if is_end { 2 } else { 1 };

        let mut name = String::new();
        // Estado "tag name": tudo exceto espaço, `/` e `>` faz parte do nome
        // (incluindo `<`, aspas e `\`).
        while i < chars.len()
            && !chars[i].is_whitespace()
            && chars[i] != '/'
            && chars[i] != '>'
            && chars[i] != '\0'
        {
            name.push(chars[i].to_ascii_lowercase());
            i += 1;
        }
        if name.is_empty() {
            if is_end {
                if i < chars.len() && chars[i] == '>' {
                    i += 1; // `</>` é ignorado
                } else {
                    tokens.push(Token::Text("</".to_string()));
                }
            } else {
                tokens.push(Token::Text("<".to_string()));
            }
            continue;
        }

        if is_end {
            // Atributos de end tag (ex.: `</script foo=">" dd>`) podem conter `>` entre aspas.
            let mut quote: Option<char> = None;
            let mut complete = false;
            while i < chars.len() {
                if let Some(q) = quote {
                    if chars[i] == q {
                        quote = None;
                    }
                } else if chars[i] == '"' || chars[i] == '\'' {
                    quote = Some(chars[i]);
                } else if chars[i] == '>' {
                    i += 1;
                    complete = true;
                    break;
                }
                i += 1;
            }
            if complete {
                tokens.push(Token::EndTag { name });
            }
            continue;
        }

        let mut attrs: Vec<(String, String)> = Vec::new();
        let mut self_closing = false;
        let mut complete = false;
        loop {
            while i < chars.len() && chars[i].is_whitespace() {
                i += 1;
            }
            if i >= chars.len() {
                break;
            }
            if chars[i] == '>' {
                i += 1;
                complete = true;
                break;
            }
            if chars[i] == '/' {
                self_closing = true;
                i += 1;
                if i < chars.len() && chars[i] == '>' {
                    i += 1;
                    complete = true;
                    break;
                }
                continue;
            }
            // Estado "attribute name": aceita aspas, `<`, `\`, etc. (parse
            // errors na spec, mas fazem parte do nome do atributo).
            let mut attr_name = String::new();
            while i < chars.len()
                && chars[i] != '='
                && !chars[i].is_whitespace()
                && chars[i] != '>'
                && chars[i] != '/'
                && chars[i] != '\0'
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
                    while i < chars.len() && !chars[i].is_whitespace() && chars[i] != '>' {
                        value.push(chars[i]);
                        i += 1;
                    }
                }
            }
            if !attrs.iter().any(|(k, _)| k == &attr_name) {
                attrs.push((attr_name, decode_entities(&value, true)));
            }
        }

        if complete {
            if is_raw_text(&name) && !self_closing {
                raw_tag = Some(name.clone());
            }
            tokens.push(Token::StartTag {
                name,
                attrs,
                self_closing,
            });
        }
    }

    tokens
}

pub fn parse(html: &str) -> Node {
    let html = html.strip_prefix('\u{FEFF}').unwrap_or(html);
    crate::tree::build(tokenize(html))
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

    #[test]
    fn whatwg_named_entities_and_legacy_attributes() {
        // 2231 entidades WHATWG, incluindo correspondência mais longa e non-BMP.
        let doc = parse("<p>&NotEqualTilde; &copy; &amp</p>");
        assert_eq!(
            find(&doc, "p").unwrap().text_content(),
            "\u{2242}\u{0338} © &"
        );
        // Em atributos, entidade legada sem `;` seguida de `=` ou alfanumérico não decodifica.
        let doc = parse("<a href='?a=1&copy=2&notit&not'>x</a>");
        assert_eq!(
            find(&doc, "a").unwrap().attr("href"),
            Some("?a=1&copy=2&notit¬")
        );
    }

    #[test]
    fn quirks_mode_table_and_implicit_head_at_eof() {
        // Sem doctype (quirks mode) a tabela não fecha o <p>.
        let doc = parse("<p><table></table>");
        let p = find(&doc, "p").unwrap();
        assert!(find(p, "table").is_some());
        // Com <!doctype html> (no-quirks) a tabela fecha o <p>.
        let doc = parse("<!doctype html><p><table></table>");
        let p = find(&doc, "p").unwrap();
        assert!(find(p, "table").is_none());
        // EOF antes do <head> cria <head> e <body> implícitos e irmãos.
        let doc = parse("<html>");
        let mut s = String::new();
        doc.serialize(&mut s);
        assert_eq!(s, "<head></head><body></body>");
    }

    #[test]
    fn ruby_frameset_select_and_selectedcontent() {
        // <rt> fecha <rt> mas não fecha <rtc> (spec atual de ruby).
        let doc = parse("<ruby>a<rtc>b<rt>c</ruby>");
        let rtc = find(&doc, "rtc").unwrap();
        assert!(find(rtc, "rt").is_some());

        // <frameset> substitui o <body> quando frameset-ok ainda está ativo.
        let doc = parse("<input type=\"hidden\"><frameset></frameset>");
        assert!(find(&doc, "body").is_none());
        assert!(find(&doc, "frameset").is_some());

        // <selectedcontent> espelha o conteúdo da opção selecionada.
        let doc =
            parse("<select><button><selectedcontent></button><option>X<option selected>Y</select>");
        let sc = find(&doc, "selectedcontent").unwrap();
        assert_eq!(sc.text_content(), "Y");
    }
}
