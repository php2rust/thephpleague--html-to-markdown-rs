//! Port of `TableConverter`.
//!
//! Upstream: league/html-to-markdown src/Converter/TableConverter.php

use std::collections::BTreeMap;
use std::mem;

use php2rs_compatibility_tools::value::Thrown;
use php2rs_compatibility_tools::value::numeric::string_to_int;

use crate::dom::NodeId;
use crate::element::ElementRef;
use crate::engine::Engine;
use crate::no_break_spaces;
use crate::text::{is_ascii_space, ltrim, trim};

pub const TAGS: &[&str] = &[
    "table", "tr", "th", "td", "thead", "tbody", "tfoot", "colgroup", "col", "caption",
];

const MIN_FILLERS: i64 = 100_000;
const FILLERS_PER_CELL: i64 = 10;
const FULL_WIDTH: i64 = 100;
const DEFAULT_ALIGNMENT: &str = "---";

/// What the converter keeps between the parts of a table.
#[derive(Debug, Clone)]
pub struct TableState {
    /// `$columnAlignments` (`null` is `None`).
    pub column_alignments: Option<Vec<&'static str>>,
    pub caption: Option<String>,
    /// How many more rows each column is taken up in by a cell with a rowspan,
    /// including the current one.
    row_spans: BTreeMap<i64, i64>,
    column_index: i64,
    /// The most columns in any row so far.
    column_count: i64,
    /// How many more empty cells can be added to the document for spans, which
    /// could otherwise make a small one huge. Without any left, the cells
    /// after a span move over.
    pub fillers_left: i64,
}

impl Default for TableState {
    fn default() -> Self {
        Self {
            column_alignments: Some(Vec::new()),
            caption: None,
            row_spans: BTreeMap::new(),
            column_index: 0,
            column_count: 0,
            fillers_left: MIN_FILLERS,
        }
    }
}

impl TableState {
    /// The state for another table in the same document.
    pub fn nested(&self, column_alignments: Option<Vec<&'static str>>) -> Self {
        Self {
            column_alignments,
            fillers_left: self.fillers_left,
            ..Self::default()
        }
    }

    /// `resetSpans()`.
    fn reset_spans(&mut self) {
        self.row_spans.clear();
        self.column_index = 0;
        self.column_count = 0;
    }

    /// `fillSpans()`: the empty cells to put before and after a cell, so that
    /// those after it are in the right columns.
    fn fill_spans(
        &mut self,
        alignment: &'static str,
        colspan: i64,
        rowspan: i64,
    ) -> (String, String) {
        let mut taken = 0;
        while self.row_spans.contains_key(&(self.column_index + taken)) {
            taken += 1;
        }
        let before = self.fill_columns(taken, DEFAULT_ALIGNMENT);
        let column = self.column_index;
        self.column_index += 1;
        if let Some(alignments) = &mut self.column_alignments {
            alignments.push(alignment);
        }
        self.fillers_left = self.fillers_left.saturating_add(FILLERS_PER_CELL);
        // Often larger than the table, to make a cell as wide as the rest of
        // it. How wide that is is not known in the first row.
        let colspan = if self.column_count > 0 {
            colspan.min(self.column_count - column)
        } else if colspan >= FULL_WIDTH {
            1
        } else {
            colspan
        };
        let after = self.fill_columns(colspan - 1, alignment);
        if rowspan > 1 {
            for column in column..self.column_index {
                let rows = self.row_spans.entry(column).or_default();
                *rows = rowspan.max(*rows);
            }
        }
        (before, after)
    }

    fn fill_columns(&mut self, count: i64, alignment: &'static str) -> String {
        let Some(cells) = usize::try_from(count).ok().filter(|&cells| cells > 0) else {
            return String::new();
        };
        if count > self.fillers_left {
            // Stopping for good keeps the rest of the rows consistent, and
            // leaves no spans to go through for each of them
            self.fillers_left = i64::MIN;
            self.row_spans.clear();
            return String::new();
        }
        self.fillers_left -= count;
        self.column_index += count;
        if let Some(alignments) = &mut self.column_alignments {
            alignments.resize(alignments.len() + cells, alignment);
        }
        "|  ".repeat(cells)
    }

    /// The end of a row, with the delimiter row after the first one.
    fn end_row(&mut self) -> String {
        let mut end = self
            .row_spans
            .keys()
            .next_back()
            .copied()
            .map_or_else(String::new, |last| {
                self.fill_columns(last + 1 - self.column_index, DEFAULT_ALIGNMENT)
            });
        self.row_spans.retain(|_, rows| {
            *rows -= 1;
            *rows > 0
        });
        self.column_count = self.column_count.max(self.column_index);
        self.column_index = 0;
        end.push_str("|\n");
        if let Some(alignments) = self.column_alignments.take() {
            end.push('|');
            end.push_str(&alignments.join("|"));
            end.push_str("|\n");
        }
        end
    }
}

