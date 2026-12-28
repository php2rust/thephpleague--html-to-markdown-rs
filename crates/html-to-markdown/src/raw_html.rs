//! Port of `RawHtml`: Markdown is not parsed inside of a block of raw HTML,
//! so code cannot be protected by Markdown delimiters there.
//!
//! Upstream: league/html-to-markdown src/RawHtml.php

use std::fmt::Write as _;
use std::sync::LazyLock;

use php2rs_compatibility_tools::regex::{Pcre, PcreError};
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

/// Tags whose contents are only text to browsers, though older versions of
/// libxml parse some of them like any other. GitHub Flavored Markdown escapes
/// all of these tags, but not their contents.
const TEXT_ONLY_TAGS: &[&str] = &[
    "iframe",
    "noembed",
    "noframes",
    "plaintext",
    "script",
    "style",
    "textarea",
    "title",
    "xmp",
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

/// Whether Markdown parsers would recognize the tag, rather than taking all
/// of it for text.
pub fn is_valid_tag_name(tag: &str) -> bool {
    tag.starts_with(|c: char| c.is_ascii_alphabetic())
        && tag.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

/// Keeps the element as HTML around the Markdown which its children were
/// converted to.
///
/// Any part of a tag which Markdown parsers do not recognize would make all
/// of it text, and so Markdown of its own which could break up a code span
/// after it. That leaves out an attribute, or both tags if it is their name.
///
/// `keeps_comments` is whether there can be comments in the output.
pub fn from_element(dom: &Dom, id: NodeId, keeps_comments: bool) -> String {
    let tag = dom.tag_name(id);
    let value = dom.value(id);
    if TEXT_ONLY_TAGS.contains(&tag)
        && (might_be_parsed(&value, keeps_comments)
            || (dom.is_descendant_of(id, &["a"]) && might_end_link(&value)))
    {
        return String::new();
    }
    from_html(tag, &dom.without_children_as_string(id), &value)
}

/// [`from_element`] with the element's tag name, its canonical form and its
/// value.
fn from_html(tag: &str, html: &str, value: &str) -> String {
    let name = html.strip_prefix('<').map_or("", |html| {
        html.find(is_tag_name_end).map_or(html, |end| &html[..end])
    });
    let (name, attributes) = match filter_attributes(html) {
        Some(attributes) if !name.is_empty() => (name, attributes),
        // Nodes which are not elements have no tag to keep
        _ if !html.starts_with('<')
            || matches!(html.as_bytes().get(1), None | Some(b'!' | b'?')) =>
        {
            return decode(html);
        }
        _ => (tag, String::new()),
    };
    if !is_valid_tag_name(name) {
        return value.to_owned();
    }
    format!("<{name}{attributes}>{value}</{name}>")
}

fn decode(html: &str) -> String {
    String::from_utf8_lossy(&html::html_entity_decode(html.as_bytes())).into_owned()
}

/// `[^ >\/!?=]` ends at one of these.
const fn is_tag_name_end(c: char) -> bool {
    matches!(c, ' ' | '>' | '/' | '!' | '?' | '=')
}

/// The attributes of the tag which the HTML starts with, each after a space,
/// or `None` if it does not start with one:
/// `/^<[^ >\/!?=]++((?: [^ =>]++="[^"]*+")*+)>/`.
fn filter_attributes(html: &str) -> Option<String> {
    let html = html.strip_prefix('<')?;
    let end = html.find(is_tag_name_end).filter(|&end| end > 0)?;
    let mut rest = &html[end..];
    let mut attributes = String::new();
    // Only a space comes before each one, while names can contain other
    // whitespace, such as a vertical tab
    while let Some(attribute) = rest.strip_prefix(' ') {
        let end = attribute.find([' ', '=', '>']).filter(|&end| end > 0)?;
        let (name, value) = attribute.split_at(end);
        let value = value.strip_prefix("=\"")?;
        let (value, after) = value.split_once('"')?;
        if is_valid_attribute_name(name) {
            let _ = write!(attributes, " {name}=\"{value}\"");
        }
        rest = after;
    }
    // The attributes must stay encoded, otherwise their values could break
    // out of their quotes. Some parsers do not recognize every tag, and would
    // then take a link in one of these for an actual one.
    rest.starts_with('>').then(|| {
        backticks::escape_text(&attributes)
            .replace('[', "&#91;")
            .replace(']', "&#93;")
    })
}

/// `[A-Za-z_:][A-Za-z0-9_.:-]*+`.
fn is_valid_attribute_name(name: &str) -> bool {
    name.starts_with(|c: char| c.is_ascii_alphabetic() || matches!(c, '_' | ':'))
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b':' | b'-'))
}

