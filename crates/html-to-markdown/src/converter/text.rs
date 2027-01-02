//! Port of `TextConverter`.
//!
//! Upstream: league/html-to-markdown src/Converter/TextConverter.php

use std::iter;
use std::sync::LazyLock;

use php2rs_compatibility_tools::regex::{Pcre, PcreError};
use php2rs_compatibility_tools::value::Thrown;

use crate::dom::NodeId;
use crate::element::ElementRef;
use crate::engine::Engine;
use crate::preceding_markdown::{self, MAX_SIBLINGS};
use crate::text::{is_php_space, is_space, is_word};
use crate::{backticks, line_start, link_syntax, no_break_spaces, pattern, raw_html};

static LETTER: LazyLock<Result<Pcre, PcreError>> = LazyLock::new(|| Pcre::new(b"/\\p{L}/u"));

impl Engine<'_> {
    pub(super) fn text(&self, element: ElementRef) -> Result<String, Thrown> {
        let id = element.id;
        let value = self.dom.value(id);
        let parent = self.dom.parent_tag(id);

        let mut text: &str = &value;
        if text.starts_with('\n') && !self.needs_word_separator(id) {
            text = text.trim_start_matches('\n');
        }
        // Sequences of invisible characters become spaces, other than those
        // which keep text on the same line
        let mut markdown = no_break_spaces::collapse_others(text);

        let is_escaped = parent != Some("div") || self.config.truthy("strip_tags");
        let is_inside_a = self.dom.is_descendant_of(id, &["a"]);
        if is_escaped {
            markdown = if is_inside_a {
                escape_with_backslashes(&markdown)
            } else {
                escape_words(&markdown)?
            };
            if let Some(start) = self.heading_start(id, &markdown) {
                markdown.insert(start, '\\');
            }
        }
        if self.is_own_line_after_break(element) && !is_raw_html_block(parent) {
            // It would otherwise underline the line before it as a setext
            // heading
            let start = markdown.len() - markdown.trim_start_matches(' ').len();
            if is_underline(&markdown[start..]) {
                markdown.insert(start, '\\');
            }
        }
        if !markdown.is_empty() && markdown.chars().all(is_space) {
            let is_dropped = self.dom.next_node(id).is_none_or(|next| {
                self.dom.is_block(next) || matches!(self.dom.tag_name(next), "pre" | "table")
            });
            if is_dropped || self.is_indentation_in_list(id) {
                markdown.clear();
            }
        }

        // htmlspecialchars(ENT_NOQUOTES)
        markdown = markdown
            .replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;");
        if let Some(at) = self.list_marker(id, &markdown)
            && self.starts_line_outside_of_paragraph(id, &markdown)
        {
            // Any `*` is already escaped. A backslash would show if an HTML
            // block before the text reaches it.
            let marker = char::from(markdown.as_bytes()[at]);
            let marker = if self.might_not_be_parsed {
                format!("&#{};", u32::from(marker))
            } else {
                format!("\\{marker}")
            };
            markdown.replace_range(at..=at, &marker);
        }
        // A backslash would show where the <div> keeps its text in an HTML
        // block, but a blank line inside of it ends the block, and the <div>
        // could be in the middle of a line, where it is parsed. Markdown takes
        // these as text. An underscore can only make emphasis or a thematic
        // break, and as an entity would break up an autolink in GFM.
        if !is_escaped {
            markdown = markdown
                .replace('*', "&#42;")
                .replace('[', "&#91;")
                .replace('\\', "&#92;")
                .replace(']', "&#93;")
                .replace('|', "&#124;");
            if markdown.starts_with('#') {
                markdown.replace_range(..1, "&#35;");
            }
        }
        markdown = self.without_nested_links(id, markdown);
        markdown = self.without_link_definition(id, markdown, is_inside_a);
        if markdown.contains('^') {
            escape_carets(&mut markdown, is_inside_a);
        }
        markdown = backticks::escape_text(&markdown);
        markdown = if !self.converts_strikethrough() {
            escape_tildes(&markdown)?
        } else if is_escaped {
            escape_deletions(&markdown, is_inside_a, br"\~")?
        } else {
            escape_deletions(&markdown, is_inside_a, b"&#126;")?
        };

        // On a line of its own, such as `:-`, this would make a table out of
        // the line before it, and any `|` in code after it would then end the
        // code. Text split across nodes could add up to one. As `- ` cannot,
        // it is left as a list marker.
        if let Some(start) = delimiter_row_start(&markdown)
            && self.text_might_start_line(id)
        {
            let entity = if markdown[start..].starts_with(':') {
                "&#58;"
            } else {
                "&#45;"
            };
            markdown.replace_range(start..=start, entity);
        }

        // Paragraphs do this on their own
        if self.starts_item_or_quote(id) {
            let line = markdown.trim_start_matches(' ');
            if !line.is_empty() {
                // The item or quote trims these spaces where it really
                // starts, but they are needed after text that was not found
                let spaces = &markdown[..markdown.len() - line.len()];
                return Ok(spaces.to_owned() + &line_start::escape(line));
            }
        }
        Ok(markdown)
    }

    fn needs_word_separator(&self, id: NodeId) -> bool {
        preceding_markdown::end_of_inline_content(&self.dom, id)
            .last()
            .is_some_and(|b| !is_php_space(b))
    }

    /// Where the character is which makes a list marker of the start of the
    /// text, if it is one:
    /// `~^ ?+(?:\d{1,9}+(?=[.)])|(?=[-+]))(?=.(?: ))~`.
    fn list_marker(&self, id: NodeId, markdown: &str) -> Option<usize> {
        let text = markdown.strip_prefix(' ').unwrap_or(markdown);
        let after_number = text.trim_start_matches(|c: char| c.is_ascii_digit());
        let digits = text.len() - after_number.len();
        let rest = match digits {
            0 => text.strip_prefix(['-', '+']),
            1..=9 => after_number.strip_prefix(['.', ')']),
            _ => None,
        }?;
        // The space can be in the next text where emphasis was merged or
        // unwrapped
        let is_marker = rest.starts_with(' ')
            || (rest.is_empty()
                && self
                    .dom
                    .next_sibling(id)
                    .is_some_and(|next| self.dom.is_text(next)));
        is_marker.then(|| markdown.len() - rest.len() - 1)
    }

    /// `withoutNestedLinks()`: some parsers ignore the backslashes before
    /// brackets in the text of a link, which can also reach past the end of one
    /// that they do not recognize.
    fn without_nested_links(&self, id: NodeId, markdown: String) -> String {
        if !markdown.contains("\\[") && !markdown.contains("\\]") {
            return markdown;
        }
        let dom = &self.dom;
        // One without a destination is not output as a link
        let mut next = None;
        let mut link = Some(id);
        while let Some(node) = link {
            if dom.tag_name(node) == "a" && !dom.attribute(node, "href").is_empty() {
                break;
            }
            next = next.or_else(|| dom.next_sibling(node));
            link = dom.parent(node);
        }
        if link.is_none() && !self.delimiters.contains(']') {
            return markdown;
        }
        // What comes next could start with a `(`, unless that is the end of
        // the link or other text
        let might_end_before_url = link.is_none()
            || next.is_some_and(|next| !(dom.is_text(next) && starts_with_text(&dom.value(next))));
        let might_be_link = markdown.contains("\\](")
            || markdown.contains("!\\[")
            || (markdown.ends_with("\\]") && might_end_before_url)
            || (markdown.starts_with("\\[")
                && preceding_markdown::end_of_inline_content(dom, id).last() == Some(b'!'));
        // The same parsers find the end of the link by pairing up brackets, so
        // either all of them are encoded or none
        if !might_be_link && (link.is_none() || !link_syntax::has_unpaired_brackets(&markdown)) {
            return markdown;
        }
        markdown.replace("\\[", "&#91;").replace("\\]", "&#93;")
    }

    /// `withoutLinkDefinition()`: with the `[` of a link at the start of a
    /// line, some parsers would take that line for where links with a label
    /// go, and leave it out.
    fn without_link_definition(&self, id: NodeId, markdown: String, is_inside_a: bool) -> String {
        if !markdown.contains(':') || !(self.delimiters.contains('[') || is_inside_a) {
            return markdown;
        }
        let end = preceding_markdown::end_of_inline_content(&self.dom, id);
        let follows_bracket = end.last() == Some(b']');
        let follows_space = end.last() == Some(b' ') && end.second_last() == Some(b']');
        let mut out = String::with_capacity(markdown.len());
        for (at, c) in markdown.char_indices() {
            let before = &markdown[..at];
            let label = before.strip_suffix(' ').unwrap_or(before);
            let is_definition = c == ':'
                && (label.ends_with("\\]")
                    || (follows_bracket && label.is_empty())
                    || (follows_space && before.is_empty()));
            if is_definition {
                out.push_str("&#58;");
            } else {
                out.push(c);
            }
        }
        out
    }

    /// Where a `#` which would make a heading is, if there is one.
    fn heading_start(&self, id: NodeId, markdown: &str) -> Option<usize> {
        if markdown.starts_with('#') {
            return Some(0);
        }
        // After spaces, it would only make one at the start of a line
        let hashes = markdown.strip_prefix(' ')?;
        let rest = hashes.trim_start_matches('#');
        let is_heading = (1..=6).contains(&(hashes.len() - rest.len()))
            && (rest.is_empty() || rest.starts_with(' '));
        (is_heading && self.might_start_heading(id)).then_some(1)
    }

    /// Whether the text could be the first on its line, somewhere that a
    /// backslash would not show.
    fn might_start_heading(&self, id: NodeId) -> bool {
        let is_shown = !self.config.truthy("strip_tags")
            && self.parent_block(id).is_some_and(|block| {
                !matches!(
                    block,
                    "blockquote" | "body" | "h1" | "h2" | "html" | "li" | "p"
                )
            });
        !is_shown && preceding_markdown::end_of_siblings(&self.dom, id, &mut 0).starts_line()
    }

    /// The nearest block which the node is in.
    fn parent_block(&self, id: NodeId) -> Option<&str> {
        self.dom
            .ancestors(id)
            .map(|ancestor| self.dom.tag_name(ancestor))
            .find(|tag| raw_html::is_block_tag(tag))
    }

    /// Whether the text could end up at the start of a line, after another
    /// line of the same paragraph.
    fn text_might_start_line(&self, id: NodeId) -> bool {
        // Paragraphs escape each of their lines
        if self.dom.is_descendant_of(id, &["p"]) {
            return false;
        }
        // These put a marker before their contents. So does a blockquote, but
        // it could carry on another one before it. Cells are put on one line,
        // and the others are not output where they are.
        let boundaries: &[&str] = if self.flattens_table_cells {
            &[
                "h3", "h4", "h5", "h6", "li", "caption", "col", "colgroup", "td", "th",
            ]
        } else {
            &["h3", "h4", "h5", "h6", "li"]
        };
        preceding_markdown::ends_in_newline(&self.dom, id, boundaries)
    }

    /// Whether the text starts a line of the body, or one of a list item or
    /// blockquote other than its first, with no other block in between.
    fn starts_line_outside_of_paragraph(&self, id: NodeId, markdown: &str) -> bool {
        let dom = &self.dom;
        let mut is_in_link = false;
        let mut around = Vec::new();
        for ancestor in dom.ancestors(id) {
            let tag = dom.tag_name(ancestor);
            if !raw_html::is_block_tag(tag) {
                is_in_link |= tag == "a" && !dom.attribute(ancestor, "href").is_empty();
                if !self.is_stripped_inline_tag(tag) {
                    around.push(tag);
                }
                continue;
            }
            return match tag {
                // Links take care of their own lines. With another tag or
                // delimiter before the text, it is not what starts the line.
                // Four spaces could make a code block out of it, where a
                // backslash would show.
                "body" => {
                    let spaces = if markdown.starts_with(' ') { 3 } else { 4 };
                    !is_in_link
                        && (preceding_markdown::ends_in_newline(dom, id, &around)
                            || self.starts_document(id, &around))
                        && !preceding_markdown::ends_in_spaces(dom, id, spaces, &around)
                }
                "blockquote" | "li" => preceding_markdown::ends_in_newline(dom, id, &[tag]),
                _ => false,
            };
        }
        false
    }

    /// Whether nothing but whitespace has been output before the text. libxml
    /// mostly puts it in a <p> there. Something is output for the tags
    /// `around` it before their contents.
    fn starts_document(&self, id: NodeId, around: &[&str]) -> bool {
        let mut siblings = 0;
        iter::once(id).chain(self.dom.ancestors(id)).all(|node| {
            !around.contains(&self.dom.tag_name(node))
                && !preceding_markdown::has_content(&self.dom, node, &mut siblings)
        })
    }

    /// Whether nothing is output for an inline tag itself, only for what is in
    /// it.
    fn is_stripped_inline_tag(&self, tag: &str) -> bool {
        if tag == "a" {
            return self.config.truthy("strip_placeholder_links");
        }
        self.config.truthy("strip_tags") && !self.emphasis_tags().contains(&tag)
    }

    fn starts_item_or_quote(&self, id: NodeId) -> bool {
        matches!(self.dom.parent_tag(id), Some("blockquote" | "li"))
            && !preceding_markdown::has_content(&self.dom, id, &mut 0)
    }

    /// Whether whitespace is at the start of a line directly inside of a
    /// list, where it would indent the next list item.
    fn is_indentation_in_list(&self, id: NodeId) -> bool {
        if !matches!(self.dom.parent_tag(id), Some("ol" | "ul"))
            || !raw_html::starts_line(&self.dom, id)
        {
            return false;
        }
        // At the start of the list, it could still separate words unless an
        // item comes next
        !preceding_markdown::end_of_siblings(&self.dom, id, &mut 0).is_empty()
            || self
                .dom
                .following_siblings(id)
                .take(MAX_SIBLINGS)
                .find(|&next| {
                    self.dom.tag_name(next) != "#comment" && !self.dom.is_whitespace(next)
                })
                .is_some_and(|next| self.dom.tag_name(next) == "li")
    }

    fn is_own_line_after_break(&self, element: ElementRef) -> bool {
        // Only whitespace might be between the two where emphasis was merged or
        // unwrapped
        element.previous.is_some_and(|previous| {
            self.dom.tag_name(previous) == "br"
                || (self.dom.is_text(previous)
                    && preceding_markdown::end_of_siblings(&self.dom, element.id, &mut 0)
                        .is_after_line_break())
        })
        // The rest of the line can be in other text where emphasis was merged
        // or unwrapped
            && self.dom.next_sibling(element.id).is_none_or(|next| {
                self.dom.is_block(next)
                    || matches!(self.dom.tag_name(next), "#text" | "br" | "pre" | "table")
            })
    }
}

