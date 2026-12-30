//! Fase 2: tokenizer HTML5 + construção de árvore DOM (subconjunto crescente).
//!
//! Objetivo de longo prazo: passar os testes html5lib-tests de tree construction.
//! Por agora cobre: elementos, atributos, entidades, comentários, doctype,
//! elementos void, fecho implícito de tags, texto raw (`script`/`style`/`title`)
//! e criação implícita de `html`/`head`/`body`.

use std::collections::{HashMap, VecDeque};

use crate::entities;

/// Namespace de um elemento DOM (HTML, SVG ou MathML).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Namespace {
    #[default]
    Html,
    Svg,
    MathMl,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Node {
    Document(Vec<Node>),
    Element {
        tag: String,
        attrs: HashMap<String, String>,
        ns: Namespace,
        children: Vec<Node>,
    },
    Text(String),
    Comment(String),
    /// Instrução de processamento (`<?target data?>`), suportada pelo
    /// parser WHATWG atual (`ProcessingInstruction` no DOM).
    ProcessingInstruction {
        target: String,
        data: String,
    },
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
            Node::Comment(_) | Node::ProcessingInstruction { .. } => {}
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
                ns,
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
                if *ns == Namespace::Html && is_void(tag) {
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
            Node::ProcessingInstruction { target, data } => {
                out.push_str("<?");
                out.push_str(target);
                out.push(' ');
                out.push_str(data);
                out.push_str("?>");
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

/// Modo de quirks decidido por um DOCTYPE (spec WHATWG, inserção inicial).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DoctypeMode {
    NoQuirks,
    LimitedQuirks,
    Quirks,
}

/// Espaço ASCII HTML (U+0009, U+000A, U+000C, U+000D, U+0020).
pub(crate) fn is_ascii_whitespace(c: char) -> bool {
    matches!(c, '\t' | '\n' | '\x0c' | '\r' | ' ')
}

#[derive(Debug)]
pub(crate) enum Token {
    Doctype(DoctypeMode),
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
    ProcessingInstruction {
        target: String,
        data: String,
    },
}

/// Estado do tokenizer controlado pelo tree builder (RCDATA/RAWTEXT/script/
/// PLAINTEXT). O tokenizer regressa automaticamente a Data ao reconhecer o
/// end tag correspondente (ou no fim do input).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum TokenizerState {
    Data,
    Rcdata(String),
    Rawtext(String),
    Script,
    Plaintext,
    /// Estado de texto de um fragmento (contexto RCDATA/RAWTEXT/script): não
    /// existe *appropriate end tag token*, pelo que o resto do input é texto.
    FragmentText {
        rcdata: bool,
    },
}

const QUIRKS_PUBLIC_EXACT: [&str; 3] = [
    "-//w3o//dtd w3 html strict 3.0//en//",
    "-/w3c/dtd html 4.0 transitional/en",
    "html",
];

const QUIRKS_PUBLIC_PREFIX: [&str; 55] = [
    "+//silmaril//dtd html pro v0r11 19970101//",
    "-//as//dtd html 3.0 aswedit + extensions//",
    "-//advasoft ltd//dtd html 3.0 aswedit + extensions//",
    "-//ietf//dtd html 2.0 level 1//",
    "-//ietf//dtd html 2.0 level 2//",
    "-//ietf//dtd html 2.0 strict level 1//",
    "-//ietf//dtd html 2.0 strict level 2//",
    "-//ietf//dtd html 2.0 strict//",
    "-//ietf//dtd html 2.0//",
    "-//ietf//dtd html 2.1e//",
    "-//ietf//dtd html 3.0//",
    "-//ietf//dtd html 3.2 final//",
    "-//ietf//dtd html 3.2//",
    "-//ietf//dtd html 3//",
    "-//ietf//dtd html level 0//",
    "-//ietf//dtd html level 1//",
    "-//ietf//dtd html level 2//",
    "-//ietf//dtd html level 3//",
    "-//ietf//dtd html strict level 0//",
    "-//ietf//dtd html strict level 1//",
    "-//ietf//dtd html strict level 2//",
    "-//ietf//dtd html strict level 3//",
    "-//ietf//dtd html strict//",
    "-//ietf//dtd html//",
    "-//metrius//dtd metrius presentational//",
    "-//microsoft//dtd internet explorer 2.0 html strict//",
    "-//microsoft//dtd internet explorer 2.0 html//",
    "-//microsoft//dtd internet explorer 2.0 tables//",
    "-//microsoft//dtd internet explorer 3.0 html strict//",
    "-//microsoft//dtd internet explorer 3.0 html//",
    "-//microsoft//dtd internet explorer 3.0 tables//",
    "-//netscape comm. corp.//dtd html//",
    "-//netscape comm. corp.//dtd strict html//",
    "-//o'reilly and associates//dtd html 2.0//",
    "-//o'reilly and associates//dtd html extended 1.0//",
    "-//o'reilly and associates//dtd html extended relaxed 1.0//",
    "-//sq//dtd html 2.0 hotmetal + extensions//",
    "-//softquad software//dtd hotmetal pro 6.0::19990601::extensions to html 4.0//",
    "-//softquad//dtd hotmetal pro 4.0::19971010::extensions to html 4.0//",
    "-//spyglass//dtd html 2.0 extended//",
    "-//sun microsystems corp.//dtd hotjava html//",
    "-//sun microsystems corp.//dtd hotjava strict html//",
    "-//w3c//dtd html 3 1995-03-24//",
    "-//w3c//dtd html 3.2 draft//",
    "-//w3c//dtd html 3.2 final//",
    "-//w3c//dtd html 3.2//",
    "-//w3c//dtd html 3.2s draft//",
    "-//w3c//dtd html 4.0 frameset//",
    "-//w3c//dtd html 4.0 transitional//",
    "-//w3c//dtd html experimental 19960712//",
    "-//w3c//dtd html experimental 970421//",
    "-//w3c//dtd w3 html//",
    "-//w3o//dtd w3 html 3.0//",
    "-//webtechs//dtd mozilla html 2.0//",
    "-//webtechs//dtd mozilla html//",
];

fn skip_ascii_ws(c: &[char], i: &mut usize) {
    while *i < c.len() && is_ascii_whitespace(c[*i]) {
        *i += 1;
    }
}

fn read_doctype_quoted(c: &[char], i: &mut usize) -> Option<String> {
    skip_ascii_ws(c, i);
    if *i < c.len() && (c[*i] == '"' || c[*i] == '\'') {
        let quote = c[*i];
        *i += 1;
        let mut s = String::new();
        while *i < c.len() && c[*i] != quote {
            s.push(c[*i]);
            *i += 1;
        }
        if *i < c.len() {
            *i += 1;
        }
        Some(s)
    } else {
        None
    }
}

fn starts_with_ci(c: &[char], pos: usize, needle: &str) -> bool {
    needle.chars().enumerate().all(|(k, n)| {
        c.get(pos + k)
            .is_some_and(|ch| ch.to_ascii_lowercase() == n)
    })
}

/// Classifica o DOCTYPE segundo as listas de quirks / limited-quirks da spec.
fn classify_doctype(rest: &[char]) -> DoctypeMode {
    let mut i = 0;
    skip_ascii_ws(rest, &mut i);
    let mut name = String::new();
    while i < rest.len() && !is_ascii_whitespace(rest[i]) {
        name.push(rest[i].to_ascii_lowercase());
        i += 1;
    }
    if name != "html" {
        return DoctypeMode::Quirks;
    }
    skip_ascii_ws(rest, &mut i);
    let mut public_id: Option<String> = None;
    let mut system_id: Option<String> = None;
    if starts_with_ci(rest, i, "public") {
        i += 6;
        let Some(pid) = read_doctype_quoted(rest, &mut i) else {
            return DoctypeMode::Quirks;
        };
        public_id = Some(pid);
        skip_ascii_ws(rest, &mut i);
        if i < rest.len() && (rest[i] == '"' || rest[i] == '\'') {
            let Some(sid) = read_doctype_quoted(rest, &mut i) else {
                return DoctypeMode::Quirks;
            };
            system_id = Some(sid);
            skip_ascii_ws(rest, &mut i);
        }
        if i < rest.len() {
            return DoctypeMode::Quirks;
        }
    } else if starts_with_ci(rest, i, "system") {
        i += 6;
        let Some(sid) = read_doctype_quoted(rest, &mut i) else {
            return DoctypeMode::Quirks;
        };
        system_id = Some(sid);
        skip_ascii_ws(rest, &mut i);
        if i < rest.len() {
            return DoctypeMode::Quirks;
        }
    } else if i < rest.len() {
        return DoctypeMode::Quirks;
    }

    let public_lc = public_id.as_deref().map(str::to_ascii_lowercase);
    let sys_missing_or_empty = system_id.as_deref().is_none_or(str::is_empty);
    let public_is_401 = public_lc.as_deref().is_some_and(|p| {
        p.starts_with("-//w3c//dtd html 4.01 frameset//")
            || p.starts_with("-//w3c//dtd html 4.01 transitional//")
    });
    if let Some(p) = &public_lc {
        if QUIRKS_PUBLIC_EXACT.contains(&p.as_str())
            || QUIRKS_PUBLIC_PREFIX.iter().any(|pre| p.starts_with(pre))
        {
            return DoctypeMode::Quirks;
        }
        if public_is_401 && sys_missing_or_empty {
            return DoctypeMode::Quirks;
        }
    }
    if system_id.as_deref().is_some_and(|s| {
        s.eq_ignore_ascii_case("http://www.ibm.com/data/dtd/v11/ibmxhtml1-transitional.dtd")
    }) {
        return DoctypeMode::Quirks;
    }
    if let Some(p) = &public_lc {
        if p.starts_with("-//w3c//dtd xhtml 1.0 frameset//")
            || p.starts_with("-//w3c//dtd xhtml 1.0 transitional//")
        {
            return DoctypeMode::LimitedQuirks;
        }
        if public_is_401 && !sys_missing_or_empty {
            return DoctypeMode::LimitedQuirks;
        }
    }
    DoctypeMode::NoQuirks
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
        Some(c) => is_ascii_whitespace(*c) || *c == '/' || *c == '>',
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
                    && matches!(chars.get(*i + 7), Some(c) if is_ascii_whitespace(*c) || *c == '/' || *c == '>')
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

/// Converte o buffer temporário (`?` + alvo) num comentário e continua no
/// estado "bogus comment" a partir de `*pos` (reconsome o carácter atual).
fn push_pi_comment(chars: &[char], pos: &mut usize, mut data: String, tokens: &mut Vec<Token>) {
    while *pos < chars.len() && chars[*pos] != '>' {
        let c = chars[*pos];
        data.push(if c == '\0' { '\u{FFFD}' } else { c });
        *pos += 1;
    }
    if *pos < chars.len() {
        *pos += 1;
    }
    tokens.push(Token::Comment(data));
}

/// Estados "processing instruction open/target/after target/data/questionable"
/// (WHATWG 13.2.5.72–76): `<?target data?>`.
fn tokenize_pi(chars: &[char], i: &mut usize, tokens: &mut Vec<Token>) {
    let mut pos = *i + 2;
    let mut target = String::new();
    // Estado "processing instruction open".
    match chars.get(pos) {
        None => {
            *i = chars.len();
            return;
        }
        Some('_') => {
            target.push('_');
            pos += 1;
        }
        Some(c) if c.is_ascii_alphabetic() => {
            target.push(*c);
            pos += 1;
        }
        Some(_) => {
            // Carácter inicial inválido: comentário bogus com "?" + resto.
            push_pi_comment(chars, &mut pos, "?".to_string(), tokens);
            *i = pos;
            return;
        }
    }
    // Estado "processing instruction target".
    loop {
        match chars.get(pos) {
            None => {
                *i = chars.len();
                return;
            }
            Some(&c) if is_ascii_whitespace(c) || c == '?' || c == '>' => {
                if target.eq_ignore_ascii_case("xml")
                    || target.eq_ignore_ascii_case("xml-stylesheet")
                {
                    // Alvo reservado: vira comentário bogus.
                    push_pi_comment(chars, &mut pos, format!("?{target}"), tokens);
                    *i = pos;
                    return;
                }
                break;
            }
            Some(&c) if c.is_ascii_alphanumeric() || c == '-' || c == '_' => {
                target.push(c);
                pos += 1;
            }
            Some(_) => {
                push_pi_comment(chars, &mut pos, format!("?{target}"), tokens);
                *i = pos;
                return;
            }
        }
    }
    // Estado "after processing instruction target": espaços são ignorados.
    while pos < chars.len() && is_ascii_whitespace(chars[pos]) {
        pos += 1;
    }
    // Estados "processing instruction data" e "questionable".
    let mut data = String::new();
    loop {
        match chars.get(pos) {
            None => {
                // EOF: a instrução incompleta não é emitida.
                *i = chars.len();
                return;
            }
            Some('?') => match chars.get(pos + 1) {
                Some('>') => {
                    pos += 2;
                    tokens.push(Token::ProcessingInstruction { target, data });
                    *i = pos;
                    return;
                }
                None => {
                    *i = chars.len();
                    return;
                }
                Some(_) => {
                    data.push('?');
                    pos += 1;
                }
            },
            Some('>') => {
                pos += 1;
                tokens.push(Token::ProcessingInstruction { target, data });
                *i = pos;
                return;
            }
            Some(&c) => {
                data.push(c);
                pos += 1;
            }
        }
    }
}

/// Tokenizer incremental (um token por chamada, com fila interna para os
/// estados que emitem mais do que um token de uma vez, como `script`).
/// O tree builder controla as mudanças para RCDATA/RAWTEXT/Script/PLAINTEXT
/// e informa se `<![CDATA[` é permitido (nó corrente ajustado fora de HTML).
pub(crate) struct Tokenizer {
    chars: Vec<char>,
    pos: usize,
    state: TokenizerState,
    queue: VecDeque<Token>,
}

impl Tokenizer {
    pub(crate) fn new(input: &str) -> Self {
        Self {
            chars: input.chars().collect(),
            pos: 0,
            state: TokenizerState::Data,
            queue: VecDeque::new(),
        }
    }

    pub(crate) fn switch_to(&mut self, state: TokenizerState) {
        self.state = state;
    }

    pub(crate) fn next_token(&mut self, cdata_allowed: bool) -> Option<Token> {
        if let Some(token) = self.queue.pop_front() {
            return Some(token);
        }
        match self.state {
            TokenizerState::Data => self.next_data_token(cdata_allowed),
            _ => self.next_raw_token(),
        }
    }

    fn next_raw_token(&mut self) -> Option<Token> {
        if self.pos >= self.chars.len() {
            return None;
        }
        let state = std::mem::replace(&mut self.state, TokenizerState::Data);
        match state {
            TokenizerState::Data => unreachable!(),
            TokenizerState::Plaintext => {
                let rest: String = self.chars[self.pos..].iter().collect();
                self.pos = self.chars.len();
                Some(Token::Text(rest.replace('\0', "\u{FFFD}")))
            }
            TokenizerState::Script => {
                let mut tokens = Vec::new();
                tokenize_script(&self.chars, &mut self.pos, &mut tokens);
                let mut iter = tokens.into_iter();
                let first = iter.next();
                self.queue.extend(iter);
                first
            }
            TokenizerState::Rcdata(tag) => self.read_raw_text(&tag, true),
            TokenizerState::Rawtext(tag) => self.read_raw_text(&tag, false),
            TokenizerState::FragmentText { rcdata } => {
                let rest: String = self.chars[self.pos..]
                    .iter()
                    .collect::<String>()
                    .replace('\0', "\u{FFFD}");
                self.pos = self.chars.len();
                let text = if rcdata {
                    decode_entities(&rest, false)
                } else {
                    rest
                };
                Some(Token::Text(text))
            }
        }
    }

    fn read_raw_text(&mut self, tag: &str, rcdata: bool) -> Option<Token> {
        let mut text = String::new();
        while self.pos < self.chars.len() && !raw_close_at(&self.chars, self.pos, tag) {
            text.push(self.chars[self.pos]);
            self.pos += 1;
        }
        if text.is_empty() {
            // O end tag (ou EOF) começa imediatamente: tokenizar em Data.
            return self.next_data_token(false);
        }
        let text = text.replace('\0', "\u{FFFD}");
        let text = if rcdata {
            decode_entities(&text, false)
        } else {
            text
        };
        Some(Token::Text(text))
    }

    fn next_data_token(&mut self, cdata_allowed: bool) -> Option<Token> {
        let chars = &self.chars;
        let mut i = self.pos;
        let token = 'outer: loop {
            if i >= chars.len() {
                break None;
            }
            if chars[i] != '<' {
                let mut text = String::new();
                while i < chars.len() && chars[i] != '<' {
                    text.push(chars[i]);
                    i += 1;
                }
                break Some(Token::Text(decode_entities(&text, false)));
            }

            if starts_with_at(chars, i, "<!--") {
                i += 4;
                // Abrupt-closing-of-empty-comment: `<!-->` e `<!--->`.
                if i < chars.len() && chars[i] == '>' {
                    i += 1;
                    break Some(Token::Comment(String::new()));
                }
                if i + 1 < chars.len() && chars[i] == '-' && chars[i + 1] == '>' {
                    i += 2;
                    break Some(Token::Comment(String::new()));
                }
                let mut comment = String::new();
                loop {
                    if starts_with_at(chars, i, "-->") || starts_with_at(chars, i, "--!>") {
                        break;
                    }
                    if i >= chars.len() {
                        break;
                    }
                    comment.push(chars[i]);
                    i += 1;
                }
                let skip = if starts_with_at(chars, i, "--!>") {
                    4
                } else {
                    3
                };
                i = (i + skip).min(chars.len());
                break Some(Token::Comment(comment.replace('\0', "\u{FFFD}")));
            }

            if starts_with_at(chars, i, "<![CDATA[") {
                if cdata_allowed {
                    i += 9;
                    let start = i;
                    let mut end = chars.len();
                    let mut k = start;
                    while k + 2 < chars.len() {
                        if chars[k] == ']' && chars[k + 1] == ']' && chars[k + 2] == '>' {
                            end = k;
                            i = k + 3;
                            break;
                        }
                        k += 1;
                    }
                    if end == chars.len() {
                        i = chars.len();
                    }
                    if end > start {
                        let text: String = chars[start..end].iter().collect();
                        break Some(Token::Text(text));
                    }
                    // Secção CDATA vazia: não emite token.
                    continue 'outer;
                }
                // CDATA em conteúdo HTML é um comentário "bogus".
                i += 9;
                let mut content = String::from("[CDATA[");
                while i < chars.len() && chars[i] != '>' {
                    let c = chars[i];
                    content.push(if c == '\0' { '\u{FFFD}' } else { c });
                    i += 1;
                }
                if i < chars.len() {
                    i += 1;
                }
                break Some(Token::Comment(content));
            }

            if starts_with_at(chars, i, "<!")
                && !starts_with_at(chars, i, "<!--")
                && !starts_with_at(chars, i, "<![CDATA[")
                && i + 9 <= chars.len()
                && chars[i + 2..i + 9]
                    .iter()
                    .map(|c| c.to_ascii_lowercase())
                    .eq("doctype".chars())
            {
                let rest_start = i + 9;
                while i < chars.len() && chars[i] != '>' {
                    i += 1;
                }
                let mode = classify_doctype(&chars[rest_start..i]);
                if i < chars.len() {
                    i += 1;
                }
                break Some(Token::Doctype(mode));
            }

            // Comentário bogus WHATWG (`<!...>` mal formado).
            if starts_with_at(chars, i, "<!") {
                i += 2;
                let mut data = String::new();
                while i < chars.len() && chars[i] != '>' {
                    let c = chars[i];
                    data.push(if c == '\0' { '\u{FFFD}' } else { c });
                    i += 1;
                }
                if i < chars.len() {
                    i += 1;
                }
                break Some(Token::Comment(data));
            }

            // Instrução de processamento (`<?target data?>`).
            if starts_with_at(chars, i, "<?") {
                let mut tmp = Vec::new();
                tokenize_pi(chars, &mut i, &mut tmp);
                if let Some(tok) = tmp.into_iter().next() {
                    break Some(tok);
                }
                continue 'outer;
            }

            let is_end = starts_with_at(chars, i, "</");
            if !is_end && !chars.get(i + 1).is_some_and(|c| c.is_ascii_alphabetic()) {
                // `<` seguido de algo que não inicia uma tag é texto literal.
                i += 1;
                break Some(Token::Text("<".to_string()));
            }
            if is_end {
                // Estado "end tag open": `</` seguido de algo que não é letra.
                match chars.get(i + 2) {
                    None => {
                        i = chars.len();
                        break Some(Token::Text("</".to_string()));
                    }
                    Some('>') => {
                        // `</>`: parse error, token ignorado.
                        i += 3;
                        continue 'outer;
                    }
                    Some(c) if !c.is_ascii_alphabetic() => {
                        // Comentário bogus: tudo até `>` (exclusive).
                        i += 2;
                        let mut data = String::new();
                        while i < chars.len() && chars[i] != '>' {
                            data.push(chars[i]);
                            i += 1;
                        }
                        if i < chars.len() {
                            i += 1;
                        }
                        break Some(Token::Comment(data.replace('\0', "\u{FFFD}")));
                    }
                    _ => {}
                }
            }
            i += if is_end { 2 } else { 1 };

            let mut name = String::new();
            // Estado "tag name": tudo exceto espaço, `/` e `>` faz parte do
            // nome (incluindo `<`, aspas e `\`).
            while i < chars.len()
                && !is_ascii_whitespace(chars[i])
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
                        continue 'outer;
                    }
                    break Some(Token::Text("</".to_string()));
                }
                break Some(Token::Text("<".to_string()));
            }

            if is_end {
                // Atributos de end tag (ex.: `</script foo=">" dd>`) podem
                // conter `>` entre aspas.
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
                    break Some(Token::EndTag { name });
                }
                continue 'outer;
            }

            let mut attrs: Vec<(String, String)> = Vec::new();
            let mut self_closing = false;
            let mut complete = false;
            loop {
                while i < chars.len() && is_ascii_whitespace(chars[i]) {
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
                // Estado "attribute name": aceita aspas, `<`, `\`, etc.
                let mut attr_name = String::new();
                while i < chars.len()
                    && chars[i] != '='
                    && !is_ascii_whitespace(chars[i])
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
                while i < chars.len() && is_ascii_whitespace(chars[i]) {
                    i += 1;
                }
                let mut value = String::new();
                if i < chars.len() && chars[i] == '=' {
                    i += 1;
                    while i < chars.len() && is_ascii_whitespace(chars[i]) {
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
                        while i < chars.len() && !is_ascii_whitespace(chars[i]) && chars[i] != '>' {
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
                break Some(Token::StartTag {
                    name,
                    attrs,
                    self_closing,
                });
            }
            continue 'outer;
        };
        self.pos = i;
        token
    }
}

/// Pré-processamento WHATWG: BOM inicial removido, CR LF e CR isolado passam a LF.
fn preprocess<'a>(html: &'a str) -> std::borrow::Cow<'a, str> {
    let html = html.strip_prefix('\u{FEFF}').unwrap_or(html);
    if html.contains('\r') {
        std::borrow::Cow::Owned(html.replace("\r\n", "\n").replace('\r', "\n"))
    } else {
        std::borrow::Cow::Borrowed(html)
    }
}

