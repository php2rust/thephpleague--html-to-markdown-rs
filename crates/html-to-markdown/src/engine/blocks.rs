//! Where blocks start and end: what is put before an element for it to be
//! recognized, and what ends the blocks around it.
//!
//! Upstream: league/html-to-markdown src/HtmlConverter.php

use std::iter;

use super::Engine;
use crate::converter::{BuiltInConverter, Converter, is_heading};
use crate::dom::NodeId;
use crate::preceding_markdown::{self, MAX_SIBLINGS};
use crate::raw_html;
use crate::text::{is_ascii_space, trim};

impl Engine<'_> {
    /// Whether the element's Markdown is certain to start on a line of its own
    /// where Markdown is parsed.
    pub(super) fn starts_on_own_line(&self, id: NodeId, converter: Converter<'_>) -> bool {
        if converter.is_default() || self.is_inside_inline_markdown {
            return false;
        }
        match self.dom.tag_name(id) {
            // These get a blank line put before them
            "blockquote" | "ol" | "pre" | "table" | "ul" => true,
            "li" => {
                raw_html::is_in_list(&self.dom, id)
                    && (self.follows_other_list_content || raw_html::starts_line(&self.dom, id))
            }
            // Which only matters when there is something to reset
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "p" => {
                self.is_after_raw_html && self.follows_blank_line(id)
            }
            _ => false,
        }
    }

    /// What some elements need before them, which are not recognized unless
    /// they start on their own line, outside of any HTML block.
    pub(super) fn leading_blank_line(&self, id: NodeId, converter: Converter<'_>) -> &'static str {
        let tag = self.dom.tag_name(id);
        let can_need_one = match tag {
            // These would otherwise be run into the inline Markdown before
            // them, such as an image. On the same line as raw HTML, they
            // cannot be parsed as Markdown either way.
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "hr" | "p" => !self.is_after_raw_html,
            "blockquote" | "ol" | "pre" | "table" | "ul" => true,
            "li" if self.follows_other_list_content => true,
            _ => self.is_outside_of_its_container(id, converter),
        };
        if !can_need_one
            || converter.is_default()
            || self.cannot_start_line(id)
            || self.follows_blank_line(id)
        {
            return "";
        }
        // A list inside of another is already put on a line of its own, which
        // is enough to continue the outer one
        if !self.is_after_raw_html && matches!(tag, "ol" | "ul" | "li" | "tr") {
            let is_nested = match self.dom.parent_tag(id) {
                Some("li") => true,
                Some("ol" | "ul") => {
                    !self.follows_other_list_content && raw_html::starts_line(&self.dom, id)
                }
                _ => false,
            };
            if is_nested {
                return "";
            }
        }
        self.missing_blank_line(id)
    }

    pub(super) fn missing_blank_line(&self, id: NodeId) -> &'static str {
        if self.follows_blank_line(id) {
            ""
        } else if self.end_of_siblings(id).last() == Some(b'\n') {
            "\n"
        } else {
            "\n\n"
        }
    }

    /// Whether it is a table row or list item with no table or list around it
    /// to keep it apart from what is next to it.
    pub(super) fn is_outside_of_its_container(&self, id: NodeId, converter: Converter<'_>) -> bool {
        !converter.is_default()
            && match self.dom.tag_name(id) {
                "tr" => !self.dom.is_descendant_of(id, &["table"]),
                "li" => !raw_html::is_in_list(&self.dom, id),
                _ => false,
            }
    }

    pub(super) fn is_table_rows(&self, id: NodeId, converter: Converter<'_>) -> bool {
        !converter.is_default()
            && (self.dom.tag_name(id) == "table" || self.is_outside_of_its_container(id, converter))
    }

    /// Code could gain spaces in a fence in a list which comes first in an
    /// item, and anything after raw HTML decides how the code after it is
    /// output, so only other blocks can start a line there.
    pub(super) fn cannot_start_line(&self, id: NodeId) -> bool {
        self.is_inside_inline_markdown
            && (self.dom.tag_name(id) == "pre"
                || self.is_after_raw_html
                || self.is_after_unknown_tag
                || self.is_inside_delimiters(id)
                || raw_html::is_inside_inline_markdown(&self.dom, id, self.flattens_table_cells))
    }

    /// Whether whatever the element is in could trim a blank line put before
    /// it, as nothing else has been output in there.
    pub(super) fn might_be_trimmed(&self, id: NodeId) -> bool {
        if self.follows_other_list_content {
            return false;
        }
        for node in iter::once(id).chain(self.dom.ancestors(id)) {
            if node != id {
                let converter = self.converter_of(node);
                if self.is_kept_as_html(node, converter) {
                    return false;
                }
                if !(converter.is_default() || converter.is(BuiltInConverter::Div)) {
                    return true;
                }
            }
            if preceding_markdown::has_content(&self.dom, node, &mut 0) {
                return false;
            }
        }
        false
    }

    /// Whether only the contents of a block are output.
    pub(super) fn is_stripped_block(&self, id: NodeId, converter: Converter<'_>) -> bool {
        let tag = self.dom.tag_name(id);
        raw_html::is_block_tag(tag)
            && !matches!(tag, "pre" | "script" | "style")
            // Any other could output something inline for it, such as a cell of
            // a table
            && matches!(
                converter,
                Converter::BuiltIn(BuiltInConverter::Default | BuiltInConverter::Div)
            )
            && self.dom.first_child(id).is_some()
            && !self.is_removed(tag)
            && self.config.truthy("strip_tags")
    }

    /// The text of a stripped block would otherwise run into what is before
    /// it. Returns what was put before the block, if anything.
    pub(super) fn separate_from_inline_content(&mut self, id: NodeId) -> Option<NodeId> {
        let separator = if self.is_inside_inline_markdown {
            " "
        } else {
            "\n\n"
        };
        let dom = &self.dom;
        let mut siblings = 0;
        let mut node = id;
        loop {
            let end = preceding_markdown::end_of_siblings(dom, node, &mut siblings);
            if siblings > MAX_SIBLINGS
                || end.last() == Some(b'\n')
                || (end.last() == Some(b' ') && separator == " ")
            {
                return None;
            }
            if !end.is_empty() && preceding_markdown::has_content(dom, node, &mut 0) {
                if preceding_markdown::ends_in_newline(dom, node, &[]) {
                    return None;
                }
                return Some(self.dom.insert_text_before(id, separator));
            }
            node = dom.parent(node)?;
            // Another stripped block around it has already been kept apart,
            // with nothing but whitespace output since then
            let converter = self.converter_of(node);
            if !matches!(converter, Converter::BuiltIn(BuiltInConverter::Default))
                || self.is_stripped_block(node, converter)
            {
                return None;
            }
        }
    }

    /// After a paragraph, only a bullet or a number of 1 with something after
    /// it can start a list. On its own, a `-` would make a heading out of the
    /// paragraph instead.
    ///
    /// See <https://spec.commonmark.org/0.31.2/#example-285>.
    pub(super) fn needs_blank_line_to_start_list(&self, id: NodeId, markdown: &str) -> bool {
        match self.dom.tag_name(id) {
            "ol" => !can_interrupt_paragraph(markdown),
            // Directly inside of another list, it either comes after an item,
            // which cannot be continued by a marker, or is at the start of
            // that list, which gets the blank line itself
            "ul" => is_empty_bullet(markdown) && !raw_html::is_in_list(&self.dom, id),
            _ => false,
        }
    }

    /// Whether what comes after the element in its parent follows something
    /// other than list items without a blank line.
    pub(super) fn is_followed_as_other_list_content(
        &self,
        id: NodeId,
        converter: Converter<'_>,
        markdown: &str,
    ) -> bool {
        let tag = self.dom.tag_name(id);
        // A comment ends its own HTML block, so it only matters to what is on
        // the same line
        if trim(markdown).is_empty() || tag == "#comment" {
            return self.follows_other_list_content;
        }
        (tag != "li" || converter.is_default()) && !self.ends_on_blank_line(id, converter, markdown)
    }

    /// Whether nothing output before the element could be part of the same
    /// paragraph as its contents.
    pub(super) fn starts_inline_content(&self, id: NodeId) -> bool {
        let tag = self.dom.tag_name(id);
        if self.is_inside_inline_markdown
            || !(is_heading(tag) || matches!(tag, "li" | "p"))
            || self.converter(tag).is_default()
            // Some parsers take in every line before the underline of a
            // heading inside of an item, even those of nested items
            || self.dom.is_descendant_of(id, &["li"])
        {
            return false;
        }
        if tag == "li" {
            !self.follows_empty_list_item && raw_html::is_in_list(&self.dom, id)
        } else {
            self.follows_blank_line(id)
        }
    }

    /// Whether the closest table around the element has it somewhere other
    /// than in a cell or caption.
    pub(super) fn is_directly_inside_table(&self, id: NodeId) -> bool {
        self.dom
            .ancestors(id)
            .map(|parent| self.dom.tag_name(parent))
            .find(|tag| matches!(*tag, "table" | "td" | "th" | "caption"))
            == Some("table")
    }

    /// Whether the element is in a cell which puts everything on one line, so
    /// a table in it cannot have a delimiter row.
    pub(super) fn is_inside_flat_cell(&self, id: NodeId) -> bool {
        let mut is_in_caption = false;
        for parent in self.dom.ancestors(id) {
            match self.dom.tag_name(parent) {
                // A caption is output with its table, even when it is
                // misplaced in one of the cells
                "caption" => is_in_caption = true,
                "table" => is_in_caption = false,
                tag @ ("td" | "th")
                    if !is_in_caption
                        && matches!(
                            self.converter(tag),
                            Converter::BuiltIn(BuiltInConverter::Table)
                        ) =>
                {
                    return true;
                }
                _ => {}
            }
        }
        false
    }

    /// `startsLine()`: whether nothing but whitespace is output before the
    /// element on its line.
    pub(super) fn starts_line(&self, id: NodeId) -> bool {
        let dom = &self.dom;
        match preceding_markdown::end_of_inline_content(dom, id).last() {
            None | Some(b'\n') => true,
            Some(b' ') => {
                !preceding_markdown::has_content(dom, id, &mut 0)
                    || preceding_markdown::ends_in_newline(dom, id, &[])
            }
            Some(_) => false,
        }
    }

    pub(super) fn follows_blank_line(&self, id: NodeId) -> bool {
        let mut siblings = 0;
        for node in iter::once(id).chain(self.dom.ancestors(id)) {
            if node != id && !self.outputs_only_contents(node) {
                return false;
            }
            let end = preceding_markdown::end_of_siblings(&self.dom, node, &mut siblings);
            if !end.is_empty() {
                return end.is_blank_line();
            }
        }
        true
    }

    /// The same where there can be spaces or line breaks after the blank line,
    /// such as from a `<br>`.
    pub(super) fn follows_blank_line_and_spaces(&self, id: NodeId) -> bool {
        let dom = &self.dom;
        let mut siblings = 0;
        for node in iter::once(id).chain(dom.ancestors(id)) {
            if node != id && !self.outputs_only_contents(node) {
                return false;
            }
            let end = preceding_markdown::end_of_siblings(dom, node, &mut siblings);
            if end.is_blank_line() {
                return true;
            }
            // The blank line can also be before whitespace at the start of an
            // element around it
            if !end.is_empty()
                && (preceding_markdown::has_content(dom, node, &mut siblings)
                    || siblings > MAX_SIBLINGS)
            {
                return preceding_markdown::ends_in_blank_line(dom, node);
            }
        }
        true
    }

    /// Whether nothing is output for an element before its contents, so it can
    /// be looked past.
    fn outputs_only_contents(&self, id: NodeId) -> bool {
        let converter = self.converter_of(id);
        (converter.is_default() || converter.is(BuiltInConverter::Div))
            && !self.is_kept_as_html(id, converter)
    }

    pub(super) fn ends_on_blank_line(
        &self,
        id: NodeId,
        converter: Converter<'_>,
        markdown: &str,
    ) -> bool {
        let tag = self.dom.tag_name(id);
        (is_heading(tag)
            || matches!(
                tag,
                "blockquote" | "hr" | "ol" | "p" | "pre" | "table" | "ul"
            ))
            && !converter.is_default()
            && !self.is_inside_inline_markdown
            && markdown.ends_with("\n\n")
    }
}

/// `~^\s*+1\. {1,2}\S~`.
fn can_interrupt_paragraph(markdown: &str) -> bool {
    markdown
        .trim_start_matches(|c| u8::try_from(c).is_ok_and(is_ascii_space))
        .strip_prefix("1. ")
        .map(|item| item.strip_prefix(' ').unwrap_or(item))
        .and_then(|item| item.bytes().next())
        .is_some_and(|b| !is_ascii_space(b))
}

/// `~^\s*+[-*+][ \t]*+(?:\n|\z)~`.
fn is_empty_bullet(markdown: &str) -> bool {
    markdown
        .trim_start_matches(|c| u8::try_from(c).is_ok_and(is_ascii_space))
        .strip_prefix(['-', '*', '+'])
        .map(|item| item.trim_start_matches([' ', '\t']))
        .is_some_and(|item| item.is_empty() || item.starts_with('\n'))
}
