//! The tree `HtmlConverter::createDOMDocument()` builds:
//! `loadHTML('<?xml encoding="UTF-8">' . $html)` (the compatibility tools, libxml2
//! 2.9.14's HTML parser), without the document type and the processing
//! instructions outside of code, with everything moved into one `<body>`.
//!
//! Nodes link to their neighbours, as libxml's do, so moving and replacing
//! one takes the same time however many siblings it has. A node taken out of
//! the tree stays in [`Dom`], as PHP still holds it, with its children.
//!
//! Upstream: league/html-to-markdown src/HtmlConverter.php

use std::cell::Cell;
use std::iter;

use php2rs_compatibility_tools::dom_html::{self as html, Kind as HtmlKind, LoadError};

use crate::{encodings, preceding_markdown};

/// A node id: the index in the document's nodes.
pub type NodeId = usize;

/// The document node.
const DOCUMENT: NodeId = 0;

/// What a node is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Kind {
    Document,
    Element {
        name: String,
        attributes: Vec<(String, String)>,
    },
    Text(String),
    Cdata(String),
    Comment(String),
    ProcessingInstruction {
        target: String,
        /// None where the target is all there is.
        data: Option<String>,
    },
}

/// A node of the tree.
#[derive(Debug)]
struct Node {
    kind: Kind,
    parent: Option<NodeId>,
    first_child: Option<NodeId>,
    last_child: Option<NodeId>,
    previous: Option<NodeId>,
    next: Option<NodeId>,
    /// `SiblingPositionCache` of the node's children: one that was already
    /// converted, and its position.
    counted: Cell<Option<(NodeId, i64)>>,
    /// For long text, all of it that matters to what comes after.
    shortened: Option<String>,
    /// `AROUND_BLOCK`: whether the element had a block-level one in it, which
    /// its children do not tell once those have been converted.
    is_around_block: bool,
    /// `LIST_NUMBER`: the number of an item in a list with its own numbering.
    list_number: Option<i64>,
}

/// The document.
#[derive(Debug)]
pub struct Dom {
    nodes: Vec<Node>,
}

impl Dom {
    /// An empty document.
    pub fn new() -> Self {
        let mut dom = Self { nodes: Vec::new() };
        dom.create(Kind::Document);
        dom
    }

    /// `createDOMDocument($html)`.
    ///
    /// # Errors
    ///
    /// php2rust-dom-html's, for an empty document.
    pub fn parse(source: &[u8]) -> Result<Self, LoadError> {
        let parsed = encodings::load_html(source)?.document;
        let mut dom = Self::new();
        dom.copy_children(&parsed, 0, DOCUMENT, false);
        dom.move_content_into_body();
        dom.replace_misplaced_comments();
        Ok(dom)
    }

