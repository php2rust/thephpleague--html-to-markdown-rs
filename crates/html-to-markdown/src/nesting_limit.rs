//! Port of `NestingLimit`: every line inside of a blockquote or list item
//! needs a prefix for each one it is in, so there is a limit to them.
//!
//! Upstream: league/html-to-markdown src/NestingLimit.php

use crate::dom::{Dom, NodeId};
use crate::preceding_markdown;
use crate::raw_html::INLINE_CONTENT_TAGS;

const MAX_LEVELS: usize = 32;

/// Whether a blockquote or list item is inside of so many others that its
/// lines cannot be given a prefix.
pub fn is_exceeded(dom: &Dom, id: NodeId) -> bool {
    dom.ancestors(id)
        .filter(|&ancestor| matches!(dom.tag_name(ancestor), "blockquote" | "li"))
        .nth(MAX_LEVELS - 1)
        .is_some()
}

/// Whether such an element still needs its marker, as it could be in the
/// middle of a line.
///
/// This can only be where code is never fenced, as the rest of a fenced
/// block would end up outside of the marker's container, which ends the
/// block and leaves the code as live HTML.
pub fn needs_marker(dom: &Dom, id: NodeId) -> bool {
    dom.ancestors(id).any(|ancestor| {
        let tag = dom.tag_name(ancestor);
        // An item outside of a list is not sure to start on a line of its own
        INLINE_CONTENT_TAGS.contains(&tag)
            || (tag == "li" && !matches!(dom.parent_tag(ancestor), Some("ol" | "ul")))
    })
}

/// The contents of any other such element as blocks of their own.
pub fn unwrap(dom: &Dom, id: NodeId, contents: &str) -> String {
    // With no marker, nothing else would keep the contents apart from what
    // comes before them
    let prefix = if preceding_markdown::end_of_siblings(dom, id, &mut 0).is_blank_line() {
        ""
    } else {
        "\n\n"
    };
    format!("{prefix}{contents}\n\n")
}
