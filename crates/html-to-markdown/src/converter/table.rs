//! Port of `TableConverter`.
//!
//! Upstream: league/html-to-markdown src/Converter/TableConverter.php

use std::mem;

use php2rs_compatibility_tools::value::Thrown;

use crate::dom::NodeId;
use crate::element::ElementRef;
use crate::engine::Engine;
use crate::no_break_spaces;
use crate::text::ltrim;

pub const TAGS: &[&str] = &[
    "table", "tr", "th", "td", "thead", "tbody", "tfoot", "colgroup", "col", "caption",
];

impl Engine<'_> {
    /// `preConvert($element)`: only table cells and caption are allowed to
    /// contain content, so the text between other table elements goes.
    pub(super) fn table_pre_convert(&mut self, element: ElementRef) {
        if matches!(self.dom.tag_name(element.id), "th" | "td" | "caption") {
            return;
        }
        for child in self.dom.child_elements(element.id) {
            if self.dom.is_text(child.id) {
                self.dom.set_final_markdown(child.id, String::new());
            }
        }
    }

    pub(super) fn table(&mut self, id: NodeId) -> Result<String, Thrown> {
        let value = self.dom.value(id);
        Ok(match self.dom.tag_name(id) {
            "table" => {
                self.state.column_alignments = Some(Vec::new());
                let caption = self
                    .state
                    .caption
                    .take_if(|caption| !caption.is_empty())
                    .unwrap_or_default();
                // Kept apart from the rows, since it can contain a block of
                // HTML which would take them in
                if caption.is_empty() {
                    format!("{value}\n")
                } else if self.config.is("table_caption_side", "", "top") {
                    format!("{caption}\n\n{value}\n")
                } else if self.config.is("table_caption_side", "", "bottom") {
                    format!("{value}\n{caption}\n\n")
                } else {
                    format!("{value}\n")
                }
            }
            "caption" => {
                // A leading no-break space is kept, as whatever follows it
                // was not escaped as being at the start of the line
                self.state.caption = Some(ltrim(no_break_spaces::rtrim(&value)).to_owned());
                String::new()
            }
            "tr" => {
                let mut row = format!("{value}|\n");
                if let Some(alignments) = self.state.column_alignments.take() {
                    row.push('|');
                    row.push_str(&alignments.join("|"));
                    row.push_str("|\n");
                }
                row
            }
            "th" | "td" => {
                if let Some(alignments) = &mut self.state.column_alignments {
                    alignments.push(match self.dom.attribute(id, "align") {
                        "left" => ":--",
                        "right" => "--:",
                        "center" => ":-:",
                        _ => "---",
                    });
                }
                let mut escape = self.config.string("table_pipe_escape", "\\|")?;
                // Without anything in its place, what is around the pipe
                // would be joined, such as two backticks into a longer run
                if escape.is_empty() {
                    escape.push(' ');
                }
                let cell = escape_pipes(&value.replace('\n', " "), &escape);
                format!("| {} ", no_break_spaces::trim(&cell))
            }
            "thead" | "tbody" | "tfoot" | "colgroup" | "col" => value.into_owned(),
            _ => String::new(),
        })
    }
}

/// Each pipe replaced by its escape. Those in regular text have already been
/// escaped with a backslash.
fn escape_pipes(cell: &str, escape: &str) -> String {
    let mut out = String::with_capacity(cell.len());
    let mut backslashes = 0;
    for c in cell.chars() {
        if c == '|' {
            if mem::take(&mut backslashes) % 2 == 1 {
                out.pop();
            }
            out.push_str(escape);
        } else {
            backslashes = if c == '\\' { backslashes + 1 } else { 0 };
            out.push(c);
        }
    }
    out
}
