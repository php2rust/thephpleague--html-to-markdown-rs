//! Port of `CodeConverter`.
//!
//! Upstream: league/html-to-markdown src/Converter/CodeConverter.php

use php2rs_compatibility_tools::value::Thrown;

use super::emphasis;
use crate::backticks::{MAX_FENCE_LENGTH, MAX_SPAN_DELIMITER_LENGTH};
use crate::dom::NodeId;
use crate::engine::Engine;
use crate::{backticks, code_text, link_syntax, preceding_markdown, raw_html};

impl Engine<'_> {
    pub(super) fn code(&self, id: NodeId) -> Result<String, Thrown> {
        let dom = &self.dom;
        if dom.is_descendant_of(id, &["pre"]) {
            return Ok(self.preformatted_code(id));
        }
        let code = code_text::inline(dom, id, &self.removed);
        if code.is_empty() {
            return Ok(code);
        }
        // Keep it apart from a backtick it would merge with, or a backslash
        // which would escape it
        let separator = if preceding_markdown::ends_in_delimiter_hazard(dom, id) {
            " "
        } else {
            ""
        };
        let mut span = backticks::wrap_span(&code);
        if !self.is_sure_to_stay_code(id, &code, &span)? {
            span = raw_html::from_code(&code, "code");
        }
        Ok(separator.to_owned() + &span)
    }

    fn preformatted_code(&self, id: NodeId) -> String {
        let text = code_text::preformatted(&self.dom, id, &self.removed, false);
        // Alongside anything else, or where a fence will not work, it is left
        // to the parent to wrap all of it
        if self.dom.parent_tag(id) != Some("pre") || self.cannot_be_fenced() {
            return text;
        }
        let Some(pre) = self.pre_context.filter(|pre| pre.code.is_some()) else {
            return text;
        };
        let block = pre.fence(&self.dom, &text);
        if block.len() - block.trim_start_matches('`').len() > MAX_FENCE_LENGTH {
            text
        } else {
            block
        }
    }

    /// Whether parsers would take the code span for one.
    fn is_sure_to_stay_code(&self, id: NodeId, code: &str, span: &str) -> Result<bool, Thrown> {
        let dom = &self.dom;
        // At the start of a line, a longer delimiter starts a code block
        // unless there are more backticks on that line, which these characters
        // keep some parsers from finding
        let might_be_fence =
            span.starts_with("```") && code.contains(['\u{85}', '\u{2028}', '\u{2029}']);
        // Some parsers have a limit for runs of backticks inside of it as
        // well, and take the rest of one for another run
        let is_too_long = backticks::longest_run(span) > MAX_SPAN_DELIMITER_LENGTH;
        // At the start of a line, `[` from the link and this would define
        // where links with that label go
        let is_inside_a = dom.is_descendant_of(id, &["a"]);
        let is_definition = (self.delimiters.contains('[') || is_inside_a)
            && ["]:", "] :", "]\t:"].iter().any(|end| code.contains(end));
        // Some parsers would take these for the end of the link's text, or not
        // find where that is
        let might_end_link = (is_inside_a && code.contains("]("))
            || ((code.contains('`') || link_syntax::has_unpaired_brackets(code))
                && self.is_inside_link(id));
        // Some parsers skip any whitespace first, and would take the closing
        // delimiter for the code
        let is_blank = code.trim_matches([' ', '\t']).is_empty();
        // Some parsers end emphasis at the first delimiter for it, even one
        // inside of code. The text before this is not escaped for
        // strikethrough, so that could start anywhere. Others lose track of
        // which delimiters are inside of code.
        let might_end_emphasis = code.contains("~~")
            || self.has_preceding_delimiter_of(code)
            || (self.has_emphasis_delimiter(code)? && dom.is_descendant_of(id, emphasis::TAGS));
        // Some parsers split the first row of a table at every `|`, even an
        // escaped one in code
        let might_be_split = code.contains('|')
            && dom.is_descendant_of(id, &["table"])
            && preceding_markdown::is_in_first_row(dom, id);
        Ok(!(might_be_fence
            || is_too_long
            || is_definition
            || might_end_link
            || is_blank
            || might_end_emphasis
            || might_be_split
            || self.might_affect_strikethrough(id, code)
            || preceding_markdown::ends_in_escaped_backslash(dom, id)
            || preceding_markdown::ends_in_tilde(dom, id)
            || preceding_markdown::ends_in_url(dom, id, span)))
    }

    /// Inside of a deletion, some parsers would also mix up a single `~` in
    /// the code with its delimiters, or take the opening backtick for text
    /// right after those, which are not output yet.
    fn might_affect_strikethrough(&self, id: NodeId, code: &str) -> bool {
        let levels = self.levels_inside_deletion(id);
        levels > 0
            && (code.contains('~')
                || preceding_markdown::is_at_start_of_emphasis(&self.dom, id, levels))
    }

    fn has_emphasis_delimiter(&self, code: &str) -> Result<bool, Thrown> {
        let mut delimiters = self.config.string("bold_style", "")?;
        delimiters.push_str(&self.config.string("italic_style", "")?);
        Ok(code.bytes().any(|b| delimiters.as_bytes().contains(&b)))
    }

    /// `hasPrecedingDelimiter()`.
    fn has_preceding_delimiter_of(&self, code: &str) -> bool {
        // All code has a backtick to end it with
        self.delimiters.contains('`')
            || self
                .delimiters
                .chars()
                .any(|delimiter| delimiter != '[' && code.contains(delimiter))
    }

    /// `isInsideLink()`: one without a destination is not output as a link.
    pub(super) fn is_inside_link(&self, id: NodeId) -> bool {
        self.dom.ancestors(id).any(|ancestor| {
            self.dom.tag_name(ancestor) == "a" && !self.dom.attribute(ancestor, "href").is_empty()
        })
    }
}
