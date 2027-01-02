//! Port of `LineStart`: escapes text which would start a list, a
//! blockquote, a code block or a thematic break at the beginning of a line.
//!
//! Upstream: league/html-to-markdown src/LineStart.php

use crate::raw_html;
use crate::text::{is_ascii_space, ltrim, rtrim, trim};

/// `LineStart::escape($line)`.
pub fn escape(line: &str) -> String {
    let mut line = escape_first_characters(line);
    if let Some(end) = end_of_list_number(&line) {
        line.insert(end, '\\');
    }
    // A line such as `:-` would make a table out of the one before it, in
    // parsers which support them
    let content = line.trim_start_matches(is_ascii_space_char);
    if is_delimiter_row(content) {
        line.insert(line.len() - content.len(), '\\');
    }
    line
}

/// The end of a number at the beginning of the line which is followed by `)`
/// or `.`, and a space or the end of the line after that. Any further in, it
/// is a list inside of an item.
fn end_of_list_number(line: &str) -> Option<usize> {
    let bytes = line.as_bytes();
    let spaces = bytes.iter().take(3).take_while(|&&b| b == b' ').count();
    let digits = bytes[spaces..]
        .iter()
        .take_while(|b| b.is_ascii_digit())
        .count();
    let end = spaces + digits;
    (digits > 0
        && matches!(bytes.get(end), Some(b')' | b'.'))
        && matches!(bytes.get(end + 1..), Some([] | [b' ', ..] | [b'\n'])))
    .then_some(end)
}

/// `:-++:?\s*+$|-++:\s*+$`.
fn is_delimiter_row(content: &str) -> bool {
    let row = content.trim_end_matches(is_ascii_space_char);
    let (start, row) = row
        .strip_prefix(':')
        .map_or((false, row), |row| (true, row));
    let (end, dashes) = row
        .strip_suffix(':')
        .map_or((false, row), |row| (true, row));
    (start || end) && !dashes.is_empty() && dashes.bytes().all(|b| b == b'-')
}

fn is_ascii_space_char(c: char) -> bool {
    u8::try_from(c).is_ok_and(is_ascii_space)
}

/// Whether a thematic break or the underline of a heading comes last, with a
/// blank line after it. Without that, it could make a table along with the
/// line before it.
pub fn ends_in_dashes(markdown: &str) -> bool {
    let content = rtrim(markdown);
    if !markdown[content.len()..].contains("\n\n") {
        return false;
    }
    let line = content.rfind('\n').map_or(content, |at| &content[at + 1..]);
    // Any `>` are from blockquotes
    let dashes = line.trim_start_matches([' ', '\t', '>']);
    !dashes.is_empty() && dashes.bytes().all(|b| b == b'-')
}

/// Whether some parsers would take the line for the start of a block, or the
/// underline of a heading or table.
pub fn might_start_block(line: &str) -> bool {
    let line = line.trim_start_matches(is_ascii_space_char);
    if line.starts_with(['#', '>', '=', ':', '|', '[']) || line.starts_with("```") {
        return true;
    }
    if line.starts_with("~~~") {
        return true;
    }
    let after_number = line.trim_start_matches(|c: char| c.is_ascii_digit());
    if after_number.len() < line.len() && after_number.starts_with(['.', ')']) {
        return true;
    }
    let after_marker = line.trim_start_matches(['-', '+', '*', '_']);
    if after_marker.len() < line.len() {
        return after_marker
            .chars()
            .next()
            .is_none_or(|c| is_ascii_space_char(c) || matches!(c, '|' | ':'));
    }
    let Some(tag) = line.strip_prefix('<').filter(|tag| !tag.starts_with("br>")) else {
        return false;
    };
    let tag = tag.strip_prefix('/').unwrap_or(tag);
    let end = if tag.starts_with(|c: char| c.is_ascii_alphabetic()) {
        tag.find(|c: char| !(c.is_ascii_alphanumeric() || c == '-'))
            .unwrap_or(tag.len())
    } else {
        0
    };
    raw_html::might_start_block(&tag[..end])
}

fn escape_first_characters(line: &str) -> String {
    let trimmed = ltrim(line);
    // On its own, either would be an empty list item
    let is_escaped = matches!(trim(line), "-" | "+")
        || [">", "- ", "+ ", "--", "~~~"]
            .iter()
            .any(|start| trimmed.starts_with(start));
    if is_escaped {
        format!("\\{trimmed}")
    } else {
        line.to_owned()
    }
}
