//! Port of `PrecedingMarkdown`: what has already been output before an
//! element which is about to be converted.
//!
//! Elements are converted in document order, so everything before one has
//! already been replaced by its Markdown. For anything other than an
//! `Element`, PHP looks through the parent's children; the converters here
//! always have the node.
//!
//! Upstream: league/html-to-markdown src/PrecedingMarkdown.php

use std::iter;

use crate::dom::{Dom, NodeId};
use crate::raw_html;
use crate::text::{is_php_space, trim};

/// How many siblings are looked at before giving up, which has to be counted
/// across every level when looking further up, as each of many nested
/// elements could otherwise have a long run of its own.
pub const MAX_SIBLINGS: usize = 100;

/// The last two bytes output, the last one first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct End(Option<u8>, Option<u8>);

impl End {
    /// Past a long run of empty siblings, it is just taken not to end in a
    /// blank line.
    const UNKNOWN: Self = Self(Some(b' '), Some(b' '));

    pub const fn is_empty(self) -> bool {
        self.0.is_none()
    }

    pub const fn last(self) -> Option<u8> {
        self.0
    }

    pub const fn is_blank_line(self) -> bool {
        matches!(self, Self(Some(b'\n'), Some(b'\n')))
    }
}

/// `getEndOfSiblings($element, $siblings)`: the end of what was output for
/// the earlier siblings of the given element.
pub fn end_of_siblings(dom: &Dom, id: NodeId, siblings: &mut usize) -> End {
    let mut last = None;
    for value in dom.preceding_sibling_values(id) {
        for b in value.bytes().rev().take(2) {
            if last.is_some() {
                return End(last, Some(b));
            }
            last = Some(b);
        }
        *siblings += 1;
        if *siblings > MAX_SIBLINGS {
            return End::UNKNOWN;
        }
    }
    End(last, None)
}

/// `getEndOfInlineContent($element)`: the last byte output before the given
/// element, which can be outside of the inline elements it is in but never
/// in a preceding block. There is none where nothing was output, or after a
/// long run of empty siblings.
pub fn end_of_inline_content(dom: &Dom, id: NodeId) -> Option<u8> {
    let mut siblings = 0;
    for node in iter::once(id).chain(dom.ancestors(id)) {
        if raw_html::is_block_tag(dom.tag_name(node)) {
            break;
        }
        for value in dom.preceding_sibling_values(node) {
            if let Some(&last) = value.as_bytes().last() {
                return Some(last);
            }
            siblings += 1;
            if siblings > MAX_SIBLINGS {
                return None;
            }
        }
    }
    None
}

/// `hasContent($element, $siblings)`: whether anything other than whitespace
/// has been output for the nearest earlier siblings of the given element.
/// The count is over the maximum after giving up.
pub fn has_content(dom: &Dom, id: NodeId, siblings: &mut usize) -> bool {
    for value in dom.preceding_sibling_values(id) {
        if !trim(value).is_empty() {
            return true;
        }
        *siblings += 1;
        if *siblings > MAX_SIBLINGS {
            break;
        }
    }
    false
}

/// `endsInBlankLine($element)`: whether the Markdown output for the earlier
/// siblings of the given element ends in a blank line.
pub fn ends_in_blank_line(dom: &Dom, id: NodeId) -> bool {
    let mut line_breaks = 0;
    let mut is_at_end = true;
    for (siblings, value) in dom.preceding_sibling_values(id).enumerate() {
        for b in value.bytes().rev() {
            is_at_end &= matches!(b, b' ' | b'\t' | b'\n');
            if is_at_end && b == b'\n' {
                line_breaks += 1;
            }
            if !is_php_space(b) {
                return line_breaks >= 2;
            }
        }
        if siblings >= MAX_SIBLINGS {
            break;
        }
    }
    false
}

/// `endsInDelimiterHazard($element)`: whether a code span output next would
/// have its delimiter merged with a backtick, or escaped by a backslash.
pub fn ends_in_delimiter_hazard(dom: &Dom, id: NodeId) -> bool {
    let (backslashes, last) = end(dom, id);
    backslashes % 2 == 1 || (backslashes == 0 && last == Some(b'`'))
}

/// `endsInEscape($element)`: whether whatever is output next would be
/// escaped by a backslash.
pub fn ends_in_escape(dom: &Dom, id: NodeId) -> bool {
    end(dom, id).0 % 2 == 1
}

/// `getEnd($element)`: the number of backslashes output at the end, and the
/// last byte before them.
///
/// Past a long run of siblings which are empty or only backslashes, it is
/// taken to end in an unescaped backslash.
fn end(dom: &Dom, id: NodeId) -> (usize, Option<u8>) {
    let mut backslashes = 0;
    let mut siblings = 0;
    for node in iter::once(id).chain(dom.ancestors(id)) {
        for value in dom.preceding_sibling_values(node) {
            let trimmed = value.trim_end_matches('\\');
            backslashes += value.len() - trimmed.len();
            if let Some(&last) = trimmed.as_bytes().last() {
                return (backslashes, Some(last));
            }
            siblings += 1;
            if siblings > MAX_SIBLINGS {
                return (1, None);
            }
        }
    }
    (backslashes, None)
}