impl Engine<'_> {
    /// `preConvert($element)`: only table cells and caption are allowed to
    /// contain content, so the text between other table elements goes.
    pub(super) fn table_pre_convert(&mut self, element: ElementRef) {
        match self.dom.tag_name(element.id) {
            "th" | "td" | "caption" => return,
            // No cell reaches into another row group
            "thead" | "tbody" | "tfoot" => self.state.table.row_spans.clear(),
            // Rows outside of a table could have left some behind. One inside
            // of another starts with its own state.
            "table" if !self.dom.is_descendant_of(element.id, &["table"]) => {
                self.state.table.reset_spans();
            }
            _ => {}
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
                let table = &mut self.state.table;
                table.column_alignments = Some(Vec::new());
                table.reset_spans();
                let caption = table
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
                self.state.table.caption = Some(ltrim(no_break_spaces::rtrim(&value)).to_owned());
                String::new()
            }
            "tr" => value.into_owned() + &self.state.table.end_row(),
            "th" | "td" => {
                let alignment = match alignment(
                    self.dom.attribute(id, "style"),
                    self.dom.attribute(id, "align"),
                )
                .as_str()
                {
                    "left" => ":--",
                    "right" => "--:",
                    "center" => ":-:",
                    _ => DEFAULT_ALIGNMENT,
                };
                // Only a rowspan can be 0, for all of the rows left in its
                // group
                let colspan = span(self.dom.attribute(id, "colspan"), 1);
                let rowspan = span(self.dom.attribute(id, "rowspan"), i64::MAX);
                let (before, after) = self.state.table.fill_spans(alignment, colspan, rowspan);
                let mut escape = self.config.string("table_pipe_escape", "\\|")?;
                // Without anything in its place, what is around the pipe
                // would be joined, such as two backticks into a longer run
                if escape.is_empty() {
                    escape.push(' ');
                }
                let cell = escape_pipes(&value.replace('\n', " "), &escape);
                format!("{before}| {} {after}", self.trim_cell(&cell))
            }
            "thead" | "tbody" | "tfoot" => {
                self.state.table.row_spans.clear();
                value.into_owned()
            }
            "colgroup" | "col" => value.into_owned(),
            _ => String::new(),
        })
    }

    /// `trimCell()`: also removes line breaks kept as HTML, which have nothing
    /// to separate there.
    fn trim_cell<'t>(&self, cell: &'t str) -> &'t str {
        let mut cell = no_break_spaces::trim(cell);
        if self.config.truthy("table_preserve_line_breaks") {
            while let Some(rest) = cell.strip_prefix("<br>") {
                cell = no_break_spaces::trim(rest);
            }
            while let Some(rest) = cell.strip_suffix("<br>") {
                cell = no_break_spaces::trim(rest);
            }
        }
        cell
    }
}

/// `getSpan()`: the number which the attribute starts with, or `zero` if that
/// is 0. Unlike a cast, this does not take `1e3` for 1000.
fn span(value: &str, zero: i64) -> i64 {
    let value = value.trim_start_matches(|c| u8::try_from(c).is_ok_and(is_ascii_space));
    let value = value.strip_prefix('+').unwrap_or(value);
    let end = value
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(value.len());
    match string_to_int(&value.as_bytes()[..end]) {
        _ if end == 0 => 1,
        0 => zero,
        span => span,
    }
}

/// `getAlignment()`: the last declaration with an alignment Markdown has wins,
/// and wins over the attribute. Others are ignored, and so is the priority of
/// `!important`.
fn alignment(style: &str, align: &str) -> String {
    let trim_space = |s: &str| -> String {
        s.trim_matches(|c| u8::try_from(c).is_ok_and(is_ascii_space))
            .to_ascii_lowercase()
    };
    style
        .rsplit(';')
        .find_map(|declaration| {
            let (property, value) = declaration.split_once(':')?;
            let value = trim_space(value);
            let value = value
                .split_once('!')
                .filter(|(_, priority)| trim_space(priority) == "important")
                .map_or_else(|| value.clone(), |(value, _)| trim_space(value));
            (trim_space(property) == "text-align"
                && matches!(value.as_str(), "left" | "right" | "center"))
            .then_some(value)
        })
        .unwrap_or_else(|| trim(align).to_ascii_lowercase())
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
