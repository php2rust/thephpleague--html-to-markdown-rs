//! The tree `HtmlConverter::createDOMDocument()` builds:
//! `loadHTML('<?xml encoding="UTF-8">' . $html)` (php2rust-dom-html, libxml2
//! 2.9.14's HTML parser), then `replaceMisplacedComments()`.
//!
//! The converters see elements, text and comments; `<script>` and `<style>`
//! content (libxml's CDATA sections) is text to them too. Processing
//! instructions and the document type are outside `<html>`, where the
//! conversion starts, and are left out.
//!
//! Upstream: league/html-to-markdown src/HtmlConverter.php

use std::mem;

use php_dom_html::{self as html, Kind as HtmlKind, LoadError};

/// A node id: the index in [`Dom::nodes`].
pub type NodeId = usize;

/// What a node is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Kind {
    Document,
    Element {
        name: String,
        attributes: Vec<(String, String)>,
    },
    Text(String),
    Comment(String),
}

/// A node of the tree.
#[derive(Debug, Clone)]
pub struct Node {
    pub kind: Kind,
    pub parent: Option<NodeId>,
    pub children: Vec<NodeId>,
}

/// The document: node 0 is the document node.
#[derive(Debug, Clone)]
pub struct Dom {
    pub nodes: Vec<Node>,
    /// `getElementsByTagName('html')->item(0)`.
    pub html: Option<NodeId>,
}

/// PHP's `trim()` characters.
pub const fn is_php_space(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\n' | b'\r' | b'\0' | 0x0b)
}

impl Dom {
    /// `createDOMDocument($html)`.
    ///
    /// # Errors
    ///
    /// php2rust-dom-html's refusal: a `<meta>` charset libxml would decode
    /// with iconv, in front of non-ASCII bytes.
    pub fn parse(source: &[u8]) -> Result<Self, LoadError> {
        let mut input = b"<?xml encoding=\"UTF-8\">".to_vec();
        input.extend_from_slice(source);
        let parsed = html::load_html(&input)?;
        let mut dom = Self {
            nodes: vec![Node {
                kind: Kind::Document,
                parent: None,
                children: Vec::new(),
            }],
            html: None,
        };
        dom.copy_children(&parsed, 0, 0);
        dom.html = dom.first_named(0, "html");
        dom.replace_misplaced_comments();
        Ok(dom)
    }

    fn copy_children(&mut self, parsed: &html::Document, from: html::NodeId, to: NodeId) {
        for &child in parsed.children(from) {
            let kind = match parsed.kind(child) {
                HtmlKind::Element { name, attributes } => Kind::Element {
                    name: name.clone(),
                    // A loaded document's values are UTF-8 (the parser
                    // decodes its input), so nothing is replaced.
                    attributes: attributes
                        .iter()
                        .map(|a| {
                            (
                                a.name.clone(),
                                String::from_utf8_lossy(a.value()).into_owned(),
                            )
                        })
                        .collect(),
                },
                HtmlKind::Text(t) | HtmlKind::Cdata(t) => Kind::Text(t.clone()),
                HtmlKind::Comment(c) => Kind::Comment(c.clone()),
                HtmlKind::Document
                | HtmlKind::DocumentType { .. }
                | HtmlKind::ProcessingInstruction { .. } => continue,
            };
            let id = self.push(kind, to);
            self.copy_children(parsed, child, id);
        }
    }

    fn push(&mut self, kind: Kind, parent: NodeId) -> NodeId {
        self.nodes.push(Node {
            kind,
            parent: Some(parent),
            children: Vec::new(),
        });
        let id = self.nodes.len() - 1;
        self.nodes[parent].children.push(id);
        id
    }

    /// The element name of a node.
    pub fn name(&self, id: NodeId) -> Option<&str> {
        match &self.nodes[id].kind {
            Kind::Element { name, .. } => Some(name),
            _ => None,
        }
    }

    /// `getElementsByTagName($name)->item(0)` under `id`, in document
    /// order.
    fn first_named(&self, id: NodeId, name: &str) -> Option<NodeId> {
        self.nodes[id].children.iter().find_map(|&c| {
            if self.name(c) == Some(name) {
                Some(c)
            } else {
                self.first_named(c, name)
            }
        })
    }

    /// `replaceMisplacedComments()`: the comments at the root of the
    /// document move to the start of the first `<body>`, in their order.
    fn replace_misplaced_comments(&mut self) {
        let Some(body) = self.first_named(0, "body") else {
            return;
        };
        let comments: Vec<NodeId> = self.nodes[0]
            .children
            .iter()
            .copied()
            .filter(|&c| matches!(self.nodes[c].kind, Kind::Comment(_)))
            .collect();
        if comments.is_empty() {
            return;
        }
        self.nodes[0].children.retain(|c| !comments.contains(c));
        for &c in &comments {
            self.nodes[c].parent = Some(body);
        }
        let rest = mem::take(&mut self.nodes[body].children);
        self.nodes[body].children = comments;
        self.nodes[body].children.extend(rest);
    }
}
