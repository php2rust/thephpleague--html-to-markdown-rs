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
    /// `getNormTag()` of the converter for the tag: elements with the same one
    /// can be part of a run.
    fn run_tag(&self, id: NodeId) -> &'static str {
        let tag = self.dom.tag_name(id);
        if !self.is_strikethrough(tag) {
            return norm_tag(tag);
        }
        if self.dom.contains_block(id) && !self.is_removed(tag) {
            ""
        } else {
            "del"
        }
    }

    /// Whether another element can be part of a run of the tag which the
    /// element is in. A deletion with a converter of its own is not, even if
    /// that extends the one for strikethrough.
    fn is_same_run(&self, id: NodeId, tag: &str, other: NodeId) -> bool {
        let converter = |id| self.converter(self.dom.tag_name(id));
        self.run_tag(other) == tag && (tag != "del" || converter(id).is_same(converter(other)))
    }

    /// `preConvert($element)`: puts the contents of a run of the same kind
    /// into one of them, so that `<em>foo</em><em>bar</em>` becomes
    /// `*foobar*` rather than `*foo**bar*`, whatever is in each of them.
    pub(super) fn emphasis_pre_convert(&mut self, element: ElementRef) {
        // The first of the run has already taken in the rest
        let tag = self.run_tag(element.id);
        if tag.is_empty()
            || element
                .previous
                .is_some_and(|previous| self.is_same_run(element.id, tag, previous))
        {
            return;
        }
        let mut target = None;
        let mut next = Some(element.id);
        while let Some(sibling) = next.filter(|&id| self.is_same_run(element.id, tag, id)) {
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
        let style = style(self.config, self.dom.tag_name(id))?;
        self.delimited(id, &style)
    }

    /// The contents of the element between delimiters.
    pub(super) fn delimited(&self, id: NodeId, style: &str) -> Result<String, Thrown> {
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

        let outer: &str = if self.is_preserved_in_cell(id) {
            &value
        } else {
            &spaced
        };
        let prefix = no_break_spaces::collapse_others(&outer[..start]);
        let suffix = no_break_spaces::collapse_others(&outer[end..]);
        // Kept as HTML if the delimiters would not be recognized next to what
        // is around them, such as in `**Note:**text`
        if !self.config.truthy("strip_tags")
            && !EmphasisNeighbors::allow_delimiters(self, id, (leading, content, trailing), style)?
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
            // Some parsers do not know of <strike>, and would start an HTML
            // block at it
            let tag = match self.dom.tag_name(id) {
                "strike" => "s",
                tag => tag,
            };
            return Ok(format!("{prefix}{blank}<{tag}>{rest}</{tag}>{suffix}"));
        }
        let suffix = if trim(style).is_empty()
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
    /// line breaks, unless they are still inside of other emphasis, or of a
    /// heading or table row, which those would end.
    fn without_kept_breaks(&self, id: NodeId, value: &str) -> String {
        if self.keeps_breaks_around(id) {
            return value.to_owned();
        }
        value.replace("<br>", self.line_break())
    }

    /// Whether breaks kept as HTML in emphasis have to stay like that for what
    /// is around it.
    pub fn keeps_breaks_around(&self, id: NodeId) -> bool {
        self.dom.levels_inside(id, self.emphasis_tags(), &[]) > 0
            || self.heading_around(id).is_some()
            || self.is_preserved_in_cell(id)
    }
}