/// `isInsideRawHtmlBlock()`: whether the text is directly inside of a block
/// which is not converted to Markdown, where a backslash would show.
fn is_raw_html_block(parent: Option<&str>) -> bool {
    parent.is_some_and(|tag| {
        raw_html::is_block_tag(tag)
            && !matches!(
                tag,
                "blockquote"
                    | "body"
                    | "h1"
                    | "h2"
                    | "h3"
                    | "h4"
                    | "h5"
                    | "h6"
                    | "html"
                    | "li"
                    | "p"
            )
    })
}

/// `~^\s*+[^\s\p{C}\p{Z}(]~u`.
static STARTS_WITH_TEXT: LazyLock<Result<Pcre, PcreError>> =
    LazyLock::new(|| Pcre::new(br"~^\s*+[^\s\p{C}\p{Z}(]~u"));

fn starts_with_text(value: &str) -> bool {
    STARTS_WITH_TEXT
        .as_ref()
        .ok()
        .and_then(|text| text.is_match(value.as_bytes()).ok())
        .unwrap_or_default()
}

/// A word which a parser might make a link of: a URL or an email address.
static LINK: LazyLock<Result<Pcre, PcreError>> = LazyLock::new(|| {
    Pcre::new(br"~(?:https?|ftp)://|www\.|[\p{L}\p{N}.+_-]@[\p{L}\p{N}_-]++\.~iu")
});

