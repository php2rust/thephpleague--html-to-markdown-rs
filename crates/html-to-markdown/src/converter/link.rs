//! Port of `LinkConverter`.
//!
//! Upstream: league/html-to-markdown src/Converter/LinkConverter.php

use php2rs_compatibility_tools::value::url::rawurldecode;

use crate::dom::NodeId;
use crate::engine::Engine;
use crate::{email, line_start, link_syntax, raw_html};

impl Engine<'_> {
    pub(super) fn link(&self, id: NodeId) -> String {
        let href = link_syntax::escape_destination(self.dom.attribute(id, "href"));
        let title = link_syntax::escape_text(self.dom.attribute(id, "title"));
        let value = self.dom.value(id);
        let text = value.trim_matches(['\t', '\n', '\r', '\0', '\x0B']);
        if href.is_empty() {
            return if !self.config.truthy("strip_placeholder_links") {
                raw_html::from_element(&self.dom, id, false)
            } else if line_start::ends_in_dashes(&value) {
                format!("{text}\n\n")
            } else {
                text.to_owned()
            };
        }
        let destination = link_syntax::escape_entities(&href);
        if !title.is_empty() {
            return format!("[{text}]({destination} \"{title}\")");
        }
        if destination == href
            && plain_text(text)
                .is_some_and(|label| !label.contains('|') && is_same_url(&href, &label))
            && self.can_be_autolink(&href)
            && has_scheme(&href)
        {
            return format!("<{href}>");
        }
        if href.strip_prefix("mailto:") == Some(text)
            && email::is_valid(text)
            && !text.starts_with(['!', '?'])
            && self.can_be_autolink(text)
        {
            return format!("<{text}>");
        }
        format!("[{text}]({destination})")
    }

    /// Where Markdown is not parsed, a browser takes an autolink for a tag,
    /// with anything after a `/` in it as an attribute.
    ///
    /// Parsers disagree on where that is, such as after a blank line inside of
    /// a `<div>`, so anything which could give an attribute a value is never
    /// autolinked. No meaningful attribute has a `?` or `#` in its name, which
    /// leaves query strings alone, but a quoted value in one could be followed
    /// by another attribute.
    fn can_be_autolink(&self, target: &str) -> bool {
        self.config.truthy("use_autolinks")
            && !self.might_not_be_parsed
            && !target.contains("='")
            && !has_attribute(target)
    }
}

/// `~/[^/=?#]++=~`.
fn has_attribute(target: &str) -> bool {
    target.split('/').skip(1).any(|part| {
        part.find(['=', '?', '#'])
            .is_some_and(|end| end > 0 && part[end..].starts_with('='))
    })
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
                    .filter(|c| matches!(c, '*' | '_' | '[' | ']' | '|' | '\\' | '#'))?,
            ),
            '*' | '_' | '[' | ']' | '|' | '`' | '<' | '>' | '\n' => return None,
            c => text.push(c),
        }
    }
    // Backticks were escaped last, so are undone first
    let text = text.replace("&#96;", "`").replace("&#94;", "^");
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
