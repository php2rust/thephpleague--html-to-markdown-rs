//! PHP's string functions on the text of the converters: `trim()` and its
//! relatives, and the character classes their patterns use.
//!
//! Upstream: none

use std::sync::LazyLock;

use php2rs_compatibility_tools::regex::{Pcre, PcreError};
use php2rs_compatibility_tools::value::Thrown;

use crate::pattern;

/// `trim()`'s default characters.
pub const fn is_php_space(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\n' | b'\r' | b'\0' | 0x0b)
}

/// `\s` without the `u` flag.
pub const fn is_ascii_space(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\n' | b'\r' | 0x0b | 0x0c)
}

/// `\s` with the `u` flag, which PHP also gives Unicode's properties.
pub const fn is_space(c: char) -> bool {
    c.is_whitespace() || c == '\u{180E}'
}

/// `trim($s)`.
pub fn trim(s: &str) -> &str {
    ltrim(rtrim(s))
}

/// `ltrim($s)`.
pub fn ltrim(s: &str) -> &str {
    s.trim_start_matches(is_php_space_char)
}

/// `rtrim($s)`.
pub fn rtrim(s: &str) -> &str {
    s.trim_end_matches(is_php_space_char)
}

fn is_php_space_char(c: char) -> bool {
    u8::try_from(c).is_ok_and(is_php_space)
}

/// PHP's truthiness of a string.
pub fn truthy(s: &str) -> bool {
    !s.is_empty() && s != "0"
}

/// `preg_split('/\r\n|\r|\n/', $s)`.
pub fn split_lines(s: &str) -> Vec<&str> {
    let mut lines = Vec::new();
    let mut rest = s;
    while let Some(end) = rest.find(['\r', '\n']) {
        lines.push(&rest[..end]);
        let line_break = &rest[end..];
        rest = line_break
            .strip_prefix("\r\n")
            .unwrap_or_else(|| &line_break[1..]);
    }
    lines.push(rest);
    lines
}

/// Each run of the characters replaced by one `replacement`.
pub fn replace_runs(s: &str, replacement: char, matches: impl Fn(char) -> bool) -> String {
    let mut out = String::with_capacity(s.len());
    let mut in_run = false;
    for c in s.chars() {
        if !matches(c) {
            out.push(c);
        } else if !in_run {
            out.push(replacement);
        }
        in_run = matches(c);
    }
    out
}

static LETTER_OR_NUMBER: LazyLock<Result<Pcre, PcreError>> =
    LazyLock::new(|| Pcre::new(b"/[\\p{L}\\p{N}]/u"));

/// `[\p{L}\p{N}]`.
pub fn is_letter_or_number(c: char) -> Result<bool, Thrown> {
    if c.is_ascii() {
        return Ok(c.is_ascii_alphanumeric());
    }
    pattern(&LETTER_OR_NUMBER)?
        .is_match(c.encode_utf8(&mut [0; 4]).as_bytes())
        .map_err(|e| Thrown::new("LogicException", e.0, 0))
}

/// The same for what might be next to something.
pub fn is_word(c: Option<char>) -> Result<bool, Thrown> {
    c.map_or(Ok(false), is_letter_or_number)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_lines_as_preg_split() {
        assert_eq!(split_lines("a\r\nb\rc\nd"), ["a", "b", "c", "d"]);
        assert_eq!(split_lines("\n\r"), ["", "", ""]);
        assert_eq!(split_lines(""), [""]);
    }

    #[test]
    fn replaces_each_run_once() {
        assert_eq!("a b c ", replace_runs("a \t b\nc ", ' ', is_space));
    }
}
