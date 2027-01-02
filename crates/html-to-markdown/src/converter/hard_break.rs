//! Port of `HardBreakConverter`.
//!
//! Upstream: league/html-to-markdown src/Converter/HardBreakConverter.php

use std::iter;

use super::{comment, emphasis};
use crate::dom::{Kind, NodeId};
use crate::engine::Engine;
use crate::raw_html;
use crate::text::is_space;

/// How what has been output before a break ends.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Before {
    LineBreak,
    KeptBreak,
    Other,
}

/// What is output next after a break.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum After {
    Break,
    Comment,
    Block,
    Other,
}

impl Engine<'_> {
    pub(super) fn hard_break(&self, id: NodeId) -> String {
        let is_preserved = self.is_preserved_in_cell(id);
        let inside_heading = self
            .break_inside_heading(id)
            .filter(|markdown| !(is_preserved && markdown.contains('\n')));
        if let Some(markdown) = inside_heading {
            return markdown;
        }
        if is_preserved {
            return "<br>".to_owned();
        }
        self.break_inside_emphasis(id)
            .unwrap_or_else(|| self.line_break().to_owned())
    }

    /// `isPreservedInCell()`: whether a break in place of the element is kept
    /// as HTML because of the option for table cells. In a list, but not in
    /// any of its items, the tag would be counted as one of them.
    pub fn is_preserved_in_cell(&self, id: NodeId) -> bool {
        if !self.flattens_table_cells || !self.config.truthy("table_preserve_line_breaks") {
            return false;
        }
        let mut is_in_item = false;
        for parent in self.dom.ancestors(id) {
            match self.dom.tag_name(parent) {
                "td" | "th" => return true,
                "menu" | "ol" | "ul" if !is_in_item => return false,
                "li" => is_in_item = true,
                _ => {}
            }
        }
        false
    }

    /// An ATX heading is a single line, so a line break would end it, and in a
    /// setext heading so would the blank line after a run of breaks, or a
    /// comment at the start of a line. Those breaks are kept as HTML instead.
    /// Any at the end have no effect, and would only put a blank line before
    /// the underline, so there the new line is left out.
    ///
    /// There is nothing to output for it if it is converted like anywhere
    /// else.
    fn break_inside_heading(&self, id: NodeId) -> Option<String> {
        let (heading, levels) = self.heading_around(id)?;
        if self.is_at_end(id, levels) {
            return Some(self.line_break().trim_end_matches('\n').to_owned());
        }
        let before = self.end_of_preceding_output(id, levels);
        let after = self.next_output(id, levels);
        if after == After::Block {
            return (before == Before::KeptBreak).then(|| self.line_break().repeat(2));
        }
        let is_kept = if self.is_setext(heading) {
            before != Before::Other || after != After::Other
        } else {
            // Only a block ends in a new line there, which has already ended
            // the heading
            before != Before::LineBreak || after != After::Other
        };
        is_kept.then(|| "<br>".to_owned())
    }

    /// Whether nothing with any output other than whitespace and breaks comes
    /// after the break, without looking far. `levels` is how many levels up to
    /// look.
    fn is_at_end(&self, id: NodeId, levels: usize) -> bool {
        let mut seen = 0;
        iter::once(id)
            .chain(self.dom.ancestors(id))
            .take(levels)
            .all(|node| {
                self.dom
                    .following_siblings(node)
                    .all(|sibling| self.is_empty(sibling, &mut seen))
            })
    }

    /// Whether nothing but whitespace and breaks is output for the element, or
    /// whatever is inside of it. `seen` is how many elements have been looked
    /// at, which is only done for so many.
    fn is_empty(&self, id: NodeId, seen: &mut usize) -> bool {
        *seen += 1;
        if *seen > 100 {
            return false;
        }
        let dom = &self.dom;
        let tag = dom.tag_name(id);
        if tag == "br" || self.is_removed(tag) {
            return true;
        }
        match tag {
            // No-break spaces are left out at the end of a block as well
            "#text" => return dom.value(id).chars().all(is_space),
            "#comment" => return !comment::is_kept(&dom.value(id), self.config),
            "code" => return dom.first_child(id).is_none(),
            _ => {}
        }
        let is_emphasis = emphasis::TAGS.contains(&tag) || self.is_converted_deletion(id);
        let is_stripped_link = tag == "a"
            && dom.attribute(id, "href").is_empty()
            && self.config.truthy("strip_placeholder_links");
        // Anything else has output of its own, such as a tag kept as HTML
        if !is_stripped_link
            && !is_emphasis
            && (!self.config.truthy("strip_tags")
                || dom.is_block(id)
                || matches!(tag, "a" | "img" | "pre" | "table"))
        {
            return false;
        }
        if !matches!(dom.kind(id), Kind::Element { .. }) {
            return dom.value(id).is_empty();
        }
        dom.children(id).all(|child| self.is_empty(child, seen))
    }

    /// Inside of emphasis, a line break after another one would make a blank
    /// line, ending the paragraph before the closing delimiter, so the break
    /// is kept as HTML instead. So is one followed by another, to keep a run
    /// of them together, or by a comment, which would start an HTML block at
    /// the start of a line. Any at the start or end of the emphasis are taken
    /// out of it again with whitespace.
    ///
    /// There is nothing to output for it if it is converted like anywhere
    /// else.
    fn break_inside_emphasis(&self, id: NodeId) -> Option<String> {
        // Inner emphasis with nothing else on the line has no delimiters of
        // its own, so the outermost one counts. Inside of a block inside of
        // emphasis, the paragraph has already been ended. Nothing inside of a
        // removed node is output, so nothing would come before any later
        // break inside of it either.
        let levels = self
            .dom
            .levels_inside(id, self.emphasis_tags(), &self.removed);
        if levels == 0 {
            return None;
        }
        let before = self.end_of_preceding_output(id, levels);
        let after = self.next_output(id, levels);
        // A block has to start on a line of its own, after the blank line
        // which a run of breaks would have made
        if after == After::Block {
            return (before == Before::KeptBreak).then(|| self.line_break().repeat(2));
        }
        (before != Before::Other || after != After::Other).then(|| "<br>".to_owned())
    }

    /// `getEndOfPrecedingOutput()`: how what has been output before the break
    /// inside of the emphasis or heading ends, ignoring whitespace on the same line.
    /// Past a long run of empty siblings, it is taken to end in a line break,
    /// as a break kept as HTML never ends the paragraph. `levels` is how many
    /// levels up the emphasis or heading is.
    fn end_of_preceding_output(&self, id: NodeId, levels: usize) -> Before {
        let strips_tags = self.config.truthy("strip_tags");
        let mut siblings = 0;
        for node in iter::once(id).chain(self.dom.ancestors(id)).take(levels) {
            // Anything else it is the first thing inside of comes before it
            // on the line, such as a tag kept as HTML
            let tag = self.dom.tag_name(node);
            let is_left_out = (strips_tags && tag != "a") || !raw_html::is_valid_tag_name(tag);
            let is_emphasis = emphasis::TAGS.contains(&tag) || self.is_converted_deletion(node);
            if node != id && !is_emphasis && !is_left_out {
                return Before::Other;
            }
            for value in self.dom.preceding_sibling_values(node) {
                let value = value.trim_end_matches([' ', '\t']);
                if value.ends_with('\n') {
                    return Before::LineBreak;
                }
                if value.ends_with("<br>") {
                    return Before::KeptBreak;
                }
                if !value.is_empty() {
                    return Before::Other;
                }
                siblings += 1;
                if siblings > 100 {
                    return Before::LineBreak;
                }
            }
        }
        Before::Other
    }

    /// `getNextOutput()`: what comes next inside of the emphasis or heading with any
    /// output. It goes on after whatever the break is the last thing inside
    /// of, but does not look far, or into what follows.
    fn next_output(&self, id: NodeId, levels: usize) -> After {
        let mut siblings = 0;
        for node in iter::once(id).chain(self.dom.ancestors(id)).take(levels) {
            for sibling in self.dom.following_siblings(node) {
                siblings += 1;
                if siblings > 100 {
                    return After::Other;
                }
                match self.dom.tag_name(sibling) {
                    "br" => return After::Break,
                    "#comment" => {
                        if comment::is_kept(&self.dom.value(sibling), self.config) {
                            return After::Comment;
                        }
                    }
                    tag if self.dom.is_whitespace(sibling) || self.is_removed(tag) => {}
                    "table" | "pre" => return After::Block,
                    _ if self.dom.is_block(sibling) => return After::Block,
                    _ => return After::Other,
                }
            }
        }
        After::Other
    }
}
