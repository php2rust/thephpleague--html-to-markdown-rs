//! Port of `PrecedingMarkdown`: what has already been output before an
//! element which is about to be converted.
//!
//! Elements are converted in document order, so everything before one has
//! already been replaced by its Markdown. For anything other than an
//! `Element`, PHP looks through the parent's children; the converters here
//! always have the node.
//!
//! Upstream: league/html-to-markdown src/PrecedingMarkdown.php

use std::borrow::Cow;
use std::iter;
use std::sync::LazyLock;

use php2rs_compatibility_tools::regex::{Pcre, PcreError};

use crate::dom::{Dom, NodeId};
use crate::raw_html;
use crate::text::{is_ascii_space, is_php_space, rtrim, trim};

/// How many siblings are looked at before giving up, which has to be counted
/// across every level when looking further up, as each of many nested
/// elements could otherwise have a long run of its own.
pub const MAX_SIBLINGS: usize = 100;

const MAX_WORD_LENGTH: usize = 1000;

/// Has to be even, and more than the length of a word.
const MAX_RUN_LENGTH: usize = 1024;

/// `shorten($markdown)`: leaves out whatever cannot make a difference to
/// anything here, as many elements can come after the same long value. There
/// is nothing to leave out of a short one.
///
/// That is anything but the run of whitespace or backslashes at the end, and
/// a little of what is before it. In a long run, only where the last newlines
/// are and whether the number of backslashes is even matter.
pub fn shorten(markdown: &str) -> Option<String> {
    if markdown.len() <= 2 * MAX_RUN_LENGTH {
        return None;
    }
    let before = if markdown.ends_with('\\') {
        markdown.trim_end_matches('\\')
    } else {
        rtrim(markdown)
    };
    let mut run = Cow::Borrowed(&markdown[before.len()..]);
    if run.len() > MAX_RUN_LENGTH {
        run = Cow::Owned(without_long_blanks(&run));
    }
    if run.len() > MAX_RUN_LENGTH {
        let start = run.len() - (MAX_RUN_LENGTH + run.len() % 2);
        run = Cow::Owned(run[start..].to_owned());
    }
    let start = before.ceil_char_boundary(before.len().saturating_sub(MAX_RUN_LENGTH));
    Some(before[start..].to_owned() + &run)
}

