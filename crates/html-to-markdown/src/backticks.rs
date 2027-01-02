//! Port of `Backticks`: code delimiters which their content cannot close.
//!
//! Upstream: league/html-to-markdown src/Backticks.php

use std::borrow::Cow;
use std::collections::HashSet;

use crate::raw_html;
use crate::text::is_ascii_space;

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

/// A name for the language which every parser can read, or nothing. Some take a
/// fence with any other characters after it for text, and whatever is in the
/// code block for HTML and Markdown.
pub fn fence_language(language: &str) -> &str {
    let language = match language.to_ascii_lowercase().as_str() {
        "c++" => "cpp",
        "c#" => "csharp",
        "f#" => "fsharp",
        _ => language,
    };
    let is_readable = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-');
    if language.bytes().all(is_readable) {
        language
    } else {
        ""
    }
}

/// The fence which a code block starts with, and the first word after it.
fn split_fence(code_block: &str) -> (&str, &str) {
    let info = code_block.trim_start_matches('`');
    let fence = &code_block[..code_block.len() - info.len()];
    let info = info.trim_start_matches([' ', '\t']);
    let end = info
        .find(|c: char| c == '`' || u8::try_from(c).is_ok_and(is_ascii_space))
        .unwrap_or(info.len());
    (fence, &info[..end])
}

/// Does the same for a code block which has already been fenced.
pub fn with_fence_language(code_block: &str) -> Cow<'_, str> {
    let (fence, language) = split_fence(code_block);
    let info = &code_block[fence.len()..];
    match info.find(['`', '\n']) {
        Some(end) if fence.len() >= 3 && info[end..].starts_with('\n') => Cow::Owned(format!(
            "{fence}{}{}",
            fence_language(language),
            &info[end..]
        )),
        _ => Cow::Borrowed(code_block),
    }
}

/// The code block as HTML if it could end early: some parsers end one at any
/// line with nothing but a fence on it, even when its own fence is longer.
pub fn with_reliable_end(code_block: &str) -> Cow<'_, str> {
    let (fence, language) = split_fence(code_block);
    let code = code_block
        .split_once('\n')
        .and_then(|(_, code)| code.len().checked_sub(fence.len()).map(|end| &code[..end]))
        .unwrap_or_default();
    let is_fence = |line: &str| {
        let line = line.trim_matches(|c| u8::try_from(c).is_ok_and(is_ascii_space));
        line.len() >= 3 && line.bytes().all(|b| b == b'`')
    };
    if fence.len() <= MAX_FENCE_LENGTH && !code.split('\n').any(is_fence) {
        return Cow::Borrowed(code_block);
    }
    let language = fence_language(language);
    let attributes = if language.is_empty() {
        String::new()
    } else {
        format!(" class=\"language-{language}\"")
    };
    // With all of the code on one line, some parsers would replace tabs with
    // the wrong number of spaces
    let html = raw_html::escape_code(code, "pre").replace('\t', "&#9;");
    Cow::Owned(format!("<pre><code{attributes}>{html}</code></pre>"))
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
