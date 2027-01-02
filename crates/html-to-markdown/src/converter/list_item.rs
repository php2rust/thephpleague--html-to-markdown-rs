//! Port of `ListItemConverter`.
//!
//! Upstream: league/html-to-markdown src/Converter/ListItemConverter.php

use std::sync::LazyLock;

use php2rs_compatibility_tools::regex::{Pcre, PcreError};
use php2rs_compatibility_tools::value::Thrown;
use php2rs_compatibility_tools::value::numeric::{is_numeric, string_to_int};

use crate::dom::NodeId;
use crate::engine::Engine;
use crate::text::{ltrim, trim, truthy};
use crate::{nesting_limit, no_break_spaces, pattern, preceding_markdown};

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
            let marker = pad_marker(style, &value, is_indented)?;
            return Ok(format!("{prefix}{marker}{value}\n"));
        }
        let number = format!("{}.", self.list_item_number(id));
        // The lines after the first only belong to the item when indented as
        // far as the end of its marker
        let value = if is_indented && number.len() + 1 > 4 {
            let indentation = format!("\n{}", " ".repeat(number.len() + 1));
            value.replace("\n    ", &indentation)
        } else {
            value
        };
        let marker = pad_marker(&number, &value, is_indented)?;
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
        if let Some(number) = self.dom.list_number(id) {
            return number;
        }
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

/// The item starts with the markers of two lists, and has another line.
static NESTED_MARKERS: LazyLock<Result<Pcre, PcreError>> =
    LazyLock::new(|| Pcre::new(br"/^(?:(?:[-*+]|\d+\.) +){2}[^\n]*\n/"));

/// A line after a blank one, with one to three spaces more than it would need.
static INDENTED_LINE: LazyLock<Result<Pcre, PcreError>> =
    LazyLock::new(|| Pcre::new(br"/\n *\n(?: {4})*+ {1,3}[^ \n]/"));

fn is_match(regex: &LazyLock<Result<Pcre, PcreError>>, value: &str) -> Result<bool, Thrown> {
    pattern(regex)?
        .is_match(value.as_bytes())
        .map_err(|e| Thrown::new("LogicException", e.0, 0))
}

/// What follows the marker of a list which the text starts with.
fn after_marker(text: &str) -> Option<&str> {
    let after_number = text.trim_start_matches(|c: char| c.is_ascii_digit());
    if after_number.len() < text.len() {
        after_number.strip_prefix('.')
    } else {
        text.strip_prefix(['-', '*', '+'])
    }
}

/// `getMarker()`: an item's contents start right after its marker. When that
/// is a code block, any further indentation of the lines after it would become
/// part of the code, so the block has to start just as far in as they do. The
/// same goes for a bullet list, as its other items would otherwise be nested
/// inside of the first one. For any other list, the few spaces which its marker
/// falls short of only matter along with those of another, or with more after a
/// blank line.
fn pad_marker(marker: &str, value: &str, is_indented: bool) -> Result<String, Thrown> {
    let is_bullet = matches!(marker, "-" | "*" | "+");
    let starts_with_list = after_marker(value).is_some_and(|rest| rest.starts_with(' '));
    let is_padded = is_indented
        && after_marker(marker) == Some("")
        && (starts_with_code_block(value)
            || (starts_with_list
                && ((is_bullet && value.starts_with(['-', '*', '+']) && value.contains('\n'))
                    || is_match(&NESTED_MARKERS, value)?
                    || is_match(&INDENTED_LINE, value)?)));
    Ok(if is_padded {
        format!("{:<4}", format!("{marker} "))
    } else {
        format!("{marker} ")
    })
}

/// ``/^`{3,}[^`\n]*\n/``.
fn starts_with_code_block(value: &str) -> bool {
    let info = value.trim_start_matches('`');
    value.len() - info.len() >= 3
        && info
            .find(['`', '\n'])
            .is_some_and(|end| info[end..].starts_with('\n'))
}
