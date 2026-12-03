//! The tree `DOMDocument::loadHTML()` builds, as `HtmlConverter` sees it.
//!
//! html5ever (through scraper) parses the HTML. PHP's DOM uses libxml's
//! HTML 4 parser, whose tree differs from an HTML5 parser's in ways the
//! converters see; this module adjusts html5ever's tree to the one PHP
//! 8.4.27 with libxml 2.9.14 builds (recorded: `tests/data/markdown_extra.json`):
//!
//! - text before any element, when the source has no `<body>` tag, is in
//!   an implied `<p>` that the next block element closes;
//! - `<head>`, `<body>` and `<tbody>` exist only when the source has the
//!   tag or something to put in them (`<head>`, `<body>`);
//! - blank text directly in `<html>` or `<head>` is dropped;
//! - comments outside `<body>` are moved into it, the ones before it first
//!   (`HtmlConverter::replaceMisplacedComments()` and libxml's handling of
//!   end tags);
//! - a document with no element and no text has no `<html>` element;
//! - bytes that are not UTF-8 are read as ISO-8859-1;
//! - an end tag closes the formatting elements (`<b>`, `<em>`, ...)
//!   still open inside its element, and a `<p>` or heading start tag
//!   closes the open font style elements, where an HTML5 parser would
//!   reopen them for the text that follows;
//! - the newline after a `<pre>` start tag is kept;
//! - element and attribute names are lowercase.
//!
//! Other differences between the two parsers' trees (html5ever's
//! adoption agency and foster parenting, HTML5 elements closing `<p>`)
//! stay: README.md lists them.
//!
//! Upstream: none

use std::{mem, str};

use scraper::{Html, Node as ScraperNode};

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
    /// The `<html>` element, if the document has one.
    pub html: Option<NodeId>,
}

/// The elements that close an implied `<p>` (libxml's HTML 4 elements
/// that end a paragraph).
const CLOSES_P: &[&str] = &[
    "address",
    "blockquote",
    "body",
    "caption",
    "center",
    "col",
    "colgroup",
    "dd",
    "dir",
    "div",
    "dl",
    "dt",
    "form",
    "frameset",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "head",
    "hr",
    "li",
    "listing",
    "menu",
    "ol",
    "p",
    "pre",
    "table",
    "tbody",
    "td",
    "tfoot",
    "th",
    "thead",
    "title",
    "tr",
    "ul",
    "xmp",
];

/// PHP's `trim()` characters.
pub const fn is_php_space(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\n' | b'\r' | b'\0' | 0x0b)
}

fn is_blank(s: &str) -> bool {
    s.bytes().all(is_php_space)
}

/// Whether the source has a `<name` start tag (any case).
fn has_tag(source: &str, name: &str) -> bool {
    let bytes = source.as_bytes();
    let mut i = 0;
    while let Some(pos) = bytes[i..].iter().position(|&b| b == b'<') {
        let start = i + pos + 1;
        let end = start + name.len();
        if bytes.len() >= end
            && bytes[start..end].eq_ignore_ascii_case(name.as_bytes())
            && bytes
                .get(end)
                .is_none_or(|&b| matches!(b, b' ' | b'\t' | b'\n' | b'\r' | 0x0c | b'>' | b'/'))
        {
            return true;
        }
        i = start;
    }
    false
}

/// The source with a second newline after each `<pre>` start tag that a
/// newline follows: HTML5 parsers drop that newline, libxml keeps it.
fn keep_pre_newlines(source: &str) -> String {
    let bytes = source.as_bytes();
    let mut out = String::with_capacity(source.len());
    let mut copied = 0;
    let mut i = 0;
    while let Some(pos) = bytes[i..].iter().position(|&b| b == b'<') {
        let start = i + pos;
        i = start + 1;
        let name_end = start + 4;
        if bytes.len() < name_end
            || !bytes[start + 1..name_end].eq_ignore_ascii_case(b"pre")
            || !bytes
                .get(name_end)
                .is_some_and(|&b| matches!(b, b' ' | b'\t' | b'\n' | b'\r' | 0x0c | b'>' | b'/'))
        {
            continue;
        }
        let Some(close) = bytes[name_end..].iter().position(|&b| b == b'>') else {
            break;
        };
        let after = name_end + close + 1;
        if matches!(bytes.get(after), Some(b'\n' | b'\r')) {
            out.push_str(&source[copied..after]);
            out.push('\n');
            copied = after;
        }
        i = after;
    }
    out.push_str(&source[copied..]);
    out
}