    /// The nodes of the parsed document. `removeEncodingHint()`,
    /// `removeDoctype()` and `removeProcessingInstructions()`: those are
    /// left out, other than processing instructions inside of code.
    fn copy_children(
        &mut self,
        parsed: &html::Document,
        from: html::NodeId,
        to: NodeId,
        inside_code: bool,
    ) {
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
                HtmlKind::Text(t) => Kind::Text(t.clone()),
                HtmlKind::Cdata(t) => Kind::Cdata(t.clone()),
                HtmlKind::Comment(c) => Kind::Comment(c.clone()),
                HtmlKind::ProcessingInstruction { target, data } if inside_code => {
                    Kind::ProcessingInstruction {
                        target: target.clone(),
                        data: data.clone(),
                    }
                }
                HtmlKind::Document
                | HtmlKind::DocumentType { .. }
                | HtmlKind::ProcessingInstruction { .. } => continue,
            };
            let is_code = matches!(&kind, Kind::Element { name, .. } if matches!(name.as_str(), "pre" | "code"));
            let id = self.create(kind);
            self.append(to, id);
            self.copy_children(parsed, child, id, inside_code || is_code);
        }
    }

    // The tree

    /// A node outside of the tree.
    pub fn create(&mut self, kind: Kind) -> NodeId {
        let shortened = match &kind {
            Kind::Text(text) => preceding_markdown::shorten(text),
            _ => None,
        };
        self.nodes.push(Node {
            kind,
            parent: None,
            first_child: None,
            last_child: None,
            previous: None,
            next: None,
            counted: Cell::new(None),
            shortened,
            is_around_block: false,
            list_number: None,
        });
        self.nodes.len() - 1
    }

    pub fn kind(&self, id: NodeId) -> &Kind {
        &self.nodes[id].kind
    }

    pub fn parent(&self, id: NodeId) -> Option<NodeId> {
        self.nodes[id].parent
    }

    pub fn first_child(&self, id: NodeId) -> Option<NodeId> {
        self.nodes[id].first_child
    }

    pub fn last_child(&self, id: NodeId) -> Option<NodeId> {
        self.nodes[id].last_child
    }

    pub fn previous_sibling(&self, id: NodeId) -> Option<NodeId> {
        self.nodes[id].previous
    }

    pub fn next_sibling(&self, id: NodeId) -> Option<NodeId> {
        self.nodes[id].next
    }

    pub fn is_marked_as_around_block(&self, id: NodeId) -> bool {
        self.nodes[id].is_around_block
    }

    /// `markAsAroundBlock($isAroundBlock)`.
    pub fn mark_as_around_block(&mut self, id: NodeId, is_around_block: bool) {
        self.nodes[id].is_around_block = is_around_block;
    }

    /// `getAttribute(Element::LIST_NUMBER)`.
    pub fn list_number(&self, id: NodeId) -> Option<i64> {
        self.nodes[id].list_number
    }

    pub fn set_list_number(&mut self, id: NodeId, number: i64) {
        self.nodes[id].list_number = Some(number);
    }

    pub(crate) fn counted_children(&self, id: NodeId) -> &Cell<Option<(NodeId, i64)>> {
        &self.nodes[id].counted
    }

    pub fn children(&self, id: NodeId) -> impl Iterator<Item = NodeId> + '_ {
        iter::successors(self.first_child(id), |&child| self.next_sibling(child))
    }

    /// The current text of a node which has been converted.
    pub fn converted_text(&self, id: NodeId) -> Option<&str> {
        match self.kind(id) {
            Kind::Text(text) => Some(text),
            _ => None,
        }
    }

    /// The text of a text node, or only the end of a long one: many elements
    /// can come after the same one.
    pub fn end_of_text(&self, id: NodeId) -> Option<&str> {
        let text = self.converted_text(id)?;
        Some(self.nodes[id].shortened.as_deref().unwrap_or(text))
    }

    /// `$node->nodeValue = $text`, for a text node.
    pub fn set_text(&mut self, id: NodeId, text: String) {
        self.nodes[id].shortened = preceding_markdown::shorten(&text);
        self.nodes[id].kind = Kind::Text(text);
    }

    /// `removeChildren()`.
    pub fn remove_children(&mut self, id: NodeId) {
        while let Some(child) = self.first_child(id) {
            self.detach(child);
        }
    }

    /// The nodes above this one, nearest first.
    pub fn ancestors(&self, id: NodeId) -> impl Iterator<Item = NodeId> + '_ {
        iter::successors(self.parent(id), |&node| self.parent(node))
    }

    /// The siblings before this one, nearest first.
    pub fn preceding_siblings(&self, id: NodeId) -> impl Iterator<Item = NodeId> + '_ {
        iter::successors(self.previous_sibling(id), |&node| {
            self.previous_sibling(node)
        })
    }

    /// The siblings after this one, nearest first.
    pub fn following_siblings(&self, id: NodeId) -> impl Iterator<Item = NodeId> + '_ {
        iter::successors(self.next_sibling(id), |&node| self.next_sibling(node))
    }

    /// The node after this one in document order.
    pub fn next_node(&self, id: NodeId) -> Option<NodeId> {
        self.first_child(id).or_else(|| {
            iter::once(id)
                .chain(self.ancestors(id))
                .find_map(|node| self.next_sibling(node))
        })
    }

    /// Takes the node out of the tree.
    pub fn detach(&mut self, id: NodeId) {
        let Node {
            parent,
            previous,
            next,
            ..
        } = self.nodes[id];
        if let Some(previous) = previous {
            self.nodes[previous].next = next;
        } else if let Some(parent) = parent {
            self.nodes[parent].first_child = next;
        }
        if let Some(next) = next {
            self.nodes[next].previous = previous;
        } else if let Some(parent) = parent {
            self.nodes[parent].last_child = previous;
        }
        let node = &mut self.nodes[id];
        node.parent = None;
        node.previous = None;
        node.next = None;
    }

    /// `appendChild($node)`.
    pub fn append(&mut self, parent: NodeId, id: NodeId) {
        self.detach(id);
        let last = self.nodes[parent].last_child.replace(id);
        self.nodes[id].parent = Some(parent);
        self.nodes[id].previous = last;
        match last {
            Some(last) => self.nodes[last].next = Some(id),
            None => self.nodes[parent].first_child = Some(id),
        }
    }

    /// `insertBefore($node, $reference)`, where the reference is in a tree.
    pub fn insert_before(&mut self, id: NodeId, reference: NodeId) {
        self.detach(id);
        let Node {
            parent, previous, ..
        } = self.nodes[reference];
        self.nodes[id].parent = parent;
        self.nodes[id].previous = previous;
        self.nodes[id].next = Some(reference);
        self.nodes[reference].previous = Some(id);
        if let Some(previous) = previous {
            self.nodes[previous].next = Some(id);
        } else if let Some(parent) = parent {
            self.nodes[parent].first_child = Some(id);
        }
    }

    /// `html_entity_decode($document->saveHTML())` of the converted document,
    /// which is the Markdown of its root: decoding undoes the escaping of
    /// text. Control characters are the exception: libxml leaves out those of
    /// ASCII, and writes the others as references which PHP does not decode.
    pub fn markdown(&self) -> String {
        let mut out = String::new();
        for id in self.children(DOCUMENT) {
            for c in self.value(id).chars() {
                match c {
                    '\t' | '\n' | '\r' | '\x7F' => out.push(c),
                    '\u{80}'..='\u{9F}' => {
                        out.push_str("&#");
                        out.push_str(&u32::from(c).to_string());
                        out.push(';');
                    }
                    c if c.is_control() => {}
                    c => out.push(c),
                }
            }
        }
        out
    }

    // createDOMDocument()

    fn is_element(&self, id: NodeId) -> bool {
        matches!(self.nodes[id].kind, Kind::Element { .. })
    }

    /// Every node of the tree, in document order.
    pub fn descendants(&self) -> impl Iterator<Item = NodeId> + '_ {
        iter::successors(Some(DOCUMENT), |&id| self.next_node(id))
    }

    /// `getElementsByTagName($name)->item(0)`.
    pub fn first_named(&self, name: &str) -> Option<NodeId> {
        self.descendants()
            .find(|&id| self.is_element(id) && self.tag_name(id) == name)
    }

    /// `moveContentIntoBody()`: what is after `</body>` or `</html>` is
    /// parsed outside of the first body, or into another root element, and
    /// moves to the end of the first body.
    fn move_content_into_body(&mut self) {
        let roots: Vec<NodeId> = self
            .children(DOCUMENT)
            .filter(|&id| self.is_element(id))
            .collect();
        let mut body = None;
        for &root in &roots {
            let is_first = root == roots[0];
            let mut child = self.first_child(root);
            while let Some(id) = child {
                child = self.next_sibling(id);
                if let Some(body) = body {
                    self.move_into(body, id);
                } else if self.tag_name(id) == "body" {
                    body = Some(id);
                    if !is_first {
                        self.append(roots[0], id);
                    }
                } else if !is_first {
                    self.move_into(roots[0], id);
                }
            }
            if !is_first {
                self.detach(root);
            }
        }
    }

    fn move_into(&mut self, parent: NodeId, id: NodeId) {
        if !matches!(self.tag_name(id), "head" | "body") {
            self.append(parent, id);
            return;
        }
        self.move_children(parent, id);
        self.detach(id);
    }

    /// Moves the children of one node to the end of another.
    pub fn move_children(&mut self, parent: NodeId, from: NodeId) {
        while let Some(child) = self.first_child(from) {
            self.append(parent, child);
        }
    }

    /// `replaceMisplacedComments()`: the comments at the root of the
    /// document move to the start of the body, or of the head if that is all
    /// there is, in their order.
    fn replace_misplaced_comments(&mut self) {
        let Some(parent) = ["body", "head", "html"]
            .iter()
            .find_map(|name| self.first_named(name))
        else {
            return;
        };
        let misplaced: Vec<NodeId> = self
            .children(DOCUMENT)
            .filter(|&id| matches!(self.nodes[id].kind, Kind::Comment(_)))
            .collect();
        let first = self.first_child(parent);
        for id in misplaced {
            match first {
                Some(first) => self.insert_before(id, first),
                None => self.append(parent, id),
            }
        }
    }

    /// `hasMalformedTable()`: whether any part of a table is somewhere other
    /// than where the table converter expects it.
    pub fn has_malformed_table(&self, comments_are_kept: bool) -> bool {
        self.is_malformed(DOCUMENT, false) || (comments_are_kept && self.has_comment_in_table())
    }

    fn is_malformed(&self, id: NodeId, inside_table: bool) -> bool {
        let element_name = |id: NodeId| {
            if self.is_element(id) {
                self.tag_name(id)
            } else {
                ""
            }
        };
        let parent = element_name(id);
        let inside_table = inside_table || parent == "table";
        self.children(id).any(|child| {
            let is_misplaced = match self.kind(child) {
                Kind::Element { name, .. } => {
                    let name = name.as_str();
                    (match name {
                        "table" => inside_table,
                        "tr" => !matches!(parent, "table" | "thead" | "tbody" | "tfoot"),
                        "col" => !inside_table,
                        "td" | "th" => parent != "tr",
                        "caption" | "colgroup" | "thead" | "tbody" | "tfoot" => parent != "table",
                        _ => false,
                    }) || match parent {
                        "table" => !matches!(
                            name,
                            "caption" | "colgroup" | "thead" | "tbody" | "tfoot" | "tr"
                        ),
                        "thead" | "tbody" | "tfoot" => name != "tr",
                        "tr" => !matches!(name, "td" | "th"),
                        "colgroup" => name != "col",
                        "col" => true,
                        _ => false,
                    }
                }
                Kind::ProcessingInstruction { .. } => is_table_structure(parent),
                _ => false,
            };
            is_misplaced || self.is_malformed(child, inside_table)
        })
    }

    fn has_comment_in_table(&self) -> bool {
        self.descendants().any(|id| {
            matches!(self.kind(id), Kind::Comment(_))
                && self.parent_tag(id).is_some_and(is_table_structure)
        })
    }
}

/// The elements of a table which have no content of their own.
fn is_table_structure(name: &str) -> bool {
    matches!(
        name,
        "table" | "thead" | "tbody" | "tfoot" | "tr" | "colgroup" | "col"
    )
}
