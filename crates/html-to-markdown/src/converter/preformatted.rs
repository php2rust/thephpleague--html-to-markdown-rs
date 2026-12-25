//! Port of `PreformattedConverter`.
//!
//! Upstream: league/html-to-markdown src/Converter/PreformattedConverter.php

use crate::dom::NodeId;
use crate::engine::Engine;
use crate::text::{after_line_break, trim};
use crate::{backticks, raw_html};

impl Engine<'_> {
    pub(super) fn preformatted(&self, id: NodeId) -> String {
        let content = self.dom.content_without_tags(id, &["pre"]);
        if self.cannot_be_fenced() {
            return raw_html::from_code(&content, "pre");
        }
        fenced_code_block(&content) + "\n\n"
    }
}

/// `convertToFencedCodeBlock()`.
fn fenced_code_block(content: &str) -> String {
    // A newline right after the <pre> start tag is not part of the content
    // (HTML spec), but the parser keeps it. A <pre> kept as raw HTML gets
    // this newline dropped when it is rendered.
    let content = after_line_break(content);
    // A nested code tag has already been converted into a fenced code block,
    // so there is nothing more to convert
    let trimmed = trim(content);
    if is_fenced_code_block(trimmed) {
        return trimmed.to_owned();
    }
    // Empty lines are a special case
    if content.is_empty() {
        return "```\n```".to_owned();
    }
    let mut content = content.replace("\r\n", "\n").replace('\r', "\n");
    if !content.ends_with('\n') {
        content.push('\n');
    }
    let fence = backticks::fence_for(&content);
    format!("{fence}\n{content}{fence}")
}

fn is_fenced_code_block(markdown: &str) -> bool {
    let info = markdown.trim_start_matches('`');
    let fence = &markdown[..markdown.len() - info.len()];
    let Some((info, block)) = info.split_once('\n') else {
        return false;
    };
    if fence.len() < 3 || info.contains('`') {
        return false;
    }
    // Anything else containing a fence of its own would end the block early
    block.strip_suffix(fence).is_some_and(|code| {
        (code.is_empty() || code.ends_with('\n')) && backticks::longest_run(code) < fence.len()
    })
}