/// The formatting elements an HTML5 parser reopens after a misnested end
/// tag (the adoption agency algorithm).
const FORMATTING: &[&str] = &[
    "a", "b", "big", "code", "em", "font", "i", "nobr", "s", "small", "strike", "strong", "tt", "u",
];

/// The font style elements a `<p>` or heading start tag closes in libxml.
const FONT_STYLE: &[&str] = &["tt", "i", "b", "u", "s", "strike", "big", "small"];

/// Elements without an end tag.
const VOID: &[&str] = &[
    "area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "param", "source",
    "track", "wbr",
];

/// A tag of the source: its name (lowercase), whether it is an end tag,
/// and where it ends.
fn tag_at(bytes: &[u8], start: usize) -> Option<(String, bool, usize)> {
    let mut i = start + 1;
    let end_tag = bytes.get(i) == Some(&b'/');
    if end_tag {
        i += 1;
    }
    let name_start = i;
    while i < bytes.len() && bytes[i].is_ascii_alphanumeric() {
        i += 1;
    }
    if i == name_start || !bytes[name_start].is_ascii_alphabetic() {
        return None;
    }
    let name = String::from_utf8_lossy(&bytes[name_start..i]).to_ascii_lowercase();
    let mut quote = None;
    while i < bytes.len() {
        match (quote, bytes[i]) {
            (None, b'>') => return Some((name, end_tag, i + 1)),
            (None, q @ (b'"' | b'\'')) => quote = Some(q),
            (Some(q), b) if b == q => quote = None,
            _ => {}
        }
        i += 1;
    }
    None
}

/// The source with the end tags libxml implies for formatting elements:
/// an end tag closes the formatting elements opened inside its element,
/// and a `<p>` or heading start tag closes the open font style elements.
/// An HTML5 parser would reopen them for the text that follows instead.
fn close_misnested(source: &str) -> String {
    let bytes = source.as_bytes();
    let mut out = String::with_capacity(source.len());
    let mut stack: Vec<String> = Vec::new();
    let mut copied = 0;
    let mut i = 0;
    while let Some(pos) = bytes[i..].iter().position(|&b| b == b'<') {
        let start = i + pos;
        if bytes[start..].starts_with(b"<!--") {
            i = bytes[start + 4..]
                .windows(3)
                .position(|w| w == b"-->")
                .map_or(bytes.len(), |p| start + 4 + p + 3);
            continue;
        }
        let Some((name, end_tag, after)) = tag_at(bytes, start) else {
            i = start + 1;
            continue;
        };
        i = after;
        let mut closes: Vec<String> = Vec::new();
        if end_tag {
            if let Some(at) = stack.iter().rposition(|n| *n == name) {
                closes = stack[at + 1..]
                    .iter()
                    .rev()
                    .filter(|n| FORMATTING.contains(&n.as_str()))
                    .cloned()
                    .collect();
                stack.truncate(at);
            }
        } else {
            if matches!(name.as_str(), "p" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6") {
                while let Some(top) = stack.last()
                    && FONT_STYLE.contains(&top.as_str())
                {
                    closes.push(top.clone());
                    stack.pop();
                }
            }
            if matches!(
                name.as_str(),
                "script" | "style" | "textarea" | "title" | "xmp"
            ) {
                let close = format!("</{name}");
                i = source[after..]
                    .to_ascii_lowercase()
                    .find(&close)
                    .map_or(bytes.len(), |p| after + p);
                continue;
            }
            let self_closing = bytes[..after].ends_with(b"/>");
            if !VOID.contains(&name.as_str()) && !self_closing {
                stack.push(name);
            }
        }
        if !closes.is_empty() {
            out.push_str(&source[copied..start]);
            for close in closes {
                out.push_str("</");
                out.push_str(&close);
                out.push('>');
            }
            copied = start;
        }
    }
    out.push_str(&source[copied..]);
    out
}

/// The source as text: UTF-8, else ISO-8859-1.
fn decode(html: &[u8]) -> String {
    match str::from_utf8(html) {
        Ok(s) => s.to_owned(),
        Err(_) => html.iter().map(|&b| char::from(b)).collect(),
    }
}

