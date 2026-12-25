//! Port of `LinkSyntax`: keeps attribute values inside of the part of a
//! Markdown link or image which they are output as.
//!
//! Upstream: league/html-to-markdown src/LinkSyntax.php

use crate::backticks;

/// Parsers give up on a destination with parentheses nested any deeper than
/// their limit.
const MAX_PARENTHESES_DEPTH: i32 = 3;

/// For a link title or the alternative text of an image.
pub fn escape_text(text: &str) -> String {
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
            '\0'..=' ' | '\x7F' | '"' | '<' | '>' | '\\' | '`' | '[' | ']' | '*' => true,
            '(' | ')' => escapes_parentheses,
            _ => false,
        };
        if is_escaped {
            const HEX: &[u8; 16] = b"0123456789ABCDEF";
            let code = c as usize;
            out.push('%');
            out.push(char::from(HEX[code >> 4]));
            out.push(char::from(HEX[code & 15]));
        } else {
            out.push(c);
        }
    }
    out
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
