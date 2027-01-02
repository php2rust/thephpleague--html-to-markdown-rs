//! Which delimiters have been output, as some parsers would pair up one of
//! those with another further on.
//!
//! Upstream: league/html-to-markdown src/HtmlConverter.php

use std::sync::LazyLock;

use php2rs_compatibility_tools::regex::{Pcre, PcreError};

use super::Engine;
use crate::converter::{BuiltInConverter, Converter, emphasis};
use crate::dom::NodeId;
use crate::preceding_markdown;

/// What some parsers might not recognize a link or image with: certain code,
/// line breaks or another link in its text.
static UNRELIABLE_LINK: LazyLock<Result<Pcre, PcreError>> = LazyLock::new(|| {
    Pcre::new(
        br"/``|<br>|&#9[136];|[~\n]|\\[`[\]]|`[^`\]]*+\][^`]*+`|(?<!^)(?<!\\)(?<!(?<!\\)!)\[|<[^\s<>:@]*+[:@]/",
    )
});

impl Engine<'_> {
    /// `addDelimiters()`: remembers the delimiters which were output for the
    /// element itself, as opposed to its contents.
    pub(super) fn add_delimiters(&mut self, id: NodeId, converter: Converter<'_>, markdown: &str) {
        let tag = self.dom.tag_name(id);
        if tag == "code" {
            return;
        }
        // Some parsers would pair it with the delimiter of code in a later
        // item
        if tag == "#cdata-section" && self.follows_empty_list_item && markdown.contains('`') {
            add(&mut self.delimiters, '`');
        }
        // The contents of a <script> or <style> are output as text with
        // `strip_tags`
        let is_text = matches!(tag, "#text" | "#cdata-section");
        if !is_text
            && markdown.starts_with('[')
            && !self.delimiters.contains('[')
            && self.starts_line(id)
        {
            self.delimiters.push('[');
        }
        if !is_text
            && !emphasis::TAGS.contains(&tag)
            && !converter.is(BuiltInConverter::Strikethrough)
            && converter.is_bundled()
        {
            // Those in a URL only matter where a parser might not recognize
            // the link, for what is in its text
            if !(converter.is(BuiltInConverter::Link) || converter.is(BuiltInConverter::Image))
                || !self.is_unreliable_link(id, markdown)
            {
                return;
            }
            // Its text could then end in later code instead
            add(&mut self.delimiters, ']');
        }
        for delimiter in ['~', '*', '_'] {
            if self.delimiters.contains(delimiter) || !markdown.contains(delimiter) {
                continue;
            }
            let is_added = if is_text {
                // Any `*` or `_` in text is usually escaped, unlike a `~`
                delimiter == '~'
                    || has_unescaped(markdown, delimiter)
                    || preceding_markdown::has_delimiter_after_url(
                        &self.dom, id, markdown, delimiter,
                    )
            } else {
                markdown.matches(delimiter).count() > self.dom.value(id).matches(delimiter).count()
            };
            if is_added {
                self.delimiters.push(delimiter);
            }
        }
    }

    /// Inside of another link, some parsers would take a backslash before this
    /// one for one which escapes its bracket.
    fn is_unreliable_link(&self, id: NodeId, markdown: &str) -> bool {
        UNRELIABLE_LINK
            .as_ref()
            .ok()
            .and_then(|link| link.is_match(markdown.as_bytes()).ok())
            .unwrap_or_default()
            || preceding_markdown::end_of_inline_content(&self.dom, id).last() == Some(b'\\')
            || preceding_markdown::ends_in_url(&self.dom, id, "")
    }
}

fn add(delimiters: &mut String, delimiter: char) {
    if !delimiters.contains(delimiter) {
        delimiters.push(delimiter);
    }
}

/// Whether there is a delimiter without a backslash right before it.
fn has_unescaped(markdown: &str, delimiter: char) -> bool {
    markdown
        .match_indices(delimiter)
        .any(|(at, _)| !markdown[..at].ends_with('\\'))
}
