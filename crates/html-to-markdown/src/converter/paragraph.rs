//! Port of `ParagraphConverter`.
//!
//! Upstream: league/html-to-markdown src/Converter/ParagraphConverter.php

use crate::dom::NodeId;
use crate::engine::Engine;
use crate::text::{rtrim, split_lines};
use crate::{line_start, no_break_spaces};

impl Engine<'_> {
    pub(super) fn paragraph(&self, id: NodeId) -> String {
        // Trimmed first, so that whatever is then at the end is escaped as
        // being there
        let value = self.dom.value(id);
        let mut markdown = String::with_capacity(value.len() + 2);
        for line in split_lines(no_break_spaces::rtrim(&value)) {
            markdown.push_str(&line_start::escape(line));
            markdown.push('\n');
        }
        markdown.truncate(rtrim(&markdown).len());
        if !markdown.is_empty() {
            markdown.push_str("\n\n");
        }
        markdown
    }
}
