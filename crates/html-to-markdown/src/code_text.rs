//! Port of `CodeText`: reads code before any syntax highlighting or nested
//! code is converted to Markdown.
//!
//! Upstream: league/html-to-markdown src/CodeText.php

use std::borrow::Cow;

use crate::dom::{Dom, Kind, NodeId};
use crate::raw_html;

/// `removedTags($config)`: whether nothing in the tag counts as code, given
/// the tags of `remove_nodes`.
pub fn is_removed_tag(tag: &str, removed: &[String]) -> bool {
    matches!(tag, "script" | "style" | "template") || removed.iter().any(|name| name == tag)
}

/// `getTagName($element)`: a processing instruction can have the same name as
/// an element.
pub fn tag_name(dom: &Dom, id: NodeId) -> &str {
    match dom.kind(id) {
        Kind::ProcessingInstruction { .. } => "#processing-instruction",
        _ => dom.tag_name(id),
    }
}

/// `inline($element, $config)`.
pub fn inline(dom: &Dom, id: NodeId, removed: &[String]) -> String {
    let mut code = CodeText::new(dom, removed);
    code.read(id, false);
    raw_html::join_lines(&code.text).into_owned()
}

/// `preformatted($element, $config, $startsWithCode)`.
pub fn preformatted(dom: &Dom, id: NodeId, removed: &[String], starts_with_code: bool) -> String {
    let mut code = CodeText::new(dom, removed);
    code.read(id, !starts_with_code && dom.tag_name(id) == "pre");
    code.text
}

#[expect(
    clippy::struct_excessive_bools,
    reason = "each is a local variable of the PHP method"
)]
struct CodeText<'a> {
    dom: &'a Dom,
    removed: &'a [String],
    text: String,
    boundary: bool,
    /// Whether the boundary is the start of a block, where a newline is a line
    /// of its own.
    at_start: bool,
}

impl<'a> CodeText<'a> {
    const fn new(dom: &'a Dom, removed: &'a [String]) -> Self {
        Self {
            dom,
            removed,
            text: String::new(),
            boundary: false,
            at_start: false,
        }
    }

    fn read(&mut self, id: NodeId, strips_first_newline: bool) {
        let dom = self.dom;
        for (index, child) in dom.children(id).enumerate() {
            let instruction = dom.processing_instruction(child);
            let tag = dom.tag_name(child);
            if instruction.is_none() && is_removed_tag(tag, self.removed) {
                continue;
            }
            if instruction.is_some() || matches!(tag, "#text" | "#cdata-section") {
                let text = instruction.map_or_else(|| dom.value(child), Cow::Owned);
                let text = text.replace("\r\n", "\n").replace('\r', "\n");
                // HTML ignores one newline immediately after <pre>, but not a
                // break from a child
                let is_first = strips_first_newline && index == 0;
                let content = text.strip_prefix('\n').filter(|_| is_first);
                self.append(content.unwrap_or(&text));
            } else if tag == "br" {
                // An explicit break adds a line even at a block boundary
                if self.boundary {
                    self.start_line();
                }
                self.boundary = false;
                self.text.push('\n');
            } else {
                let is_block = raw_html::is_block_tag(tag);
                if is_block {
                    self.boundary = true;
                    self.at_start = true;
                }
                self.read(child, tag == "pre");
                if is_block {
                    self.boundary = true;
                    self.at_start = false;
                }
            }
        }
    }

    fn append(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        // A newline in the source already separates the blocks
        if self.boundary && (self.at_start || !text.starts_with('\n')) {
            self.start_line();
        }
        self.boundary = false;
        self.text.push_str(text);
    }

    fn start_line(&mut self) {
        if !self.text.is_empty() && !self.text.ends_with('\n') {
            self.text.push('\n');
        }
    }
}
