//! Port of `Backticks`: code delimiters which their content cannot close.
//!
//! Upstream: league/html-to-markdown src/Backticks.php

use std::collections::HashSet;

/// Parsers take a longer run of backticks for text rather than the start of a
/// code span. The limit of cmark is 80, but others have a lower one, such as
/// md4c.
pub const MAX_SPAN_DELIMITER_LENGTH: usize = 31;

/// cmark ends a code block with a longer fence at any run of at least this
/// many.
pub const MAX_FENCE_LENGTH: usize = 255;

fn run_lengths(content: &str) -> impl Iterator<Item = usize> + '_ {
    content
        .split(|c| c != '`')
        .map(str::len)
        .filter(|&length| length > 0)
}

pub fn longest_run(content: &str) -> usize {
    run_lengths(content).max().unwrap_or(0)
}

/// A fence which cannot be closed by anything inside of the given content,
/// unless it is over the maximum length.
pub fn fence_for(content: &str) -> String {
    "`".repeat(3.max(longest_run(content) + 1))
}

/// The content in a code span which cannot be closed by anything inside of
/// it.
pub fn wrap_span(content: &str) -> String {
    // An empty span would leave behind an unmatched delimiter which could
    // pair up with a later one
    if content.is_empty() {
        return String::new();
    }
    // A span is only closed by a run of exactly the same length as the one
    // which opened it
    let run_lengths: HashSet<usize> = run_lengths(content).collect();
    let mut length = 1;
    while run_lengths.contains(&length) {
        length += 1;
    }
    let delimiter = "`".repeat(length);
    // Keep backticks at the edges of the content from merging into the
    // delimiters, and spaces at both edges from being taken as this same
    // padding
    let is_padded =
        content.starts_with(' ') && content.ends_with(' ') && !content.trim_matches(' ').is_empty();
    let padding = if content.starts_with('`') || content.ends_with('`') || is_padded {
        " "
    } else {
        ""
    };
    format!("{delimiter}{padding}{content}{padding}{delimiter}")
}

/// Keeps literal backticks from pairing up with the delimiter of a code
/// span, and line breaks from starting a new line in the Markdown.
///
/// An entity is used because backslashes are not always escaped, so one
/// could undo a backslash escape.
pub fn escape_text(text: &str) -> String {
    text.replace('`', "&#96;")
        .replace("\r\n", " ")
        .replace(['\r', '\n'], " ")
}