/// `:?+` and the property of a selector such as `[a]:hover`, after its `]:`.
macro_rules! selector {
    () => {
        r":?+(?!(?:javascript|vbscript|data|file|https?|ftp|mailto):)[a-z-]++(?![&\\])"
    };
}

/// A tag or comment, a link, a code fence, a definition of where links with
/// its label go, or the delimiter row of a table, which has the line before
/// it as its header. Any of the lines could be in a list item, blockquote or
/// description list. The label of a definition could also start in an earlier
/// tag, as it can have tags in it.
static MARKDOWN_OUTSIDE: LazyLock<Result<Pcre, PcreError>> = LazyLock::new(|| {
    Pcre::new(
        concat!(
            r"/<[A-Za-z\/!?]|\]\(",
            r"|\R[ \t>*+\-0-9.):]*+(?:```|~~~)",
            r"|(?:^|\R)[ \t>*+\-0-9.):~]*+\[[^\[\]]++(?:(?<=\\)[\[\]]|\]:(?!",
            selector!(),
            "))",
            r"|^(?:[^\[\]\\]++|\\[\s\S])*+\]:(?!",
            selector!(),
            ")",
            r"|\R(?=\V*\|)[ \t>*+0-9.):|]*+-[ \t>*+\-0-9.):|]*+(?=\R)/iu",
        )
        .as_bytes(),
    )
});

/// Whether text inside of a tag could be taken for HTML, or for Markdown
/// which affects what is outside of the tag.
///
/// Some parsers only escape the tag, as with the tagfilter extension of GFM,
/// so the same goes for a link, or a definition of where links with its label
/// go. A selector such as `[a]:hover` in CSS looks like one of those, but is
/// harmless.
fn might_be_parsed(text: &str, keeps_comments: bool) -> bool {
    // Code after the tag is kept as HTML, but the start of a comment could end
    // up inside of a code span, or escaped
    if keeps_comments && (text.contains('`') || text.ends_with('\\')) {
        return true;
    }
    // The last one of an odd number of backslashes would escape the closing
    // tag
    if (text.len() - text.trim_end_matches('\\').len()) % 2 == 1 {
        return true;
    }
    MARKDOWN_OUTSIDE
        .as_ref()
        .ok()
        .and_then(|markdown| markdown.is_match(text.as_bytes()).ok())
        .unwrap_or(true)
}

/// Whether a link around the text could end early, along with a definition in
/// the text for where it goes instead.
fn might_end_link(text: &str) -> bool {
    text.contains(['`', '[', ']']) || text.ends_with('\\')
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

/// `getAttributes($element)`: the attributes which the element's tag can be
/// kept with, each after a space.
pub fn attributes(dom: &Dom, id: NodeId) -> String {
    filter_attributes(&dom.without_children_as_string(id)).unwrap_or_default()
}

/// `fromCodeElement($element, $codeAttributes)`: keeps `<code>` or `<pre>` as
/// HTML, along with its attributes but none of the tags inside of it.
///
/// There are `code_attributes` if all of the contents were in a `<code>` with
/// these attributes.
pub fn from_code_element(dom: &Dom, id: NodeId, code_attributes: Option<&str>) -> String {
    let tag = dom.tag_name(id);
    let code = escape_code(&dom.value(id), tag);
    if code.is_empty() {
        return code;
    }
    let attributes = attributes(dom, id);
    code_attributes.map_or_else(
        || format!("<{tag}{attributes}>{code}</{tag}>"),
        |inner| format!("<{tag}{attributes}><code{inner}>{code}</code></{tag}>"),
    )
}

/// `fromCode($code, $tag)`: an element holding the code which is safe both as
/// raw HTML and as inline HTML surrounded by Markdown.
pub fn from_code(code: &str, tag: &str) -> String {
    let code = escape_code(code, tag);
    if code.is_empty() {
        code
    } else {
        format!("<{tag}>{code}</{tag}>")
    }
}

fn escape_code(code: &str, tag: &str) -> String {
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
    out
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

        let html = format!("<span{}>x</span>", " .a=\" .b=\"".repeat(200_000));
        assert_eq!("<span>x</span>", from_html("span", &html, "x"));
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
    fn testFromElementLeavesOutTagsWithInvalidNames() {
        for tag in ["x`y", "x_y", "x:y", "1x"] {
            let html = format!("<{tag}>a</{tag}>");
            assert_eq!("a", from_html(tag, &html, "a"));
            let html = format!("<{tag} title=b>a</{tag}>");
            assert_eq!("a", from_html(tag, &html, "a"));
        }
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
