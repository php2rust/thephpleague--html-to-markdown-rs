//! Port of `CodeConverter`.
//!
//! Upstream: league/html-to-markdown src/Converter/CodeConverter.php

use crate::dom::NodeId;
use crate::engine::Engine;
use crate::text::is_ascii_space;
use crate::{backticks, preceding_markdown, raw_html};

impl Engine<'_> {
    pub(super) fn code(&self, id: NodeId) -> String {
        let mut code = raw_html::code(&self.dom, id);
        if self.dom.parent_tag(id) == Some("pre") {
            // Alongside anything else, or where a fence will not work, it is
            // left to the parent to wrap all of it
            if !self.is_only_child(id) || self.cannot_be_fenced() {
                return code;
            }
            // The last line of code already ends in a newline when the HTML
            // has one before </code>, as Markdown renderers output, and
            // adding another would leave an extra blank line at the end
            let fence = backticks::fence_for(&code);
            if !code.is_empty() && !code.ends_with('\n') {
                code.push('\n');
            }
            let language = language(self.dom.attribute(id, "class"));
            return format!("{fence}{language}\n{code}{fence}");
        }
        code.retain(|c| !matches!(c, '\r' | '\n'));
        if code.is_empty() {
            return code;
        }
        // Keep it apart from a backtick it would merge with, or a backslash
        // which would escape it
        let separator = if preceding_markdown::ends_in_delimiter_hazard(&self.dom, id) {
            " "
        } else {
            ""
        };
        separator.to_owned() + &backticks::wrap_span(&code)
    }

    fn is_only_child(&self, id: NodeId) -> bool {
        self.dom
            .following_siblings(id)
            .chain(self.dom.preceding_siblings(id))
            .all(|sibling| self.dom.is_whitespace(sibling))
    }
}

/// The language of the first class which starts with `language-`.
fn language(classes: &str) -> String {
    classes
        .split(|c| u8::try_from(c).is_ok_and(is_ascii_space))
        .find_map(|class| class.strip_prefix("language-"))
        .map_or_else(String::new, |language| language.replace('`', ""))
}
