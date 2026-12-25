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
                .is_some_and(|list| preceding_markdown::ends_in_blank_line(&self.dom, list))
        {
            "\n"
        } else {
            ""
        };

        // If parent is an ol, use numbers, otherwise, use dashes
        if self.dom.parent_tag(id).unwrap_or("ul") == "ul" {
            let style = self.list_item_style(level == 0 && is_first)?;
            return Ok(format!("{prefix}{style} {value}\n"));
        }
        let marker = format!("{}. ", self.list_item_number(id));
        // The lines after the first only belong to the item when indented as
        // far as the end of its marker
        if is_indented && marker.len() > 4 {
            let indentation = format!("\n{}", " ".repeat(marker.len()));
            let value = value.replace("\n    ", &indentation);
            return Ok(format!("{prefix}{marker}{value}\n"));
        }
        Ok(format!("{prefix}{marker}{value}\n"))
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
