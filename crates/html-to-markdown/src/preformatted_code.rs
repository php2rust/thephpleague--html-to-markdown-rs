//! Port of `PreformattedCode`: remembers the original structure of a `<pre>`
//! before a custom converter replaces its children.
//!
//! `hasContentAfter()` has no counterpart: the converter for code is only used
//! inside of a `<pre>` where there is one of these.
//!
//! Upstream: league/html-to-markdown src/PreformattedCode.php

use crate::dom::{Dom, NodeId};
use crate::text::is_ascii_space;
use crate::{backticks, code_text};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PreformattedCode {
    /// The `<code>` which is all there is in the `<pre>`.
    pub code: Option<NodeId>,
    pub starts_with_code: bool,
}

impl PreformattedCode {
    /// Of the children of the `<pre>`, with the tags of `remove_nodes`.
    pub fn new(dom: &Dom, pre: NodeId, removed: &[String]) -> Self {
        let is_code = |id: NodeId| code_text::tag_name(dom, id) == "code";
        let starts_with_code = dom.first_child(pre).is_some_and(is_code);
        let mut contents = dom.children(pre).filter(|&child| {
            let tag = code_text::tag_name(dom, child);
            !(dom.is_whitespace(child)
                || tag == "#comment"
                || code_text::is_removed_tag(tag, removed))
        });
        let code = match (contents.next(), contents.next()) {
            (Some(code), None) if is_code(code) => Some(code),
            _ => None,
        };
        Self {
            code,
            starts_with_code,
        }
    }

    /// `fence($text)`.
    pub fn fence(self, dom: &Dom, text: &str) -> String {
        let fence = backticks::fence_for(text);
        let language = self.code.map_or("", |code| language(dom, code));
        // The last line of code already ends in a newline when the HTML has
        // one before </code>, as Markdown renderers output
        let line_break = if text.is_empty() || text.ends_with('\n') {
            ""
        } else {
            "\n"
        };
        format!("{fence}{language}\n{text}{line_break}{fence}")
    }
}

/// The language of the first class which starts with `language-`.
fn language(dom: &Dom, code: NodeId) -> &str {
    dom.attribute(code, "class")
        .split(|c| u8::try_from(c).is_ok_and(is_ascii_space))
        .find_map(|class| class.strip_prefix("language-"))
        .map_or("", backticks::fence_language)
}