impl Dom {
    /// Parses a document as `loadHTML()` does.
    pub fn parse(html: &[u8]) -> Self {
        let source = decode(html);
        let parsed = Html::parse_document(&close_misnested(&keep_pre_newlines(&source)));
        let mut dom = Self {
            nodes: vec![Node {
                kind: Kind::Document,
                parent: None,
                children: Vec::new(),
            }],
            html: None,
        };
        let root = parsed.tree.root();
        for child in root.children() {
            dom.copy(child, 0);
        }
        dom.html = dom.nodes[0]
            .children
            .iter()
            .copied()
            .find(|&id| dom.name(id) == Some("html"));
        dom.adjust(&source);
        dom
    }

    fn copy(&mut self, node: ego_tree::NodeRef<'_, ScraperNode>, parent: NodeId) {
        let kind = match node.value() {
            ScraperNode::Element(e) => Kind::Element {
                name: e.name().to_ascii_lowercase(),
                attributes: e
                    .attrs()
                    .map(|(n, v)| (n.to_ascii_lowercase(), v.to_owned()))
                    .collect(),
            },
            ScraperNode::Text(t) => Kind::Text(t.text.to_string()),
            ScraperNode::Comment(c) => Kind::Comment(c.comment.to_string()),
            _ => return,
        };
        let id = self.push(kind, Some(parent));
        self.nodes[parent].children.push(id);
        for child in node.children() {
            self.copy(child, id);
        }
    }

    fn push(&mut self, kind: Kind, parent: Option<NodeId>) -> NodeId {
        self.nodes.push(Node {
            kind,
            parent,
            children: Vec::new(),
        });
        self.nodes.len() - 1
    }

    /// The element name of a node.
    pub fn name(&self, id: NodeId) -> Option<&str> {
        match &self.nodes[id].kind {
            Kind::Element { name, .. } => Some(name),
            _ => None,
        }
    }

    fn child_named(&self, parent: NodeId, name: &str) -> Option<NodeId> {
        self.nodes[parent]
            .children
            .iter()
            .copied()
            .find(|&id| self.name(id) == Some(name))
    }

    fn is_empty_element(&self, id: NodeId) -> bool {
        self.nodes[id].children.is_empty()
            && matches!(&self.nodes[id].kind, Kind::Element { attributes, .. } if attributes.is_empty())
    }

    fn remove_child(&mut self, parent: NodeId, id: NodeId) {
        self.nodes[parent].children.retain(|&c| c != id);
        self.nodes[id].parent = None;
    }

    /// Replaces the element by its children.
    fn unwrap_element(&mut self, id: NodeId) {
        let Some(parent) = self.nodes[id].parent else {
            return;
        };
        let children = mem::take(&mut self.nodes[id].children);
        for &child in &children {
            self.nodes[child].parent = Some(parent);
        }
        let siblings = &mut self.nodes[parent].children;
        if let Some(pos) = siblings.iter().position(|&c| c == id) {
            siblings.splice(pos..=pos, children);
        }
        self.nodes[id].parent = None;
    }

    fn adjust(&mut self, source: &str) {
        let Some(html) = self.html else {
            return;
        };
        let head = self.child_named(html, "head");
        let body = self.child_named(html, "body");
        // blank text directly in <html> and <head>
        for parent in [Some(html), head].into_iter().flatten() {
            let blanks: Vec<NodeId> = self.nodes[parent]
                .children
                .iter()
                .copied()
                .filter(|&c| matches!(&self.nodes[c].kind, Kind::Text(t) if is_blank(t)))
                .collect();
            for c in blanks {
                self.remove_child(parent, c);
            }
        }
        if let Some(body) = body {
            self.move_comments(html, body);
            if !has_tag(source, "body") {
                self.wrap_leading_text(body);
            }
        }
        if !has_tag(source, "tbody") {
            let tbodies: Vec<NodeId> = (0..self.nodes.len())
                .filter(|&id| self.name(id) == Some("tbody") && self.nodes[id].parent.is_some())
                .collect();
            for id in tbodies {
                self.unwrap_element(id);
            }
        }
        for (element, tag) in [(head, "head"), (body, "body")] {
            if let Some(id) = element
                && self.is_empty_element(id)
                && !has_tag(source, tag)
            {
                self.remove_child(html, id);
            }
        }
        // no element and no text: libxml makes no document element
        if !has_tag(source, "html")
            && !has_tag(source, "head")
            && !has_tag(source, "body")
            && !self.has_content(html)
        {
            self.html = None;
        }
    }

