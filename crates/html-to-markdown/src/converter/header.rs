//! Port of `HeaderConverter`.
//!
//! Upstream: league/html-to-markdown src/Converter/HeaderConverter.php

use crate::dom::NodeId;
use crate::engine::Engine;
use crate::line_start;
use crate::text::{is_ascii_space, split_lines, trim};

/// The content of nested headings includes their underlines, so without a
/// limit each level would double the output.
const MAX_UNDERLINE_LENGTH: usize = 80;

impl Engine<'_> {
    pub(super) fn header(&self, id: NodeId) -> String {
        let level = usize::from(self.dom.tag_name(id).as_bytes()[1] - b'0');
        let value = self.dom.value(id);
        if trim(&value).is_empty() {
            return "\n".to_owned();
        }
        if self.is_setext(id) {
            return setext(level, &value, !self.is_left_as_it_is);
        }
        atx(level, &value)
    }

    /// `getHeadingAround()`: the heading which the element is in, without any
    /// other block in between, and how many levels up it is.
    pub fn heading_around(&self, id: NodeId) -> Option<(NodeId, usize)> {
        let (levels, block) = self
            .dom
            .ancestors(id)
            .enumerate()
            .find(|&(_, ancestor)| self.dom.is_block(ancestor))?;
        is_heading(self.dom.tag_name(block)).then_some((block, levels + 1))
    }

    /// `isSetext()`: whether the heading is output with an underline rather
    /// than after a `#`.
    pub fn is_setext(&self, id: NodeId) -> bool {
        // The underline would be a part of a link's text, and the link itself
        // be broken up by anything after that
        matches!(self.dom.tag_name(id), "h1" | "h2")
            && !self.dom.is_descendant_of(id, &["blockquote"])
            && !self.is_inside_link(id)
            && self.config.is("header_style", "setext", "setext")
    }
}

pub fn is_heading(tag: &str) -> bool {
    matches!(tag, "h1" | "h2" | "h3" | "h4" | "h5" | "h6")
}

/// `createSetextHeader()`.
fn setext(level: usize, content: &str, escapes_lines: bool) -> String {
    // Unlike after the `#` of an ATX heading, the content starts the line,
    // where `1. ` or `- ` would start a list. A list or other block inside
    // the heading has to keep its own markers though, and a backslash would
    // show in an HTML block.
    let mut header = if escapes_lines {
        split_lines(content)
            .into_iter()
            .map(|line| {
                // A marker is still one after leading spaces
                let trimmed = line.trim_start_matches(' ');
                line[..line.len() - trimmed.len()].to_owned() + &line_start::escape(trimmed)
            })
            .collect::<Vec<_>>()
            .join("\n")
    } else {
        content.to_owned()
    };
    let length = header.chars().take(MAX_UNDERLINE_LENGTH).count();
    header.push('\n');
    header.push_str(&if level == 1 { "=" } else { "-" }.repeat(length));
    header.push_str("\n\n");
    header
}

/// `createAtxHeader()`.
fn atx(level: usize, content: &str) -> String {
    let prefix = "#".repeat(level);
    // A run of `#` at the end would be taken as the heading's optional
    // closing sequence and dropped
    let end = content.trim_end_matches(|c| u8::try_from(c).is_ok_and(is_ascii_space));
    let start = end.trim_end_matches('#').len();
    if start < end.len() && (start == 0 || content[..start].ends_with([' ', '\t'])) {
        let (before, run) = content.split_at(start);
        return format!("{prefix} {before}\\{run}\n\n");
    }
    format!("{prefix} {content}\n\n")
}