/// `escapeCharacters()` outside of a link. A backslash would break up a URL or
/// email address where the parser makes a link of it. An underscore between
/// letters is not emphasis in CommonMark, but it is still escaped in other
/// words for parsers where it can be.
fn escape_words(text: &str) -> Result<String, Thrown> {
    if !text.contains('_') {
        return Ok(escape_with_backslashes(text));
    }
    let mut out = String::with_capacity(text.len());
    for word in text.split_inclusive(is_space) {
        let is_link = word.contains('_')
            && pattern(&LINK)?
                .is_match(word.trim_end_matches(is_space).as_bytes())
                .map_err(|e| Thrown::new("LogicException", e.0, 0))?;
        if !is_link {
            out.push_str(&escape_with_backslashes(word));
            continue;
        }
        let mut rest = word;
        let mut previous = None;
        while let Some(c) = rest.chars().next() {
            if c == '_' {
                let after = rest.trim_start_matches('_');
                let run = &rest[..rest.len() - after.len()];
                let is_inside_word = is_word(previous)? && is_word(after.chars().next())?;
                out.push_str(&if is_inside_word {
                    run.to_owned()
                } else {
                    "\\_".repeat(run.len())
                });
                rest = after;
            } else {
                if matches!(c, '*' | '[' | ']' | '|' | '\\') {
                    out.push('\\');
                }
                out.push(c);
                rest = &rest[c.len_utf8()..];
            }
            previous = Some(c);
        }
    }
    Ok(out)
}

