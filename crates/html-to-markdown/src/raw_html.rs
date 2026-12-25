//! Port of `RawHtml`: Markdown is not parsed inside of a block of raw HTML,
//! so code cannot be protected by Markdown delimiters there.
//!
//! Upstream: league/html-to-markdown src/RawHtml.php

use std::fmt::Write as _;

use php2rs_compatibility_tools::value::html;

use crate::backticks;
use crate::dom::{Dom, NodeId};
use crate::preceding_markdown::{self, MAX_SIBLINGS};
use crate::text::is_ascii_space;

/// Tags which start an HTML block no matter what follows them on the line,
/// in any version of the spec.
const BLOCK_TAGS: &[&str] = &[
    "address",
    "article",
    "aside",
    "base",
    "basefont",
    "blockquote",
    "body",
    "caption",
    "center",
    "col",
    "colgroup",
    "dd",
    "details",
    "dialog",
    "dir",
    "div",
    "dl",
    "dt",
    "fieldset",
    "figcaption",
    "figure",
    "footer",
    "form",
    "frame",
    "frameset",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "head",
    "header",
    "hr",
    "html",
    "iframe",
    "legend",
    "li",
    "link",
    "main",
    "menu",
    "menuitem",
    "meta",
    "nav",
    "noframes",
    "ol",
    "optgroup",
    "option",
    "p",
    "param",
    "pre",
    "script",
    "search",
    "section",
    "source",
    "style",
    "summary",
    "table",
    "tbody",
    "td",
    "textarea",
    "tfoot",
    "th",
    "thead",
    "title",
    "tr",
    "track",
    "ul",
];

/// Tags whose contents are always put on the line they start on, so code is
/// never fenced inside of them.
pub const INLINE_CONTENT_TAGS: &[&str] = &[
    "a", "b", "em", "i", "strong", "h1", "h2", "h3", "h4", "h5", "h6", "p",
];

const TABLE_TAGS: &[&str] = &[
    "caption", "col", "colgroup", "table", "tbody", "td", "tfoot", "th", "thead", "tr",
];

pub fn is_inside_table(dom: &Dom, id: NodeId) -> bool {
    dom.is_descendant_of(id, TABLE_TAGS)
}

pub fn is_block_tag(tag: &str) -> bool {
    BLOCK_TAGS.iter().any(|name| name.eq_ignore_ascii_case(tag))
}

/// Whether the given output would start an HTML block when at the start of a
/// line.
pub fn starts_block(markdown: &str) -> bool {
    let Some(tag) = markdown.trim_start_matches([' ', '\t']).strip_prefix('<') else {
        return false;
    };
    if tag.starts_with(['!', '?']) {
        return true;
    }
    let tag = tag.strip_prefix('/').unwrap_or(tag);
    let end = tag
        .bytes()
        .position(|b| !b.is_ascii_alphanumeric())
        .unwrap_or(tag.len());
    let is_ended = tag
        .as_bytes()
        .get(end)
        .is_none_or(|&b| is_ascii_space(b) || matches!(b, b'/' | b'>'));
    is_ended && is_block_tag(&tag[..end])
}

/// Whether the element puts its own contents on the line it starts on,
/// regardless of what is around it.
pub fn puts_contents_inline(dom: &Dom, id: NodeId, flattens_table_cells: bool) -> bool {
    let tag = dom.tag_name(id);
    // As HTML, a script and the like make up a block which a blank line does
    // not end
    if INLINE_CONTENT_TAGS.contains(&tag)
        || matches!(tag, "script" | "style" | "textarea")
        || (flattens_table_cells && TABLE_TAGS.contains(&tag))
    {
        return true;
    }
    match tag {
        // A list item anywhere else is not output as part of a list which
        // starts on its own line. Nor is one which follows something other
        // than a list item, which has no blank line before it.
        "li" => !is_in_list(dom, id) || !starts_line(dom, id),
        // A list at the very start of a list item shares its line, which
        // leaves the rest of it misaligned
        "ol" | "ul" => starts_list_item(dom, id),
        _ => false,
    }
}

/// Whether a list item is directly inside of a list.
pub fn is_in_list(dom: &Dom, id: NodeId) -> bool {
    matches!(dom.parent_tag(id), Some("ol" | "ul"))
}

/// Whether a list item comes first in its list, or after something which
/// ended its line, as a list item does.
pub fn starts_line(dom: &Dom, id: NodeId) -> bool {
    // Giving up on a long run of empty siblings gives spaces, as whatever is
    // before them could be on the same line
    matches!(
        preceding_markdown::end_of_siblings(dom, id, &mut 0).last(),
        None | Some(b'\n')
    )
}

fn starts_list_item(dom: &Dom, id: NodeId) -> bool {
    if !dom.is_descendant_of(id, &["li"]) {
        return false;
    }
    let mut siblings = 0;
    let mut node = id;
    while let Some(parent) = dom.parent(node) {
        if preceding_markdown::has_content(dom, node, &mut siblings) {
            return false;
        }
        // Code is only sure to stay code when it is not fenced, so that is
        // what an unknown position has to lead to
        if siblings > MAX_SIBLINGS || dom.tag_name(parent) == "li" {
            return true;
        }
        node = parent;
    }
    false
}

