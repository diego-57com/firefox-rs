//! DOM do Gecko: árvore indexada, atributos e despacho de eventos (bubbling).

use std::collections::HashMap;

use crate::parser::{Namespace, Node as ParsedNode};

pub type NodeId = usize;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NodeKind {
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
}

#[derive(Debug, Clone)]
pub struct Event {
    pub kind: String,
    pub target: NodeId,
    pub bubbles: bool,
    pub data: Option<String>,
}

type Listener = Box<dyn Fn(&Event)>;

/// Árvore DOM com identificadores estáveis e registo de listeners.
pub struct Dom {
    nodes: Vec<NodeKind>,
    parent: Vec<Option<NodeId>>,
    children: Vec<Vec<NodeId>>,
    listeners: HashMap<(NodeId, String), Vec<Listener>>,
    root: NodeId,
}

impl Dom {
    pub fn from_parser(parsed: &ParsedNode) -> Self {
        let mut dom = Self {
            nodes: Vec::new(),
            parent: Vec::new(),
            children: Vec::new(),
            listeners: HashMap::new(),
            root: 0,
        };
        dom.root = dom.build(parsed, None);
        dom
    }

    fn build(&mut self, node: &ParsedNode, parent: Option<NodeId>) -> NodeId {
        let kind = match node {
            ParsedNode::Document(_) => NodeKind::Document,
            ParsedNode::Element { tag, attrs, ns, .. } => NodeKind::Element {
                tag: tag.clone(),
                attrs: attrs.clone(),
                ns: *ns,
            },
            ParsedNode::Text(t) => NodeKind::Text(t.clone()),
            ParsedNode::Comment(c) => NodeKind::Comment(c.clone()),
            ParsedNode::ProcessingInstruction { target, data } => NodeKind::ProcessingInstruction {
                target: target.clone(),
                data: data.clone(),
            },
        };
        let id = self.nodes.len();
        self.nodes.push(kind);
        self.parent.push(parent);
        self.children.push(Vec::new());
        let child_ids: Vec<NodeId> = node
            .children()
            .iter()
            .map(|c| self.build(c, Some(id)))
            .collect();
        self.children[id] = child_ids;
        id
    }

    pub fn root(&self) -> NodeId {
        self.root
    }

    pub fn kind(&self, id: NodeId) -> &NodeKind {
        &self.nodes[id]
    }

    pub fn parent(&self, id: NodeId) -> Option<NodeId> {
        self.parent[id]
    }

    pub fn children(&self, id: NodeId) -> &[NodeId] {
        &self.children[id]
    }

    pub fn tag(&self, id: NodeId) -> Option<&str> {
        match &self.nodes[id] {
            NodeKind::Element { tag, .. } => Some(tag.as_str()),
            _ => None,
        }
    }

    pub fn attrs(&self, id: NodeId) -> Option<&HashMap<String, String>> {
        match &self.nodes[id] {
            NodeKind::Element { attrs, .. } => Some(attrs),
            _ => None,
        }
    }

    /// Substitui o conteúdo de um nó de texto (usado pelos bindings JS).
    pub fn replace_text(&mut self, id: NodeId, text: String) {
        if matches!(self.nodes[id], NodeKind::Text(_)) {
            self.nodes[id] = NodeKind::Text(text);
        }
    }

    /// Define/remove um atributo de um elemento.
    pub fn set_attr(&mut self, id: NodeId, name: String, value: String) {
        if let NodeKind::Element { attrs, .. } = &mut self.nodes[id] {
            attrs.insert(name, value);
        }
    }

    pub fn remove_attr(&mut self, id: NodeId, name: &str) {
        if let NodeKind::Element { attrs, .. } = &mut self.nodes[id] {
            attrs.remove(name);
        }
    }

    /// Cria um elemento solto (sem pai), para `createElement` + `appendChild`.
    pub fn create_element(&mut self, tag: &str) -> NodeId {
        let id = self.nodes.len();
        self.nodes.push(NodeKind::Element {
            tag: tag.to_ascii_lowercase(),
            attrs: HashMap::new(),
            ns: Namespace::Html,
        });
        self.parent.push(None);
        self.children.push(Vec::new());
        id
    }

    /// Cria um nó de texto solto, para `createTextNode`.
    pub fn create_text(&mut self, text: &str) -> NodeId {
        let id = self.nodes.len();
        self.nodes.push(NodeKind::Text(text.to_string()));
        self.parent.push(None);
        self.children.push(Vec::new());
        id
    }

    /// Anexa um nó existente a `parent`, destacando-o do pai anterior.
    pub fn append_child(&mut self, parent: NodeId, child: NodeId) {
        if let Some(old) = self.parent[child] {
            self.children[old].retain(|&c| c != child);
        }
        self.parent[child] = Some(parent);
        self.children[parent].push(child);
    }

    pub fn remove_child(&mut self, parent: NodeId, child: NodeId) {
        if self.parent[child] == Some(parent) {
            self.children[parent].retain(|&c| c != child);
            self.parent[child] = None;
        }
    }

    /// Substitui todo o conteúdo de um nó por um único nó de texto.
    pub fn set_text_content(&mut self, id: NodeId, text: String) {
        for c in std::mem::take(&mut self.children[id]) {
            self.parent[c] = None;
        }
        if !text.is_empty() {
            let child = self.create_text(&text);
            self.parent[child] = Some(id);
            self.children[id].push(child);
        }
    }

    /// Cria e anexa um elemento a um nó pai, devolvendo o seu `NodeId`.
    pub fn append_element(&mut self, parent: NodeId, tag: &str) -> NodeId {
        let id = self.nodes.len();
        self.nodes.push(NodeKind::Element {
            tag: tag.to_string(),
            attrs: Default::default(),
            ns: Namespace::Html,
        });
        self.parent.push(Some(parent));
        self.children.push(Vec::new());
        self.children[parent].push(id);
        id
    }

