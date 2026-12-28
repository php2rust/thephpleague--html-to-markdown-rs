//! Port of `EmphasisConverter`.
//!
//! Upstream: league/html-to-markdown src/Converter/EmphasisConverter.php

use php2rs_compatibility_tools::value::Thrown;

use crate::configuration::Configuration;
use crate::dom::NodeId;
use crate::element::ElementRef;
use crate::emphasis_neighbors::EmphasisNeighbors;
use crate::engine::Engine;
use crate::text::{is_space, trim};
use crate::{line_start, no_break_spaces};

pub const TAGS: &[&str] = &["em", "i", "strong", "b"];

/// `getNormTag()`.
fn norm_tag(tag: &str) -> &'static str {
    match tag {
        "i" | "em" => "em",
        "b" | "strong" => "strong",
        _ => "",
    }
}

/// The delimiter of the tag.
pub fn style(config: &Configuration, tag: &str) -> Result<String, Thrown> {
    let option = if norm_tag(tag) == "em" {
        "italic_style"
    } else {
        "bold_style"
    };
    config.string(option, "")
}

impl Engine<'_> {
    /// `preConvert($element)`: puts the contents of a run of the same kind
    /// into one of them, so that `<em>foo</em><em>bar</em>` becomes
    /// `*foobar*` rather than `*foo**bar*`, whatever is in each of them.
    pub(super) fn emphasis_pre_convert(&mut self, element: ElementRef) {
        // The first of the run has already taken in the rest
        let tag = norm_tag(self.dom.tag_name(element.id));
        if element
            .previous
            .is_some_and(|previous| norm_tag(self.dom.tag_name(previous)) == tag)
        {
            return;
        }
        let mut target = None;
        let mut next = Some(element.id);
        while let Some(sibling) = next.filter(|&id| norm_tag(self.dom.tag_name(id)) == tag) {
            next = self.dom.next_sibling(sibling);
            // Whatever is in a removed one stays out of the output, while the
            // rest of the run carries on around it. It is moved along with
            // the rest, so that what is output before anything inside of it
            // is as close as ever.
            let is_removed = self.is_removed(self.dom.tag_name(sibling));
            match target {
                Some(target) if is_removed => self.dom.append(target, sibling),
                Some(target) => self.dom.absorb(target, sibling),
                None if is_removed => {}
                None => target = Some(sibling),
            }
        }
    }

    pub(super) fn emphasis(&self, id: NodeId) -> Result<String, Thrown> {
        let value = self.dom.value(id);
        // Breaks kept as HTML at either end would be next to the delimiters,
        // like whitespace, so they count as it
        let spaced = value.replace("<br>", "    ");
        // Delimiters next to any Unicode whitespace, including non-breaking
        // spaces, would not be recognized
        let start = spaced.len() - spaced.trim_start_matches(is_space).len();
        if start == spaced.len() {
            return Ok(self.without_kept_breaks(id, &value));
        }
        let end = spaced.trim_end_matches(is_space).len();
        let (leading, content, trailing) = (&spaced[..start], &value[start..end], &spaced[end..]);

        let tag = self.dom.tag_name(id);
        let style = style(self.config, tag)?;
        let prefix = no_break_spaces::collapse_others(leading);
        let suffix = no_break_spaces::collapse_others(trailing);
        // Kept as HTML if the delimiters would not be recognized next to what
        // is around them, such as in `**Note:**text`
        if !self.config.truthy("strip_tags")
            && !EmphasisNeighbors::allow_delimiters(self, id, (leading, content, trailing), &style)?
        {
            // Alone on the first line of a paragraph, the tag would start an
            // HTML block. Some parsers count these as whitespace after it,
            // depending on the language they are written in.
            let rest = content
                .trim_start_matches(|c| is_space(c) || matches!(c, '\0'..='\x1F' | '\u{FEFF}'));
            let blank = &content[..content.len() - rest.len()];
            if rest.is_empty() {
                return Ok(format!("{prefix}{blank}{suffix}"));
            }
            return Ok(format!("{prefix}{blank}<{tag}>{rest}</{tag}>{suffix}"));
        }
        let suffix = if trim(&style).is_empty()
            && line_start::ends_in_dashes(&format!("{content}{trailing}"))
        {
            "\n\n".to_owned()
        } else {
            suffix
        };
        Ok(format!("{prefix}{style}{content}{style}{suffix}"))
    }

    /// With nothing but whitespace and breaks kept as HTML in it, there are
    /// no delimiters for those to be inside of, so they are turned back into
    /// line breaks, unless they are still inside of other emphasis.
    fn without_kept_breaks(&self, id: NodeId, value: &str) -> String {
        if self.dom.levels_inside(id, TAGS, &[]) > 0 {
            return value.to_owned();
        }
        value.replace("<br>", self.line_break())
    }
}
