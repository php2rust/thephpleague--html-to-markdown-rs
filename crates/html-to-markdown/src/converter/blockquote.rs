//! Port of `BlockquoteConverter`.
//!
//! Upstream: league/html-to-markdown src/Converter/BlockquoteConverter.php

use crate::dom::NodeId;
use crate::engine::Engine;
use crate::text::ltrim;
use crate::{nesting_limit, no_break_spaces};

impl Engine<'_> {
    pub(super) fn blockquote(&self, id: NodeId) -> String {
        // The contents are already Markdown, so only the `>` of each line is
        // missing. A leading no-break space is kept, as whatever follows it
        // was not escaped as being at the start of the line.
        let value = self.dom.value(id);
        let mut content = ltrim(no_break_spaces::rtrim(&value))
            .replace("\r\n", "\n")
            .replace('\r', "\n");
        if !nesting_limit::is_exceeded(&self.dom, id) {
            content = content.replace('\n', "\n> ");
        } else if !nesting_limit::needs_marker(&self.dom, id) {
            return nesting_limit::unwrap(&self.dom, id, &content);
        }
        format!("> {content}\n\n")
    }
}
