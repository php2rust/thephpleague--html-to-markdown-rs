//! Port of `PreformattedConverter`.
//!
//! Upstream: league/html-to-markdown src/Converter/PreformattedConverter.php

use crate::backticks::MAX_FENCE_LENGTH;
use crate::dom::NodeId;
use crate::engine::Engine;
use crate::text::trim;
use crate::{backticks, raw_html};

impl Engine<'_> {
    pub(super) fn preformatted(&self, id: NodeId) -> String {
        let content = self.dom.content_without_tags(id, &["pre"]);
        let block = if self.cannot_be_fenced() {
            None
        } else {
            fenced_code_block(&content)
        };
        block.map_or_else(
            || raw_html::from_code(&content, "pre"),
            |block| block + "\n\n",
        )
    }
}

/// `convertToFencedCodeBlock()`.
fn fenced_code_block(content: &str) -> Option<String> {
    // Markdown ends a line at any of these, but whatever is around this only
    // indents or prefixes lines ending in `\n`
    let content = content.replace("\r\n", "\n").replace('\r', "\n");
    // A newline right after the <pre> start tag is not part of the content
    // (HTML spec), but the parser keeps it. A <pre> kept as raw HTML gets
    // this newline dropped when it is rendered.
    let content = content.strip_prefix('\n').unwrap_or(&content);
    // A nested code tag has already been converted into a fenced code block,
    // so there is nothing more to convert
    let trimmed = trim(content);
    if is_fenced_code_block(trimmed) {
        return Some(trimmed.to_owned());
    }
    // Empty lines are a special case
    if content.is_empty() {
        return Some("```\n```".to_owned());
    }
    let line_break = if content.ends_with('\n') { "" } else { "\n" };
    let fence = backticks::fence_for(content);
    (fence.len() <= MAX_FENCE_LENGTH).then(|| format!("{fence}\n{content}{line_break}{fence}"))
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