fn escape_with_backslashes(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if matches!(c, '*' | '_' | '[' | ']' | '|' | '\\') {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// Right after the `[` of a link, or before one, a `^` would make a footnote
/// out of it with parsers which support them. Some of those would end it at a
/// `]` in code, taking in the backtick before that.
fn escape_carets(markdown: &mut String, is_inside_link: bool) {
    const ENTITY: &str = "&#94;";
    if !is_inside_link {
        if markdown.ends_with('^') {
            markdown.truncate(markdown.len() - 1);
            markdown.push_str(ENTITY);
        }
        return;
    }
    let content = markdown.trim_end_matches(is_space);
    if content.ends_with('^') {
        let last = content.len() - 1;
        markdown.replace_range(last..=last, ENTITY);
    }
    let first = markdown.len() - markdown.trim_start_matches(is_space).len();
    if markdown[first..].starts_with('^') {
        markdown.replace_range(first..=first, ENTITY);
    }
}

/// `~^\s*+\K(?!-\s)[:-](?=[:-]*+\s*+\z)~u`.
fn delimiter_row_start(markdown: &str) -> Option<usize> {
    let row = markdown.trim_start_matches(is_space);
    let start = markdown.len() - row.len();
    let content = row.trim_end_matches(is_space);
    let is_row = !content.is_empty() && content.bytes().all(|b| matches!(b, b':' | b'-'));
    let is_marker = content == "-" && row.len() > 1;
    (is_row && !is_marker).then_some(start)
}

/// Whether the text is nothing but a run of `=` or `-`, and whitespace after
/// it.
fn is_underline(text: &str) -> bool {
    let run = text.trim_end_matches(is_space);
    !run.is_empty() && ['=', '-'].iter().any(|&c| run.chars().all(|r| r == c))
}

/// A tilde, or a URL with any like in `/~user`, which escaping would break up.
static TILDE_OR_URL: LazyLock<Result<Pcre, PcreError>> = LazyLock::new(|| {
    Pcre::new(
        br"~(?<![^\s(])(?:https?://|www\.)[a-z0-9-][^\s\~]*+(?:(?<=/)\~(?=[\p{L}\p{N}])[^\s\~]*+)*+|\~~iu",
    )
});

/// Escapes every tilde which could start a deletion, which is any in a link,
/// or outside of a URL.
fn escape_deletions(markdown: &str, is_inside_a: bool, escape: &[u8]) -> Result<String, Thrown> {
    if !markdown.contains('~') {
        return Ok(markdown.to_owned());
    }
    let escaped = (!is_inside_a)
        .then(|| {
            pattern(&TILDE_OR_URL).map(|tilde| {
                tilde.replace_callback(markdown.as_bytes(), |groups| match groups[0] {
                    Some(b"~") => escape.to_vec(),
                    url => url.unwrap_or_default().to_vec(),
                })
            })
        })
        .transpose()?
        .and_then(Result::ok)
        .and_then(|escaped| String::from_utf8(escaped).ok());
    // A very long URL can run out of the limit for matching it
    Ok(escaped.unwrap_or_else(|| markdown.replace('~', &String::from_utf8_lossy(escape))))
}

/// Replaces the tildes which could start a code block, which any `~~~` inside
/// of a `<pre>` would then end. Text split across nodes could still add up to
/// a fence, which has to begin with one having nothing after its tildes:
/// `/~{3,}+|^[^\p{L}~]*+\K~{1,2}+\z/u`.
fn escape_tildes(markdown: &str) -> Result<String, Thrown> {
    let Some(first) = markdown.find('~') else {
        return Ok(markdown.to_owned());
    };
    let (before, tildes) = markdown.split_at(first);
    if matches!(tildes, "~" | "~~") {
        let has_letter = pattern(&LETTER)?
            .is_match(before.as_bytes())
            .map_err(|e| Thrown::new("LogicException", e.0, 0))?;
        return Ok(if has_letter {
            markdown.to_owned()
        } else {
            before.to_owned() + &"&#126;".repeat(tildes.len())
        });
    }
    let mut out = String::with_capacity(markdown.len());
    let mut rest = markdown;
    while let Some(start) = rest.find('~') {
        let (before, tildes) = rest.split_at(start);
        out.push_str(before);
        rest = tildes.trim_start_matches('~');
        let run = &tildes[..tildes.len() - rest.len()];
        if run.len() >= 3 {
            out.push_str(&"&#126;".repeat(run.len()));
        } else {
            out.push_str(run);
        }
    }
    out.push_str(rest);
    Ok(out)
}
