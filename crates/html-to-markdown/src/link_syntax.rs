//! Port of `LinkSyntax`: keeps attribute values inside of the part of a
//! Markdown link or image which they are output as.
//!
//! Upstream: league/html-to-markdown src/LinkSyntax.php

use crate::backticks;

/// Parsers give up on a destination with parentheses nested any deeper than
/// their limit.
const MAX_PARENTHESES_DEPTH: i32 = 3;

/// For a link title or the alternative text of an image.
///
/// `strikethrough` is whether that is converted.
pub fn escape_text(text: &str, strikethrough: bool) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '\\' => out.push_str("&#92;"),
            '"' => out.push_str("&quot;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '[' => out.push_str("&#91;"),
            ']' => out.push_str("&#93;"),
            '*' => out.push_str("&#42;"),
            '_' => out.push_str("&#95;"),
            '^' => out.push_str("&#94;"),
            '~' if strikethrough => out.push_str("&#126;"),
            c => out.push(c),
        }
    }
    backticks::escape_text(&out)
}

pub fn escape_destination(url: &str) -> String {
    let escapes_parentheses = !has_balanced_parentheses(url);
    let mut out = String::with_capacity(url.len());
    for c in url.chars() {
        let is_escaped = match c {
            // A table could replace a `|` with anything, as set by
            // `table_pipe_escape`
            '\0'..=' ' | '\x7F' | '|' | '"' | '<' | '>' | '\\' | '`' | '[' | ']' | '*' => true,
            '(' | ')' => escapes_parentheses,
            _ => false,
        };
        if is_escaped {
            push_encoded(&mut out, c);
        } else {
            out.push(c);
        }
    }
    encode_separators_at_the_ends(&out)
}

fn push_encoded(out: &mut String, c: char) {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    for &byte in c.encode_utf8(&mut [0; 4]).as_bytes() {
        out.push('%');
        out.push(char::from(HEX[usize::from(byte >> 4)]));
        out.push(char::from(HEX[usize::from(byte & 15)]));
    }
}

/// Some parsers would leave these out at either end, which could make a
/// relative URL an absolute one.
fn encode_separators_at_the_ends(url: &str) -> String {
    // `[\p{Z}\x{85}\x{FEFF}]`
    let is_separator = |c: char| {
        matches!(c, '\u{85}' | '\u{FEFF}') || (c.is_whitespace() && !matches!(c, '\t'..='\r'))
    };
    let rest = url.trim_start_matches(is_separator);
    let middle = rest.trim_end_matches(is_separator);
    let mut out = String::with_capacity(url.len());
    url[..url.len() - rest.len()]
        .chars()
        .for_each(|c| push_encoded(&mut out, c));
    out.push_str(middle);
    rest[middle.len()..]
        .chars()
        .for_each(|c| push_encoded(&mut out, c));
    out
}

/// Keeps anything in an escaped destination which looks like an entity from
/// being decoded, which could turn a relative URL into a `javascript:` one.
/// Autolinks do not support this, as only some parsers decode entities in
/// those.
///
/// Along with strikethrough, the same goes for anything which looks like its
/// delimiters.
pub fn escape_entities(destination: &str, strikethrough: bool) -> String {
    let mut out = String::with_capacity(destination.len());
    let mut parts = destination.split('&');
    out.extend(parts.next());
    for part in parts {
        out.push('&');
        let name = part.strip_prefix('#').unwrap_or(part);
        let end = name.find(|c: char| !c.is_ascii_alphanumeric());
        if end.is_some_and(|end| end > 0 && name[end..].starts_with(';')) {
            out.push_str("amp;");
        }
        out.push_str(part);
    }
    if strikethrough {
        out.replace("~~", "%7E%7E")
    } else {
        out
    }
}

/// Whether any square bracket is without its other half, with or without
/// backslashes before them.
pub fn has_unpaired_brackets(text: &str) -> bool {
    let mut depth = 0;
    for b in text.bytes() {
        match b {
            b'[' => depth += 1,
            b']' => depth -= 1,
            _ => {}
        }
        if depth < 0 {
            return true;
        }
    }
    depth != 0
}

fn has_balanced_parentheses(url: &str) -> bool {
    let mut depth = 0;
    for b in url.bytes() {
        match b {
            b'(' => depth += 1,
            b')' => depth -= 1,
            _ => {}
        }
        if !(0..=MAX_PARENTHESES_DEPTH).contains(&depth) {
            return false;
        }
    }
    depth == 0
}
