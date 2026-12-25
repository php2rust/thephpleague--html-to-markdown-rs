//! Port of `NoBreakSpaces`: spaces which keep the text either side of them
//! on the same line, such as `&nbsp;`.
//!
//! Upstream: league/html-to-markdown src/NoBreakSpaces.php

use crate::text::{is_space, replace_runs};

/// `[^\S\x{00A0}\x{2007}\x{202F}]`: any other whitespace.
const fn is_breaking(c: char) -> bool {
    is_space(c) && !matches!(c, '\u{A0}' | '\u{2007}' | '\u{202F}')
}

/// Each run of other whitespace as one space.
pub fn collapse_others(text: &str) -> String {
    replace_runs(text, ' ', is_breaking)
}

/// Like `trim()`, but also removes these, along with any other Unicode
/// whitespace.
pub fn trim(markdown: &str) -> &str {
    markdown.trim_matches(is_space)
}

/// Like `rtrim()`, but also removes these, along with any other Unicode
/// whitespace.
pub fn rtrim(markdown: &str) -> &str {
    markdown.trim_end_matches(is_space)
}