/// Analisa um documento HTML com o *scripting flag* desligado (o parser não
/// executa scripts; `<noscript>` segue as regras de scripting desativado).
pub fn parse(html: &str) -> Node {
    parse_with_scripting(html, false)
}

/// Analisa um documento HTML com o *scripting flag* indicado. O flag altera o
/// tratamento de `<noscript>` (em `head` e `body`) e o estado inicial do
/// tokenizer em fragmentos com contexto `noscript`.
pub fn parse_with_scripting(html: &str, scripting: bool) -> Node {
    let html = preprocess(html);
    let mut tokenizer = Tokenizer::new(&html);
    crate::tree::build_from_tokenizer(&mut tokenizer, scripting)
}

/// Analisa um fragmento HTML com o elemento de contexto indicado (namespace e
/// nome local), devolvendo um `Document` cujos filhos são os nós do fragmento.
pub fn parse_fragment(html: &str, context_ns: Namespace, context_tag: &str) -> Node {
    parse_fragment_with_scripting(html, context_ns, context_tag, false)
}

/// Como `parse_fragment`, com o *scripting flag* indicado.
pub fn parse_fragment_with_scripting(
    html: &str,
    context_ns: Namespace,
    context_tag: &str,
    scripting: bool,
) -> Node {
    let html = preprocess(html);
    let mut tokenizer = Tokenizer::new(&html);
    crate::tree::build_fragment_from_tokenizer(&mut tokenizer, context_ns, context_tag, scripting)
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

    #[test]
    fn doctype_quirks_pre_lf_plaintext_and_bogus_end_tags() {
        // Limited quirks (XHTML Frameset) fecha <p> com <table>; HTML 4.01
        // Transitional sem system id fica em quirks mode.
        let doc = parse(
            "<!DOCTYPE html PUBLIC \"-//W3C//DTD XHTML 1.0 Frameset//EN\" \
             \"http://www.w3.org/TR/xhtml1/DTD/xhtml1-frameset.dtd\"><p><table></table>",
        );
        assert!(find(&doc, "table").is_some());
        let doc = parse(
            "<!DOCTYPE html PUBLIC \"-//W3C//DTD HTML 4.01 Transitional//EN\"><p><table></table>",
        );
        let p = find(&doc, "p").unwrap();
        assert!(find(p, "table").is_some());

        // LF inicial depois de <pre>, <listing> e <textarea> é ignorado;
        // CR é normalizado para LF no pré-processamento.
        assert_eq!(
            find(&parse("<pre>\nX</pre>"), "pre")
                .unwrap()
                .text_content(),
            "X"
        );
        assert_eq!(
            find(&parse("<pre>\rA</pre>"), "pre")
                .unwrap()
                .text_content(),
            "A"
        );
        assert_eq!(
            find(&parse("<textarea>\nfoo</textarea>"), "textarea")
                .unwrap()
                .text_content(),
            "foo"
        );

        // Espaço Unicode não é espaço ASCII HTML: &ThickSpace; fica no body.
        let doc = parse("<!DOCTYPE html>&ThickSpace;");
        assert_eq!(
            find(&doc, "body").unwrap().text_content(),
            "\u{205f}\u{200a}"
        );

        // <plaintext> reconstrói os elementos de formatação ativos.
        let doc = parse("<!doctype html><p><a><plaintext>b");
        let pl = find(&doc, "plaintext").unwrap();
        assert_eq!(find(pl, "a").unwrap().text_content(), "b");

        // `</` seguido de não-letra vira comentário bogus (não texto).
        let doc = parse("</ COMMENT >");
        assert_eq!(find(&doc, "body").unwrap().text_content(), "");

        // Em <frameset> só os espaços ASCII do texto são inseridos.
        let doc = parse("<!DOCTYPE html><frameset> te st");
        assert_eq!(find(&doc, "frameset").unwrap().text_content(), "  ");
    }

    #[test]
    fn processing_instructions_targets_data_and_fallbacks() {
        fn collect_pi(n: &Node, out: &mut Vec<(String, String)>) {
            match n {
                Node::ProcessingInstruction { target, data } => {
                    out.push((target.clone(), data.clone()));
                }
                Node::Document(_) | Node::Element { .. } => {
                    for c in n.children() {
                        collect_pi(c, out);
                    }
                }
                _ => {}
            }
        }
        fn pi(html: &str) -> Vec<(String, String)> {
            let doc = parse(html);
            let mut out = Vec::new();
            collect_pi(&doc, &mut out);
            out
        }
        assert_eq!(
            pi("<body><?something>"),
            vec![("something".to_string(), String::new())]
        );
        assert_eq!(
            pi("<body><?something good>"),
            vec![("something".to_string(), "good".to_string())]
        );
        // Espaços depois do alvo são ignorados; `?` seguido de não-`>` fica nos dados.
        assert_eq!(
            pi("<body><?hey   there?>"),
            vec![("hey".to_string(), "there".to_string())]
        );
        assert_eq!(
            pi("<body><?something ? >"),
            vec![("something".to_string(), "? ".to_string())]
        );
        assert_eq!(
            pi("<body><?hey\nthere=1?>"),
            vec![("hey".to_string(), "there=1".to_string())]
        );
        // EOF a meio da instrução: o token é descartado.
        assert!(pi("<body><?start data").is_empty());
        // Alvos reservados (xml/xml-stylesheet) e inválidos viram comentários bogus.
        assert_eq!(
            find(&parse("<body><?xml>"), "body").unwrap().children(),
            &[Node::Comment("?xml".to_string())]
        );
        assert_eq!(
            find(&parse("<body><?xml-stylesheet?>"), "body")
                .unwrap()
                .children(),
            &[Node::Comment("?xml-stylesheet?".to_string())]
        );
        assert_eq!(
            find(&parse("<body><?1st-place>"), "body")
                .unwrap()
                .children(),
            &[Node::Comment("?1st-place".to_string())]
        );
        // Em tabela a PI não é foster-parented; dentro de <script> é texto raw.
        let doc = parse("<table><?pi></table>");
        let table = find(&doc, "table").unwrap();
        assert!(
            matches!(table.children(), [Node::ProcessingInstruction { target, data }] if target == "pi" && data.is_empty())
        );
        assert_eq!(
            find(&parse("<script><?pi></script>"), "script")
                .unwrap()
                .text_content(),
            "<?pi>"
        );
    }

    #[test]
    fn foreign_content_namespaces_adjustments_cdata_and_breakout() {
        fn ns_of(node: &Node) -> Option<Namespace> {
            match node {
                Node::Element { ns, .. } => Some(*ns),
                _ => None,
            }
        }

        // Elementos e atributos SVG são ajustados para a capitalização da spec;
        // `foreignObject` é integration point e o seu conteúdo volta a HTML.
        let doc = parse(
            "<svg viewbox=\"0 0 1 1\"><lineargradient gradientunits=\"userSpaceOnUse\">\
             </lineargradient><foreignobject><p>hi</p></foreignobject><link/></svg>",
        );
        let svg = find(&doc, "svg").unwrap();
        assert_eq!(ns_of(svg), Some(Namespace::Svg));
        assert_eq!(svg.attr("viewBox"), Some("0 0 1 1"));
        let gradient = find(svg, "linearGradient").unwrap();
        assert_eq!(gradient.attr("gradientUnits"), Some("userSpaceOnUse"));
        let fo = find(svg, "foreignObject").unwrap();
        assert_eq!(ns_of(fo), Some(Namespace::Svg));
        let p = find(fo, "p").unwrap();
        assert_eq!(ns_of(p), Some(Namespace::Html));
        assert_eq!(p.text_content(), "hi");
        // Elementos foreign não usam as regras de void HTML na serialização.
        let mut out = String::new();
        svg.serialize(&mut out);
        assert!(out.contains("<link></link>"));
        // Atributos com prefixo de namespace mantêm o nome qualificado.
        let doc = parse("<svg xlink:href=\"a\" xml:lang=\"pt\"></svg>");
        let svg = find(&doc, "svg").unwrap();
        assert_eq!(svg.attr("xlink:href"), Some("a"));
        assert_eq!(svg.attr("xml:lang"), Some("pt"));

        // MathML: `definitionURL` ajustado; `<mi>` é text integration point,
        // logo `<b>` no seu interior pertence ao namespace HTML.
        let doc = parse("<math definitionurl=\"u\"><mi><b>x</b></mi></math>");
        let math = find(&doc, "math").unwrap();
        assert_eq!(ns_of(math), Some(Namespace::MathMl));
        assert_eq!(math.attr("definitionURL"), Some("u"));
        let mi = find(math, "mi").unwrap();
        assert_eq!(ns_of(mi), Some(Namespace::MathMl));
        assert_eq!(ns_of(find(mi, "b").unwrap()), Some(Namespace::Html));

        // `annotation-xml` com encoding HTML é HTML integration point.
        let doc = parse(
            "<math><annotation-xml encoding=\"text/html\"><div>x</div></annotation-xml>\
             <annotation-xml><foo>y</foo></annotation-xml></math>",
        );
        let anns: Vec<&Node> = find(&doc, "math")
            .unwrap()
            .children()
            .iter()
            .filter(|n| n.tag() == Some("annotation-xml"))
            .collect();
        assert_eq!(ns_of(find(anns[0], "div").unwrap()), Some(Namespace::Html));
        assert_eq!(
            ns_of(find(anns[1], "foo").unwrap()),
            Some(Namespace::MathMl)
        );
        // `<svg>` dentro de `annotation-xml` segue sempre as regras HTML,
        // mesmo sem atributo `encoding`.
        let doc = parse("<math><annotation-xml><svg><circle/></svg></annotation-xml></math>");
        assert_eq!(ns_of(find(&doc, "svg").unwrap()), Some(Namespace::Svg));
        assert_eq!(ns_of(find(&doc, "circle").unwrap()), Some(Namespace::Svg));

        // CDATA só é reconhecido em conteúdo foreign; em HTML vira comentário
        // bogus. Em foreign não há descodificação de entidades nem NUL literal.
        let doc = parse("<svg><![CDATA[a < b &amp; ]]>c]]></svg>");
        assert_eq!(
            find(&doc, "svg").unwrap().text_content(),
            "a < b &amp; c]]>"
        );
        let doc = parse("<div><![CDATA[x]]></div>");
        let div = find(&doc, "div").unwrap();
        assert_eq!(div.children(), &[Node::Comment("[CDATA[x]]".to_string())]);
        // O NUL dentro de CDATA é preservado pelo tokenizer, mas as regras
        // de conteúdo foreign substituem-no por U+FFFD na árvore.
        let doc = parse("<svg><![CDATA[a\0b]]></svg>");
        assert_eq!(find(&doc, "svg").unwrap().text_content(), "a\u{FFFD}b");

        // Start tag de *breakout* (`<p>`) fecha o conteúdo foreign e é
        // reprocessado em HTML, ficando irmão do `<svg>`.
        let doc = parse("<svg><g><p>html</p></g></svg>");
        let body = find(&doc, "body").unwrap();
        let svg = find(body, "svg").unwrap();
        assert!(find(svg, "p").is_none());
        let p = find(body, "p").unwrap();
        assert_eq!(ns_of(p), Some(Namespace::Html));
        assert_eq!(p.text_content(), "html");

        // End tag `</p>` e `</br>` também fazem breakout; `</script>` fecha
        // apenas um `script` em SVG.
        let doc = parse("<svg><g></p></svg>");
        assert_eq!(ns_of(find(&doc, "p").unwrap()), Some(Namespace::Html));
        let doc = parse("<svg><script>abc</script><circle/></svg>");
        let svg = find(&doc, "svg").unwrap();
        let tags: Vec<Option<&str>> = svg.children().iter().map(Node::tag).collect();
        assert_eq!(tags, vec![Some("script"), Some("circle")]);
        assert_eq!(find(svg, "script").unwrap().text_content(), "abc");
        let circle = find(svg, "circle").unwrap();
        assert_eq!(ns_of(circle), Some(Namespace::Svg));
        assert_eq!(circle.children().len(), 0);
    }

    #[test]
    fn templates_with_nested_content_form_plaintext_and_foster_parenting() {
        // O conteúdo de <template> é exposto sob o elemento (achatado na API
        // pública) e sobrevive a templates aninhados e atributos.
        let doc = parse(
            "<!doctype html><body><template id=t><p>um</p><template><b>dois</b></template></template>",
        );
        let mut out = String::new();
        doc.serialize(&mut out);
        assert_eq!(
            out,
            "<head></head><body><template id=\"t\"><p>um</p><template><b>dois</b></template></template></body>"
        );
        let t = find(&doc, "template").unwrap();
        assert_eq!(t.attr("id"), Some("t"));
        assert_eq!(t.children().len(), 2);
        assert_eq!(find(t, "b").unwrap().text_content(), "dois");

        // Em <head>, <template> é permitido e o seu conteúdo não fecha o head;
        // os elementos seguintes continuam no body.
        let doc = parse("<!doctype html><template id=h><meta name=x></template><p>depois");
        let mut out = String::new();
        doc.serialize(&mut out);
        assert_eq!(
            out,
            "<head><template id=\"h\"><meta name=\"x\"></template></head><body><p>depois</p></body>"
        );

        // Dentro de <template> o ponteiro de form não é definido/limpo: o
        // <form> interior fecha-se normalmente e o exterior continua ativo.
        let doc = parse(
            "<!doctype html><form id=fora><template><form id=dentro><input></form></template>\
             <input id=depois></form>",
        );
        let fora = find(&doc, "form").unwrap();
        assert_eq!(fora.attr("id"), Some("fora"));
        let dentro = find(find(fora, "template").unwrap(), "form").unwrap();
        assert_eq!(dentro.attr("id"), Some("dentro"));
        assert_eq!(
            fora.children().iter().map(Node::tag).collect::<Vec<_>>(),
            vec![Some("template"), Some("input")]
        );
        assert_eq!(fora.children()[1].attr("id"), Some("depois"));

        // Foster parenting dentro de uma tabela em <template> fica no
        // conteúdo do template, antes da tabela (não escapa para fora).
        let doc = parse(
            "<!doctype html><body><template><table>abc<tr><td>x</td></tr></table></template>",
        );
        let mut out = String::new();
        doc.serialize(&mut out);
        assert_eq!(
            out,
            "<head></head><body><template>abc<table><tbody><tr><td>x</td></tr></tbody></table></template></body>"
        );

        // <plaintext> no conteúdo do template torna o resto (incluindo o
        // `</template>`) texto literal; o fecho implícito no EOF preserva tudo.
        let doc = parse("<!doctype html><body><template><plaintext>a</template>b");
        let template = find(&doc, "template").unwrap();
        assert_eq!(template.text_content(), "a</template>b");
        let plaintext = find(template, "plaintext").unwrap();
        assert_eq!(plaintext.text_content(), "a</template>b");
        assert_eq!(find(&doc, "body").unwrap().children().len(), 1);

        // `<template>` em SVG é um elemento foreign comum, sem `content`.
        let doc = parse("<svg><template><circle/></template></svg>");
        let svg = find(&doc, "svg").unwrap();
        let svg_template = find(svg, "template").unwrap();
        assert!(matches!(
            svg_template,
            Node::Element {
                ns: Namespace::Svg,
                ..
            }
        ));
        assert_eq!(find(svg_template, "circle").unwrap().tag(), Some("circle"));
        let mut out = String::new();
        doc.serialize(&mut out);
        assert!(out.contains("<svg><template><circle></circle></template></svg>"));
    }

    #[test]
    fn fragment_parsing_contexts_raw_text_and_foreign() {
        fn ser(node: &Node) -> String {
            let mut s = String::new();
            node.serialize(&mut s);
            s
        }
        fn ns_of(node: &Node) -> Option<Namespace> {
            match node {
                Node::Element { ns, .. } => Some(*ns),
                _ => None,
            }
        }

        // Contexto div: os filhos do fragmento ficam directamente na raiz,
        // incluindo texto, elementos e comentários.
        let doc = parse_fragment("olá<b>x</b><!--c-->", Namespace::Html, "div");
        assert_eq!(ser(&doc), "olá<b>x</b><!--c-->");

        // RCDATA/RAWTEXT/script/plaintext: não há end tag apropriado no
        // fragmento, pelo que tudo o que resta é texto (entidades só em RCDATA).
        let ta = parse_fragment("a &amp; <b></textarea>c", Namespace::Html, "textarea");
        assert_eq!(ta.children()[0].text_content(), "a & <b></textarea>c");
        let style = parse_fragment("&#65;<b></style>", Namespace::Html, "style");
        assert_eq!(style.text_content(), "&#65;<b></style>");
        let script = parse_fragment("<!-- inside </script> -->", Namespace::Html, "script");
        assert_eq!(script.text_content(), "<!-- inside </script> -->");
        let plaintext = parse_fragment("</plaintext>", Namespace::Html, "plaintext");
        assert_eq!(plaintext.text_content(), "</plaintext>");

        // Contexto html: cria head/body implícitos (mesmo sem input).
        assert_eq!(
            ser(&parse_fragment("", Namespace::Html, "html")),
            "<head></head><body></body>"
        );
        assert_eq!(
            ser(&parse_fragment("olá", Namespace::Html, "html")),
            "<head></head><body>olá</body>"
        );
        assert_eq!(
            ser(&parse_fragment("</html><!--x-->", Namespace::Html, "html")),
            "<head></head><body></body><!--x-->"
        );

        // Contexto head e frameset.
        assert_eq!(
            ser(&parse_fragment("<title>t</title>", Namespace::Html, "head")),
            "<title>t</title>"
        );
        assert_eq!(
            ser(&parse_fragment(
                "</frameset><frame>",
                Namespace::Html,
                "frameset"
            )),
            "<frame></frame>"
        );

        // Contextos de tabela: os end tags sem alvo em table scope são ignorados.
        assert_eq!(
            ser(&parse_fragment("<a><tr>", Namespace::Html, "table")),
            "<a></a><tbody><tr></tr></tbody>"
        );
        assert_eq!(
            ser(&parse_fragment("</td><a>", Namespace::Html, "td")),
            "<a></a>"
        );
        assert_eq!(
            ser(&parse_fragment("</tr><td>", Namespace::Html, "tr")),
            "<td></td>"
        );
        assert_eq!(
            ser(&parse_fragment(
                "<td><table></table><td>",
                Namespace::Html,
                "tr"
            )),
            "<td><table></table></td><td></td>"
        );

        // Contexto select: <input>/<select> são ignorados; <textarea> entra em RCDATA.
        assert_eq!(
            ser(&parse_fragment(
                "<input><select><option>X",
                Namespace::Html,
                "select"
            )),
            "<option>X</option>"
        );
        assert_eq!(
            ser(&parse_fragment(
                "<textarea><option>",
                Namespace::Html,
                "select"
            )),
            "<textarea>&lt;option&gt;</textarea>"
        );

        // Contexto template: forms aninhados são permitidos e o conteúdo de
        // um <template> no input fica no seu content.
        assert_eq!(
            ser(&parse_fragment("<form><form>", Namespace::Html, "template")),
            "<form><form></form></form>"
        );
        let doc = parse_fragment(
            "<template><form><input name=q></form><div>d</div></template>",
            Namespace::Html,
            "template",
        );
        assert_eq!(
            ser(&doc),
            "<template><form><input name=\"q\"></form><div>d</div></template>"
        );
        assert_eq!(find(&doc, "template").unwrap().children().len(), 2);

        // Contexto foreign: breakout para HTML vs. elementos no namespace do contexto.
        let doc = parse_fragment("<font color></font>X", Namespace::Svg, "path");
        let html_font = &doc.children()[0];
        assert_eq!(html_font.tag(), Some("font"));
        assert_eq!(ns_of(html_font), Some(Namespace::Html));
        assert_eq!(html_font.attr("color"), Some(""));
        assert_eq!(ser(&doc), "<font color=\"\"></font>X");

        let doc = parse_fragment("<font></font>X", Namespace::Svg, "path");
        let svg_font = &doc.children()[0];
        assert_eq!(ns_of(svg_font), Some(Namespace::Svg));
        assert_eq!(ser(&doc), "<font></font>X");

        // MathML text integration point: texto/NUL seguem regras HTML; mglyph
        // e malignmark continuam foreign.
        let doc = parse_fragment("\0x", Namespace::MathMl, "ms");
        assert_eq!(doc.text_content(), "x");
        assert_eq!(
            parse_fragment("\0x", Namespace::Svg, "path").text_content(),
            "\u{FFFD}x"
        );
        assert_eq!(
            parse_fragment("\0x", Namespace::MathMl, "annotation-xml").text_content(),
            "\u{FFFD}x"
        );
        let doc = parse_fragment("<mglyph><b>", Namespace::MathMl, "ms");
        assert_eq!(
            doc.children()
                .iter()
                .map(|n| (n.tag().unwrap_or(""), ns_of(n)))
                .collect::<Vec<_>>(),
            vec![
                ("mglyph", Some(Namespace::MathMl)),
                ("b", Some(Namespace::Html))
            ]
        );

        // SVG HTML integration point: start tags seguem HTML; end tags seguem foreign.
        assert_eq!(
            ser(&parse_fragment("<frameset>X", Namespace::Svg, "desc")),
            "X"
        );
        assert_eq!(
            ser(&parse_fragment(
                "<div><h1>X</h1></div>",
                Namespace::Svg,
                "foreignObject"
            )),
            "<div><h1>X</h1></div>"
        );

        // Contexto svg svg: breakout `</p>` cria HTML <p>; depois volta a foreign.
        let doc = parse_fragment("</p><foo>", Namespace::Svg, "svg");
        assert_eq!(ser(&doc), "<p></p><foo></foo>");
        assert_eq!(ns_of(&doc.children()[0]), Some(Namespace::Html));
        assert_eq!(ns_of(&doc.children()[1]), Some(Namespace::Svg));
        let doc = parse_fragment("<p></p><foo>", Namespace::Svg, "svg");
        assert_eq!(ns_of(&doc.children()[0]), Some(Namespace::Html));
        assert_eq!(ns_of(&doc.children()[1]), Some(Namespace::Svg));
    }

    #[test]
    fn scripting_flag_controls_noscript_in_head_body_and_fragments() {
        fn ser(node: &Node) -> String {
            let mut s = String::new();
            node.serialize(&mut s);
            s
        }

        // Scripting desativado: <noscript> em <head> aceita os elementos de
        // head (meta, link, style...) e comentários dentro do próprio noscript.
        assert_eq!(
            ser(&parse_with_scripting(
                "<head><noscript><meta><!--c--></noscript>",
                false
            )),
            "<head><noscript><meta><!--c--></noscript></head><body></body>"
        );

        // Scripting ativado: <noscript> em <head> é RAWTEXT; `</noscript>`
        // fecha o elemento e o resto segue em "in head".
        assert_eq!(
            ser(&parse_with_scripting(
                "<head><noscript><meta></noscript>",
                true
            )),
            "<head><noscript>&lt;meta&gt;</noscript></head><body></body>"
        );

        // Em "in head noscript", conteúdo fora de head fecha o noscript e é
        // reprocessado em <body> (ex.: texto não vazio ou <iframe>).
        assert_eq!(
            ser(&parse_with_scripting("<head><noscript>X", false)),
            "<head><noscript></noscript></head><body>X</body>"
        );
        assert_eq!(
            ser(&parse_with_scripting(
                "<!doctype html><noscript><iframe></noscript>X",
                false
            )),
            "<head><noscript></noscript></head><body><iframe>&lt;/noscript&gt;X</iframe></body>"
        );

        // Em <body>, scripting desativado analisa os filhos normalmente.
        assert_eq!(
            ser(&parse_with_scripting(
                "<p><noscript><strong>A</strong></noscript>",
                false
            )),
            "<head></head><body><p><noscript><strong>A</strong></noscript></p></body>"
        );

        // Scripting ativado: <noscript> em <body> é RAWTEXT.
        assert_eq!(
            ser(&parse_with_scripting(
                "<p><noscript><strong>A</strong></noscript></p>",
                true
            )),
            "<head></head><body><p><noscript>&lt;strong&gt;A&lt;/strong&gt;</noscript></p></body>"
        );

        // Fragmentos com contexto noscript: Data quando desativado, RAWTEXT
        // (sem *appropriate end tag*) quando ativado.
        assert_eq!(
            ser(&parse_fragment_with_scripting(
                "<b>x</b>",
                Namespace::Html,
                "noscript",
                false
            )),
            "<b>x</b>"
        );
        assert_eq!(
            ser(&parse_fragment_with_scripting(
                "<b>x</b></noscript>y",
                Namespace::Html,
                "noscript",
                true
            )),
            "&lt;b&gt;x&lt;/b&gt;&lt;/noscript&gt;y"
        );
    }
}
