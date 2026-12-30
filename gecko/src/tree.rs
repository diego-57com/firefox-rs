//! Construção da árvore HTML5 (WHATWG / html5lib) sobre uma arena de nós.
//!
//! A arena com ponteiros de pai permite o *adoption agency algorithm* e o
//! *foster parenting* exigidos pela spec, mantendo a API pública `Node` do
//! parser inalterada (`Document` contém os filhos de `<html>`).

#![forbid(unsafe_code)]

use std::collections::HashMap;

use crate::parser::{
    DoctypeMode, Namespace, Node, Token, Tokenizer, TokenizerState, is_ascii_whitespace,
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Mode {
    Initial,
    BeforeHtml,
    BeforeHead,
    InHead,
    InHeadNoscript,
    AfterHead,
    InBody,
    Text,
    InTable,
    InColumnGroup,
    InCaption,
    InTableBody,
    InRow,
    InCell,
    InTemplate,
    InFrameset,
    AfterFrameset,
    AfterAfterFrameset,
    AfterBody,
    AfterAfterBody,
}

enum Kind {
    Document,
    Element {
        tag: String,
        attrs: HashMap<String, String>,
        ns: Namespace,
    },
    Text(String),
    Comment(String),
    ProcessingInstruction {
        target: String,
        data: String,
    },
    /// DocumentFragment interno de `<template>` (o *template contents*).
    TemplateContents,
}

struct ANode {
    kind: Kind,
    parent: Option<usize>,
    children: Vec<usize>,
}

struct Arena {
    nodes: Vec<ANode>,
}

impl Arena {
    fn new() -> Self {
        Self {
            nodes: vec![ANode {
                kind: Kind::Document,
                parent: None,
                children: Vec::new(),
            }],
        }
    }

    fn make(&mut self, kind: Kind) -> usize {
        let id = self.nodes.len();
        self.nodes.push(ANode {
            kind,
            parent: None,
            children: Vec::new(),
        });
        id
    }

    fn attach(&mut self, parent: usize, before: Option<usize>, id: usize) {
        self.detach(id);
        self.nodes[id].parent = Some(parent);
        if let Some(before) = before
            && let Some(pos) = self.nodes[parent]
                .children
                .iter()
                .position(|&c| c == before)
        {
            self.nodes[parent].children.insert(pos, id);
        } else {
            self.nodes[parent].children.push(id);
        }
    }

    fn detach(&mut self, id: usize) {
        if let Some(p) = self.nodes[id].parent.take() {
            self.nodes[p].children.retain(|&c| c != id);
        }
    }

    fn tag(&self, id: usize) -> &str {
        match &self.nodes[id].kind {
            Kind::Element { tag, .. } => tag,
            _ => "",
        }
    }

    fn ns(&self, id: usize) -> Namespace {
        match &self.nodes[id].kind {
            Kind::Element { ns, .. } => *ns,
            _ => Namespace::Html,
        }
    }

    fn is_el(&self, id: usize) -> bool {
        matches!(self.nodes[id].kind, Kind::Element { .. })
    }

    fn clone_detached(&mut self, id: usize) -> usize {
        let (tag, attrs, ns) = match &self.nodes[id].kind {
            Kind::Element { tag, attrs, ns } => (tag.clone(), attrs.clone(), *ns),
            _ => return id,
        };
        self.make(Kind::Element { tag, attrs, ns })
    }

    fn reparent_children(&mut self, from: usize, to: usize) {
        let children = std::mem::take(&mut self.nodes[from].children);
        for &c in &children {
            self.nodes[c].parent = Some(to);
        }
        self.nodes[to].children = children;
    }

    /// Cópia profunda de um nó e dos seus descendentes (para `<selectedcontent>`).
    fn deep_clone(&mut self, id: usize) -> usize {
        let kind = match &self.nodes[id].kind {
            Kind::Element { tag, attrs, ns } => Kind::Element {
                tag: tag.clone(),
                attrs: attrs.clone(),
                ns: *ns,
            },
            Kind::Text(t) => Kind::Text(t.clone()),
            Kind::Comment(c) => Kind::Comment(c.clone()),
            Kind::ProcessingInstruction { target, data } => Kind::ProcessingInstruction {
                target: target.clone(),
                data: data.clone(),
            },
            Kind::TemplateContents => Kind::TemplateContents,
            Kind::Document => return id,
        };
        let new_id = self.make(kind);
        let children = self.nodes[id].children.clone();
        for c in children {
            let clone = self.deep_clone(c);
            self.attach(new_id, None, clone);
        }
        new_id
    }

    fn to_node(&self, id: usize) -> Node {
        match &self.nodes[id].kind {
            Kind::Document => Node::Document(
                self.nodes[id]
                    .children
                    .iter()
                    .map(|&c| self.to_node(c))
                    .collect(),
            ),
            Kind::Element { tag, attrs, ns } => {
                let mut children = Vec::new();
                for &c in &self.nodes[id].children {
                    // O conteúdo de `<template>` é exposto como filhos do
                    // elemento na API pública (tal como na serialização HTML).
                    if matches!(self.nodes[c].kind, Kind::TemplateContents) {
                        for &gc in &self.nodes[c].children {
                            children.push(self.to_node(gc));
                        }
                    } else {
                        children.push(self.to_node(c));
                    }
                }
                Node::Element {
                    tag: tag.clone(),
                    attrs: attrs.clone(),
                    ns: *ns,
                    children,
                }
            }
            Kind::Text(t) => Node::Text(t.clone()),
            Kind::Comment(c) => Node::Comment(c.clone()),
            Kind::ProcessingInstruction { target, data } => Node::ProcessingInstruction {
                target: target.clone(),
                data: data.clone(),
            },
            Kind::TemplateContents => Node::Document(
                self.nodes[id]
                    .children
                    .iter()
                    .map(|&c| self.to_node(c))
                    .collect(),
            ),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Afe {
    Element(usize),
    Marker,
}

fn is_formatting(tag: &str) -> bool {
    matches!(
        tag,
        "a" | "b"
            | "big"
            | "code"
            | "em"
            | "font"
            | "i"
            | "nobr"
            | "s"
            | "small"
            | "strike"
            | "strong"
            | "tt"
            | "u"
    )
}

fn is_special(tag: &str) -> bool {
    matches!(
        tag,
        "address"
            | "applet"
            | "area"
            | "article"
            | "aside"
            | "base"
            | "basefont"
            | "bgsound"
            | "blockquote"
            | "body"
            | "br"
            | "button"
            | "caption"
            | "center"
            | "col"
            | "colgroup"
            | "command"
            | "dd"
            | "details"
            | "dir"
            | "div"
            | "dl"
            | "dt"
            | "embed"
            | "fieldset"
            | "figcaption"
            | "figure"
            | "footer"
            | "form"
            | "frame"
            | "frameset"
            | "h1"
            | "h2"
            | "h3"
            | "h4"
            | "h5"
            | "h6"
            | "head"
            | "header"
            | "hgroup"
            | "hr"
            | "html"
            | "iframe"
            | "image"
            | "img"
            | "input"
            | "isindex"
            | "li"
            | "link"
            | "listing"
            | "main"
            | "marquee"
            | "menu"
            | "meta"
            | "nav"
            | "noembed"
            | "noframes"
            | "noscript"
            | "object"
            | "ol"
            | "p"
            | "param"
            | "plaintext"
            | "pre"
            | "script"
            | "search"
            | "section"
            | "select"
            | "source"
            | "style"
            | "summary"
            | "table"
            | "tbody"
            | "td"
            | "template"
            | "textarea"
            | "tfoot"
            | "th"
            | "thead"
            | "title"
            | "tr"
            | "track"
            | "ul"
            | "wbr"
            | "xmp"
    )
}

fn is_scope_boundary(tag: &str) -> bool {
    matches!(
        tag,
        "applet"
            | "caption"
            | "html"
            | "marquee"
            | "object"
            | "select"
            | "table"
            | "td"
            | "template"
            | "th"
    )
}

fn is_implied_end(tag: &str) -> bool {
    matches!(
        tag,
        "dd" | "dt" | "li" | "optgroup" | "option" | "p" | "rb" | "rp" | "rt" | "rtc"
    )
}

/// Nome de atributo MathML não minúsculo (spec: `adjust MathML attributes`).
fn adjust_mathml_attrs(attrs: &mut HashMap<String, String>) {
    if let Some(v) = attrs.remove("definitionurl") {
        attrs.insert("definitionURL".to_string(), v);
    }
}

/// Nome de elemento SVG não minúsculo (spec: `adjust SVG tag names`).
fn adjust_svg_tag(tag: &str) -> &str {
    match tag {
        "altglyph" => "altGlyph",
        "altglyphdef" => "altGlyphDef",
        "altglyphitem" => "altGlyphItem",
        "animatecolor" => "animateColor",
        "animatemotion" => "animateMotion",
        "animatetransform" => "animateTransform",
        "clippath" => "clipPath",
        "feblend" => "feBlend",
        "fecolormatrix" => "feColorMatrix",
        "fecomponenttransfer" => "feComponentTransfer",
        "fecomposite" => "feComposite",
        "feconvolvematrix" => "feConvolveMatrix",
        "fediffuselighting" => "feDiffuseLighting",
        "fedisplacementmap" => "feDisplacementMap",
        "fedistantlight" => "feDistantLight",
        "fedropshadow" => "feDropShadow",
        "feflood" => "feFlood",
        "fefunca" => "feFuncA",
        "fefuncb" => "feFuncB",
        "fefuncg" => "feFuncG",
        "fefuncr" => "feFuncR",
        "fegaussianblur" => "feGaussianBlur",
        "feimage" => "feImage",
        "femerge" => "feMerge",
        "femergenode" => "feMergeNode",
        "femorphology" => "feMorphology",
        "feoffset" => "feOffset",
        "fepointlight" => "fePointLight",
        "fespecularlighting" => "feSpecularLighting",
        "fespotlight" => "feSpotLight",
        "fetile" => "feTile",
        "feturbulence" => "feTurbulence",
        "foreignobject" => "foreignObject",
        "glyphref" => "glyphRef",
        "lineargradient" => "linearGradient",
        "radialgradient" => "radialGradient",
        "textpath" => "textPath",
        _ => tag,
    }
}

fn svg_attr_name(name: &str) -> Option<&'static str> {
    Some(match name {
        "attributename" => "attributeName",
        "attributetype" => "attributeType",
        "basefrequency" => "baseFrequency",
        "baseprofile" => "baseProfile",
        "calcmode" => "calcMode",
        "clippathunits" => "clipPathUnits",
        "diffuseconstant" => "diffuseConstant",
        "edgemode" => "edgeMode",
        "filterunits" => "filterUnits",
        "glyphref" => "glyphRef",
        "gradienttransform" => "gradientTransform",
        "gradientunits" => "gradientUnits",
        "kernelmatrix" => "kernelMatrix",
        "kernelunitlength" => "kernelUnitLength",
        "keypoints" => "keyPoints",
        "keysplines" => "keySplines",
        "keytimes" => "keyTimes",
        "lengthadjust" => "lengthAdjust",
        "limitingconeangle" => "limitingConeAngle",
        "markerheight" => "markerHeight",
        "markerunits" => "markerUnits",
        "markerwidth" => "markerWidth",
        "maskcontentunits" => "maskContentUnits",
        "maskunits" => "maskUnits",
        "numoctaves" => "numOctaves",
        "pathlength" => "pathLength",
        "patterncontentunits" => "patternContentUnits",
        "patterntransform" => "patternTransform",
        "patternunits" => "patternUnits",
        "pointsatx" => "pointsAtX",
        "pointsaty" => "pointsAtY",
        "pointsatz" => "pointsAtZ",
        "preservealpha" => "preserveAlpha",
        "preserveaspectratio" => "preserveAspectRatio",
        "primitiveunits" => "primitiveUnits",
        "refx" => "refX",
        "refy" => "refY",
        "repeatcount" => "repeatCount",
        "repeatdur" => "repeatDur",
        "requiredextensions" => "requiredExtensions",
        "requiredfeatures" => "requiredFeatures",
        "specularconstant" => "specularConstant",
        "specularexponent" => "specularExponent",
        "spreadmethod" => "spreadMethod",
        "startoffset" => "startOffset",
        "stddeviation" => "stdDeviation",
        "stitchtiles" => "stitchTiles",
        "surfacescale" => "surfaceScale",
        "systemlanguage" => "systemLanguage",
        "tablevalues" => "tableValues",
        "targetx" => "targetX",
        "targety" => "targetY",
        "textlength" => "textLength",
        "viewbox" => "viewBox",
        "viewtarget" => "viewTarget",
        "xchannelselector" => "xChannelSelector",
        "ychannelselector" => "yChannelSelector",
        "zoomandpan" => "zoomAndPan",
        _ => return None,
    })
}

/// Nomes de atributos SVG não minúsculos (spec: `adjust SVG attributes`).
fn adjust_svg_attrs(attrs: &mut HashMap<String, String>) {
    let renames: Vec<(String, &'static str)> = attrs
        .keys()
        .filter_map(|k| svg_attr_name(k).map(|new| (k.clone(), new)))
        .collect();
    for (old, new) in renames {
        if let Some(v) = attrs.remove(&old) {
            attrs.insert(new.to_string(), v);
        }
    }
}

/// Start tags que fazem *breakout* do conteúdo foreign para HTML.
fn is_foreign_breakout_start(name: &str, attrs: &[(String, String)]) -> bool {
    match name {
        "b" | "big" | "blockquote" | "body" | "br" | "center" | "code" | "dd" | "div" | "dl"
        | "dt" | "em" | "embed" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "head" | "hr" | "i"
        | "img" | "li" | "listing" | "menu" | "meta" | "nobr" | "ol" | "p" | "pre" | "ruby"
        | "s" | "small" | "span" | "strong" | "strike" | "sub" | "sup" | "table" | "tt" | "u"
        | "ul" | "var" => true,
        "font" => attrs
            .iter()
            .any(|(k, _)| matches!(k.as_str(), "color" | "face" | "size")),
        _ => false,
    }
}

struct Builder {
    arena: Arena,
    open: Vec<usize>,
    afe: Vec<Afe>,
    mode: Mode,
    original_mode: Mode,
    template_modes: Vec<Mode>,
    head: Option<usize>,
    body: Option<usize>,
    form: Option<usize>,
    reprocess_depth: usize,
    foster: bool,
    quirks: bool,
    frameset_ok: bool,
    /// Ignorar um único LF imediatamente após `<pre>`, `<listing>` ou `<textarea>`.
    ignore_lf: bool,
    /// Mudança de estado do tokenizer pedida pelo tree builder.
    tokenizer_state: Option<TokenizerState>,
    /// Elemento de contexto destacado da árvore (fragment parsing).
    fragment_context: Option<usize>,
    /// O contexto do fragmento é um elemento `html` (cria head/body implícitos).
    fragment_html_root: bool,
    /// *Scripting flag* do parser (afeta `<noscript>` em `head`/`body`).
    scripting: bool,
}

impl Builder {
    fn new(scripting: bool) -> Self {
        let mut arena = Arena::new();
        let html = arena.make(Kind::Element {
            tag: "html".into(),
            attrs: HashMap::new(),
            ns: Namespace::Html,
        });
        arena.attach(0, None, html);
        Self {
            arena,
            open: vec![html],
            afe: Vec::new(),
            mode: Mode::Initial,
            original_mode: Mode::InBody,
            template_modes: Vec::new(),
            head: None,
            body: None,
            form: None,
            reprocess_depth: 0,
            foster: false,
            quirks: true,
            frameset_ok: true,
            ignore_lf: false,
            tokenizer_state: None,
            fragment_context: None,
            fragment_html_root: false,
            scripting,
        }
    }

    /// Inicializa o construtor para *fragment parsing* com o elemento de
    /// contexto indicado (destacado, fora da pilha de abertos).
    fn new_fragment(context_ns: Namespace, context_tag: &str, scripting: bool) -> Self {
        let mut b = Self::new(scripting);
        let ctx = b.arena.make(Kind::Element {
            tag: context_tag.to_string(),
            attrs: HashMap::new(),
            ns: context_ns,
        });
        b.fragment_context = Some(ctx);
        b.fragment_html_root = context_ns == Namespace::Html && context_tag == "html";
        if context_ns == Namespace::Html && context_tag == "template" {
            b.template_modes.push(Mode::InTemplate);
        }
        b.tokenizer_state = match (context_ns, context_tag) {
            (Namespace::Html, "title" | "textarea") => {
                Some(TokenizerState::FragmentText { rcdata: true })
            }
            (Namespace::Html, "style" | "xmp" | "iframe" | "noembed" | "noframes" | "script") => {
                Some(TokenizerState::FragmentText { rcdata: false })
            }
            (Namespace::Html, "noscript") if scripting => {
                Some(TokenizerState::FragmentText { rcdata: false })
            }
            (Namespace::Html, "plaintext") => Some(TokenizerState::Plaintext),
            _ => None,
        };
        b.reset_insertion_mode();
        b.original_mode = b.mode;
        b
    }

    fn current(&self) -> usize {
        *self.open.last().unwrap()
    }

    /// *Adjusted current node* da spec: o elemento de contexto quando a pilha
    /// só contém o `html` raiz (caso de fragmento); caso contrário o nó atual.
    fn adjusted_current(&self) -> usize {
        match self.fragment_context {
            Some(ctx) if self.open.len() == 1 => ctx,
            _ => self.current(),
        }
    }

    /// `true` se o elemento de contexto do fragmento é um elemento HTML com
    /// este nome local.
    fn fragment_context_is_html(&self, tag: &str) -> bool {
        self.fragment_context
            .is_some_and(|id| self.is_html(id) && self.arena.tag(id) == tag)
    }

    fn current_tag(&self) -> &str {
        self.arena.tag(self.current())
    }

    fn is_html(&self, id: usize) -> bool {
        self.arena.ns(id) == Namespace::Html
    }

    fn current_is_html(&self, tag: &str) -> bool {
        let id = self.current();
        self.is_html(id) && self.arena.tag(id) == tag
    }

    /// Elemento na categoria *special* (spec), atendendo ao namespace.
    fn is_special_node(&self, id: usize) -> bool {
        match self.arena.ns(id) {
            Namespace::Html => is_special(self.arena.tag(id)),
            Namespace::MathMl => matches!(
                self.arena.tag(id),
                "mi" | "mo" | "mn" | "ms" | "mtext" | "annotation-xml"
            ),
            Namespace::Svg => matches!(self.arena.tag(id), "foreignObject" | "desc" | "title"),
        }
    }

    fn is_scope_boundary_node(&self, id: usize) -> bool {
        match self.arena.ns(id) {
            Namespace::Html => is_scope_boundary(self.arena.tag(id)),
            Namespace::MathMl => matches!(
                self.arena.tag(id),
                "mi" | "mo" | "mn" | "ms" | "mtext" | "annotation-xml"
            ),
            Namespace::Svg => matches!(self.arena.tag(id), "foreignObject" | "desc" | "title"),
        }
    }

    fn is_mathml_text_ip(&self, id: usize) -> bool {
        self.arena.ns(id) == Namespace::MathMl
            && matches!(self.arena.tag(id), "mi" | "mo" | "mn" | "ms" | "mtext")
    }

    /// *HTML integration point* (MathML `annotation-xml` com encoding HTML,
    /// ou SVG `foreignObject`/`desc`/`title`).
    fn is_html_integration_point(&self, id: usize) -> bool {
        match self.arena.ns(id) {
            Namespace::Svg => matches!(self.arena.tag(id), "foreignObject" | "desc" | "title"),
            Namespace::MathMl => {
                self.arena.tag(id) == "annotation-xml"
                    && matches!(
                        &self.arena.nodes[id].kind,
                        Kind::Element { attrs, .. } if attrs.get("encoding").is_some_and(|v| {
                            v.eq_ignore_ascii_case("text/html")
                                || v.eq_ignore_ascii_case("application/xhtml+xml")
                        })
                    )
            }
            Namespace::Html => false,
        }
    }

    /// Id do nó `TemplateContents` de um elemento `<template>` HTML.
    fn template_contents_id(&self, id: usize) -> Option<usize> {
        if !(self.is_html(id) && self.arena.tag(id) == "template") {
            return None;
        }
        self.arena.nodes[id]
            .children
            .iter()
            .copied()
            .find(|&c| matches!(self.arena.nodes[c].kind, Kind::TemplateContents))
    }

    fn has_html_template(&self) -> bool {
        self.open
            .iter()
            .any(|&id| self.is_html(id) && self.arena.tag(id) == "template")
    }

    /// `true` quando o parser está a analisar conteúdo de `<template>`
    /// (inclui o caso de fragmento com contexto `template`).
    fn parsing_template_contents(&self) -> bool {
        self.has_html_template() || self.fragment_context_is_html("template")
    }

    /// *Appropriate place for inserting a node* com `overrideTarget` opcional.
    fn place_for(&self, target: usize) -> (usize, Option<usize>) {
        if self.foster
            && self.is_html(target)
            && matches!(
                self.arena.tag(target),
                "table" | "tbody" | "tfoot" | "thead" | "tr"
            )
        {
            if let Some(pos) = self.open.iter().rposition(|&n| {
                self.is_html(n) && matches!(self.arena.tag(n), "template" | "table")
            }) {
                let node = self.open[pos];
                if self.is_html(node) && self.arena.tag(node) == "template" {
                    if let Some(c) = self.template_contents_id(node) {
                        return (c, None);
                    }
                } else {
                    if let Some(parent) = self.arena.nodes[node].parent {
                        let parent = self.template_contents_id(parent).unwrap_or(parent);
                        return (parent, Some(node));
                    }
                    if pos > 0 {
                        let above = self.open[pos - 1];
                        let parent = self.template_contents_id(above).unwrap_or(above);
                        return (parent, None);
                    }
                }
            }
            return (self.open[0], None);
        }
        if let Some(c) = self.template_contents_id(target) {
            (c, None)
        } else {
            (target, None)
        }
    }

    fn appropriate_place(&self) -> (usize, Option<usize>) {
        self.place_for(self.current())
    }

    fn insert(&mut self, kind: Kind) -> usize {
        let (parent, before) = self.appropriate_place();
        let id = self.arena.make(kind);
        self.arena.attach(parent, before, id);
        id
    }

    fn insert_element(&mut self, tag: &str, attrs: HashMap<String, String>) -> usize {
        self.insert_foreign_element(tag, attrs, Namespace::Html)
    }

    fn insert_foreign_element(
        &mut self,
        tag: &str,
        attrs: HashMap<String, String>,
        ns: Namespace,
    ) -> usize {
        let id = self.insert(Kind::Element {
            tag: tag.to_string(),
            attrs,
            ns,
        });
        if ns == Namespace::Html && tag == "template" {
            let contents = self.arena.make(Kind::TemplateContents);
            self.arena.attach(id, None, contents);
        }
        self.open.push(id);
        id
    }

    fn insert_void(&mut self, tag: &str, attrs: HashMap<String, String>) {
        self.insert(Kind::Element {
            tag: tag.to_string(),
            attrs,
            ns: Namespace::Html,
        });
    }

    fn insert_text(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        self.insert(Kind::Text(text.to_string()));
    }

    fn insert_comment(&mut self, data: &str) {
        let id = self.arena.make(Kind::Comment(data.to_string()));
        if matches!(self.mode, Mode::Initial | Mode::BeforeHtml) {
            self.arena.attach(0, None, id);
        } else {
            let (parent, before) = self.appropriate_place();
            self.arena.attach(parent, before, id);
        }
    }

    /// Insere uma instrução de processamento no nó atual (ou no `Document`,
    /// nos modos `initial`/`before html`).
    fn insert_pi(&mut self, target: &str, data: &str) {
        let id = self.arena.make(Kind::ProcessingInstruction {
            target: target.to_string(),
            data: data.to_string(),
        });
        if matches!(self.mode, Mode::Initial | Mode::BeforeHtml) {
            self.arena.attach(0, None, id);
        } else {
            let (parent, before) = self.appropriate_place();
            self.arena.attach(parent, before, id);
        }
    }

    fn pop(&mut self) -> usize {
        self.open.pop().unwrap()
    }

    fn pop_until(&mut self, tag: &str) {
        while !self.current_is_html(tag) && self.open.len() > 1 {
            self.pop();
        }
        if self.current_is_html(tag) && self.open.len() > 1 {
            self.pop();
        }
    }

    fn in_scope(&self, tag: &str) -> bool {
        for &id in self.open.iter().rev() {
            if self.is_html(id) && self.arena.tag(id) == tag {
                return true;
            }
            if self.is_scope_boundary_node(id) {
                return false;
            }
        }
        false
    }

    fn node_in_scope(&self, id: usize) -> bool {
        for &n in self.open.iter().rev() {
            if n == id {
                return true;
            }
            if self.is_scope_boundary_node(n) {
                return false;
            }
        }
        false
    }

    fn in_button_scope(&self, tag: &str) -> bool {
        for &id in self.open.iter().rev() {
            if self.is_html(id) {
                let t = self.arena.tag(id);
                if t == tag {
                    return true;
                }
                if t == "button" {
                    return false;
                }
            }
            if self.is_scope_boundary_node(id) {
                return false;
            }
        }
        false
    }

    fn in_list_item_scope(&self, tag: &str) -> bool {
        for &id in self.open.iter().rev() {
            if self.is_html(id) {
                let t = self.arena.tag(id);
                if t == tag {
                    return true;
                }
                if t == "ol" || t == "ul" {
                    return false;
                }
            }
            if self.is_scope_boundary_node(id) {
                return false;
            }
        }
        false
    }

    fn in_table_scope(&self, tag: &str) -> bool {
        for &id in self.open.iter().rev() {
            if self.is_html(id) {
                let t = self.arena.tag(id);
                if t == tag {
                    return true;
                }
                if matches!(t, "html" | "table" | "template") {
                    return false;
                }
            }
        }
        false
    }

    fn generate_implied_end_tags(&mut self, exclude: Option<&str>) {
        while self.is_html(self.current())
            && is_implied_end(self.current_tag())
            && Some(self.current_tag()) != exclude
        {
            self.pop();
        }
    }

    fn generate_all_implied_end_tags_thoroughly(&mut self) {
        while self.is_html(self.current())
            && matches!(
                self.current_tag(),
                "caption"
                    | "colgroup"
                    | "dd"
                    | "dt"
                    | "li"
                    | "optgroup"
                    | "option"
                    | "p"
                    | "rb"
                    | "rp"
                    | "rt"
                    | "rtc"
                    | "tbody"
                    | "td"
                    | "tfoot"
                    | "th"
                    | "thead"
                    | "tr"
            )
        {
            self.pop();
        }
    }

    fn clear_afe_to_marker(&mut self) {
        while let Some(entry) = self.afe.last() {
            if *entry == Afe::Marker {
                self.afe.pop();
                break;
            }
            self.afe.pop();
        }
    }

    fn reconstruct_afe(&mut self) {
        if self.afe.is_empty()
            || self.afe.last() == Some(&Afe::Marker)
            || self
                .open
                .contains(&self.afe.last().unwrap().element().unwrap())
        {
            return;
        }
        let mut i = self.afe.len() - 1;
        loop {
            if i == 0 {
                break;
            }
            let Some(el) = self.afe[i - 1].element() else {
                break;
            };
            if self.open.contains(&el) {
                break;
            }
            i -= 1;
        }
        let _ = match &self.arena.nodes[self.afe[i].element().unwrap()].kind {
            Kind::Element { tag, attrs, .. } => (tag.clone(), attrs.clone()),
            _ => return,
        };
        while i < self.afe.len() {
            let Some(el) = self.afe[i].element() else {
                i += 1;
                continue;
            };
            let (tag, attrs, ns) = match &self.arena.nodes[el].kind {
                Kind::Element { tag, attrs, ns } => (tag.clone(), attrs.clone(), *ns),
                _ => {
                    i += 1;
                    continue;
                }
            };
            let new_id = self.insert_foreign_element(&tag, attrs, ns);
            // A entrada na lista passa a apontar para o clone reconstruído.
            self.afe[i] = Afe::Element(new_id);
            i += 1;
        }
    }

    fn push_afe(&mut self, id: usize) {
        // Noah's Ark clause: no máximo 3 elementos de formatação idênticos após o último marcador.
        let (tag, attrs, ns) = match &self.arena.nodes[id].kind {
            Kind::Element { tag, attrs, ns } => (tag.clone(), attrs.clone(), *ns),
            _ => {
                self.afe.push(Afe::Element(id));
                return;
            }
        };
        let start = self
            .afe
            .iter()
            .rposition(|&e| e == Afe::Marker)
            .map_or(0, |p| p + 1);
        let mut first = None;
        let mut count = 0;
        for idx in start..self.afe.len() {
            if let Afe::Element(n) = self.afe[idx]
                && self.arena.tag(n) == tag
                && self.arena.ns(n) == ns
                && matches!(
                    &self.arena.nodes[n].kind,
                    Kind::Element { attrs: a, .. } if *a == attrs
                )
            {
                if first.is_none() {
                    first = Some(idx);
                }
                count += 1;
            }
        }
        if count >= 3
            && let Some(i) = first
        {
            self.afe.remove(i);
        }
        self.afe.push(Afe::Element(id));
    }

    fn last_afe(&self, tag: &str) -> Option<usize> {
        for &entry in self.afe.iter().rev() {
            match entry {
                Afe::Marker => return None,
                Afe::Element(id) if self.arena.tag(id) == tag => return Some(id),
                _ => {}
            }
        }
        None
    }

    /// WHATWG / html5lib adoption agency algorithm.
    fn adoption_agency(&mut self, tag: &str) {
        for _ in 0..8 {
            let Some(fmt) = self.last_afe(tag) else {
                self.any_other_end_tag(tag);
                return;
            };
            let Some(fmt_pos) = self.open.iter().position(|&n| n == fmt) else {
                self.afe.retain(|&e| e != Afe::Element(fmt));
                return;
            };
            if !self.in_scope(tag) {
                return;
            }
            let furthest_block = self.open[fmt_pos..]
                .iter()
                .copied()
                .find(|&id| self.is_special_node(id));
            let Some(furthest_block) = furthest_block else {
                while self.open.len() > 1 {
                    let el = self.pop();
                    if el == fmt {
                        break;
                    }
                }
                self.afe.retain(|&e| e != Afe::Element(fmt));
                return;
            };
            let common_ancestor = self.open[fmt_pos - 1];
            let mut bookmark = self
                .afe
                .iter()
                .position(|&e| e == Afe::Element(fmt))
                .unwrap_or(0);
            let mut last_node = furthest_block;
            let mut node = furthest_block;
            let mut index = self.open.iter().position(|&n| n == node).unwrap();
            let mut inner = 0usize;
            let mut bookmark_moved = false;
            loop {
                inner += 1;
                if index == 0 {
                    break;
                }
                index -= 1;
                node = self.open[index];
                if node == fmt {
                    break;
                }
                // Após a 3.ª iteração, os elementos de formatação encontrados
                // deixam de ser reconstruídos (saem da lista de formatação).
                if inner > 3 {
                    self.afe.retain(|&e| e != Afe::Element(node));
                }
                if !self.afe.contains(&Afe::Element(node)) {
                    self.open.remove(index);
                    continue;
                }
                let clone = self.arena.clone_detached(node);
                if let Some(p) = self.afe.iter().position(|&e| e == Afe::Element(node)) {
                    self.afe[p] = Afe::Element(clone);
                    if !bookmark_moved {
                        bookmark = p + 1;
                        bookmark_moved = true;
                    }
                }
                self.open[index] = clone;
                self.arena.detach(last_node);
                self.arena.attach(clone, None, last_node);
                last_node = clone;
            }

            self.arena.detach(last_node);
            let (parent, before) = self.place_for(common_ancestor);
            self.arena.attach(parent, before, last_node);

            let fmt_clone = self.arena.clone_detached(fmt);
            self.arena.reparent_children(furthest_block, fmt_clone);
            self.arena.attach(furthest_block, None, fmt_clone);
            self.afe.retain(|&e| e != Afe::Element(fmt));
            let insert_at = bookmark.min(self.afe.len());
            self.afe.insert(insert_at, Afe::Element(fmt_clone));
            if let Some(p) = self.open.iter().position(|&n| n == fmt) {
                self.open.remove(p);
            }
            let fb_pos = self
                .open
                .iter()
                .position(|&n| n == furthest_block)
                .unwrap_or(0);
            self.open.insert(fb_pos + 1, fmt_clone);
        }
    }

    fn any_other_end_tag(&mut self, name: &str) {
        for idx in (0..self.open.len()).rev() {
            let id = self.open[idx];
            if self.is_html(id) && self.arena.tag(id) == name {
                self.generate_implied_end_tags(Some(name));
                while self.open.len() > idx {
                    self.pop();
                }
                return;
            }
            if self.is_special_node(id) {
                return;
            }
        }
    }

    fn close_p(&mut self) {
        self.generate_implied_end_tags(Some("p"));
        self.pop_until("p");
    }

    fn process_in_head(&mut self, token: Token) {
        match token {
            Token::Text(t) => {
                // U+0000 em <head> é ignorado; o espaço inicial fica no head,
                // o resto fecha o head e segue para "after head".
                let t = t.replace('\0', "");
                if t.is_empty() {
                    return;
                }
                let split = t.find(|c: char| !is_ascii_whitespace(c)).unwrap_or(t.len());
                let (prefix, rest) = t.split_at(split);
                if !prefix.is_empty() {
                    self.insert_text(prefix);
                }
                if rest.is_empty() {
                    return;
                }
                self.pop_until("head");
                self.mode = Mode::AfterHead;
                self.reprocess(Token::Text(rest.to_string()));
            }
            Token::Comment(c) => self.insert_comment(&c),
            Token::ProcessingInstruction { target, data } => self.insert_pi(&target, &data),
            Token::Doctype(_) => {}
            Token::StartTag {
                name,
                attrs,
                self_closing,
            } => match name.as_str() {
                "html" => self.process_in_body(Token::StartTag {
                    name,
                    attrs,
                    self_closing,
                }),
                "base" | "basefont" | "bgsound" | "link" | "meta" => {
                    self.insert_void(&name, attrs.into_iter().collect());
                }
                "title" | "style" | "noframes" | "script" => {
                    let attrs = attrs.into_iter().collect();
                    self.insert_element(&name, attrs);
                    self.tokenizer_state = Some(match name.as_str() {
                        "title" => TokenizerState::Rcdata("title".into()),
                        "script" => TokenizerState::Script,
                        other => TokenizerState::Rawtext(other.to_string()),
                    });
                    self.original_mode = self.mode;
                    self.mode = Mode::Text;
                }
                "noscript" if self.scripting => {
                    let attrs = attrs.into_iter().collect();
                    self.insert_element("noscript", attrs);
                    self.tokenizer_state = Some(TokenizerState::Rawtext("noscript".into()));
                    self.original_mode = self.mode;
                    self.mode = Mode::Text;
                }
                "noscript" => {
                    // Scripting desativado: o conteúdo de <noscript> em <head>
                    // é analisado no modo "in head noscript".
                    let attrs = attrs.into_iter().collect();
                    self.insert_element("noscript", attrs);
                    self.mode = Mode::InHeadNoscript;
                }
                "head" => {}
                "template" => {
                    self.insert_element("template", attrs.into_iter().collect());
                    self.afe.push(Afe::Marker);
                    self.frameset_ok = false;
                    self.mode = Mode::InTemplate;
                    self.template_modes.push(Mode::InTemplate);
                }
                _ => {
                    self.pop_until("head");
                    self.mode = Mode::AfterHead;
                    self.reprocess(Token::StartTag {
                        name,
                        attrs,
                        self_closing,
                    });
                }
            },
            Token::EndTag { name } => match name.as_str() {
                "head" => {
                    if let Some(h) = self.head
                        && let Some(p) = self.open.iter().position(|&n| n == h)
                    {
                        self.open.truncate(p);
                    }
                    self.mode = Mode::AfterHead;
                }
                "body" | "html" | "br" => {
                    self.pop_until("head");
                    self.mode = Mode::AfterHead;
                    self.reprocess(Token::EndTag { name });
                }
                "template" => self.end_template(),
                _ => {}
            },
        }
    }

    /// Modo "in head noscript" (scripting desativado): `<noscript>` em `<head>`
    /// aceita os elementos permitidos em head; qualquer outra coisa fecha o
    /// `noscript`, volta a "in head" e reprocessa o token.
    fn process_in_head_noscript(&mut self, token: Token) {
        match token {
            Token::Doctype(_) => {}
            Token::StartTag { ref name, .. } if name == "html" => self.process_in_body(token),
            Token::EndTag { ref name } if name == "noscript" => {
                if self.current_is_html("noscript") {
                    self.pop();
                }
                self.mode = Mode::InHead;
            }
            Token::Text(ref t) if t.chars().all(is_ascii_whitespace) => self.process_in_head(token),
            Token::Comment(_) | Token::ProcessingInstruction { .. } => self.process_in_head(token),
            Token::StartTag { ref name, .. }
                if matches!(
                    name.as_str(),
                    "basefont" | "bgsound" | "link" | "meta" | "noframes" | "style"
                ) =>
            {
                self.process_in_head(token);
            }
            Token::StartTag { ref name, .. } if matches!(name.as_str(), "head" | "noscript") => {}
            Token::EndTag { ref name } if name != "br" => {}
            other => {
                if self.current_is_html("noscript") {
                    self.pop();
                }
                self.mode = Mode::InHead;
                self.reprocess(other);
            }
        }
    }

    fn end_template(&mut self) {
        if !self.has_html_template() {
            return;
        }
        self.generate_all_implied_end_tags_thoroughly();
        while let Some(id) = self.open.pop() {
            if self.is_html(id) && self.arena.tag(id) == "template" {
                break;
            }
        }
        self.clear_afe_to_marker();
        self.template_modes.pop();
        self.reset_insertion_mode();
    }

    fn process_after_head(&mut self, token: Token) {
        match token {
            Token::Text(t) => {
                let t = t.replace('\0', "");
                if t.is_empty() {
                    return;
                }
                let split = t.find(|c: char| !is_ascii_whitespace(c)).unwrap_or(t.len());
                let (prefix, rest) = t.split_at(split);
                if !prefix.is_empty() {
                    // Espaço em "after head" entra no <html>, não no <head>.
                    self.insert_text(prefix);
                }
                if rest.is_empty() {
                    return;
                }
                let id = self.insert_element("body", HashMap::new());
                self.body = Some(id);
                self.mode = Mode::InBody;
                self.reprocess(Token::Text(rest.to_string()));
            }
            Token::Comment(c) => self.insert_comment(&c),
            Token::ProcessingInstruction { target, data } => self.insert_pi(&target, &data),
            Token::Doctype(_) => {}
            Token::StartTag {
                name,
                attrs,
                self_closing,
            } => match name.as_str() {
                "html" => self.process_in_body(Token::StartTag {
                    name,
                    attrs,
                    self_closing,
                }),
                "body" => {
                    let id = self.insert_element("body", attrs.into_iter().collect());
                    self.body = Some(id);
                    self.frameset_ok = false;
                    self.mode = Mode::InBody;
                }
                "frameset" => {
                    self.insert_element("frameset", attrs.into_iter().collect());
                    self.mode = Mode::InFrameset;
                }
                "base" | "basefont" | "bgsound" | "link" | "meta" | "noframes" | "script"
                | "style" | "template" | "title" => {
                    if let Some(head) = self.head {
                        self.open.push(head);
                    }
                    self.process_in_head(Token::StartTag {
                        name,
                        attrs,
                        self_closing,
                    });
                    if let Some(head) = self.head {
                        self.open.retain(|&n| n != head);
                    }
                }
                "head" => {}
                _ => {
                    let id = self.insert_element("body", HashMap::new());
                    self.body = Some(id);
                    self.frameset_ok = true;
                    self.mode = Mode::InBody;
                    self.reprocess(Token::StartTag {
                        name,
                        attrs,
                        self_closing,
                    });
                }
            },
            Token::EndTag { name } => match name.as_str() {
                "template" => self.process_in_head(Token::EndTag { name }),
                "body" | "html" | "br" => {
                    let id = self.insert_element("body", HashMap::new());
                    self.body = Some(id);
                    self.frameset_ok = true;
                    self.mode = Mode::InBody;
                    self.reprocess(Token::EndTag { name });
                }
                _ => {}
            },
        }
    }

    fn process_in_table(&mut self, token: Token) {
        match token {
            Token::Text(t) if !t.chars().all(is_ascii_whitespace) => {
                // Texto não vazio numa tabela é foster-parented pelas regras de
                // "in body" (o que reconstrói a lista de formatação ativa).
                self.foster = true;
                self.process_in_body(Token::Text(t));
                self.foster = false;
            }
            Token::Text(t) => self.insert_text(&t),
            Token::Comment(c) => self.insert_comment(&c),
            Token::ProcessingInstruction { target, data } => self.insert_pi(&target, &data),
            Token::Doctype(_) => {}
            Token::StartTag {
                name,
                attrs,
                self_closing,
            } => match name.as_str() {
                "caption" => {
                    self.clear_back_to_table_context("table");
                    self.afe.push(Afe::Marker);
                    self.insert_element("caption", attrs.into_iter().collect());
                    self.mode = Mode::InCaption;
                }
                "colgroup" => {
                    self.clear_back_to_table_context("table");
                    self.insert_element("colgroup", attrs.into_iter().collect());
                    self.mode = Mode::InColumnGroup;
                }
                "col" => {
                    self.clear_back_to_table_context("table");
                    self.insert_element("colgroup", HashMap::new());
                    self.mode = Mode::InColumnGroup;
                    self.reprocess(Token::StartTag {
                        name,
                        attrs,
                        self_closing,
                    });
                }
                "tbody" | "tfoot" | "thead" => {
                    self.clear_back_to_table_context("table");
                    self.insert_element(&name, attrs.into_iter().collect());
                    self.mode = Mode::InTableBody;
                }
                "td" | "th" | "tr" => {
                    self.clear_back_to_table_context("table");
                    self.insert_element("tbody", HashMap::new());
                    self.mode = Mode::InTableBody;
                    self.reprocess(Token::StartTag {
                        name,
                        attrs,
                        self_closing,
                    });
                }
                "table" => {
                    if self.in_table_scope("table") {
                        self.pop_until("table");
                        self.reset_insertion_mode();
                        self.reprocess(Token::StartTag {
                            name,
                            attrs,
                            self_closing,
                        });
                    }
                }
                "style" | "script" | "template" => self.process_in_head(Token::StartTag {
                    name,
                    attrs,
                    self_closing,
                }),
                "input" => {
                    let map: HashMap<String, String> = attrs.into_iter().collect();
                    let hidden = map
                        .get("type")
                        .is_some_and(|v| v.eq_ignore_ascii_case("hidden"));
                    self.foster = !hidden;
                    self.insert_void("input", map);
                    self.foster = false;
                }
                "form" => {
                    let parsing_template = self.parsing_template_contents();
                    if !(self.form.is_some() && !parsing_template) {
                        let id = self.insert_element("form", attrs.into_iter().collect());
                        if !parsing_template {
                            self.form = Some(id);
                        }
                        self.pop();
                    }
                }
                _ => {
                    self.foster = true;
                    self.process_in_body(Token::StartTag {
                        name,
                        attrs,
                        self_closing,
                    });
                    self.foster = false;
                }
            },
            Token::EndTag { name } => match name.as_str() {
                "table" => {
                    if self.in_table_scope("table") {
                        self.pop_until("table");
                        self.reset_insertion_mode();
                    }
                }
                "template" => self.process_in_head(Token::EndTag { name }),
                "body" | "caption" | "col" | "colgroup" | "html" | "tbody" | "td" | "tfoot"
                | "th" | "thead" | "tr" => {}
                _ => {
                    self.foster = true;
                    self.process_in_body(Token::EndTag { name });
                    self.foster = false;
                }
            },
        }
    }

    fn close_caption(&mut self) {
        self.generate_implied_end_tags(None);
        self.pop_until("caption");
        self.clear_afe_to_marker();
        self.mode = Mode::InTable;
    }

    fn process_in_caption(&mut self, token: Token) {
        match token {
            Token::EndTag { ref name } if name == "caption" => {
                if self.in_table_scope("caption") {
                    self.close_caption();
                }
            }
            Token::StartTag { ref name, .. }
                if matches!(
                    name.as_str(),
                    "caption"
                        | "col"
                        | "colgroup"
                        | "tbody"
                        | "td"
                        | "tfoot"
                        | "th"
                        | "thead"
                        | "tr"
                ) && self.in_table_scope("caption") =>
            {
                self.close_caption();
                self.reprocess(token);
            }
            Token::EndTag { ref name } if name == "table" => {
                if self.in_table_scope("caption") {
                    self.close_caption();
                    self.reprocess(token);
                }
            }
            Token::EndTag { ref name }
                if matches!(
                    name.as_str(),
                    "body"
                        | "col"
                        | "colgroup"
                        | "html"
                        | "tbody"
                        | "td"
                        | "tfoot"
                        | "th"
                        | "thead"
                        | "tr"
                ) => {}
            other => self.process_in_body(other),
        }
    }

    fn process_in_column_group(&mut self, token: Token) {
        match token {
            Token::Comment(c) => self.insert_comment(&c),
            Token::ProcessingInstruction { target, data } => self.insert_pi(&target, &data),
            Token::Doctype(_) => {}
            Token::StartTag {
                name,
                attrs,
                self_closing,
            } => match name.as_str() {
                "html" => self.process_in_body(Token::StartTag {
                    name,
                    attrs,
                    self_closing,
                }),
                "col" => self.insert_void("col", attrs.into_iter().collect()),
                "template" => self.process_in_head(Token::StartTag {
                    name,
                    attrs,
                    self_closing,
                }),
                _ => {
                    if self.current_is_html("colgroup") {
                        self.pop();
                        self.mode = Mode::InTable;
                        self.reprocess(Token::StartTag {
                            name,
                            attrs,
                            self_closing,
                        });
                    }
                }
            },
            Token::EndTag { name } => match name.as_str() {
                "colgroup" => {
                    if self.current_is_html("colgroup") {
                        self.pop();
                        self.mode = Mode::InTable;
                    }
                }
                "col" => {}
                "template" => self.process_in_head(Token::EndTag { name }),
                _ => {
                    if self.current_is_html("colgroup") {
                        self.pop();
                        self.mode = Mode::InTable;
                        self.reprocess(Token::EndTag { name });
                    }
                }
            },
            Token::Text(t) => {
                // O prefixo de espaços fica no <colgroup>; o resto fecha-o e
                // é reprocessado em "in table".
                let split = t.find(|c: char| !is_ascii_whitespace(c)).unwrap_or(t.len());
                let (prefix, rest) = t.split_at(split);
                if !prefix.is_empty() {
                    self.insert_text(prefix);
                }
                if rest.is_empty() {
                    return;
                }
                if self.current_is_html("colgroup") {
                    self.pop();
                    self.mode = Mode::InTable;
                    self.reprocess(Token::Text(rest.to_string()));
                }
            }
        }
    }

    fn clear_back_to_table_context(&mut self, tag: &str) {
        while !(self.is_html(self.current())
            && matches!(
                self.current_tag(),
                "table" | "template" | "html" | "tbody" | "tfoot" | "thead" | "tr"
            ))
        {
            self.pop();
        }
        let _ = tag;
    }

    fn process_in_table_body(&mut self, token: Token) {
        match token {
            Token::StartTag {
                name,
                attrs,
                self_closing,
            } => match name.as_str() {
                "tr" => {
                    self.clear_back_to_table_context("tbody");
                    self.insert_element("tr", attrs.into_iter().collect());
                    self.mode = Mode::InRow;
                }
                "th" | "td" => {
                    self.clear_back_to_table_context("tbody");
                    self.insert_element("tr", HashMap::new());
                    self.mode = Mode::InRow;
                    self.reprocess(Token::StartTag {
                        name,
                        attrs,
                        self_closing,
                    });
                }
                "caption" | "col" | "colgroup" | "tbody" | "tfoot" | "thead" => {
                    if self.in_table_scope("tbody")
                        || self.in_table_scope("thead")
                        || self.in_table_scope("tfoot")
                    {
                        self.clear_back_to_table_context("tbody");
                        self.pop();
                        self.mode = Mode::InTable;
                        self.reprocess(Token::StartTag {
                            name,
                            attrs,
                            self_closing,
                        });
                    }
                }
                _ => self.process_in_table(Token::StartTag {
                    name,
                    attrs,
                    self_closing,
                }),
            },
            Token::EndTag { name } => match name.as_str() {
                "tbody" | "tfoot" | "thead" => {
                    if self.in_table_scope(&name) {
                        self.clear_back_to_table_context(&name);
                        self.pop();
                        self.mode = Mode::InTable;
                    }
                }
                "table" => {
                    if self.in_table_scope("tbody")
                        || self.in_table_scope("thead")
                        || self.in_table_scope("tfoot")
                    {
                        self.clear_back_to_table_context("table");
                        self.pop();
                        self.mode = Mode::InTable;
                        self.reprocess(Token::EndTag { name });
                    }
                }
                "body" | "caption" | "col" | "colgroup" | "html" | "td" | "th" | "tr" => {}
                _ => self.process_in_table(Token::EndTag { name }),
            },
            other => self.process_in_table(other),
        }
    }

    fn process_in_row(&mut self, token: Token) {
        match token {
            Token::StartTag {
                name,
                attrs,
                self_closing,
            } => match name.as_str() {
                "th" | "td" => {
                    self.clear_back_to_table_context("tr");
                    self.insert_element(&name, attrs.into_iter().collect());
                    self.afe.push(Afe::Marker);
                    self.mode = Mode::InCell;
                }
                "caption" | "col" | "colgroup" | "tbody" | "tfoot" | "thead" | "tr" => {
                    if self.in_table_scope("tr") {
                        self.clear_back_to_table_context("tr");
                        self.pop();
                        self.mode = Mode::InTableBody;
                        self.reprocess(Token::StartTag {
                            name,
                            attrs,
                            self_closing,
                        });
                    }
                }
                _ => self.process_in_table(Token::StartTag {
                    name,
                    attrs,
                    self_closing,
                }),
            },
            Token::EndTag { name } => match name.as_str() {
                "tr" => {
                    if self.in_table_scope("tr") {
                        self.clear_back_to_table_context("tr");
                        self.pop();
                        self.mode = Mode::InTableBody;
                    }
                }
                "table" => {
                    if self.in_table_scope("tr") {
                        self.clear_back_to_table_context("tr");
                        self.pop();
                        self.mode = Mode::InTableBody;
                        self.reprocess(Token::EndTag { name });
                    }
                }
                "tbody" | "tfoot" | "thead" => {
                    if self.in_table_scope(&name) && self.in_table_scope("tr") {
                        self.clear_back_to_table_context("tr");
                        self.pop();
                        self.mode = Mode::InTableBody;
                        self.reprocess(Token::EndTag { name });
                    }
                }
                "body" | "caption" | "col" | "colgroup" | "html" | "td" | "th" => {}
                _ => self.process_in_table(Token::EndTag { name }),
            },
            other => self.process_in_table(other),
        }
    }

    fn close_cell(&mut self) {
        self.generate_implied_end_tags(None);
        while self.open.len() > 1 && !self.current_is_html("td") && !self.current_is_html("th") {
            self.pop();
        }
        if self.open.len() > 1 {
            self.pop();
        }
        self.clear_afe_to_marker();
        self.mode = Mode::InRow;
    }

    fn process_in_cell(&mut self, token: Token) {
        match token {
            Token::EndTag { name } if matches!(name.as_str(), "td" | "th") => {
                if self.in_table_scope(&name) {
                    self.generate_implied_end_tags(None);
                    self.pop_until(&name);
                    self.clear_afe_to_marker();
                    self.mode = Mode::InRow;
                }
            }
            Token::StartTag {
                name,
                attrs,
                self_closing,
            } if matches!(
                name.as_str(),
                "caption" | "col" | "colgroup" | "tbody" | "td" | "tfoot" | "th" | "thead" | "tr"
            ) && (self.in_table_scope("td") || self.in_table_scope("th")) =>
            {
                self.close_cell();
                self.reprocess(Token::StartTag {
                    name,
                    attrs,
                    self_closing,
                });
            }
            Token::EndTag { name }
                if matches!(
                    name.as_str(),
                    "body" | "caption" | "col" | "colgroup" | "html"
                ) => {}
            Token::EndTag { name }
                if matches!(name.as_str(), "table" | "tbody" | "tfoot" | "thead" | "tr")
                    && self.in_table_scope(&name) =>
            {
                self.close_cell();
                self.reprocess(Token::EndTag { name });
            }
            other => self.process_in_body(other),
        }
    }

    fn reset_insertion_mode(&mut self) {
        let mut last = false;
        let mut idx = self.open.len().saturating_sub(1);
        loop {
            let mut id = self.open[idx];
            if idx == 0 {
                last = true;
                if let Some(ctx) = self.fragment_context {
                    id = ctx;
                }
            }
            if self.is_html(id) {
                let tag = self.arena.tag(id);
                match tag {
                    "td" | "th" if !last => {
                        self.mode = Mode::InCell;
                        return;
                    }
                    "tr" => {
                        self.mode = Mode::InRow;
                        return;
                    }
                    "tbody" | "thead" | "tfoot" => {
                        self.mode = Mode::InTableBody;
                        return;
                    }
                    "caption" => {
                        self.mode = Mode::InCaption;
                        return;
                    }
                    "colgroup" => {
                        self.mode = Mode::InColumnGroup;
                        return;
                    }
                    "table" => {
                        self.mode = Mode::InTable;
                        return;
                    }
                    "template" => {
                        self.mode = self
                            .template_modes
                            .last()
                            .copied()
                            .unwrap_or(Mode::InTemplate);
                        return;
                    }
                    "head" if !last => {
                        self.mode = Mode::InHead;
                        return;
                    }
                    "body" => {
                        self.mode = Mode::InBody;
                        return;
                    }
                    "frameset" => {
                        self.mode = Mode::InFrameset;
                        return;
                    }
                    "html" => {
                        self.mode = if self.head.is_none() {
                            Mode::BeforeHead
                        } else {
                            Mode::AfterHead
                        };
                        return;
                    }
                    _ => {}
                }
            }
            if last || idx == 0 {
                self.mode = Mode::InBody;
                return;
            }
            idx -= 1;
        }
    }

    fn reprocess(&mut self, token: Token) {
        self.reprocess_depth += 1;
        assert!(
            self.reprocess_depth < 64,
            "reprocess loop em {:?}, mode {:?}",
            token,
            self.mode
        );
        self.step(token);
        self.reprocess_depth -= 1;
    }

    fn process_in_body(&mut self, token: Token) {
        match token {
            Token::StartTag {
                name,
                attrs,
                self_closing,
            } => {
                let attrs: HashMap<String, String> = attrs.into_iter().collect();
                match name.as_str() {
                    "html" => {
                        if !self.parsing_template_contents() {
                            for (k, v) in attrs {
                                if let Kind::Element {
                                    attrs: ref mut a, ..
                                } = self.arena.nodes[self.open[0]].kind
                                {
                                    a.entry(k).or_insert(v);
                                }
                            }
                        }
                    }
                    "base" | "basefont" | "bgsound" | "link" | "meta" | "noframes" | "script"
                    | "style" | "template" | "title" => {
                        self.process_in_head(Token::StartTag {
                            name,
                            attrs: attrs.into_iter().collect(),
                            self_closing,
                        });
                    }
                    "body" => {
                        let body_second = self.open.len() > 1
                            && self.is_html(self.open[1])
                            && self.arena.tag(self.open[1]) == "body";
                        if body_second && !self.parsing_template_contents() {
                            self.frameset_ok = false;
                            if let Some(b) = self.body
                                && let Kind::Element {
                                    attrs: ref mut a, ..
                                } = self.arena.nodes[b].kind
                            {
                                for (k, v) in attrs {
                                    a.entry(k).or_insert(v);
                                }
                            }
                        }
                    }
                    "address" | "article" | "aside" | "blockquote" | "center" | "details"
                    | "dialog" | "dir" | "div" | "dl" | "fieldset" | "figcaption" | "figure"
                    | "footer" | "header" | "hgroup" | "main" | "menu" | "nav" | "ol" | "p"
                    | "search" | "section" | "summary" | "ul" => {
                        if self.in_button_scope("p") {
                            self.close_p();
                        }
                        self.insert_element(&name, attrs);
                    }
                    "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                        if self.in_button_scope("p") {
                            self.close_p();
                        }
                        if self.is_html(self.current())
                            && matches!(self.current_tag(), "h1" | "h2" | "h3" | "h4" | "h5" | "h6")
                        {
                            self.pop();
                        }
                        self.insert_element(&name, attrs);
                    }
                    "pre" | "listing" => {
                        if self.in_button_scope("p") {
                            self.close_p();
                        }
                        self.insert_element(&name, attrs);
                        self.ignore_lf = true;
                        self.frameset_ok = false;
                    }
                    "form" => {
                        let parsing_template = self.parsing_template_contents();
                        if !(self.form.is_some() && !parsing_template) {
                            if self.in_button_scope("p") {
                                self.close_p();
                            }
                            let id = self.insert_element("form", attrs);
                            if !parsing_template {
                                self.form = Some(id);
                            }
                        }
                    }
                    "li" => {
                        self.frameset_ok = false;
                        for i in (0..self.open.len()).rev() {
                            let id = self.open[i];
                            let t = self.arena.tag(id).to_string();
                            if self.is_html(id) && t == "li" {
                                self.generate_implied_end_tags(Some("li"));
                                self.open.truncate(i);
                                break;
                            }
                            if self.is_special_node(id)
                                && !(self.is_html(id)
                                    && matches!(t.as_str(), "address" | "div" | "p"))
                            {
                                break;
                            }
                        }
                        if self.in_button_scope("p") {
                            self.close_p();
                        }
                        self.insert_element("li", attrs);
                    }
                    "dd" | "dt" => {
                        self.frameset_ok = false;
                        for i in (0..self.open.len()).rev() {
                            let id = self.open[i];
                            let t = self.arena.tag(id).to_string();
                            if self.is_html(id) && (t == "dd" || t == "dt") {
                                self.generate_implied_end_tags(Some(&t));
                                self.open.truncate(i);
                                break;
                            }
                            if self.is_special_node(id)
                                && !(self.is_html(id)
                                    && matches!(t.as_str(), "address" | "div" | "p"))
                            {
                                break;
                            }
                        }
                        if self.in_button_scope("p") {
                            self.close_p();
                        }
                        self.insert_element(&name, attrs);
                    }
                    "plaintext" => {
                        if self.in_button_scope("p") {
                            self.close_p();
                        }
                        self.insert_element("plaintext", attrs);
                        // O modo de inserção mantém-se (o tokenizer passa a
                        // emitir tudo o que resta como texto).
                        self.tokenizer_state = Some(TokenizerState::Plaintext);
                    }
                    "button" => {
                        if self.in_scope("button") {
                            self.generate_implied_end_tags(None);
                            self.pop_until("button");
                        }
                        self.reconstruct_afe();
                        self.insert_element("button", attrs);
                        self.frameset_ok = false;
                    }
                    "a" => {
                        if let Some(old) = self.last_afe("a") {
                            self.adoption_agency("a");
                            self.afe.retain(|&e| e != Afe::Element(old));
                            self.open.retain(|&n| n != old);
                        }
                        self.reconstruct_afe();
                        let id = self.insert_element("a", attrs);
                        self.push_afe(id);
                    }
                    "nobr" => {
                        self.reconstruct_afe();
                        if self.in_scope("nobr") {
                            self.adoption_agency("nobr");
                            self.reconstruct_afe();
                        }
                        let id = self.insert_element("nobr", attrs);
                        self.push_afe(id);
                    }
                    t if is_formatting(t) => {
                        self.reconstruct_afe();
                        let id = self.insert_element(&name, attrs);
                        self.push_afe(id);
                    }
                    "applet" | "marquee" | "object" => {
                        self.reconstruct_afe();
                        self.insert_element(&name, attrs);
                        self.afe.push(Afe::Marker);
                        self.frameset_ok = false;
                    }
                    "table" => {
                        // Em quirks mode a tabela não fecha um <p> aberto.
                        if !self.quirks && self.in_button_scope("p") {
                            self.close_p();
                        }
                        self.insert_element("table", attrs);
                        self.frameset_ok = false;
                        self.mode = Mode::InTable;
                    }
                    "frameset" => {
                        let body = (self.open.len() > 1
                            && self.is_html(self.open[1])
                            && self.arena.tag(self.open[1]) == "body")
                            .then(|| self.open[1]);
                        if let Some(body) = body
                            && self.frameset_ok
                        {
                            self.arena.detach(body);
                            self.body = None;
                            while self.open.len() > 1 {
                                self.pop();
                            }
                            self.insert_element("frameset", attrs);
                            self.mode = Mode::InFrameset;
                        }
                    }
                    "area" | "br" | "embed" | "img" | "keygen" | "wbr" => {
                        self.reconstruct_afe();
                        self.insert_void(&name, attrs);
                        self.frameset_ok = false;
                    }
                    "input" => {
                        // Num fragmento com contexto <select>, <input> é ignorado.
                        if self.fragment_context_is_html("select") {
                            return;
                        }
                        if self.in_scope("select") {
                            self.pop_until("select");
                        }
                        let hidden = attrs
                            .get("type")
                            .is_some_and(|v| v.eq_ignore_ascii_case("hidden"));
                        self.reconstruct_afe();
                        self.insert_void("input", attrs);
                        if !hidden {
                            self.frameset_ok = false;
                        }
                    }
                    "param" | "source" | "track" => self.insert_void(&name, attrs),
                    "hr" => {
                        if self.in_button_scope("p") {
                            self.close_p();
                        }
                        if self.in_scope("select") {
                            self.generate_implied_end_tags(None);
                        }
                        self.insert_void("hr", attrs);
                        self.frameset_ok = false;
                    }
                    "image" => {
                        self.reconstruct_afe();
                        self.insert_void("img", attrs);
                    }
                    "textarea" => {
                        self.insert_element("textarea", attrs);
                        self.tokenizer_state = Some(TokenizerState::Rcdata("textarea".into()));
                        self.ignore_lf = true;
                        self.frameset_ok = false;
                        self.original_mode = self.mode;
                        self.mode = Mode::Text;
                    }
                    "xmp" => {
                        if self.in_button_scope("p") {
                            self.close_p();
                        }
                        self.reconstruct_afe();
                        self.insert_element("xmp", attrs);
                        self.frameset_ok = false;
                        self.tokenizer_state = Some(TokenizerState::Rawtext("xmp".into()));
                        self.original_mode = self.mode;
                        self.mode = Mode::Text;
                    }
                    "iframe" => {
                        self.insert_element("iframe", attrs);
                        self.frameset_ok = false;
                        self.tokenizer_state = Some(TokenizerState::Rawtext("iframe".into()));
                        self.original_mode = self.mode;
                        self.mode = Mode::Text;
                    }
                    "noembed" => {
                        self.insert_element("noembed", attrs);
                        self.tokenizer_state = Some(TokenizerState::Rawtext("noembed".into()));
                        self.original_mode = self.mode;
                        self.mode = Mode::Text;
                    }
                    "noscript" if self.scripting => {
                        self.insert_element("noscript", attrs);
                        self.tokenizer_state = Some(TokenizerState::Rawtext("noscript".into()));
                        self.original_mode = self.mode;
                        self.mode = Mode::Text;
                    }
                    "math" => {
                        self.reconstruct_afe();
                        let mut map: HashMap<String, String> = attrs.into_iter().collect();
                        adjust_mathml_attrs(&mut map);
                        self.insert_foreign_element("math", map, Namespace::MathMl);
                        if self_closing {
                            self.pop();
                        }
                    }
                    "svg" => {
                        self.reconstruct_afe();
                        let mut map: HashMap<String, String> = attrs.into_iter().collect();
                        adjust_svg_attrs(&mut map);
                        self.insert_foreign_element("svg", map, Namespace::Svg);
                        if self_closing {
                            self.pop();
                        }
                    }
                    "select" => {
                        // Num fragmento com contexto <select>, o token é ignorado.
                        if self.fragment_context_is_html("select") {
                            return;
                        }
                        // Spec atual: <select> dentro de <select> apenas fecha o
                        // exterior; o novo token é ignorado.
                        if self.in_scope("select") {
                            self.pop_until("select");
                        } else {
                            self.reconstruct_afe();
                            self.insert_element("select", attrs);
                            self.frameset_ok = false;
                        }
                    }
                    "option" => {
                        if self.in_scope("select") {
                            self.generate_implied_end_tags(Some("optgroup"));
                        } else if self.current_is_html("option") {
                            self.pop();
                        }
                        self.reconstruct_afe();
                        self.insert_element("option", attrs);
                    }
                    "optgroup" => {
                        if self.in_scope("select") {
                            self.generate_implied_end_tags(None);
                        } else if self.current_is_html("option") {
                            self.pop();
                        }
                        self.reconstruct_afe();
                        self.insert_element("optgroup", attrs);
                    }
                    "rb" | "rtc" => {
                        if self.in_scope("ruby") {
                            self.generate_implied_end_tags(None);
                        }
                        self.insert_element(&name, attrs);
                    }
                    "rp" | "rt" => {
                        // "generate implied end tags, except for rtc elements"
                        if self.in_scope("ruby") {
                            self.generate_implied_end_tags(Some("rtc"));
                        }
                        self.insert_element(&name, attrs);
                    }
                    "caption" | "col" | "colgroup" | "frame" | "head" | "tbody" | "td"
                    | "tfoot" | "th" | "thead" | "tr" => {}
                    _ => {
                        self.reconstruct_afe();
                        self.insert_element(&name, attrs);
                    }
                }
            }
            Token::EndTag { name } => match name.as_str() {
                "template" => self.process_in_head(Token::EndTag { name }),
                "form" if self.parsing_template_contents() => {
                    if self.in_scope("form") {
                        self.generate_implied_end_tags(None);
                        self.pop_until("form");
                    }
                }
                "body" => {
                    if self.in_scope("body") {
                        self.mode = Mode::AfterBody;
                    }
                }
                "html" => {
                    if self.in_scope("body") {
                        self.mode = Mode::AfterBody;
                        self.reprocess(Token::EndTag { name });
                    }
                }
                "address" | "article" | "aside" | "blockquote" | "button" | "center"
                | "details" | "dialog" | "dir" | "div" | "dl" | "fieldset" | "figcaption"
                | "figure" | "footer" | "header" | "hgroup" | "listing" | "main" | "menu"
                | "nav" | "ol" | "pre" | "search" | "section" | "select" | "summary" | "ul" => {
                    if self.in_scope(&name) {
                        self.generate_implied_end_tags(None);
                        self.pop_until(&name);
                    }
                }
                "form" => {
                    let node = self.form.take();
                    if let Some(id) = node
                        && self.node_in_scope(id)
                    {
                        self.generate_implied_end_tags(None);
                        self.open.retain(|&n| n != id);
                    }
                }
                "p" => {
                    if !self.in_button_scope("p") {
                        self.insert_element("p", HashMap::new());
                    }
                    self.close_p();
                }
                "li" => {
                    if self.in_list_item_scope("li") {
                        self.generate_implied_end_tags(Some("li"));
                        self.pop_until("li");
                    }
                }
                "dd" | "dt" => {
                    if self.in_scope(&name) {
                        self.generate_implied_end_tags(Some(&name));
                        self.pop_until(&name);
                    }
                }
                "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                    if (0..self.open.len()).rev().any(|i| {
                        self.is_html(self.open[i])
                            && matches!(
                                self.arena.tag(self.open[i]),
                                "h1" | "h2" | "h3" | "h4" | "h5" | "h6"
                            )
                    }) {
                        self.generate_implied_end_tags(None);
                        while self.open.len() > 1
                            && !(self.is_html(self.current())
                                && matches!(
                                    self.current_tag(),
                                    "h1" | "h2" | "h3" | "h4" | "h5" | "h6"
                                ))
                        {
                            self.pop();
                        }
                        self.pop();
                    }
                }
                t if is_formatting(t) => self.adoption_agency(&name),
                "applet" | "marquee" | "object" => {
                    if self.in_scope(&name) {
                        self.generate_implied_end_tags(None);
                        self.pop_until(&name);
                        self.clear_afe_to_marker();
                    }
                }
                "br" => {
                    self.reconstruct_afe();
                    self.insert_void("br", HashMap::new());
                }
                "head" => {}
                _ => self.any_other_end_tag(&name),
            },
            Token::Text(text) => {
                // Na spec destes casos de teste, U+0000 em texto é ignorado.
                let text = text.replace('\0', "");
                if text.is_empty() {
                    return;
                }
                if text.chars().any(|c| !is_ascii_whitespace(c)) {
                    self.frameset_ok = false;
                }
                self.reconstruct_afe();
                self.insert_text(&text);
            }
            Token::Comment(c) => self.insert_comment(&c),
            Token::ProcessingInstruction { target, data } => self.insert_pi(&target, &data),
            Token::Doctype(_) => {}
        }
    }

    fn process_in_template(&mut self, token: Token) {
        match token {
            Token::Text(_)
            | Token::Comment(_)
            | Token::ProcessingInstruction { .. }
            | Token::Doctype(_) => self.process_in_body(token),
            Token::StartTag {
                name,
                attrs,
                self_closing,
            } => match name.as_str() {
                "base" | "basefont" | "bgsound" | "link" | "meta" | "noframes" | "script"
                | "style" | "template" | "title" => {
                    self.process_in_head(Token::StartTag {
                        name,
                        attrs,
                        self_closing,
                    });
                }
                _ => {
                    let new_mode = match name.as_str() {
                        "caption" | "colgroup" | "tbody" | "tfoot" | "thead" => Mode::InTable,
                        "col" => Mode::InColumnGroup,
                        "tr" => Mode::InTableBody,
                        "td" | "th" => Mode::InRow,
                        _ => Mode::InBody,
                    };
                    self.template_modes.pop();
                    self.template_modes.push(new_mode);
                    self.mode = new_mode;
                    self.reprocess(Token::StartTag {
                        name,
                        attrs,
                        self_closing,
                    });
                }
            },
            Token::EndTag { name } if name == "template" => {
                self.process_in_head(Token::EndTag { name });
            }
            Token::EndTag { .. } => {}
        }
    }

    fn process_in_frameset(&mut self, token: Token) {
        match token {
            Token::Text(t) => {
                // Só os caracteres de espaço ASCII são inseridos.
                let ws: String = t.chars().filter(|&c| is_ascii_whitespace(c)).collect();
                if !ws.is_empty() {
                    self.insert_text(&ws);
                }
            }
            Token::Comment(c) => self.insert_comment(&c),
            Token::ProcessingInstruction { target, data } => self.insert_pi(&target, &data),
            Token::Doctype(_) => {}
            Token::StartTag {
                name,
                attrs,
                self_closing,
            } => match name.as_str() {
                "html" => self.process_in_body(Token::StartTag {
                    name,
                    attrs,
                    self_closing,
                }),
                "frameset" => {
                    self.insert_element("frameset", attrs.into_iter().collect());
                }
                "frame" => self.insert_void("frame", attrs.into_iter().collect()),
                "noframes" => self.process_in_head(Token::StartTag {
                    name,
                    attrs,
                    self_closing,
                }),
                _ => {}
            },
            Token::EndTag { name } if name == "frameset" && self.current_tag() != "html" => {
                self.pop();
                if self.fragment_context.is_none() && self.current_tag() != "frameset" {
                    self.mode = Mode::AfterFrameset;
                }
            }
            _ => {}
        }
    }

    fn process_after_frameset(&mut self, token: Token) {
        match token {
            Token::Text(t) => {
                let ws: String = t.chars().filter(|&c| is_ascii_whitespace(c)).collect();
                if !ws.is_empty() {
                    self.insert_text(&ws);
                }
            }
            Token::Comment(c) => self.insert_comment(&c),
            Token::ProcessingInstruction { target, data } => self.insert_pi(&target, &data),
            Token::Doctype(_) => {}
            Token::StartTag {
                name,
                attrs,
                self_closing,
            } => match name.as_str() {
                "html" => self.process_in_body(Token::StartTag {
                    name,
                    attrs,
                    self_closing,
                }),
                "noframes" => self.process_in_head(Token::StartTag {
                    name,
                    attrs,
                    self_closing,
                }),
                _ => {}
            },
            Token::EndTag { name } if name == "html" => {
                self.mode = Mode::AfterAfterFrameset;
            }
            _ => {}
        }
    }

    fn process_after_after_frameset(&mut self, token: Token) {
        match token {
            Token::Comment(c) => {
                let id = self.arena.make(Kind::Comment(c));
                self.arena.attach(0, None, id);
            }
            Token::ProcessingInstruction { target, data } => {
                let id = self
                    .arena
                    .make(Kind::ProcessingInstruction { target, data });
                self.arena.attach(0, None, id);
            }
            Token::Doctype(_) => {}
            Token::StartTag {
                name,
                attrs,
                self_closing,
            } => match name.as_str() {
                "html" => self.process_in_body(Token::StartTag {
                    name,
                    attrs,
                    self_closing,
                }),
                "noframes" => self.process_in_head(Token::StartTag {
                    name,
                    attrs,
                    self_closing,
                }),
                _ => {}
            },
            Token::Text(t) if t.chars().all(is_ascii_whitespace) => {
                self.process_in_body(Token::Text(t));
            }
            _ => {}
        }
    }

    /// `<selectedcontent>` (select personalizável) espelha o conteúdo da
    /// opção selecionada (ou da primeira opção) do `<select>` que o contém.
    fn sync_selectedcontent(&mut self) {
        let selects: Vec<usize> = (0..self.arena.nodes.len())
            .filter(|&i| self.arena.tag(i) == "select")
            .collect();
        for sel in selects {
            let mut selectedcontent = None;
            let mut first_option = None;
            let mut selected_option = None;
            let mut stack = vec![sel];
            while let Some(id) = stack.pop() {
                if id != sel {
                    let tag = self.arena.tag(id).to_string();
                    if tag == "selectedcontent" {
                        if selectedcontent.is_none() {
                            selectedcontent = Some(id);
                        }
                        continue;
                    }
                    if tag == "option" {
                        if first_option.is_none() {
                            first_option = Some(id);
                        }
                        let is_selected = matches!(
                            &self.arena.nodes[id].kind,
                            Kind::Element { attrs, .. } if attrs.contains_key("selected")
                        );
                        if is_selected && selected_option.is_none() {
                            selected_option = Some(id);
                        }
                        continue;
                    }
                    if tag == "select" {
                        continue;
                    }
                }
                let kids = self.arena.nodes[id].children.clone();
                for &c in kids.iter().rev() {
                    stack.push(c);
                }
            }
            let (Some(sc), Some(opt)) = (selectedcontent, selected_option.or(first_option)) else {
                continue;
            };
            let old = std::mem::take(&mut self.arena.nodes[sc].children);
            for c in old {
                self.arena.nodes[c].parent = None;
            }
            let kids = self.arena.nodes[opt].children.clone();
            for c in kids {
                let clone = self.arena.deep_clone(c);
                self.arena.attach(sc, None, clone);
            }
        }
    }

    fn step(&mut self, token: Token) {
        let token = if self.ignore_lf {
            self.ignore_lf = false;
            match token {
                Token::Text(t) if t.starts_with('\n') => {
                    let rest = t[1..].to_string();
                    if rest.is_empty() {
                        return;
                    }
                    Token::Text(rest)
                }
                other => other,
            }
        } else {
            token
        };
        if self.use_foreign_rules(&token) {
            self.process_foreign(token);
        } else {
            self.process_html_token(token);
        }
    }

    /// Dispatcher da spec: decide se o token segue as regras de conteúdo
    /// foreign (SVG/MathML) ou as regras do modo de inserção HTML corrente.
    fn use_foreign_rules(&self, token: &Token) -> bool {
        let cur = self.adjusted_current();
        match self.arena.ns(cur) {
            Namespace::Html => false,
            Namespace::MathMl => {
                if self.is_mathml_text_ip(cur) {
                    match token {
                        Token::StartTag { name, .. } => {
                            if !matches!(name.as_str(), "mglyph" | "malignmark") {
                                return false;
                            }
                        }
                        Token::Text(_) => return false,
                        _ => {}
                    }
                }
                if self.arena.tag(cur) == "annotation-xml" {
                    if let Token::StartTag { name, .. } = token
                        && name == "svg"
                    {
                        return false;
                    }
                    if self.is_html_integration_point(cur)
                        && matches!(token, Token::StartTag { .. } | Token::Text(_))
                    {
                        return false;
                    }
                }
                true
            }
            Namespace::Svg => {
                !(matches!(self.arena.tag(cur), "foreignObject" | "desc" | "title")
                    && matches!(token, Token::StartTag { .. } | Token::Text(_)))
            }
        }
    }

    fn process_foreign(&mut self, token: Token) {
        match token {
            Token::Text(t) => {
                let mut out = String::new();
                let mut non_ws = false;
                for c in t.chars() {
                    if c == '\0' {
                        out.push('\u{FFFD}');
                    } else {
                        if !is_ascii_whitespace(c) {
                            non_ws = true;
                        }
                        out.push(c);
                    }
                }
                if non_ws {
                    self.frameset_ok = false;
                }
                self.insert_text(&out);
            }
            Token::Comment(c) => self.insert_comment(&c),
            Token::ProcessingInstruction { target, data } => self.insert_pi(&target, &data),
            Token::Doctype(_) => {}
            Token::StartTag {
                name,
                attrs,
                self_closing,
            } => {
                if is_foreign_breakout_start(&name, &attrs) {
                    self.foreign_breakout(Token::StartTag {
                        name,
                        attrs,
                        self_closing,
                    });
                    return;
                }
                let ns = self.arena.ns(self.adjusted_current());
                let mut map: HashMap<String, String> = attrs.into_iter().collect();
                let mut tag = name;
                match ns {
                    Namespace::MathMl => adjust_mathml_attrs(&mut map),
                    Namespace::Svg => {
                        tag = adjust_svg_tag(&tag).to_string();
                        adjust_svg_attrs(&mut map);
                    }
                    Namespace::Html => {}
                }
                self.insert_foreign_element(&tag, map, ns);
                if self_closing {
                    // Inclui o caso especial de `<script/>` em SVG: em ambos os
                    // casos o nó corrente é removido da pilha.
                    self.pop();
                }
            }
            Token::EndTag { name } => {
                if name == "br" || name == "p" {
                    self.foreign_breakout(Token::EndTag { name });
                } else if name == "script"
                    && self.arena.ns(self.current()) == Namespace::Svg
                    && self
                        .arena
                        .tag(self.current())
                        .eq_ignore_ascii_case("script")
                {
                    self.pop();
                } else {
                    self.foreign_end_tag(&name);
                }
            }
        }
    }

    /// *Breakout* do conteúdo foreign: encontra o último alvo HTML, HTML
    /// integration point ou MathML text integration point, fecha tudo acima e
    /// reprocessa o token nas regras HTML do modo corrente.
    fn foreign_breakout(&mut self, token: Token) {
        let mut target_idx = 0;
        for (i, &id) in self.open.iter().enumerate() {
            if self.is_html(id) || self.is_mathml_text_ip(id) || self.is_html_integration_point(id)
            {
                target_idx = i;
            }
        }
        self.open.truncate(target_idx + 1);
        self.process_html_token(token);
    }

    fn foreign_end_tag(&mut self, name: &str) {
        let mut idx = self.open.len() - 1;
        loop {
            if idx == 0 {
                return;
            }
            let id = self.open[idx];
            if self.arena.tag(id).eq_ignore_ascii_case(name) {
                self.open.truncate(idx);
                return;
            }
            idx -= 1;
            let id = self.open[idx];
            if !self.is_html(id) {
                continue;
            }
            self.process_html_token(Token::EndTag {
                name: name.to_string(),
            });
            return;
        }
    }

    fn process_html_token(&mut self, token: Token) {
        match self.mode {
            Mode::Initial => match token {
                Token::Text(t) if t.chars().all(is_ascii_whitespace) => {}
                Token::Comment(c) => self.insert_comment(&c),
                Token::ProcessingInstruction { target, data } => self.insert_pi(&target, &data),
                Token::Doctype(mode) => {
                    self.quirks = mode == DoctypeMode::Quirks;
                }
                other => {
                    self.mode = Mode::BeforeHtml;
                    self.reprocess(other);
                }
            },
            Mode::BeforeHtml => match token {
                Token::Doctype(_) => {}
                Token::Comment(c) => self.insert_comment(&c),
                Token::ProcessingInstruction { target, data } => self.insert_pi(&target, &data),
                Token::Text(t) if t.chars().all(is_ascii_whitespace) => {}
                Token::StartTag { name, attrs, .. } if name == "html" => {
                    if let Kind::Element {
                        attrs: ref mut a, ..
                    } = self.arena.nodes[self.open[0]].kind
                    {
                        a.extend(attrs);
                    }
                    self.mode = Mode::BeforeHead;
                }
                other => {
                    self.mode = Mode::BeforeHead;
                    self.reprocess(other);
                }
            },
            Mode::BeforeHead => match token {
                Token::Text(t) => {
                    // Espaço inicial e NUL antes do head não ficam na árvore.
                    let t = t.replace('\0', "");
                    let split = t.find(|c: char| !is_ascii_whitespace(c)).unwrap_or(t.len());
                    let rest = &t[split..];
                    if rest.is_empty() {
                        return;
                    }
                    let id = self.insert_element("head", HashMap::new());
                    self.head = Some(id);
                    self.mode = Mode::InHead;
                    self.reprocess(Token::Text(rest.to_string()));
                }
                Token::Comment(c) => self.insert_comment(&c),
                Token::ProcessingInstruction { target, data } => self.insert_pi(&target, &data),
                Token::Doctype(_) => {}
                Token::StartTag { name, attrs, .. } if name == "html" => {
                    let html = self.open[0];
                    if let Kind::Element {
                        attrs: ref mut a, ..
                    } = self.arena.nodes[html].kind
                    {
                        a.extend(attrs);
                    }
                    let id = self.insert_element("head", HashMap::new());
                    self.head = Some(id);
                    self.mode = Mode::InHead;
                }
                Token::StartTag { name, attrs, .. } if name == "head" => {
                    let id = self.insert_element("head", attrs.into_iter().collect());
                    self.head = Some(id);
                    self.mode = Mode::InHead;
                }
                Token::EndTag { ref name }
                    if matches!(name.as_str(), "head" | "body" | "html" | "br") =>
                {
                    let id = self.insert_element("head", HashMap::new());
                    self.head = Some(id);
                    self.mode = Mode::InHead;
                    self.reprocess(token);
                }
                // Qualquer outro end tag em "before head" é ignorado.
                Token::EndTag { .. } => {}
                other => {
                    let id = self.insert_element("head", HashMap::new());
                    self.head = Some(id);
                    self.mode = Mode::InHead;
                    self.reprocess(other);
                }
            },
            Mode::InHead => self.process_in_head(token),
            Mode::InHeadNoscript => self.process_in_head_noscript(token),
            Mode::AfterHead => self.process_after_head(token),
            Mode::InBody => self.process_in_body(token),
            Mode::Text => match token {
                Token::Text(t) => self.insert_text(&t),
                Token::EndTag { .. } | Token::StartTag { .. } => {
                    self.pop();
                    self.mode = self.original_mode;
                }
                Token::Comment(c) => self.insert_comment(&c),
                Token::ProcessingInstruction { target, data } => self.insert_pi(&target, &data),
                Token::Doctype(_) => {}
            },
            Mode::InTable => self.process_in_table(token),
            Mode::InColumnGroup => self.process_in_column_group(token),
            Mode::InCaption => self.process_in_caption(token),
            Mode::InTableBody => self.process_in_table_body(token),
            Mode::InRow => self.process_in_row(token),
            Mode::InCell => self.process_in_cell(token),
            Mode::InTemplate => self.process_in_template(token),
            Mode::InFrameset => self.process_in_frameset(token),
            Mode::AfterFrameset => self.process_after_frameset(token),
            Mode::AfterAfterFrameset => self.process_after_after_frameset(token),
            Mode::AfterBody | Mode::AfterAfterBody => match token {
                Token::Comment(c) => {
                    let root = self.open[0];
                    let id = self.arena.make(Kind::Comment(c));
                    self.arena.attach(root, None, id);
                }
                Token::ProcessingInstruction { target, data } => {
                    // A spec insere a PI diretamente no elemento <html>.
                    let root = self.open[0];
                    let id = self
                        .arena
                        .make(Kind::ProcessingInstruction { target, data });
                    self.arena.attach(root, None, id);
                }
                Token::Text(t) if t.chars().all(is_ascii_whitespace) => {
                    self.process_in_body(Token::Text(t));
                }
                Token::StartTag { ref name, .. } if name == "html" => {
                    self.process_in_body(token);
                }
                Token::EndTag { ref name } if name == "html" => {
                    // Em "after body", num fragmento o `</html>` é ignorado.
                    if !(self.mode == Mode::AfterBody && self.fragment_context.is_some()) {
                        self.mode = Mode::AfterAfterBody;
                    }
                }
                other => {
                    self.mode = Mode::InBody;
                    self.reprocess(other);
                }
            },
        }
    }

    fn finish(mut self) -> Node {
        // EOF: em modo Text, fecha o elemento raw e regressa ao modo anterior.
        if self.mode == Mode::Text {
            if self.open.len() > 1 {
                self.pop();
            }
            self.mode = self.original_mode;
        }
        // EOF: fecha os elementos abertos e cria <head>/<body> implícitos sob <html>.
        while self.open.len() > 1 {
            self.pop();
        }
        let frameset_mode = matches!(
            self.mode,
            Mode::InFrameset | Mode::AfterFrameset | Mode::AfterAfterFrameset
        );
        let fragment = self.fragment_context.is_some();
        // Num fragmento só o contexto `html` produz head/body implícitos.
        let implicit_structure = !fragment || self.fragment_html_root;
        if implicit_structure {
            if self.head.is_none() && !frameset_mode {
                let id = self.insert_element("head", HashMap::new());
                self.head = Some(id);
                self.pop();
            }
            if self.body.is_none() && !frameset_mode {
                let id = self.insert_element("body", HashMap::new());
                self.body = Some(id);
            }
        }
        self.sync_selectedcontent();
        let html = self.open[0];
        let children: Vec<Node> = if fragment {
            // O resultado do fragmento inclui texto, comentários e PI na raiz.
            self.arena.nodes[html]
                .children
                .iter()
                .map(|&c| self.arena.to_node(c))
                .collect()
        } else {
            // Document contém os filhos elemento de <html> (API atual).
            self.arena.nodes[html]
                .children
                .iter()
                .filter(|&&c| self.arena.is_el(c))
                .map(|&c| self.arena.to_node(c))
                .collect()
        };
        Node::Document(children)
    }
}

