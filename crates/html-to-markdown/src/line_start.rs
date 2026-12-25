//! Port of `LineStart`: escapes text which would start a list, a
//! blockquote, a code block or a thematic break at the beginning of a line.
//!
//! Upstream: league/html-to-markdown src/LineStart.php

use crate::text::{ltrim, trim};

/// `LineStart::escape($line)`.
pub fn escape(line: &str) -> String {
    let mut line = escape_first_characters(line);
    // Numbers ending on ')' or '.' at the beginning of the line, followed by
    // a space or its end
    let digits = line.bytes().take_while(u8::is_ascii_digit).count();
    let rest = &line.as_bytes()[digits..];
    if digits > 0
        && matches!(rest.first(), Some(b')' | b'.'))
        && matches!(rest.get(1..), Some([] | [b' ', ..] | [b'\n']))
    {
        line.insert(digits, '\\');
    }
    line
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
