//! Port of `HardBreakConverter`.
//!
//! Upstream: league/html-to-markdown src/Converter/HardBreakConverter.php

use std::iter;

use super::{comment, emphasis};
use crate::dom::NodeId;
use crate::engine::Engine;
use crate::raw_html;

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
        self.break_inside_emphasis(id)
            .unwrap_or_else(|| self.line_break().to_owned())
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
        let levels = self.dom.levels_inside(id, emphasis::TAGS, &self.removed);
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
    /// inside of the emphasis ends, ignoring whitespace on the same line.
    /// Past a long run of empty siblings, it is taken to end in a line break,
    /// as a break kept as HTML never ends the paragraph. `levels` is how many
    /// levels up the emphasis is.
    fn end_of_preceding_output(&self, id: NodeId, levels: usize) -> Before {
        let strips_tags = self.config.truthy("strip_tags");
        let mut siblings = 0;
        for node in iter::once(id).chain(self.dom.ancestors(id)).take(levels) {
            // Anything else it is the first thing inside of comes before it
            // on the line, such as a tag kept as HTML
            let tag = self.dom.tag_name(node);
            let is_left_out = (strips_tags && tag != "a") || !raw_html::is_valid_tag_name(tag);
            if node != id && !emphasis::TAGS.contains(&tag) && !is_left_out {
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

    /// `getNextOutput()`: what comes next inside of the emphasis with any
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