    fn has_content(&self, id: NodeId) -> bool {
        self.nodes[id]
            .children
            .iter()
            .any(|&c| match &self.nodes[c].kind {
                Kind::Element { name, .. } if name == "head" || name == "body" => {
                    self.has_content(c)
                }
                Kind::Element { .. } => true,
                Kind::Text(t) => !is_blank(t),
                _ => false,
            })
    }

    /// Moves the comments outside `<body>` into it: the ones before it
    /// first, the ones after it last.
    fn move_comments(&mut self, html: NodeId, body: NodeId) {
        let mut before = Vec::new();
        let mut after = Vec::new();
        let mut seen_html = false;
        for &c in &self.nodes[0].children {
            if c == html {
                seen_html = true;
            } else if matches!(self.nodes[c].kind, Kind::Comment(_)) {
                if seen_html { &mut after } else { &mut before }.push((0, c));
            }
        }
        let mut seen_body = false;
        let mut html_after = Vec::new();
        for &c in &self.nodes[html].children {
            if c == body {
                seen_body = true;
            } else if matches!(self.nodes[c].kind, Kind::Comment(_)) {
                if seen_body {
                    &mut html_after
                } else {
                    &mut before
                }
                .push((html, c));
            }
        }
        html_after.extend(after);
        for &(parent, c) in before.iter().chain(&html_after) {
            self.remove_child(parent, c);
            self.nodes[c].parent = Some(body);
        }
        let mut children: Vec<NodeId> = before.iter().map(|&(_, c)| c).collect();
        children.append(&mut self.nodes[body].children);
        children.extend(html_after.iter().map(|&(_, c)| c));
        self.nodes[body].children = children;
    }

    /// Puts text at the start of `<body>`, and what follows it up to a
    /// block element, in a `<p>`.
    fn wrap_leading_text(&mut self, body: NodeId) {
        let children = self.nodes[body].children.clone();
        let Some(start) = children.iter().position(|&c| match &self.nodes[c].kind {
            Kind::Comment(_) => false,
            Kind::Text(t) => !is_blank(t),
            _ => true,
        }) else {
            return;
        };
        if !matches!(self.nodes[children[start]].kind, Kind::Text(_)) {
            return;
        }
        let end = children[start..]
            .iter()
            .position(|&c| self.name(c).is_some_and(|n| CLOSES_P.contains(&n)))
            .map_or(children.len(), |p| start + p);
        let p = self.push(
            Kind::Element {
                name: "p".to_owned(),
                attributes: Vec::new(),
            },
            Some(body),
        );
        for &c in &children[start..end] {
            self.nodes[c].parent = Some(p);
        }
        self.nodes[p].children = children[start..end].to_vec();
        let mut new_children = children[..start].to_vec();
        new_children.push(p);
        new_children.extend_from_slice(&children[end..]);
        self.nodes[body].children = new_children;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_the_newline_after_pre() {
        assert_eq!(keep_pre_newlines("<pre>\nx</pre>"), "<pre>\n\nx</pre>");
        assert_eq!(
            keep_pre_newlines("<PRE a=1>\r\n</pre>"),
            "<PRE a=1>\n\r\n</pre>"
        );
        assert_eq!(
            keep_pre_newlines("<pre>x\n</pre><prex>\n"),
            "<pre>x\n</pre><prex>\n"
        );
    }

    #[test]
    fn closes_misnested_formatting_elements() {
        assert_eq!(
            close_misnested("<strong><em>a</strong> b"),
            "<strong><em>a</em></strong> b"
        );
        assert_eq!(close_misnested("<p><b>x</p>y"), "<p><b>x</b></p>y");
        assert_eq!(
            close_misnested("<b>x<p>y</p>z</b>"),
            "<b>x</b><p>y</p>z</b>"
        );
        assert_eq!(
            close_misnested("<p a='>'><i>x</i></p>"),
            "<p a='>'><i>x</i></p>"
        );
        assert_eq!(close_misnested("<!-- <b> --></p>"), "<!-- <b> --></p>");
        assert_eq!(close_misnested("<b><br/>x</b>"), "<b><br/>x</b>");
    }

    #[test]
    fn finds_start_tags() {
        assert!(has_tag("<BODY>", "body"));
        assert!(has_tag("x<body class=a>", "body"));
        assert!(!has_tag("<bodyx>", "body"));
        assert!(!has_tag("</body>", "body"));
        assert!(has_tag("<body", "body"));
    }
}
