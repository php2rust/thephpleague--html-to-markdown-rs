//! Port of `TextConverter`.
//!
//! Upstream: league/html-to-markdown src/Converter/TextConverter.php

use std::sync::LazyLock;

use php2rs_compatibility_tools::regex::{Pcre, PcreError};
use php2rs_compatibility_tools::value::Thrown;

use crate::dom::NodeId;
use crate::element::ElementRef;
use crate::engine::Engine;
use crate::preceding_markdown::{self, MAX_SIBLINGS};
use crate::text::{is_php_space, is_space};
use crate::{backticks, line_start, no_break_spaces, pattern, raw_html};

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
        if is_escaped {
            markdown = escape_with_backslashes(&markdown);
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
        // Any `*` is already escaped
        if markdown.starts_with(['-', '+'])
            && markdown[1..].starts_with(' ')
            && self.is_after_break_in_list_item(id)
        {
            markdown.insert(0, '\\');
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
        if markdown.contains('^') {
            escape_carets(&mut markdown, self.dom.is_descendant_of(id, &["a"]));
        }
        markdown = escape_tildes(&backticks::escape_text(&markdown))?;

        // On a line of its own, such as `:-`, this would make a table out of
        // the line before it, and any `|` in code after it would then end the
        // code. Text split across nodes could add up to one. As `- ` cannot,
        // it is left as a list marker.
        if let Some(start) = delimiter_row_start(&markdown)
            && self.might_start_line(id)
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
        preceding_markdown::end_of_inline_content(&self.dom, id).is_some_and(|b| !is_php_space(b))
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
    fn might_start_line(&self, id: NodeId) -> bool {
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

    /// Whether the text starts a line of a list item other than its first,
    /// with no other block in between.
    fn is_after_break_in_list_item(&self, id: NodeId) -> bool {
        self.parent_block(id) == Some("li")
            && preceding_markdown::ends_in_newline(&self.dom, id, &["li"])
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
        element
            .previous
            .is_some_and(|previous| self.dom.tag_name(previous) == "br")
            && self.dom.next_sibling(element.id).is_none_or(|next| {
                self.dom.is_block(next) || matches!(self.dom.tag_name(next), "br" | "pre" | "table")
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
