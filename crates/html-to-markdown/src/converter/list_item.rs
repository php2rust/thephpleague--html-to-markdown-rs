//! Port of `ListItemConverter`.
//!
//! Upstream: league/html-to-markdown src/Converter/ListItemConverter.php

use php2rs_compatibility_tools::value::Thrown;
use php2rs_compatibility_tools::value::numeric::{is_numeric, string_to_int};

use crate::dom::NodeId;
use crate::engine::Engine;
use crate::text::{ltrim, trim, truthy};
use crate::{nesting_limit, no_break_spaces, preceding_markdown};

impl Engine<'_> {
    pub(super) fn list_item(&mut self, id: NodeId) -> Result<String, Thrown> {
        let level = self.dom.list_item_level(id);
        let is_indented = !nesting_limit::is_exceeded(&self.dom, id);
        let value = self.dom.value(id);
        // A leading no-break space is kept, as whatever follows it was not
        // escaped as being at the start of the line
        let value = ltrim(no_break_spaces::rtrim(&value));
        if !is_indented && !nesting_limit::needs_marker(&self.dom, id) {
            return Ok(nesting_limit::unwrap(&self.dom, id, value));
        }
        let value = if is_indented {
            let value = value.replace("\r\n", "\n").replace('\r', "\n");
            trim(&value.replace('\n', "\n    ")).to_owned()
        } else {
            trim(value).to_owned()
        };

        // If list item is the first in a nested list, add a newline before
        // it, unless what comes before the list (such as a paragraph) already
        // ends in a blank line
        let is_first = self.dom.sibling_position(id) == 1;
        let prefix = if level > 0
            && is_first
            && !self
                .dom
                .parent(id)
                .is_some_and(|list| self.starts_after_blank_line(list))
        {
            "\n"
        } else {
            ""
        };

        // If parent is an ol, use numbers, otherwise, use dashes
        if self.dom.parent_tag(id).unwrap_or("ul") == "ul" {
            let style = self.list_item_style(level == 0 && is_first)?;
            let marker = pad_marker(style, &value, is_indented);
            return Ok(format!("{prefix}{marker}{value}\n"));
        }
        let number = format!("{}.", self.list_item_number(id));
        let marker = pad_marker(&number, &value, is_indented);
        // The lines after the first only belong to the item when indented as
        // far as the end of its marker
        if is_indented && number.len() + 1 > 4 {
            let indentation = format!("\n{}", " ".repeat(number.len() + 1));
            let value = value.replace("\n    ", &indentation);
            return Ok(format!("{prefix}{marker}{value}\n"));
        }
        Ok(format!("{prefix}{marker}{value}\n"))
    }

    /// Whitespace after a blank line would indent the marker, but not the
    /// lines after it.
    fn starts_after_blank_line(&self, list: NodeId) -> bool {
        preceding_markdown::ends_in_blank_line(&self.dom, list)
            && preceding_markdown::end_of_siblings(&self.dom, list, &mut 0).last() == Some(b'\n')
    }

    fn list_item_style(&mut self, starts_list: bool) -> Result<&str, Thrown> {
        let style = self.config.string("list_item_style", "-")?;
        let alternate = self.config.string("list_item_style_alternate", "")?;
        let has_alternate = truthy(&alternate);
        let current = self.state.list_item_style.get_or_insert_with(|| {
            if has_alternate {
                alternate.clone()
            } else {
                style.clone()
            }
        });
        if has_alternate && starts_list {
            *current = if *current == style { alternate } else { style };
        }
        Ok(current)
    }

    fn list_item_number(&self, id: NodeId) -> i64 {
        let position = self.dom.sibling_position(id);
        let start = self
            .dom
            .parent(id)
            .filter(|&parent| self.dom.tag_name(parent) == "ol")
            .map(|parent| self.dom.attribute(parent, "start").as_bytes())
            .filter(|start| is_numeric(start));
        // Anything else is not a list marker, which would leave the item's
        // contents as part of a paragraph
        start
            .map(|start| string_to_int(start).saturating_add(position - 1))
            .filter(|number| (0..=999_999_999).contains(number))
            .unwrap_or(position)
    }
}

/// `getMarker()`: an item's contents start right after its marker. When that
/// is a code block, any further indentation of the lines after it would become
/// part of the code, so the block has to start just as far in as they do.
fn pad_marker(marker: &str, value: &str, is_indented: bool) -> String {
    let is_known = matches!(marker, "-" | "*" | "+")
        || marker
            .strip_suffix('.')
            .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
    if is_indented && is_known && starts_with_code_block(value) {
        format!("{:<4}", format!("{marker} "))
    } else {
        format!("{marker} ")
    }
}

/// ``/^`{3,}[^`\n]*\n/``.
fn starts_with_code_block(value: &str) -> bool {
    let info = value.trim_start_matches('`');
    value.len() - info.len() >= 3
        && info
            .find(['`', '\n'])
            .is_some_and(|end| info[end..].starts_with('\n'))
}