/// Keeps the element as HTML around the Markdown which its children were
/// converted to.
pub fn from_element(dom: &Dom, id: NodeId) -> String {
    from_html(
        dom.tag_name(id),
        &dom.without_children_as_string(id),
        &dom.value(id),
    )
}

/// [`from_element`] with the element's tag name, its canonical form and its
/// value.
fn from_html(tag: &str, html: &str, value: &str) -> String {
    // The attributes must stay encoded, otherwise their values could break
    // out of their quotes
    if let Some((opening, name)) = opening_tag(html) {
        return format!("{}{value}</{name}>", backticks::escape_text(opening));
    }
    // Nodes which are not elements have no tag to keep
    if !html.starts_with('<') || html.starts_with("<!") || html.starts_with("<?") || html == "<" {
        return String::from_utf8_lossy(&html::html_entity_decode(html.as_bytes())).into_owned();
    }
    format!("<{tag}>{value}</{tag}>")
}

/// The tag the canonical form starts with, and its name:
/// `/^<([^\s>\/!?=]++)(?:\s++[^\s=>]++="[^"]*+")*+\s*+>/`.
fn opening_tag(html: &str) -> Option<(&str, &str)> {
    let is_space = |c: char| u8::try_from(c).is_ok_and(is_ascii_space);
    let rest = html.strip_prefix('<')?;
    let end = rest.find(|c| is_space(c) || matches!(c, '>' | '/' | '!' | '?' | '='))?;
    let (name, mut rest) = rest.split_at(end);
    if name.is_empty() {
        return None;
    }
    loop {
        let trimmed = rest.trim_start_matches(is_space);
        if let Some(after) = trimmed.strip_prefix('>') {
            return Some((&html[..html.len() - after.len()], name));
        }
        if trimmed.len() == rest.len() {
            return None;
        }
        let end = trimmed.find(|c| is_space(c) || matches!(c, '=' | '>'))?;
        let value = trimmed[end..].strip_prefix("=\"")?;
        if end == 0 {
            return None;
        }
        rest = value.split_once('"')?.1;
    }
}

/// `getCode($element)`.
pub fn code(dom: &Dom, id: NodeId) -> String {
    // Inside a <pre>, the code ends up as part of its content, which leaves
    // out any nested <pre> tags as well
    let names: &[&str] = if dom.is_descendant_of(id, &["pre"]) {
        &["code", "pre"]
    } else {
        &["code"]
    };
    // A carriage return alone also ends a line, and would be left out of any
    // indentation added later
    dom.content_without_tags(id, names)
        .replace("\r\n", "\n")
        .replace('\r', "\n")
}

/// `fromCode($code, $tag)`: an element holding the code which is safe both as
/// raw HTML and as inline HTML surrounded by Markdown.
pub fn from_code(code: &str, tag: &str) -> String {
    // An actual line break could end the HTML block which this is in
    let line_break = if tag == "pre" { "&#10;" } else { "" };
    let mut out = String::with_capacity(code.len());
    let mut chars = code.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\r' => {
                chars.next_if_eq(&'\n');
                out.push_str(line_break);
            }
            '\n' => out.push_str(line_break),
            c if c.is_ascii_punctuation() => {
                let _ = write!(out, "&#{};", u32::from(c));
            }
            c => out.push(c),
        }
    }
    if out.is_empty() {
        out
    } else {
        format!("<{tag}>{out}</{tag}>")
    }
}

/// tests/RawHtmlTest.php.
#[cfg(test)]
#[expect(non_snake_case, reason = "the names of the upstream tests")]
mod tests {
    use super::*;

    #[test]
    fn testFromElementKeepsAttributesEncoded() {
        let html = "<span title=\"&quot; onmouseover=&quot;alert(1)\">x</span>";
        assert_eq!(html, from_html("span", html, "x"));
    }

    #[test]
    fn testFromElementKeepsAttributesEncodedHoweverManyThereAre() {
        let html = format!("<span{}>x</span>", " a=\"&quot;>\"".repeat(200_000));
        assert_eq!(html, from_html("span", &html, "x"));
    }

    #[test]
    fn testFromElementGoesByTheSerializedTagName() {
        let html = "<place title=\"&quot;>\">x</place>";
        assert_eq!(html, from_html("st1:place", html, "x"));
    }

    #[test]
    fn testFromElementDropsAttributesItCannotMakeOut() {
        assert_eq!(
            "<span>x</span>",
            from_html("span", "<span title=&quot;>x</span>", "x")
        );
    }

    #[test]
    fn testFromElementDecodesNodesWhichAreNotElements() {
        assert_eq!("a < b", from_html("#cdata-section", "a &lt; b", "a < b"));
        assert_eq!(
            "<?php echo 1; ?>",
            from_html("php", "<?php echo 1; ?>", "echo 1; ")
        );
    }

    #[test]
    fn testFromCode() {
        assert_eq!(
            "<code>&#60;b&#62;a b&#60;&#47;b&#62;</code>",
            from_code("<b>a\n b</b>", "code")
        );
        assert_eq!(
            "<pre>&#96;a&#96;&#10;b&#124;c</pre>",
            from_code("`a`\nb|c", "pre")
        );
        assert_eq!("", from_code("", "code"));
    }
}