    /// Cria e anexa um nó de texto a um nó pai, devolvendo o seu `NodeId`.
    pub fn append_text(&mut self, parent: NodeId, text: &str) -> NodeId {
        let id = self.nodes.len();
        self.nodes.push(NodeKind::Text(text.to_string()));
        self.parent.push(Some(parent));
        self.children.push(Vec::new());
        self.children[parent].push(id);
        id
    }

    /// Define o título do documento, criando `<head><title>` se não existir.
    pub fn set_title_text(&mut self, text: String) {
        let title = match self.query_selector("title") {
            Some(id) => id,
            None => {
                let head = match self.query_selector("head") {
                    Some(id) => id,
                    None => self.append_element(self.root, "head"),
                };
                self.append_element(head, "title")
            }
        };
        if let Some(&child) = self.children[title].first()
            && matches!(self.nodes[child], NodeKind::Text(_))
        {
            self.nodes[child] = NodeKind::Text(text);
            return;
        }
        self.append_text(title, &text);
    }

    /// Cadeia de ancestrais do nó (inclusive), do raiz até ao alvo.
    pub fn ancestor_chain(&self, id: NodeId) -> Vec<NodeId> {
        let mut chain = Vec::new();
        let mut cur = Some(id);
        while let Some(n) = cur {
            chain.push(n);
            cur = self.parent[n];
        }
        chain.reverse();
        chain
    }

    /// Irmão anterior imediato, se existir.
    pub fn prev_sibling(&self, id: NodeId) -> Option<NodeId> {
        let p = self.parent[id]?;
        let pos = self.children[p].iter().position(|&c| c == id)?;
        if pos == 0 {
            None
        } else {
            Some(self.children[p][pos - 1])
        }
    }

    pub fn add_event_listener<F>(&mut self, node: NodeId, kind: &str, handler: F)
    where
        F: Fn(&Event) + 'static,
    {
        self.listeners
            .entry((node, kind.to_string()))
            .or_default()
            .push(Box::new(handler));
    }

    /// Despacha um evento com captura implícita, fase de alvo e bubbling.
    pub fn dispatch_event(&self, target: NodeId, kind: &str, bubbles: bool, data: Option<String>) {
        let event = Event {
            kind: kind.to_string(),
            target,
            bubbles,
            data,
        };
        let mut current = Some(target);
        while let Some(id) = current {
            if let Some(list) = self.listeners.get(&(id, kind.to_string())) {
                for handler in list {
                    handler(&event);
                }
            }
            if !bubbles {
                break;
            }
            current = self.parent[id];
        }
    }

    fn matches_simple(&self, id: NodeId, sel: &str) -> bool {
        let Some(NodeKind::Element { tag, attrs, .. }) = self.nodes.get(id) else {
            return false;
        };
        if let Some(cls) = sel.strip_prefix('.') {
            attrs
                .get("class")
                .is_some_and(|c| c.split_whitespace().any(|x| x == cls))
        } else if let Some(ident) = sel.strip_prefix('#') {
            attrs.get("id").map(String::as_str) == Some(ident)
        } else {
            tag == sel
        }
    }

    /// Pesquisa por seletor (`tag`, `.classe`, `#id` e descendentes), por ordem documental.
    pub fn query_selector_all(&self, selector: &str) -> Vec<NodeId> {
        let parts: Vec<&str> = selector.split_whitespace().collect();
        if parts.is_empty() {
            return Vec::new();
        }
        let mut out = Vec::new();
        for id in 0..self.nodes.len() {
            if !self.matches_simple(id, parts[parts.len() - 1]) {
                continue;
            }
            // Verifica os ancestrais contra os seletores anteriores, da direita para a esquerda.
            let mut wanted = parts.len() - 1;
            let mut cur = self.parent[id];
            while wanted > 0 {
                let Some(p) = cur else {
                    break;
                };
                if self.matches_simple(p, parts[wanted - 1]) {
                    wanted -= 1;
                }
                cur = self.parent[p];
            }
            if wanted == 0 {
                out.push(id);
            }
        }
        out
    }

    pub fn query_selector(&self, selector: &str) -> Option<NodeId> {
        self.query_selector_all(selector).into_iter().next()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser;

    #[test]
    fn builds_tree_and_queries() {
        let dom = Dom::from_parser(&parser::parse("<div id='a'><p class='x'>Olá</p></div>"));
        let p = dom.query_selector(".x").unwrap();
        assert_eq!(dom.tag(p), Some("p"));
        let div = dom.query_selector("#a").unwrap();
        assert_eq!(dom.parent(p), Some(div));
        assert_eq!(dom.tag(div), Some("div"));
        assert_eq!(dom.prev_sibling(p), None);
    }

    #[test]
    fn event_bubbles_to_ancestors() {
        use std::sync::{Arc, Mutex};
        let mut dom = Dom::from_parser(&parser::parse("<div><button>ok</button></div>"));
        let seen = Arc::new(Mutex::new(Vec::new()));
        let seen_div = seen.clone();
        let div = dom.query_selector("div").unwrap();
        dom.add_event_listener(div, "click", move |e| {
            seen_div.lock().unwrap().push(e.target);
        });
        let btn = dom.query_selector("button").unwrap();
        dom.dispatch_event(btn, "click", true, None);
        assert_eq!(*seen.lock().unwrap(), vec![btn]);
        seen.lock().unwrap().clear();
        dom.dispatch_event(btn, "click", false, None);
        assert!(seen.lock().unwrap().is_empty());
    }
}