impl Afe {
    fn element(&self) -> Option<usize> {
        match self {
            Afe::Element(id) => Some(*id),
            Afe::Marker => None,
        }
    }
}

/// Constrói a árvore `Node` a partir do tokenizer incremental, aplicando as
/// mudanças de estado pedidas pelo tree builder (RCDATA/RAWTEXT/script/etc.).
pub(crate) fn build_from_tokenizer(tokenizer: &mut Tokenizer, scripting: bool) -> Node {
    let mut b = Builder::new(scripting);
    loop {
        let cdata_allowed = b.arena.ns(b.current()) != Namespace::Html;
        let Some(token) = tokenizer.next_token(cdata_allowed) else {
            break;
        };
        b.step(token);
        if let Some(state) = b.tokenizer_state.take() {
            tokenizer.switch_to(state);
        }
    }
    b.finish()
}

/// Constrói o fragmento a partir do tokenizer, aplicando o estado inicial de
/// tokenização ditado pelo elemento de contexto.
pub(crate) fn build_fragment_from_tokenizer(
    tokenizer: &mut Tokenizer,
    context_ns: Namespace,
    context_tag: &str,
    scripting: bool,
) -> Node {
    let mut b = Builder::new_fragment(context_ns, context_tag, scripting);
    if let Some(state) = b.tokenizer_state.take() {
        tokenizer.switch_to(state);
    }
    loop {
        let cdata_allowed = b.arena.ns(b.adjusted_current()) != Namespace::Html;
        let Some(token) = tokenizer.next_token(cdata_allowed) else {
            break;
        };
        b.step(token);
        if let Some(state) = b.tokenizer_state.take() {
            tokenizer.switch_to(state);
        }
    }
    b.finish()
}
