//! Port of `ImageConverter`.
//!
//! Upstream: league/html-to-markdown src/Converter/ImageConverter.php

use crate::dom::NodeId;
use crate::engine::Engine;
use crate::link_syntax;

impl Engine<'_> {
    pub(super) fn image(&self, id: NodeId) -> String {
        let src = link_syntax::escape_entities(&link_syntax::escape_destination(
            self.dom.attribute(id, "src"),
        ));
        let alt = link_syntax::escape_text(self.dom.attribute(id, "alt"));
        let title = link_syntax::escape_text(self.dom.attribute(id, "title"));
        if title.is_empty() {
            return format!("![{alt}]({src})");
        }
        // Without a destination, the title would be taken as one
        let src = if src.is_empty() { "<>" } else { &src };
        format!("![{alt}]({src} \"{title}\")")
    }
}
