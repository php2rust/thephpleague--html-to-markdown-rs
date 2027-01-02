//! Port of `LinkConverter`.
//!
//! Upstream: league/html-to-markdown src/Converter/LinkConverter.php

use std::borrow::Cow;

use php2rs_compatibility_tools::value::url::rawurldecode;

use super::header::is_heading;
use crate::dom::NodeId;
use crate::engine::Engine;
use crate::text::{ltrim, rtrim, trim};
use crate::{email, line_start, link_syntax, raw_html};

impl Engine<'_> {
    pub(super) fn link(&self, id: NodeId) -> String {
        let href = link_syntax::escape_destination(self.dom.attribute(id, "href"));
        let strikethrough = self.converts_strikethrough();
        let title = link_syntax::escape_text(self.dom.attribute(id, "title"), strikethrough);
        let value = self.dom.value(id);
        let text = value.trim_matches(['\t', '\n', '\r', '\0', '\x0B']);
        if href.is_empty() {
            return if self.config.truthy("strip_placeholder_links") {
                text.to_owned() + self.separator(id, &value)
            } else {
                raw_html::from_element(&self.dom, id, false, strikethrough)
            };
        }
        let text = &self.in_one_paragraph(id, text);
        let destination = link_syntax::escape_entities(&href, strikethrough);
        if !title.is_empty() {
            return format!("[{text}]({destination} \"{title}\")");
        }
        // Along with strikethrough, text has its tildes escaped, so any others
        // are delimiters which an autolink would show
        let contains_deletion = strikethrough && has_unescaped_tilde(text);
        if destination == href
            && !contains_deletion
            && plain_text(text)
                .is_some_and(|label| !label.contains('|') && is_same_url(&href, &label))
            && self.can_be_autolink(&href)
            && has_scheme(&href)
        {
            return format!("<{href}>");
        }
        if href.strip_prefix("mailto:") == Some(text)
            && !contains_deletion
            && email::is_valid(text)
            && !text.starts_with(['!', '?'])
            && self.can_be_autolink(text)
        {
            return format!("<{text}>");
        }
        format!("[{text}]({destination})")
    }

    /// `keepInOneParagraph()`: replaces line breaks which would end the
    /// paragraph the link is in, and so the link: any before a blank line, or
    /// before a line which could start a block. Some parsers would then make a
    /// different link out of its text.
    fn in_one_paragraph<'t>(&self, id: NodeId, text: &'t str) -> Cow<'t, str> {
        if !text.contains('\n') {
            return Cow::Borrowed(text);
        }
        let line_break = if self.is_inside_atx_heading(id) {
            "<br>"
        } else {
            self.line_break()
        };
        let mut out = String::with_capacity(text.len());
        let mut is_after_blank = false;
        let mut last_start = None;
        for line in text.split('\n') {
            if trim(line).is_empty() {
                is_after_blank = true;
                continue;
            }
            let mut line = line;
            if let Some(last) = last_start {
                let is_block_start = line_start::might_start_block(line);
                if is_block_start || is_after_blank || line_break == "<br>" {
                    out.truncate(last + rtrim(&out[last..]).len());
                    out.push_str(if is_block_start { "<br>" } else { line_break });
                    line = ltrim(line);
                } else {
                    out.push('\n');
                }
            }
            last_start = Some(out.len());
            out.push_str(line);
            is_after_blank = false;
        }
        Cow::Owned(out)
    }

    /// `getSeparator()`: what keeps the text of a stripped link apart from
    /// what follows, in place of the blank line after a block at its end.
    fn separator(&self, id: NodeId, value: &str) -> &'static str {
        let content = rtrim(value);
        if content.is_empty() || !value[content.len()..].contains("\n\n") {
            return "";
        }
        if line_start::ends_in_dashes(value) {
            return "\n\n";
        }
        if self
            .dom
            .next_sibling(id)
            .is_some_and(|next| self.dom.tag_name(next) == "br")
        {
            return "";
        }
        if !self.is_inside_inline_markdown {
            "\n\n"
        } else if self.is_followed_inline(id) {
            " "
        } else {
            ""
        }
    }

    fn is_inside_atx_heading(&self, id: NodeId) -> bool {
        self.dom
            .ancestors(id)
            .find(|&ancestor| is_heading(self.dom.tag_name(ancestor)))
            .is_some_and(|heading| !self.is_setext(heading))
    }

    /// Where Markdown is not parsed, a browser takes an autolink for a tag,
    /// with anything after a `/` in it as an attribute.
    ///
    /// Parsers disagree on where that is, such as after a blank line inside of
    /// a `<div>`, so anything which could give an attribute a value is never
    /// autolinked. No meaningful attribute has a `?` or `#` in its name, which
    /// leaves query strings alone, but a quoted value in one could be followed
    /// by another attribute.
    ///
    /// Some parsers also take one such as `tel:123` for a tag with an
    /// attribute, which starts an HTML block.
    fn can_be_autolink(&self, target: &str) -> bool {
        self.config.truthy("use_autolinks")
            && !self.might_not_be_parsed
            && !target.contains("='")
            && !has_attribute(target)
            && !is_like_attribute(target)
    }
}