/// Each run of three or more spaces or tabs becomes two spaces.
fn without_long_blanks(run: &str) -> String {
    let mut out = String::new();
    let mut rest = run;
    while let Some(c) = rest.chars().next() {
        let after = rest.trim_start_matches([' ', '\t']);
        let blanks = &rest[..rest.len() - after.len()];
        if blanks.is_empty() {
            out.push(c);
            rest = &rest[c.len_utf8()..];
        } else {
            out.push_str(if blanks.len() > 2 { "  " } else { blanks });
            rest = after;
        }
    }
    out
}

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

    /// `rtrim($end, ' ')` is empty or ends in a line break.
    pub const fn starts_line(self) -> bool {
        matches!(
            self,
            Self(None | Some(b'\n'), _) | Self(Some(b' '), None | Some(b' ' | b'\n'))
        )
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

/// `endsInNewline($element, $boundaries)`: whether nothing but whitespace
/// might have been output since the last newline, inside or outside of what
/// the element is in, up to anything with one of the given tags.
pub fn ends_in_newline(dom: &Dom, id: NodeId, boundaries: &[&str]) -> bool {
    let mut siblings = 0;
    for node in iter::once(id).chain(dom.ancestors(id)) {
        if boundaries.contains(&dom.tag_name(node)) {
            break;
        }
        for value in dom.preceding_sibling_values(node) {
            let value = value.trim_end_matches([' ', '\t', '\r', '\0', '\x0B', '\x0C']);
            if !value.is_empty() {
                // A break kept as HTML can still be turned back into a line
                // break, or taken out
                return value.ends_with('\n') || value.ends_with("<br>");
            }
            siblings += 1;
            if siblings > MAX_SIBLINGS {
                return true;
            }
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

/// `endsInUrl($element, $span)`: whether some parsers would take a code span
/// output next for part of a URL or email address which starts in the text
/// before it. They turn those into links along with any Markdown in them, up
/// to the next whitespace. Tags can also be part of a URL if they are inside
/// of brackets or quotes.
pub fn ends_in_url(dom: &Dom, id: NodeId, span: &str) -> bool {
    let Some(word) = end_of_word(dom, id) else {
        return true;
    };
    // These can come before an email address, but cannot be part of one
    let is_after_text = !word
        .trim_matches(['"', '\'', '(', '[', '*', '_', '~'])
        .is_empty();
    let word = word.to_ascii_lowercase();
    (is_after_text && continues_email(span)) || word.contains("://") || word.contains("www.")
}

/// `/^[^\s<@]*+@[A-Za-z0-9_-]++\./`.
fn continues_email(span: &str) -> bool {
    let is_end = |c: char| u8::try_from(c).is_ok_and(is_ascii_space) || matches!(c, '<' | '@');
    let Some(domain) = span.trim_start_matches(|c| !is_end(c)).strip_prefix('@') else {
        return false;
    };
    let rest =
        domain.trim_start_matches(|c: char| c.is_ascii_alphanumeric() || matches!(c, '_' | '-'));
    rest.len() < domain.len() && rest.starts_with('.')
}

/// Whatever has been output since the last whitespace, or from the end of the
/// last code span, or `None` if that is too far back to tell.
fn end_of_word(dom: &Dom, id: NodeId) -> Option<String> {
    let mut is_inside_link = dom.is_descendant_of(id, &["a"]);
    let mut word = String::new();
    let mut siblings = 0;
    for node in iter::once(id).chain(dom.ancestors(id)) {
        // The marker of a list item is always followed by a space
        if dom.tag_name(node) == "li" {
            break;
        }
        is_inside_link = is_inside_link && dom.is_descendant_of(node, &["a"]);
        for value in dom.preceding_sibling_values(node) {
            if siblings > MAX_SIBLINGS || word.len() >= MAX_WORD_LENGTH {
                return None;
            }
            siblings += 1;
            let start = value.ceil_char_boundary(value.len().saturating_sub(MAX_WORD_LENGTH));
            let end = without_links(&value[start..]);
            let boundary = end.rfind([' ', '\t', '\r', '\n', '\x0C', '\x0B', '`']);
            word.insert_str(0, &end[boundary.map_or(0, |at| at + 1)..]);
            // Links trim their contents, so whitespace at the start of one
            // will not end the word
            if let Some(boundary) = boundary
                && !(is_inside_link && trim(&end[..=boundary]).is_empty())
            {
                // Some parsers allow code in the middle of an email address
                if end[boundary..].starts_with('`') {
                    word.insert(0, '`');
                }
                return Some(word);
            }
            if value.len() > MAX_WORD_LENGTH {
                return None;
            }
        }
    }
    (word.len() < MAX_WORD_LENGTH).then_some(word)
}

/// A link or image of which nothing after it can be part of its URL.
///
/// A URL before one could take in its `[`, which makes its own URL part of
/// the text, so its text cannot end the word. Any which might not be parsed
/// as a link do not match, such as those with a line break, other brackets or
/// a footnote, a URL in their text which could take in the rest, or a scheme
/// such as `javascript:` which some parsers do not allow.
static LINK: LazyLock<Result<Pcre, PcreError>> = LazyLock::new(|| {
    Pcre::new(
        br"~(?<!\\)\[(?!\^)(?![^\[\]]*?(?:://|www\.))[^\[\]\\`<>\r\n]*+\]\((?:(?=(?:https?|ftp|mailto|tel):)|(?![^/?#:()\s]*+:))[^\s()`<>]*+(?:\([^\s()`<>]*+\)[^\s()`<>]*+)*+\)~i",
    )
});

/// Leaves only the brackets of [`LINK`]s.
fn without_links(markdown: &str) -> Cow<'_, str> {
    if !markdown.contains("](") {
        return Cow::Borrowed(markdown);
    }
    LINK.as_ref()
        .ok()
        .and_then(|link| link.replace(markdown.as_bytes(), b"[]").ok())
        .and_then(|replaced| String::from_utf8(replaced).ok())
        .map_or(Cow::Borrowed(markdown), Cow::Owned)
}

/// `getEnd($element)`: the number of backslashes output at the end, and the
/// last byte before them.
///
/// Past a long run of siblings which are empty or only backslashes, it is
/// taken to end in an unescaped backslash. Where there is not one, the space
/// added can change how the line is laid out, but code and comments stay as
/// they are.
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
        // Whatever this is inside of could still have Markdown of its own put
        // here, such as `**`, so any backslashes further up cannot be relied
        // on to escape this one, and are left out of the count
        if backslashes % 2 == 1 {
            break;
        }
    }
    (backslashes, None)
}
