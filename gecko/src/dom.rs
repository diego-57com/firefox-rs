//! DOM do Gecko: árvore indexada, atributos e despacho de eventos (bubbling).

use std::collections::HashMap;

use crate::parser::Node as ParsedNode;

pub type NodeId = usize;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NodeKind {
    Document,
    Element {
        tag: String,
        attrs: HashMap<String, String>,
    },
    Text(String),
    Comment(String),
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
            ParsedNode::Element { tag, attrs, .. } => NodeKind::Element {
                tag: tag.clone(),
                attrs: attrs.clone(),
            },
            ParsedNode::Text(t) => NodeKind::Text(t.clone()),
            ParsedNode::Comment(c) => NodeKind::Comment(c.clone()),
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

    /// Cria e anexa um elemento a um nó pai, devolvendo o seu `NodeId`.
    pub fn append_element(&mut self, parent: NodeId, tag: &str) -> NodeId {
        let id = self.nodes.len();
        self.nodes.push(NodeKind::Element {
            tag: tag.to_string(),
            attrs: Default::default(),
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
        if let Some(&child) = self.children[title].first() {
            if matches!(self.nodes[child], NodeKind::Text(_)) {
                self.nodes[child] = NodeKind::Text(text);
                return;
            }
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

    /// Pesquisa simples por seletor (`tag`, `.classe`, `#id`).
    pub fn query_selector(&self, selector: &str) -> Option<NodeId> {
        let sel = selector.trim();
        for id in 0..self.nodes.len() {
            let Some((tag, attrs)) = (match &self.nodes[id] {
                NodeKind::Element { tag, attrs } => Some((tag.as_str(), attrs)),
                _ => None,
            }) else {
                continue;
            };
            let matches = if let Some(cls) = sel.strip_prefix('.') {
                attrs
                    .get("class")
                    .map(|c| c.split_whitespace().any(|x| x == cls))
                    .unwrap_or(false)
            } else if let Some(ident) = sel.strip_prefix('#') {
                attrs.get("id").map(String::as_str) == Some(ident)
            } else {
                tag == sel
            };
            if matches {
                return Some(id);
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser;

    #[test]
    fn builds_tree_and_queries() {
        let dom = Dom::from_parser(&parser::parse(
            "<div id='a'><p class='x'>Olá</p></div>",
        ));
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