/// `~/[^/=?#]++=~`.
fn has_attribute(target: &str) -> bool {
    target.split('/').skip(1).any(|part| {
        part.find(['=', '?', '#'])
            .is_some_and(|end| end > 0 && part[end..].starts_with('='))
    })
}

/// `~^\w++:[\w:.-]*+(?:=|/?\z)~`.
fn is_like_attribute(target: &str) -> bool {
    let is_word = |c: char| c.is_ascii_alphanumeric() || c == '_';
    let after = target.trim_start_matches(is_word);
    if after.len() == target.len() || !after.starts_with(':') {
        return false;
    }
    let rest = after.trim_start_matches(|c| is_word(c) || matches!(c, ':' | '.' | '-'));
    matches!(rest, "" | "/") || rest.starts_with('=')
}

/// `/(?<!\\)~/`.
fn has_unescaped_tilde(markdown: &str) -> bool {
    markdown
        .match_indices('~')
        .any(|(at, _)| !markdown[..at].ends_with('\\'))
}

/// `getPlainText($markdown)`: undoes the escaping of text, or returns nothing
/// where the Markdown has more than text in it.
fn plain_text(markdown: &str) -> Option<String> {
    let mut text = String::with_capacity(markdown.len());
    let mut chars = markdown.chars();
    while let Some(c) = chars.next() {
        // Text has all of these escaped, and its line breaks collapsed, so
        // any others came from elements inside of the link
        match c {
            '\\' => text.push(
                chars
                    .next()
                    .filter(|c| matches!(c, '*' | '_' | '[' | ']' | '|' | '\\' | '#' | '~'))?,
            ),
            '*' | '_' | '[' | ']' | '|' | '`' | '<' | '>' | '\n' => return None,
            c => text.push(c),
        }
    }
    // These were escaped last, so are undone first
    let text = text
        .replace("&#96;", "`")
        .replace("&#94;", "^")
        .replace("&#91;", "[")
        .replace("&#93;", "]");
    // htmlspecialchars_decode(ENT_NOQUOTES)
    let mut out = String::with_capacity(text.len());
    let mut rest = text.as_str();
    while let Some(start) = rest.find('&') {
        out.push_str(&rest[..start]);
        rest = &rest[start..];
        let (length, decoded) = [("&amp;", '&'), ("&lt;", '<'), ("&gt;", '>')]
            .iter()
            .find(|(entity, _)| rest.starts_with(entity))
            .map_or((1, '&'), |(entity, c)| (entity.len(), *c));
        out.push(decoded);
        rest = &rest[length..];
    }
    out.push_str(rest);
    Some(out)
}

/// The label may show characters which are percent-encoded in the
/// destination, such as a `/` for `%2F`.
fn is_same_url(href: &str, label: &str) -> bool {
    rawurldecode(href.as_bytes()) == rawurldecode(label.as_bytes())
}

/// `/^[A-Za-z][A-Za-z0-9.+-]{1,31}:/`.
fn has_scheme(href: &str) -> bool {
    let Some((scheme, _)) = href.split_once(':') else {
        return false;
    };
    (2..=32).contains(&scheme.len())
        && scheme.starts_with(|c: char| c.is_ascii_alphabetic())
        && scheme
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'+' | b'-'))
}
