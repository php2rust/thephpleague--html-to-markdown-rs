//! Port of `StrikethroughConverter`, which the default environment does not
//! have: a deletion becomes `~~text~~`.
//!
//! The engine knows which tags have the converter (`configure()`), as any of
//! them can have been given another one.
//!
//! Upstream: league/html-to-markdown src/Converter/StrikethroughConverter.php

use php2rs_compatibility_tools::value::Thrown;

use crate::dom::NodeId;
use crate::engine::Engine;
use crate::preceding_markdown;
use crate::text::is_space;

pub const TAGS: &[&str] = &["del", "s", "strike"];

impl Engine<'_> {
    /// `getLevelsInside()`: how many levels up the deletion is which the
    /// element is in, or 0 if it is not in one which gets delimiters.
    pub fn levels_inside_deletion(&self, id: NodeId) -> usize {
        self.dom.levels_inside(id, self.strikethrough_tags(), &[])
    }

    /// `isConverted()`: whether the element gets delimiters. Those cannot go
    /// around blocks.
    pub fn is_converted_deletion(&self, id: NodeId) -> bool {
        self.is_strikethrough(self.dom.tag_name(id)) && !self.dom.contains_block(id)
    }

    pub(super) fn strikethrough(&self, id: NodeId) -> Result<String, Thrown> {
        let value = self.dom.value(id);
        // The one around it already has the delimiters for both. Only those
        // which use a converter of one's own are still there by now.
        // Code is only kept apart from the delimiters of the tags above, not
        // any others which a converter extending this one is for.
        if self.levels_inside_deletion(id) > 0 || !TAGS.contains(&self.dom.tag_name(id)) {
            return Ok(value.into_owned());
        }
        // Next to a `~` from another converter, the delimiters could start a
        // code block, so they are left out there
        let mut markdown = self.delimited(id, "~~")?;
        if markdown
            .split('\n')
            .any(|line| line.trim_start_matches([' ', '\t']).starts_with("~~~"))
        {
            return Ok(value.into_owned());
        }
        // Some parsers would take the escaped one for part of the closing
        // delimiter
        let content = markdown
            .trim_end_matches(is_space)
            .strip_suffix("~~")
            .and_then(|content| content.strip_suffix('~'));
        if let Some(content) = content {
            let start = content.len();
            if (start - content.trim_end_matches('\\').len()) % 2 == 1 {
                markdown.replace_range(start - 1..=start, "&#126;");
            }
        }
        Ok(
            if markdown.starts_with('~')
                && preceding_markdown::has_only_tildes_on_line(&self.dom, id)
            {
                value.into_owned()
            } else {
                markdown
            },
        )
    }
}
