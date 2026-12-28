//! Port of `CodeConverter`.
//!
//! Upstream: league/html-to-markdown src/Converter/CodeConverter.php

use php2rs_compatibility_tools::value::Thrown;

use super::emphasis;
use crate::backticks::{MAX_FENCE_LENGTH, MAX_SPAN_DELIMITER_LENGTH};
use crate::dom::NodeId;
use crate::engine::Engine;
use crate::text::is_ascii_space;
use crate::{backticks, preceding_markdown, raw_html};

impl Engine<'_> {
    pub(super) fn code(&self, id: NodeId) -> Result<String, Thrown> {
        let mut code = raw_html::code(&self.dom, id);
        if self.dom.parent_tag(id) == Some("pre") {
            // Alongside anything else, or where a fence will not work, it is
            // left to the parent to wrap all of it
            if !self.is_only_child(id) || self.cannot_be_fenced() {
                return Ok(code);
            }
            let fence = backticks::fence_for(&code);
            if fence.len() > MAX_FENCE_LENGTH {
                return Ok(code);
            }
            // The last line of code already ends in a newline when the HTML
            // has one before </code>, as Markdown renderers output, and
            // adding another would leave an extra blank line at the end
            if !code.is_empty() && !code.ends_with('\n') {
                code.push('\n');
            }
            let language = language(self.dom.attribute(id, "class"));
            return Ok(format!("{fence}{language}\n{code}{fence}"));
        }
        code.retain(|c| !matches!(c, '\r' | '\n'));
        if code.is_empty() {
            return Ok(code);
        }
        // Keep it apart from a backtick it would merge with, or a backslash
        // which would escape it
        let separator = if preceding_markdown::ends_in_delimiter_hazard(&self.dom, id) {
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

    /// Whether parsers would take the code span for one.
    fn is_sure_to_stay_code(&self, id: NodeId, code: &str, span: &str) -> Result<bool, Thrown> {
        // At the start of a line, a longer delimiter starts a code block
        // unless there are more backticks on that line, which these characters
        // keep some parsers from finding
        let might_be_fence =
            span.starts_with("```") && code.contains(['\u{85}', '\u{2028}', '\u{2029}']);
        // Some parsers have a limit for runs of backticks inside of it as
        // well, and take the rest of one for another run
        let is_too_long = backticks::longest_run(span) > MAX_SPAN_DELIMITER_LENGTH;
        // At the start of a paragraph, `[` from the link and this would define
        // where links with that label go
        let is_definition = code.contains("]:") && self.dom.is_descendant_of(id, &["a"]);
        // Some parsers skip any whitespace first, and would take the closing
        // delimiter for the code
        let is_blank = code.trim_matches([' ', '\t']).is_empty();
        // Some parsers end emphasis at the first delimiter for it, even one
        // inside of code. The text before this is not escaped for
        // strikethrough, so that could start anywhere.
        let might_end_emphasis = code.contains("~~")
            || (self.has_emphasis_delimiter(code)?
                && self.dom.is_descendant_of(id, emphasis::TAGS));
        Ok(!(might_be_fence
            || is_too_long
            || is_definition
            || is_blank
            || might_end_emphasis
            || preceding_markdown::ends_in_url(&self.dom, id, span)))
    }

    fn has_emphasis_delimiter(&self, code: &str) -> Result<bool, Thrown> {
        let mut delimiters = self.config.string("bold_style", "")?;
        delimiters.push_str(&self.config.string("italic_style", "")?);
        Ok(code.bytes().any(|b| delimiters.as_bytes().contains(&b)))
    }

    fn is_only_child(&self, id: NodeId) -> bool {
        self.dom
            .following_siblings(id)
            .chain(self.dom.preceding_siblings(id))
            .all(|sibling| self.dom.is_whitespace(sibling))
    }
}

/// The language of the first class which starts with `language-`.
///
/// Some parsers would take a line with a `|` in it as the start of a table
/// instead, depending on the code.
fn language(classes: &str) -> String {
    classes
        .split(|c| u8::try_from(c).is_ok_and(is_ascii_space))
        .find_map(|class| class.strip_prefix("language-"))
        .map_or_else(String::new, |language| {
            language.replace('`', "").replace('|', "&#124;")
        })
}
