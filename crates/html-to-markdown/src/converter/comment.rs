//! Port of `CommentConverter`.
//!
//! Upstream: league/html-to-markdown src/Converter/CommentConverter.php

use php2rs_compatibility_tools::value::Value;

use crate::configuration::Configuration;
use crate::dom::NodeId;
use crate::engine::Engine;
use crate::preceding_markdown;
use crate::text::{is_ascii_space, trim};

impl Engine<'_> {
    pub(super) fn comment(&self, id: NodeId) -> String {
        let value = self.dom.value(id);
        if !is_kept(&value, self.config) {
            return String::new();
        }
        // A backslash before it would make the whole of it text
        let separator = if preceding_markdown::ends_in_escape(&self.dom, id) {
            " "
        } else {
            ""
        };
        format!("{separator}<!--{}-->", on_one_line(&value))
    }
}

/// Wherever it ends up, a line after the first could otherwise be outside of
/// the comment, such as past the end of a heading.
fn on_one_line(text: &str) -> String {
    let is_space = |c: char| u8::try_from(c).is_ok_and(is_ascii_space);
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find(is_space) {
        let (before, after) = rest.split_at(start);
        let end = after.find(|c| !is_space(c)).unwrap_or(after.len());
        let (space, after) = after.split_at(end);
        out.push_str(before);
        out.push_str(if space.contains(['\r', '\n']) {
            " "
        } else {
            space
        });
        rest = after;
    }
    out.push_str(rest);
    out
}

/// `isKept($comment, $config)`: whether a comment is output, rather than left
/// out.
pub fn is_kept(text: &str, config: &Configuration) -> bool {
    let is_preserved = match config.get_option("preserve_comments", Value::Null) {
        Value::Bool(is_preserved) => is_preserved,
        Value::Array(list) => list
            .values()
            .any(|v| matches!(v, Value::String(s) if s.as_bytes() == trim(text).as_bytes())),
        _ => false,
    };
    is_preserved && can_be_kept(text)
}

/// Whether the text would stay inside of the comment, which browsers or
/// Markdown parsers would otherwise end early, letting the rest of it through
/// as HTML.
fn can_be_kept(text: &str) -> bool {
    !(text.starts_with('>') || text.starts_with("->") || text.contains("--") || text.ends_with('-'))
}
