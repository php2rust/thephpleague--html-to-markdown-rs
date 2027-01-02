//! Port of `PreformattedConverter`.
//!
//! Upstream: league/html-to-markdown src/Converter/PreformattedConverter.php

use crate::backticks::MAX_FENCE_LENGTH;
use crate::dom::NodeId;
use crate::engine::Engine;
use crate::preformatted_code::PreformattedCode;
use crate::text::trim;
use crate::{backticks, code_text, raw_html};

impl Engine<'_> {
    pub(super) fn preformatted(&self, id: NodeId) -> String {
        // A custom converter can replace a code child with a text node. A
        // leading break in that output is not the newline HTML ignores
        // immediately after a <pre>.
        let starts_with_code = self.pre_context.is_some_and(|pre| pre.starts_with_code);
        if self.cannot_be_fenced() {
            let text = code_text::preformatted(&self.dom, id, &self.removed, starts_with_code);
            // The HTML parser will discard the first newline immediately after
            // <pre>
            let line_break = if text.starts_with('\n') { "\n" } else { "" };
            return raw_html::from_code(&format!("{line_break}{text}"), "pre");
        }
        let block = self.fenced_code_block(id, starts_with_code);
        let markdown = backticks::with_reliable_end(&block);
        // Some parsers would take the items after this one for part of an HTML
        // block, or the marker for an underline
        let prefix = if *markdown != block && self.dom.is_descendant_of(id, &["li"]) {
            "<wbr>"
        } else {
            ""
        };
        format!("{prefix}{markdown}\n\n")
    }

    /// `convertToFencedCodeBlock()`.
    fn fenced_code_block(&self, id: NodeId, starts_with_code: bool) -> String {
        let dom = &self.dom;
        let (pre, source) = self.pre_context.map_or_else(
            || {
                let pre = PreformattedCode::new(dom, id, &self.removed);
                (pre, pre.code.unwrap_or(id))
            },
            |pre| (pre, id),
        );
        let text = code_text::preformatted(dom, source, &self.removed, starts_with_code);
        // One written out in the <pre> is taken for its own fence as well. In
        // a <code> which has not been converted yet, it is part of the code.
        let may_be_fenced = self.pre_context.is_some() || pre.code.is_none();
        let trimmed = trim(&text);
        if !may_be_fenced || !is_fenced_code_block(trimmed) {
            pre.fence(dom, &text)
        } else if self.has_custom_fence {
            trimmed.to_owned()
        } else {
            backticks::with_fence_language(trimmed).into_owned()
        }
    }
}

fn is_fenced_code_block(markdown: &str) -> bool {
    let info = markdown.trim_start_matches('`');
    let fence = &markdown[..markdown.len() - info.len()];
    let Some((info, block)) = info.split_once('\n') else {
        return false;
    };
    // Some parsers would take a line with a `|` in it as the start of a table
    // instead, depending on the next line
    if !(3..=MAX_FENCE_LENGTH).contains(&fence.len()) || info.contains(['`', '|']) {
        return false;
    }
    // Anything else containing a fence of its own would end the block early
    block.strip_suffix(fence).is_some_and(|code| {
        (code.is_empty() || code.ends_with('\n')) && backticks::longest_run(code) < fence.len()
    })
}
